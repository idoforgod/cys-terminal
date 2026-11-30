"""FIX 1 fixture: one fake department home under worker-3's scratch, run the real entry points IN-PROCESS.

Built from scratch files only (pack, ledger + epoch, a real unix socket). Stubbed, and only these three:
lane_key._home (the fake home), lane_key.ancestor_cysd (caller proof) and lane_key.daemon_started_at
(the status query to the daemon). Every path check, open, link and rename is the real filesystem.
The shapes follow reviewer-codex's review_checks.py (v2-20261122T020317Z) so its failing inputs are the RED cases.
"""
import contextlib
import io
import json
import os
import shutil
import socket
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
if REPO not in sys.path:
    sys.path.insert(0, REPO)
import lane_key as LK  # noqa: E402

SCR = os.path.join(os.path.expanduser("~"), ".cys", "state", "worker-3", "ctxstore", "scratch")
DATE = "2026-11-22"
D0 = time.mktime(time.strptime(DATE, "%Y-%m-%d"))
EP = D0 - 3600
INC = "e%.3f" % EP


class Lane(object):
    """A fake dept-5 home. `other` is a stand-in for another department's store (must stay unchanged)."""

    def __init__(self, tag="fx"):
        os.makedirs(SCR, exist_ok=True)
        self.h = os.path.realpath(tempfile.mkdtemp(prefix="f1-%s-" % tag, dir=SCR))
        st = os.path.join(self.h, ".local", "state", "cys-dept-dept-5")
        os.makedirs(st)
        self.state = st
        self.socket = os.path.join(st, "cys.sock")
        self._sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._sock.bind(self.socket)
        self.pack = os.path.join(self.h, ".cys", "pack-dept-dept-5")
        os.makedirs(os.path.join(self.pack, "round"))
        sd = os.path.join(self.h, ".cys", "state")
        os.makedirs(sd)
        self.ledger = os.path.join(sd, "delivery-%s.jsonl" % LK.socket_key(self.socket))
        self.epoch = self.ledger[:-len(".jsonl")] + ".epoch.json"
        with open(self.epoch, "w") as f:
            json.dump({"lane_class": "dept:dept-5", "socket": self.socket, "pid": 4242, "daemon_epoch": EP}, f)
        self.out = os.path.join(self.pack, "round", "CONTEXT")
        os.makedirs(self.out)
        self.other = os.path.join(self.h, "other-department-store")
        os.makedirs(self.other)
        self.live = [{"surface_id": 7, "role": "worker"}]
        self.set_rows([7])

    def set_rows(self, seats, label="OWN-LANE", ts=None, path=None):
        rows = [{"origin": "boot", "ts_epoch": EP, "daemon_epoch": EP}]
        rows += [{"surface": str(s), "ts_epoch": (ts or D0 + 100), "origin": "queue",
                  "preview": "[%s] fixture" % label, "sha256": "a" * 64} for s in seats]
        with open(path or self.ledger, "w") as f:
            f.write("\n".join(json.dumps(r) for r in rows) + "\n")

    def args(self):
        return ["--ledger", self.ledger, "--pack", self.pack, "--socket", self.socket, "--out", self.out]

    @contextlib.contextmanager
    def stubs(self):
        saved = LK._home, LK.ancestor_cysd, LK.daemon_started_at
        LK._home = lambda: self.h
        LK.ancestor_cysd = lambda pid=None: 4242
        LK.daemon_started_at = lambda sock: ({"surfaces": self.live}, EP)
        try:
            yield
        finally:
            LK._home, LK.ancestor_cysd, LK.daemon_started_at = saved

    def run(self, module, extra=None, after_resolve=None, args=None):
        """module.main() with argv = lane args + extra; returns (rc, stdout, stderr). after_resolve(key) runs
        right after a successful lane_key.resolve (the window between the check and the first write)."""
        argv = [module.__file__] + (args or self.args()) + list(extra or [])
        out, err = io.StringIO(), io.StringIO()
        real = LK.resolve

        def wrapped(a, caller_pid=None):
            k = real(a, caller_pid)
            if after_resolve:
                after_resolve(k)
            return k
        old_argv = sys.argv
        sys.argv = argv
        LK.resolve = wrapped
        try:
            with self.stubs(), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                try:
                    rc = module.main()
                except Exception as e:  # an exception is a result here, not a test crash
                    rc = "exception:%s:%s" % (type(e).__name__, e)
        finally:
            LK.resolve = real
            sys.argv = old_argv
        return rc, out.getvalue(), err.getvalue()

    def files_under(self, root):
        found = []
        for d, dirs, files in os.walk(root):
            for n in files + dirs:                   # directories count: an empty folder made there is a write
                found.append(os.path.relpath(os.path.join(d, n), root))
        return sorted(found)

    def close(self):
        self._sock.close()
        shutil.rmtree(self.h)


def load(name):
    """A repository module by path (python -I drops the script dir)."""
    import importlib.util
    spec = importlib.util.spec_from_file_location(name, os.path.join(REPO, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m
