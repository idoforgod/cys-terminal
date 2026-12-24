#!/usr/bin/env python3
"""A4578 A5 RED tests, pack side (worker-5 695, 2026-12-16). Order: round/tickets-0156/ORDER-A4578-A5-W695-684.md.
Rows: round/_evidence/a4578-a5/A5-RED-LIST-695.md. Status when written: run on K d1598ef1 (RED expected).

P1 row 5 (D, addendum 2 1.5): phoenix's Windows restart starts the daemon with `cys daemon start`, never with `cys list`
(a list call that lazily spawned the sibling cysd; under A5 no client starts a daemon).

No daemon, no live pack, no network: cys(), schtasks and the pid lookup are replaced in memory. CYS_PACK_DIR is cleared
before the module loads (a set value would point a pack hook at the live lane).
Run: python3 -I -B cysjavis-pack/bin/tests/test_a4578_a5.py   (exit 0 = all pass)
"""
import importlib.util
import os
import sys
import unittest

os.environ.pop("CYS_PACK_DIR", None)
HERE = os.path.dirname(os.path.abspath(__file__))
PH = os.path.normpath(os.path.join(HERE, "..", "javis_phoenix.py"))
_spec = importlib.util.spec_from_file_location("javis_phoenix_a5", PH)
m = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(m)


class _R:
    def __init__(self, rc=0, out=""):
        self.returncode = rc
        self.stdout = out
        self.stderr = ""


class A5PhoenixWindowsRestart(unittest.TestCase):
    def restart(self, supervisor_state, run_rc):
        """_win_restart_daemon with no daemon pid (no taskkill), a dead old daemon (ping fails at once), the given task
        state and `schtasks /Run` exit code. Returns the cys() argument tuples in call order."""
        calls = []

        def fake_cys(*args, socket=None, timeout=25):
            calls.append(tuple(args))
            return _R(1, "") if args and args[0] == "ping" else _R(0, "")

        saved = (m.cys, m._schtasks_status, m._schtasks, m._win_identify_daemon_pid)
        m.cys = fake_cys
        m._schtasks_status = lambda task, running_pid=None: {"state": supervisor_state}
        m._schtasks = lambda *a, timeout=10: _R(run_rc)
        m._win_identify_daemon_pid = lambda socket: None
        try:
            m._win_restart_daemon(os.path.join(HERE, "a5-no-daemon.sock"), 5)
        finally:
            m.cys, m._schtasks_status, m._schtasks, m._win_identify_daemon_pid = saved
        return calls

    def test_a4578_a5_phoenix_windows_restart_uses_daemon_start_not_list(self):
        for state, run_rc, what in (("unmanaged", 0, "no registered task"), ("managed", 1, "schtasks /Run failed")):
            calls = self.restart(state, run_rc)
            self.assertNotIn(("list",), calls, "%s: phoenix still starts the daemon with `cys list`: %r" % (what, calls))
            self.assertIn(("daemon", "start"), calls, "%s: phoenix does not ask `cys daemon start`: %r" % (what, calls))
        calls = self.restart("managed", 0)
        self.assertNotIn(("daemon", "start"), calls, "a task that ran needs no second start: %r" % (calls,))
        self.assertNotIn(("list",), calls, "a task that ran needs no list call: %r" % (calls,))


class A5M5NothingCountsOnAListStart(unittest.TestCase):
    """P1 revise M5 (round/tickets-0156/HEAD-RULING-A4578-A5-P1-684.md): places that brought the daemon up with a client
    `cys list`, which now refuses with 69. Sweep: round/_evidence/a4578-a5/p1/m5-sweep-7fd31f66.out (population, hits)."""

    def test_a4578_a5_m5_windows_runbook_starts_the_daemon_with_daemon_start(self):
        text = m._render_deploy_runbook_ps1({"master": {"agent": "claude"}})
        starters = [l for l in text.splitlines() if l.strip().startswith("cys list")]
        self.assertEqual(starters, [], "the Windows runbook still starts the daemon with `cys list`")
        self.assertIn("cys daemon start", text, "the Windows runbook does not start the daemon with `cys daemon start`")

    def test_a4578_a5_m5_windows_ci_starts_cysd_without_a_client_list(self):
        path = os.path.join(HERE, "..", "..", "..", ".github", "workflows", "windows-build.yml")
        with open(path, encoding="utf-8") as f:
            yml = f.read()
        smoke = yml.index("--title pty-smoke")
        head = yml[yml.rindex("$cys = Join-Path $dir 'cys.exe'", 0, smoke):smoke]
        # the PTY smoke runs before step T3-1b on the same runner: a direct start, so T3-1b still registers the task itself
        self.assertIn("Start-Process -FilePath $inst.FullName", head, "the PTY smoke starts cysd with a client call")
        pipe = yml.index("Rec 'pipe'")
        before = yml[yml.rindex("\n", 0, yml.rindex("\n", 0, yml.rindex("\n", 0, pipe))):pipe]
        # after T3-1b a direct start too: `cys daemon start` would run the task, and T3's forced stop would make it restart
        self.assertIn("Start-Process -FilePath $inst.FullName", before, "the pipe step after T3-1b starts cysd with a client call")
        self.assertNotIn("@('daemon','start')", before, "the pipe step runs the task, which restarts after T3's forced stop")

    def test_a4578_a5_m5_bootstrap_ping_hint_names_daemon_start(self):
        with open(os.path.join(HERE, "..", "javis_bootstrap.py"), encoding="utf-8") as f:
            line = next(l for l in f.read().splitlines() if l.strip().startswith("STEP.PING:"))
        self.assertIn("cys daemon start", line, "the no-answer hint does not name the starter")
        self.assertNotIn("cys list", line, "the no-answer hint sends the user to `cys list`")


if __name__ == "__main__":
    sys.exit(0 if unittest.main(exit=False, verbosity=2).result.wasSuccessful() else 1)
