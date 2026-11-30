#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_rules_13c_release.py - unit 13c release pin (RULING-S1-RULES-13bc-01 point 1, HANDOVER-13c PINS): no slot is left in
the owner's rules at release.

RED BY DESIGN until the LAST STEP of unit 13 fills each slot from its source unit's ACCEPTED text (slot -> unit:
round/_evidence/S1-RULES/13bc/MAP.md); GREEN after the fill. It is therefore in NO test list yet: integration adds it to the
release lane (.github/workflows/pack-release.yml and its mirror lanes) when the slots are filled.
Slot form only (`[SLOT ` and `〔자리 `, both looked for in both files) - FULL's legend line (line 4) defines the term as `〔자리〕` and is not a slot;
the fill step decides whether that legend clause stays.
Run: python3 -I -B test_rules_13c_release.py
"""
import os
import unittest

DIRS = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "directives")
# FIX 1 carry (gemini m4): both slot forms are looked for in both files.
FILES = ("ABSOLUTE_RULES.md", "ABSOLUTE_RULES_FULL.md")
SLOT_FORMS = ("[SLOT ", "〔자리 ")


class NoSlotAtRelease(unittest.TestCase):
    def test_no_slot_is_left(self):
        left = []
        for name in FILES:
            with open(os.path.join(DIRS, name), encoding="utf-8") as fh:
                for n, line in enumerate(fh, 1):
                    if any(form in line for form in SLOT_FORMS):
                        left.append("%s:%d %s" % (name, n, line.strip()[:90]))
        self.assertEqual(left, [], "slots left at release (%d):\n  %s" % (len(left), "\n  ".join(left)))


if __name__ == "__main__":
    unittest.main()
