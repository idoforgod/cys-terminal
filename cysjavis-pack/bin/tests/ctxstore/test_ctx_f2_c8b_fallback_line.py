#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c8b_fallback_line.py - FIX 2 item C8, follow-up: the saved case of gemini r1 major 3d re-run on the C8 tip.

Re-run of gemini's audit on e1ba2bfd (audit.out 3d): the "final" of S1-FINAL-GATE no longer counts (C8 masks unit ids),
but the entry still had 2 violations: its STATE line for a unit with no state record - "  - not shown by a file, a
card, a verdict or a commit of that day - look in <ticket>" - names a path and has no time, so the state-pointer rule
refused the seat's whole entry (codex r1 met the same in its first future-evidence fixture). That line points at no
state; it says one is not shown. The bar of gemini 3d: the seat's entry is written. A line whose own words begin "not
shown" is not a state pointer; every real state pointer still needs its time and gap (control).
Run: python3 -I -B run_inherited.py test_ctx_f2_c8b_fallback_line
"""
import hashlib
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

D0 = C.D0


class FallbackLine(unittest.TestCase):
    def test_saved_case_a_unit_without_a_state_record_keeps_the_entry(self):
        f = C.lane("c8b")
        self.addCleanup(f.close)
        tk = C.write(os.path.join(f.pack, "round", "tickets-20261122", "TICKET-S1-FINAL-GATE.md"), "# TICKET S1-FINAL-GATE\n", D0 + 100)
        text = open(tk).read()
        C.ledger(f, [{"origin": "queue", "from": "8", "surface": "7", "ts_epoch": D0 + 5000, "chars": len(text), "preview": text[:64],
                      "sha256": hashlib.sha256(text.encode()).hexdigest()}])
        rc, out, err = C.day(f)
        self.assertEqual(rc, 0, err)
        md, side = C.entry(f)
        self.assertIsNotNone(md, "the worker's entry was refused: %s" % out[-600:])
        self.assertIn("S1-FINAL-GATE", md)
        self.assertEqual(FOLD.entry_violations(md), [])

    def test_control_a_real_state_pointer_without_time_is_still_refused(self):
        t = "## STATE AT END OF DAY (x)\n- U:\n  - newest line WITH A FILE this seat sent for it: round/x.md\n"
        self.assertEqual({r for _, r, _ in FOLD.entry_violations(t)}, {"state-pointer-without-time", "state-pointer-without-gap"})


if __name__ == "__main__":
    unittest.main()
