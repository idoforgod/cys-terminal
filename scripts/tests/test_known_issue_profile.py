"""Tests of the closed render profile through the staged release check."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

import html5lib

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_known_issue_carry import HISTORY, RELEASE, SCRIPTS, digest, load_script, row
import test_known_issue_stage as staged
from test_known_issue_stage import NOTE_PATH, html, kit, live_group_members


class Profile(unittest.TestCase):
    def setUp(self):
        self.fixture = staged.StagedControls()
        self.fixture.setUp()
        self.renderer = load_script(SCRIPTS, "render_known_issue_evidence")
        self.checker = self.fixture.checker
        self.content = row("alpha") + row("beta")

    def stage(self, **kwargs):
        return self.fixture.stage(self.fixture.inputs(**kwargs), observer=self.renderer.observe)

    def preflight_refusal(self, **kwargs):
        with mock.patch.object(self.renderer, "process_group", side_effect=ValueError("launch tripwire")) as launch:
            result = self.stage(**kwargs)
        self.fixture.assert_refused(result, "RENDER-UNMEASURED")
        self.assertEqual(result["verdict"], "UNMEASURED")
        launch.assert_not_called()

    def test_authored_css_is_closed_before_any_browser_launch(self):
        cases = {
            "N1 mute background": "p{color:transparent}p::highlight(cys-paint){background-color:black!important}",
            "n1 important suppression": "p::highlight(cys-paint){color:black!important}",
            "CDO": "<!-- p{color:black}",
            "CDC": "p{color:black} -->",
            "parse error": "p{color:}",
            "implicit EOF close": "p{color:black",
            "unexpected top-level token": "!!",
            "charset": '@charset "utf-8"; p{color:black}',
            "unknown at rule": "@layer x {p{color:black}}",
            "identifier escape": r".fir\73 t{color:black}",
            "property escape": r"p{col\6f r:black}",
            "comment split": "p{col/**/or:black}",
            "selection": "p::selection{color:white}",
            "pseudo-content": 'p::before{content:"hidden"}',
            "attribute": "p[class=first]{color:black}",
            "universal": "*{color:black}",
            "custom property": "p{--ink:black;color:var(--ink)}",
            "import": '@import "known.css";',
            "url": 'p{background-color:url("known.css")}',
            "unapproved media width": "@media (width: 399px){p{color:black}}",
            "at rule nested": "@media (width:400px){@media (width:400px){p{color:black}}}",
            "animation": "p{animation:none}",
            "transition": "p{transition:color 1s}",
            "position": "p{position:absolute}",
            "alpha": "p{color:#0000}",
            "shorthand": "p{background:black}",
            "sub-floor": "p{font-size:11px}",
            "text-shadow": "p{text-shadow:1px 1px black}",
            "fixed decoration": "p{text-decoration-color:red}",
            "important outside highlight": "p{color:black!important}",
        }
        for label, css in cases.items():
            with self.subTest(css=label):
                self.preflight_refusal(page=html(self.content, css))
        with self.subTest(css="inline style"):
            self.preflight_refusal(page=html(self.content.replace('<p ', '<p style="opacity:0" ', 1)))
        bound = html(self.content).replace(b"</head>", b'<link rel="stylesheet" href="main.css"></head>')
        with self.subTest(css="linked original :has"):
            self.preflight_refusal(page=bound, asset_files={"downloads/main.css":
                b'html:has(link[rel="stylesheet"]) .first{display:none}'})

        with self.subTest(css="full notes style"):
            full = staged.notes() + b"\n\n<style>p{opacity:0}</style>\n"
            self.preflight_refusal(full=full)
        with self.subTest(css="unused stylesheet"):
            self.preflight_refusal(page=html(self.content), asset_files={"downloads/main.css": b"p{color:black}"})

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "frozen census required")
    def test_measured_element_and_attribute_table_equals_frozen_census(self):
        census_file = Path(os.environ["CYS_SAVED_V2_EVIDENCE"]) / "0156-s8/row34-shape-664/census.json"
        raw = census_file.read_bytes()
        self.assertEqual(digest(raw), "81b026edef2a00a7f5d39ad50423b6c04dfb808dafff46d1c1909cf0ec7da0e9")
        census = json.loads(raw)
        groups = {"page": ("initial downloads", "D5 public", "D5 stage", "D5 read-back"),
                  "notes": ("short body", "full notes")}
        for surface, labels in groups.items():
            with self.subTest(surface=surface):
                tags = {tag for label in labels for tag in census[label]["elements"]}
                attrs = {f"{tag}.{attr}" for label in labels
                         for tag, counts in census[label]["attributes"].items() for attr in counts}
                measured = self.checker.MEASURED_SHAPES[surface]
                self.assertEqual(set(measured), tags)
                self.assertEqual({f"{tag}.{attr}" for tag, table in measured.items() for attr in table}, attrs)

    def test_designed_attributes_are_confined_to_issue_section(self):
        page = html(''.join(f'<div lang="{lang}">' +
                   ''.join(f'<p data-cys-issue-id="{key}">{clause[lang]}</p>'
                           for key, clause in staged.WORDS.items()) + '</div>' for lang in staged.HEADINGS))
        listed = html('<ul>' + row("alpha", "li") + '</ul>' + row("beta"))
        for positive in (page, listed):
            good = self.stage(page=positive)
            self.assertEqual(good["verdict"], "STAGED-EVIDENCE-PASS", good)
            self.assertFalse(good["promotion_ready"])
        for label, change in (
            ("id on a different element", html('<strong data-cys-issue-id="gamma">Text</strong>' + self.content)),
            ("id outside section", html(self.content).replace(b"</main>", b'<p data-cys-issue-id="gamma">Text</p></main>')),
            ("id outside grammar", page.replace(b'data-cys-issue-id="alpha"', b'data-cys-issue-id="Alpha"')),
            ("list id outside grammar", listed.replace(b'data-cys-issue-id="alpha"', b'data-cys-issue-id="-alpha"')),
            ("list id outside section", html(self.content).replace(b"</main>",
                                                                   b'<ul><li data-cys-issue-id="gamma">Text</li></ul></main>')),
            ("lang on a different element", page.replace(b'<div lang="ko">', b'<p lang="ko">', 1)),
            ("lang outside section", html(self.content).replace(b"</main>", b'<div lang="ko">Text</div></main>')),
            ("lang outside grammar", page.replace(b'lang="en"', b'lang="fr"')),
        ):
            with self.subTest(shape=label):
                self.preflight_refusal(page=change)

    def test_only_literal_warning_cluster_is_admitted(self):
        good = self.stage(page=html(self.content + '<p>⚠️ Warning</p>'))
        self.assertEqual(good["verdict"], "STAGED-EVIDENCE-PASS", good)
        for markup in ('Other️', '⚠︎', '⚠&#65039;', '&#9888;️', '&#9888;&#65039;',
                       '<strong>⚠</strong>️', 'Text\u200b', 'Text&ZeroWidthSpace;', 'Text&nbsp;',
                       'Text\u202e', 'Text\t'):
            with self.subTest(markup=markup):
                self.preflight_refusal(page=html(self.content + f'<p>{markup}</p>'))

    def test_whole_document_and_release_href_are_closed_before_launch(self):
        href = f"https://github.com/idoforgod/cys-terminal/releases/tag/v{RELEASE['version']}"
        for raw in (
            html(self.content + f'<p><a href="{href}/elsewhere">Notes</a></p>'),
            html(self.content + '<p><a href="/downloads/cys_0.0.1_x64.dmg">Download</a></p>'),
            html(self.content + '<strong hidden>Text</strong>'),
            html(self.content + '<bdo dir="rtl">Text</bdo>'),
            html(self.content).replace(b'lang=ko', b'lang=ko lang=en'),
            html(self.content + '<p>Incorrect nesting</main></p>'),
            html(self.content + '<!-- new unapproved comment -->'),
            html(self.content).replace(b'<html', b'<!doctype html><html'),
        ):
            with self.subTest(page=raw):
                self.preflight_refusal(page=raw)

    def test_bidi_and_hidden_break_refuse_at_their_independent_boundaries(self):
        bidi = self.content.replace("The first issue remains.", '<bdo dir="rtl">The first issue remains.</bdo>')
        self.preflight_refusal(page=html(bidi))
        hidden_break = self.content.replace("first issue", 'first<br class="muted">issue')
        with mock.patch.object(self.checker, "validate_shape"):
            got = self.stage(page=html(hidden_break, ".muted{display:none}"))
        self.fixture.assert_refused(got, "ISSUE-WORDING")

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "pinned nesting census required")
    def test_measured_parent_child_table_equals_frozen_nesting_census(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"])
        raw = (root / "0156-s8/W3-ROW34-SLICE2-HTML-SHAPE-CENSUS-664-ADD1-NESTING.json").read_bytes()
        self.assertEqual(digest(raw), "f01400e0765401f8ef1ff8e0de0c2886e0797e143260a7ba12f0db25a20685bc")
        kinds = json.loads(raw)["by_kind"]
        for surface, kind in (("page", "downloads"), ("notes", "notes")):
            with self.subTest(surface=surface):
                expected = {parent: set(children) for parent, children in kinds[kind]["parents"].items()}
                actual = {parent: set(children) for parent, children in self.checker.MEASURED_NESTING[surface].items()}
                self.assertEqual(expected, actual)

    def reviewer_inputs(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"]) / "0156-s8/review-662-row34-shape-code-delta"
        approval = (root / "approval.json").read_bytes()
        return {
            "previous": (root / "previous.html").read_bytes(), "candidate": (root / "candidate.html").read_bytes(),
            "bundle": (root / "stage.zip").read_bytes(), "body": (root / "draft.md").read_bytes(),
            "full_notes": (root / "notes.md").read_bytes(), "release": json.loads(approval)["release"],
            "approval_bytes": approval, "approval_sha256": digest(approval),
        }

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "pinned reader specimen required")
    def test_reader_block_split_fails_nesting_before_any_wording_check(self):
        with mock.patch.object(self.checker, "verified_observations") as verify, \
                mock.patch.object(self.renderer, "process_group", side_effect=ValueError("launch tripwire")) as launch:
            got = self.fixture.stage(self.reviewer_inputs(), observer=self.renderer.observe)
        self.fixture.assert_refused(got, "RENDER-UNMEASURED")
        self.assertTrue(any("li > h2" in detail for _, detail in got["errors"]), got)
        verify.assert_not_called()
        launch.assert_not_called()

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "pinned reader specimen required")
    def test_reader_block_split_fails_browser_wording_with_preflight_bypassed(self):
        with mock.patch.object(self.checker, "validate_shape"):
            got = self.fixture.stage(self.reviewer_inputs(), observer=self.renderer.observe)
        self.fixture.assert_refused(got, "ISSUE-WORDING")
        failures = [detail for code, detail in got["errors"] if code == "ISSUE-WORDING"]
        self.assertTrue(any("1024" in detail for detail in failures), got)
        self.assertTrue(any("400" in detail for detail in failures), got)

    def test_source_warning_sequence_in_both_markdown_paths(self):
        suffix = "⚠️ Warning".encode()
        admitted = self.stage(body=f"{NOTE_PATH}\n\n".encode() + suffix,
                              full=staged.notes() + b"\n\n" + suffix)
        self.assertEqual(admitted["verdict"], "STAGED-EVIDENCE-PASS", admitted)
        for spelling in ("&#9888;&#65039;", "&#x26a0;&#xfe0f;", "⚠&lrm;️", "<strong>⚠</strong>️", "⚠︎"):
            with self.subTest(spelling=spelling):
                value = spelling.encode() + b" Warning"
                self.preflight_refusal(body=f"{NOTE_PATH}\n\n".encode() + value)
                self.preflight_refusal(full=staged.notes() + b"\n\n" + value)

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "pinned reader drafts required")
    def test_reader_markdown_drafts_are_refused_by_source_spelling(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"]) / "0156-s8/review-662-row34-shape-code-delta"
        for name in ("draft-encoded.md", "draft-split.md"):
            with self.subTest(specimen=name):
                inputs = self.reviewer_inputs()
                inputs["candidate"] = inputs["previous"]
                inputs["bundle"] = kit(inputs["candidate"])
                inputs["body"] = (root / name).read_bytes()
                approval = json.loads(inputs["approval_bytes"])
                approval["candidate_page_sha256"] = digest(inputs["candidate"])
                approval["stage"]["kit_sha256"] = digest(inputs["bundle"])
                approval["stage"]["draft_body_sha256"] = digest(inputs["body"])
                inputs["approval_bytes"] = json.dumps(approval).encode()
                inputs["approval_sha256"] = digest(inputs["approval_bytes"])
                with mock.patch.object(self.renderer, "process_group", side_effect=ValueError("launch tripwire")) as launch:
                    got = self.fixture.stage(inputs, observer=self.renderer.observe)
                self.fixture.assert_refused(got, "RENDER-UNMEASURED")
                self.assertTrue(any("warning" in detail.lower() for _, detail in got["errors"]), got)
                launch.assert_not_called()

    def test_natural_wrap_preserves_browser_wording(self):
        sentence = ("The first issue remains after a normal line wrap. " * 6).strip()
        candidate = html(row("alpha").replace(staged.WORDS["alpha"]["en"], sentence) + row("beta"))
        wording = {**staged.WORDS, "alpha": {**staged.WORDS["alpha"], "en": sentence}}
        fields = lambda record: record["wording"]["alpha"].update(en=sentence)
        geometry = []
        browser = self.renderer.Browser
        original = browser.evaluate

        def capture(self, expression, session, world=None):
            result = original(self, expression, session, world)
            if isinstance(result, dict) and result.get("text", "").startswith(staged.WORDS["alpha"]["ko"]):
                state = result.get("state", {})
                if state:
                    geometry.append((state["viewport"][0], state["clip"]["height"]))
            return result

        with mock.patch.object(browser, "evaluate", capture):
            got = self.stage(page=candidate, fields=fields, full=staged.notes(wording))
        self.assertTrue(any(width == 400 and height > 40 for width, height in geometry), geometry)
        self.assertEqual(got["verdict"], "STAGED-EVIDENCE-PASS", got)
        frames = {frame["width"]: frame for frame in got["render"]["viewports"] if frame["surface"] == "page"}
        self.assertEqual(set(frames), {400, 1024})
        for frame in frames.values():
            alpha = next(row for row in frame["observations"] if row["anchor"] == "alpha:ko+en")
            row_text = staged.WORDS["alpha"]["ko"] + " " + sentence
            self.assertEqual(" ".join(alpha["text"].split()), row_text)
            self.assertTrue(alpha["visible"], row_text)

    def test_no_css_carrier_is_measured_as_clipped(self):
        long_word = "A" * 350
        candidate = html(row("alpha").replace(staged.WORDS["alpha"]["en"], long_word) + row("beta"))
        fields = lambda record: record["wording"]["alpha"].update(en=long_word)
        wording = {**staged.WORDS, "alpha": {**staged.WORDS["alpha"], "en": long_word}}
        got = self.stage(page=candidate, fields=fields, full=staged.notes(wording))
        self.fixture.assert_refused(got, "ISSUE-NOT-VISIBLE")
        self.assertTrue(any("page:alpha" in detail and "clipped glyph geometry" in detail
                            for _, detail in got["errors"]), got)

    def test_exact_approved_response_and_ordinary_underlined_link(self):
        raw = html(self.content.replace("first issue", '<a href="/downloads/SHA256SUMS.txt">first issue</a>'))
        browser = self.renderer.Browser
        sent = browser.send
        samples = []

        def send(self, method, params, session):
            from base64 import b64decode
            if method == "Fetch.fulfillRequest" and params.get("responseCode") == 200:
                samples.append(digest(b64decode(params["body"])))
            return sent(self, method, params, session)

        with mock.patch.object(browser, "send", send):
            got = self.stage(page=raw)
        self.assertEqual(got["verdict"], "STAGED-EVIDENCE-PASS", got)
        self.assertFalse(got["promotion_ready"])
        self.assertIn(digest(raw), samples)
        self.assertEqual(got["checked"]["candidate_page_sha256"], digest(raw))
        self.assertEqual(got["render"]["resources"]["page"], {})

    def test_shifted_pair_is_unmeasured_after_exactly_one_capture(self):
        changes = {
            "scroll": "scrollBy(0, -1)",
            "crop": "document.body.style.marginLeft = '20px'",
            "glyph geometry": "document.querySelector('[data-cys-issue-id=alpha]').style.fontSize = '17px'",
            "animation": "document.querySelector('[data-cys-issue-id=alpha]').animate({color:['black','white']},10000)",
        }
        browser = self.renderer.Browser
        call = browser.call
        for label, js in changes.items():
            with self.subTest(state=label):
                shots = []

                def drift(self, method, params=None, session=None):
                    result = call(self, method, params, session)
                    if method == "Page.captureScreenshot":
                        shots.append(params["clip"])
                        if len(shots) == 1:
                            self.evaluate(f"({js}, true)", session)
                    return result

                raw = html(self.content).replace(b"<h2>Known issues</h2>", b"<h2>Known issues</h2><pre>" + b"Fixture\n"*100 + b"</pre>")
                with mock.patch.object(browser, "call", drift):
                    got = self.stage(page=raw)
                self.fixture.assert_refused(got, "RENDER-UNMEASURED")
                self.assertEqual(len(shots), 1, got)

    def test_closed_short_note_traversal_and_css(self):
        link = f"https://github.com/idoforgod/cys-terminal/blob/{RELEASE['commit']}/{NOTE_PATH}"
        traps = (
            f"<datalist>{NOTE_PATH}</datalist>",
            f"<datalist><p>{NOTE_PATH}</p></datalist>",
            f"<template><option>{NOTE_PATH}</option></template>",
            f"<input type=hidden value='{NOTE_PATH}'>",
            f"<title>{NOTE_PATH}</title>",
            f"<!-- {NOTE_PATH} -->",
            f"[<span hidden>Read notes</span>]({link})",
            f"[{NOTE_PATH}](https://example.invalid/wrong)",
            f"docs/RELEASE_<datalist>gap</datalist>NOTES_0.15.5.md",
        )
        for raw in traps:
            with self.subTest(short=raw):
                self.preflight_refusal(body=raw.encode())
        for raw in (NOTE_PATH, f"See this file: {NOTE_PATH}.", f"See \x60{NOTE_PATH}\x60."):
            with self.subTest(short=raw):
                got = self.stage(body=raw.encode())
                self.assertEqual(got["verdict"], "STAGED-EVIDENCE-PASS", got)
                self.assertFalse(got["promotion_ready"])
        for raw in (f"[Full notes]({link})", f"[Full notes][notes]\n\n[notes]: {link}\n", f"<{link}>"):
            with self.subTest(short=raw):
                self.preflight_refusal(body=raw.encode())
        for raw in (f"<style>p{{display:none}}</style>\n\n{NOTE_PATH}",
                    f"<p style='color:black'>{NOTE_PATH}</p>"):
            with self.subTest(short=raw):
                self.preflight_refusal(body=raw.encode())

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "archived bytes required")
    def test_exact_historical_carriers_render_at_both_widths(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"])
        pages = root / "0155-d5"
        archived_release = dict(RELEASE, commit="a7d87a241e2ee80869794f12a84c87c3d5d12984",
                                tree="82e16981797fa7b02e9ac43d202915bd6900ab46")
        prior = (root / "0155-release/publish-rollback-downloads-page.html").read_bytes()
        page = (pages / "post-run-get-downloads.html").read_bytes()
        full = (pages / "export-a7d87a24" / NOTE_PATH).read_bytes()
        self.assertEqual(digest(prior), "87d65374fb77b097ae816185fa9ef6f4707c586e64530990699fbd30cb093118")
        self.assertEqual(digest(page), "f1fa4c286af2303b5b83487e0bfe9abe690ea2037719aab7681ee451424fcdc6")
        self.assertEqual(digest(full), "7f2b0964d94cafc1e0943fa3dd2d1192ef41d6a8e473d7e332a39b03d8d3cf9d")
        legacy = {"previous": {item[0]: item[1] for item in HISTORY},
                  "candidate": {item[0]: item[3] for item in HISTORY}}
        approval = json.dumps({"release": archived_release, "previous_page_sha256": digest(prior),
                               "candidate_page_sha256": digest(page), "baseline_ids": sorted(legacy["previous"]),
                               "wording": {}, "fixed": [], "archive_replay": True, "legacy": legacy}).encode()
        target = dict(previous=prior, candidate=page, bundle=kit(page), body=b"", full_notes=full,
                      release=archived_release, approval_bytes=approval, approval_sha256=digest(approval))
        staged = self.fixture.stage(target)
        self.fixture.assert_refused(staged, "STAGE-UNMEASURED")
        anchors = []
        self.assertEqual(self.checker.check_carry(prior, page, release=archived_release, approval_bytes=approval,
                         approval_sha256=digest(approval), candidate_anchors=anchors), [])
        self.assertEqual(len(anchors), len(HISTORY))
        downloads = html5lib.parse(page.decode("utf-8"), namespaceHTMLElements=False)
        parents = {child: parent for parent in downloads.iter() for child in parent}
        warning = [node for node in downloads.iter("strong") if (node.text or "").startswith("⚠️")]
        self.assertEqual(len(warning), 1)
        anchors.append(self.checker.anchor_for(warning[0], parents, "defender-warning", "ko"))
        rendered = self.checker.markdown_html(full, preserve_html=True)
        self.checker.validate_shape(page, "page", archived_release)
        self.checker.validate_shape(rendered, "notes", archived_release)
        archive_short = root / "0155-release/publish-pub/check-pre-v0.15.5-20261210-131044/body.txt"
        self.checker.validate_shape(self.checker.markdown_html(archive_short.read_bytes(), preserve_html=True),
                                    "notes", archived_release)
        tree = html5lib.parse(rendered.decode("utf-8"), namespaceHTMLElements=False)
        parents = {child: parent for parent in tree.iter() for child in parent}
        sac = [node for node in tree.iter("p") if {"Windows 스마트 앱 컨트롤(SAC):", "Windows Smart App Control:"}
               & {item.text for item in node.findall("strong")}]
        self.assertEqual(len(sac), 1)
        note = self.checker.anchor_for(sac[0], parents, "windows-sac", "")
        documents = [
            {"surface": "page", "sha256": digest(page), "raw": page, "anchors": anchors,
             "styles": self.checker.staged_styles(target["bundle"], page)},
            {"surface": "notes", "sha256": digest(full), "raw": rendered, "anchors": [note], "styles": {}},
        ]
        receipt = self.renderer.observe(documents)
        print("historical pixel minima:", [(frame["surface"], frame["width"],
              [(r["anchor"], r.get("minimum_changed_pixels"), r["reason"]) for r in frame["observations"]])
              for frame in receipt["viewports"]])
        self.assertEqual(self.checker.verified_observations(receipt, documents), [])
        for frame in receipt["viewports"]:
            if frame["surface"] == "page":
                witness = next(r for r in frame["observations"] if r["anchor"] == "defender-warning:ko")
                self.assertTrue(witness["warning_cluster_measured"], witness)


class Cancellation(unittest.TestCase):
    def test_group_kill_boundary_restores_signals_without_leaking(self):
        launcher = Path(__file__).with_name("known_issue_profile_signal_control.py")
        for mode in ("launch", "double", "timeout", "exception", "success"):
            with self.subTest(exit=mode), TemporaryDirectory() as tmp:
                witness = Path(tmp) / "owned"
                result = subprocess.run([sys.executable, "-B", str(launcher), mode, str(witness)],
                                        capture_output=True, text=True, timeout=45)
                owned = int(witness.read_text().split()[0]) if witness.is_file() else None
                try:
                    self.assertIsNotNone(owned, result.stderr)
                    self.assertEqual(live_group_members(owned), [], result.stderr)
                    self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                finally:
                    if owned and live_group_members(owned):
                        os.killpg(owned, signal.SIGKILL)


if __name__ == "__main__":
    unittest.main()
