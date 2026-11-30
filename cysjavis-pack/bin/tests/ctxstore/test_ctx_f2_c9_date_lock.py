#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c9_date_lock.py - FIX 2 item C9 (gemini r1 major 2): the --date fold takes the gate's lock.

Saved case (gemini audit.out 2a: "date_mode_calls_take_lock=False"): an explicit day fold (--date) ran without the
.fold.lock the gate takes, so it could race the 30-minute gate or another --date run on the same entry, role map,
department and period files and the fold log. The bar: --date takes the same lock; a run that finds it held skips,
says so and logs it. The second half of that finding: replace_keep raised FileNotFoundError and left an orphan
.new file when the record was gone at its RENAME_SWAP - it now falls back to an exclusive rename (no unlink: the
store's census allows none).
Run: python3 -I -B run_inherited.py test_ctx_f2_c9_date_lock
"""
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402
import test_context_gate as G  # noqa: E402

D0, DATE = F.D0, F.DATE


class DateTakesTheLock(unittest.TestCase):
    def test_saved_case_date_run_while_the_gate_holds_the_lock_skips(self):
        f = F.Lane("c9")
        self.addCleanup(f.close)
        G.give_roles(f)
        G.rows(f, [G.boot(F.EP, F.EP), G.q(D0 + 100, 7)])
        first = G.run(f, ["--gate", "--json", "--now", str(D0 + 3600)], hold=30, wait=False)
        lock = os.path.join(f.out, FOLD.LOCK_NAME)
        held = G.wait_held(first)                 # the gate holds the lock from here on (its own line; no sleep)
        self.assertIn(G.HELD_LINE, held, "the gate run never said it holds the lock")  # wallclock: guard wait_held's 60 s only bounds a driver that dies before its line; the order is the line itself
        rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 90000)])
        still = G.lock_is_held(lock)              # order, not a clock: the gate still held the lock when the --date run returned
        first.terminate()
        first.communicate(timeout=60)             # wallclock: guard the gate run was terminated on the line above; 60 s only bounds its exit
        self.assertEqual(rc, 0, err)
        self.assertEqual(json.loads(out).get("skipped"), "lock held", out)
        self.assertTrue(still, "the --date run waited for the gate instead of skipping (the gate's lock was gone when it returned)")
        self.assertFalse(os.path.exists(os.path.join(f.out, "seat", "worker", DATE + ".md")), "the skipped run wrote an entry")
        ev = [x for x in G.flog(f) if x.get("event") == "skip"]
        self.assertTrue(any(x.get("mode") == "date" for x in ev), ev)

    def test_control_date_run_alone_folds(self):
        f = F.Lane("c9c")
        self.addCleanup(f.close)
        G.give_roles(f)
        G.rows(f, [G.boot(F.EP, F.EP), G.q(D0 + 100, 7)])
        rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 90000)])
        self.assertEqual(rc, 0, err)
        self.assertTrue(os.path.exists(os.path.join(f.out, "seat", "worker", DATE + ".md")))


class ReplaceKeepRecordGone(unittest.TestCase):
    def test_record_gone_at_the_swap_is_created_and_no_new_file_is_left(self):
        os.makedirs(F.SCR, exist_ok=True)
        d = os.path.realpath(tempfile.mkdtemp(prefix="c9r-", dir=F.SCR))
        self.addCleanup(lambda: __import__("shutil").rmtree(d, ignore_errors=True))
        root = FOLD.CF.Root(d)
        path = os.path.join(d, "seat", "worker", DATE + ".md")
        os.makedirs(os.path.dirname(path))
        root.read_text = lambda p, errors="strict": "the text a reader saw before the record went"   # read, then the record is gone
        state, kept = FOLD.replace_keep(root, path, "NEW\n", "20261122T000000")
        self.assertEqual(open(path).read(), "NEW\n")
        self.assertEqual([n for n in os.listdir(os.path.dirname(path)) if n.endswith(".new")], [], "an orphan .new file")


if __name__ == "__main__":
    unittest.main()
