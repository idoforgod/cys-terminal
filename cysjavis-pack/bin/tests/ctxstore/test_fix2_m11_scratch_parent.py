"""FIX 2 / M11 (sites S1 + S7) - the transcript copy never lands outside the lane's store (reviewer-codex r3, case
copy-parent-change).

Codex's case, copied from ~/.cys/state/reviewer-codex/ctxstore-check-dept-5/r3-20261122T203634Z/fix_regressions.py
scratch_parent(): transcripts.db with a row in its WAL (so the fold copies db + -wal + -shm), queue evidence for seat 7;
right when the fold asks for its scratch folder, the store root's PARENT (<pack>/round) is renamed away and replaced by a
link to another department's folder. At 7f51bd2 _scratch re-opened dirname(store root) by name, so .ctxstore-tmp and
the three copies were made in the other department's folder (codex: outside_store true, outside_entries
['.ctxstore-tmp']). Must hold: no file or folder - not even a transient one - is made below the other department's
folder, every copy lands below the lane's own (renamed) round folder, and no copy folder is left behind.
The harness here uses the repo fixture (tests/fix1_fixture.py) instead of codex's review_checks.py; the swap, the
boundary (the scratch step) and the claim are codex's.
Run: python3 -I -B tests/test_fix2_m11_scratch_parent.py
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
RS = FD.RS                                           # the role_source module fold_daily itself uses
D0 = F.D0


class ScratchParent(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m11")
        self.c = None
        self.saved = RS._scratch, RS._CLONE

    def tearDown(self):
        RS._scratch, RS._CLONE = self.saved
        if self.c is not None:
            self.c.close()
        self.f.close()

    def db_with_wal_row(self):
        p = os.path.join(self.f.state, "transcripts.db")
        c = sqlite3.connect(p)
        c.execute("PRAGMA journal_mode=WAL")
        c.execute("PRAGMA wal_autocheckpoint=0")
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (1, D0 + 10, 7, "worker"))
        c.commit()
        c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, D0 + 4000, 7, "worker"))
        c.commit()
        self.assertGreater(os.path.getsize(p + "-wal"), 0, "fixture: the WAL must hold a row so the fold copies")
        self.c = c
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 90}], fh)

    def test_copy_parent_change_writes_nothing_outside(self):
        self.db_with_wal_row()
        rnd = os.path.dirname(self.f.out)                  # <pack>/round - the store root's parent
        moved = rnd + "-validated"
        other = os.path.realpath(self.f.other)
        real_scratch, real_clone = RS._scratch, RS._CLONE
        swaps, copies = [], []

        def scratch(root):                                 # codex: swap the parent right when scratch is asked for
            os.rename(rnd, moved)
            os.symlink(self.f.other, rnd)
            swaps.append(1)
            return real_scratch(root)

        def clone(src, dst):
            real_clone(src, dst)
            copies.append(os.path.realpath(dst))

        RS._scratch, RS._CLONE = scratch, clone
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(len(swaps), 1, "fixture: the scratch step was never reached (rc %s): %s" % (rc, err))
        outside = [p for p in copies if p == other or p.startswith(other + os.sep)]
        self.assertEqual(outside, [], "copies landed in the other department's folder (rc %s)" % rc)
        self.assertEqual(self.f.files_under(self.f.other), [],
                         "something was made below the other department's folder (rc %s)" % rc)
        inside = [p for p in copies if p.startswith(os.path.realpath(moved) + os.sep)]
        self.assertEqual(inside, copies, "a copy landed neither inside nor outside the lane's round folder: %s" % copies)
        self.assertEqual(glob.glob(os.path.join(moved, ".ctxstore-tmp", "*")), [], "a copy folder was left behind")


    # -- the head's Q1: sqlite opens the copy by path, so its names must be the files cloned into the held folder -----
    def resolve_direct(self):
        k = ("7", F.INC)
        res, diag = RS.resolve([k], F.DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, F.INC, [(F.EP, F.EP)],
                               spans={k: (D0 + 3000, D0 + 3000)}, now=D0 + 5000)
        return res[k], diag

    def swap_in_foreign_copy(self, path):
        """Replace the copy file at `path` (by name) with a different database that says worker-2 for seat 7."""
        alt = path + ".foreign"
        c = sqlite3.connect(alt)
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", [(1, D0 + 10, 7, "worker-2"), (2, D0 + 4000, 7, "worker-2")])
        c.commit()
        c.close()
        os.rename(alt, path)

    def test_pin_copy_name_replaced_before_connect_is_refused(self):
        self.db_with_wal_row()
        real = RS.sqlite3.connect
        hit = []

        def connect(database, *a, **kw):
            if "ctxstore-tview-" in database and not hit:
                path = database[len("file:"):].split("?", 1)[0]
                hit.append(path)                         # first: the foreign db below is made with connect too
                self.swap_in_foreign_copy(path)
            return real(database, *a, **kw)
        RS.sqlite3.connect = connect
        try:
            (r, src, note), diag = self.resolve_direct()
        finally:
            RS.sqlite3.connect = real
        self.assertEqual(len(hit), 1, "fixture: the copy was never connected")
        self.assertIn("not the file cloned", diag["transcripts"])
        self.assertNotEqual(r, "worker-2", note)

    def test_pin_copy_name_replaced_after_reads_discards_the_transcripts(self):
        self.db_with_wal_row()
        real = RS.transcripts_obs
        hit = []

        def obs(view, *a, **kw):
            out = real(view, *a, **kw)
            if view.copy_path and not hit:
                self.swap_in_foreign_copy(view.copy_path)
                hit.append(view.copy_path)
            return out
        RS.transcripts_obs = obs
        try:
            (r, src, note), diag = self.resolve_direct()
        finally:
            RS.transcripts_obs = real
        self.assertEqual(len(hit), 1, "fixture: the copy was never read")
        self.assertIn("copy discarded", diag["transcripts"])
        self.assertIn("no transcripts used", diag["transcripts"])
        self.assertNotIn("transcripts", src, "a transcript observation was used after the copy was discarded: %s" % note)

if __name__ == "__main__":
    unittest.main(verbosity=2)
