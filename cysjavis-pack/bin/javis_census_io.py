"""Held local paths and bounded evidence primitives for the optional census tools."""

import contextlib
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import selectors
import stat
import subprocess
import sys
import tempfile
import time


MAX_INPUT = 8 * 1024 * 1024
SF_DATALESS = 0x40000000
OBJECT_ID = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})\Z")
GIT = "/usr/bin/git"
GIT_STDERR_LIMIT = 32768
GIT_TIMEOUT = 20


class EvidenceError(ValueError):
    """An observation cannot authorize the requested result."""


class GitEvidenceError(EvidenceError):
    """A bounded Git observation with retained diagnostic extent."""

    def __init__(self, message, diagnostics):
        super().__init__(message)
        self.diagnostics = diagnostics


def digest(data):
    return hashlib.sha256(data).hexdigest()


def number(value, minimum, maximum):
    return type(value) is int and minimum <= value <= maximum


def unique_members(items):
    result = {}
    for key, value in items:
        if key in result:
            raise EvidenceError("duplicate JSON member")
        result[key] = value
    return result


def parse_json(data):
    return json.loads(data, object_pairs_hook=unique_members)


def identity(info):
    return info.st_dev, info.st_ino


def stamp(info):
    return identity(info), info.st_size, info.st_mtime_ns, info.st_ctime_ns


def path_parts(path):
    parts = Path(path).parts
    if not parts or ".." in parts:
        raise EvidenceError("unsafe path")
    return parts


class HeldDirectory:
    def __init__(self, path):
        self.path = Path(path).absolute()
        self.fd = None

    def __enter__(self):
        if not hasattr(os, "O_NOFOLLOW") or os.open not in os.supports_dir_fd:
            raise EvidenceError("native held-directory operations unavailable")
        parts = path_parts(self.path)
        flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
        current = os.open(parts[0], flags)
        try:
            for part in parts[1:]:
                child = os.open(part, flags, dir_fd=current)
                os.close(current)
                current = child
        except BaseException:
            os.close(current)
            raise
        self.fd = current
        return self

    def __exit__(self, *args):
        os.close(self.fd)
        self.fd = None

    def check_named(self):
        with HeldDirectory(self.path) as named:
            if identity(os.fstat(named.fd)) != identity(os.fstat(self.fd)):
                raise EvidenceError("requested directory identity changed")

    @contextlib.contextmanager
    def open_file(self, name, flags=os.O_RDONLY, mode=0o600):
        if name in ("", ".", "..") or "/" in name or "\\" in name:
            raise EvidenceError("expected one file name")
        before = None
        if not flags & os.O_EXCL:
            before = os.stat(name, dir_fd=self.fd, follow_symlinks=False)
            if getattr(before, "st_flags", 0) & SF_DATALESS:
                raise EvidenceError("dataless input refused before open")
            if not stat.S_ISREG(before.st_mode):
                raise EvidenceError("expected a regular file")
        fd = os.open(name, flags | os.O_NOFOLLOW | os.O_NONBLOCK, mode, dir_fd=self.fd)
        try:
            opened = os.fstat(fd)
            if not stat.S_ISREG(opened.st_mode):
                raise EvidenceError("expected a regular file")
            if before is not None and identity(before) != identity(opened):
                raise EvidenceError("selected file identity changed before open")
            yield fd
        finally:
            os.close(fd)


def read_fd(fd, limit):
    before = os.fstat(fd)
    if before.st_size > limit:
        raise EvidenceError("input exceeds byte bound")
    remaining = limit + 1
    chunks = []
    while remaining:
        block = os.read(fd, min(remaining, 65536))
        if not block:
            break
        chunks.append(block)
        remaining -= len(block)
    content = b"".join(chunks)
    observed = os.fstat(fd)
    if len(content) > limit or len(content) != before.st_size or stamp(before) != stamp(observed):
        raise EvidenceError("input extent changed or exceeds byte bound")
    return content, observed


def read_file(path, limit=MAX_INPUT):
    path = Path(path).absolute()
    with HeldDirectory(path.parent) as parent, parent.open_file(path.name) as fd:
        content, observed = read_fd(fd, limit)
        parent.check_named()
        with parent.open_file(path.name) as named:
            if stamp(os.fstat(named)) != stamp(observed):
                raise EvidenceError("requested file identity or extent changed")
    return content, observed


def write_all(fd, body):
    data = memoryview(body)
    while data:
        written = os.write(fd, data)
        if not written:
            raise EvidenceError("short output write")
        data = data[written:]



class EvidenceOutput:
    """An exclusive output held from selection to post-write path read-back."""

    def __init__(self, path):
        path = Path(path).absolute()
        self.parent = HeldDirectory(path.parent)
        self.name = path.name

    def __enter__(self):
        self.parent.__enter__()
        try:
            if os.path.lexists(self.parent.path / self.name):
                raise EvidenceError("requested output already exists")
        except BaseException:
            self.parent.__exit__()
            raise
        return self

    def __exit__(self, *args):
        self.parent.__exit__(*args)

    def publish(self, body):
        self.parent.check_named()
        with self.parent.open_file(self.name, os.O_WRONLY | os.O_CREAT | os.O_EXCL) as output:
            write_all(output, body)
            os.fsync(output)
            saved = os.fstat(output)
            self.parent.check_named()
            with self.parent.open_file(self.name) as observed:
                if identity(saved) != identity(os.fstat(observed)):
                    raise EvidenceError("requested output identity changed")
                if read_fd(observed, len(body))[0] != body:
                    raise EvidenceError("requested output bytes changed")
            self.parent.check_named()
        return digest(body)


def report(status, **fields):
    print(json.dumps({"outcome": status, **fields}, ensure_ascii=True, sort_keys=True))


def observe_error(error):
    diagnosis = getattr(error, "diagnostics", None)
    details = {"diagnostics": diagnosis} if diagnosis is not None else {}
    report("UNCONFIRMED", reason=str(error), **details)
    return 2


def git_environment():
    return {"PATH": "/usr/bin:/bin", "LANG": "C", "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull, "GIT_TERMINAL_PROMPT": "0", "GIT_OPTIONAL_LOCKS": "0",
            "GIT_NO_REPLACE_OBJECTS": "1", "GIT_NO_LAZY_FETCH": "1", "GIT_ALLOW_PROTOCOL": "",
            "GIT_LITERAL_PATHSPECS": "1"}


def git(repo, *args, allow_missing=False):
    if not isinstance(repo, HeldDirectory):
        with HeldDirectory(repo) as opened:
            return git(opened, *args, allow_missing=allow_missing)
    repo.check_named()

    result = capture_git(repo.fd, *args, allow_missing=allow_missing)
    repo.check_named()
    return result


def capture_git(fd, *args, allow_missing=False, stdout_limit=MAX_INPUT, data=None):
    """Capture Git output at a held cwd, with a bounded byte count before returning it."""
    with tempfile.TemporaryFile() as stdin:
        if data is not None:
            stdin.write(data)
            stdin.seek(0)
        return _capture_git(fd, args, stdin, stdout_limit, allow_missing)


def _capture_git(fd, args, stdin, stdout_limit, allow_missing):
    def enter_selected_directory():
        os.fchdir(fd)

    command = [GIT, "--no-pager", "-c", "core.fsmonitor=false", *args]
    with subprocess.Popen(command, stdin=stdin, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          env=git_environment(), pass_fds=(fd,),
                          preexec_fn=enter_selected_directory) as proc:
        limits = {"stdout": stdout_limit, "stderr": GIT_STDERR_LIMIT}
        buffers = {name: bytearray() for name in limits}
        sizes = dict.fromkeys(limits, 0)
        reason = None
        deadline = time.monotonic() + GIT_TIMEOUT
        with selectors.DefaultSelector() as ready:
            ready.register(proc.stdout, selectors.EVENT_READ, "stdout")
            ready.register(proc.stderr, selectors.EVENT_READ, "stderr")
            while ready.get_map() and reason is None:
                left = deadline - time.monotonic()
                events = ready.select(max(0, left))
                if left <= 0 or not events:
                    reason = "Git capture timed out"
                    break
                for event, _ in events:
                    name = event.data
                    block = os.read(event.fileobj.fileno(), 65536)
                    if not block:
                        ready.unregister(event.fileobj)
                        continue
                    sizes[name] += len(block)
                    space = limits[name] - len(buffers[name])
                    buffers[name].extend(block[:space])
                    if sizes[name] > limits[name]:
                        reason = "Git capture exceeds " + name + " byte cap"
                        break
        if reason:
            proc.kill()
        try:
            rc = proc.wait(timeout=max(0.01, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            proc.kill()
            rc = proc.wait()
            reason = "Git capture timed out"
        diagnostic = {
            "operation": args[0], "rc": rc, "stderr": bytes(buffers["stderr"]).decode(errors="replace"),
            "stdout_limit_bytes": stdout_limit, "stdout_observed_bytes": sizes["stdout"],
            "stdout_prefix_sha256": digest(buffers["stdout"]),
            "stderr_limit_bytes": GIT_STDERR_LIMIT, "stderr_observed_bytes": sizes["stderr"],
        }
        if reason or buffers["stderr"] or (rc and not (allow_missing and rc == 1)):
            raise GitEvidenceError(reason or "Git observation returned diagnostics or failed", diagnostic)
        return subprocess.CompletedProcess(command, rc, bytes(buffers["stdout"]), bytes(buffers["stderr"]))


def commit_id(repo, value):
    if not OBJECT_ID.fullmatch(value) or git(repo, "cat-file", "-t", value).stdout != b"commit\n":
        raise EvidenceError("expected a full commit object ID")
    return value


def git_text(repo, *args):
    return git(repo, *args).stdout.decode("utf-8").strip()


CLEANUP_TIMEOUT = 2
APPLE_FRAMEWORK_ROOTS = (
    Path("/Applications/Xcode.app/Contents/Developer/Library/Frameworks/Python3.framework/Versions"),
    Path("/Library/Developer/CommandLineTools/Library/Frameworks/Python3.framework/Versions"),
)


def sandbox_interpreter():
    runtime = Path(sys.base_prefix).resolve()
    launcher = Path(sys.executable).resolve()
    expected = f"{sys.version_info.major}.{sys.version_info.minor}"
    framework = runtime / "Resources/Python.app/Contents/MacOS/Python"
    if (runtime.parent not in APPLE_FRAMEWORK_ROOTS or runtime.name != expected
            or launcher != runtime / "bin" / ("python" + expected)):
        return runtime, launcher, stamp(launcher.stat())
    # The framework shim would spawn the real interpreter. Only the known Apple-signed
    # pair may replace that shim, allowing the isolated child to keep its no-fork policy.
    if not framework.is_file() or framework.resolve() != framework:
        raise EvidenceError("Apple framework interpreter is missing or redirected")
    for image in (launcher, framework):
        before = stamp(image.stat())
        proof = subprocess.run(
            ["/usr/bin/codesign", "--verify", "--strict",
             '-R=anchor apple and identifier "com.apple.python3"', str(image)],
            capture_output=True, timeout=5,
        )
        if proof.returncode or stamp(image.stat()) != before:
            raise EvidenceError("Apple framework executable identity could not be verified")
    return runtime, framework, before


def wait_sandbox(child, timeout):
    try:
        return "EXITED", child.wait(timeout=timeout), "REAPED", None
    except subprocess.TimeoutExpired:
        state = "TIMEOUT"
    except KeyboardInterrupt:
        state = "ABORTED"

    kill_error = None
    try:
        child.kill()
    except ProcessLookupError:
        # The signal can race an exit; only wait can confirm it.
        pass
    except (OSError, KeyboardInterrupt) as error:
        kill_error = f"kill: {type(error).__name__}"
    try:
        child.wait(timeout=CLEANUP_TIMEOUT)
    except (OSError, subprocess.TimeoutExpired, KeyboardInterrupt) as error:
        details = "; ".join(filter(None, (state, kill_error, f"wait: {type(error).__name__}")))
        return "ABORTED", None, "UNKNOWN", details
    return state, None, "REAPED", kill_error


def python_sandbox(directory, code, arguments, timeout, writable=False):
    """Run one explicit macOS Python specimen with no network or descendant starts."""
    if sys.platform != "darwin" or not Path("/usr/bin/sandbox-exec").is_file():
        raise EvidenceError("native macOS scratch boundary unavailable")
    directory = Path(directory)
    scratch = json.dumps(str(directory))
    runtime, interpreter, image = sandbox_interpreter()
    executable = json.dumps(str(interpreter))
    library = json.dumps(str(runtime))
    write_scope = f"(subpath {scratch})" if writable else ""
    profile = f"""(version 1)
(allow default)
(deny network*)
(deny signal)
(deny process-fork)
(deny process-exec)
(allow process-exec (literal {executable}))
(deny file-write*)
(allow file-write* {write_scope} (literal "/dev/null"))
(deny file-read-data
 (subpath "/Users") (subpath "/Volumes") (subpath "/Network")
 (subpath "/private/tmp") (subpath "/private/var/folders")
 (subpath "/usr/local") (subpath "/opt"))
(allow file-read-data (subpath {scratch}) (subpath {library}) (literal {executable}))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.SecurityServer"))
"""
    # Check the launched interpreter and cap diagnostics before running any specimen.
    marker = "javis-scratch-started " + secrets.token_hex(16) + "\n"
    bootstrap = ("import os, resource, sys\n"
                 "actual = os.path.realpath(sys.executable)\n"
                 "info = os.stat(actual)\n"
                 "image = ((info.st_dev, info.st_ino), info.st_size, info.st_mtime_ns, info.st_ctime_ns)\n"
                 f"if actual != {str(interpreter)!r} or image != {image!r}:\n"
                 "    raise SystemExit('interpreter identity changed')\n"
                 "resource.setrlimit(resource.RLIMIT_FSIZE, (1048576, 1048576))\n"
                 f"sys.stderr.write({marker!r}); sys.stderr.flush()\n" + code)
    command = ["/usr/bin/sandbox-exec", "-p", profile, str(interpreter),
               "-I", "-B", "-c", bootstrap, *arguments]
    env = {"HOME": str(directory), "TMPDIR": str(directory), "PATH": "/usr/bin:/bin", "LANG": "C"}
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        if stamp(interpreter.stat()) != image:
            raise EvidenceError("selected interpreter changed before launch")
        child = subprocess.Popen(command, cwd=directory, env=env, stdout=stdout, stderr=stderr)
        state, rc, cleanup, cleanup_error = wait_sandbox(child, timeout)
        stdout.seek(0)
        stderr.seek(0)
        diagnostic = stderr.read(1048576).decode(errors="replace")
        try:
            image_unchanged = stamp(interpreter.stat()) == image
        except OSError:
            image_unchanged = False
        marked = diagnostic.startswith(marker)
        started = marked and image_unchanged
        return {"state": state if started or state == "ABORTED" else "STARTUP_UNVERIFIED",
                "rc": rc, "profile_started": started, "cleanup": cleanup,
                "cleanup_error": cleanup_error, "child_pid": child.pid,
                "stdout": stdout.read(1048576).decode(errors="replace"),
                "stderr": diagnostic[len(marker):] if marked else diagnostic}
