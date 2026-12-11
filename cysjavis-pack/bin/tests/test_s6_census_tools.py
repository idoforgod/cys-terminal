"""Public CLI controls for the optional S6 evidence tools."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


BIN = Path(__file__).resolve().parents[1]
ENV = {"PATH": "/usr/bin:/bin", "LANG": "C", "GIT_CONFIG_NOSYSTEM": "1",
       "GIT_CONFIG_GLOBAL": os.devnull, "GIT_TERMINAL_PROMPT": "0"}


class CensusTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=Path(tempfile.gettempdir()).resolve())
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def tool(self, name, *arguments, rc=0):
        answer = subprocess.run([sys.executable, "-B", str(BIN / (name + ".py")),
                                 *map(str, arguments)], cwd=self.root, env=ENV,
                                capture_output=True, text=True)
        self.assertEqual(answer.returncode, rc, answer.stdout + answer.stderr)
        return json.loads(answer.stdout)

    def git(self, *arguments, cwd=None):
        return subprocess.check_output(["/usr/bin/git", *arguments],
                                       cwd=cwd or self.root, env=ENV, text=True).strip()

    def init_repo(self):
        self.git("init", "-q", "--template=")
        self.git("config", "user.name", "S6 synthetic fixture")
        self.git("config", "user.email", "fixture@example.invalid")

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-qm", "scratch fixture")
        return self.git("rev-parse", "HEAD")

    @unittest.skipUnless(sys.platform == "darwin", "macOS no-fork sandbox")
    def test_w4_actual_target_restore_and_controls(self):
        self.init_repo()
        target = self.root / "value.txt"
        target.write_text("baseline")
        (self.root / "check.py").write_text(
            "from pathlib import Path\n"
            "import unittest\n\n"
            "class Checks(unittest.TestCase):\n"
            "    def test_target(self):\n"
            "        value = Path('value.txt').read_text()\n"
            "        if value == 'broken':\n"
            "            raise RuntimeError('unrelated')\n"
            "        self.assertNotEqual(value, 'mutant', 'selected assertion')\n"
        )
        head = self.commit()
        alternate = self.root / "scratch-mutation"
        expected = {
            "mutant": ("TARGET_FAILURE", 0),
            "compatible": ("SURVIVED", 2),
            "broken": ("UNRELATED_FAILURE", 2),
        }
        for body, (outcome, rc) in expected.items():
            with self.subTest(body=body):
                alternate.write_text(body)
                observation = self.tool(
                    "javis_mutant_run", "run", "--repo", self.root,
                    "--anchor", head, "--target", "value.txt", "--replace-from", alternate,
                    "--test-file", "check.py", "--test", "Checks.test_target",
                    "--assertion", "selected assertion", rc=rc,
                )
                self.assertEqual(observation["outcome"], outcome)
                self.assertTrue(observation["restore_verified"])
                self.assertEqual(observation["anchor"], head)
                self.assertEqual(target.read_text(), "baseline")

    @unittest.skipUnless(sys.platform == "darwin", "macOS no-fork sandbox")
    def test_w4_missing_actual_test_is_not_a_kill(self):
        self.init_repo()
        (self.root / "value.txt").write_text("base")
        (self.root / "check.py").write_text("import unittest\n")
        head = self.commit()
        alt = self.root / "alternate"
        alt.write_text("mutant")
        observed = self.tool(
            "javis_mutant_run", "run", "--repo", self.root, "--anchor", head,
            "--target", "value.txt", "--replace-from", alt,
            "--test-file", "check.py", "--test", "Absent.test_target",
            "--assertion", "selected assertion", rc=2,
        )
        self.assertEqual(observed["outcome"], "TARGET_ABSENT")

    def test_w4_unsigned_saved_claim_has_no_kill_authority(self):
        row = self.root / "saved.json"
        row.write_text('{"outcome":"TARGET_FAILURE","restore_verified":true}')
        observed = self.tool("javis_mutant_run", "inspect", row, rc=2)
        self.assertEqual(observed["outcome"], "UNVERIFIED_SAVED_RUN")

    def test_e3_actual_queue_receipt_is_transport_only(self):
        ledger = self.root / "delivery-dept-5.jsonl"
        body = "e" * 64
        intent = dict(v=1, origin="queue", queue_entry_id="q7", queue_seq=9,
                      surface="17", sha256=body, delivered_at=None, ts_epoch=10)
        receipt = dict(v=1, origin="queue_receipt", kind="receipt", queue_entry_id="q7",
                       queue_seq=9, surface="17", body_sha256=body, sha256="f" * 64,
                       recorded_at=10, delivered_at=11, ts_epoch=11)
        for rows, state, rc in (
            ([intent], "QUEUE_INTENT_RECORDED", 0),
            ([intent, receipt], "TRANSPORT_RECORDED", 0),
            ([intent, dict(receipt, surface="28")], "UNKNOWN", 2),
            ([intent, receipt, dict(receipt, body_sha256="a" * 64)], "UNKNOWN", 2),
        ):
            with self.subTest(state=state, rows=len(rows)):
                ledger.write_text("".join(json.dumps(row) + "\n" for row in rows))
                result = self.tool(
                    "javis_send_log", "--ledger", ledger, "--lane", "dept-5",
                    "--queue-id", "q7", "--surface", "17", "--body-sha256", body, rc=rc,
                )
                self.assertEqual(result["outcome"], state)
                self.assertEqual(result["application"], "UNPROVEN")
                self.assertEqual(result["rows_seen"], len(rows))

    def test_e3_torn_record_cannot_report_complete(self):
        ledger = self.root / "delivery-dept-5.jsonl"
        ledger.write_text('{"v":1')
        result = self.tool(
            "javis_send_log", "--ledger", ledger, "--lane", "dept-5",
            "--queue-id", "q7", "--surface", "17", "--body-sha256", "e" * 64, rc=2,
        )
        self.assertEqual(result["outcome"], "UNKNOWN")
        self.assertEqual(result["partial"], 1)

    def test_end_line_real_objects_diff_and_dirty_control(self):
        self.init_repo()
        data = self.root / "prose"
        data.write_text("before\n")
        base = self.commit()
        data.write_text("after\n")
        tip = self.commit()
        chosen = subprocess.check_output(
            ["/usr/bin/git", "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
             "--no-relative", "--color=never", "--full-index", "--binary", "-U3",
             "--src-prefix=a/", "--dst-prefix=b/", "--diff-algorithm=myers", "--no-indent-heuristic",
             base, tip, "--"], cwd=self.root, env=ENV,
        )
        tree = self.git("rev-parse", "HEAD^{tree}")
        arguments = ("javis_end_line", "--repo", self.root, "--base", base, "--tip", tip)
        result = self.tool(*arguments)
        self.assertEqual(result["outcome"], "OBSERVED")
        self.assertEqual((result["tip"], result["tree"]), (tip, tree))
        self.assertEqual(result["diff_sha256"], hashlib.sha256(chosen).hexdigest())
        self.assertEqual(result["cleanliness"], "INDIVIDUAL_PATHS_MATCH")
        self.assertEqual(result["collective_cleanliness"], "UNPROVEN")
        data.write_text("different\n")
        dirty = self.tool(*arguments, rc=2)
        self.assertEqual(dirty["cleanliness"], "DIRTY")

    def test_end_line_full_commit_type_and_ancestry_are_independent(self):
        self.init_repo()
        data = self.root / "prose"
        data.write_text("one")
        base = self.commit()
        data.write_text("two")
        tip = self.commit()
        tree = self.git("rev-parse", "HEAD^{tree}")
        common = ("javis_end_line", "--repo", self.root)
        for invalid_base in (base[:16], tree, "HEAD"):
            with self.subTest(invalid_base=invalid_base):
                result = self.tool(*common, "--base", invalid_base, "--tip", tip, rc=2)
                self.assertEqual(result["outcome"], "UNCONFIRMED")
        reversed_order = self.tool(*common, "--base", tip, "--tip", base, rc=2)
        self.assertEqual(reversed_order["relation"], "NOT_ANCESTOR")

    def test_i4_marker_and_independent_registration(self):
        source = self.root / "session.jsonl"
        raw = b'{"sessionId":"untrusted-claim","text":"marker alpha"}\n'
        source.write_bytes(raw)
        command = ("javis_transcript_find", "--source", source, "--marker", "marker alpha")
        result = self.tool(*command)
        self.assertEqual(result["matches"], [1])
        self.assertEqual(result["attribution"], "UNATTRIBUTED")
        registration = self.root / "registration.json"
        info = source.stat()
        recorded = {"session": "authoritative-id", "generation": 3,
                    "identity": [info.st_dev, info.st_ino], "sha256": hashlib.sha256(raw).hexdigest()}
        registration.write_text(json.dumps([recorded]))
        trust = hashlib.sha256(registration.read_bytes()).hexdigest()
        observed = self.tool(*command, "--registration", registration, "--registration-sha256", trust)
        self.assertEqual(observed["attribution"], "CALLER_PINNED_REGISTRATION")
        self.assertEqual(observed["session"], "authoritative-id")
        conflict = dict(recorded, session="other")
        registration.write_text(json.dumps([recorded, conflict]))
        trust = hashlib.sha256(registration.read_bytes()).hexdigest()
        result = self.tool(*command, "--registration", registration, "--registration-sha256", trust, rc=2)
        self.assertEqual(result["attribution"], "CONFLICT")

    def test_i4_partial_row_and_link_are_visible(self):
        source = self.root / "session.jsonl"
        source.write_bytes(b'{"text":"marker"}\n{"text":"marker"')
        result = self.tool("javis_transcript_find", "--source", source, "--marker", "marker", rc=2)
        self.assertEqual(result["outcome"], "PARTIAL")
        self.assertEqual(result["matches"], [1])
        self.assertEqual(result["incomplete_rows"], 1)
        alias = self.root / "alias.jsonl"
        alias.symlink_to(source)
        result = self.tool("javis_transcript_find", "--source", alias, "--marker", "marker", rc=2)
        self.assertEqual(result["outcome"], "UNCONFIRMED")

    def test_m3_saved_attempts_keep_earlier_failure(self):
        common = ("javis_ci_jobs", "--run-id", "71", "--through-attempt", "2")
        first, second = self.root / "one.json", self.root / "two.json"
        for page, attempt, job, conclusion in (
            (first, 1, 11, "failure"), (second, 2, 22, "success"),
        ):
            page.write_text(json.dumps({
                "run_id": 71, "attempt": attempt, "page": 1, "has_next": False, "total_count": 1,
                "jobs": [{"id": job, "run_id": 71, "run_attempt": attempt, "status": "completed",
                          "conclusion": conclusion}],
            }))
        result = self.tool(*common, "--page", first, "--page", second)
        self.assertEqual(result["outcome"], "SUPPLIED_COMPLETE")
        self.assertEqual(result["failed_jobs"], [{"attempt": 1, "id": 11, "conclusion": "failure"}])
        only_later = self.tool(*common, "--page", second, rc=2)
        self.assertEqual(only_later["missing_attempts"], [1])
        repeated = self.tool(*common, "--page", first, "--page", first, "--page", second)
        self.assertEqual(repeated["duplicate_pages"], 1)
        self.assertEqual(repeated["jobs_seen"], 2)

    def test_m3_paginated_gap_and_unbound_attempt(self):
        page = self.root / "gap.json"
        page.write_text(json.dumps({
            "run_id": 71, "attempt": 1, "page": 1, "has_next": True, "total_count": 2,
            "jobs": [{"id": 11, "run_id": 71, "status": "completed", "conclusion": "failure"}],
        }))
        result = self.tool("javis_ci_jobs", "--run-id", "71", "--through-attempt", "1",
                           "--page", page, rc=2)
        self.assertEqual(result["outcome"], "PARTIAL")
        self.assertEqual(result["incomplete_attempts"], [1])
        self.assertEqual(result["unknown_attempt_rows"], 1)

    @unittest.skipUnless(sys.platform == "darwin", "macOS no-fork sandbox")
    def test_fix_w4_same_message_requires_the_expected_site(self):
        self.init_repo()
        original = self.root / "value.txt"
        original.write_text("baseline")
        (self.root / "check.py").write_text(
            "from pathlib import Path\nimport unittest\n"
            "class Checks(unittest.TestCase):\n"
            "    def test_target(self):\n"
            "        value = Path('value.txt').read_text()\n"
            "        self.assertNotEqual(value, 'target', 'selected assertion')\n"
            "        self.assertNotEqual(value, 'other', 'selected assertion')\n"
        )
        anchor = self.commit()
        alternate = self.root / "replacement"
        alternate.write_text("other")
        command = ("javis_mutant_run", "run", "--repo", self.root, "--anchor", anchor,
                   "--target", "value.txt", "--replace-from", alternate, "--test-file", "check.py",
                   "--test", "Checks.test_target", "--assertion", "selected assertion")
        ambiguous = self.tool(*command, rc=2)
        self.assertEqual(ambiguous["outcome"], "UNCONFIRMED")
        different = self.tool(*command, "--assertion-line", "6", rc=2)
        self.assertEqual(different["outcome"], "UNRELATED_FAILURE")
        self.assertTrue(different["restore_verified"])
        alternate.write_text("target")
        confirmed = self.tool(*command, "--assertion-line", "6")
        self.assertEqual(confirmed["outcome"], "TARGET_FAILURE")
        self.assertEqual(confirmed["assertion_site"], {"file": "check.py", "line": 6})
        self.assertEqual(original.read_text(), "baseline")

    def test_fix_end_dirt_moves_between_paths_or_into_the_index(self):
        from contextlib import redirect_stdout
        from io import StringIO
        import importlib
        from unittest.mock import patch

        sys.path.insert(0, str(BIN))
        self.addCleanup(sys.path.remove, str(BIN))
        tool = importlib.import_module("javis_end_line")
        self.init_repo()
        a, b = self.root / "a.txt", self.root / "b.txt"
        a.write_text("base A")
        b.write_text("base B")
        base = self.commit()
        a.write_text("live A")
        b.write_text("live B")
        tip = self.commit()
        args = ["javis_end_line", "--repo", str(self.root), "--base", base, "--tip", tip]
        read = tool.read_file
        def observed_switch(path):
            result = read(path)
            if Path(path) == a:
                self.assertEqual(b.read_text(), "dirty B")
                a.write_text("dirty A")
                b.write_text("live B")
            return result
        b.write_text("dirty B")
        buffer = StringIO()
        with patch.object(tool, "read_file", side_effect=observed_switch):
            with patch.object(sys, "argv", args), redirect_stdout(buffer):
                rc = tool.main()
        self.assertEqual(rc, 2, buffer.getvalue())
        self.assertEqual(json.loads(buffer.getvalue())["cleanliness"], "CHANGED_DURING_SCAN")

        self.git("checkout-index", "--force", "--", "a.txt", "b.txt")
        staged = False
        def index_switch(path):
            nonlocal staged
            result = read(path)
            if not staged and Path(path) == b:
                staged = True
                b.write_text("dirty index B")
                self.git("add", "b.txt")
                b.write_text("live B")
            return result
        buffer = StringIO()
        with patch.object(tool, "read_file", side_effect=index_switch):
            with patch.object(sys, "argv", args), redirect_stdout(buffer):
                rc = tool.main()
        self.assertEqual(rc, 2, buffer.getvalue())
        self.assertEqual(json.loads(buffer.getvalue())["cleanliness"], "CHANGED_DURING_SCAN")

    def test_fix_m3_completed_without_conclusion_and_running(self):
        page = self.root / "jobs.json"
        job = {"id": 12, "run_id": 71, "run_attempt": 1, "status": "completed"}
        record = {"run_id": 71, "attempt": 1, "page": 1, "has_next": False,
                  "total_count": 1, "jobs": [job]}
        command = ("javis_ci_jobs", "--run-id", "71", "--through-attempt", "1", "--page", page)
        page.write_text(json.dumps(record))
        result = self.tool(*command, rc=2)
        self.assertEqual(result["incomplete_attempts"], [])
        self.assertEqual(result["unknown_terminal_jobs"], [{"attempt": 1, "id": 12}])
        job.update(status="in_progress", conclusion=None)
        page.write_text(json.dumps(record))
        result = self.tool(*command)
        self.assertEqual(result["nonterminal_jobs"], [{"attempt": 1, "id": 12, "status": "in_progress"}])
        job.update(run_attempt=1.0)
        page.write_text(json.dumps(record))
        result = self.tool(*command, rc=2)
        self.assertEqual(result["unknown_attempt_rows"], 1)

    def test_fix_e3_huge_integer_is_typed_malformed(self):
        ledger = self.root / "delivery-dept-5.jsonl"
        body = "a" * 64
        ledger.write_text(json.dumps(dict(v=1, origin="queue", queue_entry_id="q",
                                         queue_seq=1, surface="17", sha256=body,
                                         ts_epoch=10**350)) + "\n")
        observed = self.tool(
            "javis_send_log", "--ledger", ledger, "--lane", "dept-5", "--queue-id", "q",
            "--surface", "17", "--body-sha256", body, rc=2,
        )
        self.assertEqual(observed["outcome"], "UNKNOWN")
        self.assertEqual(observed["malformed"], 1)

    def test_fix_shared_git_capture_refuses_over_cap_with_diagnostic(self):
        import importlib
        sys.path.insert(0, str(BIN))
        self.addCleanup(sys.path.remove, str(BIN))
        shared = importlib.import_module("javis_census_io")
        self.init_repo()
        specimen = self.root / "large.txt"
        specimen.write_bytes(b"x" * (shared.MAX_INPUT + 1))
        oid = self.git("hash-object", "-w", "large.txt")
        with self.assertRaisesRegex(shared.EvidenceError, "Git capture exceeds") as caught:
            shared.git(self.root, "cat-file", "blob", oid)
        detail = caught.exception.diagnostics
        self.assertEqual(detail["stdout_limit_bytes"], shared.MAX_INPUT)
        self.assertGreater(detail["stdout_observed_bytes"], shared.MAX_INPUT)
        self.assertIn("stderr", detail)


if __name__ == "__main__":
    unittest.main()
