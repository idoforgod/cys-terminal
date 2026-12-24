#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_a4578_a5_f_launch.py - A4578 A5, review round 1 of P1-P3 (HEAD-RULING-A5-P123-R1-697.md), rows F5 and F8: cys-dept launch.

F5  the row's login folder wins over an inherited CYS_ACCOUNT_DIR: for the daemon that is started and in the last line (acct=).
F8  a launch by the base watcher (CYS_LANE_AUTO="<generation> <file of the department tombstones>") starts nothing when the owner
    stopped or deleted the department, or made a new one of that name, after the watcher's own last check - looked at first and
    again right before the spawn. It adds no row and clears no tombstone. An owner's launch is as it was.
No live daemon, no real pack: the sandbox of test_dept_create_progress.py with a cysd that writes its environment down.
    env -u CYS_PACK_DIR python3 -I -B cysjavis-pack/bin/tests/test_a4578_a5_f_launch.py
"""
import json
import os
import sys
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_dept_create_progress import UP_AT_PING, Sandbox, _read, _write_exec  # noqa: E402


class Box(Sandbox):
    """The sandbox plus: `cysd` notes its login folder and CYS_LANE_AUTO; `cys` notes CYS_LANE_AUTO and, at ping 60 (the wait
    before the spawn), runs the file HOOK once."""

    def __init__(self, **env):
        super().__init__(STUB_PING_OK_FROM=UP_AT_PING, **env)
        b = os.path.join(self.home, ".local", "bin")
        self.seen, self.hook = os.path.join(self.tmp, "seen"), os.path.join(self.tmp, "hook")
        os.rename(os.path.join(b, "cys"), os.path.join(b, "cys.real"))
        n = os.path.join(self.tmp, "n")
        _write_exec(os.path.join(b, "cys"), "#!/bin/bash\n[ -z \"${CYS_LANE_AUTO+x}\" ] || echo leak-cys >> '%s'\n"
                    "if [ \"$1\" = ping ] && [ -f '%s' ]; then echo >> '%s'; [ \"$(wc -l < '%s')\" -ne 60 ] || bash '%s'; fi\n"
                    "exec '%s' \"$@\"\n" % (self.seen, self.hook, n, n, self.hook, os.path.join(b, "cys.real")))
        _write_exec(os.path.join(b, "cysd"), "#!/bin/sh\necho \"cysd acct=${CYS_ACCOUNT_DIR:-none} auto=${CYS_LANE_AUTO-unset}\" >> '%s'\n"
                    "mkdir -p \"$(dirname \"$CYS_SOCKET\")\"; touch \"$CYS_SOCKET\"\n" % self.seen)
        self.intents = os.path.join(self.home, ".cys", "lane-intent.json")
        self.tombs = os.path.join(self.tmp, "dept_tombstones.json")

    def row(self, **more):
        return dict({"socket": self.sock("a"), "pack_dir": os.path.join(self.home, ".cys", "pack-dept-a"), "role": "dept-master",
                     "cwd": self.home}, **more)

    def intent(self, **rec):
        with open(self.intents, "w", encoding="utf-8") as f:
            json.dump({"version": 1, "lanes": {"a": dict({"intent": "running", "generation": 2}, **rec)}}, f)

    def started(self):
        """The cysd lines; its file is written by a background child, so a start that the parent made is waited for."""
        end = time.time() + (20 if self.spawned("a") else 0)
        while True:
            lines = _read(self.seen).splitlines() if os.path.exists(self.seen) else []
            if any(l.startswith("cysd ") for l in lines) or time.time() >= end:
                return lines
            time.sleep(0.1)


class RowsLoginFolderWins(unittest.TestCase):
    def test_a4578_f5_the_rows_login_folder_wins_over_the_callers(self):
        b = Box()
        try:
            mine, theirs = os.path.join(b.home, "acct-row"), os.path.join(b.home, "acct-env")
            b.env["CYS_ACCOUNT_DIR"] = theirs
            b.write_reg({"a": b.row(account_dir=mine)})
            rc, out, err = b.run("launch", "a")
            self.assertEqual(rc, 0, out[-600:] + err[-800:])
            self.assertIn("cysd acct=%s auto=unset" % mine, b.started(), "the daemon got the caller's login folder")
            self.assertIn("acct=%s " % mine, out, "the last line names another folder: " + out[-300:])
        finally:
            b.cleanup()


class AutomaticLaunch(unittest.TestCase):
    def go(self, prepare, hook=None, auto="2 %s"):
        b = Box()
        try:
            b.write_reg({"a": b.row()})
            b.intent()
            with open(b.tombs, "w", encoding="utf-8") as f:
                json.dump({"dept_tombstones": []}, f)
            prepare(b)
            if hook:
                with open(b.hook, "w", encoding="utf-8") as f:
                    f.write(hook(b))
            if auto:
                b.env["CYS_LANE_AUTO"] = auto % b.tombs
            rc, out, err = b.run("launch", "a")
            return rc, out, err, b.started(), b.read_reg(), b.read_calls()
        finally:
            b.cleanup()

    def stopped_by_the_owner(self, what, r, row):
        rc, out, err, seen, reg, calls = r
        self.assertEqual([l for l in seen if l.startswith("cysd ")], [], "%s: a cysd was started" % what)
        self.assertEqual(sorted(reg), ["a"] if row else [], "%s: the list changed" % what)
        self.assertNotIn("tombstone --dept --remove", calls, "%s: a tombstone was cleared" % what)
        self.assertEqual(rc, 0, "%s: exit %s\n%s" % (what, rc, err[-600:]))
        self.assertEqual(len([l for l in err.splitlines() if "automatic start" in l]), 1, "%s: no single line: %s" % (what, err[-600:]))

    def test_a4578_f8_an_automatic_launch_obeys_the_owners_last_word(self):
        def tomb(b):
            with open(b.tombs, "w", encoding="utf-8") as f:
                json.dump({"dept_tombstones": ["a"]}, f)
        cases = [("stopped", lambda b: b.intent(intent="stopped", generation=3), True),
                 ("stopped, same generation", lambda b: b.intent(intent="stopped"), True),
                 ("made anew", lambda b: b.intent(generation=4), True),
                 ("deleted and gone", lambda b: (b.intent(intent="deleted", generation=3), b.write_reg({})), False),
                 ("row gone", lambda b: b.write_reg({}), False), ("tombstone", tomb, True)]
        for what, prepare, row in cases:
            with self.subTest(case=what):
                self.stopped_by_the_owner(what, self.go(prepare), row)

    def test_a4578_f8_the_owners_word_during_the_wait_before_the_spawn_counts_too(self):
        hook = lambda b: "echo '%s' > '%s'\n" % (json.dumps({"version": 1, "lanes": {"a": {"intent": "stopped", "generation": 3}}}), b.intents)  # noqa: E731
        self.stopped_by_the_owner("stopped before the spawn", self.go(lambda b: None, hook), True)

    def test_a4578_f8_a_wanted_lane_starts_and_the_word_reaches_no_child(self):
        rc, out, err, seen, reg, calls = self.go(lambda b: None)
        self.assertEqual(rc, 0, out[-600:] + err[-800:])
        self.assertTrue([l for l in seen if l.startswith("cysd ")], "CONTROL: a wanted lane was not started")
        self.assertEqual([l for l in seen if l == "leak-cys" or "auto=unset" not in l], [], "CYS_LANE_AUTO reached a child")
        self.assertNotIn("tombstone --dept --remove", calls, "an automatic start cleared a tombstone")

    def test_a4578_f8_control_an_owners_launch_is_as_it_was(self):
        rc, out, err, seen, reg, calls = self.go(lambda b: (b.intent(intent="stopped"), b.write_reg({})), auto=None)
        self.assertEqual((rc, sorted(reg)), (0, ["a"]), out[-600:] + err[-800:])
        self.assertIn("tombstone --dept --remove", calls)


if __name__ == "__main__":
    unittest.main()
