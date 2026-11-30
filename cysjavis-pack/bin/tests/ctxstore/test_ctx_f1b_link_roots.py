#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f1b_link_roots.py - FIX 1b of unit 20 (RULING-S1-CONTEXT-04): round/_reviews and round/clear-memory are link roots.

WHY: a seat's entry printed its sent lines as typed text, so a reader could not name an evidence path for any of
them. Each such line is a verdict summary followed by the path of a verdict
file in round/_reviews: "[리뷰] REVISE | blocking=9 major=9 minor=9 (carry=9) | /Users/<name>/..." - the ledger keeps 64
characters, so 11 characters of the path are kept. The fold linked message files in the ticket folders, _evidence and
_owner_orders only; and even with _reviews among the roots, 30 to 612 files of the lane share that full path length
behind those 11 characters, so the length rule alone cannot pick one. The seat names the file it has just written: of
those, the one written in the 30 minutes before the send is taken - and when two are, the line stays typed (no guess).
Since FIX 2 C8 the line is linked only when PROVEN by its hash (kept start + path), the window is gone. This test is that day's shape: the same label, the same position of the path, files of the same length elsewhere.
Run: python3 -I -B run_inherited.py test_ctx_f1b_link_roots
"""
import hashlib
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402
import test_context_gate as G  # noqa: E402

D0, DATE = F.D0, F.DATE
GEM, HEAD = 9, 8
VERDICT_HEAD = "[리뷰] REVISE | blocking=9 major=9 minor=9 (carry=9) | "     # the path starts at character 53


def T(h, m, s):
    return D0 + h * 3600 + m * 60 + s


def write(path, text, t):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    os.utime(path, (t, t))
    return path


def line(t, text, frm=GEM, to=HEAD):
    return {"surface": str(to), "from": str(frm), "ts_epoch": t, "origin": "queue", "chars": len(text),
            "preview": text[:64], "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest()}   # the message's own hash (FIX 2 C8)


class CellR1Q4(unittest.TestCase):
    def setUp(self):
        f = self.f = F.Lane("f1b")
        self.addCleanup(f.close)
        rnd = os.path.join(f.pack, "round")
        write(os.path.join(rnd, "tickets-20261122", "TICKET-S1-BUG1.md"), "# TICKET S1-BUG1 - a ticket of the fixture\n", T(1, 0, 0))
        self.verdict = write(os.path.join(rnd, "_reviews", "S1-BUG1-r3-gemini.json"), '{"verdict": "ACCEPT"}\n', T(23, 17, 10))
        n = len(self.verdict) - len(os.path.join(rnd, "_evidence", "S1-ZZZZ")) - 1
        for i in (1, 2):                          # same full path length, same kept characters, written hours before
            write(os.path.join(rnd, "_evidence", "S1-ZZZZ", ("decoy-%d-" % i).ljust(n, "x")), "decoy\n", T(5, 0, i))
        self.working = write(os.path.join(rnd, "clear-memory", "reviewer-gemini", "20261122T050000Z", "WORKING.md"), "packet\n", T(5, 59, 0))
        self.a = write(os.path.join(rnd, "_reviews", "S1-AAAA-r1-gemini.json"), "{}\n", T(11, 50, 0))
        self.b = write(os.path.join(rnd, "_reviews", "S1-BBBB-r1-gemini.json"), "{}\n", T(11, 51, 0))
        f.live = [{"surface_id": GEM, "role": "reviewer-gemini"}, {"surface_id": HEAD, "role": "master"}]
        with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": GEM, "role": "reviewer-gemini", "enqueued_at": D0 + 1},
                       {"surface_id": HEAD, "role": "master", "enqueued_at": D0 + 1}], fh)
        rows = [G.boot(F.EP, F.EP),
                line(T(6, 0, 0), "[restore] " + self.working),
                line(T(12, 0, 0), VERDICT_HEAD + self.a),
                line(T(23, 18, 15), VERDICT_HEAD + self.verdict)]
        G.rows(f, rows)
        # preconditions: the kept characters do not pick the file - other files share the full length and the prefix
        kept = (VERDICT_HEAD + self.verdict)[53:64]
        same = [p for d, _, fn in os.walk(rnd) for p in (os.path.join(d, x) for x in fn)
                if len(p) == len(self.verdict) and p.startswith(kept)]
        self.assertGreaterEqual(len(same), 3, same)
        rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 86400 + 1800)])
        self.assertEqual(rc, 0, err)
        self.md = open(os.path.join(f.out, "seat", "reviewer-gemini", DATE + ".md"), encoding="utf-8").read()
        self.side = json.load(open(os.path.join(f.out, "seat", "reviewer-gemini", DATE + ".json"), encoding="utf-8"))

    def test_the_verdict_line_links_its_file_in_reviews(self):
        sent = self.md.split("\n## SENT ", 1)[1].split("\n## ", 1)[0]
        self.assertIn("round/_reviews/S1-BUG1-r3-gemini.json", sent)
        self.assertIn({"unit": "S1-BUG1", "shown_by": ["a file it sent"]}, self.side["units"]["own_act"])

    def test_a_line_naming_a_restore_packet_links_it_in_clear_memory(self):
        sent = self.md.split("\n## SENT ", 1)[1].split("\n## ", 1)[0]
        self.assertIn("round/clear-memory/reviewer-gemini/20261122T050000Z/WORKING.md", sent)

    def test_two_files_of_one_length_the_named_one_is_linked(self):
        # FIX 2 C8: the window rule of F1b is gone; the line is PROVEN by its hash to name S1-AAAA, so it links that file
        # and never S1-BBBB (written later, the same length) - gemini r1 major 3c
        c = self.side["counts"]
        self.assertEqual((c["sent"], c["sent_with_file"], c["sent_typed"]), (3, 3, 0))
        self.assertIn("S1-AAAA-r1-gemini.json", self.md)
        self.assertNotIn("S1-BBBB-r1-gemini.json", self.md)

    def test_the_entry_keeps_rule_2(self):
        self.assertEqual(FOLD.entry_violations(self.md), [])


class ChunkRowIsNoPathStart(unittest.TestCase):
    """Found on the rig after F1b (fix1/probe/probe_suspect_link.out): a long delivery is also written as one row per wrapped
    line of its text - 24 characters kept, no sender. One such row can be a cut
    path ("- " and the start of the pack root): it ends inside the pack root, so F1b took it as a path start, and the window rule
    linked a file written 5 minutes before that the line never named. Only the ledger's full 64-character cut starts a path
    inside the root; a shorter preview is a whole short text, a part or a wrapped line."""

    def test_a_wrapped_line_row_links_nothing(self):
        f = F.Lane("f1bc")
        self.addCleanup(f.close)
        rnd = os.path.join(f.pack, "round")
        f.live = [{"surface_id": 7, "role": "worker-3"}, {"surface_id": HEAD, "role": "master"}]
        with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker-3", "enqueued_at": D0 + 1},
                       {"surface_id": HEAD, "role": "master", "enqueued_at": D0 + 1}], fh)
        t = T(18, 47, 51)
        alias = "/Users/x/.cys/pack-dept-dept-5"   # the root the records name the pack by (the rig runs with --pack-alias)
        chunk = "- " + alias[:22]                 # 24 characters, as the ledger keeps a wrapped line: "- /Users/x/.cys/pack-de"
        decoy = os.path.join(rnd, "_evidence", "S1-QUEUEBLOCK", "replay-input", "ceo-restore-comp5.json")
        write(decoy, "{}\n", T(18, 42, 20))
        c = 2 + len(alias) + (len(decoy) - len(f.pack))   # the length that, were the line to end with a path, names the decoy
        rows = [G.boot(F.EP, F.EP),
                {"surface": "7", "from": str(HEAD), "ts_epoch": t, "origin": "queue", "chars": 11470,
                 "preview": "# TICKET EXAMPLES-COPY (dept-9, head, written 2000-01-01 00:00:0", "sha256": "%064x" % 1},
                {"surface": "7", "ts_epoch": t, "origin": "queue", "chars": c, "preview": chunk, "sha256": "%064x" % 2}]
        G.rows(f, rows)
        rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 86400 + 1800), "--pack-alias", alias])
        self.assertEqual(rc, 0, err)
        md = open(os.path.join(f.out, "seat", "worker-3", DATE + ".md"), encoding="utf-8").read()
        side = json.load(open(os.path.join(f.out, "seat", "worker-3", DATE + ".json"), encoding="utf-8"))
        self.assertEqual(side["counts"]["received_with_file"], 0, md)
        self.assertNotIn("replay-input", md)


if __name__ == "__main__":
    unittest.main()
