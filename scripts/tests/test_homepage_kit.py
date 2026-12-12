#!/usr/bin/env python3
"""Hermetic row 33 B contract for dry-run inspection and live refusal."""
import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import homepage_kit_fixture as fx
from test_download_page_v2 import SCRIPTS, load_script

ENTRY = SCRIPTS / "homepage-kit" / "kit.py"


class HomepageKit(unittest.TestCase):
    def setUp(self):
        self.assertTrue(ENTRY.is_file(), "clean checkout lacks the repository homepage kit entry point")
        self.kit = load_script(ENTRY.parent, "kit")
        temp = tempfile.TemporaryDirectory(prefix="homepage-kit-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.assets = self.root / "assets"
        self.old_assets = self.root / "old-assets"
        self.skeletons = self.root / "skeletons"
        self.js = self.root / "js"
        self.before = self.root / "before"
        self.docroot = self.root / "docroot"
        self.workspace = self.root / "remote"
        self.run_dir = self.root / "run"
        for directory in (self.assets, self.old_assets, self.skeletons, self.js, self.before / "downloads",
                          self.docroot / "downloads", self.workspace):
            directory.mkdir(parents=True, exist_ok=True)
        self.sums, self.sizes = fx.assets(self.assets, fx.VERSION)
        before_sums, before_sizes = fx.assets(self.old_assets, fx.PREVIOUS)
        self.before_sums_sha = fx.sha(before_sums)
        self.ts = "20301231-201122"
        self.templates = fx.write_skeletons(self.skeletons, self.kit.checker)
        (self.js / "js").mkdir()
        (self.js / "js/home.js").write_bytes(fx.HOME_JS)
        for rel, source in self.templates.items():
            before_bytes = fx.render_witness(source, fx.PREVIOUS, before_sizes)
            (self.before / rel).write_bytes(before_bytes)
            (self.docroot / rel).write_bytes(before_bytes)
        (self.before / "SHA256SUMS.txt").write_bytes(before_sums)
        (self.docroot / "js").mkdir()
        shutil.copyfile(self.js / "js/home.js", self.docroot / "js/home.js")
        for item in self.old_assets.iterdir():
            shutil.copyfile(item, self.docroot / "downloads" / item.name)
        patcher = mock.patch.object(self.kit.checker, "PROFILES", fx.profiles(self.kit.checker, self.templates))
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = mock.patch.object(self.kit.switch, "_page_module", return_value=self.kit.checker)
        patcher.start()
        self.addCleanup(patcher.stop)

    def invoke(self, args, transport=None):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = self.kit.main(args, transport=transport)
        return rc, out.getvalue() + err.getvalue()

    def prepare(self, **changes):
        options = {
            "version": fx.VERSION, "previous": fx.PREVIOUS, "ts": self.ts, "assets": self.assets,
            "sums-sha": fx.sha(self.sums), "skeletons": self.skeletons, "js-dir": self.js,
            "before-dir": self.before, "before-sums-sha": self.before_sums_sha, "run-dir": self.run_dir,
        }
        options.update(changes)
        argv = ["--dry-run"]
        for key, value in options.items():
            argv.extend(["--" + key, str(value)])
        with mock.patch.object(socket, "socket", side_effect=AssertionError("network in dry-run")), \
             mock.patch.object(subprocess, "run", side_effect=AssertionError("process spawned in dry-run")), \
             mock.patch.object(self.kit, "SSHTransport", side_effect=AssertionError("credentials in dry-run"), create=True):
            return self.invoke(argv)

    def test_dry_run_witness_and_order(self):
        decoy = self.root / "operator-home" / ".cys/hostinger-ssh.env"
        decoy.parent.mkdir(parents=True)
        decoy.write_text("fixture-only connection input")
        normal_open = Path.open

        def refuse_decoy(path, *args, **kwargs):
            if path == decoy:
                raise AssertionError("dry-run read the operator connection file")
            return normal_open(path, *args, **kwargs)

        with mock.patch.dict(os.environ, {"HOME": str(self.root / "operator-home")}), \
             mock.patch.object(Path, "open", autospec=True, side_effect=refuse_decoy):
            rc, text = self.prepare()
        self.assertEqual(rc, 0, text)
        plan = json.loads((self.run_dir / "release-plan.json").read_text())
        self.assertEqual(plan["before_sums_sha256"], self.before_sums_sha)
        self.assertEqual(len(plan["forward"]), 16)
        self.assertEqual(plan["forward"][13:], ["downloads/SHA256SUMS.txt", "downloads/index.html", "index.html"])
        for rel, flat in (("index.html", "index.html"), ("downloads/index.html", "downloads-index.html")):
            page = (self.run_dir / "pages" / flat).read_bytes()
            self.assertEqual(page, fx.render_witness(self.templates[rel], fx.VERSION, self.sizes))
            self.assertEqual(plan["pages"][rel], {"pre": fx.sha((self.before / rel).read_bytes()), "want": fx.sha(page)})
        self.assertEqual(len(json.loads((self.run_dir / "expect.json").read_text())["assets"]), 14)

    def test_preflight_refuses_bad_or_missing_inputs(self):
        for label, changes in (("same version", {"previous": fx.VERSION}),
                               ("wrong sums", {"sums-sha": "0" * 64}),
                               ("unreadable skeleton directory", {"skeletons": self.root / "absent"}),
                               ("missing script directory", {"js-dir": self.root / "absent"})):
            with self.subTest(label=label):
                rc, text = self.prepare(**changes)
                self.assertNotEqual(rc, 0, text)
                self.assertFalse((self.run_dir / "release-plan.json").exists())

        victim = self.assets / f"cys_{fx.VERSION}_aarch64.dmg"
        victim.unlink()
        omitted = b"".join(line for line in self.sums.splitlines(keepends=True) if victim.name.encode() not in line)
        (self.assets / "SHA256SUMS.txt").write_bytes(omitted)
        rc, text = self.prepare(**{"sums-sha": fx.sha(omitted)})
        self.assertNotEqual(rc, 0, text)
        self.assertIn(victim.name, text)
        self.assertFalse((self.run_dir / "release-plan.json").exists())

    def test_refuses_changed_page_inputs_and_placeholder_even_under_a_fixture_pin(self):
        root = self.skeletons / "index.skeleton"
        original = self.templates["index.html"]
        root.write_bytes(original + b"\\n")
        rc, text = self.prepare()
        self.assertNotEqual(rc, 0, text)
        self.assertIn("reviewed skeleton digest differs", text)

        for label, changed, error in (
            ("placeholder", original + b"<!-- CYS-PLACEHOLDER -->", "unfilled page placeholder"),
            ("button", original.replace(b"Apple Silicon", b"Intel", 1), "SLOT-LABEL-MISMATCH"),
        ):
            with self.subTest(label=label):
                root.write_bytes(changed)
                profiles = fx.profiles(self.kit.checker, dict(self.templates, **{"index.html": changed}))
                with mock.patch.object(self.kit.checker, "PROFILES", profiles):
                    rc, text = self.prepare()
                self.assertNotEqual(rc, 0, text)
                self.assertIn(error, text)

        root.write_bytes(original)
        (self.js / "js/home.js").write_bytes(b"wrong synthetic bytes")
        rc, text = self.prepare()
        self.assertNotEqual(rc, 0, text)
        self.assertIn("SCRIPT-SHA", text)
        self.assertFalse((self.run_dir / "release-plan.json").exists())

    def test_live_verbs_refuse_before_receipt_credentials_or_transport(self):
        before = {path: fx.sha(path.read_bytes()) for path in self.docroot.rglob("*") if path.is_file()}
        for mode in ("apply", "resume", "rollback", "status"):
            for supplied_transport in (None, mock.Mock()):
                with self.subTest(mode=mode, injected=supplied_transport is not None), \
                     mock.patch.object(self.kit, "load_run", return_value={}, create=True) as load, \
                     mock.patch.object(self.kit, "SSHTransport", create=True) as credentials, \
                     mock.patch.object(self.kit, "publish", return_value={"ok": True}, create=True) as publish, \
                     mock.patch.object(subprocess, "run", side_effect=AssertionError("spawned transport")):
                    rc, text = self.invoke(
                        ["--"+mode, "--run-dir", str(self.run_dir), "--ts", self.ts,
                         "--sums-sha", fx.sha(self.sums), "--connection", str(self.root / "private.json")],
                        transport=supplied_transport,
                    )
                    self.assertEqual(rc, 1, text)
                    self.assertIn("homepage kit supports offline preparation only", text)
                    self.assertNotIn("private.json", text)
                    load.assert_not_called()
                    credentials.assert_not_called()
                    publish.assert_not_called()
                    if supplied_transport is not None:
                        self.assertEqual(supplied_transport.mock_calls, [])
        after = {path: fx.sha(path.read_bytes()) for path in self.docroot.rglob("*") if path.is_file()}
        self.assertEqual(after, before)
        self.assertEqual(list(self.workspace.iterdir()), [])
        self.assertFalse(self.run_dir.exists())

    def test_runbook_names_offline_kit_and_approved_predecessor_route(self):
        doc = (SCRIPTS.parent / "docs/RELEASE.md").read_text()
        section = doc.split("## 홈페이지 발행 키트", 1)[1].split("\n## ", 1)[0]
        self.assertIn("offline preparation and render inspection", section)
        self.assertIn("approved predecessor website procedure", section)
        self.assertIn("refuse before reading connection settings", section)

    def test_approval_hash_and_predecessor_rows_share_one_manifest_read(self):
        path = self.before / "SHA256SUMS.txt"
        approved = path.read_bytes()
        wrong = b"0" * 64 + approved[64:]
        path.write_bytes(wrong)
        read_bytes, read_text = Path.read_bytes, Path.read_text
        seen = []

        def swap_after_read(read):
            def wrapped(source, *args, **kwargs):
                result = read(source, *args, **kwargs)
                if source == path:
                    seen.append(source)
                    source.write_bytes(approved)
                return result
            return wrapped

        with mock.patch.object(Path, "read_bytes", autospec=True, side_effect=swap_after_read(read_bytes)), \
             mock.patch.object(Path, "read_text", autospec=True, side_effect=swap_after_read(read_text)):
            rc, text = self.prepare()
        self.assertEqual(seen, [path])
        self.assertNotEqual(rc, 0, text)
        self.assertIn("SUMS sha256", text)
        self.assertFalse((self.run_dir / "release-plan.json").exists())



if __name__ == "__main__":
    unittest.main()
