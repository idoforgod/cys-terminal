#!/usr/bin/env python3
"""seat_lines_replay_gen.py [--check] - writes seat_lines_replay_72h.tsv next to this file.

The rows are SYNTHETIC: made from the class keys of src/seat_lines.rs and the counts its tests assert. The order carries
no history. What the tests depend on: 202 rows of five columns (seat, key, rc, missing, expect); per seat the number of
rows that are ledgered / delivered; exactly one "ledger:ruling" row; 15 "own:ruling" rows (a clean cycle result: it is
delivered, because the seat that ordered the job waits for it); and, at the 1-based row numbers PINNED, a line with
no key whose expectation is "up". Deterministic: no clock, no input. UTF-8, LF.
"""
import os
import sys

PINNED = [20, 24, 30, 36, 45, 58, 71, 72, 77, 78, 90, 94, 95, 102, 115, 119, 120, 121, 124, 126, 130, 131, 133, 134,
          135, 136, 138, 139, 140, 141, 144, 148, 149, 176, 177, 178, 180]
# (key, rc, missing, expect)
LEDGER = [("cso.status", "", "", "ledger"), ("schedule.phoenix-snapshot-6h", "0", "0", "ledger")]
CYCLE_OWN = ("cycle.result", "0", "", "own:ruling")
RULED = ("supervisor.no-spawn", "0", "", "ledger:ruling")
DELIVERED = [("alert.context-threshold", "", "", "up"), ("own.wakeup", "", "", "own"), ("approval", "", "", "up"),
             ("queue.expired", "", "", "up"), ("", "", "", "deliver"), ("cycle.result", "1", "", "up"),
             ("own.procedure", "", "", "own"), ("queue.block", "", "", "up"), ("seat.dead", "", "", "up"),
             ("job.audit", "3", "", "up"), ("alert.exhaustion-guard", "", "", "up"), ("guard.disk", "1", "", "up"),
             ("fleet.stop", "", "", "up"), ("schedule.learn-ttl-audit", "1", "", "up"),
             ("schedule.phoenix-drill-weekly", "1", "", "up")]
# seat, first row, last row, ledgered rows from LEDGER, CYCLE_OWN rows, whether the ruled row is here
BLOCKS = [("head", 1, 62, 8, 14, True), ("CEO153", 63, 202, 16, 1, False)]


def render():
    out = ["# seat\tkey\trc\tmissing\texpect - SYNTHETIC rows (seat_lines_replay_gen.py; regenerate, do not edit by hand)"]
    d = 0
    for seat, first, last, n_ledger, n_own, ruled in BLOCKS:
        free = [i for i in range(first, last + 1) if i not in PINNED]
        marked = [LEDGER[k % len(LEDGER)] for k in range(n_ledger)] + [CYCLE_OWN] * n_own + ([RULED] if ruled else [])
        at = {free[(k * len(free)) // len(marked)]: row for k, row in enumerate(marked)}
        assert len(at) == len(marked), "two marked rows on one row number"
        for i in range(first, last + 1):
            if i in PINNED:
                row = ("", "", "", "up")
            elif i in at:
                row = at[i]
            else:
                row = DELIVERED[d % len(DELIVERED)]
                d += 1
            out.append("\t".join((seat,) + row))
    return ("\n".join(out) + "\n").encode("utf-8")


def main():
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "seat_lines_replay_72h.tsv")
    data = render()
    if "--check" in sys.argv[1:]:
        with open(path, "rb") as fh:
            same = fh.read() == data
        print("replay rows match" if same else "replay rows differ")
        return 0 if same else 1
    with open(path, "wb") as fh:
        fh.write(data)
    print("replay rows written")
    return 0


if __name__ == "__main__":
    sys.exit(main())
