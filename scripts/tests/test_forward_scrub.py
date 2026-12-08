#!/usr/bin/env python3
"""test_forward_scrub.py - fails when a kind of value that 0.15.5 stopped publishing comes back into a tracked file.

Every check is an allow-list or a shape, never a list of the real values: this file is public too. Each check has a planted
control in the same class, so a check that stops seeing anything fails here instead of passing.
"""
import os
import re
import subprocess
import unittest

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PAGE_DIR = "scripts/tests/fixtures/download_page"


def read(rel):
    with open(os.path.join(REPO, rel), encoding="utf-8") as fh:
        return fh.read()


# ---- download-page fixtures: the business block is made up ----------------------------------------------------------
# A refresh that copies the live page brings the real block back, and every field below stops matching.
PAGE_FIELDS = (
    ("phone", r"(?<!\d)(\d{3}-\d{3,4}-\d{4})(?!\d)", {"010-0000-0001", "010-0000-0002"}),
    ("e-mail", r"([A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,})", {"guest001@example.com"}),
    ("representative", r"대표자\s*:\s*([가-힣]{2,4})", {"김철수"}),
    ("business number", r"(?<!\d)(\d{3}-\d{2}-\d{5})(?!\d)", {"123-45-67890"}),
    ("mail-order number", r"제\s*(\d{4}-[가-힣]+-\d{3,6})\s*호", {"0000-가상가상-00000"}),
    ("postal address", r"주소\s*:\s*([^<|/]{8,80}?)\s*(?:<|\||/ 문의|문의)", {"가나다 라마바 사아자 차카타파 000 000하"}),
    ("author page id", r"person/detail/(\d{7,})", {"1000000001"}),
)
PAGE_AUTHOR, PAGE_AUTHOR_MIN = "홍길동", 20      # the made-up author name, in the places the real one stood


def page_problems(text, whole_page):
    out = []
    for label, rx, allowed in PAGE_FIELDS:
        found = re.findall(rx, text)
        if label == "e-mail":
            found = [v for v in found if not v.endswith("@example.com")]
        bad = [v for v in found if v not in allowed]
        if bad:
            out.append("%s: %d value(s) that are not the made-up one" % (label, len(bad)))
        if whole_page and label != "e-mail" and not found:
            out.append("%s: no such field found, so this check measures nothing" % label)
    if whole_page and text.count(PAGE_AUTHOR) < PAGE_AUTHOR_MIN:
        out.append("author name: the made-up name stands in %d places, expected %d" % (text.count(PAGE_AUTHOR), PAGE_AUTHOR_MIN))
    return out


class DownloadPageFixtures(unittest.TestCase):
    def test_index_fixture_is_made_up(self):
        self.assertEqual(page_problems(read(PAGE_DIR + "/index-sanitized.skeleton"), True), [])

    def test_downloads_fixture_is_made_up(self):
        self.assertEqual(page_problems(read(PAGE_DIR + "/downloads-index.skeleton"), False), [])

    def test_control_planted_values_are_seen(self):
        planted = ("대표자: 아무개 | 사업자등록번호: 999-88-77777 / 주소: 어느도 어느시 어느로 12 문의전화: 010-9999-8888 | "
                   "제 2099-어느어느-12345호 a person/detail/9999999999 someone@" + "mail.invalid")       # split: the pre-commit scan
        got = " ".join(page_problems(planted, False))
        for label, _rx, _allowed in PAGE_FIELDS:
            self.assertIn(label, got)


# ---- team-token tests: the department display name is made up ------------------------------------------------------
DEPT_NAME = "시험용가상부서"
DEPT_FILES = {"cysjavis-pack/bin/tests/test_dept_team_token.py": 2, "cysjavis-pack/bin/tests/test_formation.py": 2,
              "cysjavis-pack/bin/tests/test_teamtoken.py": 5, "cysjavis-pack/bin/tests/test_teamtoken_hook.py": 1,
              "src/bin/cysd/team_token_tests.rs": 2}
DEPT_LITERAL = r'(?:"display": |display=|body\(&rid, |"display_name": )"([^"]*)"'


def dept_problems(text, minimum):
    out = []
    bad = [v for v in re.findall(DEPT_LITERAL, text) if v not in (DEPT_NAME, "팀")]
    if bad:
        out.append("%d display name(s) that are not the made-up one" % len(bad))
    if text.count(DEPT_NAME) < minimum:
        out.append("the made-up name stands %d times, expected %d" % (text.count(DEPT_NAME), minimum))
    return out


class DepartmentName(unittest.TestCase):
    def test_team_token_tests_use_the_made_up_name(self):
        self.assertEqual({f: dept_problems(read(f), n) for f, n in DEPT_FILES.items()}, {f: [] for f in DEPT_FILES})

    def test_control_another_name_is_seen(self):
        self.assertEqual(len(dept_problems('x = spec(display="어느 다른 부서")', 1)), 2)


if __name__ == "__main__":
    unittest.main()
