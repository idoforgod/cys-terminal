#!/usr/bin/env python3
"""Find marker rows in one supplied transcript extent and observe separately pinned attribution."""

import argparse
import os
import re
import sys

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import EvidenceError, digest, identity, number, observe_error, parse_json, read_file, report


def attribution(args, observed, source_sha):
    if args.registration is None and args.registration_sha256 is None:
        return "UNATTRIBUTED", None, None
    if not args.registration or not re.fullmatch(r"[0-9a-f]{64}", args.registration_sha256 or ""):
        raise EvidenceError("registration requires an independently supplied SHA-256 pin")
    data, _ = read_file(args.registration)
    if digest(data) != args.registration_sha256:
        raise EvidenceError("registration does not match the supplied trust pin")
    entries = parse_json(data)
    if not isinstance(entries, list):
        raise EvidenceError("expected registration records")
    bound = set()
    conflicts = False
    for entry in entries:
        if not isinstance(entry, dict):
            raise EvidenceError("invalid registration entry")
        recorded = entry.get("identity")
        if recorded != list(identity(observed)):
            continue
        session = entry.get("session")
        generation = entry.get("generation")
        if (entry.get("sha256") != source_sha or not isinstance(session, str)
                or not session.strip() or not number(generation, 0, 2**64 - 1)):
            conflicts = True
        else:
            bound.add((session, generation))
    if conflicts or len(bound) > 1:
        return "CONFLICT", None, None
    if not bound:
        return "UNATTRIBUTED", None, None
    session, generation = next(iter(bound))
    return "CALLER_PINNED_REGISTRATION", session, generation


def find(args):
    marker = args.marker.encode("utf-8")
    if not marker or len(marker) > 4096 or b"\n" in marker:
        raise EvidenceError("expected one bounded nonempty literal marker")
    data, observed = read_file(args.source)
    source_sha = digest(data)
    attrs, session, generation = attribution(args, observed, source_sha)
    rows = data.split(b"\n")
    incomplete = int(bool(rows.pop()))
    hits, malformed_rows = [], 0
    for index, row in enumerate(rows, 1):
        try:
            record = parse_json(row)
            if not isinstance(record, dict):
                raise ValueError("expected transcript object")
            if marker in row:
                hits.append(index)
        except (ValueError, RecursionError):
            malformed_rows += 1
    incomplete_result = bool(incomplete or malformed_rows or attrs == "CONFLICT")
    report("PARTIAL" if incomplete_result else "OBSERVED", attribution=attrs, session=session,
           generation=generation, source_sha256=source_sha, source_identity=list(identity(observed)),
           rows_seen=len(rows) + incomplete, complete_rows=len(rows),
           malformed_rows=malformed_rows, incomplete_rows=incomplete, matches=hits)
    return 2 if incomplete_result else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True)
    parser.add_argument("--marker", required=True)
    parser.add_argument("--registration")
    parser.add_argument("--registration-sha256")
    args = parser.parse_args()
    try:
        return find(args)
    except (OSError, ValueError, RecursionError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
