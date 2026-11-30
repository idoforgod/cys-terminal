"""FIX 1 / M2 - every source is bound to the lane and what was validated is what is read (reviewer-codex BLOCK, major M2).

RED cases = codex's rotated-input (a .jsonl.1 link to another ledger was counted as dept-5) and changed-input (the
primary ledger swapped for a link after the lane check was folded), plus the same class on the epoch file and a
.jsonl.1 that is a second name (hard link) of another file. Control: an own rotated part is still read.
Run: python3 -I -B tests/test_fix1_m2_sources.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
LK = F.LK


def other_ledger(f, label):
    p = os.path.join(f.h, "other-ledger.jsonl")
    with open(p, "w") as fh:
        fh.write(json.dumps({"surface": "7", "ts_epoch": F.D0 + 200, "origin": "queue",
                             "preview": "[%s] fixture" % label}) + "\n")
    return p


def written_text(f):
    out = []
    for d, _, files in os.walk(f.out):
        for n in files:
            if n.endswith(".md") and not os.path.islink(os.path.join(d, n)):
                with open(os.path.join(d, n), encoding="utf-8") as fh:
                    out.append(fh.read())
    return "\n".join(out)


class Sources(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m2")

    def tearDown(self):
        self.f.close()

    def test_rotated_part_link_refused(self):
        os.symlink(other_ledger(self.f, "OTHER-LANE"), self.f.ledger + ".1")
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertNotIn("[OTHER-LANE]", written_text(self.f))
        self.assertEqual(rc, LK.REFUSED_RC, err)

    def test_rotated_part_second_name_refused(self):
        os.link(other_ledger(self.f, "OTHER-LANE"), self.f.ledger + ".1")
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertNotIn("[OTHER-LANE]", written_text(self.f))
        self.assertEqual(rc, LK.REFUSED_RC, err)

    def test_primary_swapped_after_check_refused(self):
        other = other_ledger(self.f, "CHANGED-LANE")

        def swap(k):
            os.rename(self.f.ledger, self.f.ledger + ".saved")
            os.symlink(other, self.f.ledger)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=swap)
        self.assertNotIn("[CHANGED-LANE]", written_text(self.f))
        self.assertEqual(rc, LK.REFUSED_RC, err)

    def test_epoch_link_refused(self):
        real = os.path.join(self.f.h, "epoch-elsewhere.json")
        os.rename(self.f.epoch, real)
        os.symlink(real, self.f.epoch)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, LK.REFUSED_RC, err)
        self.assertIn("check=epoch", err)
        self.assertEqual(self.f.files_under(self.f.out), [])

    def test_epoch_read_is_the_validated_one(self):
        def change(k):
            with open(self.f.epoch, "w") as fh:
                json.dump({"lane_class": "dept:dept-5", "socket": self.f.socket, "pid": 99999,
                           "daemon_epoch": F.EP}, fh)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=change)
        self.assertEqual(rc, 0, err)
        text = written_text(self.f)
        self.assertIn("pid 4242", text)
        self.assertNotIn("pid 99999", text)

    def test_own_rotated_part_is_read(self):
        self.f.set_rows([8], label="OWN-ROTATED", ts=F.D0 + 50, path=self.f.ledger + ".1")
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        self.assertIn("[OWN-ROTATED]", written_text(self.f))
        self.assertEqual(sum(w["deliveries"] for w in json.loads(out)["written"]), 2)


if __name__ == "__main__":
    unittest.main()
