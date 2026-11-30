"""FIX 2 / site S3 - the head's ruling: a STATIC check - a link anywhere on the pack or out-root path AT RESOLVE TIME must not
let the fold file anything under another department. Cases (each a link that exists before the fold starts):
  A  ~/.cys/pack-dept-dept-5 is a link to another lane's pack (pack-dept-dept-6)
  B  ~/.cys/pack-dept-dept-5/round is a link to pack-dept-dept-6/round (the out root's parent)
  D  --out ~/.cys/state/ctx-dept-5 is a link to pack-dept-dept-6/round/CONTEXT
Must hold: REFUSED (rc 9) and nothing made below the other lane's pack. Control E: --pack named through a link that
resolves to the lane's OWN pack files the day there (a link is judged by where it really leads, not refused for being one).
Run: python3 -I -B tests/test_fix2_s3_static_links.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
D0 = F.D0


class StaticLinks(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("s3")
        self.cys = os.path.dirname(self.f.pack)
        self.p6 = os.path.join(self.cys, "pack-dept-dept-6")
        os.makedirs(os.path.join(self.p6, "round", "CONTEXT"))
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 90}], fh)

    def tearDown(self):
        self.f.close()

    def run_fold(self, args=None):
        return self.f.run(FD, ["--date", F.DATE, "--json"], args=args)

    def other_lane_written(self):
        return [n for n in self.f.files_under(self.p6) if n not in ("round", os.path.join("round", "CONTEXT"))]

    def test_a_pack_is_a_link_to_another_lane(self):
        os.rename(self.f.pack, self.f.pack + "-real")
        os.symlink(self.p6, self.f.pack)
        rc, out, err = self.run_fold()
        self.assertEqual(rc, 9, out + err)
        self.assertEqual(self.other_lane_written(), [])

    def test_b_out_parent_is_a_link_to_another_lane(self):
        rnd = os.path.join(self.f.pack, "round")
        os.rename(rnd, rnd + "-real")
        os.symlink(os.path.join(self.p6, "round"), rnd)
        rc, out, err = self.run_fold()
        self.assertEqual(rc, 9, out + err)
        self.assertEqual(self.other_lane_written(), [])

    def test_d_out_under_state_is_a_link_to_another_lane(self):
        out = os.path.join(os.path.dirname(self.f.ledger), "ctx-dept-5")
        os.symlink(os.path.join(self.p6, "round", "CONTEXT"), out)
        a = self.f.args()
        a[a.index("--out") + 1] = out
        rc, o, err = self.run_fold(a)
        self.assertEqual(rc, 9, o + err)
        self.assertEqual(self.other_lane_written(), [])

    def test_e_control_pack_named_through_a_link_to_itself(self):
        alias = os.path.join(self.f.h, "alias-of-the-pack")
        os.symlink(self.f.pack, alias)
        a = self.f.args()
        a[a.index("--pack") + 1] = alias
        rc, out, err = self.run_fold(a)
        self.assertEqual(rc, 0, out + err)
        self.assertEqual(self.other_lane_written(), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
