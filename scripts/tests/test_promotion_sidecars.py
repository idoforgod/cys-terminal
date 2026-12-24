"""The same promotion input must pass both manifest and Mac sidecar checks."""
import io
import re
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest
from unittest import mock

from test_check_macho_arch import ustar_archive
from test_release_verify import BODY_OK, V, build_fixture, rv, write_sums
from test_download_page_v2 import SCRIPTS, load_script


class PromotionSidecarTests(unittest.TestCase):
    def test_macos_build_checks_modes_on_all_three_product_artifacts(self):
        workflow = (SCRIPTS.parent / ".github/workflows/release.yml").read_text()
        build = self.workflow_jobs(workflow)["build"]
        for artifact in ("$SRC/macos/cys.app", "$DST/macos/cys.app.tar.gz", "$MNT/.support/cys.app"):
            with self.subTest(artifact=artifact):
                calls = [line.strip() for line in build.splitlines()
                         if line.strip().startswith("gate ") and line.strip().endswith(f'"{artifact}"')]
                self.assertEqual(calls, [f'gate --require-sidecar-modes "${{REQ[@]}}" "{artifact}"'])

    def test_manifest_consistent_draft_still_requires_executable_macos_sidecars(self):
        checker = load_script(SCRIPTS, "check_macho_arch")
        with tempfile.TemporaryDirectory() as scratch:
            assets = Path(build_fixture(scratch))
            names = ["cys_%s_%s.dmg" % (V, arch) for arch in ("aarch64", "x64")]
            archives = ["cys_%s.app.tar.gz" % arch for arch in ("aarch64", "x64")]
            seen = []
            bad_dmg = None

            def inspect(command, **kwargs):
                self.assertEqual(command[2], "--sidecar-modes-only")
                rc = 0
                for path in map(Path, command[3:]):
                    self.assertEqual(path.parent, assets)
                    seen.append(path.name)
                    if path.suffix == ".dmg":
                        rc = max(rc, int(path.name == bad_dmg))  # no native mount in this fixture
                    else:
                        rc = max(rc, checker.check_sidecar_modes_only(str(path), []))
                return subprocess.CompletedProcess(command, rc)

            def bundle(mode):
                for name in archives:
                    with ustar_archive(assets / name) as archive:
                        for binary in ("cys", "cysd"):
                            info = tarfile.TarInfo("cys.app/Contents/MacOS/" + binary)
                            info.mode = mode if binary == "cysd" and name == archives[0] else 0o755
                            info.size = 5
                            archive.addfile(info, io.BytesIO(b"stub!"))
                write_sums(assets)

            def promote(digest=None):
                args = V, str(assets), BODY_OK
                if not hasattr(rv, "check_macos_sidecars"):
                    return rv.verify(*args)  # the actual baseline promotion check
                return rv.verify(*args, expected_manifest_sha256=digest or rv.sha256_file(assets / rv.SUMS_NAME))

            with mock.patch.object(subprocess, "run", side_effect=inspect):
                bundle(0o755)
                self.assertEqual(len(promote()[0]), 13)
                if hasattr(rv, "check_macos_sidecars"):
                    self.assertCountEqual(seen, names + archives)
                with self.subTest(case="manifest-consistent 0644 updater"):
                    bundle(0o644)
                    with self.assertRaisesRegex(rv.VerifyError, "sidecar"):
                        promote()
                with self.subTest(case="manifest-consistent refused DMG"):
                    bundle(0o755)
                    bad_dmg = names[1]
                    with self.assertRaisesRegex(rv.VerifyError, "sidecar"):
                        promote()
                with self.subTest(case="wrong reviewed manifest"):
                    bad_dmg = None
                    seen.clear()
                    with self.assertRaisesRegex(rv.VerifyError, "reviewed release digest"):
                        promote("0" * 64)
                    self.assertEqual(seen, [])

    def test_public_request_refuses_before_checkout_or_transport(self):
        workflow = (SCRIPTS.parent / ".github/workflows/release-publish.yml").read_text()
        jobs = self.workflow_jobs(workflow)
        self.assertIn("refuse-public-promotion", jobs)
        refusal = jobs["refuse-public-promotion"]
        self.assertIn("if: inputs.confirm != 'VERIFY'", refusal)
        self.assertIn("permissions: {}", refusal)
        self.assertNotIn("uses:", refusal)
        self.assertNotIn("environment:", refusal)
        steps = refusal.split("    steps:\n", 1)[1]
        self.assertEqual(len(re.findall(r"(?m)^      - ", steps)), 1)
        script = steps.split("        run: |\n", 1)[1]
        script = "\n".join(line.removeprefix("          ") for line in script.splitlines())
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ("gh", "git", "curl", "ssh", "wget"):
                tripwire = root / name
                tripwire.write_text("#!/bin/sh\n: > remote-called\nexit 99\n")
                tripwire.chmod(0o700)
            result = subprocess.run(
                ["/bin/bash", "--noprofile", "--norc", "-s"],
                input=script, text=True, capture_output=True, cwd=root,
                env={"PATH": str(root), "HOME": str(root)},
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("Public promotion is disabled", result.stderr)
            self.assertFalse((root / "remote-called").exists())

    def test_read_only_mac_preflight_requires_the_checked_manifest_path(self):
        workflow = (SCRIPTS.parent / ".github/workflows/release-publish.yml").read_text()
        jobs = self.workflow_jobs(workflow)
        self.assertEqual(set(jobs), {"refuse-public-promotion", "verify-draft"})
        preflight = jobs["verify-draft"]
        self.assertIn("name: Mac draft preflight (read-only)", preflight)
        self.assertIn("if: inputs.confirm == 'VERIFY'", preflight)
        self.assertRegex(preflight, r"(?m)^    runs-on: macos-")
        self.assertRegex(workflow, r"(?m)^  contents: read$")
        self.assertNotRegex(workflow, r"(?m)^ +contents: write$")
        self.assertNotIn("permissions:", preflight)
        self.assertNotIn("secrets.", workflow)
        self.assertRegex(preflight, r'release-verify\.py\s+\\\n[\s\S]*?--expected-manifest-sha256 "\$EXPECTED_BUNDLE_SHA256"')
        self.assertNotRegex(workflow, r"gh release (?:edit|create|upload|delete)(?: |$)")
        self.assertNotIn("--draft=false", workflow)

    def test_runbook_names_verification_only_mac_preflight_before_publish(self):
        runbook = (SCRIPTS.parent / "docs/RELEASE.md").read_text()
        self.assertIn("Mac draft preflight (read-only)", runbook)
        self.assertIn("confirm=VERIFY", runbook)
        self.assertIn("before the first real publish", runbook.lower())
        self.assertIn("both native DMG mounts and detaches", runbook)

    def workflow_jobs(self, workflow):
        jobs = workflow.split("\njobs:\n", 1)[1]
        pairs = re.split(r"(?m)^  ([a-z][a-z-]*):\n", jobs)[1:]
        return dict(zip(pairs[::2], pairs[1::2]))


if __name__ == "__main__":
    unittest.main()
