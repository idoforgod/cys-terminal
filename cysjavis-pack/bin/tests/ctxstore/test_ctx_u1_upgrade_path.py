#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_u1_upgrade_path.py - TICKET-S1-CONTEXT-TARGETED U1 (codex r2 R2-M1): intake rows taken in by older code keep
their proven file link when the new code closes or refolds the day.

Saved case (codex ~/.cys/state/reviewer-codex/s1-context-check/r2/upgrade_check.py, "old-fixed"): a path-only delivery
"[worker report] <path>" is taken in by the 365866a9 gate during 11-22; the 9585fb20 gate closes the day on 11-23. The
old intake row has no "pre" (C8 added it), so the hash proof refused it: sent_with_file 1 -> 0, typed 0 -> 1, no unit, no
pointer - a false absence; an explicit --date reread kept the older intake duplicate and stayed at 0. The bar: the row is
re-reduced from its raw ledger record (same delivery: the richer row wins, never the older by order) and keeps its link
(1, 0); a row whose raw record is gone cannot be proven, stays unlinked and is counted "not proven", NOT typed. No path is
guessed by recency.
The old row is made here the way the old code wrote it: the current gate takes the row in, then "pre" and "v" (the fields
the old reduction did not write) are taken out of that one intake file of the fixture.
Run: python3 -I -B run_inherited.py test_ctx_u1_upgrade_path
"""
import hashlib
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402
import test_context_gate as G  # noqa: E402

D0, DATE = C.D0, C.DATE


def setup(f, keep_raw=True):
    rnd = os.path.join(f.pack, "round")
    p = C.write(os.path.join(rnd, "_evidence", "EXAMPLE", "report.md"), "example result\n", D0 + 1800)
    C.write(os.path.join(rnd, "tickets-test", "TICKET-EXAMPLE.md"), "# TICKET EXAMPLE\n", D0 + 100)
    msg = "[worker report] " + p
    raw = {"origin": "queue", "from": "7", "surface": "8", "ts_epoch": D0 + 3600, "chars": len(msg), "preview": msg[:64],
           "sha256": hashlib.sha256(msg.encode()).hexdigest()}
    C.ledger(f, [raw])
    rc, out, err = G.run(f, ["--gate", "--json", "--now", str(D0 + 7200)])          # the day's row is taken in
    if rc != 0:
        raise AssertionError(err)
    intake = os.path.join(f.out, "_intake", DATE + ".jsonl")
    old = []
    for ln in open(intake):
        d = json.loads(ln)
        d.pop("pre", None)                                                          # what the pre-C8 reduction wrote
        d.pop("v", None)
        old.append(json.dumps(d, sort_keys=True, separators=(",", ":")))
    with open(intake, "w") as fh:
        fh.write("\n".join(old) + "\n")
    if not keep_raw:                                                                # the raw record rotated away
        C.ledger(f, [])
    return raw


class UpgradePath(unittest.TestCase):
    def test_saved_case_old_row_closed_by_the_new_gate_keeps_its_link(self):
        f = C.lane("u1")
        self.addCleanup(f.close)
        setup(f)
        rc, out, err = G.run(f, ["--gate", "--json", "--now", str(D0 + 90000)])
        self.assertEqual(rc, 0, err)
        md, side = C.entry(f)
        c = side["counts"]
        self.assertEqual((c["sent_with_file"], c["sent_typed"]), (1, 0), c)
        self.assertIn("EXAMPLE", [u["unit"] for u in side["units"]["own_act"]])

    def test_saved_case_explicit_date_reread_keeps_its_link(self):
        f = C.lane("u1d")
        self.addCleanup(f.close)
        setup(f)
        rc, out, err = C.day(f)
        self.assertEqual(rc, 0, err)
        md, side = C.entry(f)
        self.assertEqual((side["counts"]["sent_with_file"], side["counts"]["sent_typed"]), (1, 0), side["counts"])

    def test_raw_record_gone_the_row_is_not_proven_not_typed(self):
        f = C.lane("u1g")
        self.addCleanup(f.close)
        setup(f, keep_raw=False)
        rc, out, err = G.run(f, ["--gate", "--json", "--now", str(D0 + 90000)])
        self.assertEqual(rc, 0, err)
        md, side = C.entry(f)
        c = side["counts"]
        self.assertEqual((c["sent_with_file"], c["sent_typed"], c.get("sent_path_unproven")), (0, 0, 1), c)
        self.assertIn("could not be proven", md)


if __name__ == "__main__":
    unittest.main()
