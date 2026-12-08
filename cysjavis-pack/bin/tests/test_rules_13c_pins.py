#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_rules_13c_pins.py - unit 13c (i) (TICKET-S1-RULES-13bc): the content pins of the owner's rules and of the 13b lines,
and the proof that a ONE-BYTE change turns them red.

Pins (HANDOVER-13c PINS, re-targeted to the two files):
  - CORE (directives/ABSOLUTE_RULES.md) and FULL (directives/ABSOLUTE_RULES_FULL.md): sha256 + size - test_rules_13b_placed
    Shipped; every 13b line exactly once in its directive - test_rules_13b_placed Placed;
  - CORE's first line names the FULL path and says FULL wins; CORE's headings are `## 1` .. `## 9` in order; CORE is at most
    8,192 B (the hooks print at most 8,192 B of it).
Not here: "no slot at release" is RED until the last step of unit 13 fills the slots - test_rules_13c_release.py. The FULL
quote check against the owner's order text runs from the 13a tool at fill time (the order text is not shipped).
Mutation: a scratch copy of directives/ gets ONE byte changed inside each pinned item in turn (CORE, FULL, every placed line,
the first line, a heading); the 13b and 13c checks run against the copy and must report that item; an unchanged copy (control)
must report nothing. Each mutation is asserted applied (the copy differs from the original in exactly one byte).
Run: python3 -I -B test_rules_13c_pins.py
"""
import os
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import test_rules_13b_placed as P  # noqa: E402

CORE, FULL = "ABSOLUTE_RULES.md", "ABSOLUTE_RULES_FULL.md"
CORE_CAP = 8192


def core_problems(dirs):
    with open(os.path.join(dirs, CORE), "rb") as fh:
        b = fh.read()
    out = []
    first = b.split(b"\n", 1)[0].decode("utf-8", "replace")
    if not first.startswith("# ABSOLUTE RULES (CORE)") or "full text: directives/ABSOLUTE_RULES_FULL.md" not in first \
            or "FULL wins" not in first:
        out.append("first line")
    heads = [l for l in b.decode("utf-8", "replace").split("\n") if l.startswith("## ")]
    if [h.split(" ")[1] for h in heads] != [str(i) for i in range(1, 10)]:
        out.append("headings ## 1 .. ## 9: %r" % [h[:12] for h in heads])
    if len(b) > CORE_CAP:
        out.append("CORE %d B > %d" % (len(b), CORE_CAP))
    return out


def problems_13b(dirs):
    """Run test_rules_13b_placed against `dirs`; return its failures and errors (test ids)."""
    old = P.DIRS
    P.DIRS = dirs
    try:
        res = unittest.TestResult()
        unittest.defaultTestLoader.loadTestsFromModule(P).run(res)
        return [t.id() for t, _ in res.failures + res.errors]
    finally:
        P.DIRS = old


def flip_ascii(b, start, end):
    """Change ONE ASCII letter between start and end (the middle-most one) to another letter."""
    mid = (start + end) // 2
    for off in range(0, end - start):
        for i in (mid + off, mid - off):
            if start <= i < end and chr(b[i]).isalpha() and b[i] < 128:
                c = b"x" if b[i:i + 1] != b"x" else b"y"
                return b[:i] + c + b[i + 1:]
    raise AssertionError("no ASCII letter to change in bytes %d..%d" % (start, end))


class CorePins(unittest.TestCase):
    def test_core_first_line_headings_and_size(self):
        self.assertEqual(core_problems(P.DIRS), [])


class OneByteMutationTurnsRed(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="r13c-mut-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.copy = os.path.join(self.tmp, "directives")
        shutil.copytree(P.DIRS, self.copy)

    def mutate(self, name, start, end):
        path = os.path.join(self.copy, name)
        with open(os.path.join(P.DIRS, name), "rb") as fh:
            orig = fh.read()
        new = flip_ascii(orig, start, end)
        self.assertEqual(len(new), len(orig))
        self.assertEqual(sum(1 for a, c in zip(orig, new) if a != c), 1, "the mutation changed exactly one byte")
        with open(path, "wb") as fh:
            fh.write(new)
        return orig

    def restore(self, name, orig):
        with open(os.path.join(self.copy, name), "wb") as fh:
            fh.write(orig)

    def test_control_an_unchanged_copy_is_green(self):
        self.assertEqual(problems_13b(self.copy), [])
        self.assertEqual(core_problems(self.copy), [])

    def test_every_pinned_item_turns_red_on_one_byte(self):
        items = []
        for name in (CORE, FULL):
            with open(os.path.join(P.DIRS, name), "rb") as fh:
                n = len(fh.read())
            items.append((name, 0, n, "whole file"))
        for name, lines in P.PLACED.items():
            with open(os.path.join(P.DIRS, name), "rb") as fh:
                b = fh.read()
            for ln in lines:
                lb = (ln + "\n").encode("utf-8")
                i = 0 if b.startswith(lb) else b.find(b"\n" + lb) + 1
                self.assertGreater(i + (1 if b.startswith(lb) else 0), 0, "%s: placed line not found: %r" % (name, ln[:60]))
                items.append((name, i, i + len(lb) - 1, ln[:50]))
        self.assertGreaterEqual(len(items), 2 + sum(len(v) for v in P.PLACED.values()))
        for name, start, end, what in items:
            with self.subTest(file=name, item=what):
                orig = self.mutate(name, start, end)
                try:
                    self.assertTrue(problems_13b(self.copy), "%s: a one-byte change in %r stayed green" % (name, what))
                finally:
                    self.restore(name, orig)
        self.assertEqual(problems_13b(self.copy), [], "the copy is whole again after the run")

    def test_core_first_line_and_a_heading_turn_the_13c_pins_red(self):
        with open(os.path.join(P.DIRS, CORE), "rb") as fh:
            b = fh.read()
        w = b.index(b"FULL wins")
        self.assertLess(w, b.index(b"\n"), "the clause is on the first line")
        h = b.index(b"\n## 4 ") + 1
        for start, end, what in ((w, w + len(b"FULL wins"), "first line, the FULL wins clause"),
                                 (h, h + 4, "the `## 4` heading")):
            with self.subTest(item=what):
                if what.startswith("the `## 4`"):
                    new = b[:h + 3] + b"9" + b[h + 4:]
                    self.assertEqual(sum(1 for a, c in zip(b, new) if a != c), 1)
                    with open(os.path.join(self.copy, CORE), "wb") as fh:
                        fh.write(new)
                    orig = b
                else:
                    orig = self.mutate(CORE, start, end)
                try:
                    self.assertTrue(core_problems(self.copy), what)
                finally:
                    self.restore(CORE, orig)


if __name__ == "__main__":
    unittest.main()
