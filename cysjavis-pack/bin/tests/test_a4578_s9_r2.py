#!/usr/bin/env python3
"""test_a4578_s9_r2 - A4578 slice S9, round 2 final fixes (head ruling HEAD-RULING-A4578-S9-R2-FINAL-684.md, ed85405d939ee204).

Both tests are red on 32e64f0e (the round-1 fix commit) and green after; the C (control) checks inside hold on both.
  F1-overlap  close first, then tell: the update that sets done="expired" (same arm, done unset) is true for exactly one
              caller and only that caller sends; a refused feed takes `done` back for the same arm.
  F3-row      a status row counts if it is a dict with a "role" key whose value is null or a string; a list row counts if it
              has 4 fields, the first is surface:N and the second starts with role=.
Rig: test_a4578_s9_r1.py (Mem / stand-in cys of test_a4578_s9_red.py, fake subprocess.run). In memory only.

Run from the worktree root: python3 -I -B cysjavis-pack/bin/tests/test_a4578_s9_r2.py -v   (rc 1 on any failure)
"""
import importlib.util
import json
import os
import time

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("s9r1_rig", os.path.join(HERE, "test_a4578_s9_r1.py"))
R1 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(R1)
Mem, _Base, quiet, fake_cys = R1.Mem, R1._Base, R1.quiet, R1.fake_cys


def _arm(mr, pid, epoch):
    os.makedirs(os.path.dirname(mr.m._onboard_path(mr.lane)), exist_ok=True)
    R1.RIG._write_json(mr.m._onboard_path(mr.lane), {"v": 1, "dept": "dept-90", "proposal_id": pid, "display": "r2",
                                                     "socket": mr.lane, "armed_epoch": epoch, "sent": {}, "tries": {},
                                                     "task": False})


class S9R2(_Base):

    def test_r2a_overlapping_expiry_is_told_once(self):
        """F1-overlap (codex r2). The heartbeat reaches the same arm's expiry while the watch's expiry feed is out.
        Red on 32e64f0e: both callers send (2 feeds for one arm), settle comes after the send."""
        mr = Mem(self)
        m = mr.m
        _arm(mr, "tp-P1", time.time() - m.ONBOARD_TTL_S - 60)
        feeds = []

        def feed(title, body, kind="formation"):
            feeds.append(title)
            if len(feeds) == 1:
                m._onboard_notify(mr.lane, "partial:lane-down")   # the second caller, while the first is sending
            return 0
        m._feed = feed
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        self.assertEqual((len(feeds), mr.rec().get("done")), (1, "expired"), "feeds %r" % feeds)

        _arm(mr, "tp-P2", time.time() - m.ONBOARD_TTL_S - 60)   # C: a refused feed takes `done` back; next tick sends once
        rcs, feeds2 = [1, 0], []
        m._feed = lambda title, body, kind="formation": (feeds2.append(title) or rcs.pop(0))
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        self.assertEqual((len(feeds2), mr.rec().get("done")), (1, None), "refused feed left the arm closed")
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        self.assertEqual((len(feeds2), mr.rec().get("done")), (2, "expired"))

    def test_r2b_only_well_formed_rows_count(self):
        """F3-row (codex r2). Red on 32e64f0e: a status row whose role is [] and a 4-field diagnostic with role= but no
        surface:N both read as 'confirmed empty' (set()) and would charge all five roles."""
        mr = Mem(self)
        m = mr.m
        ident = (0, json.dumps({"socket_path": mr.lane}))
        st = lambda rows: (0, json.dumps({"socket_path": mr.lane, "surfaces": rows}))   # noqa: E731
        fake_cys(m, {"status": st([{"surface_id": 1, "role": [], "exited": False}]), "identify": ident})
        self.want(m._live_roles(mr.lane) is None, "status row with role [] counted")
        fake_cys(m, {"status": (1, ""), "identify": ident, "list": (0, "error\trole=\tpid=?\tno daemon\n")})
        self.want(m._live_roles(mr.lane) is None, "list diagnostic without surface:N counted")
        fake_cys(m, {"status": st([{"surface_id": 1, "role": None, "exited": False}]), "identify": ident})
        self.want(m._live_roles(mr.lane) == set(), "C: a null-role bare shell is not a valid row")
        fake_cys(m, {"status": st([{"surface_id": 1, "role": "cso", "exited": False}, {"role": []}]), "identify": ident})
        self.want(m._live_roles(mr.lane) == {"cso"}, "C: one valid row beside a bad one not read")
        fake_cys(m, {"status": (1, ""), "identify": ident, "list": (0, "surface:7\trole=cso\tpid=1\texited=false\tt\t/\n")})
        self.want(m._live_roles(mr.lane) == {"cso"}, "C: a real list row not read")
        self.verdict()


if __name__ == "__main__":
    R1.unittest.main()
