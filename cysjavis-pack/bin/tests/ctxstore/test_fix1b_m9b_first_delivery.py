"""FIX 1b / M9b - a seat's first delivery (ADDENDUM-2, dept-5 head, 2026-11-22 19:47:15 +0900).

On 2026-11-22 surfaces 599-602 got their first delivery (the launch send) seconds BEFORE their first screen line, so the
FIX 1 rule ('an observation at or before the first delivery') left their whole day role-unknown although every one of
their lines named one role. Rule M9b, as the head stated it: when EVERY observation of one (surface, daemon incarnation)
names the same single role - transcripts lines among them, no observation of another role for it at any time - its
deliveries of that incarnation carry that role, including those before its first screen line (a surface does not hold
a role before it exists). 'At any time' is read over: the day, the look-back before the day (to the incarnation's boot
row, or 7 days when the ledger no longer holds it), the lines after the day up to the next boot row (or the newest line
seen), acl grants, queue items and the roster (current incarnation). Coverage after the last delivery is still needed
(an observation at or after it, or the view complete through it). Two roles -> the FIX 1 rule decides (gap: unknown).
RED at the M9a tip:
  launch        - worker lines from +101, deliveries +100..+400, nothing else -> worker
  fold          - the same through fold_daily (no roster): filed under worker/
  pre           - the same with no boot row left in the ledger ('pre' incarnation) -> worker at FIX 1b; INVERTED by
                  FIX 2 / M13 (S12): unknown - no window read holds the life's start
  other_life    - worker-2 lines in an EARLIER daemon life of the same number do not count -> worker
Controls (never a wrong role):
  gap           - worker, then worker-2; delivery in between -> unknown (codex's witness)
  two_first     - worker-2 then worker, delivery before both -> unknown
  earlier       - worker-2 earlier in the same daemon life (before the day) -> unknown
  later         - worker-2 later in the same daemon life (after the day) -> unknown
  queue_other   - a queue item names worker-2 -> unknown
  live_only     - no lines, roster names worker-2 (codex's role-live-fallback) -> unknown
  uncovered     - one line, deliveries run past what the view covers and nothing after them -> unknown
  grant         - an acl grant at or before the first delivery names worker, lines agree -> worker (FIX 1 rule)
Run: python3 -I -B tests/test_fix1b_m9b_first_delivery.py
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
LINES = [(D0 + 101, "worker"), (D0 + 200, "worker"), (D0 + 500, "worker")]


class FirstDelivery(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m9b")

    def tearDown(self):
        self.f.close()

    def db(self, lines):
        """lines: (ts, role) of surface 7, ids in time order."""
        c = sqlite3.connect(os.path.join(self.f.state, "transcripts.db"))
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        rows = sorted((ts, 7, role) for ts, role in lines)
        c.executemany("INSERT INTO lines(ts, surface_id, role) VALUES(?,?,?)", rows)
        c.commit()
        c.close()

    def resolve(self, span, key=("7", INC), bts=None, live=None, now=None):
        res, diag = RS.resolve([key], F.DATE, D0, D0 + 86400, self.f.state, self.f.out, live or {}, INC,
                               [(EP, EP)] if bts is None else bts, spans={key: span},
                               now=D0 + 5000 if now is None else now)
        return res[key]

    def test_launch_send_before_first_line(self):
        self.db(LINES)
        r, src, note = self.resolve((D0 + 100, D0 + 400))
        self.assertEqual(r, "worker", note)

    def test_fold_files_launch_day_under_role(self):
        self.db(LINES)
        self.f.set_rows([7], ts=D0 + 100)
        self.f.live = []
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        self.assertTrue(os.path.isfile(os.path.join(self.f.out, "worker", F.DATE + ".md")),
                        "not filed under worker: %s" % self.f.files_under(self.f.out))

    def test_pre_incarnation_without_boot_row_unknown(self):
        """INVERTED by FIX 2 / M13 (S12, RULING-CTXSTORE-FIX2-TABLE 2026-11-23 08:47:34): FIX 1b named worker here from a
        7-day look-back that need not hold the daemon life's start (codex single-role-pre-limited). Without the boot
        row no window read can show that start - unknown."""
        self.db(LINES)
        r, src, note = self.resolve((D0 + 100, D0 + 400), key=("7", "pre"), bts=[])
        self.assertIsNone(r, note)
        self.assertIn("no boot row", note)

    def test_other_role_in_an_earlier_daemon_life_does_not_count(self):
        ep0 = EP - 7200
        self.db([(EP - 100, "worker-2")] + LINES)
        r, src, note = self.resolve((D0 + 100, D0 + 400), bts=[(ep0, ep0), (EP, EP)])
        self.assertEqual(r, "worker", note)

    def test_control_gap_between_two_roles_unknown(self):
        self.db([(D0 + 50, "worker"), (D0 + 60, "worker"), (D0 + 200, "worker-2"), (D0 + 300, "worker-2")])
        r, src, note = self.resolve((D0 + 100, D0 + 100))
        self.assertIsNone(r, note)

    def test_control_two_roles_delivery_before_both_unknown(self):
        self.db([(D0 + 150, "worker-2"), (D0 + 300, "worker"), (D0 + 600, "worker")])
        r, src, note = self.resolve((D0 + 100, D0 + 100))
        self.assertIsNone(r, note)

    def test_control_other_role_earlier_in_same_life_unknown(self):
        self.db([(D0 - 1000, "worker-2")] + LINES)
        r, src, note = self.resolve((D0 + 100, D0 + 400))
        self.assertIsNone(r, note)

    def test_control_other_role_later_in_same_life_unknown(self):
        self.db(LINES + [(D0 + 86400 + 100, "worker-2")])
        r, src, note = self.resolve((D0 + 100, D0 + 400), now=D0 + 90000)
        self.assertIsNone(r, note)

    def test_control_queue_names_other_role_unknown(self):
        self.db(LINES)
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker-2", "enqueued_at": D0 + 300}], fh)
        r, src, note = self.resolve((D0 + 100, D0 + 400))
        self.assertIsNone(r, note)

    def test_control_live_roster_only_unknown(self):
        r, src, note = self.resolve((D0 + 100, D0 + 100), live={"7": "worker-2"})
        self.assertIsNone(r, note)

    def test_control_deliveries_past_the_view_unknown(self):
        self.db([(D0 + 101, "worker")])
        c = sqlite3.connect(os.path.join(self.f.state, "transcripts.db"))
        c.execute("PRAGMA journal_mode=WAL")            # a non-empty WAL: the view is trusted to newest - margin
        c.execute("PRAGMA wal_autocheckpoint=0")
        c.execute("INSERT INTO lines(ts, surface_id, role) VALUES(?,?,?)", (D0 + 102, 8, "worker-9"))
        c.commit()
        try:
            r, src, note = self.resolve((D0 + 100, D0 + 380))
        finally:
            c.close()
        self.assertIsNone(r, note)

    def test_control_grant_before_first_delivery(self):
        self.db(LINES)
        with open(os.path.join(self.f.state, "acl-owner-granted.jsonl"), "w") as fh:
            fh.write(json.dumps({"event": "acl.owner_granted", "to_surface": 7, "ts": D0 + 90,
                                 "payload": {"to_role": "worker"}}) + "\n")
        r, src, note = self.resolve((D0 + 100, D0 + 400))
        self.assertEqual(r, "worker", note)

    # -- R1 pins (FIX 1b) ---------------------------------------------------------------------------------------------
    def test_pin_roster_only_with_a_readable_db_unknown(self):
        """The db is readable but holds no line of this surface: the roster alone never names the role."""
        c = sqlite3.connect(os.path.join(self.f.state, "transcripts.db"))
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.execute("INSERT INTO lines(ts, surface_id, role) VALUES(?,?,?)", (D0 + 50, 8, "worker"))
        c.commit()
        c.close()
        r, src, note = self.resolve((D0 + 100, D0 + 100), live={"7": "worker-2"})
        self.assertIsNone(r, note)

    def test_pin_other_role_in_a_later_daemon_life_does_not_count(self):
        """worker-2 under the SAME number after the next boot row is another seat: the first life stays worker."""
        ep2 = D0 + 1000
        self.db(LINES + [(D0 + 1500, "worker-2")])
        r, src, note = self.resolve((D0 + 100, D0 + 400), bts=[(EP, EP), (ep2, ep2)])
        self.assertEqual(r, "worker", note)


if __name__ == "__main__":
    unittest.main()
