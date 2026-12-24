#!/usr/bin/env python3
"""Check saved writer-run census evidence against locally reviewed workflow files."""
import argparse
import json
from pathlib import Path
import re
import subprocess


WRITERS = ("release.yml", "release-postprocess.yml", "release-publish.yml", "pack-release.yml")
ACTIVE = ("queued", "in_progress", "pending", "requested", "waiting")
OID = re.compile(r"[0-9a-f]{40}")
WORKFLOW_LOCK = re.compile(
    rb"^concurrency:\n  group: release-write-lock\n  queue: max\n"
    rb"  cancel-in-progress: false\n(?=\n|[^ \t]|\Z)", re.M,
)


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def git(repo, *args):
    return subprocess.run(
        ["git", "--no-lazy-fetch", "--no-replace-objects", "-C", str(repo), *args],
        capture_output=True,
        check=True,
    ).stdout


def commit_oid(value):
    return isinstance(value, str) and OID.fullmatch(value) is not None


def workflow_objects(repo, commit, writers, subject):
    if not commit_oid(commit):
        raise ValueError(f"{subject}: expected a full commit SHA")
    try:
        if git(repo, "cat-file", "-t", commit) != b"commit\n":
            raise ValueError(f"{subject}: {commit} is not a commit")
    except subprocess.CalledProcessError:
        raise ValueError(f"{subject}: commit {commit} unavailable in local Git") from None

    objects = {}
    for name in writers:
        path = f".github/workflows/{name}"
        try:
            entry = git(repo, "ls-tree", commit, "--", path)
        except subprocess.CalledProcessError:
            raise ValueError(f"{subject}: cannot read {name} at {commit}") from None
        if not entry.startswith(b"100644 blob "):
            raise ValueError(f"{subject}: regular workflow {name} unavailable at {commit}")
        objects[name] = entry
    return objects


def reviewed_workflows(repo, commit):
    approved = workflow_objects(repo, commit, WRITERS, "reviewed cutover")
    for name, entry in approved.items():
        blob = entry.split()[2].decode("ascii")
        try:
            source = git(repo, "cat-file", "blob", blob)
        except subprocess.CalledProcessError:
            raise ValueError(f"reviewed cutover: workflow bytes unavailable for {name}") from None
        if not WORKFLOW_LOCK.search(source):
            raise ValueError(f"reviewed cutover: {name} lacks release-write-lock")
    return approved


def check_workflows(repo, approved, commit, writers, subject):
    for name, entry in workflow_objects(repo, commit, writers, subject).items():
        if entry != approved[name]:
            raise ValueError(f"{subject}: {name} at {commit} differs from the reviewed cutover workflow")


def check_census(repo, approved, census):
    if not isinstance(census, dict) or set(census) != set(WRITERS):
        raise ValueError("writer census must cover exactly " + ", ".join(WRITERS))

    seen_ids = set()
    for name in WRITERS:
        snapshot = census[name]
        if not isinstance(snapshot, dict):
            raise ValueError(f"{name}: missing run inventory")
        count = snapshot.get("total_count")
        runs = snapshot.get("workflow_runs")
        if type(count) is not int or not isinstance(runs, list) or count != len(runs):
            raise ValueError(f"{name}: incomplete workflow run count")
        for run in runs:
            run_id = run.get("id") if isinstance(run, dict) else None
            if type(run_id) is not int or run_id < 1:
                raise ValueError(f"{name}: invalid run ID")
            if run_id in seen_ids:
                raise ValueError(f"{name}: duplicate run {run_id}")
            seen_ids.add(run_id)
            subject = f"{name} run {run_id}"
            sha, status = run.get("head_sha"), run.get("status")
            if not commit_oid(sha):
                raise ValueError(f"{subject}: invalid head SHA")
            if status == "completed":
                continue
            if status not in ACTIVE:
                raise ValueError(f"{subject}: unrecognized status {status!r}")
            check_workflows(repo, approved, sha, (name,), subject)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--cutover-commit", required=True)
    parser.add_argument("--tag-commit", required=True)
    parser.add_argument("--dispatch-commit", required=True)
    parser.add_argument("census", type=Path)
    args = parser.parse_args()
    try:
        census = json.loads(args.census.read_text(encoding="utf-8"), object_pairs_hook=unique_object)
        approved = reviewed_workflows(args.repo, args.cutover_commit)
        check_workflows(args.repo, approved, args.tag_commit, WRITERS, "tag")
        check_workflows(args.repo, approved, args.dispatch_commit, WRITERS, "dispatch")
        check_census(args.repo, approved, census)
    except (OSError, ValueError) as error:
        parser.exit(2, f"cutover refused: {error}\n")
    print("cutover census accepted for the supplied commit and run evidence")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
