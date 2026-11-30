"""FIX 2 / M13 (S10 S11 S12) - one consistent view or unknown (ADDENDUM-3 + RULING-CTXSTORE-FIX2-TABLE, dept-5 head,
2026-11-23 08:47:34 +0900).

Codex's cases (r3-20261122T203634Z/fix_regressions.py empty_wal / first_delivery), copied onto this repo's fixture:
  empty_wal_race      - the WAL is empty when its size is read; the 'daemon' commits a worker-2 line (+90) at the moment the
                        immutable view connects. FIX 1b counted every line as seen (the WAL size was read before the connect)
                        and filed the +100 delivery under worker. Required: worker is NOT named (worker-2 or unknown).
  single_role_pre     - no boot row left in the ledger ('pre' incarnation); worker-2 lines from +101, the delivery at +100,
                        and a worker line 8 days back - outside the 7-day look-back. FIX 1b named worker-2 from a window
                        that does not hold the daemon life's start. Required: unknown.
Own case (S11, read in the site table, not measured by codex):
  shm_during_copy     - the daemon's -shm changes while it is cloned (every attempt). FIX 1b re-stamped only the db and the
                        WAL after the clone, so the copy was used. Required: the copy is refused; the answer is unknown.
Controls (green before and after):
  empty_wal_control   - the same db with no commit during the read -> worker (every line seen is true)
  single_role_control - the boot row is in the ledger; worker-2 lines only -> worker-2
Run: python3 -I -B tests/test_fix2_m13_one_view.py
"""
import glob
import json
import os
import sqlite3
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
RS = F.load("role_source")
D0, EP, INC, DATE = F.D0, F.EP, F.INC, F.DATE


class OneView(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m13")
        self.f.live = []                                   # no roster: only the screen lines can say it
        self.c = None
        self.saved_clone = RS._CLONE

    def tearDown(self):
        RS._CLONE = self.saved_clone
        if self.c is not None:
            self.c.close()
        self.f.close()

    @property
    def dbp(self):
        return os.path.join(self.f.state, "transcripts.db")

    def db(self, rows, wal=False):
        """codex's database_fixture: rows committed; with wal=True the db is in WAL mode, checkpointed (WAL 0 B) and the
        writer stays open."""
        c = sqlite3.connect(self.dbp)
        if wal:
            c.execute("PRAGMA journal_mode=WAL")
            c.execute("PRAGMA wal_autocheckpoint=0")
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", rows)
        c.commit()
        if wal:
            c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        self.c = c
        return c

    def fold(self):
        rc, out, err = self.f.run(FD, ["--date", DATE, "--json"])
        self.assertEqual(rc, 0, err)
        rep = json.loads(out)
        return rep, {w["role"] for w in rep["written"]}, self.f.files_under(self.f.out)

    def filed(self, role):
        return os.path.isfile(os.path.join(self.f.out, role, DATE + ".md"))

    def unknown_files(self):
        return glob.glob(os.path.join(self.f.out, "_role-unknown", "*.md"))

    # --- codex: empty-wal-race -------------------------------------------------------------------------------
    def _empty_wal(self, race):
        c = self.db([(1, D0 + 10, 7, "worker")], wal=True)
        self.assertEqual(os.path.getsize(self.dbp + "-wal"), 0, "fixture: the WAL must be empty when the fold starts")
        if race:
            c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, D0 + 90, 7, "worker-2"))   # not committed yet
        native, events = sqlite3.connect, []

        def connect(database, *a, **kw):
            if race and "immutable=1" in str(database) and not events:
                c.commit()                                 # the daemon commits between the size read and the connect
                events.append(os.path.getsize(self.dbp + "-wal"))
            return native(database, *a, **kw)
        sqlite3.connect = connect                          # the module object the product uses (RS.sqlite3)
        try:
            rep, roles, files = self.fold()
        finally:
            sqlite3.connect = native
        return rep, roles, files, events

    def test_empty_wal_race_worker_not_named(self):
        rep, roles, files, events = self._empty_wal(race=True)
        self.assertEqual(len(events), 1, "the commit at the connect never happened - the race was not run")
        self.assertGreater(events[0], 0, "the commit did not reach the WAL")
        self.assertEqual(list(self.c.execute("SELECT role FROM lines ORDER BY id")), [("worker",), ("worker-2",)])
        self.assertNotIn("worker", roles, "worker named for a worker-2 delivery: %s | %s"
                         % (files, rep["roles"].get("diagnostics")))
        self.assertFalse(self.filed("worker"), files)

    def test_control_empty_wal_no_race_worker(self):
        rep, roles, files, events = self._empty_wal(race=False)
        self.assertEqual(events, [])
        self.assertEqual(roles, {"worker"}, "%s | %s" % (files, rep["roles"].get("diagnostics")))
        self.assertTrue(self.filed("worker"), files)

    # --- codex: single-role-pre-limited ---------------------------------------------------------------------
    def _first_delivery(self, pre):
        lines = [(1, D0 + 101, 7, "worker-2"), (2, D0 + 500, 7, "worker-2")]
        if pre:
            lines = [(1, D0 - 8 * 86400, 7, "worker")] + [(i + 1, t, s, r) for i, t, s, r in lines]
        self.db(lines).close()
        self.c = None
        if pre:                                            # the ledger no longer holds the boot row
            with open(self.f.ledger, "w") as fh:
                fh.write(json.dumps({"surface": "7", "ts_epoch": D0 + 100, "origin": "queue",
                                     "preview": "[OWN-LANE] fixture"}) + "\n")
        return self.fold()

    def test_single_role_pre_limited_unknown(self):
        rep, roles, files = self._first_delivery(pre=True)
        self.assertNotIn("worker-2", roles, "worker-2 named from a window without the daemon life's start: %s | %s"
                         % (files, rep["roles"].get("diagnostics")))
        self.assertFalse(self.filed("worker-2"), files)
        self.assertEqual(len(self.unknown_files()), 1, files)

    def test_control_single_role_with_boot_row_worker2(self):
        rep, roles, files = self._first_delivery(pre=False)
        self.assertEqual(roles, {"worker-2"}, "%s | %s" % (files, rep["roles"].get("diagnostics")))
        self.assertTrue(self.filed("worker-2"), files)

    # --- C9 pins (branches no earlier row reached; found by the mutant plan) ---------------------------------
    def test_pin_checkpoint_during_immutable_read_discards_the_view(self):
        """S10, WAL non-empty at the open (the copy refused): a PASSIVE checkpoint at the connect writes the main file
        and leaves the WAL as it was - only the main-file stamp shows it. The view is discarded."""
        c = self.db([(1, D0 + 10, 7, "worker")], wal=True)
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, D0 + 4000, 7, "worker"))
        c.commit()

        def refuse(src, dst):
            raise RS.NoCopy("copy refused by the test")
        RS._CLONE = refuse
        native, done = sqlite3.connect, []

        def connect(database, *a, **kw):
            if "immutable=1" in str(database) and not done:
                done.append(c.execute("PRAGMA wal_checkpoint(PASSIVE)").fetchone())
            return native(database, *a, **kw)
        sqlite3.connect = connect
        k = ("7", INC)
        try:
            res, diag = RS.resolve([k], DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, INC, [(EP, EP)],
                                   spans={k: (D0 + 3000, D0 + 3000)}, now=D0 + 5000)
        finally:
            sqlite3.connect = native
        self.assertEqual(len(done), 1, "the checkpoint never ran")
        self.assertGreater(os.path.getsize(self.dbp + "-wal"), 0, "fixture: the WAL must be left as it was")
        self.assertIn("main file changed", diag["transcripts"], diag)
        self.assertIsNone(res[k][0], res[k][2])

    def test_pin_no_look_back_without_boot_row(self):
        """S12: no boot row left ('pre'); one worker line 2 days before the delivery, nothing else, the WAL empty (every
        line seen). FIX 1b's 7-day look-back named worker from a line that may belong to an earlier daemon life."""
        self.db([(1, D0 - 2 * 86400, 7, "worker")]).close()
        self.c = None
        k = ("7", "pre")
        res, diag = RS.resolve([k], DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, INC, [],
                               spans={k: (D0 + 100, D0 + 100)}, now=D0 + 5000)
        self.assertIsNone(res[k][0], "%s | %s" % (res[k][2], diag))
        self.assertEqual(diag["looked_back"], 0)

    # --- S12 pin: the roster carries its own read time ------------------------------------------------------
    def test_pin_roster_observation_has_its_read_time(self):
        """S12: the roster (lane_key reads it once) is an observation at the moment it was read, not at the later fold
        time - fold_daily passes lane_key's status_at as `now`."""
        self.db([(1, D0 + 10, 7, "worker")]).close()
        self.c = None
        seen, keys = [], []
        real = FD.RS.resolve

        def spy(*a, **kw):
            seen.append(kw.get("now"))
            return real(*a, **kw)
        FD.RS.resolve = spy
        try:
            rc, out, err = self.f.run(FD, ["--date", DATE, "--json"], after_resolve=keys.append)
        finally:
            FD.RS.resolve = real
        self.assertEqual(rc, 0, err)
        self.assertEqual(len(seen), 1)
        self.assertEqual(seen[0], keys[0].status_at)

    # --- own: S11 -shm changed during the copy ----------------------------------------------------------------
    def test_shm_changed_during_copy_refused(self):
        c = self.db([(1, D0 + 10, 7, "worker")], wal=True)
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, D0 + 4000, 7, "worker"))
        c.commit()                                         # the WAL holds the +4000 line
        shm = self.dbp + "-shm"
        self.assertTrue(os.path.isfile(shm), "fixture: the daemon's -shm must exist")
        real, touched = RS._CLONE, []

        def moving(src, dst):
            real(src, dst)
            if str(src).endswith("-shm"):                  # the daemon touches its -shm right after it was cloned
                st = os.stat(shm)
                os.utime(shm, ns=(st.st_atime_ns, st.st_mtime_ns + 1000))
                touched.append(str(src))
        RS._CLONE = moving
        k = ("7", INC)
        res, diag = RS.resolve([k], DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, INC, [(EP, EP)],
                               spans={k: (D0 + 3000, D0 + 3000)}, now=D0 + 5000)
        r, _src, note = res[k]
        self.assertGreaterEqual(len(touched), 1, "the -shm was never cloned - the copy path was not run")
        self.assertIsNone(r, "%s | %s" % (note, diag))
        self.assertIn("changed while", diag["transcripts"])

    def test_commit_between_wal_and_shm_clone_refused(self):
        """S11, the natural shape (measured 2026-11-23, fix2/probe/shm_probe.py: a commit leaves the -shm's stat stamp as it
        was and changes its first 96 bytes, the WAL-index header): the daemon commits right after the WAL was cloned and
        before the -shm is - the cloned -shm then counts frames the cloned WAL does not hold. Every attempt: the copy is
        refused ('changed while'), never read; the answer is unknown."""
        c = self.db([(1, D0 + 10, 7, "worker")], wal=True)
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, D0 + 4000, 7, "worker"))
        c.commit()
        real, commits = RS._CLONE, []

        def committing(src, dst):
            real(src, dst)
            if str(src).endswith("-wal"):                  # the daemon commits between the WAL clone and the -shm clone
                c.execute("INSERT INTO lines VALUES(?,?,?,?)", (3 + len(commits), D0 + 4100 + len(commits), 7, "worker"))
                c.commit()
                commits.append(str(src))
        RS._CLONE = committing
        k = ("7", INC)
        res, diag = RS.resolve([k], DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, INC, [(EP, EP)],
                               spans={k: (D0 + 3000, D0 + 3000)}, now=D0 + 5000)
        r, _src, note = res[k]
        self.assertGreaterEqual(len(commits), 1, "no commit between the clones - the race was not run")
        self.assertIn("changed while", diag["transcripts"], "an inconsistent copy was used: %s" % diag)
        self.assertIsNone(r, "%s | %s" % (note, diag))


if __name__ == "__main__":
    unittest.main(verbosity=2)
