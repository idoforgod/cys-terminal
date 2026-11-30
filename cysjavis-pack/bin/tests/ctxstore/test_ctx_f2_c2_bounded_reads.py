#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c2_bounded_reads.py - FIX 2 item C2 (codex r1 M1 + gemini r1 major 1): every injector read is bounded.

Saved cases (codex rows.tsv:17-19 side-pipe / health-pipe / cursor-pipe; gemini audit.out 1b / 1c): a FIFO at the daily
sidecar, at _health.jsonl or at _intake/_cursor.jsonl blocked the real /bin/sh hook past 11 s with 0 bytes out. The
bar: regular files only (opened non-blocking, no link followed, type checked on the open handle), byte caps, and ONE
deadline for the whole injector; the block is built from what was read in time and says what was not read and why.
A deadline of 0 (CYS_CONTEXT_DEADLINE_S) shows the deadline path deterministically.
Run: python3 -I -B run_inherited.py test_ctx_f2_c2_bounded_reads
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hookcase as H  # noqa: E402

LIMIT = 6.0


class FifoAtEveryReadPath(unittest.TestCase):
    def case(self, tag, kind):
        c = H.Case(tag, entry=kind != "cursor")
        self.addCleanup(c.close)
        if kind == "side":
            p = c.side
            os.unlink(p)
        elif kind == "health":
            p = os.path.join(c.store, "_health.jsonl")
        else:
            p = os.path.join(c.store, "_intake", "_cursor.jsonl")
            os.makedirs(os.path.dirname(p))
        os.mkfifo(p)
        return c, os.path.relpath(p, c.pack)

    def check(self, tag, kind):
        c, rel = self.case(tag, kind)
        r = c.run(limit=LIMIT)
        self.assertFalse(r["timeout"], "the hook outlived %.0f s with a FIFO at %s" % (LIMIT, rel))
        self.assertTrue(H.good(r), r)
        self.assertIn("not read", r["out"])
        self.assertIn(os.path.basename(rel), r["out"], "the block names what was not read")

    def test_saved_case_side_pipe(self):
        self.check("c2side", "side")

    def test_saved_case_health_pipe(self):
        self.check("c2health", "health")

    def test_saved_case_cursor_pipe(self):
        self.check("c2cursor", "cursor")

    def test_deadline_zero_prints_one_not_read_line(self):
        c = H.Case("c2dl")
        self.addCleanup(c.close)
        c.env["CYS_CONTEXT_DEADLINE_S"] = "0"
        r = c.run(limit=LIMIT)
        self.assertTrue(H.good(r), r)
        self.assertIn("not read", r["out"])
        self.assertIn("deadline", r["out"])
        self.assertNotIn("EXAMPLE", r["out"], "nothing read after the deadline is printed")

    def test_over_cap_sidecar_is_named_not_read(self):
        c = H.Case("c2cap")
        self.addCleanup(c.close)
        with open(c.side, "w") as fh:
            fh.write('{"padding": "' + "x" * (17 * 1024 * 1024) + '"}\n')
        r = c.run(limit=LIMIT)
        self.assertTrue(H.good(r), r)
        self.assertIn("not read", r["out"])

    def test_control_normal_block(self):
        c = H.Case("c2ctl")
        self.addCleanup(c.close)
        r = c.run(limit=LIMIT)
        self.assertTrue(H.good(r), r)
        self.assertNotIn("not read", r["out"])


if __name__ == "__main__":
    unittest.main()
