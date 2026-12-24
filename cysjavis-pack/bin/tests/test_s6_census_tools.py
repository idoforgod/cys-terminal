"""Public CLI controls for the optional S6 evidence tools."""

import hashlib
import importlib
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


def apple_frameworks():
    """The two framework folders the tools know (javis_census_io.py)."""
    sys.path.insert(0, str(BIN))
    try:
        return importlib.import_module("javis_census_io").APPLE_FRAMEWORK_ROOTS
    finally:
        sys.path.remove(str(BIN))


def python_for_the_tools():
    """bin/python3.x of a framework is a small starter: it runs a second program, Python.app, and the tools' profile allows
    one program only. They know Apple's pair and check its signature. The Python of any other framework (python.org: the
    one at GitHub) is given to them as its real program, so that the profile is measured and not the starter."""
    runtime = Path(sys.base_prefix).resolve()
    real = runtime / "Resources/Python.app/Contents/MacOS/Python"
    return str(real) if real.is_file() and runtime.parent not in apple_frameworks() else sys.executable


class CensusTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=Path(tempfile.gettempdir()).resolve())
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def tool(self, name, *arguments, rc=0):
        answer = subprocess.run([python_for_the_tools(), "-B", str(BIN / (name + ".py")),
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
        self.git("config", "user.email", "x@example.com")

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

    def test_w2_held_volume_sample_is_never_a_grant(self):
        stat = os.stat(self.root)
        command = ("cargo_floor_gate", "--directory", self.root)
        observed = self.tool(*command, "--minimum-bytes", "0")
        self.assertEqual(observed["outcome"], "MEASURED")
        self.assertEqual(observed["device"], stat.st_dev)
        self.assertEqual(observed["comparison"], "AT_OR_ABOVE")
        self.assertGreaterEqual(observed["available_bytes"], 0)
        self.assertFalse(observed["admission"])
        below = self.tool(*command, "--minimum-bytes", str(2**63 - 1))
        self.assertEqual(below["comparison"], "BELOW")
        self.assertFalse(below["admission"])

    def test_w2_linked_path_is_unconfirmed(self):
        link = self.root / "alias"
        link.symlink_to(self.root)
        result = self.tool("cargo_floor_gate", "--directory", link, "--minimum-bytes", "0", rc=2)
        self.assertEqual(result["outcome"], "UNCONFIRMED")

    @unittest.skipUnless(sys.platform == "darwin", "macOS no-fork sandbox")
    def test_w3_exec_refuses_external_write_and_descendants_and_records_exit(self):
        external = self.root / "outside"
        specimen = self.root / "scratch.py"
        specimen.write_text(
            "import os\n"
            "from pathlib import Path\n"
            f"outside = Path({str(external)!r})\n"
            "try:\n outside.write_text('never')\n"
            "except PermissionError:\n print('outside refused')\n"
            "else:\n raise RuntimeError('external write accepted')\n"
            "try:\n child = os.fork()\n"
            "except PermissionError:\n print('fork refused')\n"
            "else:\n"
            " if child == 0: os._exit(0)\n"
            " os.waitpid(child, 0)\n"
            " raise RuntimeError('unexpected descendant start')\n"
            "print('fixture result')\n"
        )
        log = self.root / "result.json"
        result = self.tool("javis_unit_runner", "run", "--script", specimen, "--evidence", log)
        self.assertEqual(result["outcome"], "EXITED")
        self.assertEqual(result["rc"], 0)
        self.assertEqual(result["cleanup"], "REAPED_NO_FORK_PROFILE")
        self.assertFalse(external.exists())
        transcript = json.loads(log.read_bytes())
        self.assertIn("outside refused", transcript["stdout"])
        self.assertIn("fork refused", transcript["stdout"])
        self.assertIn("fixture result", transcript["stdout"])
        saved = self.tool("javis_unit_runner", "inspect", log)
        self.assertEqual(saved["outcome"], "SAVED_OBSERVATION")
        self.assertEqual(saved["cleanup"], "UNVERIFIED_SAVED")

    @unittest.skipUnless(sys.platform == "darwin", "macOS no-fork sandbox")
    def test_w3_timeout_is_reaped_without_success(self):
        script = self.root / "wait_for_interrupt.py"
        script.write_text("from threading import Event\nEvent().wait(60)\nraise SystemExit(97)\n")
        result = self.tool("javis_unit_runner", "run", "--script", script, "--timeout", "0.15", rc=2)
        self.assertIsNone(result["rc"])
        self.assertEqual(result["outcome"], "TIMEOUT")
        # The deadline can expire before startup proof arrives. Reaping is still required.
        self.assertIn(result["cleanup"], ("REAPED_NO_FORK_PROFILE", "REAPED_PROFILE_UNVERIFIED"))

    def test_w3_requested_name_replaced_after_output_write(self):
        import importlib
        from unittest.mock import patch

        sys.path.insert(0, str(BIN))
        self.addCleanup(sys.path.remove, str(BIN))
        primitives = importlib.import_module("javis_census_io")
        destination = self.root / "selected"
        destination.mkdir()
        retired = self.root / "retired"
        sync = os.fsync

        def swap_after_sync(fd):
            sync(fd)
            destination.rename(retired)
            destination.mkdir()

        with primitives.EvidenceOutput(destination / "report.json") as owned:
            with patch.object(primitives.os, "fsync", side_effect=swap_after_sync):
                with self.assertRaisesRegex(primitives.EvidenceError, "identity changed"):
                    owned.publish(b"fixed body")
        self.assertFalse((destination / "report.json").exists())
        self.assertEqual((retired / "report.json").read_bytes(), b"fixed body")

    @unittest.skipUnless(sys.platform == "darwin", "macOS exclusive namespace publication")
    def test_w8_preflight_then_private_checkout(self):
        source = self.root / "source"
        source.mkdir()
        self.git("init", "-q", "--template=", cwd=source)
        self.git("config", "user.name", "S6 fixture", cwd=source)
        self.git("config", "user.email", "x@example.com", cwd=source)
        (source / "anchor.txt").write_text("checked input\n")
        self.git("add", ".", cwd=source)
        self.git("commit", "-qm", "W8 fixture", cwd=source)
        commit = self.git("rev-parse", "HEAD", cwd=source)
        tree = self.git("rev-parse", "HEAD^{tree}", cwd=source)
        destination = self.root / "private-checkout"
        args = ("javis_unit_worktree", "--source", source, "--commit", commit,
                "--destination", destination)
        preflight = self.tool(*args)
        self.assertEqual(preflight["outcome"], "PREFLIGHT")
        self.assertFalse(destination.exists())
        made = self.tool(*args, "--create-scratch")
        self.assertEqual((made["outcome"], made["commit"], made["tree"]), ("CREATED", commit, tree))
        self.assertTrue((destination / ".git").is_dir())
        self.assertEqual((destination / "anchor.txt").read_text(), "checked input\n")
        self.assertFalse((destination / ".git/objects/info/alternates").exists())
        self.assertEqual(self.git("rev-parse", "HEAD", cwd=source), commit)
        self.assertEqual(self.git("status", "--porcelain", cwd=source), "")
        duplicate = self.tool(*args, "--create-scratch", rc=2)
        self.assertEqual(duplicate["outcome"], "UNCONFIRMED")
        bad = self.tool("javis_unit_worktree", "--source", source, "--commit", commit,
                        "--destination", source / "inside", "--create-scratch", rc=2)
        self.assertEqual(bad["outcome"], "UNCONFIRMED")
        self.assertFalse((source / "inside").exists())

    @unittest.skipUnless(sys.platform == "darwin", "macOS exclusive namespace publication")
    def test_w8_destination_moved_after_publishing_is_not_confirmed(self):
        import importlib
        from types import SimpleNamespace
        from unittest.mock import patch

        self.init_repo()
        (self.root / "source.txt").write_bytes(b"source")
        commit = self.commit()
        source = self.root / "source"
        self.root.rename(self.root.with_name(self.root.name + "-source-hold"))
        source_root = self.root.with_name(self.root.name + "-source-hold")
        self.root.mkdir()
        source_root.rename(source)
        target = self.root / "requested"
        sys.path.insert(0, str(BIN))
        self.addCleanup(sys.path.remove, str(BIN))
        module = importlib.import_module("javis_unit_worktree")
        native = module.publish_stage

        def publish_then_move(parent, staged, wanted):
            native(parent, staged, wanted)
            target.rename(self.root / "moved")
            target.mkdir()

        args = SimpleNamespace(source=source, commit=commit, destination=target, create_scratch=True)
        with patch.object(module, "publish_stage", side_effect=publish_then_move):
            with self.assertRaisesRegex(module.EvidenceError, "identity changed"):
                module.execute(args)
        self.assertFalse((target / ".git").exists())
        self.assertTrue((self.root / "moved/.git").is_dir())

    def test_m6_bounds_rotation_overlap_and_malformed_rows(self):
        first, second = self.root / "events.jsonl.1", self.root / "events.jsonl"
        first.write_bytes(b'{"kind":"capture","result":"ok"}\nBAD\n')
        second.write_bytes(b'{"kind":"capture","result":"ok"}\n{"kind":"late"')
        base = ("javis_ledger_rows", "--select", "capture", "kind=capture",
                "--select", "ok", "result=ok",
                "--extent", first, "old", "0", str(first.stat().st_size))
        result = self.tool(*base, "--extent", second, "new", "0",
                           str(second.stat().st_size), rc=2)
        self.assertEqual((result["malformed_rows"], result["partial_rows"]), (1, 1))
        self.assertEqual(result["matches"], {"capture": 2, "ok": 2})
        self.assertEqual(result["selector_overlap_rows"], 2)
        self.assertFalse(result["whole_lane"])
        overlapped = self.tool(*base, "--extent", first, "old", "0",
                               str(first.stat().st_size), rc=2)
        self.assertEqual(overlapped["overlapping_extents"], 1)
        self.assertEqual(overlapped["matches"]["capture"], 1)

    def test_m6_slice_boundary_and_absent_extent_are_labelled(self):
        stream = self.root / "events.jsonl"
        stream.write_bytes(b'{"kind":"skipped"}\n{"kind":"capture"}\n')
        size = stream.stat().st_size
        common = ("javis_ledger_rows", "--select", "capture", "kind=capture")
        exact = self.tool(*common, "--extent", stream, "g1", "19", str(size))
        self.assertEqual(exact["outcome"], "SUPPLIED_EXTENTS")
        self.assertEqual(exact["matches"]["capture"], 1)
        partial = self.tool(*common, "--extent", stream, "g1", "2", str(size), rc=2)
        self.assertEqual(partial["partial_rows"], 1)
        self.assertEqual(partial["matches"]["capture"], 1)
        beyond = self.tool(*common, "--extent", stream, "g1", "0", str(size + 2), rc=2)
        self.assertEqual(beyond["missing_extents"], 1)
        self.assertFalse(beyond["whole_lane"])

    @unittest.skipUnless(sys.platform == "darwin" and Path("/usr/bin/python3").exists(),
                         "macOS framework interpreter")
    def test_w3_framework_python_boots_inside_same_no_fork_profile(self):
        script = self.root / "version_fixture.py"
        script.write_text("print('interpreter fixture ran')\n")
        # /usr/bin/python3 runs the Python of the selected Xcode; at GitHub that is Xcode_<number>.app, a folder the tools
        # do not know. So it is told to take the first one they know; without any it runs as it is, and the test is red.
        known = [str(root.parents[3]) for root in apple_frameworks() if root.is_dir() and root.resolve() == root]
        answer = subprocess.run(
            ["/usr/bin/python3", "-B", str(BIN / "javis_unit_runner.py"), "run", "--script", str(script)],
            cwd=self.root, env=dict(ENV, DEVELOPER_DIR=known[0]) if known else ENV, capture_output=True, text=True,
        )
        self.assertEqual(answer.returncode, 0, answer.stdout + answer.stderr)
        self.assertIn("interpreter fixture ran", json.loads(answer.stdout)["stdout"])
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

    def test_fix_e3_settlement_joins_identity_across_separate_clock_samples(self):
        ledger = self.root / "delivery-dept-5.jsonl"
        body = "a" * 64
        binding = dict(v=1, queue_entry_id="q11", queue_seq=42, surface="17")
        intent = dict(binding, origin="queue", sha256=body, delivered_at=None, ts_epoch=10.001)
        receipt = dict(binding, origin="queue_receipt", kind="receipt", body_sha256=body,
                       sha256="b" * 64, recorded_at=10.0, delivered_at=11.0, ts_epoch=11.0)
        command = ("javis_send_log", "--ledger", ledger, "--lane", "dept-5",
                   "--queue-id", "q11", "--surface", "17", "--body-sha256", body)
        ledger.write_text("".join(json.dumps(row) + "\n" for row in (intent, receipt)))
        observed = self.tool(*command)
        self.assertEqual(observed["outcome"], "TRANSPORT_RECORDED")
        self.assertEqual(observed["application"], "UNPROVEN")
        for bad in (dict(receipt, queue_seq=43), dict(receipt, surface="18"),
                    dict(receipt, body_sha256="c" * 64)):
            with self.subTest(bad=bad):
                ledger.write_text("".join(json.dumps(row) + "\n" for row in (intent, bad)))
                self.assertEqual(self.tool(*command, rc=2)["outcome"], "UNKNOWN")

    def module_for_control(self, name):
        import importlib

        sys.path.insert(0, str(BIN))
        self.addCleanup(sys.path.remove, str(BIN))
        return importlib.import_module(name)

    @unittest.skipUnless(sys.platform == "darwin", "macOS scratch execution")
    def test_fix_b1_interrupt_kills_and_confirmed_wait_is_separate(self):
        from unittest.mock import patch

        shared = self.module_for_control("javis_census_io")
        fixed_tag = "sandbox-fixture"

        class Child:
            pid = 747
            returncode = None
            kills = 0

            def __init__(self, observe_exit):
                self.observe_exit = observe_exit
                self.wait_terms = []

            def kill(self):
                self.kills += 1

            def wait(self, timeout):
                self.wait_terms.append(timeout)
                if len(self.wait_terms) == 1:
                    raise KeyboardInterrupt
                if not self.observe_exit:
                    raise subprocess.TimeoutExpired("scratch", timeout)
                self.returncode = -9
                return self.returncode

        for observe_exit, outcome in ((True, "REAPED"), (False, "UNKNOWN")):
            with self.subTest(observe_exit=observe_exit):
                child = Child(observe_exit)

                def startup(command, *, stdout, stderr, **kwargs):
                    stderr.write(("javis-scratch-started " + fixed_tag + "\nretained error\n").encode())
                    stdout.write(b"retained output\n")
                    return child

                def legacy_run(command, *args, **kwargs):
                    if command[0] == "/usr/bin/codesign":
                        return subprocess.CompletedProcess(command, 0, b"", b"")
                    startup(command, stdout=kwargs["stdout"], stderr=kwargs["stderr"])
                    raise KeyboardInterrupt

                with patch.object(shared.secrets, "token_hex", return_value=fixed_tag), patch.object(
                        shared.subprocess, "Popen", side_effect=startup), patch.object(
                        shared.subprocess, "run", side_effect=legacy_run):
                    result = shared.python_sandbox(self.root, "print('fixture')", [], 0.25)
                self.assertEqual(result["state"], "ABORTED")
                self.assertEqual(result.get("cleanup"), outcome)
                self.assertEqual(child.kills, 1)
                self.assertEqual(len(child.wait_terms), 2)
                self.assertGreater(child.wait_terms[1], 0)
                self.assertLessEqual(child.wait_terms[1], 2)
                self.assertEqual(result["stderr"], "retained error\n")
                self.assertEqual(result["stdout"], "retained output\n")

    def checkout_control_args(self):
        from types import SimpleNamespace

        source = self.root / "source"
        source.mkdir()
        self.git("init", "-q", "--template=", cwd=source)
        self.git("config", "user.name", "native checkout fixture", cwd=source)
        self.git("config", "user.email", "x@example.com", cwd=source)
        (source / "first.txt").write_bytes(b"expected file\n")
        self.git("add", ".", cwd=source)
        self.git("commit", "-qm", "batch B control", cwd=source)
        return SimpleNamespace(source=source, commit=self.git("rev-parse", "HEAD", cwd=source),
                               destination=self.root / "requested", create_scratch=True)

    @unittest.skipUnless(sys.platform == "darwin", "macOS native publication")
    def test_fix_b2_checkout_file_replaced_or_missing_after_publish(self):
        from unittest.mock import patch

        checkout = self.module_for_control("javis_unit_worktree")
        args = self.checkout_control_args()
        native = checkout.publish_stage
        for replace in (False, True):
            with self.subTest(replace=replace):
                args.destination = self.root / f"requested-{replace}"

                def published(parent, staged, wanted):
                    native(parent, staged, wanted)
                    expected = args.destination / "first.txt"
                    expected.rename(self.root / f"removed-{replace}")
                    if replace:
                        expected.write_bytes(b"replacement file\n")

                with patch.object(checkout, "publish_stage", side_effect=published):
                    with self.assertRaisesRegex(checkout.EvidenceError, "checkout (file|contents)"):
                        checkout.execute(args)
                self.assertTrue((args.destination / ".git").is_dir())

    def test_fix_b3_disjoint_ranges_cannot_mix_same_inode_revisions(self):
        from contextlib import redirect_stdout
        from io import StringIO
        from types import SimpleNamespace
        from unittest.mock import patch

        ledger = self.module_for_control("javis_ledger_rows")
        path = self.root / "events.jsonl"
        a, other = b'{"tag":"x"}\n', b'{"tag":"y"}\n'
        path.write_bytes(a + other)
        original = ledger.read_extent

        def swap(p, start, stop):
            observed = original(p, start, stop)
            if start == 0:
                path.write_bytes(other + a)
                # Force deterministic nanosecond mtime even on fast scratch writes.
                os.utime(path, ns=(observed[0].st_atime_ns, observed[0].st_mtime_ns + 10**9))
            return observed

        args = SimpleNamespace(extent=[[str(path), "g", "0", str(len(a))],
                                       [str(path), "g", str(len(a)), str(len(a + other))]],
                               select=[["x", "tag=x"]])
        capture = StringIO()
        with patch.object(ledger, "read_extent", side_effect=swap), redirect_stdout(capture):
            rc = ledger.census(args)
        self.assertEqual(rc, 2, capture.getvalue())
        result = json.loads(capture.getvalue())
        self.assertEqual(result["inconsistent_generations"], ["g"])
        self.assertEqual(result["matches"]["x"], 0)
        self.assertEqual([row["sha256"] for row in result["sources"]],
                         [hashlib.sha256(a).hexdigest()] * 2)

    def test_fix_b4_all_three_mutation_phases_require_verified_exit(self):
        from contextlib import redirect_stdout
        from io import StringIO
        from types import SimpleNamespace
        from unittest.mock import patch

        mutant = self.module_for_control("javis_mutant_run")
        self.init_repo()
        (self.root / "value.txt").write_text("baseline")
        (self.root / "check.py").write_text(
            "import unittest\nclass Checks(unittest.TestCase):\n"
            "    def test_target(self):\n"
            "        self.assertTrue(False, 'selected assertion')\n"
        )
        head = self.commit()
        replacement = self.root / "replacement"
        replacement.write_text("different")
        args = SimpleNamespace(repo=self.root, anchor=head, target="value.txt",
                               replace_from=replacement, test_file="check.py",
                               test="Checks.test_target", assertion="selected assertion",
                               assertion_line=4, timeout=1)
        success = ({"state": "EXITED", "profile_started": True, "rc": 0},
                   dict(selected=True, ran=1, failures=[], errors=0, skipped=0))
        assertion = ({"state": "EXITED", "profile_started": True, "rc": 1},
                     dict(selected=True, ran=1, failures=["AssertionError: selected assertion"],
                          errors=0, skipped=0, sites=[4]))
        for index, phase in enumerate(("baseline", "mutant", "restored")):
            for state, started in (("STARTUP_UNVERIFIED", False), ("ABORTED", True), ("EXITED", False)):
                with self.subTest(phase=phase, state=state):
                    phases = [success, assertion, success]
                    process, detail = phases[index]
                    phases[index] = ({**process, "state": state, "profile_started": started,
                                      "stderr": "phase diagnostic"}, detail)
                    capture = StringIO()
                    with patch.object(mutant, "run_case", side_effect=phases), redirect_stdout(capture):
                        rc = mutant.run(args)
                    self.assertEqual(rc, 2, capture.getvalue())
                    observed = json.loads(capture.getvalue())
                    self.assertNotEqual(observed["outcome"], "TARGET_FAILURE")
                    self.assertEqual(observed[phase]["stderr"], "phase diagnostic")

    @unittest.skipUnless(sys.platform == "darwin", "macOS framework dispatch")
    def test_fix_bm1_similar_framework_layout_does_not_switch_interpreter(self):
        from unittest.mock import patch

        shared = self.module_for_control("javis_census_io")
        version = f"{sys.version_info.major}.{sys.version_info.minor}"
        prefix = self.root / "Python3.framework/Versions" / version
        launcher = prefix / "bin" / ("python" + version)
        nested = prefix / "Resources/Python.app/Contents/MacOS/Python"
        for path in (launcher, nested):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("fixture, never executes")
        launched = []

        class FakeProcess:
            pid = 748
            returncode = 0

            def wait(self, timeout):
                return self.returncode

        def intercept(command, **kwargs):
            launched.append(command[3])
            return FakeProcess()

        with patch.object(shared.sys, "base_prefix", str(prefix)), patch.object(
                shared.sys, "executable", str(launcher)), patch.object(
                shared.subprocess, "Popen", side_effect=intercept), patch.object(
                shared.subprocess, "run", side_effect=intercept):
            result = shared.python_sandbox(self.root, "print('fixture')", [], 0.25)
        self.assertEqual(launched, [str(launcher)])
        self.assertEqual(result["state"], "STARTUP_UNVERIFIED")

    @unittest.skipUnless(sys.platform == "darwin", "macOS private scratch checkout")
    def test_fix_bm2_pack_cap_preserves_owned_stage_identity(self):
        from unittest.mock import patch

        checkout = self.module_for_control("javis_unit_worktree")
        args = self.checkout_control_args()
        with patch.object(checkout, "PACK_LIMIT", 64):
            with self.assertRaises(checkout.EvidenceError) as caught:
                checkout.execute(args)
        error = caught.exception
        diagnostics = getattr(error, "diagnostics", {})
        self.assertEqual(diagnostics.get("stdout_limit_bytes"), 64)
        self.assertGreater(diagnostics["stdout_observed_bytes"], 64)
        self.assertFalse(args.destination.exists())
        scratch = diagnostics["scratch_stage"]
        path = Path(scratch["path"])
        self.assertEqual(path.parent, self.root)
        self.assertTrue(path.is_dir())
        info = path.stat()
        self.assertEqual(scratch["identity"], [info.st_dev, info.st_ino])

    def test_close_c1_e3_rejects_conflicting_receipts_and_inconsistent_envelope(self):
        ledger = self.root / "delivery-dept-5.jsonl"
        body = "a" * 64
        binding = dict(v=1, queue_entry_id="q11", queue_seq=42, surface="17")
        intent = dict(binding, origin="queue", sha256=body, delivered_at=None, ts_epoch=10.001)
        receipt = dict(binding, origin="queue_receipt", kind="receipt", body_sha256=body,
                       sha256="b" * 64, recorded_at=10.0, delivered_at=11.0, ts_epoch=11.0)
        command = ("javis_send_log", "--ledger", ledger, "--lane", "dept-5",
                   "--queue-id", "q11", "--surface", "17", "--body-sha256", body)
        cases = (
            ("byte-equivalent repeat", [receipt, receipt], "TRANSPORT_RECORDED", 0),
            ("different settlement", [receipt, dict(receipt, delivered_at=12.0, ts_epoch=12.0)],
             "UNKNOWN", 2),
            ("different envelope observation", [receipt, dict(receipt, **{"from": "27"})],
             "UNKNOWN", 2),
            ("inconsistent receipt clock", [dict(receipt, ts_epoch=12.0)], "UNKNOWN", 2),
        )
        for name, rows, outcome, rc in cases:
            with self.subTest(name=name):
                ledger.write_text("".join(json.dumps(row) + "\n" for row in [intent, *rows]))
                seen = self.tool(*command, rc=rc)
                self.assertEqual(seen["outcome"], outcome)
                self.assertEqual(seen["application"], "UNPROVEN")

    def test_close_c2_w4_reports_invalid_pinned_syntax_without_execution(self):
        from contextlib import redirect_stdout
        from io import StringIO
        from unittest.mock import patch

        tool = self.module_for_control("javis_mutant_run")
        self.init_repo()
        (self.root / "target.txt").write_text("original")
        (self.root / "check.py").write_text("class Checks(\n")
        anchor = self.commit()
        replacement = self.root / "replacement.txt"
        replacement.write_text("different")
        command = ["javis_mutant_run", "run", "--repo", str(self.root), "--anchor", anchor,
                   "--target", "target.txt", "--replace-from", str(replacement),
                   "--test-file", "check.py", "--test", "Checks.test_selected",
                   "--assertion", "selected assertion"]
        observed = StringIO()
        with patch.object(tool, "python_sandbox") as sandbox:
            with patch.object(sys, "argv", command), redirect_stdout(observed):
                self.assertEqual(tool.main(), 2)
        sandbox.assert_not_called()
        result = json.loads(observed.getvalue())
        self.assertEqual(result["outcome"], "UNCONFIRMED")
        self.assertIn("check.py:1", result["reason"])
        self.assertIn("syntax", result["reason"])

    def test_close_c3_primary_state_survives_unverified_cleanup(self):
        from unittest.mock import Mock

        shared = self.module_for_control("javis_census_io")
        for outcome, primary in (("TIMEOUT", subprocess.TimeoutExpired("scratch", 0.1)),
                                 ("ABORTED", KeyboardInterrupt())):
            with self.subTest(outcome=outcome):
                child = Mock()
                child.wait.side_effect = [primary, subprocess.TimeoutExpired("scratch cleanup", 2)]
                result = shared.wait_sandbox(child, 0.1)
                self.assertEqual(result[:3], (outcome, None, "UNKNOWN"))
                self.assertIn("wait: TimeoutExpired", result[3])
                child.kill.assert_called_once()
                self.assertEqual(child.wait.call_count, 2)


if __name__ == "__main__":
    unittest.main()
