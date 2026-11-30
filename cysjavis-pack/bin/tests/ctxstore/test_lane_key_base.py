#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_lane_key_base.py - the base lane is a lane of its own (unit 20, design 3.8).

WHY: the department copy refused the base lane outright (MAJ-4: a department fold of the base ledger). In the product
a single-lane install keeps its store in the base pack, and the base daemon runs the company fold - so base must be
ACCEPTED for a base caller and still REFUSED whenever any one name belongs to another lane.
The ledger name follows the product's own rule (javis_lane.lane_key - one owner, no copy): a test here pins parity.
"""
import json
import os
import shutil
import socket
import sys
import tempfile
import types
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(BIN, "ctxstore"))
sys.path.insert(0, BIN)
import lane_key as LK  # noqa: E402
import javis_lane  # noqa: E402


class Home(object):
    """A fake home with the base lane and dept-5 (short root: a unix socket path is limited to 104 bytes)."""

    def __init__(self):
        self.h = os.path.realpath(tempfile.mkdtemp(prefix="lkb-", dir="/tmp"))
        self.socks = []
        self.sd = os.path.join(self.h, ".cys", "state")
        os.makedirs(self.sd)

    def lane(self, kind, lane_class=None, pid=4242, started=1000.0):
        st = os.path.join(self.h, ".local", "state", "cys" if kind == "base" else "cys-dept-" + kind)
        os.makedirs(st)
        sp = os.path.join(st, "cys.sock")
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.bind(sp)
        self.socks.append(s)
        pack = os.path.join(self.h, ".cys", "pack" if kind == "base" else "pack-dept-" + kind)
        os.makedirs(os.path.join(pack, "round"))
        led = os.path.join(self.sd, "delivery-%s.jsonl" % javis_lane.lane_key(sp))
        open(led, "w").close()
        with open(led[:-len(".jsonl")] + ".epoch.json", "w") as f:
            json.dump({"lane_class": lane_class or ("base" if kind == "base" else "dept:" + kind), "socket": sp,
                       "pid": pid, "daemon_epoch": started}, f)
        return types.SimpleNamespace(ledger=led, pack=pack, socket=sp, out=os.path.join(pack, "round", "CONTEXT"))

    def close(self):
        for s in self.socks:
            s.close()
        shutil.rmtree(self.h)


class Base(unittest.TestCase):
    def setUp(self):
        self.fh = Home()
        self.saved = LK._home, LK.ancestor_cysd, LK.daemon_started_at
        LK._home = lambda: self.fh.h
        LK.ancestor_cysd = lambda pid=None: 4242
        LK.daemon_started_at = lambda sock: ({"surfaces": []}, 1000.0)

    def tearDown(self):
        LK._home, LK.ancestor_cysd, LK.daemon_started_at = self.saved
        self.fh.close()

    def refused(self, a, check):
        with self.assertRaises(LK.LaneRefused) as cm:
            LK.resolve(a)
        self.assertEqual(cm.exception.check, check, cm.exception.reason)
        return cm.exception.reason

    def test_base_caller_is_accepted(self):
        a = self.fh.lane("base")
        k = LK.resolve(a)
        self.assertEqual(k.lane, "base")
        self.assertEqual(os.path.basename(k.ledger), "delivery-base.jsonl")
        k.root.close()

    def test_ledger_name_parity_with_the_product_rule(self):
        for sp in ("/Users/x/.local/state/cys/cys.sock", "/Users/x/.local/state/cys-dept-dept-5/cys.sock",
                   "/Users/x/.local/state/cys-dept-dept-14/cys.sock"):
            self.assertEqual(LK.socket_key(sp), javis_lane.lane_key(sp), sp)

    def test_base_pack_with_a_department_socket_is_refused(self):
        b, d = self.fh.lane("base"), self.fh.lane("dept-5")
        d.pack = b.pack
        self.assertIn("different lanes", self.refused(d, "agree"))

    def test_department_pack_with_the_base_socket_and_ledger_is_refused(self):
        b, d = self.fh.lane("base"), self.fh.lane("dept-5")
        b.pack, b.out = d.pack, d.out
        self.assertIn("different lanes", self.refused(b, "agree"))

    def test_base_ledger_with_a_department_socket_is_refused(self):
        b, d = self.fh.lane("base"), self.fh.lane("dept-5")
        d.ledger = b.ledger
        self.assertIn("does not belong to socket", self.refused(d, "ledger"))

    def test_base_epoch_naming_a_department_class_is_refused(self):
        a = self.fh.lane("base", lane_class="dept:dept-5")
        self.refused(a, "agree")

    def test_department_epoch_naming_base_is_refused(self):
        a = self.fh.lane("dept-5", lane_class="base")
        self.assertIn("different lanes", self.refused(a, "agree"))

    def test_base_socket_path_that_is_not_a_socket_is_refused(self):
        d = self.fh.lane("dept-5")
        st = os.path.join(self.fh.h, ".local", "state", "cys")
        os.makedirs(st)
        d.socket = os.path.join(st, "cys.sock")
        open(d.socket, "w").close()
        self.assertIn("not a socket", self.refused(d, "socket"))

    def test_base_out_in_a_department_pack_is_refused(self):
        b, d = self.fh.lane("base"), self.fh.lane("dept-5")
        b.out = d.out
        self.refused(b, "out")


if __name__ == "__main__":
    unittest.main(verbosity=2)
