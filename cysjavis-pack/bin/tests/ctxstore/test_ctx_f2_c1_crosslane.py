#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c1_crosslane.py - FIX 2 item C1 (codex r1 M3): the injector reads no store but its own lane's.

Saved case (codex rows.tsv:14 "parent-link"): the fixture pack's round/CONTEXT replaced by a link to another lane's
CONTEXT made the real /bin/sh hook print that store's OTHER-LANE unit as this seat's work - only the final sidecar was
checked for a link. The bar: every store path is resolved under the pack's own round/ with no link at ANY component
(each folder opened without following a link, from the handle of the one before); a link anywhere = refuse, and the
hook prints ONE explicit "not read: <why>" line instead of a block. Each component of the read paths is tried.
Run: python3 -I -B run_inherited.py test_ctx_f2_c1_crosslane
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hookcase as H  # noqa: E402


class LinkAtEveryComponent(unittest.TestCase):
    def check(self, r):
        self.assertEqual(r["rc"], 0, r["err"])
        self.assertFalse(r["timeout"])
        self.assertNotIn("OTHER-LANE", r["out"], "another lane's store was printed as this seat's work")
        lines = [x for x in r["out"].split("\n") if x]
        self.assertEqual(len(lines), 1, r["out"])
        self.assertIn("not read", lines[0])
        self.assertIn("WORK MAP", lines[0])

    def test_saved_case_parent_link_context(self):
        c = H.Case("c1ctx")
        self.addCleanup(c.close)
        o = c.outside()
        os.rename(c.store, os.path.join(c.root, "own-moved"))
        os.symlink(o, c.store)
        self.check(c.run())

    def test_link_at_round(self):
        c = H.Case("c1round")
        self.addCleanup(c.close)
        o = c.outside()
        rnd = os.path.join(c.pack, "round")
        os.rename(rnd, os.path.join(c.root, "own-round"))
        os.makedirs(os.path.join(c.root, "other-round"))
        os.rename(o, os.path.join(c.root, "other-round", "CONTEXT"))
        os.symlink(os.path.join(c.root, "other-round"), rnd)
        self.check(c.run())

    def test_link_at_seat_and_at_role(self):
        for comp in ("seat", "role"):
            c = H.Case("c1" + comp)
            self.addCleanup(c.close)
            o = c.outside()
            src = os.path.join(o, "seat") if comp == "seat" else os.path.join(o, "seat", c.role)
            dst = os.path.join(c.store, "seat") if comp == "seat" else c.dir
            os.rename(dst, dst + ".own")
            os.symlink(src, dst)
            self.check(c.run())

    def test_link_at_intake_of_a_fresh_store(self):
        c = H.Case("c1intake", entry=False)
        self.addCleanup(c.close)
        o = c.outside()
        os.symlink(os.path.join(o, "_intake"), os.path.join(c.store, "_intake"))
        r = c.run()
        self.assertEqual(r["rc"], 0, r["err"])
        self.assertNotIn("OTHER-LANE", r["out"])
        self.assertNotIn("1970", r["out"], "the other store's cursor (store_began 1) was read")
        self.assertIn("not read", r["out"])

    def test_control_own_store_prints_its_block(self):
        c = H.Case("c1ctl")
        self.addCleanup(c.close)
        r = c.run()
        self.assertTrue(H.good(r), r)
        self.assertIn("EXAMPLE", r["out"])


if __name__ == "__main__":
    unittest.main()
