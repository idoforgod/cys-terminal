#!/usr/bin/env python3
"""Prepare and inspect the website release offline."""
import argparse
import contextlib
import copy
import errno
import os
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import re
import shutil
import stat
import sys

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent


def load_tool(file):
    spec = importlib.util.spec_from_file_location(file.stem, file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


RUN_RECORD = "release-plan.json"
LOCAL_MODULES = {
    "checker": SCRIPTS / "download_page_check.py",
    "switch": SCRIPTS / "homepage-switch.py",
    "pins": SCRIPTS / "check_release_input_pins.py",
    "receipt": HERE / "receipt.py",
    "diagnostics": HERE / "diagnostics.py",
    "forward": HERE / "forward.py",
    "rollback": HERE / "rollback.py",
}
SERVER_TOOLS = ("homepage-switch.py", "download_page_check.py")
OPERATIONAL_MODES = ("apply", "resume", "rollback")


def local_tool(name):
    if name not in globals():
        globals()[name] = load_tool(LOCAL_MODULES[name])
    return globals()[name]


def __getattr__(name):
    if name in LOCAL_MODULES:
        return local_tool(name)
    raise AttributeError(name)


def load_pinned_tool(file, source):
    spec = importlib.util.spec_from_file_location(file.stem, file)
    module = importlib.util.module_from_spec(spec)
    exec(compile(source, file.name, "exec"), module.__dict__)
    return module


class Refusal(Exception):
    def __init__(self, message, rc=1):
        super().__init__(message)
        self.message = message
        self.rc = rc


class HelpRequested(Exception):
    pass


class PrivateArgumentParser(argparse.ArgumentParser):
    def error(self, _message):
        raise Refusal("invalid homepage kit arguments", 2)

    def exit(self, status=0, message=None):
        if status == 0:
            raise HelpRequested()
        self.error(message)


def regular(path):
    if not stat.S_ISREG(path.lstat().st_mode):
        raise Refusal("expected a regular homepage kit input")
    return path


def digest(path):
    # A digest-only helper may read large assets. The staged engine checks
    # the same closed inventory again before any receipt is emitted.
    with regular(path).open("rb") as stream:
        checksum = hashlib.sha256()
        for data in iter(lambda: stream.read(1024 * 1024), b""):
            checksum.update(data)
    return checksum.hexdigest()


def required_sha(value):
    if not re.fullmatch(r"[a-f0-9]{64}", value):
        raise argparse.ArgumentTypeError("expected a full lowercase SHA-256")
    return value


def version(value):
    if not re.fullmatch(r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}", value):
        raise argparse.ArgumentTypeError("expected a version in X.Y.Z form")
    return value


def timestamp(value):
    if not re.fullmatch(r"[0-9]{8}-[0-9]{6}", value):
        raise argparse.ArgumentTypeError("expected run id YYYYMMDD-HHMMSS")
    return value


def write_json(path, body):
    with path.open("x", encoding="utf-8") as f:
        json.dump(body, f, indent=2, sort_keys=True)
        f.write("\n")


def manifest(directory, ver, expected, switch):
    names = switch.asset_names(ver)
    path = directory / switch.SUMS_NAME
    data = regular(path).read_bytes()
    text = data.decode("utf-8")
    problems = switch.sums_verdict(text, names, hashlib.sha256(data).hexdigest(), expected)
    if problems:
        # Only version-derived names from the engine inventory can appear
        # in diagnostics. Never echo arbitrary manifest rows.
        missing = set(names) - {switch.SUMS_NAME} - switch.sums_table(text).keys()
        detail = "; missing " + ", ".join(sorted(missing)) if missing else ""
        raise Refusal("invalid release manifest: SUMS sha256 or inventory differs" + detail)
    return switch.sums_table(text)


def asset_inputs(directory, ver, expected, switch):
    table = manifest(directory, ver, expected, switch)
    names = switch.asset_names(ver)
    if set(names) != {entry.name for entry in directory.iterdir()}:
        raise Refusal("release asset directory differs from the expected asset set")
    rows = []
    for name in names:
        path = directory / name
        want = expected if name == switch.SUMS_NAME else table[name]
        if digest(path) != want:
            raise Refusal("release asset checksum differs: %s" % name)
        rows.append({"name": name, "size": path.stat().st_size, "sha256": want})
    problems = switch.binding(str(directory), ver, table["pack.tar.gz"])
    if problems:
        raise Refusal("release asset version binding differs")
    return rows


def render(skeletons, js_dir, ver, sizes, checker, switch):
    result = {}
    for rel, _flat in switch.PAGES_ORDER:
        profile = checker.PROFILES[rel]
        tpl = regular(skeletons / profile.skeleton_name).read_bytes()
        if checker.sha256(tpl) != profile.skeleton_sha256:
            raise Refusal("reviewed skeleton digest differs: %s" % rel)

        def fetch(name):
            if name not in profile.js_pins or not checker.NAME_RE.fullmatch(name):
                return None
            path = js_dir / name[2:]
            try:
                return regular(path).read_bytes()
            except FileNotFoundError:
                return None

        fill = {suffix: checker.mib(sizes["cys_%s%s" % (ver, suffix)]) for suffix in profile.size_suffixes}
        page = checker.render(tpl, ver, fill)
        if checker.MARK_ANY.search(page) or b"CYS-PLACEHOLDER" in page:
            raise Refusal("unfilled page placeholder: %s" % rel)
        advisory = checker.make_advisory(profile, tpl, ver, sizes, fetch)
        errors = checker.check_publish(page, tpl, profile, ver, sizes, fetch, advisory)
        if errors:
            codes = [code for code, _ in errors if re.fullmatch(r"[A-Z0-9-]{1,64}", code)]
            raise Refusal("%s: %s" % (rel, ", ".join(codes) or "PAGE-CHECK"))
        result[rel] = tpl, page
    return result


def outside_checkout(path):
    path = path.resolve()
    if path == SCRIPTS.parent or SCRIPTS.parent in path.parents:
        raise Refusal("prepared files must stay outside the repository")
    return path


def approved_inputs(a):
    if not a.release_input or not a.release_input_sha:
        raise Refusal("approved release-input file and digest required", 2)
    pins = local_tool("pins")
    receipt = local_tool("receipt")
    approval, raw = receipt.read_approval(pins, a.release_input, a.release_input_sha, a.version, a.previous)
    if (a.sums_sha, a.before_sums_sha) != (approval["sums_sha256"], approval["before_sums_sha256"]):
        raise Refusal("SUMS-PIN: candidate or predecessor differs from the approval")
    return pins, receipt, approval, raw


def pinned_bytes(pins, file, expected, code="TOOL-PIN"):
    try:
        raw = pins.regular_bytes(file)
    except OSError:
        raise Refusal(code + ": approved tool unavailable") from None
    if pins.digest(raw) != expected:
        raise Refusal(code + ": approved tool bytes differ")
    return raw


def approved_tools(pins, approval, raw, a):
    sources = {name: pinned_bytes(pins, SCRIPTS / name, digest)
               for name, digest in approval["tool_pins"].items()}
    checker_path = LOCAL_MODULES["checker"]
    failures = pins.check_inputs(
        approval_bytes=raw, approval_sha256=a.release_input_sha, version=a.version,
        previous=a.previous, checker_path=checker_path, skeleton_dir=a.skeletons
    )
    if failures:
        raise Refusal(failures[0][0] + ": approved page inputs differ")
    # Check the buffer that will actually execute as well. Neither the
    # checker nor its advisory or switch is imported from a later read.
    checker = load_pinned_tool(checker_path, pinned_bytes(pins, checker_path, approval["checker_sha256"], "CHECKER-PIN"))
    advisory = load_pinned_tool(SCRIPTS / "download_page_advisory.py", sources["download_page_advisory.py"])
    switch = load_pinned_tool(LOCAL_MODULES["switch"], sources["homepage-switch.py"])
    checker._advisory_module = lambda: advisory
    switch._page_module = lambda: checker
    return checker, switch


def prepare(a, boundary=None):
    if tuple(map(int, a.version.split("."))) <= tuple(map(int, a.previous.split("."))):
        raise Refusal("the release version must be newer than the predecessor")
    approval = None
    if a.release_input is not None or a.release_input_sha is not None:
        pins, records, approval, raw = approved_inputs(a)
        checker, switch = approved_tools(pins, approval, raw, a)
    else:
        checker, switch = local_tool("checker"), local_tool("switch")
    rows = asset_inputs(a.assets, a.version, a.sums_sha, switch)
    before = manifest(a.before_dir, a.previous, a.before_sums_sha, switch)
    before[switch.SUMS_NAME] = a.before_sums_sha
    predecessors = {rel: digest(a.before_dir / rel) for rel, _ in switch.PAGES_ORDER}
    if approval is not None and predecessors != approval["predecessor_pages"]:
        raise Refusal("PREDECESSOR-PIN: approved page bytes differ")
    pages = render(
        a.skeletons, a.js_dir, a.version, {row["name"]: row["size"] for row in rows}, checker, switch
    )
    page_receipt = {rel: {"pre": predecessors[rel], "want": checker.sha256(page)}
                    for rel, (_tpl, page) in pages.items()}
    expect = {"ts": a.ts, "new_ver": a.version, "old_ver": a.previous,
              "sums_self": a.sums_sha, "assets": rows}

    run = outside_checkout(a.run_dir)
    run.mkdir()
    for part in ("downloads", "pages"):
        (run / part).mkdir()
    for row in rows:
        src = a.assets / row["name"]
        dst = run / "downloads" / row["name"]
        try:
            os.link(src, dst, follow_symlinks=False)
        except OSError as exc:
            if exc.errno != errno.EXDEV:
                raise
            shutil.copyfile(src, dst)
    for rel, flat in switch.PAGES_ORDER:
        tpl, page = pages[rel]
        (run / "pages" / checker.PROFILES[rel].skeleton_name).write_bytes(tpl)
        (run / "pages" / flat).write_bytes(page)
    write_json(run / "expect.json", expect)
    write_json(run / "pages.json", page_receipt)
    switch.cmd_verify_stage(argparse.Namespace(stage=str(run)))

    old_versioned = switch.versioned_names(a.previous)
    forward = [item["dst"] for item in switch.forward_items(str(run), expect)]
    tools = (
        {"homepage-switch.py": approval["tool_pins"]["homepage-switch.py"],
         "download_page_check.py": approval["checker_sha256"]}
        if approval is not None else {name: digest(SCRIPTS / name) for name in SERVER_TOOLS}
    )
    plan = {
        "ts": a.ts, "version": a.version, "previous": a.previous, "sums_sha256": a.sums_sha,
        "before_sums_sha256": a.before_sums_sha, "before_assets": before, "pages": page_receipt,
        "forward": forward,
        "rollback": {"old_versioned": old_versioned, "restore": list(switch.VERSIONLESS_ORDER),
                     "pages": [rel for rel, _ in switch.PAGES_ORDER], "stash": switch.versioned_names(a.version)},
        "inputs": {name: digest(run / name) for name in ("expect.json", "pages.json")},
        "tools": tools,
    }
    write_json(run / RUN_RECORD, plan)
    if approval is not None:
        record = records.inspection(
            approval, a.release_input_sha, a.ts, {row["name"]: row["sha256"] for row in rows}, before,
            plan["pages"], plan["inputs"], tools,
        )
        if record["target_enrollment_sha256"] is not None:
            forward = local_tool("forward")
            operations, _, _ = forward.build_contract(approval, record, switch, archive=True)
            operations.extend(local_tool("rollback").build_rollback(
                forward, record, switch, len(operations) + 1
            ))
            record.update(scope="publish", operations=operations)
        encoded = records.canonical(record)
        with (run / records.RECEIPT).open("xb") as output:
            output.write(encoded)
        return {"receipt_sha256": pins.digest(encoded), "scope": record["scope"]}
    return plan


def parser():
    p = PrivateArgumentParser(prog="homepage-kit", description=__doc__)
    modes = p.add_mutually_exclusive_group(required=True)
    for mode in ("dry-run", "apply", "resume", "status", "rollback"):
        modes.add_argument("--" + mode, dest="mode", action="store_const", const=mode)
    p.add_argument("--run-dir", required=True, type=Path)
    p.add_argument("--ts", required=True, type=timestamp)
    p.add_argument("--sums-sha", required=True, type=required_sha)
    p.add_argument("--version", type=version)
    p.add_argument("--previous", type=version)
    p.add_argument("--before-sums-sha", type=required_sha)
    p.add_argument("--release-input-sha", type=required_sha)
    p.add_argument("--receipt-sha", type=required_sha)
    for name in ("assets", "skeletons", "js-dir", "before-dir", "connection",
                 "release-input", "enrollment", "known-hosts", "diagnostic-dir"):
        p.add_argument("--" + name, type=Path)
    return p


def operation_binding(a):
    pins, records, approval, _ = approved_inputs(a)
    file = LOCAL_MODULES["switch"]
    source = pinned_bytes(pins, file, approval["tool_pins"]["homepage-switch.py"])
    switch = load_pinned_tool(file, source)
    receipt, raw = records.read_publish_receipt(
        pins, a.run_dir / records.RECEIPT, a.receipt_sha, approval, a.release_input_sha, a.ts, switch.asset_names
    )
    return pins, records, approval, switch, receipt, raw


def check_operation_receipt(a):
    _, _, _, _, receipt, raw = operation_binding(a)
    return receipt, raw


class EnrolledRun:
    def __init__(self, peer, roots, enrollment, run_dir, expected, transport, mode, forward, rollback):
        self._peer = peer
        self._roots = roots
        self._enrollment = enrollment
        self._run_dir = run_dir
        self._expected = expected
        self._transport = transport
        self._mode = mode
        self._forward = forward
        self._rollback = rollback
        self._open = True

    def verify_lease(self):
        if not self._open:
            raise self._transport.PeerRefusal("PEER-CLOSED")
        self._transport.verify_held_roots(self._roots, self._enrollment)

    def forward(self, *, interrupt=None):
        self.verify_lease()
        if self._mode not in ("apply", "resume"):
            raise Refusal("unapproved enrolled operation")
        return self._forward(self.verify_lease, interrupt)

    def rollback(self, *, interrupt=None):
        self.verify_lease()
        if self._mode != "rollback":
            raise Refusal("unapproved enrolled operation")
        return self._rollback(self.verify_lease, interrupt)

    def upload_pages(self):
        self.verify_lease()
        batch = self._transport.prepared_pages(self._run_dir, self._expected)
        for name, payload in batch:
            self.verify_lease()
            self._peer.upload_page(name, payload)


@contextlib.contextmanager
def open_enrolled_session(a, enrollment_file, known_hosts_file, connect, *, boundary=None):
    """Use the injected connector and keep the peer and enrolled fence held."""
    if a.mode not in OPERATIONAL_MODES:
        raise Refusal("homepage kit supports offline preparation only")
    pins, records, approval, switch, receipt, raw = operation_binding(a)
    mode = a.mode
    before_write = None
    if boundary is not None:
        if tuple(map(int, a.version.split("."))) <= tuple(map(int, a.previous.split("."))):
            raise Refusal("the release version must be newer than the predecessor")
        forward_module = local_tool("forward")
        operations, _, _ = forward_module.closed_contract(approval, receipt, switch)
        forward_module.require(any(row["phase"] == "move_old" for row in operations), "WRITE-CONTRACT")
        local_tool("rollback").closed_rollback(forward_module, receipt, switch, len(operations) + 1)
        pinned_bytes(pins, Path(__file__), approval["tool_pins"]["homepage-kit/kit.py"])
        boundary.phase = "configuration"
        if enrollment_file is None or known_hosts_file is None or a.connection is not None:
            raise ValueError("configuration")
        before_write = boundary.before_write

    transport_path = HERE / "transport.py"
    transport = load_pinned_tool(
        transport_path, pinned_bytes(pins, transport_path, approval["tool_pins"]["homepage-kit/transport.py"])
    )
    # The approved digest grants enrollment authority, never a copy in the
    # staged run. Check its descriptor-held input before touching trust data.
    package = a.run_dir.absolute()
    enrolled_path = Path(enrollment_file)
    checkout = SCRIPTS.parent
    if any(root == enrolled_path or root in enrolled_path.parents for root in (package, checkout)):
        raise records.InvalidRecord("ENROLLMENT-LOCATION")
    enrollment, _ = records.read_document(
        pins, enrolled_path, approval["target_enrollment_sha256"], "ENROLLMENT",
        transport.valid_enrollment, reader=transport.read_enrollment,
    )
    if boundary is not None:
        boundary.phase = "logging"
        location = a.diagnostic_dir
        protected = (package, checkout, Path(enrollment["docroot"]["path"]),
                     Path(enrollment["workspace"]["path"]))
        if location is None or any(root == location or root in location.parents for root in protected):
            raise ValueError("diagnostic location")
        boundary.check_directory(location)
        boundary.phase = "configuration"
    known_hosts_path = Path(known_hosts_file)
    if any(root == known_hosts_path or root in known_hosts_path.parents for root in (package, checkout)):
        raise records.InvalidRecord("ENROLLMENT-LOCATION")
    policy = transport.peer_policy(enrollment, known_hosts_path)
    expected = []
    for relative, flat in switch.PAGES_ORDER:
        skeleton = Path(flat).stem + ".skeleton"
        expected.extend(((flat, receipt["pages"][relative]["want"]),
                         (skeleton, approval["skeletons"][skeleton])))
    if boundary is not None:
        boundary.phase = "transport"
    with connect(policy) as peer:
        transport.verify_peer(policy, peer.identity())
        with peer.hold_roots(copy.deepcopy(enrollment)) as roots:
            transport.fence_roots(roots, enrollment)
            if boundary is not None:
                transport.require_directory_sync(roots)

            def forward(verify_lease, interrupt):
                tool_payloads = {name: pinned_bytes(pins, SCRIPTS / name, expected_sha)
                                 for name, expected_sha in receipt["tools"].items()}
                return local_tool("forward").execute(
                    mode, roots, package, receipt, raw, approval, switch, transport,
                    tool_payloads, verify_lease, interrupt, before_write,
                )

            def rollback(verify_lease, interrupt):
                return local_tool("rollback").execute(
                    local_tool("forward"), roots, package, receipt, raw, approval, switch, transport,
                    verify_lease, interrupt, before_write,
                )

            bound = EnrolledRun(peer, roots, enrollment, package, tuple(expected), transport,
                                mode, forward, rollback)
            try:
                yield bound
            finally:
                bound._open = False


def dispatch(a, boundary, transport=None, operation_approval=None, operator_freeze=False):
    if a.mode != "dry-run":
        if a.mode in OPERATIONAL_MODES and operation_approval is not None:
            if (not callable(transport) or operator_freeze is not True or a.receipt_sha is None
                    or type(operation_approval) is not tuple
                    or tuple(type(item) for item in operation_approval) != (str, str)
                    or operation_approval != (a.mode, a.receipt_sha)):
                raise Refusal("homepage operation requires independent approval and an operator freeze")
            boundary.phase = "receipt"
            result = None
            with open_enrolled_session(a, a.enrollment, a.known_hosts, transport, boundary=boundary) as run:
                result = run.rollback() if a.mode == "rollback" else run.forward()
            if result is None:
                raise RuntimeError("operation did not complete")
            return result
        if a.receipt_sha is not None and a.mode in OPERATIONAL_MODES:
            # Bare CLI invocations retain receipt diagnostics without access
            # to the private configuration or an operational connector.
            boundary.run("receipt", check_operation_receipt, a)
        raise Refusal("homepage kit supports offline preparation only")
    for field in ("version", "previous", "assets", "skeletons", "js_dir", "before_dir", "before_sums_sha"):
        if getattr(a, field) is None:
            raise Refusal("invalid homepage kit arguments", 2)
    if any(value is not None for value in (a.connection, a.receipt_sha, a.enrollment, a.known_hosts)):
        raise Refusal("invalid homepage kit arguments", 2)
    return boundary.run("inspection", prepare, a, boundary)


def main(argv=None, transport=None, *, operation_approval=None, operator_freeze=False):
    """Run offline, or use an injected connector and independent (verb, receipt SHA) approval."""
    boundary = None
    diagnostic = None
    try:
        # Never forward a tool's stdout/stderr or exception to public streams.
        # Emit only an explicit result or a fixed diagnostic.
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            diagnostic = local_tool("diagnostics")
            boundary = diagnostic.DiagnosticBoundary()
            arguments = parser().parse_args(argv)
            if operation_approval is None:
                boundary.directory = arguments.diagnostic_dir
            result = dispatch(arguments, boundary, transport, operation_approval, operator_freeze)
        print(json.dumps(result, sort_keys=True))
        return 0
    except (Exception, KeyboardInterrupt, SystemExit) as error:
        phase = boundary.phase if boundary is not None else "arguments"
        if phase == "arguments" and isinstance(error, HelpRequested):
            print(parser().format_help(), end="")
            return 0
        if phase in ("arguments", "inspection", "receipt") and isinstance(error, Refusal):
            print(error.message, file=sys.stderr)
            return error.rc
        records = globals().get("receipt")
        if (phase in ("inspection", "receipt") and records is not None
                and isinstance(error, records.InvalidRecord)):
            print(error.code + ": homepage release inputs or receipt refused", file=sys.stderr)
            return 1
        if boundary is not None and phase != "logging":
            try:
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    boundary.log(error)
            except (Exception, KeyboardInterrupt, SystemExit):
                print("private diagnostic logging unavailable", file=sys.stderr)
                return 1
        if isinstance(error, KeyboardInterrupt) and phase != "after_write":
            print("homepage kit interrupted", file=sys.stderr)
            return 130
        message = (diagnostic.FAILURES.get(boundary.phase, "homepage kit refused operation")
                   if boundary is not None else "homepage kit unavailable")
        print(message, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
