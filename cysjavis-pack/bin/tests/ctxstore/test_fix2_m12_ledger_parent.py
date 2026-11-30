"""FIX 2 / M12 (site S2) - the ledger the lane check validated is the ledger the fold reads (reviewer-codex r3, case
ledger-parent-change).

Codex's case, copied from ~/.cys/state/reviewer-codex/ctxstore-check-dept-5/r3-20261122T203634Z/fix_regressions.py
source_parent(): the ledger's folder (~/.cys/state) is renamed away and replaced by a link to another folder holding a
ledger of the same name whose row says [OTHER-DEPARTMENT]. Codex swaps it right before the SECOND open of the primary
ledger (at 7f51bd2 lane_of_ledger checks it and closes the handle, resolve opens the same PATH again): the reopen reaches
the other ledger and its label enters the fold's output. Must hold: that label is in no file the fold writes and not in
its stdout; the primary ledger is opened ONCE (the validated handle is the one read).
A second boundary, same claim: the swap lands between the ledger check and the end of resolve (the out-root check),
where no reopen is needed to reach it - the rotated part (.1) and every later read must not go through the swapped name.
The harness uses the repo fixture (tests/fix1_fixture.py) instead of codex's review_checks.py.
Run: python3 -I -B tests/test_fix2_m12_ledger_parent.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")
LK = FD.LK                                           # the lane_key module fold_daily itself uses
D0 = F.D0
LABEL = "[OTHER-DEPARTMENT]"


class LedgerParent(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("m12")
        self.saved = LK._bind, LK.check_out
        with open(os.path.join(self.f.state, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 90}], fh)
        self.sd = os.path.dirname(self.f.ledger)            # ~/.cys/state of the fake home
        self.other_sd = os.path.join(self.f.other, "state")
        os.makedirs(self.other_sd)
        with open(os.path.join(self.other_sd, os.path.basename(self.f.ledger)), "w") as fh:
            fh.write(json.dumps({"surface": "7", "ts_epoch": D0 + 100, "origin": "queue",
                                 "preview": LABEL + " fixture", "sha256": "b" * 64}) + "\n")
        self.swapped = []

    def tearDown(self):
        LK._bind, LK.check_out = self.saved
        if self.swapped and os.path.islink(self.sd):        # put the fake home back so close() removes everything
            os.unlink(self.sd)
            os.rename(self.sd + "-validated", self.sd)
        self.f.close()

    def swap(self):
        os.rename(self.sd, self.sd + "-validated")
        os.symlink(self.other_sd, self.sd)
        self.swapped.append(1)

    def label_seen(self, out):
        hits = []
        for n in self.f.files_under(self.f.out):
            q = os.path.join(self.f.out, n)
            if os.path.isfile(q):
                with open(q, encoding="utf-8", errors="replace") as fh:
                    if LABEL in fh.read():
                        hits.append(n)
        return hits + (["<stdout>"] if LABEL in out else [])

    def test_ledger_parent_change_at_the_reopen(self):
        """Codex's boundary: the folder is swapped right before the second open of the primary ledger."""
        real, primary = LK._bind, []

        def bind(p, *a, **kw):
            if str(p) == self.f.ledger:
                primary.append(1)
                if len(primary) == 2:
                    self.swap()
            return real(p, *a, **kw)
        LK._bind = bind
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(self.label_seen(out), [], "the other ledger's label entered the output (rc %s)" % rc)
        self.assertEqual(len(primary), 1, "the primary ledger was opened %d times - the validated handle is not "
                         "the one read (rc %s)" % (len(primary), rc))

    def test_ledger_parent_change_after_the_check(self):
        """The folder is swapped after the ledger check, before resolve ends (at the out-root check)."""
        real = LK.check_out

        def check_out(*a, **kw):
            if not self.swapped:
                self.swap()
            return real(*a, **kw)
        LK.check_out = check_out
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(len(self.swapped), 1, "fixture: the swap never ran (rc %s): %s" % (rc, err))
        self.assertEqual(self.label_seen(out), [], "the other ledger's label entered the output (rc %s)" % rc)

    def test_control_no_swap(self):
        rc, out, err = self.f.run(FD, ["--date", F.DATE, "--json"])
        self.assertEqual(rc, 0, err)
        self.assertEqual(self.label_seen(out), [])
        self.assertTrue(os.path.isfile(os.path.join(self.f.out, "worker", F.DATE + ".md")),
                        "control: the own lane's day was not filed: %s" % self.f.files_under(self.f.out))


if __name__ == "__main__":
    unittest.main(verbosity=2)
