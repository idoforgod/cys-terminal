"""Branch-level tests of lane_key: each check refuses on its own input, in a fake HOME under scratch.
The fake home is built from scratch files only (packs, ledger + epoch, a real unix socket, a plain file
named cys.sock); lane_key._home is pointed at it; the caller and daemon checks are stubbed per test.
Run: python3 -I -B tests/test_lane_key_units.py"""
import json
import os
import shutil
import socket
import sys
import tempfile
import types
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import lane_key as LK  # noqa: E402

SCR = os.path.join(os.path.expanduser("~"), ".cys", "state", "worker-3", "ctxstore", "scratch")


class FakeHome(object):
    def __init__(self):
        os.makedirs(SCR, exist_ok=True)
        self.h = os.path.realpath(tempfile.mkdtemp(prefix="fh-", dir=SCR))
        self.socks = []

    def lane(self, n, sock_kind="socket", lane_class=None, epoch_socket=None, pid=4242, started=1000.0):
        st = os.path.join(self.h, ".local", "state", "cys-dept-dept-%d" % n)
        os.makedirs(st, exist_ok=True)
        sp = os.path.join(st, "cys.sock")
        if sock_kind == "socket":
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.bind(sp)
            self.socks.append(s)
        else:
            open(sp, "w").close()
        pack = os.path.join(self.h, ".cys", "pack-dept-dept-%d" % n)
        os.makedirs(os.path.join(pack, "round"), exist_ok=True)
        sd = os.path.join(self.h, ".cys", "state")
        os.makedirs(sd, exist_ok=True)
        led = os.path.join(sd, "delivery-%s.jsonl" % LK.socket_key(sp))
        open(led, "w").close()
        with open(led[:-len(".jsonl")] + ".epoch.json", "w") as f:
            json.dump({"lane_class": lane_class or "dept:dept-%d" % n, "socket": epoch_socket or sp,
                       "pid": pid, "daemon_epoch": started}, f)
        return types.SimpleNamespace(ledger=led, pack=pack, socket=sp, out=os.path.join(pack, "round", "CONTEXT"))

    def close(self):
        for s in self.socks:
            s.close()
        shutil.rmtree(self.h)


class Units(unittest.TestCase):
    def setUp(self):
        self.fh = FakeHome()
        self._home, self._anc, self._dmn = LK._home, LK.ancestor_cysd, LK.daemon_started_at
        LK._home = lambda: self.fh.h
        LK.ancestor_cysd = lambda pid=None: 4242
        LK.daemon_started_at = lambda sock: ({"surfaces": []}, 1000.0)

    def tearDown(self):
        LK._home, LK.ancestor_cysd, LK.daemon_started_at = self._home, self._anc, self._dmn
        self.fh.close()

    def refused(self, a, check, word=None):
        with self.assertRaises(LK.LaneRefused) as cm:
            LK.resolve(a)
        self.assertEqual(cm.exception.check, check, cm.exception.reason)
        if word:
            self.assertIn(word, cm.exception.reason)

    def test_pass(self):
        a = self.fh.lane(5)
        k = LK.resolve(a)
        self.assertEqual(k.lane, "dept-5")

    def test_base_pack(self):
        a = self.fh.lane(5)
        a.pack = os.path.join(self.fh.h, ".cys", "pack")
        os.makedirs(a.pack)
        self.refused(a, "pack", "base pack")

    def test_pack_not_dept(self):
        a = self.fh.lane(5)
        a.pack = os.path.join(self.fh.h, ".cys", "pack-other")
        os.makedirs(a.pack)
        self.refused(a, "pack", "not ~/.cys/pack-dept-")

    def test_pack_missing(self):
        a = self.fh.lane(5)
        a.pack = os.path.join(self.fh.h, ".cys", "pack-dept-dept-9")
        self.refused(a, "pack", "no department lane pack")

    def test_socket_not_dept(self):
        a = self.fh.lane(5)
        base = os.path.join(self.fh.h, ".local", "state", "cys")
        os.makedirs(base)
        a.socket = os.path.join(base, "cys.sock")
        open(a.socket, "w").close()
        self.refused(a, "socket", "not a department daemon socket")

    def test_socket_bad_path(self):
        a = self.fh.lane(5)
        a.socket = os.path.join(self.fh.h, "cys.sock")
        open(a.socket, "w").close()
        self.refused(a, "socket", "is not ~/.local/state")

    def test_socket_not_a_socket(self):
        a = self.fh.lane(7, sock_kind="file")
        self.refused(a, "socket", "not a socket")

    def test_base_ledger(self):
        a = self.fh.lane(5)
        a.ledger = os.path.join(self.fh.h, ".cys", "state", "delivery-base.jsonl")
        open(a.ledger, "w").close()
        self.refused(a, "ledger", "BASE ledger")

    def test_ledger_not_of_socket(self):
        a = self.fh.lane(5)
        b = self.fh.lane(6)
        a.ledger = b.ledger
        self.refused(a, "ledger", "does not belong to socket")

    def test_ledger_outside_state(self):
        a = self.fh.lane(5)
        p = os.path.join(self.fh.h, os.path.basename(a.ledger))
        open(p, "w").close()
        a.ledger = p
        self.refused(a, "ledger", "not in ~/.cys/state")

    def test_epoch_lane_class(self):
        a = self.fh.lane(5, lane_class="base")
        self.refused(a, "epoch", "not a department lane")

    def test_epoch_socket(self):
        a = self.fh.lane(5, epoch_socket="/nowhere/cys.sock")
        self.refused(a, "epoch", "names socket")

    def test_agree(self):
        a = self.fh.lane(5)
        b = self.fh.lane(6)
        a.ledger, a.socket = b.ledger, b.socket
        self.refused(a, "agree", "different lanes")

    def test_out_desktop(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, "Desktop", "CYSjavis", "_context")
        self.refused(a, "out", "under ~/Desktop")

    def test_out_icloud(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, "Library", "Mobile Documents", "x-dept-5", "CONTEXT")
        self.refused(a, "out", "Mobile Documents")

    def test_out_pack_root(self):
        a = self.fh.lane(5)
        a.out = a.pack
        self.refused(a, "out", "pack root itself")

    def test_out_state_no_lane(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, ".cys", "state", "x", "CONTEXT")
        self.refused(a, "out", "no path component names lane")

    def test_out_state_other_lane(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, ".cys", "state", "run-dept-5", "dept-12", "CONTEXT")
        self.refused(a, "out", "another lane")

    def test_out_state_with_lane_passes(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, ".cys", "state", "w", "run-dept-5", "CONTEXT")
        self.assertEqual(LK.resolve(a).lane, "dept-5")

    def test_out_elsewhere(self):
        a = self.fh.lane(5)
        a.out = os.path.join(self.fh.h, "elsewhere-dept-5", "CONTEXT")
        self.refused(a, "out", "neither under the lane pack")

    def test_out_other_pack(self):
        a = self.fh.lane(5)
        b = self.fh.lane(6)
        a.out = b.out
        self.refused(a, "out", "neither under the lane pack")

    def test_caller_unprovable(self):
        a = self.fh.lane(5)
        LK.ancestor_cysd = lambda pid=None: None
        self.refused(a, "caller", "cannot be proven")

    def test_caller_other_lane(self):
        a = self.fh.lane(5)
        LK.ancestor_cysd = lambda pid=None: 777
        self.refused(a, "caller", "another lane")

    def test_daemon_mismatch(self):
        a = self.fh.lane(5)
        LK.daemon_started_at = lambda sock: ({}, 999.0)
        self.refused(a, "daemon", "started_at")

    def test_fold_daily_fails_closed_without_lane(self):
        import importlib.util as ilu
        spec = ilu.spec_from_file_location("fd_unconfigured", os.path.join(os.path.dirname(HERE), "fold_daily.py"))
        fd = ilu.module_from_spec(spec)
        spec.loader.exec_module(fd)
        for call in (fd.load_ledger, fd.read_epoch, fd.pack_dir, fd.live_roles):
            with self.subTest(call=call.__name__), self.assertRaises(RuntimeError):
                call()

    def test_required_args(self):
        import argparse
        ap = argparse.ArgumentParser()
        LK.add_lane_args(ap)
        for drop in ("--ledger", "--pack", "--socket", "--out"):
            argv = []
            for f in ("--ledger", "--pack", "--socket", "--out"):
                if f != drop:
                    argv += [f, "x"]
            with self.subTest(drop=drop), self.assertRaises(SystemExit):
                ap.parse_args(argv)


if __name__ == "__main__":
    unittest.main()
