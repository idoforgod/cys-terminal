#!/usr/bin/env python3
"""test_a4578_s9_r1 - A4578 slice S9, review round 1 fixes F1-F6 (head ruling HEAD-RULING-A4578-S9-R1-684.md, d6af39a26f648615).

Each test is red on 493f40ed (the S9 commit) and green after the fix commit, except the C (control) checks inside a test,
which hold on both. In memory only: the worktree script is loaded fresh per test, HOME / CYS_STATE_DIR / sockets are scratch
paths (the rig of test_a4578_s9_red.py), and every `cys` child either lands on that file's stand-in or on a fake run().

  F1 expiry settles only the record it read (proposal_id AND armed_epoch); registry unreadable = no send, no settle.
  F2 lane identity: POSIX compares realpath(expanduser()) of both; `cys identify` counts only with rc 0.
  F3 roster: confirmed empty = structured surfaces:[] only; a list fallback with no valid row, or a non-empty surfaces
     array with no valid row = unknown (None).
  F4 _onboard_status goes through the same lane check (another daemon's roster = None).
  F5 head-seat recheck unknown = no new-surface, no launch, no further launch this tick; final roster unknown =
     partial:lane-down, no feed, no HELD feed; attempts really made while the lane was verified stay.
  F6 the state event goes out only with an accepted feed.

Run from the worktree root: python3 -I -B cysjavis-pack/bin/tests/test_a4578_s9_r1.py -v   (rc 1 on any failure)
"""
import importlib.util
import json
import os
import subprocess
import sys
import time
import types
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("s9red_rig", os.path.join(HERE, "test_a4578_s9_red.py"))
RIG = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(RIG)
R, Mem, _Base, quiet, _status_obj, _read_rows = RIG.R, RIG.Mem, RIG._Base, RIG.quiet, RIG._status_obj, RIG._read_rows


def fake_cys(m, answers, log=None):
    """Replace the module's subprocess with one whose run() answers `cys <cmd>` from answers[cmd] = (rc, text)."""
    def run(argv, **kw):
        cmd = argv[1] if len(argv) > 1 else ""
        if log is not None:
            log.append(cmd)
        rc, out = answers.get(cmd, (127, ""))
        return subprocess.CompletedProcess(argv, rc, out if kw.get("text") else out.encode("utf-8"),
                                           "" if kw.get("text") else b"")
    m.subprocess = types.SimpleNamespace(run=run, TimeoutExpired=subprocess.TimeoutExpired)


class S9R1(_Base):

    def _arm(self, mr, pid, epoch):
        RIG._write_json(mr.m._onboard_path(mr.lane), {"v": 1, "dept": "dept-90", "proposal_id": pid, "display": "r1",
                                                      "socket": mr.lane, "armed_epoch": epoch, "sent": {},
                                                      "tries": {}, "task": False})

    def test_f1a_expiry_of_old_proposal_keeps_new_arm(self):
        """F1 (codex B1). P1 expired; while its expiry feed is out, P2 is armed. P2 must keep every field (done unset).
        Red on 493f40ed: 1479 reloads the current record and sets done=expired on P2."""
        mr = Mem(self)
        m = mr.m
        os.makedirs(os.path.dirname(m._onboard_path(mr.lane)), exist_ok=True)
        self._arm(mr, "tp-P1", time.time() - m.ONBOARD_TTL_S - 60)
        p2_epoch = time.time()

        def feed(title, body, kind="formation"):
            self._arm(mr, "tp-P2", p2_epoch)      # a second invocation re-arms while the P1 expiry is being sent
            return 0
        m._feed = feed
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        rec = mr.rec()
        self.assertEqual((rec.get("proposal_id"), rec.get("armed_epoch"), rec.get("done")), ("tp-P2", p2_epoch, None),
                         "the new arm was changed by the old expiry: %r" % rec)

    def test_f1b_expiry_with_unreadable_registry_sends_nothing(self):
        """F1. Registry unreadable (None) at expiry = no feed (ownership not confirmed). The arm still closes as expired:
        test_formation 14u pins 'no permanent leftover' (head asked: F1 'try at the next tick' vs 14u unchanged).
        Red on 493f40ed: 1474 'is not False' sends on None."""
        mr = Mem(self)
        m = mr.m
        os.makedirs(os.path.dirname(m._onboard_path(mr.lane)), exist_ok=True)
        self._arm(mr, "tp-P1", time.time() - m.ONBOARD_TTL_S - 60)
        feeds = []
        m._feed = lambda title, body, kind="formation": (feeds.append(title) or 0)
        m._onboard_registered = lambda rec: None
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        self.assertEqual((feeds, mr.rec().get("done")), ([], "expired"), "sent on an unreadable registry")
        self._arm(mr, "tp-P3", time.time() - m.ONBOARD_TTL_S - 60)
        m._onboard_registered = lambda rec: True          # C: confirmed ownership -> one expiry, settled
        with quiet():
            m._onboard_notify(mr.lane, "partial:lane-down")
        self.assertEqual((len(feeds), mr.rec().get("done")), (1, "expired"))

    @unittest.skipIf(os.name == "nt", "POSIX path identity")
    def test_f2a_symlink_and_tilde_spellings_are_the_same_lane(self):
        """F2 (codex M1, gemini M1). A symlinked parent and a '~' spelling name the same socket.
        Red on 493f40ed: 501 normcase(normpath) is lexical -> False -> a healthy lane reads as lane-down."""
        mr = Mem(self)
        m = mr.m
        real = os.path.join(mr.d, "real-state")
        os.makedirs(os.path.join(real, "cys-dept-9"))
        os.symlink(real, os.path.join(mr.d, "link-state"))
        canon = os.path.join(os.path.realpath(real), "cys-dept-9", "cys.sock")
        alias = os.path.join(mr.d, "link-state", "cys-dept-9", "cys.sock")
        self.want(m._from_lane(alias, {"socket_path": canon}, {}) is True, "symlink alias rejected")
        os.makedirs(os.path.join(mr.home, "st"))
        self.want(m._from_lane("~/st/cys.sock", {"socket_path": os.path.join(mr.home, "st", "cys.sock")}, {}) is True,
                  "'~' spelling rejected")
        self.want(m._from_lane(alias, {"socket_path": mr.base}, {}) is False, "C: another daemon accepted")
        self.verdict()

    def test_f2b_identify_counts_only_with_rc_0(self):
        """F2. `cys identify` that exits non-zero but prints the lane's socket_path is not an identity.
        Red on 493f40ed: 497 reads identify.stdout without its exit code."""
        mr = Mem(self)
        m = mr.m
        fake_cys(m, {"identify": (1, json.dumps({"socket_path": mr.lane}))})
        self.want(m._from_lane(mr.lane, {"surfaces": []}, {}) is False, "identify rc 1 accepted")
        fake_cys(m, {"identify": (0, json.dumps({"socket_path": mr.lane}))})
        self.want(m._from_lane(mr.lane, {"surfaces": []}, {}) is True, "C: identify rc 0 rejected")
        self.verdict()

    def test_f3_only_a_structured_empty_list_is_confirmed_empty(self):
        """F3 (codex M2). Red on 493f40ed: a surfaces array of malformed rows -> set(); a list fallback whose output has
        no valid row -> set(); both read as 'confirmed empty' and launch the whole team."""
        mr = Mem(self)
        m = mr.m
        ident = (0, json.dumps({"socket_path": mr.lane}))
        fake_cys(m, {"status": (0, json.dumps({"socket_path": mr.lane, "surfaces": [{}, {}]})), "identify": ident})
        self.want(m._live_roles(mr.lane) is None, "non-empty surfaces without a valid row -> not None")
        fake_cys(m, {"status": (1, ""), "list": (0, "error: daemon reply had no surfaces\n"), "identify": ident})
        self.want(m._live_roles(mr.lane) is None, "list fallback without a valid row -> not None")
        fake_cys(m, {"status": (0, json.dumps({"socket_path": mr.lane, "surfaces": []})), "identify": ident})
        self.want(m._live_roles(mr.lane) == set(), "C: structured surfaces:[] is not confirmed empty")
        fake_cys(m, {"status": (1, ""), "identify": ident,
                     "list": (0, "surface:1\trole=cso\tpid=1\texited=false\tt\t/\nsurface:2\trole=\tpid=2\texited=false\tt\t/\n")})
        self.want(m._live_roles(mr.lane) == {"cso"}, "C: valid list rows not read")
        fake_cys(m, {"status": (0, json.dumps({"socket_path": mr.lane, "surfaces": [{"surface_id": 1, "role": "",
                                                                                      "exited": False}]})),
                     "identify": ident})
        self.want(m._live_roles(mr.lane) == set(), "C: a valid bare-shell row is not confirmed empty")
        self.verdict()

    def test_f4_onboard_status_rejects_another_daemons_roster(self):
        """F4 (codex M3). The onboarding read of a lane accepts only that lane's answer.
        Red on 493f40ed: 1251-1263 return the base daemon's full roster as the lane's."""
        mr = Mem(self)
        m = mr.m
        full = dict(_status_obj(R), socket_path=mr.base)
        fake_cys(m, {"status": (0, json.dumps(full))})
        self.want(m._onboard_status(mr.lane) is None, "base roster accepted for the lane")
        fake_cys(m, {"status": (0, json.dumps(dict(full, socket_path=mr.lane)))})
        self.want(isinstance(m._onboard_status(mr.lane), dict), "C: the lane's own roster rejected")
        self.verdict()

    def _f5_tick(self, mr, live_seq, prev_attempts=None):
        m = mr.m
        reads, boots = [], []

        def live(socket=None, require_live_agent=True):
            reads.append(require_live_agent)
            v = live_seq[min(len(reads), len(live_seq)) - 1]
            return None if v is None else set(v)
        m._live_roles = live
        m._boot_node = lambda role, socket, cwd=None, timeout=200: (boots.append(role) or True, "stand-in")
        if prev_attempts:
            m._write_state(mr.lane, "partial:booting", "prev", [], attempts=prev_attempts)
        with quiet():
            state, _detail = m.ensure(socket=mr.lane, cwd=mr.home)
        calls = _read_rows(os.path.join(mr.d, "calls.jsonl"))
        return state, boots, [c for c in calls if c.get("cmd") == "new-surface"], mr.feed_calls(), \
            m._read_state_obj(mr.lane)

    def test_f5a_unknown_head_seat_recheck_stops_the_tick(self):
        """F5 (codex M4, gemini m1). The first roster misses master; the head-seat recheck and the final read are unknown.
        Red on 493f40ed: 826 new-surface on an unknown roster, boot_node for all five, final unknown -> partial:booting + feed."""
        mr = Mem(self)
        state, boots, ns, feeds, obj = self._f5_tick(mr, [set(R) - {"master"}, None])
        self.want(not ns, "new-surface on an unknown head-seat recheck: %r" % ns)
        self.want(boots == [], "launches after the unknown recheck: %r" % boots)
        self.want(state == "partial:lane-down", "state %r" % state)
        self.want(not feeds, "feed sent: %r" % feeds)
        self.want("master" not in (obj.get("attempts") or {}), "master charged without a launch: %r" % obj.get("attempts"))
        self.verdict()

    def test_f5b_final_unknown_keeps_real_attempts_and_tells_nothing(self):
        """F5. Master verified; cso, both reviewers launched; worker in cooldown (held); final roster unknown.
        Red on 493f40ed: final unknown -> live = booted -> partial published + HELD feed."""
        mr = Mem(self)
        now = time.time()
        state, boots, ns, feeds, obj = self._f5_tick(mr, [{"master"}, {"master"}, None],
                                                     {"worker": {"count": 1, "last_at": now}})
        att = obj.get("attempts") or {}
        self.want(state == "partial:lane-down", "state %r" % state)
        self.want(not feeds, "feed (state or HELD) sent: %r" % [f.get("title") for f in feeds])
        self.want(sorted(boots) == ["cso", "master", "reviewer-codex", "reviewer-gemini"], "C: launches %r" % boots)
        self.want(all(att.get(r, {}).get("count") == 1 for r in ("cso", "reviewer-gemini", "reviewer-codex", "worker")),
                  "real attempts lost: %r" % att)
        self.want(not obj.get("held") and obj.get("announced") == "", "held/announced: %r" % obj)
        self.verdict()

    def test_f6_event_only_with_an_accepted_feed(self):
        """F6 (codex M5). A refused feed sends no event; the accepted retry sends exactly one.
        Red on 493f40ed: 1622-1624 emit the event before looking at the feed's exit code."""
        mr = Mem(self)
        m = mr.m
        evts, rcs = [], [1, 0]
        m._emit_evt = lambda evt, fields: evts.append(evt)
        m._feed_for_state = lambda state, detail=None: rcs.pop(0)
        with quiet():
            first = m._surface(mr.lane, "complete", "partial:booting")
            second = m._surface(mr.lane, "complete", "partial:booting")
        self.assertEqual((first, second, len(evts)), (False, True, 1), "events %r" % evts)


if __name__ == "__main__":
    unittest.main()
