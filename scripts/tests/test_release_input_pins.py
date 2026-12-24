#!/usr/bin/env python3
"""Row 35 slice A: an approved input record, independent of the publication kit."""
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import unittest
from unittest import mock
import urllib.request

from test_download_page_v2 import SCRIPTS, VERSION, load_script, replay, saved_inputs


PREVIOUS = "0.15.4"
AFTER_CHECKER = "40595fa6b42673cd59c3750109828343ab8811b5453a9ce847956e94509ecc1b"
BEFORE_CHECKER = "761de0c6af795d634c82bd436d793fcdba7e5c9fe2b72a4b268336d9e36aef38"
BEFORE_DOWNLOADS = "fa2d84c4fe3794e55c68b7d52047afdbdf8afbe2a773a1b19d2a8135db8acd7c"
AFTER_BLOCK = "a56c50271f0bb5fd7d73c2837fc4bbb819ceea15ff011ab1bde6ab59e83ffa21"
AFTER_SKELETONS = {
    "index.skeleton": "16f06149b4d48209c66caf816f89e510464edad56ef5a5b5414129c4fcbcb845",
    "downloads-index.skeleton": "b67998478e77b8d48dea47a1de1d3bfa0e48c1a818ae03355c024ee330f2084d",
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def pinned(path, expected):
    data = path.read_bytes()
    if sha(data) != expected:
        raise AssertionError(f"input witness differs from its recorded digest: {path}")
    return data


@unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "requires the pinned offline captures")
class ReleaseInputPins(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        evidence = Path(os.environ["CYS_SAVED_V2_EVIDENCE"])
        cls.skeletons, cls.served = saved_inputs(evidence)
        cls.checker = SCRIPTS / "download_page_check.py"
        pinned(cls.checker, AFTER_CHECKER)
        rollback = evidence / "0155-d5/pageonly-20261210-162101/rollback-kit"
        pinned(rollback / "download_page_check.py", BEFORE_CHECKER)
        cls.before_page = pinned(rollback / "downloads-index.skeleton", BEFORE_DOWNLOADS)
        cls.block = pinned(evidence / "0155-d5/CAND-HEAD-known-issues-0.15.5.html", AFTER_BLOCK)
        cls.after_pages = {name: pinned(cls.skeletons / name, value) for name, value in AFTER_SKELETONS.items()}

    def approval(self, **overrides):
        record = {
            "schema_version": 1,
            "version": VERSION,
            "previous": PREVIOUS,
            "checker_sha256": AFTER_CHECKER,
            "skeletons": dict(AFTER_SKELETONS),
            "js_pins": {"./js/home.js": sha(self.served["/js/home.js"])},
            "tool_pins": dict.fromkeys((
                "homepage-switch.py", "download_page_advisory.py",
                "homepage-kit/kit.py", "homepage-kit/transport.py",
            ), "b" * 64),
            "sums_sha256": "c" * 64,
            "before_sums_sha256": "d" * 64,
            "predecessor_pages": dict.fromkeys(("index.html", "downloads/index.html"), "e" * 64),
            "target_enrollment_sha256": None,
        }
        record.update(overrides)
        return json.dumps(record, sort_keys=True).encode()

    def check(self, approval_bytes, expected_sha=None):
        verifier = load_script(SCRIPTS, "verify-release-remote")
        ok, why, requests = replay(verifier, self.skeletons, self.served)
        self.assertTrue(ok, "row 30's actual saved replay must reach the approval check: " + why)
        self.assertTrue(requests)  # injected response table, never live transport
        script = SCRIPTS / "check_release_input_pins.py"
        if not script.is_file():
            # Current release verification accepts the replay without consulting the separate approval.
            return []
        preflight = load_script(SCRIPTS, script.stem)
        tripwire = AssertionError("standalone input preflight must not stage or contact transport")
        with mock.patch.object(os, "mkdir", side_effect=tripwire), \
             mock.patch.object(socket, "create_connection", side_effect=tripwire), \
             mock.patch.object(urllib.request, "urlopen", side_effect=tripwire), \
             mock.patch.object(subprocess, "run", side_effect=tripwire):
            return preflight.check_inputs(
                approval_bytes=approval_bytes, approval_sha256=expected_sha or sha(approval_bytes),
                version=VERSION, previous=PREVIOUS, checker_path=self.checker,
                skeleton_dir=self.skeletons,
            )

    def test_exact_after_inputs_and_saved_render_pass(self):
        self.assertEqual(self.before_page.count(self.block), 0)
        self.assertEqual(self.after_pages["downloads-index.skeleton"].count(self.block), 1)
        self.assertEqual(self.check(self.approval()), [])

    def test_stale_checker_pin_refuses_with_both_after_pages(self):
        self.assertEqual(self.check(self.approval(checker_sha256=BEFORE_CHECKER)),
                         [("CHECKER-PIN", "download_page_check.py")])

    def test_stale_downloads_pin_refuses_with_the_after_checker_and_index(self):
        pins = dict(AFTER_SKELETONS, **{"downloads-index.skeleton": BEFORE_DOWNLOADS})
        self.assertEqual(self.check(self.approval(skeletons=pins)),
                         [("SKELETON-PIN", "downloads-index.skeleton")])

    def test_home_skeleton_must_have_its_own_reviewed_pin(self):
        pins = dict(AFTER_SKELETONS, **{"index.skeleton": "0" * 64})
        self.assertEqual(self.check(self.approval(skeletons=pins)),
                         [("SKELETON-PIN", "index.skeleton")])

    def test_changed_approval_bytes_refuse_even_when_values_are_identical(self):
        approved = self.approval()
        self.assertIn("APPROVAL-DIGEST", {code for code, _ in self.check(approved + b"\n", sha(approved))})

    def test_previous_and_candidate_versions_are_both_reviewed(self):
        for field, changed in (("version", "0.15.6"), ("previous", "0.15.3")):
            with self.subTest(field=field):
                record = self.approval(**{field: changed})
                self.assertIn("RELEASE-IDENTITY", {code for code, _ in self.check(record)})


    def test_schema_v1_refuses_unknown_missing_and_duplicate_fields(self):
        approved = self.approval()
        missing = json.loads(approved)
        del missing["tool_pins"]
        cases = {
            "boolean version": self.approval(schema_version=True),
            "unknown key": self.approval(extra="fixture"),
            "missing key": json.dumps(missing, sort_keys=True).encode(),
            "duplicate key": b'{"schema_version": 1, ' + approved[1:],
            "unexpected skeleton name": self.approval(skeletons=dict(AFTER_SKELETONS, extra="0" * 64)),
            "malformed enrollment pin": self.approval(target_enrollment_sha256="bad"),
        }
        for label, data in cases.items():
            with self.subTest(record=label):
                self.assertIn("APPROVAL-SCHEMA", {code for code, _ in self.check(data)})

    def test_matching_digest_does_not_excuse_noncanonical_encoding(self):
        compact = json.dumps(json.loads(self.approval()), sort_keys=True, separators=(",", ":")).encode()
        self.assertIn("APPROVAL-CANONICAL", {code for code, _ in self.check(compact)})

    def test_js_pins_must_equal_all_approved_checker_profile_pins(self):
        for changed in ({}, {"./js/home.js": "0" * 64}):
            with self.subTest(js_pins=changed):
                self.assertIn("JS-PINS", {code for code, _ in self.check(self.approval(js_pins=changed))})


if __name__ == "__main__":
    unittest.main()
