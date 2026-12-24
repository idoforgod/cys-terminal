#!/usr/bin/env python3
"""Row 32 pre-tag gate: real local Git objects and a hermetic GitHub API fixture."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[1] / "copy-drift-check.py"
spec = importlib.util.spec_from_file_location("copy_drift_check", SCRIPT)
drift = importlib.util.module_from_spec(spec)
spec.loader.exec_module(drift)

WATCHED = (
    ".github/workflows/release-publish.yml",
    "scripts/release-verify.py",
    "scripts/tests/test_release_verify.py",
    ".github/workflows/release.yml",
    ".github/workflows/release-postprocess.yml",
    "scripts/copy-drift-check.py",
)
RELEASE_YML = ".github/workflows/release.yml"
REMOTE_COMMIT = "a" * 40
REMOTE_TREE = "b" * 40
BRANCH_URL = f"/repos/{drift.REPO_DEFAULT}/branches/main"
TREE_URL = f"/repos/{drift.REPO_DEFAULT}/git/trees/{REMOTE_TREE}?recursive=1"


class PreTagGate(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="cys-pre-tag-test-")
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.repo = root / "repo"
        self.repo.mkdir()
        self.output = root / "pre-tag.json"
        env = {
            "PATH": os.defpath,
            "HOME": temp.name,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": str(root / "no-global-config"),
        }
        isolated_env = mock.patch.dict(os.environ, env, clear=True)
        isolated_env.start()
        self.addCleanup(isolated_env.stop)
        previous = Path.cwd()
        os.chdir(self.repo)
        self.addCleanup(os.chdir, previous)
        self.git("init", "--quiet", "--template=")
        for path in WATCHED:
            dest = self.repo / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(b"candidate fixture " + path.encode() + b"\n")
        self.candidate = self.commit("candidate")

        entries = [
            {"path": path, "type": "blob", "mode": "100644", "sha": self.git("rev-parse", f"{self.candidate}:{path}")}
            for path in WATCHED
        ]
        # Make HEAD and the working tree unsuitable stand-ins for the named candidate.
        release = self.repo / RELEASE_YML
        release.write_bytes(release.read_bytes() + b"# later HEAD\n")
        self.changed = self.commit("later commit")
        release.write_bytes(b"dirty worktree\n")
        self.main_response = (
            200, {"name": "main", "commit": {"sha": REMOTE_COMMIT, "commit": {"tree": {"sha": REMOTE_TREE}}}}, "",
        )
        self.tree_response = (200, {"sha": REMOTE_TREE, "truncated": False, "tree": entries}, "")
        self.calls = []
        self.main_after_tree = None

    @staticmethod
    def git(*args):
        p = subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
            capture_output=True, text=True, timeout=10,
        )
        if p.returncode:
            raise AssertionError(f"git {args} rc={p.returncode}: {p.stderr}")
        return p.stdout.strip()

    def commit(self, message):
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", message)
        return self.git("rev-parse", "HEAD")

    def api(self, path):
        self.calls.append(path)
        if path == BRANCH_URL:
            if self.main_after_tree is not None and TREE_URL in self.calls:
                return self.main_after_tree
            return self.main_response
        if path == TREE_URL:
            return self.tree_response
        raise AssertionError(f"unexpected request or floating lookup: {path}")

    def run_gate(self, ref=None, *extra):
        self.calls.clear()
        if self.output.exists():
            self.output.unlink()
        out, err = io.StringIO(), io.StringIO()
        argv = [str(SCRIPT), "--pre-tag", "--ref", ref if ref is not None else self.candidate,
                "--json", str(self.output), *extra]
        with mock.patch.object(sys, "argv", argv), mock.patch.object(drift, "api_get", side_effect=self.api), \
             contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                rc = drift.main()
            except SystemExit as exc:
                rc = exc.code
        return rc, out.getvalue() + err.getvalue()

    def rows(self):
        return json.loads(self.output.read_text())["rows"]

    def test_all_watched_blobs_match_at_two_fixed_commits(self):
        rc, text = self.run_gate()
        self.assertEqual(rc, 0, text)
        self.assertEqual(self.calls, [BRANCH_URL, TREE_URL, BRANCH_URL])
        self.assertIn(self.candidate, text)
        self.assertIn(REMOTE_COMMIT, text)
        self.assertNotEqual(self.candidate, REMOTE_COMMIT)
        self.assertEqual(self.git("rev-parse", "HEAD"), self.changed)
        self.assertEqual([(r["path"], r["verdict"]) for r in self.rows()], [(p, "OK") for p in WATCHED])

    def test_empty_watch_set_refuses_before_any_candidate_or_remote_read(self):
        with mock.patch.object(drift, "WATCHED_PATHS", ()), \
             mock.patch.object(drift, "candidate_entries", return_value={}) as candidate:
            rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        self.assertIn("watched paths", text)
        candidate.assert_not_called()
        self.assertEqual(self.calls, [])

    def test_release_yaml_mismatch_with_matching_other_five(self):
        for item in self.tree_response[1]["tree"]:
            if item["path"] == RELEASE_YML:
                item["sha"] = self.git("rev-parse", f"{self.changed}:{RELEASE_YML}")
        rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        self.assertEqual(self.calls, [BRANCH_URL, TREE_URL, BRANCH_URL])
        self.assertEqual(
            [(r["path"], r["verdict"]) for r in self.rows()],
            [(p, "DRIFT" if p == RELEASE_YML else "OK") for p in WATCHED],
        )

    def test_missing_workflow_cannot_be_reported_equal(self):
        self.tree_response[1]["tree"] = [r for r in self.tree_response[1]["tree"] if r["path"] != RELEASE_YML]
        rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        self.assertEqual(self.calls, [BRANCH_URL, TREE_URL, BRANCH_URL])
        row = next(r for r in self.rows() if r["path"] == RELEASE_YML)
        self.assertEqual(row["verdict"], "UNMEASURED")

    def test_missing_or_symlinked_workflow_in_local_candidate_blocks(self):
        release = self.repo / RELEASE_YML
        release.unlink()
        missing = self.commit("candidate without release workflow")
        release.symlink_to("release-publish.yml")
        symlink = self.commit("candidate with symlinked release workflow")

        for candidate in (missing, symlink):
            with self.subTest(candidate=candidate):
                rc, text = self.run_gate(candidate)
                self.assertEqual(rc, 1, text)
                verdict = {row["path"]: row["verdict"] for row in self.rows()}
                self.assertEqual(verdict, {p: "UNMEASURED" if p == RELEASE_YML else "OK" for p in WATCHED})

    def test_local_replace_ref_cannot_mask_candidate_workflow_drift(self):
        original = self.git("rev-parse", f"{self.changed}:{RELEASE_YML}")
        replacement = self.git("rev-parse", f"{self.candidate}:{RELEASE_YML}")
        self.assertNotEqual(original, replacement)
        self.git("replace", self.changed, self.candidate)
        self.assertEqual(self.git("rev-parse", f"{self.changed}:{RELEASE_YML}"), replacement)

        rc, text = self.run_gate(self.changed)
        self.assertEqual(rc, 1, text)
        row = next(r for r in self.rows() if r["path"] == RELEASE_YML)
        self.assertEqual((row["verdict"], row["here"], row["baseline"]), ("DRIFT", original, replacement))

    def test_candidate_missing_local_objects_never_materializes_a_promisor_pack(self):
        self.git("config", "uploadpack.allowFilter", "true")
        with mock.patch.dict(os.environ, {"GIT_ALLOW_PROTOCOL": "file", "GIT_TERMINAL_PROMPT": "0"}):
            for clone_filter in ("tree:0", "blob:none"):
                with self.subTest(clone_filter=clone_filter):
                    clone = self.repo.parent / clone_filter.replace(":", "-")
                    self.git("clone", "--quiet", "--no-checkout", "--filter=" + clone_filter,
                             self.repo.as_uri(), str(clone))
                    packs = clone / ".git/objects/pack"
                    before = {path.name for path in packs.iterdir()}
                    prev = Path.cwd()
                    try:
                        os.chdir(clone)
                        rc, text = self.run_gate()
                    finally:
                        os.chdir(prev)
                    with self.subTest(observation="no new packs"):
                        self.assertEqual({path.name for path in packs.iterdir()}, before, text)
                    with self.subTest(observation="candidate unmeasured before remote comparison"):
                        self.assertEqual(rc, 1, text)
                        self.assertIn("UNMEASURED", text)
                        self.assertEqual(self.calls, [])

    def test_main_moving_during_tree_read_blocks_even_when_the_pinned_files_match(self):
        later = "c" * 40
        later_tree = "d" * 40
        self.main_after_tree = (
            200, {"name": "main", "commit": {"sha": later, "commit": {"tree": {"sha": later_tree}}}}, "",
        )
        rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        self.assertEqual(self.calls, [BRANCH_URL, TREE_URL, BRANCH_URL])
        self.assertIn(REMOTE_COMMIT, text)
        self.assertIn(later, text)
        self.assertEqual([(r["path"], r["verdict"]) for r in self.rows()], [(p, "OK") for p in WATCHED])
        self.assertEqual(json.loads(self.output.read_text())["exit"], 1)

    def test_unreadable_main_ref_has_no_fallback(self):
        self.main_response = (503, None, "fixture main lookup failed")
        rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        self.assertEqual(self.calls, [BRANCH_URL])
        self.assertIn("main", text)

    def test_unreadable_or_truncated_tree_blocks(self):
        tree = self.tree_response[1]["tree"]
        for case, response in (
            ("unreadable", (503, None, "fixture tree unavailable")),
            ("truncated", (200, {"sha": REMOTE_TREE, "truncated": True, "tree": tree}, "")),
            ("wrong tree", (200, {"sha": "e" * 40, "truncated": False, "tree": tree}, "")),
        ):
            with self.subTest(case=case):
                self.tree_response = response
                rc, text = self.run_gate()
                self.assertEqual(rc, 1, text)
                self.assertEqual(self.calls, [BRANCH_URL, TREE_URL])

    def test_a_nonregular_workflow_cannot_substitute_for_the_blob(self):
        for item in self.tree_response[1]["tree"]:
            if item["path"] == RELEASE_YML:
                item["mode"] = "120000"
        rc, text = self.run_gate()
        self.assertEqual(rc, 1, text)
        row = next(r for r in self.rows() if r["path"] == RELEASE_YML)
        self.assertEqual(row["verdict"], "UNMEASURED")

    def test_pretag_rejects_floating_candidate_or_partial_scope(self):
        for ref, override in (("HEAD", ()), (self.candidate, ("--path", "scripts/release-verify.py"))):
            with self.subTest(ref=ref, override=override):
                rc, text = self.run_gate(ref, *override)
                self.assertEqual(rc, 2, text)
                self.assertEqual(self.calls, [])
                self.assertIn("--pre-tag", text)


if __name__ == "__main__":
    unittest.main()
