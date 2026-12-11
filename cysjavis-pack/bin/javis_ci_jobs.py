#!/usr/bin/env python3
"""Census explicit saved jobs pages. Each capture states run_id, attempt, page, has_next and total_count."""

import argparse
from collections import defaultdict

from javis_census_io import EvidenceError, digest, number, observe_error, parse_json, read_file, report


FAILURES = {"failure", "timed_out", "action_required", "startup_failure"}


def census(args):
    if not number(args.run_id, 1, 2**64 - 1) or not number(args.through_attempt, 1, 100):
        raise EvidenceError("invalid run or attempt range")
    if len(args.page) > 256:
        raise EvidenceError("too many supplied pages")
    pages = defaultdict(dict)
    bad_pages = []
    duplicates, conflicts, unknown, duplicate_jobs = 0, 0, 0, 0
    jobs, sources = {}, []
    for ordinal, filename in enumerate(args.page, 1):
        try:
            raw, _ = read_file(filename)
            page = parse_json(raw)
            if (not isinstance(page, dict) or page.get("run_id") != args.run_id
                    or not number(page.get("attempt"), 1, args.through_attempt)
                    or not number(page.get("page"), 1, 256) or type(page.get("has_next")) is not bool
                    or not number(page.get("total_count"), 0, 65536)
                    or not isinstance(page.get("jobs"), list)):
                raise EvidenceError("unbound or invalid page capture")
        except (OSError, ValueError, RecursionError) as error:
            bad_pages.append({"input": ordinal, "reason": str(error)})
            continue
        attempt, page_number = page["attempt"], page["page"]
        page_sha = digest(raw)
        sources.append({"input": ordinal, "sha256": page_sha})
        old = pages[attempt].get(page_number)
        if old is not None:
            if old[0] == page_sha:
                duplicates += 1
            else:
                conflicts += 1
            continue
        pages[attempt][page_number] = (page_sha, page["has_next"], page["total_count"])
        for row in page["jobs"]:
            if (not isinstance(row, dict) or row.get("run_attempt") != attempt
                    or row.get("run_id") != args.run_id or not number(row.get("id"), 1, 2**64 - 1)):
                unknown += 1
                continue
            key = (attempt, row["id"])
            if key in jobs:
                duplicate_jobs += 1
                if jobs[key] != row:
                    conflicts += 1
                continue
            jobs[key] = row
    missing = sorted(set(range(1, args.through_attempt + 1)) - pages.keys())
    incomplete = []
    for attempt, record in sorted(pages.items()):
        final = max(record)
        counts = {metadata[2] for metadata in record.values()}
        observed_jobs = sum(key[0] == attempt for key in jobs)
        if (set(record) != set(range(1, final + 1))
                or any(metadata[1] != (n != final) for n, metadata in record.items())
                or counts != {observed_jobs}):
            incomplete.append(attempt)
    failed = [{"attempt": attempt, "id": job_id, "conclusion": job["conclusion"]}
              for (attempt, job_id), job in sorted(jobs.items())
              if isinstance(job.get("conclusion"), str) and job["conclusion"] in FAILURES]
    partial = bool(missing or incomplete or bad_pages or conflicts or unknown or duplicate_jobs)
    report("PARTIAL" if partial else "SUPPLIED_COMPLETE", run_id=args.run_id, through_attempt=args.through_attempt,
           missing_attempts=missing, incomplete_attempts=incomplete, invalid_pages=bad_pages, sources=sources,
           duplicate_pages=duplicates, duplicate_jobs=duplicate_jobs, conflicts=conflicts,
           unknown_attempt_rows=unknown, failed_jobs=failed, jobs_seen=len(jobs),
           completion_scope="captures supplied by caller; no remote observation")
    return 2 if partial else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run-id", type=int, required=True)
    parser.add_argument("--through-attempt", type=int, required=True)
    parser.add_argument("--page", action="append", required=True)
    args = parser.parse_args()
    try:
        return census(args)
    except (OSError, ValueError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())
