#!/usr/bin/env python3
"""Read observed delivery-ledger evidence for one queue entry."""

import argparse
import math
import os
import re
import sys

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import EvidenceError, digest, number, observe_error, parse_json, read_file, report


def timestamp(value):
    return type(value) in (int, float) and 0 < value < 10**11 and math.isfinite(value)


def inspect(args):
    if (not re.fullmatch(r"[a-zA-Z0-9_-]{1,120}", args.lane)
            or args.ledger.name != f"delivery-{args.lane}.jsonl"
            or not re.fullmatch(r"[0-9a-f]{64}", args.body_sha256)
            or not re.fullmatch(r"[0-9]{1,20}", args.surface)):
        raise EvidenceError("invalid lane file, surface or body binding")
    data, info = read_file(args.ledger)
    complete = data.split(b"\n")
    partial = int(bool(complete.pop()))
    rows_seen = len(complete) + partial
    malformed, conflicts, candidates = 0, 0, 0
    intents, receipts, tombstones = [], [], []
    for line in complete:
        try:
            row = parse_json(line)
            if not isinstance(row, dict):
                raise ValueError("expected JSON object")
        except (ValueError, RecursionError):
            malformed += 1
            continue
        if row.get("queue_entry_id") != args.queue_id:
            continue
        candidates += 1
        origin = row.get("origin")
        declared_lane = row.get("lane", args.lane)
        body_key = "sha256" if origin == "queue" else "body_sha256"
        if (row.get("surface") != args.surface or declared_lane != args.lane
                or type(row.get("v")) is not int or row["v"] != 1
                or not number(row.get("queue_seq"), 0, 2**64 - 1)):
            conflicts += 1
        elif (origin == "queue" and not timestamp(row.get("ts_epoch"))
              or origin == "queue_receipt" and (
                  not timestamp(row.get("recorded_at")) or not timestamp(row.get("delivered_at"))
                  or not timestamp(row.get("ts_epoch"))
                  or row["ts_epoch"] != row["delivered_at"])):
            malformed += 1
        elif (origin == "queue" and row.get(body_key) == args.body_sha256
              and timestamp(row.get("ts_epoch")) and row.get("delivered_at") is None):
            intents.append(row["queue_seq"])
        elif (origin == "queue_receipt" and row.get("kind") == "receipt"
              and row.get(body_key) == args.body_sha256):
            receipts.append((line, row["queue_seq"]))
        elif origin == "queue_tombstone":
            tombstones.append(row["queue_seq"])
        else:
            conflicts += 1
    intent = len(set(intents)) == 1
    distinct_receipts = set(receipts)
    if len(distinct_receipts) > 1:
        conflicts += len(distinct_receipts) - 1
    # Only the producer identity joins records sampled on separate clocks.
    # Keep full settlement rows to reject non-identical receipts for that identity.
    paired = intent and len(distinct_receipts) == 1 and intents[0] == receipts[0][1]
    if partial or malformed or conflicts or (receipts and not paired) or tombstones:
        outcome = "UNKNOWN"
    elif paired:
        outcome = "TRANSPORT_RECORDED"
    elif intent:
        outcome = "QUEUE_INTENT_RECORDED"
    else:
        outcome = "UNKNOWN"
    report(outcome, lane=args.lane, lane_evidence="requested ledger filename",
           source_identity=[info.st_dev, info.st_ino], source_sha256=digest(data),
           queue_id=args.queue_id, surface=args.surface, body_sha256=args.body_sha256,
           rows_seen=rows_seen, candidate_rows=candidates, partial=partial, malformed=malformed,
           conflicts=conflicts, intent_rows=len(intents), transport_rows=len(receipts),
           tombstone_rows=len(tombstones), application="UNPROVEN")
    return 2 if outcome == "UNKNOWN" else 0


def main():
    from pathlib import Path

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ledger", type=Path, required=True)
    for field in ("lane", "queue-id", "surface", "body-sha256"):
        parser.add_argument("--" + field, required=True)
    args = parser.parse_args()
    try:
        return inspect(args)
    except (OSError, ValueError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
