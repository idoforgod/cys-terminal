"""FIX 1 / M3 - a role is given only when the evidence covers the delivery's time (reviewer-codex BLOCK, major M3).

Real SQLite fixtures (WAL kept non-empty by holding the writer open, as codex's role-wal case). RED cases:
  wal      - checkpointed 'worker' row, later 'worker-2' row only in the WAL, delivery after it: must not say worker
  horizon  - the same without any other source: the view cannot see past its checkpoint, so unknown
  live     - no history, fold-time roster names worker-2: a later roster is not the role of an earlier delivery
  within   - role worker before and after the delivery, worker-2 only much later the same day: worker (the old
             day-level rule said 'two roles the same day' -> unknown)
Controls: codex's restart case (one surface, two daemon lives) stays worker / worker-2 for deliveries inside each
life; a role change during the deliveries stays unknown.
Run: python3 -I -B tests/test_fix1_m3_role_time.py
"""
import json
import os
import sqlite3
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
RS = F.load("role_source")
D0, EP, INC = F.D0, F.EP, F.INC


class RoleTime(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m3")
        self.c = None

    def tearDown(self):
        if self.c is not None:
            self.c.close()
        self.f.close()

    def db(self, rows, wal_rows=()):
        p = os.path.join(self.f.state, "transcripts.db")
        c = sqlite3.connect(p)
        if wal_rows:
            c.execute("PRAGMA journal_mode=WAL")
            c.execute("PRAGMA wal_autocheckpoint=0")
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", rows)
        c.commit()
        if wal_rows:
            c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
            c.executemany("INSERT INTO lines VALUES(?,?,?,?)", wal_rows)
            c.commit()
            self.assertGreater(os.path.getsize(p + "-wal"), 0, "fixture: the WAL must hold the later row")
        self.c = c

    def queue(self, items):
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump(items, fh)

    def resolve(self, keys, spans, live, cur, bts):
        args = (keys, F.DATE, D0, D0 + 86400, self.f.state, self.f.out, live, cur, bts)
        try:
            return RS.resolve(*args, spans=spans, now=D0 + 3000)
        except TypeError:          # the reviewed resolver (c6d7e1a1) takes no delivery times: RED is then behavioural
            return RS.resolve(*args)

    def test_wal_hidden_change_not_worker(self):
        self.db([(1, D0 + 10, 7, "worker")], wal_rows=[(2, D0 + 90, 7, "worker-2")])
        self.queue([{"surface_id": 7, "role": "worker-2", "enqueued_at": D0 + 90}])
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])     # fold-time roster: worker
        self.assertEqual(rc, 0, err)
        self.assertFalse(os.path.exists(os.path.join(self.f.out, "worker", F.DATE + ".md")), "wrong role: worker")
        (r, src, note), = [v for v in self.resolve([("7", INC)], {("7", INC): (D0 + 100, D0 + 100)},
                                                   {"7": "worker-2"}, INC, [(EP, EP)])[0].values()]
        self.assertEqual(r, "worker-2", note)

    def test_horizon_unseen_lines_give_unknown(self):
        self.db([(1, D0 + 10, 7, "worker")], wal_rows=[(2, D0 + 90, 7, "worker-2")])
        res, diag = self.resolve([("7", INC)], {("7", INC): (D0 + 100, D0 + 100)}, {}, INC, [(EP, EP)])
        self.assertIsNone(res[("7", INC)][0], res)

    def test_fold_time_roster_not_given_to_earlier_delivery(self):
        res, diag = self.resolve([("7", INC)], {("7", INC): (D0 + 100, D0 + 100)}, {"7": "worker-2"}, INC, [(EP, EP)])
        self.assertIsNone(res[("7", INC)][0], res)

    def test_role_within_the_deliveries_is_given(self):
        self.db([(1, D0 + 50, 7, "worker"), (2, D0 + 120, 7, "worker"), (3, D0 + 500, 7, "worker-2")])
        res, diag = self.resolve([("7", INC)], {("7", INC): (D0 + 100, D0 + 100)}, {}, INC, [(EP, EP)])
        self.assertEqual(res[("7", INC)][0], "worker", res)

    def test_control_restart_keeps_each_life(self):
        ep2 = D0 + 200
        inc2 = "e%.3f" % ep2
        self.db([(1, D0 + 50, 7, "worker"), (2, D0 + 250, 7, "worker-2")])
        keys = [("7", INC), ("7", inc2)]
        spans = {("7", INC): (D0 + 100, D0 + 100), ("7", inc2): (D0 + 300, D0 + 300)}
        res, diag = self.resolve(keys, spans, {"7": "worker-2"}, inc2, [(EP, EP), (ep2, ep2)])
        self.assertEqual(res[("7", INC)][0], "worker", res)
        self.assertEqual(res[("7", inc2)][0], "worker-2", res)

    def test_control_change_during_deliveries_unknown(self):
        self.db([(1, D0 + 50, 7, "worker"), (2, D0 + 150, 7, "worker-2")])
        res, diag = self.resolve([("7", INC)], {("7", INC): (D0 + 100, D0 + 200)}, {}, INC, [(EP, EP)])
        self.assertIsNone(res[("7", INC)][0], res)


if __name__ == "__main__":
    unittest.main()
