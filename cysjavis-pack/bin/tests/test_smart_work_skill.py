#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_smart_work_skill.py - S1-SMARTWORK item 5: skills/smart-work/SKILL.md, the Korean skill text for items 1-4.

Pinned:
  K1  the file exists with front matter name: smart-work and a description
  K2  it names the four tools and each tool exists in the pack's bin/
  K3  every lesson line ("교훈:") is followed by a source line ("출처:") - no lesson without its source
  K4  the primary quotes are carried verbatim (Tobi Lutke x2 sources, Anthropic x3, Claude Code docs)
  K5  none of the claims the fact check judged WRONG or UNVERIFIED appears: a "recent" report, "hundreds of
      companies' failures", the 280-trillion-won valuation, "80 % of the work", Karpathy's "never like a person",
      the "90 %" of the result
    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_smart_work_skill.py
"""
import os
import re
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
PACK = os.path.normpath(os.path.join(SELF, "..", ".."))
SKILL = os.environ.get("SMART_WORK_SKILL_UNDER_TEST") or os.path.join(PACK, "skills", "smart-work", "SKILL.md")
TOOLS = ("javis_evalbox.py", "javis_step_odds.py", "javis_brief_lint.py", "javis_inject_budget.py")
QUOTES = (
    "It’s literally a folder of prompts with expected and judged results. I run it against every model.",
    "If AI is bad at the thing that you asked it to do, now you have an eval for the next AI that’s coming out.",
    "The autonomous nature of agents means higher costs, and the potential for compounding errors.",
    "we recommend finding the simplest solution possible, and only increasing complexity when needed.",
    "workflows offer predictability and consistency for well-defined tasks, whereas agents are the better option "
    "when flexibility and model-driven decision-making are needed at scale.",
    "the art of providing all the context for the task to be plausibly solvable by the LLM.",
    "target under 200 lines per CLAUDE.md file. Longer files consume more context and reduce adherence.",
)
BANNED = (r"최근", r"\brecent", r"수백", r"hundreds", r"280\s*조", r"280\s*trillion", r"80\s*%", r"80\s*퍼센트",
          r"Karpathy", r"카파시", r"사람처럼", r"\bnever\b", r"90\s*%", r"90\s*퍼센트")


class SmartWorkSkillTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(os.path.isfile(SKILL), "skill missing: %s" % SKILL)
        self.text = open(SKILL, encoding="utf-8").read()

    def test_k1_front_matter(self):
        m = re.match(r"---\n(.*?)\n---\n", self.text, re.S)
        self.assertIsNotNone(m, "no front matter")
        self.assertRegex(m.group(1), r"(?m)^name: smart-work$")
        self.assertRegex(m.group(1), r"(?m)^description: \S")

    def test_k2_tools_named_and_present(self):
        for t in TOOLS:
            self.assertIn(t, self.text)
            self.assertTrue(os.path.isfile(os.path.join(PACK, "bin", t)), t)

    def test_k3_every_lesson_has_a_source(self):
        lines = self.text.split("\n")
        lessons = [i for i, l in enumerate(lines) if l.startswith("교훈:")]
        self.assertGreaterEqual(len(lessons), 5)
        for i in lessons:
            self.assertTrue(lines[i + 1].startswith("출처:"), lines[i])

    def test_k4_primary_quotes_verbatim(self):
        for q in QUOTES:
            self.assertIn(q, self.text)

    def test_k5_no_wrong_or_unverified_claim(self):
        for pat in BANNED:
            self.assertIsNone(re.search(pat, self.text, re.I), pat)


if __name__ == "__main__":
    unittest.main(verbosity=2)
