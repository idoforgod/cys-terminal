"""FIX 2 / site S4 - the lane's state folder is bound once at resolve (head's ruling: CHANGE - a daemon restart replaces it).

The role sources (transcripts.db, acl grants, queue files) live in the folder of the lane key's socket. At 270865e that
folder is only a string: every read opens dirname(socket)/<file> by name, so a folder put under that name after the lane
check (a restart writes a new one) is where the roles come from. Here the folder is replaced right after resolve by one
whose queue file names seat 7 as OTHER-ROLE. Must hold: no record is filed under OTHER-ROLE and the role used is the
one of the folder the lane key validated (worker). No live roster (the roles come from the files only).
Run: python3 -I -B tests/test_fix2_s4_state_folder.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
D0 = F.D0


class StateFolder(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("s4")
        self.f.live = []
        self.queue(self.f.state, "worker")
        self.other = os.path.join(self.f.other, "state-of-another-life")
        os.makedirs(self.other)
        self.queue(self.other, "OTHER-ROLE")
        self.moved = []

    def tearDown(self):
        if self.moved:                                      # the socket lives in the moved folder: put it back
            os.rename(self.f.state, self.other + "-was-under-the-name")
            os.rename(self.f.state + "-validated", self.f.state)
        self.f.close()

    @staticmethod
    def queue(folder, role):
        with open(os.path.join(folder, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": role, "enqueued_at": D0 + 90},      # before the delivery (D0+100)
                       {"surface_id": 7, "role": role, "enqueued_at": D0 + 200}], fh)    # and after it: decide() names it

    def test_state_folder_replaced_after_resolve(self):
        def after(key):
            os.rename(self.f.state, self.f.state + "-validated")
            os.rename(self.other, self.f.state)
            self.moved.append(1)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=after)
        self.assertEqual(len(self.moved), 1, "fixture: resolve never finished (rc %s): %s" % (rc, err))
        files = self.f.files_under(self.f.out)
        self.assertFalse(any(n.startswith("OTHER-ROLE") for n in files),
                         "a record was filed under the other folder's role (rc %s): %s" % (rc, files))
        self.assertNotIn("OTHER-ROLE", out)
        self.assertIn(os.path.join("worker", F.DATE + ".md"), files, "rc %s: %s | %s" % (rc, files, err))

    @staticmethod
    def db(folder, role):
        """transcripts.db with an empty WAL (checkpointed), so the fold reads the main file immutable BY PATH."""
        import sqlite3
        c = sqlite3.connect(os.path.join(folder, "transcripts.db"))
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL, surface_id INTEGER, role TEXT)")
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", [(1, D0 + 10, 7, role), (2, D0 + 4000, 7, role)])
        c.commit()
        c.close()

    def test_pin_immutable_db_read_by_path_is_proved_against_the_held_folder(self):
        """The main file is opened by sqlite BY PATH; after the swap that path leads to the other folder's db (OTHER-ROLE
        in every line). The identity proof against the held folder's file refuses it: no OTHER-ROLE anywhere."""
        self.db(self.f.state, "worker")
        self.db(self.other, "OTHER-ROLE")

        def after(key):
            os.rename(self.f.state, self.f.state + "-validated")
            os.rename(self.other, self.f.state)
            self.moved.append(1)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=after)
        self.assertEqual(len(self.moved), 1, "fixture: resolve never finished (rc %s): %s" % (rc, err))
        files = self.f.files_under(self.f.out)
        self.assertFalse(any(n.startswith("OTHER-ROLE") for n in files), "rc %s: %s" % (rc, files))
        self.assertNotIn("OTHER-ROLE", out)
        self.assertIn("not the file cloned", out + err, "the proof did not run: %s" % out[-600:])

    def test_control_no_replacement(self):
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        self.assertIn(os.path.join("worker", F.DATE + ".md"), self.f.files_under(self.f.out))


if __name__ == "__main__":
    unittest.main(verbosity=2)
