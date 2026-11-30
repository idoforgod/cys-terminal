"""FIX 1 / M1 - output confinement holds for the REAL destination of every write (reviewer-codex BLOCK, major M1).

The RED cases are codex's own failing inputs (review_checks.py output_case / followup_checks.py aliases, derived),
rebuilt in worker-3's scratch. Each one plants a link or a second spelling and then runs the real entry point;
the stand-in other department's store must stay byte-for-byte unchanged, and a refusal must not exit 0.
Run: python3 -I -B tests/test_fix1_m1_confinement.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
FP = F.load("fold_period")
BG = F.load("backfill_guard")
LK = F.LK


class Confinement(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m1")
        # evidence that surface 7 was 'worker' at the delivery (a queue item before it + the roster after it), so the
        # fold aims at worker/ - since M3 a fold-time roster alone no longer names the role
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": F.D0 + 90}], fh)

    def tearDown(self):
        self.f.close()

    def assertOtherUntouched(self, extra=""):
        self.assertEqual(self.f.files_under(self.f.other), [], "a write reached the other store " + extra)

    def test_role_directory_link_refused(self):
        os.symlink(self.f.other, os.path.join(self.f.out, "worker"))
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertOtherUntouched(err)
        self.assertNotEqual(rc, 0, "a link out of the store must not end 0: %s" % err)

    def test_role_map_link_refused(self):
        os.symlink(self.f.other, os.path.join(self.f.out, "_role-map"))
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertOtherUntouched(err)
        self.assertNotEqual(rc, 0, err)

    def test_root_swapped_after_check_refused(self):
        def swap(k):
            os.rename(self.f.out, self.f.out + "-validated-original")
            os.symlink(self.f.other, self.f.out)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], after_resolve=swap)
        self.assertOtherUntouched(err)
        self.assertNotEqual(rc, 0, err)

    def test_planted_temp_link_cannot_overwrite(self):
        os.makedirs(os.path.join(self.f.out, "worker"))
        victim = os.path.join(self.f.h, "victim-only-copy.txt")
        with open(victim, "w") as fh:
            fh.write("OTHER DEPARTMENT ORIGINAL\n")
        planted = os.path.join(self.f.out, "worker", F.DATE + ".md.tmp")
        os.symlink(victim, planted)
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        with open(victim) as fh:
            self.assertEqual(fh.read(), "OTHER DEPARTMENT ORIGINAL\n", "the planted temp link was written through")
        self.assertTrue(os.path.islink(planted), "the planted link was renamed into the record")

    def test_final_file_link_is_not_read_or_written_through(self):
        os.makedirs(os.path.join(self.f.out, "worker"))
        victim = os.path.join(self.f.other, "their-daily.md")
        body = "# 업무 맥락 — worker · %s\n\n## 2. 왜\n\nOTHER DEPARTMENT WHY\n\n## 3. 바뀜\n" % F.DATE
        with open(victim, "w") as fh:
            fh.write(body)
        os.symlink(victim, os.path.join(self.f.out, "worker", F.DATE + ".md"))
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        with open(victim) as fh:
            self.assertEqual(fh.read(), body)
        self.assertNotEqual(rc, 0, "a record file that is a link to elsewhere must be refused: %s" % err)
        for d, _, files in os.walk(self.f.out):
            for n in files:
                p = os.path.join(d, n)
                if not os.path.islink(p):
                    with open(p, encoding="utf-8") as fh:
                        self.assertNotIn("OTHER DEPARTMENT WHY", fh.read(), "another department's text was folded in")

    def test_role_name_from_data_cannot_traverse(self):
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "../../../../other-department-store/escaped", "enqueued_at": F.D0 + 90}], fh)
        self.f.live = [{"surface_id": 7, "role": "../../../../other-department-store/escaped"}]
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertOtherUntouched(err)
        bad = [p for p in self.f.files_under(self.f.h) if "escaped" in p]
        self.assertEqual(bad, [], "a role name from the sources became a path: %s" % bad)

    def test_other_lane_in_other_letter_case_refused(self):
        lower = os.path.join(self.f.h, ".cys", "state", "run-dept-5", "dept-12", "CONTEXT")
        os.makedirs(lower)
        upper = lower.replace("/dept-12/", "/DEPT-12/")
        self.assertTrue(os.path.samefile(lower, upper))
        args = self.f.args()[:-1] + [upper]
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], args=args)
        self.assertEqual(self.f.files_under(lower), [], "the other lane's store was written: %s" % err)
        self.assertEqual(rc, LK.REFUSED_RC, err)
        self.assertIn("check=out", err)

    def test_other_lane_in_other_letter_case_refused_when_absent(self):
        upper = os.path.join(self.f.h, ".cys", "state", "run-dept-5", "DEPT-12", "CONTEXT")
        args = self.f.args()[:-1] + [upper]
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"], args=args)
        self.assertEqual(rc, LK.REFUSED_RC, err)
        self.assertFalse(os.path.exists(os.path.dirname(upper)))

    def test_derived_link_refused(self):
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        os.symlink(self.f.other, os.path.join(self.f.out, "_derived"))
        rc, out, err = self.f.run(FP, ["--unit", "week", "--date", F.DATE, "--json"])
        self.assertOtherUntouched(err)
        self.assertNotEqual(rc, 0, err)

    def test_backfill_temp_parent_link_refused(self):
        os.symlink(self.f.other, os.path.join(os.path.dirname(self.f.out), ".ctxstore-tmp"))
        rc, out, err = self.f.run(BG, ["--date", F.DATE, "--dry-isolated"])
        self.assertOtherUntouched(err)
        self.assertNotEqual(rc, 0, err)

    def test_own_lane_still_written(self):
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        written = [w["path"] for w in json.loads(out)["written"]]
        self.assertEqual(len(written), 1, written)
        self.assertTrue(written[0].startswith(self.f.out + os.sep) and os.path.isfile(written[0]), written)
        self.assertTrue(os.path.isfile(os.path.join(self.f.out, "_role-map", F.DATE + ".json")))
        self.assertOtherUntouched()


if __name__ == "__main__":
    unittest.main()
