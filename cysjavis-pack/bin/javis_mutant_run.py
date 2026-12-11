#!/usr/bin/env python3
"""Run one pinned assertion with a benign and mutated scratch input, or inspect saved evidence."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

from javis_census_io import (EvidenceError, HeldDirectory, commit_id, digest, git, git_text,
                             identity, observe_error, parse_json, path_parts, python_sandbox, read_file, report)


UNITTEST_RUN = """
import json, runpy, sys, types, unittest
module = types.ModuleType("pinned_case")
module.__dict__.update(runpy.run_path(sys.argv[1]))
subject = sys.argv[2]
suite = unittest.defaultTestLoader.loadTestsFromName(subject, module)
if suite.countTestCases() != 1 or suite._tests[0].__class__.__name__ == "_FailedTest":
    print(json.dumps({"selected": False}))
    raise SystemExit(3)
case = suite._tests[0]
if case.__class__.__name__ + "." + case._testMethodName != subject:
    print(json.dumps({"selected": False}))
    raise SystemExit(3)
result = unittest.TextTestRunner(stream=sys.stderr, verbosity=2).run(suite)
print(json.dumps({"selected": True, "ran": result.testsRun, "failures": result.failures,
                  "errors": result.errors, "skipped": result.skipped}, default=str))
raise SystemExit(0 if result.wasSuccessful() else 1)
"""


def pinned_file(repo, anchor, name):
    parts = path_parts(name)
    if Path(name).is_absolute() or ":" in name or "\\" in name or not parts:
        raise EvidenceError("expected a repository-relative regular source")
    raw, _ = read_file(Path(repo) / name)
    tree_line = git(repo, "ls-tree", "-z", anchor, "--", name).stdout
    if not re.fullmatch(rb"100(?:644|755) blob [0-9a-f]+\t[^\x00]+\x00", tree_line):
        raise EvidenceError("source is not one tracked regular blob")
    metadata, tree_path = tree_line.rstrip(b"\x00").split(b"\t", 1)
    if tree_path != os.fsencode(name):
        raise EvidenceError("tree path did not match source")
    oid = metadata.split()[-1].decode("ascii")
    if git(repo, "cat-file", "blob", oid).stdout != raw:
        raise EvidenceError("source does not match pinned blob")
    return raw


def run_case(directory, args):
    executed = python_sandbox(directory, UNITTEST_RUN, [args.test_file, args.test], args.timeout)
    try:
        outcome = parse_json(executed["stdout"].splitlines()[-1])
        if not isinstance(outcome, dict):
            raise EvidenceError("invalid runner observation")
    except (IndexError, ValueError):
        return executed, {}
    return executed, outcome


def passed(result, details):
    return result["rc"] == 0 and details.get("selected") is True and details.get("ran") == 1 and (
        details.get("failures") == details.get("errors") == details.get("skipped") == []
    )


def classify(result, details, assertion):
    if result["state"] == "TIMEOUT":
        return "TIMEOUT"
    if details.get("selected") is False:
        return "TARGET_ABSENT"
    if passed(result, details):
        return "SURVIVED"
    failures = details.get("failures", [])
    last_line = failures[0][1].strip().splitlines()[-1] if failures else ""
    exact_failure = last_line == "AssertionError: " + assertion
    unittest_message = last_line.startswith("AssertionError: ") and last_line.endswith(" : " + assertion)
    if (result["rc"] == 1 and details.get("selected") is True and details.get("ran") == 1
            and details.get("errors") == details.get("skipped") == [] and len(failures) == 1
            and (exact_failure or unittest_message)):
        return "ASSERTION_OBSERVED"
    return "UNRELATED_FAILURE"


def run(args):
    if not re.fullmatch(r"[A-Za-z_]\w*\.[A-Za-z_]\w*", args.test) or not args.assertion.strip():
        raise EvidenceError("expected a named unittest method and exact assertion message")
    if args.target == args.test_file or not 0 < args.timeout <= 60:
        raise EvidenceError("invalid specimen arguments")
    with HeldDirectory(args.repo) as source:
        head = commit_id(source.path, args.anchor)
        tree = git_text(source.path, "rev-parse", "HEAD^{tree}")
        if git_text(source.path, "rev-parse", "HEAD") != head:
            raise EvidenceError("repository HEAD does not match anchor")
        original = pinned_file(source.path, head, args.target)
        test_body = pinned_file(source.path, head, args.test_file)
        alternate, _ = read_file(args.replace_from)
        if original == alternate:
            raise EvidenceError("replacement bytes are identical")
        with tempfile.TemporaryDirectory(prefix="javis-mutant-") as name:
            directory = Path(name).resolve()
            target = directory / args.target
            test_file = directory / args.test_file
            for path, content in ((target, original), (test_file, test_body)):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)
            target_id, test_id = identity(target.stat()), identity(test_file.stat())
            control, ctl = run_case(directory, args)
            mutated, observed, restored_run, recovered = None, {}, None, {}
            stage = classify(control, ctl, args.assertion)
            if passed(control, ctl):
                if pinned_scratch(target, target_id) != original or pinned_scratch(test_file, test_id) != test_body:
                    raise EvidenceError("control changed specimen inputs")
                target.write_bytes(alternate)
                try:
                    mutated, observed = run_case(directory, args)
                    stage = classify(mutated, observed, args.assertion)
                finally:
                    if (pinned_scratch(target, target_id) != alternate
                            or pinned_scratch(test_file, test_id) != test_body):
                        raise EvidenceError("specimen altered pinned scratch inputs")
                    target.write_bytes(original)
                restored_run, recovered = run_case(directory, args)
            original_restored = (pinned_scratch(target, target_id) == original and
                                 pinned_scratch(test_file, test_id) == test_body)
            restore_verified = original_restored and (
                restored_run is None or passed(restored_run, recovered))
            if stage == "ASSERTION_OBSERVED":
                stage = ("TARGET_FAILURE" if mutated is not None and restore_verified
                         else "RESTORE_UNVERIFIED" if mutated is not None else "BASELINE_FAILED")
            source.check_named()
            if (git_text(source.path, "rev-parse", "HEAD") != head
                    or git_text(source.path, "rev-parse", "HEAD^{tree}") != tree
                    or pinned_file(source.path, head, args.target) != original):
                raise EvidenceError("source anchor or selected file changed")
            report(stage, anchor=head, tree=tree, restore_verified=restore_verified,
                   original_sha256=digest(original), mutant_sha256=digest(alternate),
                   baseline=control, mutant=mutated, restored=restored_run)
            return 0 if stage == "TARGET_FAILURE" else 2


def pinned_scratch(path, expected_identity):
    raw, observed = read_file(path)
    if identity(observed) != expected_identity:
        raise EvidenceError("scratch specimen identity changed")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    execute = actions.add_parser("run")
    for option in ("repo", "anchor", "target", "replace-from", "test-file", "test", "assertion"):
        execute.add_argument("--" + option, required=True)
    execute.add_argument("--timeout", type=float, default=10)
    inspect = actions.add_parser("inspect")
    inspect.add_argument("record")
    args = parser.parse_args()
    try:
        if args.action == "inspect":
            raw, _ = read_file(args.record)
            saved = parse_json(raw)
            report("UNVERIFIED_SAVED_RUN", evidence_sha256=digest(raw),
                   recorded_outcome=saved.get("outcome") if isinstance(saved, dict) else None)
            return 2
        return run(args)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
