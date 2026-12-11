"""Row 26: public English ticket frames and their owner-order intake."""

import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

BIN = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(BIN))
import javis_open_orders as orders
import javis_orchestra as orchestra

SURFACE = "7"
STAMP = 1700000000.0
HEADERS = {"review-prompt": b"Review-request", "task-prompt": b"Task delegation"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


class TicketFrames(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="q7-frames-")
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.pack = self.root / "pack"
        (self.pack / "round" / "_reviews").mkdir(parents=True)
        self.env = {
            "HOME": scratch.name,
            "JAVIS_ROOT": scratch.name,
            "CYS_PACK_DIR": str(self.pack),
            "PATH": os.defpath,
            "LC_ALL": "C",
            "PYTHONUTF8": "1",
            "PYTHONIOENCODING": "cp1252:strict",
        }

    def emit(self, verb, task="한글 task", scope="scope.py", success="pass"):
        args = [verb, "--task", task, "--scope", scope, "--success", success]
        if verb == "task-prompt":
            args += ["--to", "worker", "--repair", "R-3", "--no-survival-gate"]
        result = subprocess.run([sys.executable, "-B", str(BIN / "javis_orchestra.py"), *args],
                                env=self.env, cwd=self.root, capture_output=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr.decode("utf-8", "replace")[-900:])
        self.assertTrue(result.stdout, "passed gate but emitted no ticket")
        return result.stdout

    def assert_signature(self, output, verb, payload):
        header = output.splitlines()[0]
        sig = digest(payload)[:8].encode("ascii")
        self.assertTrue(header.startswith(b"[" + HEADERS[verb] + b" " + sig + b" "),
                        header.decode("utf-8", "replace"))

    def test_r26_1_valid_utf8_with_legacy_console_environment(self):
        for verb in HEADERS:
            with self.subTest(verb=verb):
                out = self.emit(verb)
                self.assertIn("한글 task".encode(), out)
                self.assert_signature(out, verb, "한글 task\0scope.py".encode())

    @unittest.skipUnless(os.name == "posix", "raw argv bytes require POSIX")
    def test_r26_1_raw_posix_argv_replacement(self):
        for verb in HEADERS:
            for task, scope in ((b"task-\xff", b"scope.py"), (b"task", b"scope-\xff.py")):
                with self.subTest(verb=verb, task=task, scope=scope):
                    out = self.emit(verb, task, scope)
                    rendered = [(x.decode("utf-8", "surrogateescape")).encode("utf-8", "replace")
                                for x in (task, scope)]
                    self.assertIn(rendered[0], out)
                    self.assertIn(rendered[1], out)
                    self.assert_signature(out, verb, b"\0".join(rendered))

    def test_r26_1_in_process_effective_stdout_policy(self):
        with io.TextIOWrapper(io.BytesIO(), encoding="cp1252", errors="replace") as stdout:
            with contextlib.redirect_stdout(stdout):
                body = orchestra.build_task_ticket("한글", "scope-é", None, "worker", orchestra.FALLBACK_RULES)
            self.assert_signature(body.encode("cp1252", "replace"), "task-prompt", b"??\0scope-\xe9")

    def ingest_case(self, prompt, delivery_rows, expected):
        with tempfile.TemporaryDirectory(dir=self.root) as tmp:
            pack = str(Path(tmp) / "pack")
            ledger = Path(tmp) / "delivery.jsonl"
            ledger.write_text("".join(json.dumps(row) + "\n" for row in delivery_rows), encoding="utf-8")
            self.assertTrue(orders.capture(pack, {"prompt": prompt}, now=STAMP,
                                           env={"CYS_SURFACE_ID": SURFACE, "CYS_ROLE": "master"}))
            result = orders.ingest(pack, now=STAMP + 1, ledger_paths=[str(ledger)], seats=[])
            self.assertEqual(result["state"], "ok", result)
            self.assertEqual(result["classes"], {expected: 1})
            stored = orders.orders(pack)
            self.assertEqual([o["text"] for o in stored.values()], [prompt] if expected == "O" else [])
            audit = Path(orders.store_dir(pack)) / "log.jsonl"
            return json.loads(audit.read_text(encoding="utf-8"))

    def test_r26_2_distinct_owner_pastes_and_delivery_controls(self):
        for verb in HEADERS:
            earlier = self.emit(verb, "한글 task", "same_scope.py").decode()
            norm = orders._delivery_normalize(earlier)
            row = {"v": 1, "origin": "queue", "surface": SURFACE, "ts_epoch": STAMP - 1,
                   "sha256": digest(norm.encode()), "preview": norm[:64]}
            receipt = {"kind": "receipt", "surface": SURFACE, "ts_epoch": STAMP,
                       "body_sha256": row["sha256"]}
            paths = (
                ("empty ledger", earlier, [], "O"),
                ("receipt alone", earlier, [receipt], "O"),
                ("full delivery", earlier, [row, receipt], "D"),
                ("task only", self.emit(verb, "한글 other", "same_scope.py").decode(), [row], "O"),
                ("scope only", self.emit(verb, "한글 task", "other_scope.py").decode(), [row], "O"),
                ("task and scope", self.emit(verb, "other task", "other_scope.py").decode(), [row], "O"),
                ("success only", self.emit(verb, "한글 task", "same_scope.py", "revised").decode(), [row], "D"),
            )
            for label, prompt, rows, cls in paths:
                with self.subTest(verb=verb, case=label):
                    audit = self.ingest_case(prompt, rows, cls)
                    if label == "full delivery":
                        self.assertEqual(audit["rule"], "ledger-sha")
                    if label in ("task only", "scope only", "task and scope"):
                        self.assertNotEqual(norm[:64], orders._delivery_normalize(prompt)[:64])
                    if label == "success only":
                        self.assertEqual(audit["rule"], "ledger-label-preview")

    def test_r26_3_review_keeps_recorded_directive_and_pointer_contract(self):
        out = self.emit("review-prompt", "T-U9", "S-U9", "C-U9").decode()
        fixture = Path(__file__).with_name("fixtures") / "u9-recorded" / "review-prompt-6f383e2f.txt"
        original_bullets = [line for line in fixture.read_text(encoding="utf-8").splitlines() if line.startswith("  - ")]
        self.assertTrue(original_bullets)
        self.assertEqual([line for line in out.splitlines() if line.startswith("  - ")], original_bullets)
        for phrase in ("Review scope (", "Evaluation criteria (", "Strict constraints (REVIEWER_DIRECTIVE §2",
                       "[review-request <id>]", "ack) file first", '"[리뷰] ..."'):
            with self.subTest(phrase=phrase):
                self.assertIn(phrase, out)

    def test_r26_4_unmeasured_ordinary_task_keeps_its_gate(self):
        child = subprocess.run([sys.executable, "-B", str(BIN / "javis_orchestra.py"),
                                "task-prompt", "--task", "task", "--scope", "scope", "--to", "worker",
                                "--no-survival-gate"], env=self.env, cwd=self.root, capture_output=True, timeout=60)
        self.assertEqual(child.returncode, 1)
        self.assertEqual(child.stdout, b"")
        self.assertIn("티켓 미출력".encode(), child.stderr)


if __name__ == "__main__":
    unittest.main()
