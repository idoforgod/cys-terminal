#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c7_evidence_day.py - FIX 2 item C7 (codex r1 M7): evidence written after the day is never credited to it.

Saved case (codex rows.tsv:31 "future-evidence", the variant with a dated head card so the entry is written): a 11-22
message names an output file whose mtime is 11-23 01:00. The 11-22 entry listed EXAMPLE as an own act "evidence it
named, written that day" while its own later section printed "written 11-23 01:00" - the check had no day-end bound.
The bar: an evidence time must lie in [day start, day end) to be credited; a later file stays a pointer only.
Control: the same file written on the day is credited.
Run: python3 -I -B run_inherited.py test_ctx_f2_c7_evidence_day
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

D0 = C.D0
CREDIT = "evidence it named, written that day"


def fold(f, written):
    rnd = os.path.join(f.pack, "round")
    C.write(os.path.join(rnd, "tickets-test", "TICKET-EXAMPLE.md"), "# TICKET EXAMPLE\nWHY: an example task\n", D0 + 100)
    C.write(os.path.join(rnd, "SESSION_STATE.md"), "- [%sT02:00:00+0900] [head] EXAMPLE is assigned.\n" % C.DATE, D0 + 7200)
    out = C.write(os.path.join(rnd, "_evidence", "EXAMPLE", "result.md"), "evidence\n", written)
    msg = C.write(os.path.join(rnd, "_evidence", "MESSAGE", "notice.txt"), "[worker] planned output: %s\n" % out, D0 + 600)
    C.ledger(f, [C.sent(msg, D0 + 3600)])
    rc, o, err = C.day(f)
    if rc != 0:
        raise AssertionError(err)
    return C.entry(f)


class EvidenceDay(unittest.TestCase):
    def test_saved_case_next_day_evidence_is_not_credited(self):
        f = C.lane("c7")
        self.addCleanup(f.close)
        md, side = fold(f, D0 + 86400 + 3600)
        self.assertIsNotNone(md, "the entry is written (the dated card gives the unit a state pointer)")
        wrong = [x for x in side["units"]["own_act"] if CREDIT in x["shown_by"]]
        self.assertEqual(wrong, [], "a file written 11-23 01:00 credited as 11-22 work")
        self.assertEqual(FOLD.entry_violations(md), [])

    def test_control_same_day_evidence_is_credited(self):
        f = C.lane("c7c")
        self.addCleanup(f.close)
        md, side = fold(f, D0 + 3000)
        self.assertIn("EXAMPLE", [x["unit"] for x in side["units"]["own_act"] if CREDIT in x["shown_by"]])


if __name__ == "__main__":
    unittest.main()
