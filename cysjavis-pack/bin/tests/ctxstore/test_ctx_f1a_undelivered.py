#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f1a_undelivered.py - FIX 1a of unit 20 (RULING-S1-CONTEXT-04): lines a seat queued that were never delivered
are a second, LABELLED source of the fold.

WHY: the ledger - the fold's source of sent lines - records a line when it is DELIVERED, so a seat's entry showed one
sent line although it had queued more: the receiver's queue was held, they expired and sit in queue-expired.json, and
a reader took the delivered line for the only one.
The first test below is that shape: one delivered line and three expired ones.
The second test holds the reason F1a reads more than queue-expired.json: the gate closes a day right after midnight, when a
line queued late that day is still in the queue (queue-state.json: its 6-hour TTL has not run out), and a line whose
receiver closed is a tombstone row of the ledger (it leaves queue-expired.json then). Each is labelled by its state.
Run: python3 -I -B run_inherited.py test_ctx_f1a_undelivered
"""
import hashlib
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402
import test_context_gate as G  # noqa: E402

D0, DATE = F.D0, F.DATE
CSO, HEAD = 7, 8


def T(h, m, s):
    return D0 + h * 3600 + m * 60 + s


def item(t, text, frm="surface:7", to=HEAD, role="master", seq=1, revived=None):
    return {"enqueued_at": t, "expired_at": t + 21600, "from": frm, "id": "qtest.%d" % seq, "mid": "m%d" % seq,
            "origin": "send", "paused_total_secs": 0.0, "revived_at": revived, "role": role, "seq": seq,
            "surface_id": to, "text": text, "ttl_secs": None}


def roles_items():
    return [{"surface_id": CSO, "role": "cso", "enqueued_at": D0 + 1}, {"surface_id": HEAD, "role": "master", "enqueued_at": D0 + 1}]


def fold(f, pending=(), expired=(), ledger=()):
    f.live = [{"surface_id": CSO, "role": "cso"}, {"surface_id": HEAD, "role": "master"}]
    with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
        json.dump(roles_items() + list(pending), fh)
    with open(os.path.join(f.state, "queue-expired.json"), "w") as fh:
        json.dump(list(expired), fh)
    base = [G.boot(F.EP, F.EP),
            {"surface": str(CSO), "ts_epoch": T(18, 52, 26), "origin": "queue", "from": str(HEAD), "chars": 120,
             "preview": "[dept-9 head -> CSO] made-up first line of a queued file", "sha256": "%064x" % 1},
            {"surface": str(HEAD), "ts_epoch": T(21, 50, 56), "origin": "queue", "from": str(CSO), "chars": 308,
             "preview": "[CYCLE] made-up first line of a file that was delivered here", "sha256": "%064x" % 2}]
    G.rows(f, base + list(ledger))
    rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 86400 + 1800)])
    if rc != 0:
        raise AssertionError(err)
    md = open(os.path.join(f.out, "seat", "cso", DATE + ".md"), encoding="utf-8").read()
    side = json.load(open(os.path.join(f.out, "seat", "cso", DATE + ".json"), encoding="utf-8"))
    return md, side


def section(md, head):
    out, on = [], False
    for ln in md.split("\n"):
        if ln.startswith("## "):
            on = ln.startswith(head)
        elif on:
            out.append(ln)
    return "\n".join(out)


class CellsR2(unittest.TestCase):
    """cso 2026-11-22: one delivered line in the ledger, three expired undelivered lines in queue-expired.json."""

    def setUp(self):
        self.f = F.Lane("f1a")
        self.addCleanup(self.f.close)
        exp = [item(T(21, 48, 13), "[CSO] item A: " + "a" * 413, seq=1),
               item(T(22, 10, 25), "[CSO] item B.......: " + "b" * 284, seq=2),
               item(T(22, 28, 22), "[CSO] item C..............: " + "c" * 222, seq=3),
               item(T(22, 27, 37), "[head -> worker] item D.... " + "d" * 100, frm="surface:8", to=9, role="worker", seq=4)]
        self.md, self.side = fold(self.f, expired=exp)

    def test_the_three_expired_lines_are_listed_with_their_times_and_state(self):
        und = self.side.get("undelivered") or []
        self.assertEqual([(x["time"], x["state"], x["to"]) for x in und],
                         [("21:48:13", "expired", "master"), ("22:10:25", "expired", "master"), ("22:28:22", "expired", "master")])
        self.assertEqual(self.side["counts"].get("sent_undelivered"), 3)
        self.assertEqual(self.side["counts"]["sent"], 1, "the ledger's count stays the ledger's count")

    def test_the_source_is_named_and_the_line_points_at_the_item(self):
        sec = section(self.md, "## SENT, UNDELIVERED")
        self.assertIn("queue-expired.json", self.md.split("## SENT, UNDELIVERED", 1)[1].split("\n", 1)[0])
        for t, n, q in (("21:48:13", 427, "qtest.1"), ("22:10:25", 305, "qtest.2"), ("22:28:22", 250, "qtest.3")):
            ln = [x for x in sec.split("\n") if x.startswith("- " + t)]
            self.assertEqual(len(ln), 1, sec)
            self.assertIn("[CSO]", ln[0])
            self.assertIn("%d characters" % n, ln[0])
            self.assertIn("expired", ln[0])
            self.assertIn(q, ln[0])
        p = os.path.join(self.f.state, "queue-expired.json")
        self.assertIn(p, sec, "the pointer opens: the absolute path of the file that holds the text")

    def test_how_to_read_and_state_name_the_newest_queued_line(self):
        how = [x for x in self.md.split("\n") if x.startswith("HOW TO READ:")][0]
        self.assertIn("3 more lines this seat queued that day", how)
        st = section(self.md, "## STATE AT END OF DAY")
        self.assertIn("newest line the ledger gives this seat as sender: 21:50:56", st)
        ln = [x for x in st.split("\n") if "undelivered" in x]
        self.assertEqual(len(ln), 1, st)
        self.assertIn("22:28:22", ln[0])
        self.assertIn("gap 1 h 31 min", ln[0])

    def test_the_units_section_counts_them_beside_the_typed_lines(self):
        sec = section(self.md, "## UNITS WITH AN ACT OF THIS SEAT THAT DAY")
        self.assertIn("Typed lines of this seat that day: 1, and lines it queued that were undelivered: 3", sec)

    def test_the_entry_keeps_rule_2(self):
        self.assertEqual(FOLD.entry_violations(self.md), [])


class StillQueuedAndTombstoned(unittest.TestCase):
    """The close right after midnight: a line still in the queue, and a line whose receiver closed (a tombstone row)."""

    def test_states_queued_and_receiver_closed_each_labelled(self):
        f = F.Lane("f1a2")
        self.addCleanup(f.close)
        ev = os.path.join(f.pack, "round", "_evidence", "S1-X")
        os.makedirs(ev)
        body = "[CSO] notice for the head, sent as a file\nline two\n"
        with open(os.path.join(ev, "NOTICE.txt"), "w") as fh:
            fh.write(body)
        os.utime(os.path.join(ev, "NOTICE.txt"), (T(23, 19, 0), T(23, 19, 0)))
        pend = [item(T(23, 10, 0), "[CSO] still in the queue at midnight " + "e" * 40, seq=5)]
        exp = [item(T(20, 0, 0), "[CSO] revived later " + "f" * 30, seq=6, revived=T(21, 0, 0))]
        tomb = [{"surface": str(HEAD), "from": str(CSO), "ts_epoch": T(23, 40, 0), "origin": "queue_tombstone",
                 "kind": "tombstone", "reason": "surface_closed", "enqueued_at": T(23, 20, 0), "chars": len(body.rstrip("\n")),
                 "sha256": "%064x" % 3, "text_sha256": hashlib.sha256(body.rstrip("\n").encode()).hexdigest(),
                 "queue_entry_id": "qtest.7"},
                {"surface": str(HEAD), "from": str(CSO), "ts_epoch": T(23, 40, 1), "origin": "queue_tombstone",
                 "kind": "tombstone", "reason": "expired", "enqueued_at": D0 - 3600, "chars": 50,
                 "sha256": "%064x" % 4, "text_sha256": "%064x" % 5, "queue_entry_id": "qtest.8"}]
        md, side = fold(f, pending=pend, expired=exp, ledger=tomb)
        und = side.get("undelivered") or []
        self.assertEqual([(x["time"], x["state"]) for x in und], [("23:10:00", "queued"), ("23:20:00", "receiver closed")])
        self.assertEqual(side["counts"].get("sent_undelivered"), 2)
        self.assertEqual(side["counts"].get("undelivered_revived"), 1)
        sec = section(md, "## SENT, UNDELIVERED")
        self.assertIn("round/_evidence/S1-X/NOTICE.txt", sec, "a tombstone row links its file by the text hash")
        self.assertIn(os.path.join(f.state, "queue-state.json"), sec)
        self.assertEqual(FOLD.entry_violations(md), [])


if __name__ == "__main__":
    unittest.main()
