#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c4_corrupt_values.py - FIX 2 item C4 (codex r1 M2 + gemini r1 major 1 part b): a corrupt value makes its
source "unreadable" - never factual zero counts, never a vanished block.

Saved cases: codex rows.tsv:8-11 (sidecar [1], health row null, cursor row [1]: the real hook printed 0 bytes with a
traceback; sidecar "{bad json": "lines sent 0" printed for an entry with two sent lines); gemini audit.out 1d-1f
(non-UTF-8 _health.jsonl, a null line in it, an own_act item without "unit": 0 bytes printed).
Run: python3 -I -B run_inherited.py test_ctx_f2_c4_corrupt_values
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hookcase as H  # noqa: E402


class CorruptValues(unittest.TestCase):
    def run_case(self, tag, entry=True, setup=None):
        c = H.Case(tag, entry=entry)
        self.addCleanup(c.close)
        setup(c)
        r = c.run()
        self.assertTrue(H.good(r), r)
        self.assertNotIn("Traceback", r["err"])
        return r

    def test_saved_case_sidecar_is_a_list(self):
        r = self.run_case("c4side", setup=lambda c: H.save(c.side, [1]))
        self.assertIn("not read", r["out"])
        self.assertNotIn("lines sent 0", r["out"])

    def test_saved_case_sidecar_bad_json_gives_no_zero(self):
        def s(c):
            with open(c.side, "w") as fh:
                fh.write("{bad json")
        r = self.run_case("c4badjson", setup=s)
        self.assertNotIn("lines sent 0", r["out"])
        self.assertIn("not read", r["out"])

    def test_counts_with_a_null_value_give_no_zero(self):
        def s(c):
            H.save(c.side, dict(c.data, counts={"sent": None, "sent_with_file": 2, "sent_typed": 0, "received": 1}))
        r = self.run_case("c4null", setup=s)
        self.assertNotIn("lines sent 0", r["out"])
        self.assertIn("EXAMPLE", r["out"], "the readable rest of the entry is still printed")

    def test_saved_case_health_row_null_keeps_the_block(self):
        r = self.run_case("c4health", setup=lambda c: H.save(os.path.join(c.store, "_health.jsonl"), None))
        self.assertIn("EXAMPLE", r["out"])
        self.assertIn("_health.jsonl", r["out"])

    def test_saved_case_health_not_utf8_keeps_the_block(self):
        def s(c):
            with open(os.path.join(c.store, "_health.jsonl"), "wb") as fh:
                fh.write(b"\xff\xfe\n")
        r = self.run_case("c4utf8", setup=s)
        self.assertIn("EXAMPLE", r["out"])

    def test_saved_case_cursor_row_is_a_list(self):
        r = self.run_case("c4cursor", entry=False, setup=lambda c: H.save(os.path.join(c.store, "_intake", "_cursor.jsonl"), [1]))
        self.assertIn("no entries yet", r["out"])
        self.assertIn("_cursor.jsonl", r["out"])

    def test_saved_case_unit_item_without_unit_keeps_the_block(self):
        def s(c):
            H.save(c.side, dict(c.data, units={"own_act": [{}, {"unit": "EXAMPLE"}], "named_to_it": []}))
        r = self.run_case("c4unit", setup=s)
        self.assertIn("EXAMPLE", r["out"])


if __name__ == "__main__":
    unittest.main()
