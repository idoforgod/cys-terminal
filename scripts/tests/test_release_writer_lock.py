"""Local tests for the release-writer lock and the offline cutover census."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
WRITERS = ("release.yml", "release-postprocess.yml", "release-publish.yml", "pack-release.yml")
LOCK = {
    "group": "release-write-lock",
    "queue": "max",
    "cancel-in-progress": "false",
}
WRITE_PERMISSION = re.compile(r"""(?:^\s*|[,{]\s*)['"]?contents['"]?\s*:\s*['"]?write['"]?(?=[\s,}#]|$)|^\s*['"]?permissions['"]?\s*:\s*['"]?write-all['"]?(?=[\s#]|$)""", re.M)


RELEASE_COMMAND = re.compile(
    r"\bgh\s+release\s+(?:create|edit|upload|delete(?:-asset)?)\b"
    r"|\buses\s*:\s*['\"]?tauri-apps/tauri-action@"
    r"|\b(?:createRelease|updateRelease|uploadReleaseAsset|deleteRelease(?:Asset)?)\s*\("
)
RELEASE_REQUEST = re.compile(r"""\b(?P<tool>gh\s+api|curl)\b[^\n]*?/releases(?=[/'"\s?]|$)""")
WRITE_METHOD = re.compile(r"""(?:-X\s*|--(?:method|request)[=\s]+)['"]?(POST|PUT|PATCH|DELETE)\b""", re.I)
READ_METHOD = re.compile(r"""(?:-X\s*|--(?:method|request)[=\s]+)['"]?(GET|HEAD)\b""", re.I)
GH_BODY = re.compile(r"(?:^|\s)(?:-[fF](?=\s|[^-\s])|--(?:field|raw-field|input)(?=[=\s]))")
CURL_BODY = re.compile(r"(?:^|\s)(?:-[dFT](?=\s|[^-\s])|--(?:data(?:-[\w-]+)?|form|json|upload-file)(?=[=\s]))")
CURL_QUERY = re.compile(r"(?:^|\s)(?:-G|--get)(?=\s|$)")

ACTION_EXPRESSION = re.compile(r"\$\{\{((?:'(?:[^']|'')*'|[^'])*?)\}\}", re.S)
DEFAULT_SECRET = re.compile(
    r"""\bsecrets\s*(?:\.\s*GITHUB_TOKEN\b|\[\s*(['"])GITHUB_TOKEN\1\s*\])""", re.I
)
SECRET_CONTEXT = re.compile(r"\bsecrets\b", re.I)
INHERITED_SECRETS = re.compile(
    r"""(?:^[ \t]*|[{,][ \t]*)['"]?secrets['"]?\s*:\s*['"]?inherit['"]?(?=[ \t]*[},#]|[ \t]*$)""", re.M
)


def uses_nondefault_secrets(source):
    if INHERITED_SECRETS.search(source):
        return True
    # Leave unrecognized/dynamic secret access flagged. Only proven
    # references to the built-in default token are removed from the scan.
    return any(
        SECRET_CONTEXT.search(DEFAULT_SECRET.sub("", expression))
        for expression in ACTION_EXPRESSION.findall(source)
    )


def writes_release(source):
    statements = re.sub(r"\\\n[ \t]*", " ", source)
    for line in statements.splitlines():
        if line.lstrip().startswith("#"):
            continue
        if RELEASE_COMMAND.search(line):
            return True
        request = RELEASE_REQUEST.search(line)
        if not request:
            continue
        if WRITE_METHOD.search(line):
            return True
        if READ_METHOD.search(line):
            continue
        if request["tool"] == "curl":
            if not CURL_QUERY.search(line) and CURL_BODY.search(line):
                return True
        elif GH_BODY.search(line):
            return True
    return False


def is_writer(name, source):
    return (
        name in WRITERS
        or WRITE_PERMISSION.search(source)
        or writes_release(source)
        or uses_nondefault_secrets(source)
    )


def workflow_lock(source):
    match = re.search(r"^concurrency:\s*\n((?:^[ ]+\S[^\n]*\n)+)", source, re.M)
    if not match:
        return {}
    return dict(re.findall(r"^  ([\w-]+): ([^\n]+)$", match[1], re.M))


def unlocked_writers(workflows):
    return [
        name for name, source in sorted(workflows.items())
        if is_writer(name, source) and (name not in WRITERS or workflow_lock(source) != LOCK)
    ]


class WorkflowTests(unittest.TestCase):
    def test_census_every_writer_uses_the_same_workflow_level_lock(self):
        workflows = {
            path.name: path.read_text()
            for path in WORKFLOWS.iterdir()
            if path.suffix in (".yml", ".yaml")
        }
        self.assertTrue(set(WRITERS).issubset(workflows))
        self.assertEqual(unlocked_writers(workflows), [])
        self.assertEqual(
            sorted(name for name, body in workflows.items()
                   if name not in WRITERS and is_writer(name, body)),
            [],
            "add every new writer to the cutover inventory",
        )
        for name in WRITERS:
            with self.subTest(workflow=name):
                self.assertNotRegex(workflows[name], r"(?m)^ +concurrency:")

    def test_census_catches_an_added_workflow_and_a_wrong_group(self):
        for permission in (
            "permissions:\n  contents: write\n",
            "permissions: { 'contents': 'write' }\n",
            "permissions: write-all\n",
        ):
            with self.subTest(permission=permission):
                self.assertEqual(unlocked_writers({"extra.yaml": permission}), ["extra.yaml"])
        changed_group = "concurrency:\n  group: other\n  queue: max\n  cancel-in-progress: false\n"
        self.assertEqual(unlocked_writers({"pack-release.yml": changed_group}), ["pack-release.yml"])

    def test_census_refuses_release_commands_even_with_read_only_permissions(self):
        for command in (
            'gh release edit "$TAG" --draft=false',
            'gh release upload "$TAG" file.zip',
            'gh release create "$TAG"',
            'gh release delete "$TAG"',
            'gh api --method PATCH "repos/$GITHUB_REPOSITORY/releases/17"',
            'curl "https://api.github.com/repos/example/fixture/releases/17" -X DELETE',
            'gh api "repos/$GITHUB_REPOSITORY/releases" --field draft=true',
        ):
            with self.subTest(command=command):
                specimen = "permissions:\n  contents: read\njobs:\n  outside:\n"
                specimen += "    steps:\n      - run: |\n          " + command + "\n"
                self.assertEqual(unlocked_writers({"borrowed-token.yml": specimen}), ["borrowed-token.yml"])
        specimen = "permissions: {contents: read}\n  - uses: tauri-apps/tauri-action@v0\n"
        self.assertEqual(unlocked_writers({"tauri.yml": specimen}), ["tauri.yml"])
        read = '  - run: gh api "repos/$GITHUB_REPOSITORY/releases/latest"\n'
        self.assertEqual(unlocked_writers({"reader.yml": read}), [])
        ordinary_download = ('run: curl -fL -o asset.zip '
                             '"https://github.com/example/fixture/releases/download/v1.2.3/asset.zip"\n')
        self.assertEqual(unlocked_writers({"download.yml": ordinary_download}), [])

    def test_census_refuses_an_env_held_release_endpoint_with_a_pat(self):
        specimen = """on: push
permissions: {contents: read}
jobs:
  outside:
    runs-on: ubuntu-latest
    env:
      ENDPOINT: repos/example/fixture/releases/17
      GH_TOKEN: ${{ secrets.RELEASE_PAT }}
    steps:
      - run: gh api --method PATCH "$ENDPOINT"
"""
        self.assertEqual(unlocked_writers({"env-endpoint.yml": specimen}), ["env-endpoint.yml"])

    def test_census_refuses_a_helper_script_with_a_pat(self):
        specimen = """on: push
permissions: {contents: read}
jobs:
  outside:
    runs-on: ubuntu-latest
    steps:
      - run: bash scripts/update-candidate.sh
        env:
          GH_TOKEN: ${{ secrets['RELEASE_PAT'] }}
"""
        self.assertEqual(unlocked_writers({"helper.yml": specimen}), ["helper.yml"])

    def test_census_accepts_both_default_token_contexts_for_a_read_only_helper(self):
        for default in ("secrets.GITHUB_TOKEN", "github.token", "secrets['GITHUB_TOKEN']"):
            with self.subTest(default=default):
                specimen = (
                    "permissions: {contents: read}\njobs:\n  outside:\n"
                    "    env:\n      GH_TOKEN: ${{ " + default + " }}\n"
                    "    steps:\n      - run: bash scripts/scan-pack-secrets.sh\n"
                )
                self.assertEqual(unlocked_writers({"reader.yml": specimen}), [])

    def test_census_refuses_dynamic_or_inherited_secret_access(self):
        for specimen in (
            "run: echo ${{ secrets[vars.TOKEN_NAME] }}\n",
            "run: echo ${{ toJSON(secrets) }}\n",
            "jobs:\n  caller:\n    secrets: inherit\n",
            "env:\n  GH_TOKEN: ${{ secrets.GITHUB_TOKEN_ALIAS }}\n",
        ):
            with self.subTest(specimen=specimen):
                self.assertEqual(unlocked_writers({"opaque.yml": specimen}), ["opaque.yml"])

    def test_writer_matrix_is_serial_and_pack_still_depends_on_build(self):
        source = (WORKFLOWS / "release.yml").read_text()
        build = re.search(r"(?m)^  build:\n([\s\S]+?)(?=^  [\w-]+:)", source)
        self.assertIsNotNone(build)
        self.assertRegex(build[1], r"(?m)^    strategy:\n(?:^      [^\n]+\n)*?      max-parallel: 1$")
        self.assertRegex(build[1], r"(?m)^      fail-fast: false\b")
        self.assertIn("matrix:", build[1])
        self.assertRegex(source, r"(?m)^  pack-artifacts:\n(?:^    [^\n]+\n)*?^    needs: \[build,")


class CutoverTests(unittest.TestCase):
    def git(self, *args):
        result = subprocess.run(
            ["git", "-C", str(self.repo), *args], check=True, capture_output=True, text=True
        )
        return result.stdout.strip()

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.repo = Path(temporary.name)
        self.git("init", "-q")
        self.git("config", "user.name", "Release test")
        self.git("config", "user.email", "release-test@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        workflows = self.repo / ".github/workflows"
        workflows.mkdir(parents=True)
        for name in WRITERS:
            (workflows / name).write_text("concurrency: old-ref-group\n")
        self.git("add", ".")
        self.git("commit", "-qm", "legacy writers")
        self.legacy = self.git("rev-parse", "HEAD")
        for name in WRITERS:
            (workflows / name).write_text(
                "concurrency:\n  group: release-write-lock\n  queue: max\n  cancel-in-progress: false\n"
            )
        self.git("commit", "-qam", "reviewed lock")
        self.approved = self.git("rev-parse", "HEAD")
        self.git("commit", "--allow-empty", "-qm", "candidate with same workflows")
        self.candidate = self.git("rev-parse", "HEAD")
        self.census = {
            name: {"total_count": 0, "workflow_runs": []}
            for name in WRITERS
        }
        self.checker = ROOT / "scripts/check-release-writer-cutover.py"
        self.assertTrue(self.checker.is_file(), "offline cutover guard is absent")

    def add_run(self, name, status, sha, run_id=1234):
        record = self.census[name]
        record["workflow_runs"].append({"id": run_id, "status": status, "head_sha": sha})
        record["total_count"] += 1

    def check(self, expected, *diagnostics, tag=None, dispatch=None, cutover=None):
        snapshot = self.repo / "snapshot.json"
        snapshot.write_text(json.dumps(self.census))
        result = subprocess.run([
            sys.executable, "-B", str(self.checker), "--repo", str(self.repo),
            "--cutover-commit", cutover or self.approved, "--tag-commit", tag or self.candidate,
            "--dispatch-commit", dispatch or self.candidate, str(snapshot),
        ], capture_output=True, text=True)
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
        for diagnostic in diagnostics:
            self.assertIn(diagnostic, result.stdout + result.stderr)

    def test_drained_legacy_and_active_reviewed_writer_pass(self):
        self.add_run("release.yml", "completed", self.legacy)
        self.add_run("pack-release.yml", "queued", self.candidate, 2345)
        self.check(0, "cutover census accepted")

    def test_legacy_rerun_active_or_awaiting_a_slot_refuses(self):
        for status in ("in_progress", "queued", "pending", "waiting", "requested"):
            with self.subTest(status=status):
                self.census["release-postprocess.yml"] = {"total_count": 0, "workflow_runs": []}
                self.add_run("release-postprocess.yml", status, self.legacy)
                self.check(2, "release-postprocess.yml", "1234", self.legacy)

    def test_unknown_active_commit_or_status_refuses(self):
        self.add_run("pack-release.yml", "queued", "f" * 40)
        self.check(2, "pack-release.yml", "1234", "f" * 40)
        self.census["pack-release.yml"]["workflow_runs"][0].update(
            status="unknown-state", head_sha=self.candidate
        )
        self.check(2, "pack-release.yml", "1234", "unknown-state")

    def test_incomplete_or_duplicate_run_evidence_refuses(self):
        self.census["release.yml"]["total_count"] = 1
        self.check(2, "release.yml", "count")
        self.census["release.yml"]["total_count"] = 0
        self.add_run("release.yml", "completed", self.legacy)
        self.add_run("pack-release.yml", "completed", self.legacy)
        self.check(2, "duplicate", "1234")

    def test_both_tag_and_dispatch_must_use_the_reviewed_workflows(self):
        self.check(2, "tag", "release.yml", tag=self.legacy)
        self.check(2, "dispatch", "release.yml", dispatch=self.legacy)

    def test_internally_consistent_legacy_definitions_cannot_be_a_cutover(self):
        self.check(
            2, "reviewed cutover", "release-write-lock",
            tag=self.legacy, dispatch=self.legacy, cutover=self.legacy,
        )

    def test_missing_writer_census_refuses(self):
        del self.census["pack-release.yml"]
        self.check(2, "writer census", "pack-release.yml")


if __name__ == "__main__":
    unittest.main()
