#!/usr/bin/env python3
"""Parsed known-issue carry and approval controls with an exact saved replay."""
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

from test_download_page_v2 import LENGTHS, SCRIPTS, VERSION, load_script, saved_inputs

CHECKER = SCRIPTS / "check_known_issue_carry.py"
PAGE_CHECK = load_script(SCRIPTS, "download_page_check")
PROFILE = PAGE_CHECK.PROFILES["downloads/index.html"]
SCAFFOLD = (Path(__file__).parent / "fixtures/download_page/downloads-index.skeleton").read_bytes()
SIZES = {f"cys_{VERSION}{suffix}": size for suffix, size in LENGTHS.items()}
RELEASE = {"previous": "0.15.4", "version": "0.15.5", "commit": "a" * 40, "tree": "b" * 40}
MARKER = '<section data-cys-release-marker="known-issues-guidance-v1">'
WORDS = {"alpha": {"ko": "첫 문제입니다.", "en": "The first issue remains."},
         "beta": {"ko": "두 번째 문제입니다.", "en": "The second issue remains."}}


def digest(raw):
    return sha256(raw).hexdigest()


def page(inner, *, moved=False):
    section = MARKER + "<h2>Known issues</h2>" + inner + "</section>"
    main = "<aside>A moved section is still inside main.</aside><div>" + section + "</div>" if moved else section
    return SCAFFOLD.replace(b"</main>", main.encode() + b"</main>", 1)


def row(issue, tag="p"):
    return f'<{tag} data-cys-issue-id="{issue}">' + " ".join(WORDS[issue].values()) + f'</{tag}>'


def compare(previous, candidate, *, basis=None, template=None, checker=None,
            evidence=None, approval_digest=None, **fields):
    body = {
        "release": RELEASE,
        "previous_page_sha256": digest(previous),
        "candidate_page_sha256": digest(candidate),
        "baseline_ids": sorted(WORDS),
        "wording": WORDS,
        "fixed": [],
        **fields,
    }
    approval = json.dumps(body, sort_keys=True, ensure_ascii=False).encode()
    if CHECKER.is_file():
        engine = checker or load_script(SCRIPTS, "check_known_issue_carry")
        return engine.check_carry(previous, candidate, release=basis or RELEASE,
                                  approval_bytes=approval,
                                  approval_sha256=approval_digest or digest(approval), evidence_dir=evidence)
    # RED reaches the approved, existing page check with the same candidate.
    # It has no independent issue inventory and can clear these repinned pages.
    source = template or candidate
    profile = PROFILE._replace(skeleton_sha256=digest(source))
    fetch = {}.__getitem__
    if not template:
        candidate = PAGE_CHECK.render(source, VERSION, {})
    else:
        _, pages = saved_inputs(Path(os.environ["CYS_SAVED_V2_EVIDENCE"]))
        fetch = {name: pages["/js/home.js"] for name in profile.js_pins}.__getitem__
    advisory = PAGE_CHECK.make_advisory(profile, source, VERSION, SIZES, fetch)
    errors = PAGE_CHECK.check_publish(candidate, source, profile, VERSION, SIZES, fetch, advisory)
    if errors:
        raise AssertionError(f"ordinary page gate failed before the carry check: {errors}")
    return []


class ParsedInventory(unittest.TestCase):
    previous = page(row("alpha") + row("beta"))

    def test_preserves_bilingual_sections_across_html_shapes(self):
        alpha, beta = (" ".join(WORDS[key].values()) for key in ("alpha", "beta"))
        options = {
            "single bilingual section": self.previous,
            "optional li": page(f"<ul><li data-cys-issue-id=alpha>{alpha}<li data-cys-issue-id=beta>{beta}</ul>"),
            "loose list": page(f"<ul><li data-cys-issue-id=alpha><p>{alpha}</p></li><li data-cys-issue-id=beta><p>{beta}</p></li></ul>"),
            "nested list": page(f"<ol><li data-cys-issue-id=alpha>{alpha}<ul>{row('beta', 'li')}</ul></li></ol>"),
            "br and entity": page(row("alpha").replace("입니다. The", "입니다.<br>The").replace("first issue","first&nbsp;issue")+row("beta")),
            "moved section": page(row("alpha") + row("beta"), moved=True),
            "unnamed numbered bilingual carriers": page(f"<p>1.<br>{alpha}</p><p>2.&nbsp;{beta}</p>"),
            "explicit locale blocks": page("".join(
                f'<div lang="{lang}">' + "".join(f'<p data-cys-issue-id="{key}">{words[lang]}</p>'
                                                for key, words in WORDS.items()) + "</div>"
                for lang in ("ko", "en"))),
        }
        for title, candidate in options.items():
            with self.subTest(case=title):
                extra = {"legacy": {"candidate": {"alpha": 1, "beta": 2}}} if title.startswith("unnamed") else {}
                self.assertEqual(compare(self.previous, candidate, **extra), [])
                print(f"parsed case {title}: accepted")

    def test_refuses_ambiguous_and_false_carriers(self):
        cases = [
            ("missing English", page(row("alpha").replace("The first issue remains.", "다른 문장") + row("beta")), ("ISSUE-WORDING", "alpha")),
            ("wrong Korean", page(row("alpha").replace("첫 문제입니다.", "wrong text") + row("beta")), ("ISSUE-WORDING", "alpha")),
            ("duplicate section", self.previous.replace(b"</main>", (MARKER + "</section></main>").encode(), 1), ("ISSUE-SECTION", "candidate")),
            ("closed popover", page("<div popover>"+row("alpha")+"</div>"+row("beta")), ("ISSUE-HIDDEN", "alpha")),
            ("closed dialog", page("<dialog>"+row("alpha")+"</dialog>"+row("beta")), ("ISSUE-HIDDEN", "alpha")),
            ("aria hidden carrier", page(row("alpha").replace("<p ", '<p aria-hidden="true" ')+row("beta")), ("ISSUE-HIDDEN", "alpha")),
            ("aria hidden ancestor", page('<div aria-hidden="true">'+row("alpha")+'</div>'+row("beta")), ("ISSUE-HIDDEN", "alpha")),
            ("unselected option", page("<select><option data-cys-issue-id=alpha>first<option selected>last</select>"+row("beta")), ("ISSUE-HIDDEN", "alpha")),
            ("comment carrier", page("<!--"+row("alpha")+"-->"+row("beta")), ("ISSUE-MISSING", "alpha")),
        ]
        for title, candidate, expected in cases:
            with self.subTest(case=title):
                self.assertIn(expected, compare(self.previous, candidate))
                print(f"parsed case {title}: refused {expected}")

    def test_br_cannot_shrink_the_predecessor_inventory(self):
        previous = page("<p>1.<br>first</p><p>2.&nbsp;second</p>")
        errors = compare(previous, page(row("alpha")), baseline_ids=["alpha"], legacy={"previous": {"alpha": 1}})
        self.assertIn(("BASELINE-COVERAGE", "previous"), errors)

    def test_missing_parser_is_unmeasured(self):
        path = importlib.util.find_spec("html5lib")
        with mock.patch.dict(sys.modules, {"html5lib": None}):
            self.assertEqual(compare(self.previous, self.previous), [("PARSER-UNMEASURED", "html5lib==1.1")])
        self.assertIsNotNone(path, "green replay uses the cached real parser")

    def test_approval_and_release_are_independently_bound(self):
        self.assertIn(("APPROVAL-DIGEST", "approval"), compare(self.previous, self.previous, approval_digest="f"*64))
        self.assertIn(("RELEASE-IDENTITY", "release"), compare(self.previous, self.previous, basis=dict(RELEASE, tree="c"*40)))

    def test_two_proofs_share_one_root_even_when_path_is_replaced(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / "proofs"
            root.mkdir()
            fixed = []
            for key in WORDS:
                data = f"tested {key}: changed behavior".encode()
                (root / key).write_bytes(data)
                fixed.append({"issue_id": key, "status": "FIXED", "platforms": ["macos"],
                              **RELEASE, "before": "failed", "after": "passed",
                              "evidence": key, "evidence_sha256": digest(data)})
            real_open = os.open
            swapped = []
            engine = load_script(SCRIPTS, "check_known_issue_carry") if CHECKER.is_file() else None

            def racing_open(name, flags, *args, **kwargs):
                fd = real_open(name, flags, *args, **kwargs)
                if name == "alpha" and kwargs.get("dir_fd") is not None and not swapped:
                    root.rename(root.with_name("original"))
                    root.mkdir()
                    (root / "beta").write_bytes(b"wrong proof from replacement")
                    swapped.append(True)
                return fd

            with mock.patch.object(os, "open", side_effect=racing_open):
                errors = compare(self.previous, page(""), evidence=root, checker=engine,
                                 fixed=fixed, required_platforms={key: ["macos"] for key in WORDS})
            self.assertEqual(swapped, [True], "the first proof must be opened relative to the selected root")
            self.assertEqual(errors, [])
            again = compare(self.previous, page(""), evidence=root, fixed=fixed,
                            required_platforms={key: ["macos"] for key in WORDS})
            self.assertIn(("FIXED-EVIDENCE", "beta"), again)


# Exact ordinal correspondences from the independently reviewed D5 reports.
HISTORY = (
    ("release-exclusions", 1, 1, 1), ("auto-repair-rule", 2, None, 9),
    ("turn-running-sampling", 3, None, 10), ("owner-need-restart", 4, None, 15),
    ("ledger-and-bus", 5, None, 11), ("retired-paid-skills", 6, None, 12),
    ("save-during-update", 7, None, 13), ("update-warning", 8, None, 14),
    ("windows-physical-pc", 9, 2, 2),
)


@unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "retained archive required for strict replay")
class HistoricalReplay(unittest.TestCase):
    def test_exact_seven_omissions_and_corrected_witness(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"])
        old = (root / "0155-release/publish-rollback-downloads-page.html").read_bytes()
        self.assertEqual(digest(old), "87d65374fb77b097ae816185fa9ef6f4707c586e64530990699fbd30cb093118")
        bundle = root / "0155-d5/pageonly-20261210-162101"
        initial = (bundle / "rollback-live-page.html").read_bytes()
        self.assertEqual(digest(initial), "a773fe6dd5d4fbb9b5920c120fc0c8497959ffae8b1e57d311288a1336642385")
        skeletons, served = saved_inputs(root)
        for label, candidate, template, column in (
            ("initial", initial, (bundle / "rollback-kit/downloads-index.skeleton").read_bytes(), 2),
            ("corrected", served["/downloads/"], (skeletons / PROFILE.skeleton_name).read_bytes(), 3),
        ):
            with self.subTest(witness=label):
                legacy = {"previous": {key: prior for key, prior, _, _ in HISTORY},
                          "candidate": {r[0]: r[column] for r in HISTORY if r[column] is not None}}
                expected = sorted(("ISSUE-MISSING", r[0]) for r in HISTORY if r[column] is None)
                got = compare(old, candidate, template=template, baseline_ids=sorted(legacy["previous"]),
                              wording={}, legacy=legacy, archive_replay=True)
                self.assertEqual(sorted(got), expected)
                print(f"historical witness {label}: {len(got)} omissions")


if __name__ == "__main__":
    if sys.argv[1:] == ["--real-evidence"]:
        if not os.environ.get("CYS_SAVED_V2_EVIDENCE"):
            sys.exit("set CYS_SAVED_V2_EVIDENCE for the required archive replay")
        result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromModule(sys.modules[__name__]))
        print(f"real evidence: {result.testsRun - len(result.skipped)} executed, {len(result.skipped)} skipped")
        sys.exit(0 if result.wasSuccessful() and result.testsRun and not result.skipped else 1)
    unittest.main()
