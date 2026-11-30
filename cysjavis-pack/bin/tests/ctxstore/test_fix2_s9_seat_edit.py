"""FIX 2 / site S9 - a seat's edit made while the fold rewrites its daily record is never lost (head's ruling: CHANGE).

fold_daily reads every existing record first (read_seat_sections: the sections a seat wrote are kept) and replaces each
record later (atomic_write). A seat that writes its "## 2." section between those two steps: at 270865e the replace
drops that edit - it is in no file. Natural concurrency (the bar): it must survive. Must hold: the seat's edit is the
live record afterwards (the fold does not overwrite what it did not read), the fold says so (stderr and its JSON
report), and nothing the fold made is deleted (its own new text is kept under a name that is not a record).
Control: without a seat edit the second fold rewrites the record as before.
Run: python3 -I -B tests/test_fix2_s9_seat_edit.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
D0 = F.D0
MARK = "SEAT-EDIT-WRITTEN-DURING-THE-FOLD"


class SeatEdit(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("s9")
        self.saved = FD.read_seat_sections
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 90}], fh)
        self.rec = os.path.join(self.f.out, "worker", F.DATE + ".md")

    def tearDown(self):
        FD.read_seat_sections = self.saved
        self.f.close()

    def fold(self):
        return self.f.run(FD, ["--date", F.DATE, "--json"])

    def seat_edit(self):
        """The seat writes its why-section in place (the record's own inode, as an editor that truncates and writes)."""
        with open(self.rec, encoding="utf-8") as fh:
            t = fh.read()
        i = t.index("## 2.")
        j = t.index("\n", i)
        with open(self.rec, "w", encoding="utf-8") as fh:
            fh.write(t[:j + 1] + MARK + "\n" + t[j + 1:])

    def test_seat_edit_between_read_and_replace_survives(self):
        rc, out, err = self.fold()
        self.assertEqual(rc, 0, err)
        self.assertTrue(os.path.isfile(self.rec), "fixture: the first fold did not file the record")
        real, hit = FD.read_seat_sections, []

        def read(path):                              # the fold reads every record before it writes any
            got = real(path)
            if path == self.rec and not hit:
                self.seat_edit()                     # right after the fold read the record, before it replaces it
                hit.append(1)
            return got
        FD.read_seat_sections = read
        rc, out, err = self.fold()
        self.assertEqual(len(hit), 1, "fixture: the record was never read by the fold (rc %s): %s" % (rc, err))
        with open(self.rec, encoding="utf-8") as fh:
            live = fh.read()
        self.assertIn(MARK, live, "the seat's edit is not in the record after the fold (rc %s)" % rc)
        self.assertIn(self.rec, err, "the fold did not say which record it left as the seat wrote it")
        names = os.listdir(os.path.dirname(self.rec))
        self.assertEqual([n for n in names if n.endswith(".md")], [F.DATE + ".md"], "a second record appeared: %s" % names)
        self.assertEqual(len(names), 2, "the fold's own new text was not kept (or more was made): %s" % names)

    def test_control_without_an_edit_the_record_is_rewritten(self):
        rc, out, err = self.fold()
        self.assertEqual(rc, 0, err)
        before = os.stat(self.rec).st_ino
        rc, out, err = self.fold()
        self.assertEqual(rc, 0, err)
        self.assertNotEqual(os.stat(self.rec).st_ino, before, "control: the second fold did not rewrite the record")
        self.assertEqual(os.listdir(os.path.dirname(self.rec)), [F.DATE + ".md"], "control: something was left beside it")


if __name__ == "__main__":
    unittest.main(verbosity=2)
