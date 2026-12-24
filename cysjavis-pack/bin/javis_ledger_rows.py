#!/usr/bin/env python3
"""Count selected JSONL rows in supplied file generations and bounded byte extents."""

import argparse
from collections import Counter, defaultdict
import json
import os
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import (EvidenceError, HeldDirectory, MAX_INPUT, digest, identity,
                             observe_error, parse_json, report, stamp)


def parse_selectors(values):
    selectors = {}
    for label, *conditions in values:
        if not label or label in selectors or not conditions:
            raise EvidenceError("each named selector must be unique and have conditions")
        parsed = []
        for condition in conditions:
            key, sep, expected = condition.partition("=")
            if not sep or not re.fullmatch(r"[A-Za-z0-9_.-]{1,160}", key) or "" in key.split("."):
                raise EvidenceError("selectors use literal dotted-key=value conditions")
            parsed.append((key.split("."), expected))
        selectors[label] = parsed
    return selectors


def match_field(row, key, value):
    for name in key:
        if isinstance(row, list):
            return None
        if not isinstance(row, dict) or name not in row:
            return False
        row = row[name]
    if isinstance(row, (list, dict)):
        return None
    return value == (row if isinstance(row, str) else json.dumps(row))


def read_extent(path, start, stop):
    with HeldDirectory(path.parent) as root, root.open_file(path.name) as fd:
        before = os.fstat(fd)
        if stop > before.st_size:
            raise EvidenceError("requested extent is missing")
        prefix = os.pread(fd, 1, start - 1) if start else b"\n"
        raw = os.pread(fd, stop - start, start)
        if len(raw) != stop - start or stamp(before) != stamp(os.fstat(fd)):
            raise EvidenceError("changed extent during read")
        root.check_named()
        with root.open_file(path.name) as named:
            if stamp(before) != stamp(os.fstat(named)):
                raise EvidenceError("requested file no longer identifies the extent")
        return before, prefix, raw


def complete_lines(raw, prefix):
    if not raw:
        return [], 0
    lines = raw.split(b"\n")
    partial = int(bool(lines.pop()))
    if prefix != b"\n" and lines:
        lines.pop(0)
        partial += 1
    return lines, partial


def count_rows(lines, selectors):
    counts = Counter()
    outcomes = Counter()
    for line in lines:
        try:
            row = parse_json(line)
            if not isinstance(row, dict):
                raise ValueError("expected JSON object")
        except (ValueError, RecursionError):
            outcomes["malformed"] += 1
            continue
        hits = 0
        for label, conditions in selectors.items():
            verdicts = [match_field(row, key, value) for key, value in conditions]
            if any(result is None for result in verdicts):
                outcomes["ambiguous"] += 1
            elif all(verdicts):
                counts[label] += 1
                hits += 1
        outcomes["selector_overlap"] += hits > 1
    return counts, outcomes


def census(args):
    selectors = parse_selectors(args.select)
    if len(args.extent) > 128:
        raise EvidenceError("too many requested extents")
    counts_by_generation, outcomes_by_generation = defaultdict(Counter), defaultdict(Counter)
    ranges, generations, sources = defaultdict(list), {}, []
    names, incomplete, inconsistent = {}, [], set()
    overlaps = 0
    for filename, generation, start_text, stop_text in args.extent:
        path = Path(filename).absolute()
        try:
            start, stop = int(start_text), int(stop_text)
            if not generation or not 0 <= start <= stop <= 2**63 - 1 or stop - start > MAX_INPUT:
                raise EvidenceError("invalid bounded source extent")
            observed, prefix, raw = read_extent(path, start, stop)
        except (OSError, ValueError) as error:
            incomplete.append({"generation": generation, "start": start_text, "end": stop_text,
                               "reason": str(error)})
            continue

        key, revision = identity(observed), stamp(observed)
        first_revision = generations.setdefault(generation, revision)
        first_name = names.setdefault(key, generation)
        source = {"generation": generation, "start": start, "end": stop,
                  "file_identity": key, "file_bytes": observed.st_size, "sha256": digest(raw),
                  "mtime_ns": observed.st_mtime_ns, "ctime_ns": observed.st_ctime_ns,
                  "starts_at_boundary": prefix == b"\n",
                  "ends_at_boundary": raw.endswith(b"\n") or (not raw and prefix == b"\n")}
        sources.append(source)
        if first_revision != revision or first_name != generation:
            inconsistent.update((generation, first_name))
            source["extent_outcome"] = "REVISION_CONFLICT"
            continue
        if any(start < high and low < stop for low, high in ranges[(key, revision)]):
            overlaps += 1
            source["extent_outcome"] = "OVERLAPPING"
            continue
        ranges[(key, revision)].append((start, stop))
        lines, partial_rows = complete_lines(raw, prefix)
        observed_counts, outcomes = count_rows(lines, selectors)
        counts_by_generation[generation].update(observed_counts)
        outcomes_by_generation[generation].update(outcomes)
        outcomes_by_generation[generation].update(seen=len(lines) + partial_rows, partial=partial_rows)
        source["extent_outcome"] = "OBSERVED"
        source["rows_seen"] = len(lines) + partial_rows
        source["partial_rows"] = partial_rows
        source["malformed_rows"] = outcomes["malformed"]

    counts, outcomes = Counter(dict.fromkeys(selectors, 0)), Counter()
    for generation in counts_by_generation.keys() - inconsistent:
        counts.update(counts_by_generation[generation])
        outcomes.update(outcomes_by_generation[generation])
    partial = bool(incomplete or inconsistent or overlaps or outcomes["malformed"]
                   or outcomes["partial"] or outcomes["ambiguous"])
    report("PARTIAL" if partial else "SUPPLIED_EXTENTS", whole_lane=False, rows_seen=outcomes["seen"],
           malformed_rows=outcomes["malformed"], partial_rows=outcomes["partial"],
           missing_extents=len(incomplete), incomplete=incomplete, overlapping_extents=overlaps,
           inconsistent_generations=sorted(inconsistent), selector_overlap_rows=outcomes["selector_overlap"],
           ambiguous_selectors=outcomes["ambiguous"], matches=counts, sources=sources)
    return 2 if partial else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--extent", action="append", nargs=4, required=True,
                        metavar=("FILE", "GENERATION", "START", "END"))
    parser.add_argument("--select", action="append", nargs="+", required=True)
    args = parser.parse_args()
    try:
        return census(args)
    except (OSError, ValueError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
