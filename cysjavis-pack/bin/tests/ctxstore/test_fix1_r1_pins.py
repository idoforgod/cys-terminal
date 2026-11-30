"""FIX 1 / R1 - pins for four branches the FIX 1 mutation run showed untested (runs/fix1-mutants-257ffd3.tsv):
  M2d  a rotated part that APPEARS after the lane check is refused, not silently skipped (lane_key.bound_ledgers)
  M3b  two roles at the same instant before the deliveries give unknown, not one of them (role_source.decide)
  M3d  a different role seen after the deliveries gives unknown - when it changed is not known (role_source.decide)
  M5e  an undo keeps our revision when something wrote into it meanwhile; it is never deleted (settings_writer._undo)
The code already does each of these at 257ffd3; each test is shown to fail under its mutant (report, FIX 1 R1).
Run: python3 -I -B tests/test_fix1_r1_pins.py
"""
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import unittest
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402
FD = F.load("fold_daily")
RS = F.load("role_source")
W = F.load("settings_writer")
LK = F.LK
D0, EP, INC = F.D0, F.EP, F.INC
SCR = os.path.join(os.path.expanduser("~"), ".cys", "state", "worker-3", "ctxstore", "scratch")


class Pins(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("r1")

    def tearDown(self):
        self.f.close()

    def db(self, rows):
        c = sqlite3.connect(os.path.join(self.f.state, "transcripts.db"))
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", rows)
        c.commit()
        c.close()

    def role(self):
        res, _diag = RS.resolve([("7", INC)], F.DATE, D0, D0 + 86400, self.f.state, self.f.out, {}, INC, [(EP, EP)],
                                spans={("7", INC): (D0 + 100, D0 + 100)}, now=D0 + 3000)
        return res[("7", INC)]

    def test_m2d_rotated_part_appearing_after_check_refused(self):
        def appear(k):
            with open(self.f.ledger + ".1", "w") as fh:
                fh.write(json.dumps({"surface": "7", "ts_epoch": D0 + 150, "origin": "queue",
                                     "preview": "[LATE-PART] fixture"}) + "\n")
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=appear)
        self.assertEqual(rc, LK.REFUSED_RC, "a .jsonl.1 that appeared after the check was not refused: %s" % err)
        self.assertIn("appeared after the lane check", err)

    def test_m3b_two_roles_at_one_instant_unknown(self):
        self.db([(1, D0 + 50, 7, "worker")])
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker-2", "enqueued_at": D0 + 50}], fh)
        r, src, note = self.role()
        self.assertIsNone(r, note)
        self.assertIn("same moment", note)

    def test_m3d_other_role_after_the_deliveries_unknown(self):
        self.db([(1, D0 + 50, 7, "worker"), (2, D0 + 150, 7, "worker-2")])
        r, src, note = self.role()
        self.assertIsNone(r, note)


class UndoKeeps(unittest.TestCase):
    def setUp(self):
        os.makedirs(SCR, exist_ok=True)
        self.d = tempfile.mkdtemp(prefix="r1-dept-5-", dir=SCR)
        self.p = os.path.join(self.d, "settings.json")
        with open(self.p, "wb") as fh:
            fh.write(b'{"env": {"fixture": "old"}}')
        self.h = None

    def tearDown(self):
        if self.h is not None:
            self.h.close()
        shutil.rmtree(self.d)

    def test_m5e_revision_written_into_ours_after_undo_is_kept(self):
        real, n = W._swap, [0]

        def swap(a, b):
            n[0] += 1
            if n[0] == 1:                                     # another writer lands before our swap -> undo follows
                with open(self.p, "wb") as fh:
                    fh.write(b'{"env": {"fixture": "theirs"}}')
            real(a, b)
            if n[0] == 1:                                     # a third writer holds our revision open ...
                self.h = open(self.p, "ab")
            if n[0] == 2:                                     # ... and appends after the undo swapped it away
                self.h.write(b"LATE-WRITE")
                self.h.flush()
        W._swap = swap
        try:
            try:
                W.register_session_start_hook(self.p, "/fixture/hook.sh")
                status = "written"
            except Exception as e:
                status = type(e).__name__
        finally:
            W._swap = real
        self.assertEqual(n[0], 2, "fixture: the undo swap did not run")
        self.assertEqual(status, "ChangedUnderneath")
        with open(self.p, "rb") as fh:
            self.assertEqual(fh.read(), b'{"env": {"fixture": "theirs"}}', "their revision is not the settings file")
        kept = []
        for name in os.listdir(self.d):
            with open(os.path.join(self.d, name), "rb") as fh:
                if b"LATE-WRITE" in fh.read():
                    kept.append(name)
        self.assertEqual(len(kept), 1, "the revision written into ours after the undo was deleted: %s" % os.listdir(self.d))


if __name__ == "__main__":
    unittest.main()
