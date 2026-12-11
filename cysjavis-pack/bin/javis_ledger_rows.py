#!/usr/bin/env python3
"""Count selected JSONL rows in supplied file generations and bounded byte extents."""

import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import re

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


def census(args):
    selectors = parse_selectors(args.select)
    if len(args.extent) > 128:
        raise EvidenceError("too many requested extents")
    counts = dict.fromkeys(selectors, 0)
    rows_seen, bad_rows, partial_rows, selector_overlap, ambiguous = 0, 0, 0, 0, 0
    ranges, generations, sources = defaultdict(list), {}, []
    names, incomplete = {}, []
    overlaps = 0
    for filename, generation, start_text, stop_text in args.extent:
        path = Path(filename).absolute()
        try:
            start, stop = int(start_text), int(stop_text)
            if not generation or not 0 <= start <= stop <= 2**63 - 1 or stop - start > MAX_INPUT:
                raise EvidenceError("invalid bounded source extent")
            observed, prefix, raw = read_extent(path, start, stop)
            key = identity(observed)
            if generations.get(generation, key) != key or names.get(key, generation) != generation:
                raise EvidenceError("conflicting generation/file binding")
        except (OSError, ValueError) as error:
            incomplete.append({"generation": generation, "reason": str(error)})
            continue
        if any(start < high and low < stop for low, high in ranges[key]):
            overlaps += 1
            continue
        ranges[key].append((start, stop))
        generations[generation], names[key] = key, generation
        sources.append({"generation": generation, "start": start, "end": stop,
                        "file_identity": key, "file_bytes": observed.st_size, "sha256": digest(raw)})
        lines, partial = complete_lines(raw, prefix)
        rows_seen += len(lines) + partial
        partial_rows += partial
        for line in lines:
            try:
                row = parse_json(line)
                if not isinstance(row, dict):
                    raise ValueError("expected JSON object")
            except (ValueError, RecursionError):
                bad_rows += 1
                continue
            hits = 0
            for label, conditions in selectors.items():
                verdicts = [match_field(row, key, value) for key, value in conditions]
                if any(result is None for result in verdicts):
                    ambiguous += 1
                elif all(verdicts):
                    counts[label] += 1
                    hits += 1
            selector_overlap += hits > 1
    partial = bool(incomplete or bad_rows or partial_rows or overlaps or ambiguous)
    report("PARTIAL" if partial else "SUPPLIED_EXTENTS", whole_lane=False, rows_seen=rows_seen,
           malformed_rows=bad_rows, partial_rows=partial_rows, missing_extents=len(incomplete),
           incomplete=incomplete, overlapping_extents=overlaps, selector_overlap_rows=selector_overlap,
           ambiguous_selectors=ambiguous, matches=counts, sources=sources)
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
