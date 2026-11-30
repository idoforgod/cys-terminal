#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c8_truth.py - FIX 2 item C8: gemini r1 major 3's defects not covered by C5-C7 (3b, 3c, 3d).

Saved cases (gemini ~/.cys/state/reviewer-gemini/s1-context-check/run_audit.py, audit.out 3b-3d), their inputs copied:
  3b a digest whose header names no single sender ("큐 다이제스트 2건") gave BOTH parts the whole's sender, so worker-2's
     part was filed as worker-1's. The daemon merges a digest PER SENDER and writes that sender in the header
     (src/bin/cysd/governance.rs, "발신자별 병합 배달"): a part takes a sender only when the header names exactly the
     whole's sender ("발신 surface:<from>").
  3c a 64-character preview cut inside the pack root; two files of the same full path length; the message named the
     older one, the 30-minute window linked the newer one. A cut path is now linked only when it is PROVEN: the
     sha256 of the kept start of the message + the candidate path as written equals the row's sha256 (rig: 32 of 53
     cut paths proven, 0 by more than one file - fix2/probe/probe_hash_link.out). No window, no length guess.
  3d a unit named S1-FINAL-GATE broke rule 2 ("final"), so the seat's whole entry was refused; unit ids are masked
     like labels and paths before the shapes are checked.
Run: python3 -I -B run_inherited.py test_ctx_f2_c8_truth
"""
import hashlib
import os
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

T0 = time.mktime(time.strptime("2026-11-23", "%Y-%m-%d"))


class StubLane(object):
    def __init__(self, pack, aliases=()):
        self.pack, self.round, self.aliases = pack, os.path.join(pack, "round"), list(aliases)

    def alias(self, p):
        for a in self.aliases:
            if p == a or p.startswith(a + "/"):
                return self.pack + p[len(a):]
        return p


class Digest3b(unittest.TestCase):
    def test_saved_case_header_without_one_sender_attributes_no_part(self):
        rows = [{"t": T0 + 7200, "o": "queue", "f": "1", "s": "9", "dg": 2, "l": "큐 다이제스트 2건"},
                {"t": T0 + 7200, "o": "send", "s": "9", "pk": "1/2", "pl": "worker-1 -> head", "c": 50, "l": "1/2"},
                {"t": T0 + 7200, "o": "send", "s": "9", "pk": "2/2", "pl": "worker-2 -> head", "c": 50, "l": "2/2"}]
        opened = FOLD.open_digests(rows)
        self.assertEqual([r.get("f") for r in opened if r.get("pk")], [None, None], "worker-2's part filed as worker-1's")

    def test_control_header_naming_the_sender_attributes_the_parts(self):
        rows = [{"t": T0 + 7200, "o": "queue", "f": "1", "s": "9", "dg": 2, "l": "큐 다이제스트 2건 · 발신 surface:1"},
                {"t": T0 + 7200, "o": "queue", "s": "9", "dg": 2, "l": "unlabelled"},
                {"t": T0 + 7200, "o": "queue", "s": "9", "pk": "1/2", "pl": "a", "c": 50, "l": "1/2"},
                {"t": T0 + 7200, "o": "queue", "s": "9", "pk": "2/2", "pl": "b", "c": 50, "l": "2/2"}]
        self.assertEqual([r.get("f") for r in FOLD.open_digests(rows)], ["1", "1"])


class ProvenLink3c(unittest.TestCase):
    def setUp(self):
        os.makedirs(F.SCR, exist_ok=True)
        self.h = os.path.realpath(tempfile.mkdtemp(prefix="c8-", dir=F.SCR))
        self.pack = os.path.join(self.h, "pack")
        self.addCleanup(lambda: __import__("shutil").rmtree(self.h, ignore_errors=True))

    def w(self, rel, text, t):
        p = os.path.join(self.pack, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as fh:
            fh.write(text)
        os.utime(p, (t, t))
        return p

    def row(self, msg, t, root):
        return FOLD.reduce_row({"ts_epoch": t, "origin": "queue", "from": "2", "surface": "9", "chars": len(msg), "preview": msg[:64],
                                "sha256": hashlib.sha256(msg.encode("utf-8")).hexdigest()}, [root])

    def test_saved_case_older_named_file_is_linked_never_the_newer_one(self):
        f_old = self.w("round/_evidence/S1-TEST/NOTE-AAAA.md", "old content\n", T0 + 1000)
        f_unrel = self.w("round/_evidence/S1-OTHER/NOTE-AAA.md", "unrelated content\n", T0 + 9500)
        self.assertEqual(len(f_old), len(f_unrel))
        msg = "[worker-2 -> head] Please see my earlier note at " + f_old
        self.assertLess(msg.find(self.pack), 64)
        rec = FOLD.Records(StubLane(self.pack), T0 - 86400)
        r = self.row(msg, T0 + 10000, self.pack)
        got = rec.link(r)
        self.assertNotEqual(got, f_unrel, "a newer file of the same length was linked")
        self.assertEqual(got, f_old)

    def test_a_message_that_does_not_end_with_its_path_links_nothing(self):
        p = self.w("round/_reviews/S1-X-r1-gemini.json", "{}\n", T0 + 100)
        msg = "[리뷰] REVISE | blocking=9 major=9 minor=9 (carry=9) | " + p + " (see the notes)"
        rec = FOLD.Records(StubLane(self.pack), T0 - 86400)
        self.assertIsNone(rec.link(self.row(msg, T0 + 200, self.pack)))

    def test_rig_shape_verdict_line_under_an_alias_root_is_proven(self):
        alias = "/Users/x/.cys/pack-dept-dept-5"
        p = self.w("round/_reviews/S1-BUG1-r3-gemini.json", "{}\n", T0 + 100)
        msg = "[리뷰] REVISE | blocking=9 major=9 minor=9 (carry=9) | " + alias + p[len(self.pack):]
        rec = FOLD.Records(StubLane(self.pack, [alias]), T0 - 86400)
        r = FOLD.reduce_row({"ts_epoch": T0 + 200, "origin": "queue", "from": "2", "surface": "9", "chars": len(msg), "preview": msg[:64],
                             "sha256": hashlib.sha256(msg.encode("utf-8")).hexdigest()}, [self.pack, alias])
        self.assertEqual(rec.link(r), p)


class UnitIds3d(unittest.TestCase):
    def test_saved_case_unit_name_with_final_is_no_violation(self):
        line = "- S1-FINAL-GATE: ticket round/tickets-20261123/TICKET-S1-FINAL-GATE.md; addenda and rulings 0 (0 written that day). Shown by: a file it received"
        self.assertEqual(FOLD.entry_violations(line), [])

    def test_control_the_word_itself_is_still_refused(self):
        self.assertIn("last", {r for _, r, _ in FOLD.entry_violations("- the final line it sent")})


if __name__ == "__main__":
    unittest.main()
