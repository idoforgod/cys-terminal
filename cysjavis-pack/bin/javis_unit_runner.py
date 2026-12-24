#!/usr/bin/env python3
"""Run an explicit single Python scratch specimen on macOS or inspect a saved result."""

import argparse
from contextlib import nullcontext
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import (EvidenceError, EvidenceOutput, digest, observe_error, parse_json,
                             python_sandbox, read_file, report)


RUN = "import runpy\nrunpy.run_path('specimen.py', run_name='__main__')\n"


def run(args):
    if not 0 < args.timeout <= 60:
        raise EvidenceError("time limit must be in (0, 60] seconds")
    raw, _ = read_file(args.script)
    target = EvidenceOutput(args.evidence) if args.evidence else nullcontext()
    with target as evidence:
        with tempfile.TemporaryDirectory(prefix="javis-unit-") as temporary:
            scratch = Path(temporary).resolve()
            (scratch / "specimen.py").write_bytes(raw)
            observed = python_sandbox(scratch, RUN, [], args.timeout, writable=True)
        cleanup = observed["cleanup"]
        if cleanup == "REAPED":
            cleanup = "REAPED_NO_FORK_PROFILE" if observed["profile_started"] else "REAPED_PROFILE_UNVERIFIED"
        result = {"outcome": observed.pop("state"), **observed,
                  "script_sha256": digest(raw), "cleanup": cleanup}
        if evidence:
            try:
                result["evidence_sha256"] = evidence.publish(
                    (json.dumps(result, sort_keys=True) + "\n").encode())
            except (OSError, ValueError) as error:
                report("UNCONFIRMED", executed=result["outcome"], rc=result["rc"],
                       cleanup=result["cleanup"], reason=str(error))
                return 2
        print(json.dumps(result, sort_keys=True))
        return 0 if result["outcome"] == "EXITED" and result["rc"] == 0 else 2


def inspect(args):
    raw, _ = read_file(args.evidence)
    record = parse_json(raw)
    if not isinstance(record, dict) or record.get("outcome") not in (
            "EXITED", "TIMEOUT", "ABORTED", "STARTUP_UNVERIFIED"):
        raise EvidenceError("invalid saved run format")
    observed_rc = record.get("rc")
    if (record["outcome"] == "EXITED" and type(observed_rc) is not int
            or record["outcome"] in ("TIMEOUT", "ABORTED") and observed_rc is not None
            or record["outcome"] == "STARTUP_UNVERIFIED" and type(observed_rc) not in (int, type(None))):
        raise EvidenceError("saved rc conflicts with outcome")
    report("SAVED_OBSERVATION", recorded_outcome=record["outcome"], recorded_rc=observed_rc,
           cleanup="UNVERIFIED_SAVED", source_sha256=digest(raw))
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    execute = actions.add_parser("run")
    execute.add_argument("--script", required=True)
    execute.add_argument("--timeout", type=float, default=10)
    execute.add_argument("--evidence")
    saved = actions.add_parser("inspect")
    saved.add_argument("evidence")
    args = parser.parse_args()
    try:
        return run(args) if args.action == "run" else inspect(args)
    except (OSError, ValueError, RecursionError, subprocess.SubprocessError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
