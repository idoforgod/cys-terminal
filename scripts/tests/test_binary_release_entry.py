#!/usr/bin/env python3
"""Local-only binary tag entry, exercised with real Git and captured pre-tag inputs."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager, redirect_stdout
from hashlib import sha256
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

from test_copy_drift_pre_tag import WATCHED, drift

SCRIPT = Path(__file__).resolve().parents[1] / "binary-release.py"
REPO = drift.REPO_DEFAULT
TAG = "v9.0.0"
REF = "refs/tags/" + TAG
BRANCH_URL = f"/repos/{REPO}/branches/main"
TREE = "b" * 40
TREE_URL = f"/repos/{REPO}/git/trees/{TREE}?recursive=1"


def digest(data):
    return sha256(data).hexdigest()


def get_entry():
    spec = importlib.util.spec_from_file_location("binary_release_tested", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def os_process_entries():
    return ["system", *sorted(name for name in dir(os)
                              if name.startswith(("exec", "spawn", "posix_spawn"))
                              and callable(getattr(os, name)))]


@contextmanager
def parent_process_tripwire(hook=None):
    """Observe direct Python dispatch only; already launched children are outside these mocks."""
    allowed = {"cat-file", "for-each-ref", "ls-tree", "mktag", "rev-parse", "update-ref", "var"}
    config_probes = (("--get", "tag.gpgSign"), ("--get", "credential.helper"))
    real_run, real_popen = subprocess.run, subprocess.Popen
    calls = []

    def validate(args, positional, kwargs):
        if (positional or kwargs.get("shell") or kwargs.get("executable") is not None
                or not isinstance(args, (list, tuple)) or not args or args[0] != "git"):
            raise AssertionError("forbidden parent process dispatch")
        fields = tuple(map(str, args))
        index = 1
        while index < len(fields):
            if fields[index] == "--no-replace-objects":
                index += 1
            elif fields[index] == "-c":
                index += 2
            else:
                break
        command = fields[index:index+1]
        if (not command or command[0] not in allowed
                and not (command == ("config",) and fields[index+1:] in config_probes)):
            raise AssertionError(f"forbidden parent process dispatch: {fields}")
        return fields

    def guarded_run(args, *positional, **kwargs):
        validate(args, positional, kwargs)
        return real_run(args, **kwargs)

    def guarded_popen(args, *positional, **kwargs):
        fields = validate(args, positional, kwargs)
        calls.append(fields)
        if hook is not None:
            hook(fields)
        return real_popen(args, **kwargs)

    def refuse_os(*args, **kwargs):
        raise AssertionError("forbidden parent process dispatch through os")

    with ExitStack() as patches:
        patches.enter_context(mock.patch.object(subprocess, "run", new=guarded_run))
        patches.enter_context(mock.patch.object(subprocess, "Popen", new=guarded_popen))
        for name in os_process_entries():
            patches.enter_context(mock.patch.object(os, name, new=refuse_os))
        yield calls


class LocalTagEntry(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory(prefix="cys-binary-release-test-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.state = self.root / "state"
        self.state.mkdir(mode=0o700)
        self.approval = self.root / "approval.json"
        self.snapshot_file = self.root / "main.json"
        self.baseline = not SCRIPT.is_file()
        self.entry = get_entry() if not self.baseline else None
        env = {
            "HOME": tmp.name, "PATH": os.defpath,
            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": str(self.root / "empty-config"),
            "GIT_ALLOW_PROTOCOL": "", "GIT_PROTOCOL_FROM_USER": "0",
            "GIT_AUTHOR_NAME": "Release fixture", "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
            "GIT_COMMITTER_NAME": "Release fixture", "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
        }
        isolated = mock.patch.dict(os.environ, env, clear=True)
        isolated.start()
        self.addCleanup(isolated.stop)
        cwd = Path.cwd()
        os.chdir(self.repo)
        self.addCleanup(os.chdir, cwd)
        self.git("init", "--quiet", "--template=")
        for name in WATCHED:
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(f"# candidate {name}\n")
        self.candidate = self.commit("candidate")
        self.entries = [{"path": name, "mode": "100644", "type": "blob",
                         "sha": self.git("rev-parse", f"{self.candidate}:{name}")} for name in WATCHED]
        self.dirty_file = self.repo / ".github/workflows/release.yml"
        self.dirty_file.write_text("# later HEAD\n")
        self.head = self.commit("later HEAD")
        self.dirty_file.write_text("# dirty unstaged copy\n")
        self.record()

    def git(self, *args):
        return subprocess.check_output(["git", *args], text=True, cwd=self.repo, timeout=5).strip()

    def commit(self, msg):
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", msg)
        return self.git("rev-parse", "HEAD")

    def record(self, *, drifted=False, moved=False, candidate=None):
        def main(commit="a"*40):
            return {"name": "main", "commit": {"sha": commit, "commit": {"tree": {"sha": TREE}}}}
        entries = [dict(row) for row in self.entries]
        if drifted:
            entries[0]["sha"] = "c" * 40
        payload = [[BRANCH_URL, 200, main()],
                   [TREE_URL, 200, {"sha": TREE, "truncated": False, "tree": entries}],
                   [BRANCH_URL, 200, main("d"*40 if moved else "a"*40)]]
        self.snapshot_file.write_text(json.dumps(payload))
        record = {"candidate": candidate or self.candidate, "repository": REPO, "tag": TAG,
                  "main_evidence_sha256": digest(self.snapshot_file.read_bytes())}
        self.approval.write_text(json.dumps(record))
        self.pin = digest(self.approval.read_bytes())

    def args(self, *, candidate=None, repo=REPO, tag=TAG, extra=()):
        return ["tag", "--candidate", candidate or self.candidate, "--repo", repo, "--tag", tag,
                "--state-dir", str(self.state), "--approval", str(self.approval),
                "--approval-sha256", self.pin, "--main-evidence", str(self.snapshot_file), *extra]

    def invoke(self, *, hook=None, args=None, **kwargs):
        argv = args if args is not None else self.args(**kwargs)
        if self.baseline:
            # RED runs the older unbound local tag recipe in a disposable repository.
            # Its exact ref effect, rather than absence of a new CLI, decides the assertions.
            p = subprocess.run(["git", "tag", "-a", TAG, "-m", "legacy release recipe"],
                               capture_output=True, text=True, timeout=10)
            return p.returncode, {"legacy_ref": self.git("tag", "--list")}
        out = io.StringIO()
        with parent_process_tripwire(hook), redirect_stdout(out):
            rc = self.entry.main(argv)
        return rc, json.loads(out.getvalue())

    def refs(self):
        return self.git("for-each-ref", "--format=%(refname) %(objectname)", "refs/tags")

    def asserted_refusal(self, **kwargs):
        rc, result = self.invoke(**kwargs)
        observed = self.refs()
        if self.baseline and observed:
            self.git("tag", "-d", TAG)
        self.assertEqual(observed, "", "the local recipe published a tag despite the refusal case")
        self.assertNotEqual(rc, 0, result)

    def test_1_pins_commit_even_with_a_different_head_and_dirty_worktree(self):
        rc, result = self.invoke()
        self.assertEqual(rc, 0, result)
        self.assertEqual(self.git("rev-parse", REF + "^{}"), self.candidate)
        self.assertEqual(self.git("cat-file", "-t", REF), "tag")
        self.assertEqual(result["tag_object"], self.git("rev-parse", REF))
        self.assertEqual(self.git("rev-parse", "HEAD"), self.head)
        self.assertEqual(self.dirty_file.read_text(), "# dirty unstaged copy\n")

    def test_2_refuses_unapproved_identity_before_writing_ref(self):
        for values in ({"candidate": "HEAD"}, {"candidate": self.candidate[:12]},
                       {"candidate": self.head}, {"repo": "different/repository"}, {"tag": "pack-v9.0.0"}):
            with self.subTest(values=values):
                self.asserted_refusal(**values)
        self.git("tag", "-a", "fixture-object", "-m", "fixture", self.candidate)
        annotated = self.git("rev-parse", "refs/tags/fixture-object")
        self.git("tag", "-d", "fixture-object")
        for obj in (annotated, self.git("rev-parse", self.candidate + "^{tree}")):
            with self.subTest(non_commit=obj):
                self.record(candidate=obj)
                self.asserted_refusal(candidate=obj)

    def test_3_actual_pre_tag_controls_refuse(self):
        for case in ("drifted", "moved", "missing"):
            with self.subTest(case=case):
                self.record(drifted=case == "drifted", moved=case == "moved")
                if case == "missing":
                    self.git("config", "remote.origin.promisor", "true")
                    self.git("config", "remote.origin.url", "https://example.invalid/repo")
                    sha = self.entries[0]["sha"]
                    blob = self.repo / ".git/objects" / sha[:2] / sha[2:]
                    copy = blob.read_bytes()
                    blob.unlink()
                    try:
                        self.asserted_refusal()
                        self.assertFalse(blob.exists())
                    finally:
                        blob.write_bytes(copy)
                else:
                    self.asserted_refusal()
                self.assertEqual(list((self.repo / ".git/objects/pack").iterdir()), [])
        self.record()
        self.snapshot_file.write_text("[]")
        self.asserted_refusal()

    def test_4_foreign_local_tags_refuse_and_sealed_retry_is_read_only(self):
        for tag_args in [(TAG, self.head), ("-a", TAG, "-m", "foreign", self.head)]:
            with self.subTest(args=tag_args):
                self.git("tag", *tag_args)
                old = self.refs()
                self.assertNotEqual(self.invoke()[0], 0)
                self.assertEqual(self.refs(), old)
                self.git("tag", "-d", TAG)
        rc, first = self.invoke()
        self.assertEqual(rc, 0, first)
        before = self.refs()
        rc, again = self.invoke()
        self.assertEqual((rc, again.get("status")), (0, "already-complete"))
        self.assertEqual(again["tag_object"], first["tag_object"])
        self.assertEqual(self.refs(), before)

    def test_5_shared_name_collision_and_parallel_attempts(self):
        if self.baseline:
            self.invoke()
            self.assertFalse(self.refs(), "legacy publish offered no compare-and-create boundary")
        competed = []

        def compete(fields):
            if "update-ref" in fields and REF in fields and not competed:
                competed.append(True)
                self.git("update-ref", REF, self.head)

        rc, _ = self.invoke(hook=compete)
        self.assertNotEqual(rc, 0)
        self.assertEqual(competed, [True])
        self.assertEqual(self.git("rev-parse", REF), self.head)
        self.git("tag", "-d", TAG)
        concurrent_state = self.root / "parallel"
        concurrent_state.mkdir(mode=0o700)
        args = self.args()
        args[args.index("--state-dir") + 1] = str(concurrent_state)
        cmds = [sys.executable, "-B", str(SCRIPT), *args]
        with ThreadPoolExecutor(max_workers=2) as pool:
            jobs = [pool.submit(subprocess.run, cmds, capture_output=True, text=True, timeout=15) for _ in range(2)]
            results = [json.loads(job.result().stdout) for job in jobs]
        self.assertEqual(sum(r["status"] == "created" for r in results), 1, results)
        self.assertEqual(len(self.refs().splitlines()), 1)
        self.assertEqual(self.git("rev-parse", REF + "^{}"), self.candidate)

    def test_6_pending_and_published_recover_after_interruption(self):
        if self.baseline:
            self.invoke()
            self.assertFalse(self.refs(), "the old tag recipe has no durable intent before mutation")
        real_write = self.entry._write_state

        def fail_pending(state, fd, name):
            real_write(state, fd, name)
            if state["phase"] == "pending":
                raise OSError("simulated interruption after intent")

        with mock.patch.object(self.entry, "_write_state", side_effect=fail_pending):
            self.assertNotEqual(self.invoke()[0], 0)
        self.assertEqual(self.refs(), "")

        def fail_seal(state, fd, name):
            if state["phase"] == "complete":
                raise OSError("simulated interruption before seal")
            real_write(state, fd, name)

        with mock.patch.object(self.entry, "_write_state", side_effect=fail_seal):
            self.assertNotEqual(self.invoke()[0], 0)
        old = self.refs()
        self.assertTrue(old, "publish actually happened before the simulated crash")
        rc, recovered = self.invoke()
        self.assertEqual((rc, recovered["status"]), (0, "recovered"), recovered)
        self.assertEqual(self.refs(), old)

    def test_7_refuses_substituted_receipt_and_stale_sealed_ref(self):
        rc, _ = self.invoke()
        self.assertEqual(rc, 0)
        files = list(self.state.glob("*.json"))
        self.assertEqual(len(files), 1, "local tag must be tied to one durable receipt")
        path = files[0]
        content = path.read_bytes()
        for field, invalid in (("tag_object", self.head), ("repository", "other/repo"),
                               ("candidate", self.head), ("target_ref", "refs/tags/other")):
            with self.subTest(field=field):
                bad = dict(json.loads(content), **{field: invalid})
                path.write_text(json.dumps(bad))
                before = self.refs()
                self.assertNotEqual(self.invoke()[0], 0)
                self.assertEqual(self.refs(), before)
        path.write_bytes(content)
        self.git("tag", "-d", TAG)
        self.assertNotEqual(self.invoke()[0], 0)
        self.assertEqual(self.refs(), "")

    def test_8_no_transfer_draft_or_credential_route(self):
        for verb in ("push", "draft"):
            if self.baseline:
                rc, _ = self.invoke(extra=("--" + verb + "-approved",))
            else:
                rc, _ = self.invoke(args=[verb, "--activation", str(self.approval)])
            self.assertNotEqual(rc, 0)
            self.assertEqual(self.refs(), "")
        if not self.baseline:
            self.assertNotEqual(self.invoke(extra=("--push-approved",))[0], 0)
            self.assertEqual(self.refs(), "")

    def assert_local_classification(self, status):
        returned = []
        local_tag = self.entry.local_tag

        def capture(args):
            result = local_tag(args)
            returned.append(result)
            return result

        with mock.patch.object(self.entry, "local_tag", side_effect=capture):
            rc, emitted = self.invoke()
        self.assertEqual(rc, 0, emitted)
        self.assertEqual(returned, [emitted])
        self.assertEqual(emitted["status"], status)
        self.assertEqual(emitted["tag_object"], self.git("rev-parse", REF))
        self.assertEqual(emitted.get("mode"), "local-captured-pre-tag")
        self.assertIs(emitted.get("production_ready"), False)

    def test_created_and_already_complete_results_classify_local_capture(self):
        for status in ("created", "already-complete"):
            with self.subTest(status=status):
                self.assert_local_classification(status)
            receipt, = self.state.glob("*.json")
            if status == "created":
                prior = receipt.read_bytes()
                self.assertNotIn("mode", json.loads(prior))
            else:
                self.assertEqual(receipt.read_bytes(), prior)

    def test_recovered_result_classifies_an_old_pending_receipt(self):
        write = self.entry._write_state

        def interrupt_seal(record, fd, name):
            if record["phase"] == "complete":
                raise OSError("fixture interrupted before seal")
            write(record, fd, name)

        with mock.patch.object(self.entry, "_write_state", side_effect=interrupt_seal):
            self.assertNotEqual(self.invoke()[0], 0)
        receipt, = self.state.glob("*.json")
        pending = json.loads(receipt.read_bytes())
        self.assertEqual(pending["phase"], "pending")
        self.assertNotIn("mode", pending)
        self.assertEqual(self.git("rev-parse", REF), pending["tag_object"])
        self.assert_local_classification("recovered")

    def test_git_wrapper_overrides_repository_signing_and_credential_helper(self):
        self.git("config", "tag.gpgSign", "true")
        self.git("config", "credential.helper", "!/bin/false")
        with parent_process_tripwire() as dispatches:
            signing = self.entry.git("config", "--get", "tag.gpgSign").strip()
            helper = self.entry.git("config", "--get", "credential.helper").strip()
        self.assertEqual(len(dispatches), 2)
        for observed, key, wanted in ((signing, "tag.gpgSign=false", "false"),
                                      (helper, "credential.helper=", "")):
            with self.subTest(key=key):
                self.assertTrue(all(key in args for args in dispatches), dispatches)
                self.assertEqual(observed, wanted)

    def test_tripwire_refuses_parent_process_launch_forms_before_dispatch(self):
        backend = mock.Mock(side_effect=AssertionError("tripwire missed the actual dispatch boundary"))
        with ExitStack() as inert:
            inert.enter_context(mock.patch.object(subprocess, "Popen", backend))
            for name in os_process_entries():
                inert.enter_context(mock.patch.object(os, name, backend))
            with parent_process_tripwire() as dispatched:
                for launch in (subprocess.run, subprocess.Popen):
                    for argv, options in (
                        (["gh", "api", "/fixture"], {}),
                        (["git", "-c", "fixture.option=yes", "push", "fixture"], {}),
                        (["git", "credential", "fill"], {}),
                        ("gh api /fixture", {"shell": True}),
                    ):
                        with self.subTest(launch=launch.__name__, argv=argv):
                            with self.assertRaisesRegex(AssertionError, "forbidden parent process dispatch"):
                                launch(argv, **options)
                for name in os_process_entries():
                    with self.subTest(os_entry=name):
                        with self.assertRaisesRegex(AssertionError, "forbidden parent process dispatch"):
                            getattr(os, name)("fixture-command")
                self.assertEqual(dispatched, [])
        backend.assert_not_called()

    def test_tripwire_counts_real_local_run_to_popen_once(self):
        command = ["git", "rev-parse", "HEAD"]
        with parent_process_tripwire() as dispatched:
            result = subprocess.run(command, text=True, capture_output=True, check=True, timeout=5)
            self.assertEqual(result.stdout.strip(), self.head)
            self.assertEqual(dispatched, [tuple(command)])
            with subprocess.Popen(command, text=True, stdout=subprocess.PIPE) as child:
                output, _ = child.communicate(timeout=5)
            self.assertEqual(child.returncode, 0)
            self.assertEqual(output.strip(), self.head)
            self.assertEqual(dispatched, [tuple(command), tuple(command)])


if __name__ == "__main__":
    unittest.main(verbosity=2)
