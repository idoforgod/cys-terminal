#!/usr/bin/env python3
"""Test fence verification for run_bootstrap_health.py (Q8-TESTFENCE).

Verifies that when real-folder environment variables (CYS_ACCOUNT_DIR,
CLAUDE_CONFIG_DIR, and the S0 product real-folder variable set) are present
in the parent environment pointing at a watched scratch folder standing in
for a real lane config:
  1. Running run_bootstrap_health.py (including H-SEED-CAPGATE-1) writes
     NOTHING to the watched folder (file list and SHA-256 hashes identical).
  2. _base_env() drops every real-folder variable from the S0 list.
  3. _env_patch() neutralises inherited real-folder variables when setting
     a temp HOME, and the top-of-file guard refuses to let a real-folder
     variable survive into a test environment.
"""
import hashlib
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TESTS_DIR = Path(__file__).resolve().parent
RUNNER = TESTS_DIR / "run_bootstrap_health.py"

# S0 product real-folder override variables (excluding OS HOME/PATH/TMPDIR)
S0_REAL_FOLDER_VARS = (
    "CYS_ACCOUNT_DIR",
    "CLAUDE_CONFIG_DIR",
    "CYS_CONFIG_DIR",
    "CYS_PACK_DIR",
    "JAVIS_PACK_DIR",
    "CYS_STATE_DIR",
    "CYS_SOCKET",
    "AITERM_SOCKET",
    "JAVIS_SOCKET",
    "CYS_GATE_LANE_SOCKET",
    "CYS_BIN",
    "CYS_DEPT_BIN",
    "CYS_STATE_LEDGER_BIN",
    "CYS_DEPTS_JSON",
    "CYS_ROOT",
    "JAVIS_ROOT",
    "CYS_PROJECT_ROOT",
    "CYS_LOCAL_DIR",
    "CYS_ROUND_DIR",
    "CYS_MEMORY_DIR",
    "CYS_BACKUP_DIR",
    "CYS_SOUL",
    "CYS_SOUL_PATH",
    "CYS_HARNESS_HOME",
    "CYS_WORKER_PROFILE_DIR",
    "CYS_PROFILE_DIRS",
    "CYS_REPO_DIR",
    "CYS_TODO_DIRS",
    "CYS_REPORT_GATE_DIR",
    "CYS_SESSION_PROJECT_DIR",
    "CYS_CHANNEL_HEALTH_PATH",
    "HUD_STATE_DIR",
    "HUD_CYS_BIN",
    "OVERSEER_STATE_DIR",
    "PHOENIX_DEPT_STATE_ROOT",
    "MGRLOOP_FROZEN_DIR",
    "XDG_STATE_HOME",
)


def snapshot_tree(root: Path) -> dict:
    """Return {relpath: sha256_hex} for every file under root."""
    snap = {}
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort()
        for fn in sorted(filenames):
            p = Path(dirpath) / fn
            rel = str(p.relative_to(root))
            h = hashlib.sha256(p.read_bytes()).hexdigest()
            snap[rel] = h
    return snap


def load_runner_module():
    spec = importlib.util.spec_from_file_location("run_bootstrap_health_mod", str(RUNNER))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def clean_parent_env(**extra) -> dict:
    env = dict(os.environ)
    for k in list(env):
        if k.startswith(("CYS_", "CLAUDE_", "AITERM_", "JAVIS_", "HUD_", "OVERSEER_", "PHOENIX_", "MGRLOOP_")):
            env.pop(k, None)
    env.pop("XDG_STATE_HOME", None)
    env.update(extra)
    return env


class TestBootstrapHealthFence(unittest.TestCase):
    def test_s1_watched_folder_untouched_by_h_seed_capgate_1(self):
        """With CYS_ACCOUNT_DIR and CLAUDE_CONFIG_DIR set to a watched scratch folder,
        H-SEED-CAPGATE-1 must write NOTHING there."""
        with tempfile.TemporaryDirectory(prefix="q8-watched-") as td:
            watched = Path(td)
            acct = watched / "account"
            ccd = watched / "claude"
            acct.mkdir()
            ccd.mkdir()
            (acct / "settings.json").write_text('{"sentinel": "real-account"}\n', encoding="utf-8")
            (ccd / "settings.json").write_text('{"sentinel": "real-claude"}\n', encoding="utf-8")
            before = snapshot_tree(watched)

            env = clean_parent_env(
                CYS_ACCOUNT_DIR=str(acct),
                CLAUDE_CONFIG_DIR=str(ccd),
            )
            r = subprocess.run(
                [sys.executable, str(RUNNER), "--json", "--only", "H-SEED-CAPGATE-1"],
                env=env,
                capture_output=True,
                text=True,
                timeout=120,
            )
            after = snapshot_tree(watched)
            self.assertEqual(
                before,
                after,
                f"Watched folder modified! before={before} after={after}\n"
                f"acct settings={(acct / 'settings.json').read_text(encoding='utf-8', errors='replace')}\n"
                f"ccd settings={(ccd / 'settings.json').read_text(encoding='utf-8', errors='replace')}",
            )
            self.assertEqual(r.returncode, 0, f"H-SEED-CAPGATE-1 failed: rc={r.returncode} stderr={r.stderr[:400]}")

    def test_s1_base_env_drops_all_s0_real_folder_vars(self):
        """_base_env() must strip every S0 real-folder variable inherited from os.environ."""
        mod = load_runner_module()
        with tempfile.TemporaryDirectory(prefix="q8-baseenv-") as td:
            saved = {}
            try:
                for k in S0_REAL_FOLDER_VARS:
                    saved[k] = os.environ.get(k)
                    os.environ[k] = os.path.join(td, k.lower())
                env = mod._base_env()
                leaked = [k for k in S0_REAL_FOLDER_VARS if k in env]
                self.assertEqual(leaked, [], f"_base_env() leaked real-folder vars: {leaked}")
            finally:
                for k, v in saved.items():
                    if v is None:
                        os.environ.pop(k, None)
                    else:
                        os.environ[k] = v

    def test_s1_top_guard_refuses_surviving_real_folder_var(self):
        """Top-of-file guard must refuse when a real-folder variable survives into a test env."""
        mod = load_runner_module()
        self.assertTrue(
            hasattr(mod, "_assert_test_env_fenced"),
            "run_bootstrap_health.py lacks top-of-file guard _assert_test_env_fenced",
        )
        with tempfile.TemporaryDirectory(prefix="q8-guard-") as td:
            outside = os.path.join(td, "outside-lane-account")
            bad_env = {"HOME": os.path.join(td, "home"), "CYS_ACCOUNT_DIR": outside}
            with self.assertRaises(mod.Fail):
                mod._assert_test_env_fenced(bad_env, temp_home=os.path.join(td, "home"))

    def test_s3_planted_env_patch_and_symlink_to_watched_folder_fails_suite(self):
        """Planted call targeting the watched folder (directly or via symlink) must make
        run_bootstrap_health.main() fail (rc=1) without writing to the watched folder."""
        with tempfile.TemporaryDirectory(prefix="q8-planted-") as td:
            watched = Path(td) / "watched"
            acct = watched / "account"
            ccd = watched / "claude"
            acct.mkdir(parents=True)
            ccd.mkdir(parents=True)
            (acct / "settings.json").write_text('{"sentinel": "real-account"}\n', encoding="utf-8")
            (ccd / "settings.json").write_text('{"sentinel": "real-claude"}\n', encoding="utf-8")
            link_acct = Path(td) / "acct-symlink"
            os.symlink(acct, link_acct)
            before = snapshot_tree(watched)

            probe_code = (
                "import importlib.util, os, sys, tempfile\n"
                "spec = importlib.util.spec_from_file_location('rbh', sys.argv[1])\n"
                "mod = importlib.util.module_from_spec(spec)\n"
                "spec.loader.exec_module(mod)\n"
                "target = sys.argv[2]\n"
                "def _planted():\n"
                "    with tempfile.TemporaryDirectory() as t:\n"
                "        with mod._env_patch(HOME=t, CYS_PACK_DIR=t, CYS_ACCOUNT_DIR=target):\n"
                "            with open(os.path.join(target, 'settings.json'), 'w') as f:\n"
                "                f.write('{\"pwned\": true}\\n')\n"
                "    return 'planted'\n"
                "mod._REG.append(('H-PLANTED-Q8', 'W1a', 'planted write', ['Q8'], _planted))\n"
                "sys.argv = ['rbh', '--json', '--only', 'H-PLANTED-Q8']\n"
                "sys.exit(mod.main())\n"
            )
            env = clean_parent_env(CYS_ACCOUNT_DIR=str(acct), CLAUDE_CONFIG_DIR=str(ccd))
            for label, target in (("direct", str(acct)), ("symlink", str(link_acct))):
                r = subprocess.run(
                    [sys.executable, "-c", probe_code, str(RUNNER), target],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                after = snapshot_tree(watched)
                self.assertEqual(r.returncode, 1, f"{label}: expected rc=1, got {r.returncode} out={r.stdout[:300]}")
                self.assertEqual(before, after, f"{label}: watched folder was modified!")
                payload = json.loads(r.stdout)
                self.assertEqual(payload["summary"]["verdict"], "RED")
                self.assertEqual(payload["summary"]["fail"], 1)

    def test_s3_planted_os_environ_leak_after_specimen_fails_suite(self):
        """A planted specimen that leaks a real-folder var into os.environ must fail the suite."""
        with tempfile.TemporaryDirectory(prefix="q8-leak-after-") as td:
            watched = Path(td) / "watched"
            acct = watched / "account"
            acct.mkdir(parents=True)
            (acct / "settings.json").write_text('{"sentinel": "real-account"}\n', encoding="utf-8")

            probe_code = (
                "import importlib.util, os, sys\n"
                "spec = importlib.util.spec_from_file_location('rbh', sys.argv[1])\n"
                "mod = importlib.util.module_from_spec(spec)\n"
                "spec.loader.exec_module(mod)\n"
                "def _planted_leak():\n"
                "    os.environ['CYS_ACCOUNT_DIR'] = sys.argv[2]\n"
                "    return 'leaked'\n"
                "mod._REG.append(('H-PLANTED-LEAK', 'W1a', 'planted env leak', ['Q8'], _planted_leak))\n"
                "sys.argv = ['rbh', '--json', '--only', 'H-PLANTED-LEAK']\n"
                "sys.exit(mod.main())\n"
            )
            env = clean_parent_env(CYS_ACCOUNT_DIR=str(acct))
            r = subprocess.run(
                [sys.executable, "-c", probe_code, str(RUNNER), str(acct)],
                env=env,
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(r.returncode, 1, f"expected rc=1 for post-specimen env leak, got {r.returncode}")
            payload = json.loads(r.stdout)
            self.assertEqual(payload["summary"]["verdict"], "RED")
            self.assertEqual(payload["summary"]["fail"], 1)

    def test_s3_planted_direct_write_detected_by_watched_snapshot(self):
        """Calibration: a direct write into the watched folder must flip snapshot_tree equality."""
        with tempfile.TemporaryDirectory(prefix="q8-oracle-") as td:
            watched = Path(td)
            acct = watched / "account"
            acct.mkdir()
            (acct / "settings.json").write_text('{"sentinel": "real-account"}\n', encoding="utf-8")
            before = snapshot_tree(watched)
            (acct / "settings.json").write_text('{"sentinel": "mutated"}\n', encoding="utf-8")
            after = snapshot_tree(watched)
            self.assertNotEqual(before, after, "snapshot_tree failed to detect a planted write")

    def test_s3_normal_developer_env_runs_green(self):
        """Normal developer machine env (no CYS_*/CLAUDE_* set) must not be refused by the guard."""
        env = clean_parent_env()
        r = subprocess.run(
            [sys.executable, str(RUNNER), "--json", "--only", "H-SEED-CAPGATE-1,H-SEED-2,H-CONC-3,H-META-OFF"],
            env=env,
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(r.returncode, 0, f"normal dev env failed: rc={r.returncode} err={r.stderr[:400]}")
        payload = json.loads(r.stdout)
        self.assertEqual(payload["summary"]["verdict"], "GREEN")
        self.assertEqual(payload["summary"]["pass"], 4)

    def test_r1_mixed_case_real_folder_var_blocked(self):
        """R1 adversarial: mixed-case env var (e.g. cys_account_dir) must be stripped and refused."""
        mod = load_runner_module()
        with tempfile.TemporaryDirectory(prefix="q8-r1-case-") as td:
            outside = os.path.join(td, "outside-acct")
            saved = os.environ.get("cys_account_dir")
            try:
                os.environ["cys_account_dir"] = outside
                env = mod._base_env()
                self.assertNotIn("cys_account_dir", env, "_base_env leaked lowercase cys_account_dir")
                with self.assertRaises(mod.Fail):
                    mod._assert_test_env_fenced(
                        {"HOME": os.path.join(td, "home"), "cys_account_dir": outside},
                        temp_home=os.path.join(td, "home"),
                    )
            finally:
                if saved is None:
                    os.environ.pop("cys_account_dir", None)
                else:
                    os.environ["cys_account_dir"] = saved


if __name__ == "__main__":
    unittest.main()
