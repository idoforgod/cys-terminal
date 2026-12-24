#!/usr/bin/env python3
"""Slice 2 gates on the actual staged subject and offline rendered issue text."""
from copy import deepcopy
import io
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import unittest
from unittest import mock
from zipfile import ZipFile

from test_known_issue_carry import CHECKER, MARKER, RELEASE, SCRIPTS, WORDS, digest, load_script, row

STAGED = SCRIPTS / "render_known_issue_evidence.py"
HEADINGS = {"ko": "알려진 문제", "en": "Known issues"}
NOTE_PATH = "docs/RELEASE_NOTES_0.15.5.md"
PAGE_PATH = "downloads/index.html"


def html(content, style=""):
    return ("<!doctype html><html lang=ko><head><meta charset=utf-8>"
            + (f"<style>{style}</style>" if style else "")
            + "</head><body><main>" + MARKER + "<h2>Known issues</h2>"
            + content + "</section></main></body></html>").encode()


def kit(page, **others):
    stream = io.BytesIO()
    with ZipFile(stream, "w") as bundle:
        bundle.writestr(PAGE_PATH, page)
        for path, contents in others.items():
            bundle.writestr(path, contents)
    return stream.getvalue()


def notes(words=WORDS):
    return "\n\n".join("## " + HEADINGS[locale] + "\n\n"
                       + "\n".join("- " + clauses[locale] for clauses in words.values())
                       for locale in HEADINGS).encode()


class StagedControls(unittest.TestCase):
    def setUp(self):
        self.previous = html(row("alpha") + row("beta"))
        self.checker = load_script(SCRIPTS, "check_known_issue_carry")

    def inputs(self, page=None, *, full=None, body=None, asset_files=None, fields=None):
        candidate = page if page is not None else self.previous
        body = body if body is not None else f"See the full notes in {NOTE_PATH}.\n".encode()
        full = full if full is not None else notes()
        bundle = kit(candidate, **(asset_files or {}))
        record = {
            "release": RELEASE, "previous_page_sha256": digest(self.previous),
            "candidate_page_sha256": digest(candidate), "baseline_ids": sorted(WORDS),
            "wording": deepcopy(WORDS), "fixed": [],
            "stage": {"kit_sha256": digest(bundle), "draft_body_sha256": digest(body),
                      "notes": {"ref": RELEASE["commit"], "path": NOTE_PATH,
                                "sha256": digest(full), "headings": HEADINGS}},
        }
        if fields:
            fields(record)
        approval = json.dumps(record, ensure_ascii=False, sort_keys=True).encode()
        return dict(previous=self.previous, candidate=candidate, bundle=bundle, body=body,
                    full_notes=full, release=RELEASE, approval_bytes=approval,
                    approval_sha256=digest(approval))

    def stage(self, inputs, **kwargs):
        if not STAGED.is_file():
            errs = self.checker.check_carry(
                **{k: v for k, v in inputs.items() if k not in ("bundle", "body", "full_notes")},
                evidence_dir=kwargs.get("evidence_dir"),
            )
            if errs and not kwargs.get("baseline_may_refuse"):
                self.fail(f"never reached the Slice 1 parsed result: {errs}")
            return {"verdict": "REFUSE" if errs else "PARSED-ONLY-PASS",
                    "promotion_ready": False, "errors": errs}
        kwargs.pop("baseline_may_refuse", None)
        return self.checker.check_staged(**inputs, **kwargs)

    def assert_refused(self, subject, code):
        self.assertFalse(subject["promotion_ready"])
        self.assertIn(code, [item[0] for item in subject["errors"]], subject)

    def test_b11_exact_stage_subject_and_tampered_inputs(self):
        record = self.inputs()
        for key, changed in (
            ("candidate", record["candidate"] + b"\n"),
            ("bundle", kit(record["candidate"], **{"downloads/extra.css": b"p{color:red}"})),
            ("body", record["body"] + b"fixture drift"),
            ("full_notes", record["full_notes"] + b"fixture drift"),
            ("release", dict(RELEASE, tree="c"*40)),
        ):
            with self.subTest(field=key):
                result = self.stage(dict(record, **{key: changed}), baseline_may_refuse=True,
                                    observer=lambda *a, **kw: self.fail("tamper reached the browser"))
                expected = {"candidate": "PAGE-DIGEST", "release": "RELEASE-IDENTITY"}.get(key, "STAGE-DIGEST")
                self.assert_refused(result, expected)
        good = self.stage(record)
        self.assertEqual(good["verdict"], "STAGED-EVIDENCE-PASS", good)
        self.assertFalse(good["promotion_ready"])
        self.assertEqual(good["checked"]["kit_sha256"], digest(record["bundle"]))
        self.assertEqual(good["checked"]["draft_body_sha256"], digest(record["body"]))
        self.assertEqual(good["checked"]["candidate_page_sha256"], digest(record["candidate"]))
        self.assertEqual(good["checked"]["release"], RELEASE)

    def test_b12_parsed_receipt_and_missing_renderer_cannot_clear_stage(self):
        subject = self.inputs()
        for control in (None, {"verdict": "PARSED-ONLY-PASS", "promotion_ready": False}):
            with self.subTest(receipt=control):
                answer = self.stage(subject, observer=lambda *a, **kw: control)
                self.assertEqual(answer["verdict"], "UNMEASURED", answer)
                self.assert_refused(answer, "RENDER-UNMEASURED")

    def test_b2_visibility_and_note_locale_require_both_approved_clauses(self):
        explicit = "".join(f'<div lang="{lang}">' + "".join(
            f'<p data-cys-issue-id="{key}">{clauses[lang]}</p>' for key, clauses in WORDS.items()) + "</div>"
                           for lang in HEADINGS)
        for label, page in (("shared", self.previous), ("explicit", html(explicit))):
            with self.subTest(shape=label):
                result = self.stage(self.inputs(page))
                self.assertEqual(result["verdict"], "STAGED-EVIDENCE-PASS", result)
        swapped = notes({key: {"ko": val["en"], "en": val["ko"]} for key, val in WORDS.items()})
        wrong = self.stage(self.inputs(full=swapped))
        self.assert_refused(wrong, "NOTES-ISSUE-MISSING")
        self.assertIn(("NOTES-ISSUE-MISSING", "alpha:ko"), wrong["errors"])
        changed = row("alpha").replace("The first issue remains.", "A generic substitute.")
        bad_page = self.stage(self.inputs(html(changed + row("beta"))), baseline_may_refuse=True)
        self.assert_refused(bad_page, "ISSUE-WORDING")

    def test_b3_actual_browser_computed_geometry(self):
        page = html(row("alpha") + row("beta")).replace(b"<h2>Known issues</h2>", b"<h2>Known issues</h2><pre>" + b"Fixture\n"*100 + b"</pre>")
        with self.subTest(control="below the fold"):
            good = self.stage(self.inputs(page))
            self.assertEqual(good["verdict"], "STAGED-EVIDENCE-PASS", good)
        for css in (
            '[data-cys-issue-id="alpha"]{display:none}',
            'main{visibility:hidden}',
            'main{opacity:0}',
            '[data-cys-issue-id="alpha"]{height:0;overflow:hidden}',
            '@media(max-width:500px){[data-cys-issue-id="alpha"]{display:none}}',
        ):
            with self.subTest(css=css):
                result = self.stage(self.inputs(html(row("alpha") + row("beta"), css)))
                self.assert_refused(result, "RENDER-UNMEASURED")

    def test_b3_actual_browser_color_and_overlap(self):
        for label, css in (
            ("same color", 'main{background:#222}[data-cys-issue-id="alpha"]{color:#222}'),
            ("overlay", '#cover{position:absolute;inset:0;background:white}'),
            ("pointer-free overlay", '#cover{position:absolute;inset:0;background:white;pointer-events:none}'),
        ):
            with self.subTest(control=label):
                styled = f'<div style="position:relative">{row("alpha")}<div id="cover"></div></div>{row("beta")}'
                result = self.stage(self.inputs(html(styled, css)))
                self.assert_refused(result, "RENDER-UNMEASURED")

    def test_b3_resource_and_observation_fail_closed(self):
        bound = self.previous.replace(b"</head>", b'<link rel="stylesheet" href="main.css"></head>')
        with self.subTest(control="bound stylesheet"):
            closed = self.stage(self.inputs(bound, asset_files={"downloads/main.css": b"p { color:black }"}))
            self.assert_refused(closed, "RENDER-UNMEASURED")
        for raw in (b'p{font-family:test}@font-face{font-family:test;src:url(tampered.woff2)}',
                    b'@import "https://example.invalid/never-fetch.css";',
                    b"p{color:black}</style><p>unexpected markup</p>"):
            with self.subTest(css=raw):
                value = self.stage(self.inputs(bound, asset_files={"downloads/main.css": raw}))
                self.assert_refused(value, "RENDER-UNMEASURED")
        with self.subTest(control="external load"):
            page = html(row("alpha") + row("beta") + '<img src="https://example.invalid/never-fetch.png">')
            self.assert_refused(self.stage(self.inputs(page)), "RENDER-UNMEASURED")
        with self.subTest(control="substitute observation"):
            forged = self.stage(self.inputs(), observer=lambda *a, **kw: {
                "mode": "offline-headless", "document_sha256": "f"*64,
                "viewports": [{"width": 1024, "findings": []}], "engine": "dummy Chrome",
            })
            self.assert_refused(forged, "RENDER-UNMEASURED")
        with self.subTest(control="renderer timeout"):
            raised = mock.Mock(side_effect=TimeoutError("fixture timeout"))
            failure = self.stage(self.inputs(), observer=raised)
            self.assertEqual(failure["verdict"], "UNMEASURED")
            self.assert_refused(failure, "RENDER-UNMEASURED")

    def test_b5_short_body_and_full_notes_positive_negative(self):
        for subject in (
            self.inputs(body=b"No delegation here."),
            self.inputs(body=b"See docs/RELEASE_NOTES_0.15.4.md."),
            self.inputs(fields=lambda a: a["stage"]["notes"].update(ref="d"*40)),
        ):
            with self.subTest(body=subject["body"], approval=subject["approval_bytes"]):
                self.assert_refused(self.stage(subject), "NOTES-DELEGATION")
        prior = deepcopy(WORDS)
        prior["gamma"] = {"ko": "이미 고친 문제입니다.", "en": "The old issue remains."}
        previous = html(row("alpha") + row("beta") + '<p data-cys-issue-id=gamma>이미 고친 문제입니다. The old issue remains.</p>')
        self.previous = previous
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as root:
            proof = Path(root) / "proof.txt"
            proof.write_bytes(b"before failed; after passed")
            def approved(record):
                record.update(baseline_ids=sorted(prior), wording=prior,
                              required_platforms={"gamma": ["macos"]}, fixed=[{
                                  "issue_id": "gamma", "platforms": ["macos"], "status": "FIXED",
                                  "before": "failed", "after": "passed", "evidence": proof.name,
                                  "evidence_sha256": digest(proof.read_bytes()), **RELEASE,
                              }])
            subject = self.inputs(html(row("alpha") + row("beta")), full=notes(prior), fields=approved)
            self.assert_refused(self.stage(subject, evidence_dir=Path(root)), "NOTES-FIXED-STILL-OPEN")
            good = self.stage(self.inputs(html(row("alpha") + row("beta")), fields=approved), evidence_dir=Path(root))
            self.assertEqual(good["verdict"], "STAGED-EVIDENCE-PASS", good)
            body = f"See {NOTE_PATH}.\n\n## Known issues\n\n- The old issue remains.\n".encode()
            unresolved = self.stage(self.inputs(html(row("alpha") + row("beta")), body=body, fields=approved),
                                    evidence_dir=Path(root))
            self.assert_refused(unresolved, "NOTES-FIXED-STILL-OPEN")

    def test_b3_observer_cannot_supply_different_wording_under_identical_anchors(self):
        def swap_wording(documents):
            return {
                "mode": "offline-headless", "engine": "Google Chrome fixture",
                "subjects": {d["surface"]: d["sha256"] for d in documents},
                "resources": {d["surface"]: {p: digest(data) for p, data in d["styles"].items()} for d in documents},
                "viewports": [
                    {"surface": d["surface"], "width": width, "observations": [
                        {"anchor": a["key"], "visible": True, "reason": "", "text": "different painted text"}
                        for a in d["anchors"]]}
                    for d in documents for width in (1024, 400)
                ],
            }

        self.assert_refused(self.stage(self.inputs(), observer=swap_wording), "RENDER-UNMEASURED")

    def test_fix_f1_glyph_paint_is_required_for_every_clause(self):
        carrier = '[data-cys-issue-id="alpha"]'
        body = row("alpha") + row("beta")
        controls = {
            "transparent glyph fill": f"{carrier}{{-webkit-text-fill-color:transparent}}",
            "zero alpha colour": f"{carrier}{{color:rgba(0,0,0,0)}}",
            "same carrier pseudo cover": f"{carrier}{{position:relative}}"
                                         f'{carrier}::after{{content:"";position:absolute;inset:0;background:white}}',
            "partial clause cover": f"{carrier}{{position:relative}}"
                                    f'{carrier}::after{{content:"";position:absolute;left:0;top:0;bottom:0;width:115px;background:white}}',
            "offscreen indent": f"{carrier}{{text-indent:-100vw}}",
            "scale zero": f"{carrier}{{transform:scale(0)}}",
            "clip path": f"{carrier}{{clip-path:inset(100%)}}",
            "zero font": f"{carrier}{{font-size:0}}",
            "one pixel font": f"{carrier}{{font-size:1px}}",
            "ancestor filter": "main{filter:blur(4px)}",
            "ancestor opacity": "main{opacity:0.05}",
            "content visibility": f"{carrier}{{content-visibility:hidden}}",
            "clipped ancestor": "main{height:0;overflow:hidden}",
        }
        for label, css in controls.items():
            with self.subTest(paint=label):
                result = self.stage(self.inputs(html(body, css)))
                self.assertIn(result["verdict"], ("REFUSE", "UNMEASURED"), result)
        closed = html(f"<details>{row('alpha')}</details>{row('beta')}")
        self.assert_refused(self.stage(self.inputs(closed)), "RENDER-UNMEASURED")

    def test_fix_f2_original_stylesheet_link_controls_layout(self):
        bound = self.previous.replace(b"</head>", b'<link rel="stylesheet" href="main.css"></head>')
        css = b'html:has(link[rel="stylesheet"]) [data-cys-issue-id="alpha"]{display:none}'
        result = self.stage(self.inputs(bound, asset_files={"downloads/main.css": css}))
        self.assert_refused(result, "RENDER-UNMEASURED")

    def test_fix_f3_notes_delegation_must_be_visible_and_effective(self):
        target = f"https://github.com/idoforgod/cys-terminal/blob/{RELEASE['commit']}/{NOTE_PATH}"
        for label, body in (
            ("comment", f"<!-- See {NOTE_PATH}. -->\nA short body."),
            ("link title only", f'[Read more](https://example.invalid/other "{NOTE_PATH}")'),
            ("label disagrees with target", f"[{NOTE_PATH}](https://example.invalid/other)"),
            ("correct target and hidden label", f"[<span hidden>Read notes</span>]({target})"),
        ):
            with self.subTest(delegation=label):
                self.assert_refused(self.stage(self.inputs(body=body.encode())), "RENDER-UNMEASURED")
        positive = self.stage(self.inputs(body=f"[Read notes]({target})".encode()))
        self.assert_refused(positive, "RENDER-UNMEASURED")

    def test_fix_m2_zip_member_alias_and_bounded_cli_read(self):
        with self.subTest(control="noncanonical ZIP alias"):
            aliased = self.inputs(asset_files={"downloads//index.html": self.previous})
            self.assert_refused(self.stage(aliased), "STAGE-DIGEST")
        with TemporaryDirectory(prefix="row34-read-limit-") as scratch:
            paths = {}
            for name, data in (("previous-page", self.previous), ("candidate-page", self.previous),
                               ("approval", b"{}"), ("kit", b""), ("draft-body", b""), ("full-notes", b"")):
                paths[name] = Path(scratch) / name
                paths[name].write_bytes(data)
            with paths["kit"].open("wb") as fp:
                fp.truncate(self.checker.EVIDENCE_LIMIT + 1)
            args = [item for name, path in paths.items() for item in ("--" + name, str(path))]
            args += [item for name, value in RELEASE.items() for item in ("--" + name, value)]
            args += ["--approval-sha256", digest(b"{}")]
            reads = []
            original = Path.read_bytes

            def read_as_before(path):
                if path == paths["kit"]:
                    reads.append(path)
                return original(path)

            from contextlib import redirect_stdout
            out = io.StringIO()
            with mock.patch.object(Path, "read_bytes", read_as_before), redirect_stdout(out):
                rc = self.checker.main(args)
            self.assertEqual(reads, [], "CLI loaded an oversized artifact before enforcing its limit")
            self.assertEqual(rc, 2)
            self.assertEqual(json.loads(out.getvalue())["verdict"], "UNMEASURED")

    def test_fix_f4_browser_process_groups_do_not_survive_success(self):
        renderer = load_script(SCRIPTS, "render_known_issue_evidence")
        original = subprocess.Popen
        groups = []

        def observe_launch(*args, **kwargs):
            child = original(*args, **kwargs)
            if kwargs.get("start_new_session"):
                groups.append(child.pid)
            return child

        with mock.patch.object(renderer.subprocess, "Popen", side_effect=observe_launch):
            result = self.stage(self.inputs(), observer=renderer.observe)
        self.assertEqual(result["verdict"], "STAGED-EVIDENCE-PASS", result)
        self.assertTrue(groups)
        self.assertEqual([pid for pid in groups if live_group_members(pid)], [])

    @unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "retained archive required")
    def test_b5_exact_archived_short_body_delegation(self):
        root = Path(os.environ["CYS_SAVED_V2_EVIDENCE"])
        body = (root / "0155-release/publish-pub/check-pre-v0.15.5-20261210-131044/body.txt").read_bytes()
        full = (root / "0155-d5/export-a7d87a24/docs/RELEASE_NOTES_0.15.5.md").read_bytes()
        self.assertEqual(digest(body), "9c395488d67211958dd2c5fdf8ecf8c774590f90bd7ef6dcbcb804cdc6482792")
        self.assertEqual(digest(full), "7f2b0964d94cafc1e0943fa3dd2d1192ef41d6a8e473d7e332a39b03d8d3cf9d")
        release = dict(RELEASE, commit="a7d87a241e2ee80869794f12a84c87c3d5d12984")
        proof = {"path": NOTE_PATH, "ref": release["commit"], "sha256": digest(full)}
        bad = body.replace(NOTE_PATH.encode(), b"docs/RELEASE_NOTES_0.15.4.md")
        if not STAGED.is_file():
            self.assertEqual(self.stage(self.inputs(body=body, full=full))["verdict"], "PARSED-ONLY-PASS")
            old_errors = self.stage(self.inputs(body=bad, full=full))["errors"]
            self.assertIn(("NOTES-DELEGATION", "draft body"), old_errors)
        else:
            self.assertTrue(self.checker.notes_delegated(body, full, proof, release))
            self.assertFalse(self.checker.notes_delegated(bad, full, proof, release))
            self.assertFalse(self.checker.notes_delegated(body, full + b"\n", proof, release))


def live_group_members(group):
    lines = subprocess.check_output(["/bin/ps", "-axo", "pid=,pgid=,stat="], text=True).splitlines()
    rows = [line.split() for line in lines]
    return [int(pid) for pid, pgid, state in rows if int(pgid) == group and "Z" not in state]


class InterruptedObserver(unittest.TestCase):
    def test_fix_f4_interruption_reaps_hung_renderer_descendants(self):
        tests = Path(__file__).parent
        for signum in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=signum.name), TemporaryDirectory(prefix="row34-interrupt-") as temp:
                cert = Path(temp) / "group"
                launcher = (
                    "import sys\n"
                    "from pathlib import Path\n"
                    "from test_known_issue_stage import StagedControls, SCRIPTS, load_script\n"
                    "fixture=StagedControls(); fixture.setUp()\n"
                    "renderer=load_script(SCRIPTS,'render_known_issue_evidence')\n"
                    "payload='import os,pathlib,subprocess,sys,time; "
                    "child=subprocess.Popen([sys.executable,\"-c\",\"import time; time.sleep(30)\"]); "
                    "pathlib.Path(sys.argv[1]).write_text(f\"{os.getpgrp()} {child.pid}\"); time.sleep(30)'\n"
                    "def observe(documents):\n"
                    " renderer._run([sys.executable,'-c',payload,sys.argv[1]],Path(sys.argv[1]).parent)\n"
                    "fixture.stage(fixture.inputs(), observer=observe)\n"
                )
                env = dict(os.environ, PYTHONPATH=os.pathsep.join(filter(None, (str(tests), os.environ.get("PYTHONPATH")))))
                caller = subprocess.Popen([sys.executable, "-B", "-c", launcher, str(cert)],
                                          env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                group = None
                try:
                    until = time.monotonic() + 8
                    while not cert.is_file() and caller.poll() is None and time.monotonic() < until:
                        time.sleep(0.025)
                    self.assertTrue(cert.is_file(), "the real staged observer never launched the fixture")
                    group, descendant = map(int, cert.read_text().split())
                    self.assertIn(descendant, live_group_members(group))
                    caller.send_signal(signum)
                    caller.communicate(timeout=8)
                    self.assertEqual(live_group_members(group), [], "an interrupted renderer left its group running")
                finally:
                    if group and live_group_members(group):
                        os.killpg(group, signal.SIGKILL)
                    if caller.poll() is None:
                        caller.kill()
                    caller.communicate(timeout=5)


if __name__ == "__main__":
    if sys.argv[1:] == ["--real-evidence"]:
        if not os.environ.get("CYS_SAVED_V2_EVIDENCE"):
            sys.exit("set CYS_SAVED_V2_EVIDENCE for the required archive replay")
        result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromModule(sys.modules[__name__]))
        print(f"real evidence: {result.testsRun - len(result.skipped)} executed, {len(result.skipped)} skipped")
        sys.exit(0 if result.wasSuccessful() and result.testsRun and not result.skipped else 1)
    unittest.main()
