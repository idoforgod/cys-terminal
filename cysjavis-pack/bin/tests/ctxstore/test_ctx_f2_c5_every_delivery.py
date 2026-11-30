#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c5_every_delivery.py - FIX 2 item C5 (codex r1 M5 = gemini r1 major 3a): every delivery of a file counts.

Saved case (codex rows.tsv:27-28 "newest-file-line" / "file-line-count"; gemini audit.out 3a): the same file sent at
01:00 and at 05:00. The entry said "newest line WITH A FILE ... at 01:00:00" and its sidecar had sent=2,
sent_with_file=1, sent_typed=0 (HOW TO READ said 2 carry a file, SENT said 1) - the later delivery was dropped because
the fold kept one line per file path. The bar: no dedup of deliveries by path; the newest is the true newest.
Run: python3 -I -B run_inherited.py test_ctx_f2_c5_every_delivery
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

D0 = C.D0


class EveryDelivery(unittest.TestCase):
    def setUp(self):
        f = self.f = C.lane("c5")
        self.addCleanup(f.close)
        rnd = os.path.join(f.pack, "round")
        C.write(os.path.join(rnd, "tickets-test", "TICKET-EXAMPLE.md"), "# TICKET EXAMPLE\nWHY: an example task\n", D0 + 100)
        p = C.write(os.path.join(rnd, "_evidence", "EXAMPLE", "report.md"), "[worker report] result\n", D0 + 1800)
        C.ledger(f, [C.sent(p, D0 + 3600), C.sent(p, D0 + 5 * 3600)])
        rc, out, err = C.day(f)
        self.assertEqual(rc, 0, err)
        self.md, self.side = C.entry(f)

    def test_saved_case_newest_file_line_is_0500(self):
        st = [x for x in self.md.split("\n") if "newest line WITH A FILE" in x]
        self.assertEqual(len(st), 1, self.md)
        self.assertIn("at 05:00:00", st[0])

    def test_saved_case_both_deliveries_are_file_lines(self):
        c = self.side["counts"]
        self.assertEqual((c["sent"], c["sent_with_file"], c["sent_typed"]), (2, 2, 0))
        sent = self.md.split("\n## SENT (", 1)[1].split("\n## ", 1)[0]
        self.assertIn("- 01:00:00 master", sent)
        self.assertIn("- 05:00:00 master", sent)
        self.assertIn("lines with a file: 2; typed lines: 0", sent)

    def test_how_to_read_and_sent_agree(self):
        how = [x for x in self.md.split("\n") if x.startswith("HOW TO READ:")][0]
        self.assertIn("of the 2 lines the ledger gives this seat as sender that day, 2 carry a file and 0 are typed text", how)

    def test_rule_2(self):
        self.assertEqual(FOLD.entry_violations(self.md), [])


if __name__ == "__main__":
    unittest.main()
