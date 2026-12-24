"""The release replay is explicit, and the ordinary tests include a v2 control."""
import contextlib
import io
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest import mock

import test_download_page_v2 as replay


class ReplayGateTests(unittest.TestCase):
    def invoke(self, *args):
        return subprocess.run([sys.executable, "-I", "-B", str(Path(replay.__file__)), *args],
                              env={"PATH": os.defpath}, capture_output=True, text=True, timeout=120)   # only against a hang; the child took 36 s at GitHub on 12-23, the guard was 20

    def test_real_replay_requires_an_explicit_evidence_directory(self):
        result = self.invoke("--real-evidence")
        self.assertEqual(result.returncode, 2)
        self.assertIn("Set CYS_SAVED_V2_EVIDENCE", result.stderr)
        self.assertNotIn("unrecognized arguments", result.stderr)

    def test_real_replay_refuses_even_one_skip(self):
        class SkippedCase(unittest.TestCase):
            @unittest.skip("deliberate control")
            def test_evidence(self):
                pass

        suite = unittest.defaultTestLoader.loadTestsFromTestCase(SkippedCase)
        with mock.patch.dict(os.environ, {"CYS_SAVED_V2_EVIDENCE": "/fixture-only"}), \
             mock.patch.object(unittest.defaultTestLoader, "loadTestsFromModule", return_value=suite), \
             contextlib.redirect_stdout(io.StringIO()) as output, contextlib.redirect_stderr(io.StringIO()):
            if hasattr(replay, "main"):
                rc = replay.main([replay.__file__, "--real-evidence"])
            else:
                rc = int(not unittest.TextTestRunner().run(suite).wasSuccessful())
        self.assertEqual(rc, 1)
        self.assertIn("0 executed, 1 skipped", output.getvalue())

    def test_matching_token_response_control_runs_without_saved_inputs(self):
        result = self.invoke("-v")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertRegex(result.stderr, r"test_matching_token_checks_versioned_bytes .*\.\.\. ok")


if __name__ == "__main__":
    unittest.main()
