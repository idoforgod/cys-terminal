#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_brief_lint_materials.py - S1-SMARTWORK item 3: one WARN-ONLY rule in javis_brief_lint.py -
a long brief that names no raw material (data, a banned list, a best sample) gets ONE warning line.

Primary source (Tobi Lutke, X, 2025-06-19): "the art of providing all the context for the task to be plausibly
solvable by the LLM." The size threshold is ours (MATERIALS_WARN_MIN_BYTES).

Pinned:
  M1  long valid brief, no material named        -> exactly one materials [WARN] line, exit 1 (warn), never 2
  M2  a materials field (heading or label)        -> no materials warning (Korean and English names)
  M3  an absolute path, a home path, a relative path with a folder, a URL -> counts as named material
  M4  a short brief                                -> exempt
  M5  a hard brief (verify missing)                -> still exit 2 from rule 1 only; the new rule adds a WARN, never HARD
  M6  the warning is one line and names the threshold as ours
    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_brief_lint_materials.py
"""
import importlib.util
import os
import sys
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
LINT = os.environ.get("BRIEF_LINT_UNDER_TEST") or os.path.normpath(os.path.join(SELF, "..", "javis_brief_lint.py"))

sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("brief_lint_materials_ut", LINT)
bl = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bl)

FILLER = "".join("- 배경 설명 문장 %03d: 이 위임은 여러 단계로 이뤄진다.\n" % i for i in range(60))
VALID_HEAD = "# task\n보고서 초안을 쓴다.\n\n# exit_criteria\n초안 1부.\n\n# verify\n- python3 check.py draft.md -> exit 0\n\n"


def mats(findings):
    return [f for f in findings if "재료" in f or "material" in f.lower()]


class MaterialsRuleTest(unittest.TestCase):
    def test_m1_long_brief_without_material_warns_once(self):
        text = VALID_HEAD + "# 배경\n" + FILLER
        self.assertGreaterEqual(len(text.encode("utf-8")), 2048)
        code, findings = bl.lint_text(text)
        self.assertEqual(len(mats(findings)), 1, findings)
        self.assertTrue(mats(findings)[0].startswith("[WARN]"), findings)
        self.assertEqual(code, bl.EXIT_WARN, findings)

    def test_m2_materials_field_named(self):
        for field in ("# 재료\n- 지난주 고객 응답 40건\n", "## Materials\n- the banned-word list\n",
                      "materials: the best sample of last month\n", "자료: 판매 데이터 표\n",
                      "## 금지 목록\n- 과장 표현\n", "## Samples\n- best one\n"):
            code, findings = bl.lint_text(VALID_HEAD + field + "# 배경\n" + FILLER)
            self.assertEqual(mats(findings), [], (field, findings))

    def test_m3_paths_and_urls_count_as_material(self):
        for ref in ("/srv/data/sales.csv", "~/work/banned.txt", "data/samples/best.md",
                    "https://example.com/sample", "C:\\data\\sales.xlsx"):
            code, findings = bl.lint_text(VALID_HEAD + "# 배경\n읽을 것: " + ref + "\n" + FILLER)
            self.assertEqual(mats(findings), [], (ref, findings))

    def test_m3b_branch_names_and_prose_are_not_material(self):
        for ref in ("fix/0.14.55", "and/or", "1.5/2.0", "cand/0.14.56"):
            code, findings = bl.lint_text(VALID_HEAD + "# 배경\n브랜치 " + ref + " 에서 한다.\n" + FILLER)
            self.assertEqual(len(mats(findings)), 1, (ref, findings))

    def test_m4_short_brief_exempt(self):
        code, findings = bl.lint_text(VALID_HEAD)
        self.assertEqual(mats(findings), [], findings)
        self.assertEqual(code, bl.EXIT_OK, findings)

    def test_m5_never_hard(self):
        text = "# task\n보고서 초안을 쓴다.\n\n# 배경\n" + FILLER
        code, findings = bl.lint_text(text)
        self.assertEqual(code, bl.EXIT_HARD, findings)
        self.assertEqual(len(mats(findings)), 1, findings)
        self.assertTrue(all(not f.startswith("[HARD]") for f in mats(findings)), findings)
        hard = [f for f in findings if f.startswith("[HARD]")]
        self.assertEqual(len(hard), 1, findings)
        self.assertIn("verify", hard[0])

    def test_m6_one_line_threshold_is_ours(self):
        code, findings = bl.lint_text(VALID_HEAD + "# 배경\n" + FILLER)
        line = mats(findings)[0]
        self.assertNotIn("\n", line)
        self.assertIn(str(bl.MATERIALS_WARN_MIN_BYTES), line)
        self.assertIn("우리", line)


if __name__ == "__main__":
    unittest.main(verbosity=2)
