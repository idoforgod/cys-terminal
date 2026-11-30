"""FIX 1b / M9a - the transcript view reaches the present (ADDENDUM-2, dept-5 head, 2026-11-22 19:47:15 +0900).

FIX 1 opened transcripts.db mode=ro&immutable=1: rows still in the write-ahead log were invisible, so on 2026-11-22 the
fold saw no line after 09:06:15 and the head, the CSO and two workers came out role-unknown. FIX 1b clones the db, its
-wal and its -shm into the lane's scratch and opens the COPY; the daemon's files are only read.
RED at f1d8f45:
  wal_row_after - 'worker' checkpointed at +10, 'worker' only in the WAL at +4000, delivery at +3000, no other source:
                  the later line confirms the role -> worker (FIX 1: unknown, its view stopped at +10)
  fold          - the same through fold_daily (no roster): the record lands in worker/, not in _role-unknown/
  newest        - the diagnostics name the newest line the view saw (+4000)
  changed       - the db changes while it is copied (every attempt): the copy is refused, the immutable view answers
                  (unknown) and the note says why
Controls:
  untouched     - db, -wal and -shm of the 'daemon' keep inode, size, mtime, ctime and bytes; no copy is left behind
  corrupt       - a copy that is not a database is refused; the answer is unknown
  role_wal      - codex's role-wal shape with the WAL now visible: worker, then worker-2 in the WAL, delivery after it:
                  worker-2 or unknown, never worker
Run: python3 -I -B tests/test_fix1b_m9a_view.py
"""
import glob
import hashlib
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
NAMES = ("", "-wal", "-shm")


def ident(p):
    s = os.lstat(p)
    with open(p, "rb") as fh:
        h = hashlib.sha256(fh.read()).hexdigest()
    return (s.st_ino, s.st_size, s.st_mtime_ns, s.st_ctime_ns, h)


class View(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m9a")
        self.c = None
        self.saved_clone = getattr(RS, "_CLONE", None)

    def tearDown(self):
        if self.saved_clone is not None:
            RS._CLONE = self.saved_clone
        if self.c is not None:
            self.c.close()
        self.f.close()

    @property
    def dbp(self):
        return os.path.join(self.f.state, "transcripts.db")

    def db(self, rows, wal_rows):
        """rows checkpointed into the main file; wal_rows committed but left in the WAL (the writer stays open)."""
        c = sqlite3.connect(self.dbp)
        c.execute("PRAGMA journal_mode=WAL")
        c.execute("PRAGMA wal_autocheckpoint=0")
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", rows)
        c.commit()
        c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", wal_rows)
        c.commit()
        self.assertGreater(os.path.getsize(self.dbp + "-wal"), 0, "fixture: the WAL must hold the later rows")
        self.c = c

    def resolve(self, a, b, live=None, now=None):
        k = ("7", INC)
        res, diag = RS.resolve([k], F.DATE, D0, D0 + 86400, self.f.state, self.f.out, live or {}, INC, [(EP, EP)],
                               spans={k: (a, b)}, now=D0 + 5000 if now is None else now)
        return res[k], diag

    def leftovers(self):
        return glob.glob(os.path.join(os.path.dirname(self.f.out), ".ctxstore-tmp", "*"))

    def test_wal_row_after_confirms_role(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        (r, src, note), diag = self.resolve(D0 + 3000, D0 + 3000)
        self.assertEqual(r, "worker", "%s | %s" % (note, diag))

    def test_fold_files_the_day_under_the_role(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        self.f.set_rows([7], ts=D0 + 3000)
        self.f.live = []                                   # no roster: only the screen lines can say it
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        self.assertTrue(os.path.isfile(os.path.join(self.f.out, "worker", F.DATE + ".md")),
                        "not filed under worker: %s" % self.f.files_under(self.f.out))
        self.assertFalse(os.path.exists(os.path.join(self.f.out, "_role-unknown")))

    def test_newest_line_seen_is_reported(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        _r, diag = self.resolve(D0 + 3000, D0 + 3000)
        self.assertEqual(diag.get("transcripts_newest"), D0 + 4000, diag)

    def test_changed_during_copy_is_refused(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        real, calls = getattr(RS, "_CLONE", None), []
        if real is None:
            self.fail("no copy step: the view reads the main file only")

        def moving(src, dst):                            # the 'daemon' writes the db while it is being copied
            real(src, dst)
            if src == self.dbp:
                calls.append(src)
                st = os.stat(src)
                os.utime(src, ns=(st.st_atime_ns, st.st_mtime_ns + 1000))
        RS._CLONE = moving
        (r, src, note), diag = self.resolve(D0 + 3000, D0 + 3000)
        self.assertGreaterEqual(len(calls), 1, "the copy was never attempted")
        self.assertIsNone(r, note)
        self.assertIn("changed while", diag["transcripts"])
        self.assertEqual(self.leftovers(), [])

    def test_control_daemon_files_untouched_and_no_copy_left(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        before = {n: ident(self.dbp + n) for n in NAMES}
        self.resolve(D0 + 3000, D0 + 3000)
        after = {n: ident(self.dbp + n) for n in NAMES}
        self.assertEqual(before, after)
        self.assertEqual(self.leftovers(), [])

    def test_control_corrupt_copy_gives_unknown(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        real = getattr(RS, "_CLONE", None)

        def broken(src, dst):
            real(src, dst)
            if dst.endswith(".db"):
                with open(dst, "r+b") as fh:                # our copy only: the header is no longer SQLite's
                    fh.write(b"not a database at all...")
        if real is not None:
            RS._CLONE = broken
        (r, src, note), diag = self.resolve(D0 + 3000, D0 + 3000)
        self.assertIsNone(r, "%s | %s" % (note, diag))
        self.assertEqual(self.leftovers(), [])

    def test_control_codex_role_wal_never_worker(self):
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 90, 7, "worker-2")])
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker-2", "enqueued_at": D0 + 90}], fh)
        for live in ({}, {"7": "worker-2"}, {"7": "worker"}):
            (r, src, note), diag = self.resolve(D0 + 100, D0 + 100, live=live)
            self.assertIn(r, (None, "worker-2"), "live=%s: %s %s" % (live, r, note))

    # -- R1 pins (FIX 1b): branches the tests above do not tell apart -------------------------------------------------
    def test_pin_refused_copy_keeps_the_main_file_answer(self):
        """A refused copy falls back to the FIX 1 reader (immutable main file), not to 'no transcripts at all'."""
        self.db([(1, D0 + 10, 7, "worker"), (2, D0 + 50, 7, "worker")], [(3, D0 + 4000, 7, "worker")])
        real = RS._CLONE

        def moving(src, dst):
            real(src, dst)
            if src == self.dbp:
                st = os.stat(src)
                os.utime(src, ns=(st.st_atime_ns, st.st_mtime_ns + 1000))
        RS._CLONE = moving
        (r, src, note), diag = self.resolve(D0 + 20, D0 + 20)
        self.assertIn("copy refused", diag["transcripts"])
        self.assertEqual(r, "worker", note)

    def test_pin_wal_restart_while_copying_refused(self):
        """Only the WAL header changes (a restart: new salts) while the db keeps its stamp - the copy is refused."""
        self.db([(1, D0 + 10, 7, "worker")], [(2, D0 + 4000, 7, "worker")])
        wal = self.dbp + "-wal"
        with open(wal, "rb") as fh:
            orig = fh.read(32)
        real, flips = RS._CLONE, []

        def restart(src, dst):
            real(src, dst)
            if src == self.dbp:                              # after the db clone, before the second reading
                with open(wal, "r+b") as fh:
                    fh.seek(16)
                    cur = fh.read(8)
                    fh.seek(16)
                    fh.write(bytes(b ^ 0xFF for b in cur))
                flips.append(1)
        RS._CLONE = restart
        try:
            (r, src, note), diag = self.resolve(D0 + 3000, D0 + 3000)
        finally:
            with open(wal, "r+b") as fh:                    # the fixture's writer still holds this WAL
                fh.write(orig)
        self.assertTrue(flips)
        self.assertIn("changed while", diag["transcripts"])
        self.assertIsNone(r, note)


if __name__ == "__main__":
    unittest.main()
