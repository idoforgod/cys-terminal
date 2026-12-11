#!/usr/bin/env python3
"""Observe an exact Git comparison and working-copy state without recording acceptance."""

import argparse
from datetime import datetime, timezone
import hashlib
import os
from pathlib import Path
import stat
import subprocess

from javis_census_io import EvidenceError, HeldDirectory, commit_id, digest, git, git_text, observe_error, read_file


DIFF_OPTIONS = ("--no-ext-diff", "--no-textconv", "--no-renames", "--no-relative", "--color=never",
                "--full-index", "--binary", "-U3", "--src-prefix=a/", "--dst-prefix=b/",
                "--diff-algorithm=myers", "--no-indent-heuristic")


def items(records, description):
    for entry in records.split(b"\x00"):
        if entry:
            try:
                metadata, name = entry.split(b"\t", 1)
                fields = metadata.split()
                if len(fields) != 3 or not name:
                    raise ValueError()
                yield fields, name
            except ValueError:
                raise EvidenceError(f"unreadable {description} entry") from None


def classify_checkout(repo, tip):
    index = {}
    for (mode, oid, stage), name in items(git(repo, "ls-files", "--stage", "-z").stdout, "index"):
        if stage != b"0" or name in index:
            return "DIRTY"
        index[name] = (mode, oid)
    tracked = {
        name: (mode, oid) for (mode, kind, oid), name in items(
            git(repo, "ls-tree", "-rz", "--full-tree", tip).stdout, "tree"
        )
    }
    if index != tracked or git(repo, "ls-files", "--others", "--exclude-standard", "-z").stdout:
        return "DIRTY"
    for name, (mode, expected) in tracked.items():
        if mode not in (b"100644", b"100755"):
            return "UNKNOWN_SPECIAL_ENTRY"
        try:
            content, observed = read_file(Path(repo) / os.fsdecode(name))
        except FileNotFoundError:
            return "DIRTY"
        if bool(observed.st_mode & stat.S_IXUSR) != (mode == b"100755"):
            return "DIRTY"
        algorithm = "sha256" if len(expected) == 64 else "sha1"
        actual = hashlib.new(algorithm, b"blob %d\x00" % len(content) + content).hexdigest()
        if actual.encode() != expected:
            return "DIRTY"
    return "OBSERVED_CLEAN"


def main():
    import json

    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("repo", "base", "tip"):
        parser.add_argument("--" + field, required=True)
    args = parser.parse_args()
    try:
        with HeldDirectory(args.repo) as root:
            repo = root.path
            if Path(git_text(repo, "rev-parse", "--show-toplevel")) != repo:
                raise EvidenceError("expected the requested repository checkout root")
            base, tip = commit_id(repo, args.base), commit_id(repo, args.tip)
            tree = git_text(repo, "rev-parse", tip + "^{tree}")
            base_tree = git_text(repo, "rev-parse", base + "^{tree}")
            relation = git(repo, "merge-base", "--is-ancestor", base, tip, allow_missing=True)
            observed = {"base": base, "base_tree": base_tree, "tip": tip, "tree": tree,
                        "observed_at": datetime.now(timezone.utc).isoformat(),
                        "historical_acceptance": "UNPROVEN"}
            if relation.returncode:
                root.check_named()
                print(json.dumps({**observed, "outcome": "UNCONFIRMED", "relation": "NOT_ANCESTOR"}))
                return 2
            head = git_text(repo, "rev-parse", "HEAD")
            difference = git(repo, "diff", *DIFF_OPTIONS, base, tip, "--").stdout
            cleanliness = classify_checkout(repo, tip) if head == tip else "TIP_NOT_CHECKED_OUT"
            root.check_named()
            if git_text(repo, "rev-parse", "HEAD") != head:
                raise EvidenceError("HEAD changed during observation")
            clean = cleanliness == "OBSERVED_CLEAN"
            print(json.dumps({**observed, "outcome": "OBSERVED" if clean else "UNCONFIRMED",
                              "relation": "ANCESTOR", "cleanliness": cleanliness,
                              "cleanliness_scope": "index, tracked bytes and unignored names",
                              "diff_bytes": len(difference), "diff_sha256": digest(difference),
                              "diff_options": DIFF_OPTIONS}, sort_keys=True))
            return 0 if clean else 2
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
