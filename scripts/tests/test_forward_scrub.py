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


# ---- live-captured screen lines in tracked .rs files: only allow-listed synthetic figures --------------------------
SCREEN_RULES = (
    ("ctx-status", r"CTX \d+%(?: · 5h \d+%)? · 7d \d+%", {
        "CTX 12% · 5h 34% · 7d 56%",
        "CTX 12% · 7d 56%",
        "CTX 12% · 5h 3% · 7d 56%",
        "CTX 42% · 5h 41% · 7d 12%",
    }),
    ("ko-clock", r"done (?:오전|오후) \d+:\d\d", {"done 오전 4:56"}),
    ("clear-save", r"/clear to save \d+\.\dk", {"/clear to save 123.4k"}),
)


def screen_problems(text):
    out = []
    for label, rx, allowed in SCREEN_RULES:
        bad = [v for v in re.findall(rx, text) if v not in allowed]
        if bad:
            out.append("%s: %d non-synthetic figure(s)" % (label, len(bad)))
    return out


class LiveScreenFixtures(unittest.TestCase):
    def test_rs_files_have_only_synthetic_screen_figures(self):
        files = subprocess.check_output(["git", "-C", REPO, "ls-files", "*.rs"], text=True).splitlines()
        found = {}
        for rel in files:
            probs = screen_problems(read(rel))
            if probs:
                found[rel] = probs
        self.assertEqual(found, {})

    def test_control_non_synthetic_screen_figures_are_seen(self):
        planted = "CTX 88% · 5h 19% · 7d 77% | done 오후 9:45 | /clear to save 412.8k tokens"
        got = " ".join(screen_problems(planted))
        for label, _rx, _allowed in SCREEN_RULES:
            self.assertIn(label, got)


# ---- flattened home path (Users_<name>_) in tracked text files: only placeholder usernames -------------------------
FLAT_HOME_RX = re.compile(r"Users_([A-Za-z0-9.-]+)_")
FLAT_HOME_ALLOWED = {"x", "user", "youruser", "USERNAME", "runner", "home"}


def flat_home_problems(text):
    bad = [m.group(1) for m in FLAT_HOME_RX.finditer(text) if m.group(1) not in FLAT_HOME_ALLOWED]
    return ["flattened-home: %d non-placeholder user(s)" % len(bad)] if bad else []


class FlattenedHomePath(unittest.TestCase):
    def test_tracked_files_have_no_real_flattened_home(self):
        files = subprocess.check_output(["git", "-C", REPO, "ls-files"], text=True).splitlines()
        found = {}
        for rel in files:
            path = os.path.join(REPO, rel)
            if not os.path.isfile(path):
                continue
            try:
                text = read(rel)
            except UnicodeDecodeError:
                continue
            probs = flat_home_problems(text)
            if probs:
                found[rel] = probs
        self.assertEqual(found, {})

    def test_control_planted_flattened_home_is_seen(self):
        self.assertEqual(len(flat_home_problems("delivery-Users_" + "alice_.local_state_cys.sock.jsonl")), 1)
        self.assertEqual(flat_home_problems("delivery-Users_x_.local_state_cys.sock.jsonl"), [])


# ---- S3: secret-scan.sh uses an untracked local pattern file (fail-closed when missing, no literal echo) ----------
class SecretScanLocalPatterns(unittest.TestCase):
    SCAN = os.path.join(REPO, "scripts", "secret-scan.sh")

    def _run_scan(self, args, env_extra):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "JAVIS_", "SECRET_SCAN_"))}
        env.update(env_extra)
        return subprocess.run(["bash", self.SCAN] + list(args), cwd=REPO, env=env, capture_output=True, text=True, timeout=60)

    def test_scanner_has_no_hardcoded_handle_denylist_or_personal_profile_path(self):
        text = read("scripts/secret-scan.sh")
        self.assertNotIn("handle_deny_re=", text)
        self.assertIn("SECRET_SCAN_PATTERNS", text)
        self.assertIsNone(re.search(r"\[/\\\\\]Users\[/\\\\\]\+", text))

    def test_missing_pattern_file_fails_closed_with_exit_2(self):
        import tempfile
        with tempfile.TemporaryDirectory(prefix="q9-s3-") as td:
            clean = os.path.join(td, "clean.txt")
            with open(clean, "w", encoding="utf-8") as fh:
                fh.write("hello world\n")
            missing = os.path.join(td, "does-not-exist.local")
            r = self._run_scan([clean], {"HOME": td, "SECRET_SCAN_PATTERNS": missing})
            self.assertEqual(r.returncode, 2, (r.returncode, r.stdout, r.stderr))
            self.assertIn("~/.config/cys-terminal/secret-scan.local", r.stdout + r.stderr)

    def test_declared_none_runs_generic_rules_with_notice(self):
        import tempfile
        with tempfile.TemporaryDirectory(prefix="q9-s3-") as td:
            clean = os.path.join(td, "clean.txt")
            with open(clean, "w", encoding="utf-8") as fh:
                fh.write("hello world\n")
            r = self._run_scan([clean], {"HOME": td, "SECRET_SCAN_PATTERNS": "none"})
            self.assertEqual(r.returncode, 0, (r.returncode, r.stdout, r.stderr))
            self.assertIn("personal literals NOT checked", r.stdout + r.stderr)

    def test_control_local_pattern_blocks_without_printing_literal(self):
        import tempfile
        with tempfile.TemporaryDirectory(prefix="q9-s3-") as td:
            needle = "synth-local-" + "needle-7741"
            pat = os.path.join(td, "patterns.local")
            with open(pat, "w", encoding="utf-8") as fh:
                fh.write("# comment\n\n" + needle + "\n")
            target = os.path.join(td, "sample.txt")
            with open(target, "w", encoding="utf-8") as fh:
                fh.write("line 1\nfound " + needle + " here\n")
            r = self._run_scan([target], {"HOME": td, "SECRET_SCAN_PATTERNS": pat})
            self.assertEqual(r.returncode, 1, (r.returncode, r.stdout, r.stderr))
            combined = r.stdout + r.stderr
            self.assertIn("LOCAL\t", combined)
            self.assertNotIn(needle, combined)


# ---- S6: U16TextOnlyB docstring states the rule plainly without a direct owner quote (no 「」) ---------------------
def docstring_quote_problems(doc):
    return ["direct-quote: 「」 found in U16TextOnlyB docstring"] if ("「" in doc or "」" in doc) else []


class ParityTestQuote(unittest.TestCase):
    def test_u16_docstring_has_no_corner_bracket_quote(self):
        import ast
        tree = ast.parse(read("cysjavis-pack/bin/tests/test_content_pins_parity.py"))
        cls = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == "U16TextOnlyB")
        doc = ast.get_docstring(cls) or ""
        self.assertTrue(doc, "U16TextOnlyB docstring missing")
        self.assertEqual(docstring_quote_problems(doc), [])

    def test_control_corner_bracket_quote_is_seen(self):
        self.assertEqual(len(docstring_quote_problems("plain text 「quoted」")), 1)
        self.assertEqual(docstring_quote_problems("plain rule summary without brackets"), [])


if __name__ == "__main__":
    unittest.main()
