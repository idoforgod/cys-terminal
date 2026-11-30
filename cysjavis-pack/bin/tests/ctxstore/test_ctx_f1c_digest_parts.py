#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f1c_digest_parts.py - FIX 1c of unit 20 (RULING-S1-CONTEXT-04): a queue digest is opened into its parts.

WHY: a queue DIGEST (several file messages of one sender delivered as one text) was counted as one typed line, so a
reader was told that a line had been typed after the sender's newest file line. The ledger writes a digest as the
whole (with the sender), a header row and one row per part ("[k/N] ..." - 24 characters kept, no sender), all at the
same time; a part's hash is the hash of "[k/N] " and the file's text. The fold counted the whole as one typed line and
the parts as lines received from "queue". Now the parts are the lines - with the digest's sender, linked to their files -
and the whole and its header are not counted. This test is that evening's shape; a daemon digest of two alerts to the
head is the second case (its parts stay typed, sender "queue").
Run: python3 -I -B run_inherited.py test_ctx_f1c_digest_parts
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
WRK, HEAD = 7, 8


def T(h, m, s):
    return D0 + h * 3600 + m * 60 + s


def write(path, text, t):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    os.utime(path, (t, t))
    return text.rstrip("\n")


def sha(s):
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def digest_rows(t, to, frm, texts, sender_name):
    """The rows the ledger writes for one digest delivery (shape measured on 2026-11-23 23:28:23)."""
    n = len(texts)
    head = "[큐 다이제스트 %d건 · 발신 %s]" % (n, sender_name)
    whole = head + "".join(" [%d/%d] %s" % (k, n, x) for k, x in enumerate(texts, 1))
    w = {"surface": str(to), "ts_epoch": t, "origin": "queue", "chars": len(whole), "preview": whole[:64], "sha256": sha(whole)}
    if frm:
        w["from"] = str(frm)
    rows = [w, {"surface": str(to), "ts_epoch": t, "origin": "queue", "chars": len(head), "preview": head[:24], "sha256": sha(head)}]
    for k, x in enumerate(texts, 1):
        p = "[%d/%d] %s" % (k, n, x)
        rows.append({"surface": str(to), "ts_epoch": t, "origin": "queue", "chars": len(p), "preview": p[:24], "sha256": sha(p)})
    return rows


class CellR4Q3(unittest.TestCase):
    def setUp(self):
        f = self.f = F.Lane("f1c")
        self.addCleanup(f.close)
        rnd = os.path.join(f.pack, "round")
        for u in ("S1-PRODUCT", "S1-TASKGRAPH"):
            write(os.path.join(rnd, "tickets-20261122", "TICKET-%s.md" % u), "# TICKET %s - a ticket of the fixture\n" % u, T(1, 0, 0))
        a = write(os.path.join(rnd, "_evidence", "S1-PRODUCT", "NOTICE-HEAD-17-step.txt"),
                  "[S1-PRODUCT step] made-up line one.\n", T(12, 17, 0))
        b = write(os.path.join(rnd, "_evidence", "S1-RULES-NOTICE-HEAD-1-p1-done.txt"),
                  "[S1-RULES step 02] made-up line two.\n", T(23, 20, 0))
        c = write(os.path.join(rnd, "_evidence", "S1-TASKGRAPH", "p2", "NOTICE-HEAD-M0.txt"),
                  "[S1-TASKGRAPH s0] made-up line three.\n", T(23, 25, 0))
        f.live = [{"surface_id": WRK, "role": "worker"}, {"surface_id": HEAD, "role": "master"}]
        with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": WRK, "role": "worker", "enqueued_at": D0 + 1},
                       {"surface_id": HEAD, "role": "master", "enqueued_at": D0 + 1}], fh)
        rows = [G.boot(F.EP, F.EP),
                {"surface": str(HEAD), "from": str(WRK), "ts_epoch": T(12, 17, 32), "origin": "queue", "chars": len(a),
                 "preview": a[:64], "sha256": sha(a)}]
        rows += digest_rows(T(20, 0, 0), HEAD, None, ["[alert] queue.starved surface:7 depth=2", "[alert] watchdog.load_high x"], "daemon")
        rows += digest_rows(T(23, 28, 23), HEAD, WRK, [b, c], "surface:%d" % WRK)
        G.rows(f, rows)
        rc, out, err = G.run(f, ["--date", DATE, "--json", "--now", str(D0 + 86400 + 1800)])
        self.assertEqual(rc, 0, err)
        rd = lambda role, ext: open(os.path.join(f.out, "seat", role, DATE + ext), encoding="utf-8").read()   # noqa: E731
        self.md, self.side = rd("worker", ".md"), json.loads(rd("worker", ".json"))
        self.hmd, self.hside = rd("master", ".md"), json.loads(rd("master", ".json"))

    def test_the_digest_is_two_file_lines_of_the_worker(self):
        c = self.side["counts"]
        self.assertEqual((c["sent"], c["sent_with_file"], c["sent_typed"]), (3, 3, 0))
        sent = self.md.split("\n## SENT (", 1)[1].split("\n## ", 1)[0]
        self.assertIn("23:28:23 master [S1-RULES step 02] round/_evidence/S1-RULES-NOTICE-HEAD-1-p1-done.txt", sent)
        self.assertIn("23:28:23 master [S1-TASKGRAPH s0] round/_evidence/S1-TASKGRAPH/p2/NOTICE-HEAD-M0.txt", sent)
        self.assertNotIn("다이제스트", sent)

    def test_typed_lines_after_the_newest_file_line_of_s1_product_is_zero(self):
        st = self.md.split("## STATE AT END OF DAY", 1)[1].split("\n## ", 1)[0]
        ln = [x for x in st.split("\n") if "newest line WITH A FILE this seat sent for it" in x and "S1-PRODUCT" in x]
        self.assertEqual(len(ln), 1, st)
        self.assertIn("typed lines this seat sent after it: 0", ln[0])
        self.assertIn({"unit": "S1-TASKGRAPH", "shown_by": ["a file it sent"]}, self.side["units"]["own_act"])

    def test_the_head_receives_the_parts_from_the_worker_and_the_alerts_from_the_queue(self):
        c = self.hside["counts"]
        self.assertEqual((c["received"], c["received_with_file"], c["received_typed"]), (5, 3, 2))
        rec = self.hmd.split("\n## RECEIVED (", 1)[1].split("\n## ", 1)[0]
        self.assertIn("23:28:23 worker [S1-TASKGRAPH s0] round/_evidence/S1-TASKGRAPH/p2/NOTICE-HEAD-M0.txt", rec)
        self.assertIn("2x 20:00:00..20:00:00 queue [alert]", rec)
        self.assertNotIn("다이제스트", rec)
        self.assertNotIn("[1/2]", rec)

    def test_the_entries_keep_rule_2(self):
        self.assertEqual(FOLD.entry_violations(self.md), [])
        self.assertEqual(FOLD.entry_violations(self.hmd), [])


if __name__ == "__main__":
    unittest.main()
