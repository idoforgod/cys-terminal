#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_a4578_a5_p5_remove.py - A4578 A5 P5 (HEAD-RULING-A5-P5-697.md), rows 36a to 36d: cys-dept and the owner's delete.

36a down / down-sock: first the owner's intent "deleted", then the stop, then the lane's service, the row last.
36b an intent that cannot be written: plain error, nothing stopped, the row stays (a missing file or record is the writer's case, Rust).
36c a name whose intent is "deleted" and whose row is gone is made anew: "running" is written before the daemon starts (launch,
    allocate, create). With its row still there the delete is under way: refused in one line, nothing written, nothing started (M2).
36e a `cys` older than this tool (0.15.5: no `lane-intent`; its answer measured 2026-12-17) loses no delete: `down` goes on as there,
    with one warning. Only that one sign counts: exit 2 AND clap's own text; exit 2 with another text stops the delete.
36d a create that fails rolls its own new row back as "rollback"; a row that was there before gets no word.
No live daemon, no launchctl: the sandbox of test_dept_create_progress.py; `cys lane-intent <lane> <word>` is a stand-in here.
    env -u CYS_PACK_DIR python3 -I -B cysjavis-pack/bin/tests/test_a4578_a5_p5_remove.py
"""
import json
import os
import subprocess
import sys
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_dept_create_progress import DEPT, UP_AT_PING, Sandbox, _read, _write_exec, bash_eval, func_text  # noqa: E402

CYS = r'''#!/bin/bash
# stand-in: notes each lane-intent call in the order of events, with "row" = the lane is still in the list; DENY = it cannot write
if [ "$1" = lane-intent ]; then
  r=gone; grep -q "\"$2\": *{" "$CYS_DEPTS_JSON" && r=there
  if [ -e "@T@/exit2" ]; then cat "@T@/exit2" >&2; exit 2; fi
  if [ -e "@T@/deny" ]; then echo "lane-intent.json cannot be written" >&2; exit 1; fi
  echo "intent $2 $3 row=$r" >> "@T@/events"
  if [ "$3" = service-off ] && [ -e "@T@/svcfail" ]; then echo "com.cysjavis.cysd.$2 is still in launchd" >&2; exit 1; fi
  exit 0
fi
if [ "$1" = identify ] && [ -f "@T@/pid" ]; then echo "{\"daemon_pid\": $(cat "@T@/pid")}"; exit 0; fi
exec "@T@/cys.real" "$@"
'''


class Box(Sandbox):
    def __init__(self, **env):
        super().__init__(**env)
        b = os.path.join(self.home, ".local", "bin")
        os.rename(os.path.join(b, "cys"), os.path.join(self.tmp, "cys.real"))
        _write_exec(os.path.join(b, "cys"), CYS.replace("@T@", self.tmp))
        _write_exec(os.path.join(b, "sleep"), "#!/bin/sh\nexec /bin/sleep 0.02\n")
        self.daemon = None

    def rows(self, *names):
        self.write_reg({n: {"socket": self.sock(n), "pack_dir": os.path.join(self.home, ".cys", "pack-dept-" + n),
                            "role": "dept-master", "cwd": self.home} for n in names})

    def intents(self, **words):
        with open(os.path.join(self.home, ".cys", "lane-intent.json"), "w", encoding="utf-8") as f:
            json.dump({"version": 1, "lanes": {n.replace("_", "-"): {"intent": w, "generation": 3} for n, w in words.items()}}, f)

    def start_daemon(self):
        """A process that notes its stop: `kill` (TERM) ends it, as it ends a cysd."""
        self.daemon = subprocess.Popen(["/bin/sh", "-c", "trap 'echo stopped >> \"%s/events\"; exit 0' TERM; echo up; "
                                        "while :; do /bin/sleep 0.05; done" % self.tmp], stdout=subprocess.PIPE)
        self.daemon.stdout.readline()
        with open(os.path.join(self.tmp, "pid"), "w", encoding="utf-8") as f:
            f.write(str(self.daemon.pid))

    def events(self):
        p = os.path.join(self.tmp, "events")
        return _read(p).splitlines() if os.path.exists(p) else []

    def cleanup(self):
        if self.daemon:
            self.daemon.kill()
            self.daemon.wait()
            self.daemon.stdout.close()
        super().cleanup()


class Case(unittest.TestCase):
    def box(self, **env):
        b = Box(**env)
        self.addCleanup(b.cleanup)
        return b


class OwnersDelete(Case):
    def test_a4578_c3_dept_down_writes_deleted_intent_first_then_bootout_and_plist_removal(self):
        for verb in ("down", "down-sock"):
            with self.subTest(verb):
                b = self.box()
                b.rows("a", "b")
                b.start_daemon()
                rc, out, err = b.run(verb, "a" if verb == "down" else b.sock("a"))
                self.assertEqual(rc, 0, out[-600:] + err[-800:])
                ev = b.events()
                self.assertIn("stopped", ev, "CONTROL: the daemon was not stopped")
                self.assertEqual(ev[0], "intent a deleted row=there", "no owner intent was written before the stop: %s" % ev)
                self.assertEqual(ev[1:], ["stopped", "intent a service-off row=there"], "then the stop, the service, and the row last")
                self.assertEqual(sorted(b.read_reg()), ["b"], "the row")

    def test_a4578_c3_an_intent_that_cannot_be_written_stops_nothing(self):
        for verb in ("down", "down-sock"):
            with self.subTest(verb):
                b = self.box()
                b.rows("a")
                b.start_daemon()
                open(os.path.join(b.tmp, "deny"), "w").close()
                rc, out, err = b.run(verb, "a" if verb == "down" else b.sock("a"))
                self.assertEqual(b.events(), [], "the daemon was stopped although the owner's delete was not recorded")
                self.assertIsNone(b.daemon.poll(), "the daemon is gone")
                self.assertNotEqual(rc, 0, "exit 0 for a delete that did not happen")
                self.assertEqual(sorted(b.read_reg()), ["a"], "the row went")
                self.assertNotIn("tombstone --dept", b.read_calls(), "a tombstone was written")
                self.assertIn("nothing was stopped", err, "the line does not say that nothing happened")


    def test_a4578_c3_an_older_cys_without_the_verb_loses_no_delete(self):
        old = "error: unrecognized subcommand 'lane-intent'\n\n  tip: some similar subcommands exist: 'learn-checkpoint', 'boot-intent'\n\nUsage: cys [OPTIONS] <COMMAND>\n"
        for text, goes in ((old, True), ("error: the following required arguments were not provided:\n  <WORD>\n", False)):
            for verb in ("down", "down-sock"):
                with self.subTest(verb, goes=goes):
                    b = self.box()
                    b.rows("a", "b")
                    b.start_daemon()
                    with open(os.path.join(b.tmp, "exit2"), "w", encoding="utf-8") as f:
                        f.write(text)
                    rc, out, err = b.run(verb, "a" if verb == "down" else b.sock("a"))
                    if goes:
                        self.assertEqual((rc, b.events(), sorted(b.read_reg())), (0, ["stopped"], ["b"]), "an older cys: the owner's delete was refused\n" + err[-600:])
                        self.assertEqual(len([l for l in err.splitlines() if "older than this tool" in l]), 1, "one warning: " + err[-600:])
                        self.assertNotIn("unrecognized", err)
                    else:
                        self.assertEqual((b.events(), sorted(b.read_reg())), ([], ["a", "b"]), "exit 2 for another reason: the daemon was stopped")
                        self.assertNotEqual(rc, 0)
                        self.assertIn("required arguments", err, "the reason is not shown")


class MadeAnew(Case):
    def start(self, verb, b):
        if verb == "create":
            b.seed_catalog("k1", "m1")
            return b.run("create", "k1")
        return b.run(*(("launch", "dept-1") if verb == "launch" else ("allocate",)))

    def test_a4578_c3_an_owner_start_of_a_deleted_name_sets_running_again(self):
        for verb in ("launch", "allocate", "create"):
            with self.subTest(verb):
                b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
                b.write_reg({})
                b.intents(dept_1="deleted")
                rc, out, err = self.start(verb, b)
                self.assertEqual(rc, 0, out[-600:] + err[-800:])
                self.assertTrue(b.spawned("dept-1"), "CONTROL: no daemon was started")
                words = [e.split(" row=")[0] for e in b.events()]
                self.assertEqual(words, ["intent dept-1 running"], "the name stays deleted: its daemon will refuse to start")

    def test_a4578_c3_a_start_while_the_delete_still_runs_is_refused(self):
        b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
        b.rows("a")
        b.intents(a="deleted")
        rc, out, err = b.run("launch", "a")
        self.assertFalse(b.spawned("a"), "a launch went on while the owner's delete still runs")
        self.assertEqual(b.events(), [], "his delete was written over")
        self.assertEqual(len([l for l in err.splitlines() if "is being deleted" in l]), 1, err[-600:])
        self.assertIn("delete it once more", err, "a delete that was cut off has no way out in the line")   # review round 1, F-H
        self.assertNotEqual(rc, 0)
        self.assertNotIn("tombstone --dept --remove", b.read_calls(), "a tombstone was cleared")

    def test_a4578_c3_control_other_starts_write_no_word(self):
        for what, words in (("no file", None), ("running", {"a": "running"})):
            with self.subTest(what):
                b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
                b.rows("a")
                if words:
                    b.intents(**words)
                rc, out, err = b.run("launch", "a")
                self.assertEqual((rc, b.events()), (0, []), out[-600:] + err[-800:])
                self.assertTrue(b.spawned("a"))


class FailedCreate(Case):
    def test_a4578_c3_a_failed_create_is_no_owner_delete(self):
        b = self.box(STUB_CYSD_MODE="dead")
        b.write_reg({})
        rc, out, err = b.run("allocate")
        self.assertEqual((rc, b.read_reg()), (1, {}), "CONTROL: the create failed and its row is gone: " + err[-600:])
        self.assertEqual([e.split(" row=")[0] for e in b.events()], ["intent dept-1 rollback"], "the failed create left no record")
        self.assertEqual(b.events(), ["intent dept-1 rollback row=there"], "the name was free before the rollback was written")   # F-3

    def test_a4578_c3_control_a_row_that_was_there_gets_no_word(self):
        b = self.box(STUB_CYSD_MODE="dead")
        b.seed_catalog("k1", "m1")
        b.seed_entry("dept-1", "m1", 500)
        rc, out, err = b.run("create", "k1")
        self.assertNotEqual(rc, 0, "CONTROL: the create failed")
        self.assertEqual(b.events(), [], "a failed create spoke for the owner about a department that was there")


class ReviewRound1(Case):
    """HEAD-RULING-A5-P5-R1-697.md (38a61c4e): F-1, F-2a, F-2b, F-5b, F-m1; F-3 and F-H stand in the rows above."""

    def test_a4578_p5r1_f1_an_automatic_start_or_a_rotate_never_writes_running(self):
        fn = func_text(_read(DEPT), "lane_made_anew")
        rig = "set -eu\nlane_intent(){ echo deleted; }\nreg_names(){ :; }\nlane_word(){ echo \"WORD $2\"; }\n" + fn
        for what, env, want in (("automatic", "_lane_auto='2 x'; _CYS_ROTATE_SELF=0", (1, "")), ("rotate", "_lane_auto=; _CYS_ROTATE_SELF=1", (1, "")),
                                ("CONTROL: the owner", "_lane_auto=; _CYS_ROTATE_SELF=0", (0, "WORD running\n"))):
            with self.subTest(what):
                rc, out, err = bash_eval(rig + env + "\nlane_made_anew a || exit 1\n")
                self.assertEqual((rc, out), want, "%s: 'running' was written over the owner's delete: %s" % (what, err[-300:]))

    def test_a4578_p5r1_f2a_create_does_not_answer_reused_for_a_name_that_is_being_deleted(self):
        for what, age, live in (("up", 500, True), ("booting", 1, False), ("dead", 500, False)):
            with self.subTest(what):
                b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
                b.seed_catalog("k1", "m1")
                b.seed_entry("dept-1", "m1", age, live_sock=live)
                b.intents(dept_1="deleted")
                rc, out, err = b.run("create", "k1")
                self.assertEqual((rc != 0, out), (True, ""), "%s: create answered 'reused' for a department that is being deleted: %s" % (what, err[-300:]))
                self.assertIn("is being deleted", err)
                self.assertEqual(b.events(), [])

    def test_a4578_p5r1_f2b_a_failed_start_never_takes_down_a_department_that_was_there(self):
        b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
        b.seed_catalog("k1", "m1")
        b.seed_entry("dept-1", "m1", 500)
        with open(os.path.join(b.home, ".cys", "pack", "agents.json"), "w", encoding="utf-8") as f:
            f.write("{ broken")   # the account seed fails after the daemon is up
        mine = os.path.join(b.tmp, "cysd.pid")   # the daemon of this call stays up until somebody ends it
        _write_exec(os.path.join(b.home, ".local", "bin", "cysd"), "#!/bin/sh\necho $$ > '%s'\nexec /bin/sleep 120\n" % mine)
        rc, out, err = b.run("create", "k1")
        self.assertTrue(os.path.exists(mine), "CONTROL: this call started no daemon")
        with open(mine, encoding="utf-8") as f:
            pid = f.read().strip()
        end = time.time() + 5   # no `ps`: the build slot's sandbox forbids it
        while time.time() < end:  # wallclock: guard cys-dept reaps the daemon it started before it exits (cleanup_owned_dept_spawn: graceful_kill + wait); 5 s only ends a wrong product
            try:
                os.kill(int(pid), 0)
            except ProcessLookupError:
                break
            time.sleep(0.05)
        else:
            os.kill(int(pid), 9)
            self.fail("the daemon that this call started still runs")
        self.assertEqual(rc, 6, "CONTROL: the account seed failed: " + err[-600:])
        self.assertEqual(sorted(b.read_reg()), ["dept-1"], "a failed start removed a department that was there before")
        self.assertNotIn("tombstone --dept -- dept-1", b.read_calls(), "it has a tombstone now")
        self.assertEqual(b.events(), [])

    def test_a4578_p5r1_f5b_a_service_that_stays_is_said_in_the_last_line(self):
        for verb in ("down", "down-sock"):
            with self.subTest(verb):
                b = self.box()
                b.rows("a", "b")
                open(os.path.join(b.tmp, "svcfail"), "w").close()
                rc, out, err = b.run(verb, "a" if verb == "down" else b.sock("a"))
                last = [l for l in out.splitlines() if l.strip()][-1]
                self.assertNotIn("완료", last, "the last line says done although the service is still there")
                self.assertIn("could not be taken out (reason above); Javis tries again at its next start", last, "the last line promises more than is known")   # X2
                self.assertRegex(last, r"\ba\b.*Javis tries|Javis tries.*\ba\b", "the lane is not named")
                self.assertIn("is still in launchd", err, "the reason does not stand above")
                self.assertEqual((rc, sorted(b.read_reg())), (0, ["b"]))

    def test_a4578_p5r2_x1_a_failed_new_create_is_taken_down_once(self):
        """Review round 2, X1. acc6a43a: the explicit `down`, then the EXIT trap's: the second one could hit a name given away in between."""
        b = self.box(STUB_PING_OK_FROM=UP_AT_PING)
        b.seed_catalog("k1", "m1")
        b.write_reg({})
        with open(os.path.join(b.home, ".cys", "pack", "agents.json"), "w", encoding="utf-8") as f:
            f.write("{ broken")   # the account seed fails after the daemon is up
        rc, out, err = b.run("create", "k1")
        self.assertEqual((rc, b.read_reg()), (6, {}), "CONTROL: the seed failed and the new row is gone: " + err[-600:])
        self.assertEqual([e.split(" row=")[0] for e in b.events()], ["intent dept-1 rollback", "intent dept-1 service-off"], "a failed create was taken down twice")
        self.assertEqual(b.read_calls().count("tombstone --dept -- dept-1"), 1, "one tombstone")

    def test_a4578_p5r1_fm1_another_unknown_command_is_not_an_older_cys(self):
        b = self.box()
        b.rows("a")
        b.start_daemon()
        with open(os.path.join(b.tmp, "exit2"), "w", encoding="utf-8") as f:
            f.write("error: unrecognized subcommand 'something-else'\n")
        rc, out, err = b.run("down", "a")
        self.assertEqual((b.events(), sorted(b.read_reg())), ([], ["a"]), "another unknown command passed for an older cys")
        self.assertNotEqual(rc, 0)


if __name__ == "__main__":
    unittest.main()
