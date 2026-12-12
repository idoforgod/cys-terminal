#!/usr/bin/env python3
"""Local checked binary tag entry. No hosted transports or draft operations."""
import argparse
from contextlib import ExitStack, redirect_stdout
import fcntl
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
from types import SimpleNamespace
import uuid

SHA = re.compile(r"[0-9a-f]{40}")
SHA256 = re.compile(r"[0-9a-f]{64}")
VERSION_TAG = re.compile(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)")
REPOSITORY = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9][A-Za-z0-9_.-]*")
ZERO_SHA = "0" * 40
INPUT_LIMIT = 8 * 1024 * 1024


def digest(raw):
    return sha256(raw).hexdigest()


def unique_object(pairs):
    fields = {}
    for key, value in pairs:
        if key in fields:
            raise ValueError(f"duplicate JSON field: {key}")
        fields[key] = value
    return fields


def read_limited(file):
    raw = file.read(INPUT_LIMIT + 1)
    if len(raw) > INPUT_LIMIT:
        raise ValueError("local record exceeds the size limit")
    return raw


def read_json(raw):
    return json.loads(raw, object_pairs_hook=unique_object)


def git_environment():
    env = {key: value for key, value in os.environ.items()
           if not key.startswith("GIT_") or key in (
               "GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="",
               GIT_PROTOCOL_FROM_USER="0", GIT_NO_LAZY_FETCH="1")
    return env


def git(*args, data=None):
    result = subprocess.run(
        ["git", "--no-replace-objects", "-c", f"core.hooksPath={os.devnull}",
         "-c", "tag.gpgSign=false", "-c", "credential.helper=",
         "-c", "core.fsmonitor=false", "-c", "core.fsync=loose-object,reference",
         "-c", "core.fsyncMethod=fsync", *args], env=git_environment(), input=data,
        capture_output=True, text=True, encoding="utf-8", timeout=15,
    )
    if result.returncode:
        raise ValueError(f"Git {args[0]} failed (exit {result.returncode})")
    return result.stdout


def current_tag(ref):
    rows = git("for-each-ref", "--format=%(refname) %(objectname)", ref).splitlines()
    return next((row.split()[1] for row in rows if row.split()[0] == ref), None)


def approval_subject(args):
    if (not SHA.fullmatch(args.candidate) or not REPOSITORY.fullmatch(args.repo)
            or not VERSION_TAG.fullmatch(args.tag) or not SHA256.fullmatch(args.approval_sha256)):
        raise ValueError("expected a full candidate commit, canonical repository and binary version tag")
    with args.approval.open("rb") as handle:
        raw = read_limited(handle)
    if digest(raw) != args.approval_sha256:
        raise ValueError("approved record digest did not match")
    approval = read_json(raw)
    requested = {"candidate": args.candidate, "repository": args.repo, "tag": args.tag}
    if (not isinstance(approval, dict) or set(approval) != set(requested) | {"main_evidence_sha256"}
            or any(approval.get(key) != value for key, value in requested.items())):
        raise ValueError("approved local tag subject did not match")
    evidence_sha = approval["main_evidence_sha256"]
    with args.main_evidence.open("rb") as handle:
        evidence = read_limited(handle)
    if not isinstance(evidence_sha, str) or digest(evidence) != evidence_sha:
        raise ValueError("approved main evidence digest did not match")
    subject = dict(approval, approval_sha256=args.approval_sha256, target_ref="refs/tags/" + args.tag)
    return subject, evidence


def pre_tag(subject, evidence):
    """Replay only the approved captured main observations through the existing gate."""
    path = Path(__file__).with_name("copy-drift-check.py")
    spec = importlib.util.spec_from_file_location("cys_local_copy_drift", path)
    checker = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(checker)
    snapshots = read_json(evidence)
    if not isinstance(snapshots, list) or len(snapshots) != 3:
        raise ValueError("expected exactly three ordered main observations")
    pending = iter(snapshots)

    def offline_api(url):
        row = next(pending, None)
        if (not isinstance(row, list) or len(row) != 3 or row[0] != url or type(row[1]) is not int):
            raise ValueError("main evidence request did not match the gate lookup")
        return row[1], row[2], "approved local capture"

    def local_git(command, **kwargs):
        return subprocess.run(command, **dict(kwargs, env=git_environment()))

    checker.api_get = offline_api
    checker.subprocess = SimpleNamespace(run=local_git, SubprocessError=subprocess.SubprocessError)
    with redirect_stdout(sys.stderr):
        result = checker.pre_tag(subject["repository"], subject["candidate"])
    if result["exit"] or next(pending, None) is not None:
        raise ValueError("the captured inputs did not pass the exact pre-tag check")
    return result


def _read_state(fd, name):
    try:
        receipt_fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
    except FileNotFoundError:
        return None
    with os.fdopen(receipt_fd, "rb") as handle:
        if not stat.S_ISREG(os.fstat(handle.fileno()).st_mode):
            raise ValueError("invalid tag receipt file")
        record = read_json(read_limited(handle))
        if not isinstance(record, dict):
            raise ValueError("invalid tag receipt")
        return record


def _write_state(state, fd, name):
    temp = f".intent-{uuid.uuid4().hex}"
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
    out = os.open(temp, flags, 0o600, dir_fd=fd)
    try:
        with os.fdopen(out, "w", encoding="utf-8") as handle:
            json.dump(state, handle, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp, name, src_dir_fd=fd, dst_dir_fd=fd)
        os.fsync(fd)
    except BaseException:
        # Only this invocation's newly created private temporary name is eligible.
        try:
            os.unlink(temp, dir_fd=fd)
        except FileNotFoundError:
            pass
        raise


def tag_headers(subject):
    return [f"object {subject['candidate']}", "type commit", f"tag {subject['tag']}"]


def tag_message(subject):
    return (f"cys {subject['tag']}\n\n"
            f"Candidate: {subject['candidate']}\n"
            f"Repository: {subject['repository']}\n"
            f"Approval SHA-256: {subject['approval_sha256']}\n")


def check_tag_object(subject, oid):
    if not isinstance(oid, str) or not SHA.fullmatch(oid):
        raise ValueError("invalid annotated tag object in receipt")
    header, separator, message = git("cat-file", "tag", oid).partition("\n\n")
    lines = header.splitlines()
    if (not separator or len(lines) != 4 or lines[:3] != tag_headers(subject)
            or not lines[3].startswith("tagger ") or message != tag_message(subject)):
        raise ValueError("tag object does not match the approved local subject")


def local_tag_result(status, record):
    return dict(record, status=status, mode="local-captured-pre-tag", production_ready=False)


def local_tag(args):
    subject, evidence = approval_subject(args)
    if git("cat-file", "-t", args.candidate).strip() != "commit":
        raise ValueError("the exact candidate must be a present commit")
    ref = subject["target_ref"]
    record_name = digest(f"{subject['repository']}\n{ref}".encode()) + ".json"
    with ExitStack() as held:
        fd = os.open(args.state_dir, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        held.callback(os.close, fd)
        info = os.fstat(fd)
        if info.st_uid != os.geteuid() or info.st_mode & 0o077:
            raise ValueError("expected a private tag state directory owned by this operator")
        flags = os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK
        lock = os.open(record_name + ".lock", flags, 0o600, dir_fd=fd)
        held.callback(os.close, lock)
        if not stat.S_ISREG(os.fstat(lock).st_mode):
            raise ValueError("invalid tag lock file")
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        record = _read_state(fd, record_name)
        current = current_tag(ref)
        if record is not None:
            if (set(record) != set(subject) | {"phase", "tag_object", "pre_tag"}
                    or record.get("phase") not in ("pending", "complete")
                    or any(record.get(key) != value for key, value in subject.items())):
                raise ValueError("the saved local tag receipt belongs to a different subject")
            oid = record.get("tag_object")
            check_tag_object(subject, oid)
            if current == oid:
                if pre_tag(subject, evidence) != record["pre_tag"]:
                    raise ValueError("the saved pre-tag result did not match the approved capture")
                if record["phase"] == "complete":
                    return local_tag_result("already-complete", record)
                status = "recovered"
            elif current is not None or record["phase"] == "complete":
                raise ValueError("the local ref does not match its receipt")
            else:
                result = pre_tag(subject, evidence)
                record = dict(record, pre_tag=result)
                _write_state(record, fd, record_name)
                git("update-ref", ref, oid, ZERO_SHA)
                status = "created"
        else:
            if current is not None:
                raise ValueError("an existing local tag has no matching receipt")
            result = pre_tag(subject, evidence)
            actor = git("var", "GIT_COMMITTER_IDENT").strip()
            body = "\n".join(tag_headers(subject) + ["tagger " + actor, "", tag_message(subject)])
            oid = git("mktag", data=body).strip()
            check_tag_object(subject, oid)
            record = dict(subject, phase="pending", tag_object=oid, pre_tag=result)
            _write_state(record, fd, record_name)
            git("update-ref", ref, oid, ZERO_SHA)
            status = "created"
        if current_tag(ref) != oid or git("rev-parse", ref + "^{}").strip() != args.candidate:
            raise ValueError("local tag read-back did not match the approved object and commit")
        record = dict(record, phase="complete")
        _write_state(record, fd, record_name)
        return local_tag_result(status, record)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("tag",))
    for key in ("candidate", "repo", "tag", "approval-sha256"):
        parser.add_argument("--" + key, required=True)
    for key in ("state-dir", "approval", "main-evidence"):
        parser.add_argument("--" + key, required=True, type=Path)
    try:
        args = parser.parse_args(argv)
    except SystemExit as exc:
        if exc.code:
            print(json.dumps({"status": "refused", "error": "invalid local tag arguments"}))
        return exc.code
    try:
        result = local_tag(args)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print(json.dumps({"status": "refused", "error": str(exc)}))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
