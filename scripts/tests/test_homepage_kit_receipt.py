"""Offline row 33 slice 2 receipt and redaction controls."""
import contextlib
import io
import json
from pathlib import Path
import socket
import subprocess
import traceback
import unittest
from unittest import mock

import test_homepage_kit as prior
from homepage_kit_fixture import PREVIOUS, VERSION, sha


SCRIPTS = prior.SCRIPTS
SECRET = "private-operand-ROW33-sentinel"
RECEIPT = "run-receipt.json"
FIELDS = {
    "schema_version", "scope", "release_input_sha256", "target_enrollment_sha256",
    "ts", "version", "previous", "sums_sha256", "before_sums_sha256",
    "assets", "before_assets", "pages", "inputs", "tools", "private_paths", "operations",
}
TOOL_FILES = (
    "homepage-switch.py", "download_page_advisory.py", "homepage-kit/kit.py", "homepage-kit/transport.py",
)


def canonical(record):
    return json.dumps(record, sort_keys=True, ensure_ascii=True, allow_nan=False,
                      separators=(", ", ": ")).encode()


class ReceiptAndRedaction(unittest.TestCase):
    setUp = prior.HomepageKit.setUp

    def argv(self, mode="dry-run", **changes):
        inputs = {
            "version": VERSION, "previous": PREVIOUS, "ts": self.ts,
            "assets": self.assets, "sums-sha": sha(self.sums), "skeletons": self.skeletons,
            "js-dir": self.js, "before-dir": self.before, "before-sums-sha": self.before_sums_sha,
            "run-dir": self.run_dir,
        }
        inputs.update(changes)
        args = [f"--{mode}"]
        for name, value in inputs.items():
            args.extend([f"--{name}", str(value)])
        return args

    def invoke(self, args, transport=None):
        stdout, stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            try:
                rc = self.kit.main(args, transport=transport)
            except SystemExit as error:
                rc = error.code
            except (Exception, KeyboardInterrupt):
                # Model what the CLI would emit for an escaped exception.
                traceback.print_exc(file=stderr)
                rc = 1
        return rc, stdout.getvalue(), stderr.getvalue()

    def approval(self, **changes):
        record = {
            "schema_version": 1, "version": VERSION, "previous": PREVIOUS,
            "checker_sha256": sha((SCRIPTS / "download_page_check.py").read_bytes()),
            "skeletons": {name: sha((self.skeletons / name).read_bytes())
                          for name in ("index.skeleton", "downloads-index.skeleton")},
            "js_pins": {"./js/home.js": sha((self.js / "js/home.js").read_bytes())},
            "tool_pins": {name: sha((SCRIPTS / name).read_bytes()) for name in TOOL_FILES},
            "sums_sha256": sha(self.sums), "before_sums_sha256": self.before_sums_sha,
            "predecessor_pages": {name: sha((self.before / name).read_bytes())
                                  for name in ("index.html", "downloads/index.html")},
            "target_enrollment_sha256": None,
        }
        record.update(changes)
        return record

    def approve(self, record=None):
        content = canonical(self.approval() if record is None else record)
        path = self.root / "approved-release.json"
        path.write_bytes(content)
        return {"release-input": path, "release-input-sha": sha(content)}

    def prepare_receipt(self, **options):
        pin_checker = getattr(self.kit, "pins", None)
        # The pre-existing B fixture uses synthetic page and script bytes.
        # Substitute only the checker profiles in that fixture; the digest,
        # approval parsing, receipt and render still use the real entry.
        patch = (mock.patch.object(pin_checker, "approved_profiles", return_value=self.kit.checker.PROFILES)
                 if pin_checker is not None else contextlib.nullcontext())
        loader = getattr(self.kit, "load_pinned_tool", None)

        def with_fixture_profiles(path, source):
            if path.name == "download_page_check.py":
                return self.kit.checker
            return loader(path, source)

        module_patch = (mock.patch.object(self.kit, "load_pinned_tool", side_effect=with_fixture_profiles)
                        if loader is not None else contextlib.nullcontext())
        with patch, module_patch, mock.patch.object(socket, "socket", side_effect=AssertionError("network access")),              mock.patch.object(subprocess, "run", side_effect=AssertionError("process spawned")):
            return self.invoke(self.argv(**options))

    def test_valid_inspection_emits_exact_canonical_receipt_and_keeps_render_bytes(self):
        approval = self.approve()
        rc, out, err = self.prepare_receipt(**approval)
        self.assertEqual((rc, err), (0, ""))
        blob = (self.run_dir / RECEIPT).read_bytes()
        receipt = json.loads(blob)
        self.assertEqual(blob, canonical(receipt))
        self.assertEqual(receipt.keys(), FIELDS)
        self.assertEqual((receipt["scope"], receipt["target_enrollment_sha256"]), ("inspection", None))
        self.assertEqual(receipt["release_input_sha256"], approval["release-input-sha"])
        self.assertEqual(json.loads(out)["receipt_sha256"], sha(blob))
        for records, directory in [(receipt["assets"], self.assets), (receipt["before_assets"], self.old_assets)]:
            self.assertEqual(records, {item.name: sha(item.read_bytes()) for item in directory.iterdir()})
        for relative, flat in self.kit.switch.PAGES_ORDER:
            self.assertEqual(receipt["pages"][relative]["pre"], sha((self.before / relative).read_bytes()))
            self.assertEqual(receipt["pages"][relative]["want"], sha((self.run_dir / "pages" / flat).read_bytes()))
        for name in ("expect.json", "pages.json"):
            self.assertEqual(receipt["inputs"][name], sha((self.run_dir / name).read_bytes()))
        self.assertEqual(receipt["operations"], [])

    def test_bad_approved_bytes_refuse_before_staging(self):
        good = self.approve()
        good["release-input"].write_bytes(good["release-input"].read_bytes() + b"\n")
        rc, out, err = self.prepare_receipt(**good)
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("APPROVAL-DIGEST", err)
        self.assertFalse(self.run_dir.exists())

    def test_approved_pin_mismatches_precede_staging(self):
        for key, value, label in (
            ("tool_pins", {name: "a" * 64 for name in TOOL_FILES}, "TOOL-PIN"),
            ("predecessor_pages", {"index.html": "a" * 64, "downloads/index.html": "a" * 64},
             "PREDECESSOR-PIN"),
            ("sums_sha256", "a" * 64, "SUMS-PIN"),
            ("target_enrollment_sha256", True, "APPROVAL-SCHEMA"),
        ):
            with self.subTest(key=key):
                rc, out, err = self.prepare_receipt(**self.approve(self.approval(**{key: value})))
                self.assertEqual((rc, out), (1, ""))
                self.assertIn(label, err)
                self.assertFalse(self.run_dir.exists())

    def publish_receipt_fixture(self):
        approval = self.approve(self.approval(target_enrollment_sha256="e" * 64))
        # Build the runtime control from the existing offline inspection.
        # The baseline must reach apply/resume/rollback even though it cannot
        # emit a v1 receipt itself.
        rc, out, err = self.invoke(self.argv())
        self.assertEqual((rc, err), (0, ""), out)
        plan = json.loads((self.run_dir / "release-plan.json").read_bytes())
        base = f"runs/{self.ts}"
        path = self.run_dir / RECEIPT
        receipt = {
            "schema_version": 1, "scope": "publish", "release_input_sha256": approval["release-input-sha"],
            "target_enrollment_sha256": "e" * 64, "ts": self.ts, "version": VERSION, "previous": PREVIOUS,
            "sums_sha256": sha(self.sums), "before_sums_sha256": self.before_sums_sha,
            "assets": {item.name: sha(item.read_bytes()) for item in self.assets.iterdir()},
            "before_assets": plan["before_assets"], "pages": plan["pages"], "inputs": plan["inputs"],
            "tools": plan["tools"], "private_paths": {
                "stage": base + "/stage", "backup": base + "/backup", "old_assets": base + "/old-assets",
                "rollback_stage": base + "/rollback-stage", "trash": base + "/trash",
                "journal": base + "/journal.jsonl",
            },
        }
        receipt["operations"] = [{
            "seq": 1, "phase": "setup", "op": "install_receipt", "src": None,
            "dst": {"root": "workspace", "path": receipt["private_paths"]["stage"] + "/run-receipt.json"},
            "before_sha256": None, "after_sha256": None,
        }]
        blob = canonical(receipt)
        path.write_bytes(blob)
        return approval, receipt, path, blob

    def test_stale_run_receipt_cannot_choose_a_remote_run(self):
        approved, receipt, path, original = self.publish_receipt_fixture()
        transport = mock.Mock()
        for mode in ("apply", "resume", "rollback"):
            with self.subTest(mode=mode):
                good_args = self.argv(mode, **approved, **{"receipt-sha": sha(original),
                                                           "connection": self.root / SECRET})
                path.write_bytes(original)
                rc, out, err = self.invoke(good_args, transport=transport)
                self.assertEqual((rc, out), (1, ""))
                self.assertEqual(err, "homepage kit supports offline preparation only\n")
                changed = dict(receipt, operations=[])
                self.assertEqual((changed["ts"], changed["sums_sha256"]),
                                 (receipt["ts"], receipt["sums_sha256"]))
                path.write_bytes(canonical(changed))
                rc, out, err = self.invoke(good_args, transport=transport)
                self.assertEqual((rc, out), (1, ""))
                self.assertIn("RECEIPT-DIGEST", err)
                self.assertNotIn(SECRET, err)
        self.assertEqual(transport.mock_calls, [])
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_receipt_rejects_uncanonical_and_out_of_contract_fields(self):
        approved, receipt, path, original = self.publish_receipt_fixture()
        invalid = [
            (original + b"\n", "RECEIPT-CANONICAL"),
            (canonical(dict(receipt, extra="foreign")), "RECEIPT-SCHEMA"),
            (canonical(dict(receipt, private_paths=dict(receipt["private_paths"], stage="../other"))),
             "RECEIPT-SCHEMA"),
            (canonical(dict(receipt, target_enrollment_sha256="f" * 64)), "RECEIPT-IDENTITY"),
            (canonical(dict(receipt, operations=[dict(receipt["operations"][0], seq=True)])),
             "RECEIPT-SCHEMA"),
        ]
        transport = mock.Mock()
        for blob, reason in invalid:
            with self.subTest(reason=reason):
                path.write_bytes(blob)
                rc, out, err = self.invoke(self.argv("apply", **approved, **{"receipt-sha": sha(blob)}),
                                           transport=transport)
                self.assertEqual((rc, out), (1, ""))
                self.assertIn(reason, err)
        self.assertEqual(transport.mock_calls, [])

    def fail_in(self, phase, failure):
        def reject(_args, boundary=None):
            def private_failure():
                print(SECRET)
                print(SECRET, file=prior.sys.stderr)
                raise failure
            if boundary is None:
                return private_failure()
            return boundary.run(phase, private_failure)

        return mock.patch.object(self.kit, "prepare", side_effect=reject)

    def test_transport_timeout_keeps_connection_details_out_of_output(self):
        failure = subprocess.TimeoutExpired(["ssh", SECRET], 5, output=SECRET, stderr=SECRET)
        with self.fail_in("transport", failure):
            rc, out, err = self.invoke(self.argv())
        self.assertEqual((rc, out, err), (1, "", "transport did not complete\n"))

    def test_connection_load_errors_do_not_expose_the_path(self):
        for kind in (FileNotFoundError, PermissionError, RuntimeError):
            with self.subTest(kind=kind.__name__), self.fail_in("configuration", kind(SECRET)):
                rc, out, err = self.invoke(self.argv())
                self.assertEqual((rc, out, err), (1, "", "connection configuration unavailable\n"))

    def test_argparse_never_echoes_a_private_operand(self):
        for args in ([SECRET], self.argv(**{"sums-sha": SECRET}), [f"--{SECRET}"]):
            with self.subTest(args=args):
                rc, out, err = self.invoke(args)
                self.assertEqual((rc, out, err), (2, "", "invalid homepage kit arguments\n"))

    def test_outer_boundary_redacts_keyboard_interrupt(self):
        with self.fail_in("configuration", KeyboardInterrupt(SECRET)):
            rc, out, err = self.invoke(self.argv())
        self.assertEqual((rc, out, err), (130, "", "homepage kit interrupted\n"))

    def test_private_log_contains_only_safe_diagnostic_fields(self):
        directory = self.root / "owner-log"
        directory.mkdir(mode=0o700)
        with self.fail_in("configuration", PermissionError(SECRET)):
            rc, out, err = self.invoke(self.argv(**{"diagnostic-dir": directory}))
        self.assertEqual((rc, out, err), (1, "", "connection configuration unavailable\n"))
        (saved,) = tuple(directory.iterdir())
        self.assertEqual(saved.stat().st_mode & 0o777, 0o600)
        data = saved.read_text()
        self.assertIn("configuration", data)
        self.assertNotIn(SECRET, data)
        self.assertNotIn(str(directory), data)

    def test_insecure_log_directory_refuses_without_printing_path(self):
        destination = self.root / "actual-owner-log"
        destination.mkdir(mode=0o700)
        link = self.root / SECRET
        link.symlink_to(destination, target_is_directory=True)
        with self.fail_in("configuration", PermissionError(SECRET)):
            rc, out, err = self.invoke(self.argv(**{"diagnostic-dir": link}))
        self.assertEqual((rc, out, err), (1, "", "private diagnostic logging unavailable\n"))
        self.assertEqual(list(destination.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
