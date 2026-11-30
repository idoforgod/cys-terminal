#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""ctx_driver.py - run javis_context_fold.main() in its OWN process against a fake lane home (tests only).

The three lane-identity lookups are answered from a JSON description of the fake lane (the fixture of the department
tool stubs the same three): the home folder, the daemon among the caller's ancestors, the daemon's status. Every path
check, open, lock and rename is the real file system. --hold-secs makes the run sleep while it HOLDS the gate lock
(after taking it, before its intake) - so a second run can be started against a held lock.
Usage: python3 -I -B ctx_driver.py <lane.json> [--hold-secs N] -- <fold arguments ...>
"""
import json
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(BIN, "ctxstore"))
sys.path.insert(0, BIN)
import javis_context_fold as FOLD  # noqa: E402

desc = json.load(open(sys.argv[1], encoding="utf-8"))
rest = sys.argv[2:]
hold = 0.0
if rest[:1] == ["--hold-secs"]:
    hold, rest = float(rest[1]), rest[2:]
if rest[:1] == ["--"]:
    rest = rest[1:]
if desc.get("seat_dir") is not None:
    FOLD.SEAT_DIR = desc["seat_dir"]
FOLD.LK._home = lambda: desc["home"]
FOLD.LK.ancestor_cysd = lambda pid=None: desc["pid"]
FOLD.LK.daemon_started_at = lambda sock: ({"surfaces": desc.get("live", [])}, desc["daemon_epoch"])
if hold:
    real = FOLD.intake

    def held(lane, now):
        sys.stderr.write("ctx_driver: holding the gate lock %.1f s (pid %d)\n" % (hold, os.getpid()))
        sys.stderr.flush()
        time.sleep(hold)
        return real(lane, now)
    FOLD.intake = held
# "lane_auto": the run gives no lane argument (javis_context_fold.py --lane-auto derives them from the environment)
lane_args = [] if desc.get("lane_auto") else ["--ledger", desc["ledger"], "--pack", desc["pack"], "--socket", desc["socket"],
                                              "--out", desc["out"]]
sys.argv = [FOLD.__file__] + lane_args + rest
sys.exit(FOLD.main())
