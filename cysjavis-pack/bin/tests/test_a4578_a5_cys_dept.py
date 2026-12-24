#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_a4578_a5_cys_dept.py - A4578 A5 part P2: cys-dept waits B(N) for a lane socket and keeps the row of a slow lane.

Rows of A5-RED-LIST-695.md: 14 R-LR-1, 15 R-LR-2, 16 R-LR-3 (the Python half; the Rust half is cysd
a4578_lr3_bn_values_and_override_range), 17 B1 RED 1.
Sources: addendum 1 section 3.4 and repair A70 (B(N) = min(180 x max(1, N), 900) s for N registered departments; a valid
CYS_DEPT_READY_SECS 12..86400 wins; an unreadable registry gives the named 180 s fallback); addendum 2 B1 (a failed or slow
launch keeps the row, prints `lane <n> did not answer in <B(N)> s` and exits 1; reg_remove is gone from that path).

v0.15.5 / K: dept_ready_secs = 12 s, override 12..180; a launch whose daemon does not answer within 120 pings after the
spawn removes its row ("데몬 기동 실패"). R-LR-2 is a CONTROL: every cys-dept wait already judges by a ping of the lane
socket (ready_wait; launch, allocate and create), never by the pid of its own child, so a cysd that loses the startup lock
and exits does not fail the launch while the winner's socket answers. It is green at K and must stay green.

No live daemon, no real pack: the sandbox of test_dept_create_progress.py (scratch HOME; fake cys, cysd and sleep first on
PATH; the fake cys answers a ping from its STUB_PING_OK_FROM-th ping per socket; STUB_CYSD_MODE=dead = a cysd that exits
at once without a socket; with STUB_CYSD_RC its exit code, with STUB_CYSD_SAY one line into cysd.log first).
P2 ruling C5 (HEAD-RULING-A4578-A5-P2-684.md): a cysd that ends at once with a code other than 0 fails the start when one
more ping fails, in launch, allocate and create, instead of after B(N); exit 0 = it handed over, the wait goes on.
P2 ruling C1, cys-dept half: launch writes the login folder it resolved into a row that has none.
    env -u CYS_PACK_DIR python3 -I -B cysjavis-pack/bin/tests/test_a4578_a5_cys_dept.py
"""
import json
import os
import shlex
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_dept_create_progress import DEPT, UP_AT_PING, Sandbox, _read, bash_eval, func_text  # noqa: E402


class DeptReadySecsBN(unittest.TestCase):
    """RED-A5-P2-16 = R-LR-3, Python half (D). dept_ready_secs reads the registry at $REG (cys-dept's own variable) and
    prints B(N); the function is taken out of cys-dept whole and run by bash, as test_dept_create_progress does."""

    @classmethod
    def setUpClass(cls):
        cls.fn = func_text(_read(DEPT), "dept_ready_secs")

    def secs(self, n=None, override=None, unreadable=False):
        d = tempfile.mkdtemp(prefix="a5bn-")
        try:
            reg = os.path.join(d, "depts.json")
            if unreadable:
                with open(reg, "w", encoding="utf-8") as f:
                    f.write('{"depts": {"dept-1": ')
            elif n is not None:
                rows = {"dept-%d" % i: {"socket": os.path.join(d, "cys-dept-dept-%d" % i, "cys.sock")} for i in range(1, n + 1)}
                with open(reg, "w", encoding="utf-8") as f:
                    json.dump({"depts": rows}, f)
            env = {} if override is None else {"CYS_DEPT_READY_SECS": override}
            rc, out, err = bash_eval("set -u\nREG=%s\n%sdept_ready_secs\n" % (shlex.quote(reg), self.fn), env)
            self.assertEqual((rc, err), (0, ""), "dept_ready_secs failed or spoke: %r" % err)
            return out.strip()
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_a4578_lr3_dept_ready_secs_bn(self):
        for n, want in ((0, "180"), (1, "180"), (2, "360"), (5, "900"), (6, "900"), (12, "900")):
            with self.subTest(N=n):
                self.assertEqual(self.secs(n), want)
        self.assertEqual(self.secs(None), "180", "no registry file: N = 0")
        self.assertEqual(self.secs(unreadable=True), "180", "unreadable registry: the named fallback")
        for v, want in (("12", "12"), ("86400", "86400"), ("060", "60"), ("600", "600"), ("181", "181")):
            with self.subTest(override=v):
                self.assertEqual(self.secs(3, v), want)
        for v in ("11", "86401", "", "abc", "-5", "1.5", "0", "99999999999999999999", " 60", "1e2"):
            with self.subTest(override=v):
                self.assertEqual(self.secs(3, v), "540", "%r is no valid override: B(3)" % v)
        self.assertEqual(self.secs(unreadable=True, override="30"), "30", "a valid override wins over the fallback")


class LaunchWaitsBN(unittest.TestCase):
    """Rows 14, 15 and 17: `cys-dept launch` of one lane (N = 1, so B(N) = 180 s = 1800 pings after the spawn)."""

    def test_a4578_lr1_a_slow_daemon_starts_under_bn(self):
        """RED-A5-P2-14 = R-LR-1 (D). The lane socket answers only at the 600th ping: the 120 pings of the check before
        the spawn and 480 after it - past the old 120 after the spawn, well inside B(1) = 1800. The launch succeeds and the
        row stays. K: "데몬 기동 실패" at ping 240, row removed, exit 1."""
        sb = Sandbox(STUB_CYSD_MODE="dead", STUB_PING_OK_FROM="600")
        sb.env.pop("CYS_DEPT_READY_SECS", None)   # the default B(N); the sandbox sets the old 12 s for the old flows
        try:
            rc, out, err = sb.run("launch", "a")
            self.assertEqual(rc, 0, out[-600:] + err[-800:])
            self.assertIn("a", sb.read_reg(), "the row of the slow lane was removed")
            self.assertGreaterEqual(sb.ping_count(), 600, "the launch did not wait for the 600th ping")
        finally:
            sb.cleanup()

    def test_a4578_lr2_the_lock_loser_exits_and_the_waiter_repings_once(self):
        """RED-A5-P2-15 = R-LR-2 (C, control). The cysd this launch starts exits at once (it lost the startup lock to
        another start); the winner's socket answers at ping 130 (the 10th after the spawn). The launch keeps pinging the
        socket after its own child is gone and succeeds; the row stays."""
        sb = Sandbox(STUB_CYSD_MODE="dead", STUB_PING_OK_FROM=UP_AT_PING)
        try:
            rc, out, err = sb.run("launch", "a")
            self.assertEqual(rc, 0, out[-600:] + err[-800:])
            self.assertIn("a", sb.read_reg())
            self.assertGreaterEqual(sb.ping_count(), int(UP_AT_PING), "the waiter stopped when its child exited")
        finally:
            sb.cleanup()

    def test_a4578_b1_r1_a_slow_launch_keeps_the_row_and_says_did_not_answer(self):
        """RED-A5-P2-17 = B1 RED 1 (D). A registered lane whose daemon never answers (budget 12 s by the override, so the
        run stays short): exit 1, the row is still there with its socket, and stderr says `lane a did not answer in 12 s`
        (stderr: the app shows only stderr). K: reg_remove takes the row."""
        sb = Sandbox(STUB_CYSD_MODE="dead", CYS_DEPT_READY_SECS="12")
        try:
            row = {"socket": sb.sock("a"), "pack_dir": os.path.join(sb.home, ".cys", "pack-dept-a"), "role": "dept-master",
                   "cwd": sb.home}
            sb.write_reg({"a": row})
            rc, out, err = sb.run("launch", "a")
            self.assertEqual(rc, 1, out[-600:] + err[-800:])
            self.assertEqual(sb.read_reg().get("a", {}).get("socket"), row["socket"], "the row of the lane that did not answer is gone")
            self.assertIn("lane a did not answer in 12 s", err, err[-800:])
        finally:
            sb.cleanup()


class DiedAtOnce(unittest.TestCase):
    """RED-A5-P2-C5 (D; P2 ruling C5). The cysd a verb starts ends at once with exit 3 (socket path too long, exit 78 of an
    unregistered lane, a refused lock) and writes one line to its log. B(N) is the default (no override: 180 s = 1800 pings
    after the spawn). The verb ends right then: exit 1, the failure line names the exit code and carries the log's last
    line, and at most a few pings follow the check before the spawn (120). K and the P2 code before C5: the verb pings on
    for all of B(N) (since B(N), 3 to 15 minutes; before it, 12 s)."""
    SAY = "[cysd] cysd on the lane socket starts nothing: a5 c5 stub"

    def check(self, verb):
        sb = Sandbox(STUB_CYSD_MODE="dead", STUB_CYSD_RC="3", STUB_CYSD_SAY=self.SAY)
        sb.env.pop("CYS_DEPT_READY_SECS", None)   # the default B(N)
        try:
            if verb == "create":
                sb.seed_catalog("k1", "m1")
            args = {"allocate": ("allocate",), "create": ("create", "k1"), "launch": ("launch", "a")}[verb]
            rc, out, err = sb.run(*args, timeout=900)
            pings = sb.ping_count()
        finally:
            sb.cleanup()
        self.assertEqual(rc, 1, out[-600:] + err[-800:])
        self.assertIn("데몬 기동 실패", err, err[-800:])
        self.assertIn("종료 코드 3", err, "the failure does not name the exit code: " + err[-800:])
        self.assertIn(self.SAY, err, "the failure does not carry the log line: " + err[-800:])
        self.assertLess(pings - 120, 40, "%s pinged on after its cysd ended with exit 3: %d pings" % (verb, pings))
        self.assertNotIn("did not answer in", err, "%s ended at once but says it waited its budget: %s" % (verb, err[-800:]))

    def test_a4578_a5_p2_c5_launch_ends_when_its_cysd_died_at_once(self):
        self.check("launch")

    def test_a4578_a5_p2_c5_allocate_ends_when_its_cysd_died_at_once(self):
        self.check("allocate")

    def test_a4578_a5_p2_c5_create_ends_when_its_cysd_died_at_once(self):
        self.check("create")


class LaunchLoginFolder(unittest.TestCase):
    """RED-A5-P2-C1, cys-dept half (D; P2 ruling C1), with P2-CODE ruling R5. A row without account_dir (older installs:
    launch takes the login folder from the pack seed) gets the folder resolved FROM THE PACK written into it, as launch does
    for cwd, so the lane's own macOS service is rendered with it. A folder that came only from the caller's own
    CYS_ACCOUNT_DIR is used for this start but not written (R5: a wrong login folder that stays is the fault A4578 is
    against). A row that has one keeps it. K: never written. 5b3e62c4 (C1): the caller's CYS_ACCOUNT_DIR is written too."""

    def test_a4578_a5_p2_c1_r5_launch_writes_only_a_login_folder_resolved_from_the_pack(self):
        for env, seed, have, want in ((None, "acct-pack", None, "acct-pack"), ("acct-env", None, None, None),
                                      ("acct-env", "acct-pack", None, None), ("acct-env", None, "acct-row", "acct-row")):
            with self.subTest(caller=env, pack_seed=seed, row_account=have):
                sb = Sandbox(STUB_PING_OK_FROM=UP_AT_PING)
                try:
                    j = lambda n: os.path.join(sb.home, n) if n else None  # noqa: E731
                    sb.env.pop("CYS_ACCOUNT_DIR", None)
                    if env:
                        sb.env["CYS_ACCOUNT_DIR"] = j(env)
                    pack = os.path.join(sb.home, ".cys", "pack-dept-a")
                    if seed:
                        os.makedirs(pack, exist_ok=True)
                        with open(os.path.join(pack, "agents.json"), "w", encoding="utf-8") as f:
                            json.dump({"claude": {"env": {"CLAUDE_CONFIG_DIR": j(seed)}}}, f)
                    row = {"socket": sb.sock("a"), "pack_dir": pack, "role": "dept-master", "cwd": sb.home}
                    if have:
                        row["account_dir"] = j(have)
                    sb.write_reg({"a": row})
                    rc, out, err = sb.run("launch", "a")
                    self.assertEqual(rc, 0, out[-600:] + err[-800:])
                    self.assertEqual(sb.read_reg().get("a", {}).get("account_dir") or None, j(want), err[-800:])
                finally:
                    sb.cleanup()


    def test_a4578_a5_p3_r9_launch_seeds_the_pack_only_with_the_rows_or_the_packs_own_folder(self):
        """RED-A5-P3-R9 (D; P2-FINAL ruling R9, G3). The folder written into the lane pack's agents.json is the row's, else
        the one already in the pack; a folder known only from the caller's CYS_ACCOUNT_DIR is used for this start and
        written nowhere, also when the row names another folder. f3e6d245: verify_lane_account_seed re-seeds the pack with
        the caller's folder."""
        def seeded(pack):
            try:
                with open(os.path.join(pack, "agents.json"), encoding="utf-8") as f:
                    c = json.load(f).get("claude") or {}
            except (OSError, ValueError):
                return None
            env = c.get("env") if isinstance(c.get("env"), dict) else {}
            return env.get("CLAUDE_CONFIG_DIR") or None
        for env, seed, have, want in (("acct-env", None, None, None), ("acct-env", "acct-pack", None, "acct-pack"),
                                      ("acct-env", None, "acct-row", "acct-row"), (None, "acct-pack", None, "acct-pack")):
            with self.subTest(caller=env, pack_seed=seed, row_account=have):
                sb = Sandbox(STUB_PING_OK_FROM=UP_AT_PING)
                try:
                    j = lambda n: os.path.join(sb.home, n) if n else None  # noqa: E731
                    sb.env.pop("CYS_ACCOUNT_DIR", None)
                    if env:
                        sb.env["CYS_ACCOUNT_DIR"] = j(env)
                    pack = os.path.join(sb.home, ".cys", "pack-dept-a")
                    os.makedirs(pack, exist_ok=True)
                    if seed:
                        with open(os.path.join(pack, "agents.json"), "w", encoding="utf-8") as f:
                            json.dump({"claude": {"env": {"CLAUDE_CONFIG_DIR": j(seed)}}}, f)
                    row = {"socket": sb.sock("a"), "pack_dir": pack, "role": "dept-master", "cwd": sb.home}
                    if have:
                        row["account_dir"] = j(have)
                    sb.write_reg({"a": row})
                    rc, out, err = sb.run("launch", "a")
                    self.assertEqual(rc, 0, out[-600:] + err[-800:])
                    self.assertEqual(seeded(pack), j(want), err[-800:])
                finally:
                    sb.cleanup()


class ReapOnlyOwnerDeleted(unittest.TestCase):
    """RED-A5-P3-21 = B1 RED 2 (D; addendum 2 B1, ruling 5 B1). cys-dept reap removes only rows whose owner intent in
    ~/.cys/lane-intent.json is `deleted`: a dead lane with no record (A1: running) or with intent running stays in the
    list (the base watcher starts it again); a dead lane whose owner deleted it goes. f3e6d245 / v0.15.5: every dead row
    is removed (reap DEAD -> reg_remove), the exact removal that ruling 5 B1 no longer reads as an owner's delete."""

    def test_a4578_b1_r2_reap_removes_only_rows_whose_intent_is_deleted(self):
        sb = Sandbox()
        try:
            rows = {n: {"socket": sb.sock(n), "pack_dir": os.path.join(sb.home, ".cys", "pack-dept-" + n),
                        "role": "dept-master"} for n in ("a", "b", "c")}
            sb.write_reg(rows)
            intent = {"version": 1, "lanes": {"b": {"intent": "running", "generation": 1},
                                              "c": {"intent": "deleted", "generation": 2}}}
            with open(os.path.join(sb.home, ".cys", "lane-intent.json"), "w", encoding="utf-8") as f:
                json.dump(intent, f)
            rc, out, err = sb.run("reap")
            self.assertEqual(rc, 0, out[-600:] + err[-800:])
            left = sorted(sb.read_reg())
            self.assertEqual(left, ["a", "b"], "only the owner-deleted dead lane goes: %s\n%s" % (out[-600:], err[-600:]))
        finally:
            sb.cleanup()


if __name__ == "__main__":
    unittest.main()
