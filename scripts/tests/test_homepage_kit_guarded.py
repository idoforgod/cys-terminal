"""Final slice tests through kit.main with a local, enrolled fixture transport."""
import contextlib
import io
import inspect
import json
import os
from pathlib import Path
import subprocess
import unittest
from unittest import mock

from homepage_kit_fixture import sha
import test_homepage_kit_forward as forward_fixture
import test_homepage_kit_receipt as receipt_fixture
from test_homepage_kit_receipt import SECRET, canonical


class GuardedKit(unittest.TestCase):
    fixture = forward_fixture.BoundForward

    def setUp(self):
        self.case = self.fixture()
        self.addCleanup(self.case.doCleanups)
        self.case.setUp()
        self.log_dir = self.case.root / "private-diagnostics"
        self.log_dir.mkdir(mode=0o700)

    def prepare(self):
        predecessor = self.case.prepare_rollback()
        record = self.case.record
        rows = record["operations"]
        first_rollback = next(i for i, row in enumerate(rows) if row["phase"] == "rollback")
        loc = forward_fixture.locator
        archive = [{"phase": "move_old", "op": "mkdir", "src": None,
                    "dst": loc("workspace", record["private_paths"]["old_assets"]),
                    "before_sha256": None, "after_sha256": None}]
        for name in self.case.kit.switch.versioned_names(record["previous"]):
            archive.append({"phase": "move_old", "op": "link_unlink",
                            "src": loc("docroot", f"downloads/{name}"), "dst": loc("old_assets", name),
                            "before_sha256": None, "after_sha256": record["before_assets"][name]})
        rows[first_rollback:first_rollback] = archive
        for seq, row in enumerate(rows, 1):
            row["seq"] = seq
        self.archive = self.case.workspace / record["private_paths"]["old_assets"]
        self.old_names = [row["dst"]["path"] for row in archive[1:]]
        self.publish_names = self.case.kit.switch.versioned_names(record["version"])
        plan_row = next(row for row in rows if row["op"] == "write_plan")
        plan = self.case.publication + archive
        plan_row["after_sha256"] = sha(canonical({"ts": record["ts"], "operations": plan}))
        self.case.update_receipt()
        return predecessor

    def invoke(self, mode, connect, *, approval=None, freeze=True, **changes):
        a = self.case.args
        options = {
            "release-input": a.release_input, "release-input-sha": a.release_input_sha,
            "receipt-sha": a.receipt_sha, "enrollment": self.case.enrollment_path,
            "known-hosts": self.case.known_hosts, "diagnostic-dir": self.log_dir,
        }
        options.update(changes)
        # At the RED base the fixture still enters the real outer boundary.
        # Supply only operands the base parser understands so it reaches its
        # offline refusal rather than failing at argument parsing.
        accepts_guard = "operation_approval" in inspect.signature(self.case.kit.main).parameters
        if not accepts_guard:
            options.pop("enrollment")
            options.pop("known-hosts")
        stdout, stderr = io.StringIO(), io.StringIO()
        kwargs = {} if connect is None or not accepts_guard else {
            "operation_approval": (mode, a.receipt_sha) if approval is None else approval,
            "operator_freeze": freeze,
        }
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            rc = self.case.kit.main(self.case.argv(mode, **options), transport=connect, **kwargs)
        return rc, stdout.getvalue(), stderr.getvalue()

    def assert_success(self, mode, connect):
        rc, out, err = self.invoke(mode, connect)
        self.assertEqual((rc, err), (0, ""))
        result = json.loads(out)
        self.assertTrue(result["ok"])
        return result

    def test_dry_run_emits_the_exact_reviewable_publish_receipt(self):
        self.prepare()
        inspected = self.case.root / "review-package"
        a = self.case.args
        rc, out, err = receipt_fixture.ReceiptAndRedaction.prepare_receipt(self.case, **{
            "run-dir": inspected, "release-input": a.release_input,
            "release-input-sha": a.release_input_sha,
        })
        self.assertEqual((rc, err), (0, ""))
        raw = (inspected / self.case.receipt_path.name).read_bytes()
        self.assertEqual(json.loads(out), {"scope": "publish", "receipt_sha256": sha(raw)})
        self.assertEqual(raw, self.case.receipt_path.read_bytes())
        self.assertEqual(list(self.case.workspace.iterdir()), [])
        with self.case.connect_fixture() as connect:
            rc, out, err = self.invoke("apply", connect, **{"run-dir": inspected})
            self.assertEqual((rc, err), (0, ""))
            self.assertTrue(json.loads(out)["ok"])

    def test_apply_resume_rollback_on_isolated_docroot(self):
        predecessor = self.prepare()
        downloads = self.case.docroot / "downloads"
        with self.case.connect_fixture() as connect:
            self.assert_success("apply", connect)
            self.assertEqual(sorted(p.name for p in self.archive.iterdir()), sorted(self.old_names))
            for name in self.old_names:
                self.assertFalse((downloads / name).exists())
                self.assertEqual(sha((self.archive / name).read_bytes()), predecessor[f"downloads/{name}"])
            for name in self.publish_names:
                self.assertTrue((downloads / name).is_file())
            completed = self.case.journal().read_bytes()
            self.assertEqual(self.assert_success("resume", connect)["moved"], 0)
            self.assertEqual(self.case.journal().read_bytes(), completed)
            self.assert_success("rollback", connect)
            self.assertEqual(self.case.snapshot(), predecessor)
            self.assertEqual(sorted(p.name for p in self.case.rolled_out().iterdir()),
                             sorted(self.publish_names))
            completed = self.case.journal().read_bytes()
            self.assert_success("rollback", connect)
            self.assertEqual(self.case.journal().read_bytes(), completed)

    def test_closed_receipt_rejects_extras_or_missing_suffix_before_peer(self):
        self.prepare()
        rows = self.case.record["operations"]
        for phase in ("move_old", "rollback", "extra"):
            with self.subTest(phase=phase), self.case.connect_fixture() as connect:
                revised = [row.copy() for row in rows if row["phase"] != phase]
                if phase == "extra":
                    index = next(i for i, row in enumerate(revised) if row["phase"] == "rollback")
                    revised.insert(index, revised[index - 1].copy())
                for seq, row in enumerate(revised, 1):
                    row["seq"] = seq
                self.case.record["operations"] = revised
                self.case.update_receipt()
                rc, out, err = self.invoke("apply", connect)
                self.assertEqual((rc, out, err), (1, "", "homepage release receipt unavailable\n"))
                self.assertEqual(self.case.calls, [])
                self.assertEqual(list(self.case.workspace.iterdir()), [])

    def test_operational_gate_requires_transport_independent_approval_and_freeze(self):
        self.prepare()
        a = self.case.args
        with self.case.connect_fixture() as connect:
            for mode, approval, freeze in (
                ("apply", ("resume", a.receipt_sha), True),
                ("apply", ("apply", "0" * 64), True),
                ("apply", ("apply", a.receipt_sha), False),
                ("status", ("status", a.receipt_sha), True),
            ):
                with self.subTest(mode=mode, approval=approval, freeze=freeze):
                    rc, out, _err = self.invoke(mode, connect, approval=approval, freeze=freeze)
                    self.assertEqual((rc, out, self.case.calls), (1, "", []))
            rc, out, _err = self.invoke("apply", None)
            self.assertEqual((rc, out), (1, ""))
        self.assertEqual(list(self.case.workspace.iterdir()), [])

    def test_invalid_trust_inputs_and_log_precede_connection(self):
        self.prepare()
        with self.case.connect_fixture() as connect:
            for operand in ("known-hosts", "enrollment", "diagnostic-dir"):
                with self.subTest(operand=operand):
                    rc, out, err = self.invoke("apply", connect, **{operand: self.case.root / SECRET})
                    self.assertEqual(rc, 1)
                    self.assertEqual(out, "")
                    self.assertNotIn(SECRET, err)
                    self.assertTrue(err.startswith(("connection configuration unavailable",
                                                    "private diagnostic logging unavailable")), err)
                    self.assertEqual(self.case.calls, [])

    def test_failure_logging_cannot_write_to_enrolled_roots(self):
        self.prepare()
        self.case.workspace.chmod(0o700)
        with self.case.connect_fixture() as connect:
            rc, out, err = self.invoke("apply", connect, **{
                "diagnostic-dir": self.case.workspace, "known-hosts": self.case.root / SECRET,
            })
            self.assertEqual((rc, out), (1, ""))
            self.assertNotIn(SECRET, err)
            self.assertEqual(self.case.calls, [])
            self.assertEqual(list(self.case.workspace.iterdir()), [])

    def test_stale_run_receipt_does_not_reach_the_injected_connector(self):
        self.prepare()
        self.case.receipt_path.write_bytes(canonical(dict(self.case.record, operations=[])))
        with self.case.connect_fixture() as connect:
            for mode in ("apply", "resume", "rollback"):
                with self.subTest(mode=mode):
                    rc, out, err = self.invoke(mode, connect)
                    self.assertEqual((rc, out), (1, ""))
                    self.assertIn("RECEIPT-DIGEST", err)
                    self.assertEqual(self.case.calls, [])
            self.assertEqual(list(self.case.workspace.iterdir()), [])

    def test_transport_exception_uses_phase_and_keeps_both_streams_private(self):
        self.prepare()

        @contextlib.contextmanager
        def refusing_connect(_policy):
            print(SECRET)
            raise self.case.kit.Refusal(SECRET)
            yield

        rc, out, err = self.invoke("apply", refusing_connect)
        self.assertEqual((rc, out, err), (1, "", "transport did not complete\n"))
        (saved,) = list(self.log_dir.iterdir())
        self.assertEqual(saved.stat().st_mode & 0o777, 0o600)
        self.assertEqual(json.loads(saved.read_bytes()),
                         {"phase": "transport", "category": "operation-error"})

    def interrupt_archive_unlink(self):
        name = self.old_names[0]
        unlink = os.unlink

        def fail(path, *args, **kwargs):
            if path == name and kwargs.get("dir_fd") is not None:
                raise subprocess.TimeoutExpired(["fixture", SECRET], 1, output=SECRET, stderr=SECRET)
            return unlink(path, *args, **kwargs)

        with self.case.connect_fixture() as connect, mock.patch.object(os, "unlink", side_effect=fail):
            self.assertEqual(self.invoke("apply", connect),
                             (1, "", "homepage operation outcome unknown\n"))
        source = self.case.docroot / "downloads" / name
        self.assertEqual(source.stat().st_ino, (self.archive / name).stat().st_ino)
        return source

    def test_resume_reconciles_only_the_proved_archive_half_link(self):
        predecessor = self.prepare()
        source = self.interrupt_archive_unlink()
        with self.case.connect_fixture() as connect:
            self.assert_success("resume", connect)
            self.assertFalse(source.exists())
            self.assert_success("rollback", connect)
        self.assertEqual(self.case.snapshot(), predecessor)

    def test_rollback_when_archive_has_a_proved_half_link(self):
        predecessor = self.prepare()
        source = self.interrupt_archive_unlink()
        original = source.stat().st_ino
        with self.case.connect_fixture() as connect:
            self.assert_success("rollback", connect)
            self.assertEqual(source.stat().st_ino, original)
            self.assert_success("rollback", connect)
        self.assertEqual(self.case.snapshot(), predecessor)

    def test_foreign_archive_state_refuses_resume_and_rollback_without_mutation(self):
        self.prepare()
        self.interrupt_archive_unlink()
        extra = self.archive / self.old_names[1]
        extra.write_bytes(b"foreign")
        before = self.case.snapshot()
        journal = self.case.journal().read_bytes()
        with self.case.connect_fixture() as connect:
            for mode in ("resume", "rollback"):
                with self.subTest(mode=mode):
                    rc, out, err = self.invoke(mode, connect)
                    self.assertEqual((rc, out, err), (1, "", "transport did not complete\n"))
                    self.assertEqual(self.case.snapshot(), before)
                    self.assertEqual(self.case.journal().read_bytes(), journal)
                    self.assertEqual(extra.read_bytes(), b"foreign")


if __name__ == "__main__":
    unittest.main()
