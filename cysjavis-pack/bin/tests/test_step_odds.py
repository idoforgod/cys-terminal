#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_step_odds.py - S1-SMARTWORK item 2: javis_step_odds.py turns per-step success and a step count into
chain success and a verdict (AGENT / ADD-GATES / SPLIT).

Primary source (Anthropic, "Building effective agents", 2024-12-19) speaks of "compounding errors" and recommends
"finding the simplest solution possible, and only increasing complexity when needed" - it gives no numbers and
says no "never". The thresholds (target, gate catch rate) are this tool's own and the tool says so.

Pinned:
  S1  0.9 x 10, defaults           -> ungated 34.9 %, gated 82.5 %, verdict SPLIT
  S2  0.99 x 5                      -> ungated 95.1 %, verdict AGENT
  S3  0.95 x 5                      -> ungated 77.4 %, gated 96.4 %, verdict ADD-GATES
  S4  exact boundary 0.9 x 1, target 0.9 -> AGENT (a value equal to the target meets it)
  S5  longest ungated chain: 0.9 for target 0.5 -> 6; p 1 -> unlimited; p 0 -> 0
  S6  bad input (p or target outside 0..1, nan, steps < 1, steps over the cap, not a number) -> exit 2, no verdict
  S7  the output names the thresholds as ours and quotes the primary words; it never says "never"
  S8  --json carries the same numbers and verdict
    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_step_odds.py
"""
import json
import os
import subprocess
import sys
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
TOOL = os.environ.get("STEP_ODDS_UNDER_TEST") or os.path.normpath(
    os.path.join(SELF, "..", "javis_step_odds.py"))


def run(*args):
    p = subprocess.run([sys.executable, "-I", "-B", TOOL] + list(args),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    return p.returncode, p.stdout.decode("utf-8", "replace") + p.stderr.decode("utf-8", "replace")


def verdict_of(out):
    for line in out.splitlines():
        if line.startswith("verdict"):
            return line.split()[1]
    return None


class StepOddsTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(os.path.isfile(TOOL), "tool under test missing: %s" % TOOL)

    def test_s1_ten_steps_of_ninety_percent(self):
        rc, out = run("--p", "0.9", "--steps", "10")
        self.assertEqual(rc, 0, out)
        self.assertIn("ungated  34.9 %", out)
        self.assertIn("gated    82.5 %", out)
        self.assertEqual(verdict_of(out), "SPLIT", out)

    def test_s2_agent(self):
        rc, out = run("--p", "0.99", "--steps", "5")
        self.assertEqual(rc, 0, out)
        self.assertIn("ungated  95.1 %", out)
        self.assertEqual(verdict_of(out), "AGENT", out)

    def test_s3_add_gates(self):
        rc, out = run("--p", "0.95", "--steps", "5")
        self.assertEqual(rc, 0, out)
        self.assertIn("ungated  77.4 %", out)
        self.assertIn("gated    96.4 %", out)
        self.assertEqual(verdict_of(out), "ADD-GATES", out)

    def test_s4_boundary_meets(self):
        rc, out = run("--p", "0.9", "--steps", "1", "--target", "0.9")
        self.assertEqual(rc, 0, out)
        self.assertEqual(verdict_of(out), "AGENT", out)
        rc, out = run("--p", "0.9", "--steps", "1", "--target", "0.9", "--catch", "0")
        self.assertEqual(verdict_of(out), "AGENT", out)
        # 0.7 ** 2 is 0.48999999999999994 in floating point: equal to the target 0.49 within the tolerance
        rc, out = run("--p", "0.7", "--steps", "2", "--target", "0.49", "--catch", "0")
        self.assertEqual(verdict_of(out), "AGENT", out)

    def test_s5_longest_ungated_chain(self):
        rc, out = run("--p", "0.9", "--steps", "3", "--target", "0.5")
        self.assertEqual(rc, 0, out)
        self.assertIn("longest ungated chain that meets the target: 6 steps", out)
        rc, out = run("--p", "1", "--steps", "3")
        self.assertIn("longest ungated chain that meets the target: unlimited", out)
        rc, out = run("--p", "0", "--steps", "3")
        self.assertIn("longest ungated chain that meets the target: 0 steps", out)
        self.assertEqual(verdict_of(out), "SPLIT", out)

    def test_s6_bad_input(self):
        for args in (("--p", "1.2", "--steps", "3"), ("--p", "-0.1", "--steps", "3"), ("--p", "nan", "--steps", "3"),
                     ("--p", "0.9", "--steps", "0"), ("--p", "0.9", "--steps", "100001"),
                     ("--p", "0.9", "--steps", "3", "--target", "1.5"), ("--p", "0.9", "--steps", "3", "--catch", "2"),
                     ("--p", "x", "--steps", "3"), ("--p", "0.9", "--steps", "2.5")):
            rc, out = run(*args)
            self.assertEqual(rc, 2, (args, out))
            self.assertIsNone(verdict_of(out), (args, out))

    def test_s7_thresholds_are_ours_and_primary_words(self):
        rc, out = run("--p", "0.9", "--steps", "10")
        self.assertEqual(rc, 0, out)
        self.assertIn("ours", out)
        self.assertIn("compounding errors", out)
        self.assertIn("the simplest solution possible", out)
        self.assertNotIn("never", out.lower())

    def test_s8_json(self):
        rc, out = run("--p", "0.95", "--steps", "5", "--json")
        self.assertEqual(rc, 0, out)
        d = json.loads(out)
        self.assertEqual(d["verdict"], "ADD-GATES")
        self.assertAlmostEqual(d["ungated"], 0.95 ** 5, places=9)
        self.assertAlmostEqual(d["gated_step"], 0.95 + 0.05 * 0.9 * 0.95, places=9)
        self.assertEqual(d["thresholds_source"], "ours")


    def test_s9_tiny_targets_end_with_the_right_verdict(self):
        """S1 FIX 1 M6 (codex witnesses): an absolute tolerance turned p=0 into a pass of a positive target and made the
        count-up loop endless. Every run must END (10 s here, a bounded loop in the tool) with the exact answer:
        p=0 steps=1 target=1e-13 -> SPLIT; p=0.5 steps=1 target=1e-13 -> AGENT, longest chain 43; 1e-12 -> 39."""
        cases = [(("--p", "0", "--steps", "1", "--target", "0.0000000000001", "--catch", "1"), "SPLIT", 0),
                 (("--p", "0.5", "--steps", "1", "--target", "0.0000000000001", "--catch", "0"), "AGENT", 43),
                 (("--p", "0.5", "--steps", "1", "--target", "0.000000000001", "--catch", "0"), "AGENT", 39)]
        for args, want, longest in cases:
            try:
                p = subprocess.run([sys.executable, "-I", "-B", TOOL] + list(args) + ["--json"],
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10)
            except subprocess.TimeoutExpired:
                self.fail("did not end within 10 s: %s" % (args,))
            d = json.loads(p.stdout.decode("utf-8"))
            self.assertEqual((d["verdict"], d["max_ungated_steps"]), (want, longest), args)

if __name__ == "__main__":
    unittest.main(verbosity=2)
