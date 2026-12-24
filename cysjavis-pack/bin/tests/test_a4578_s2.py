#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_a4578_s2.py - A4578 S2, the Python half (HEAD-RULING-S2-DESIGN-697.md, c51e1fb1): row 8.

8  phoenix takes the same record of a role as `cys restore` (src/bin/cys/a4578_s2_tests.rs reads the same file), in either order, and counts
   one start per role.
m0 (HEAD 707 on S2-M0-LOCK-FACTS-708): a restore's silent wait for another start's launch lock, then one boot, stays inside
   phoenix's stall window on both ways; `cys restore` exit 75 (busy) ends phoenix's run as LEASE_HELD: no retry, no fresh start.
Review 2 (codex 700 r2, HEAD 707 on S2-R2-CODEX-PLAN-708.md): the per-role line of `cys restore` and phoenix's use of it (M3, M4, M5, D3).
Rows 9 and 10 (the notices) left this file: S2b rewrites them with two lanes and the real tools (HEAD-RULING-S2-NOTICES-697.md point 13).
No daemon, scratch HOME.   env -u CYS_PACK_DIR python3 -I -B cysjavis-pack/bin/tests/test_a4578_s2.py
"""
import importlib.util
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
HOME = tempfile.mkdtemp(prefix="s2-")
os.environ.update({"HOME": HOME, "PHOENIX_FORBID_LIVE": "1"})
for _k in ("CYS_PACK_DIR", "CYS_SOCKET", "JAVIS_ROOT", "CYS_ROLE"):
    os.environ.pop(_k, None)
sys.path.insert(0, BIN)
_spec = importlib.util.spec_from_file_location("phx_s2", os.path.join(BIN, "javis_phoenix.py"))
ph = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ph)
PACK = os.path.join(HOME, ".cys", "pack-dept-d1")
REPO = os.path.dirname(os.path.dirname(BIN))


def tearDownModule():
    shutil.rmtree(HOME, ignore_errors=True)


class SameAnswer(unittest.TestCase):
    def test_a4578_s2_phoenix_gives_the_same_answer_as_cys_restore(self):
        with open(os.path.join(HERE, "fixtures", "a4578_s2_records.json"), encoding="utf-8") as f:
            cases = json.load(f)["cases"]
        # D1 (HEAD 707, after S2-GREEN-RED-708.md): the registered folder is gone. Here only, not in the shared file (cys.rs reads that one at
        # compile time). cys.rs, by reading: lane_folder keeps a registered folder only if it is a folder, else home; so the record at home is
        # the lane's own and is taken in either order. phoenix must agree.
        cases.append({"name": "D1: the registered folder is gone, so home is the lane's own folder, as in cys.rs", "registered": "@HOME@/gone",
                      "entries": [{"role": "overseer", "agent": "claude", "cwd": "@HOME@/gone", "session_id": "in-gone"},
                                  {"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "at-home"}],
                      "want": {"overseer": ["at-home", "@HOME@"]}})
        os.makedirs(os.path.join(HOME, ".cys"), exist_ok=True)
        ph.live_role_surfaces = lambda s: {}
        ph.get_boot_epoch = lambda s: None
        for n, case in enumerate(cases):
            for back in (False, True):
                with self.subTest(case["name"], reversed=back):
                    sock = os.path.join(HOME, "lane-%d-%s" % (n, back), "cys.sock")
                    os.makedirs(os.path.dirname(sock))
                    with open(os.path.join(HOME, ".cys", "depts.json"), "w", encoding="utf-8") as f:
                        json.dump({"depts": {"d1": {"socket": sock, "pack_dir": PACK, "cwd": case.get("registered", "@HOME@").replace("@HOME@", HOME)}}}, f)
                    entries = json.loads(json.dumps(case["entries"]).replace("@HOME@", HOME).replace("@PACK@", PACK))
                    entries = entries[::-1] if back else entries
                    topo = {"schema_version": 2, "tombstones_rev": 0, "tombstones": [], "updated_at": 1, "entries": entries}
                    with open(os.path.join(os.path.dirname(sock), "topology.json"), "w", encoding="utf-8") as f:
                        json.dump(topo, f)
                    roster = ph._desired_view(sock)[0]
                    got = {r: (roster.get(r) or {}).get("session_id") for r in case["want"]}
                    self.assertEqual(got, {r: w[0] for r, w in case["want"].items()}, "phoenix takes another record than cys restore")
                    self.assertEqual(ph.restore_workload_units(topo, {}), len(case["want"]), "the time budget counts a role twice")


def _fn_body(src, name):
    i = src.index("fn %s(" % name)
    j = src.find("\nfn ", i + 1)
    return src[i:j if j > 0 else len(src)]


class LockWait(unittest.TestCase):
    def test_a4578_s2_m0_a_silent_lock_wait_stays_inside_the_stall_window(self):
        """Every lock wait of a restore (fresh way: run_launch_agent_opts; in-seat way: run_restore) plus one boot fits phoenix's window
        for a silent `cys restore`. 8efea8fe: the fresh way waits 48 ticks (120 s); with one boot (47 s) that passes the 90 s window."""
        src = open(os.path.join(REPO, "src", "bin", "cys.rs"), encoding="utf-8").read()
        const = {k: int(v) for k, v in re.findall(r"const ([A-Z_]+): u64 = (\d+);", src)}
        tick = const["BUDGET_TICK_MS"] / 1000.0
        four = int(re.search(r"launch_lock_within\((\d+)\)", _fn_body(src, "acquire_launch_lock")).group(1))
        waits = []
        for way in ("run_launch_agent_opts", "run_restore"):
            body = _fn_body(src, way)
            ticks = [int(t) if t.isdigit() else const[t] for t in re.findall(r"launch_lock_within\((\w+)\)", body)]
            ticks += [four] * body.count("acquire_launch_lock()")
            self.assertTrue(ticks, "CONTROL: %s takes no launch lock" % way)
            waits.append((way, max(ticks) * tick))
        window, why = ph.restore_stall_window_s()
        sys.path.insert(0, BIN)
        import javis_budget as B
        boot = B.restore_boot_once_worst_s()
        for way, wait in waits:
            self.assertLessEqual(wait + boot, window, "%s: a %d s silent lock wait + one boot (%d s) passes phoenix's stall window (%d s, %s)"
                                 % (way, wait, boot, window, why))


class Busy(unittest.TestCase):
    def test_a4578_s2_m0_phoenix_ends_as_lease_held_when_cys_restore_is_busy(self):
        """`cys restore` exit 75 = another start holds a seat's launch lock and raises it: no further `cys restore`, no fresh start, the run
        ends as LEASE_HELD (exit 0; the daemon re-checks once). 8efea8fe: three more runs of `cys restore`, then the fresh start."""
        td = tempfile.mkdtemp(prefix="s2b-", dir=HOME)
        sock = os.path.join(td, "d.sock")
        live = {"worker-s2": [{"surface": "surface:9", "exited": True}]}
        runs, fresh = [], []

        def production(socket, need, include_master=False, units=None, hang_suspected=False):
            runs.append(list(need))
            return {"backend": "production(cys restore)", "rc": 75, "timeout_s": 128, "units": 1, "stall_s": 128, "stalled": False,
                    "out": "· worker-s2: busy - another start holds the launch lock (60 s waited); not started, try again later",
                    "fresh_observed": []}

        def fresh_start(socket, role, agent, cwd=None, config_dir=None):
            fresh.append(role)
            return {"rc": 0, "out": "fixture fresh start"}

        reap = SimpleNamespace(returncode=0, stdout=json.dumps({"surface_id": 9, "outcome": "deferred", "reason": "grace_not_elapsed"}), stderr="")
        patches = {"CYS": "/nonexistent-s2-cys", "cys": mock.Mock(return_value=reap), "get_boot_epoch": lambda s: "s2",
                   "live_role_surfaces": lambda s: live, "_LAST_LIVENESS_KNOWN": True,
                   "observe_and_persist_roster": lambda s: ({"worker-s2": {"role": "worker-s2", "session_id": "s2-session"}}, set()),
                   "_restore_units_now": lambda *a, **k: 1, "spawn_production": production, "spawn_fresh_production": fresh_start,
                   "SPAWN_SETTLE": 0, "SPAWN_BACKOFF": 0, "stage_ready": lambda *a: (True, "fixture"),
                   "stage_observe_session": lambda *a, **k: ("s2-session", "fixture"), "stage_reinject": lambda *a: (True, "fixture"),
                   "stage_g2_ack": lambda *a: (True, "fixture"), "_recovered_provenance": lambda p: None}
        with mock.patch.multiple(ph, **patches):
            result = ph.run_restore(sock, ticket="s2-busy", stub=False, no_breaker=True, print_result=False)
        self.assertEqual(fresh, [], "a fresh start after `cys restore` said busy: %r" % fresh)
        self.assertEqual(len(runs), 1, "`cys restore` ran %d times after it said busy" % len(runs))
        self.assertEqual(result.get("phoenix_restore"), "LEASE_HELD", "the run did not end as LEASE_HELD: %r" % result)
        self.assertEqual(ph.restore_exit_code(result), 0, "phoenix's exit is not 0 (LEASE_HELD)")


class Review2(unittest.TestCase):
    """Review 2 (codex 700 r2; HEAD 707 on S2-R2-CODEX-PLAN-708.md, 3ea660a4): `cys restore` prints one line per role it leaves alone or
    cannot say, `[restore] role=<role> outcome=<word>`; phoenix reads it from the run's whole streams. The real spawn_production, a fake `cys`."""

    def _run(self, tag, roster, answers, alive_after, sock=None):
        """phoenix's run_restore over `roster` (role -> record). The k-th `cys restore` gives answers[k] = (rc, stdout), the last one repeats;
        from the first on, the roles in `alive_after` are alive. Any other `cys` call gets the reaper's 'deferred'.
        -> (result, runs of `cys restore`, fresh starts [(role, folder)], stages {"ready": [...], "reinject": [...]}). `sock`: the same journal again."""
        sock = sock or os.path.join(tempfile.mkdtemp(prefix=tag, dir=HOME), "d.sock")
        runs, fresh, stages = [], [], {"ready": [], "reinject": []}
        reap = SimpleNamespace(returncode=0, stdout=json.dumps({"surface_id": 9, "outcome": "deferred", "reason": "grace_not_elapsed"}), stderr="")

        def cys(*args, **kw):
            if args[:1] != ("restore",):
                return reap
            rc, out = answers[min(len(runs), len(answers) - 1)]
            runs.append(args)
            return SimpleNamespace(returncode=rc, stdout=out, stderr="", stderr_raw="")

        def live(socket):
            up = set(alive_after) if runs else set()
            return {r: [{"surface": "surface:%d" % (11 + n), "exited": r not in up}] for n, r in enumerate(roster)}

        def fresh_start(socket, role, agent, cwd=None, config_dir=None):
            fresh.append((role, (cwd or "").replace(HOME, "@HOME@")))
            return {"rc": 0, "out": "fixture fresh start"}

        def stage(name):
            def run(socket, role, surface, stub):
                stages[name].append(role)
                return True, "fixture"
            return run

        patches = {"CYS": "/nonexistent-s2-cys", "cys": cys, "get_boot_epoch": lambda s: "s2r2", "live_role_surfaces": live,
                   "_LAST_LIVENESS_KNOWN": True, "observe_and_persist_roster": lambda s: (dict(roster), set()),
                   "_restore_units_now": lambda *a, **k: len(roster), "spawn_fresh_production": fresh_start, "SPAWN_SETTLE": 0,
                   "SPAWN_BACKOFF": 0, "stage_ready": stage("ready"), "stage_observe_session": lambda *a, **k: ("s2-session", "fixture"),
                   "stage_reinject": stage("reinject"), "stage_g2_ack": lambda *a: (True, "fixture"), "_recovered_provenance": lambda p: None,
                   # the seat's resume evidence comes from the daemon, which this rig is not (job a5-s2-r2: every role came out unverified)
                   "_d1_resume_verdict": lambda *a, **k: ("verified", "fixture")}
        with mock.patch.multiple(ph, **patches):
            result = ph.run_restore(sock, ticket=tag, stub=False, no_breaker=True, print_result=False)
        return result, runs, fresh, stages

    @staticmethod
    def _roster(*roles):
        return {r: {"role": r, "session_id": "s2-session"} for r in roles}

    def test_a4578_s2_r2_the_line_cys_restore_prints_is_the_line_phoenix_reads(self):
        """The format cys.rs restore_outcome prints is the one phoenix's restore_outcomes reads, and run_restore says busy and unknown on both
        ways (in-seat and fresh). 1a7a6f58: no such line."""
        src = open(os.path.join(REPO, "src", "bin", "cys.rs"), encoding="utf-8").read()
        self.assertTrue("fn restore_outcome(" in src, "cys.rs has no fn restore_outcome: `cys restore` prints no per-role line")
        fmt = re.search(r'println!\("(\[restore\][^"]*)"\)', _fn_body(src, "restore_outcome"))
        self.assertTrue(fmt, "restore_outcome prints no `[restore]` line")
        line = fmt.group(1).replace("{role}", "worker-b").replace("{word}", "busy")
        self.assertEqual(ph.restore_outcomes("noise\n%s\nmore noise\n" % line), {"worker-b": "busy"}, "phoenix does not read %r" % line)
        body = _fn_body(src, "run_restore")
        for word in ("busy", "unknown"):
            self.assertEqual(body.count('restore_outcome(role, "%s")' % word), 2, "run_restore does not say %s on both ways" % word)

    def test_a4578_s2_r2_the_fresh_start_asks_for_the_folder_cys_restore_decides(self):
        """codex M3: phoenix's fresh start (poison fallback) asks for the folder `cys restore` decides from the same records (tests/fixtures
        two_foreign: the registered one; a gone folder: the registered one). 1a7a6f58: phoenix keeps the chosen record's own folder."""
        with open(os.path.join(HERE, "fixtures", "a4578_s2_records.json"), encoding="utf-8") as f:
            two = json.load(f)["two_foreign"]
        for d in ("project", "other", ".cys"):   # .cys: the depts.json below (job a5-s2-r2: missing, the row never ran)
            os.makedirs(os.path.join(HOME, d), exist_ok=True)
        cases = [("two foreign records", two["entries"], two["want_folder"]),
                 ("a gone folder", [{"role": "worker", "agent": "claude", "cwd": "@HOME@/gone", "session_id": "w1"}], "@HOME@")]
        for n, (name, entries, want) in enumerate(cases):
            with self.subTest(name):
                sock = os.path.join(HOME, "r2f-%d" % n, "cys.sock")
                os.makedirs(os.path.dirname(sock), exist_ok=True)
                with open(os.path.join(HOME, ".cys", "depts.json"), "w", encoding="utf-8") as f:
                    json.dump({"depts": {"d1": {"socket": sock, "pack_dir": PACK, "cwd": HOME}}}, f)
                records = [{k: v for k, v in e.items() if k != "agent"} for e in json.loads(json.dumps(entries).replace("@HOME@", HOME))]
                roster = {e["role"]: e for e in ph.one_record_per_role(records, sock)}
                result, runs, fresh, stages = self._run("s2r2f%d" % n, roster, [(1, "")], set())
                self.assertEqual(fresh, [(e, want) for e in roster], "%s: the fresh start asks for another folder than `cys restore` decides" % name)

    def test_a4578_s2_r2_a_busy_role_gets_no_fresh_start_over_the_whole_budget(self):
        """codex M5: worker-a fails on every attempt, worker-b is busy on every attempt (`cys restore` exit 1 for the failure, the busy role
        in its line). worker-a drives the retries and gets the fresh start; worker-b gets neither, is listed held off, and the run keeps exit 1.
        1a7a6f58: worker-b stays in the retries and gets a fresh start without its conversation."""
        roster = self._roster("worker-a", "worker-b")
        result, runs, fresh, stages = self._run("s2r2b", roster, [(1, "[restore] role=worker-b outcome=busy\n")], set())
        self.assertEqual([r for r, _ in fresh], ["worker-a"], "a fresh start of a role `cys restore` said busy")
        self.assertEqual(len(runs), 1 + ph.SPAWN_RETRIES, "worker-a's attempts: %d runs of `cys restore`" % len(runs))
        self.assertEqual(result.get("held_off"), {"worker-b": "busy"}, "the result does not list the busy role: %r" % result.get("held_off"))
        self.assertEqual(ph.restore_exit_code(result), 1, "a real failure (worker-a) must keep exit 1: %r" % result.get("phoenix_restore"))
        # A7135 C: held = an agy seat whose own conversation did not start: no second run, no fresh start (another conversation), listed
        said = [(0, "[restore] role=reviewer-gemini outcome=held\n")]
        result, runs, fresh, stages = self._run("a7135c", self._roster("reviewer-gemini"), said, set())
        self.assertEqual((len(runs), fresh), (1, []), "runs of `cys restore` and fresh starts of a held seat")
        self.assertEqual(result.get("held_off"), {"reviewer-gemini": "held"}, "the result does not list the held role")

    def test_a4578_s2_r2_refused_and_unknown_peers_get_their_checks_when_one_is_busy(self):
        """codex M4 + head D3: `cys restore` exit 75 with worker-a started (its directive refused, 90), worker-c started with an unknown
        write (91) and worker-b busy. worker-a and worker-c get their checks; worker-a is reinjected, worker-c is not (91 is observed, never
        replayed); worker-b is held off; one run, no fresh start, LEASE_HELD (exit 0: the daemon's one re-check).
        1a7a6f58: exit 75 ends the run before any check."""
        roster = self._roster("worker-a", "worker-b", "worker-c")
        out = "[restore] role=worker-b outcome=busy\n[restore] role=worker-c outcome=unknown\n"
        result, runs, fresh, stages = self._run("s2r2r", roster, [(75, out)], {"worker-a", "worker-c"})
        self.assertEqual(stages["reinject"], ["worker-a"], "the reinjection of the peers, when another role was busy")
        self.assertEqual(stages["ready"], ["worker-a", "worker-c"], "the readiness checks of the peers, when another role was busy")
        self.assertEqual((len(runs), fresh), (1, []), "runs of `cys restore` and fresh starts after a busy role")
        self.assertEqual(result.get("held_off"), {"worker-b": "busy"}, "the result does not list the busy role")
        self.assertEqual(result.get("phoenix_restore"), "LEASE_HELD", "the run with a busy role left did not end as LEASE_HELD")
        self.assertEqual(ph.restore_exit_code(result), 0, "phoenix's exit is not 0 (LEASE_HELD)")


    def test_a4578_s2_m1_a_busy_role_with_a_live_empty_shell_is_tried_again_by_the_next_restore(self):
        """codex r3 M1 (HEAD-RULING-S2-M1-FIX-GO-712.md): `cys restore` says worker-b busy (exit 75, nothing typed) while its seat's shell
        is alive and empty. The journal keeps no spawn mark for it, and the next restore of the same ticket and epoch runs `cys restore`
        for it again. 980208e6: the alive check marks it spawned, the journal keeps the mark, the next restore never tries it."""
        roster, sock = self._roster("worker-b"), os.path.join(tempfile.mkdtemp(prefix="s2m1", dir=HOME), "d.sock")
        result, runs, fresh, stages = self._run("s2m1", roster, [(75, "[restore] role=worker-b outcome=busy\n")], {"worker-b"}, sock)
        self.assertEqual((len(runs), result.get("held_off")), (1, {"worker-b": "busy"}), "the first restore: one run, worker-b held off")
        spawn = ph.load_journal(sock, "s2m1").get("roles", {}).get("worker-b", {}).get("stages", {}).get("spawn", {})
        self.assertFalse(spawn.get("done"), "the busy role is marked spawned in the journal: %r" % spawn)
        result, runs, fresh, stages = self._run("s2m1", roster, [(0, "")], {"worker-b"}, sock)
        self.assertEqual(len(runs), 1, "the next restore of the same ticket did not try the busy role again")


if __name__ == "__main__":
    unittest.main()
