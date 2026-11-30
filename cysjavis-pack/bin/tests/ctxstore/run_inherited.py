#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""run_inherited.py - the BINDING for the regression tests inherited from the department tool (d5-context-store at
eb951360, RULING-CTXSTORE-CLOSE: its round-2 cases are regression inputs of unit 20). The test files are kept
byte-identical; this file is the only place they are pointed at unit 20:
  - the three copied modules are imported from ../../ctxstore (lane_key, role_source, confined);
  - fix1_fixture.load("fold_daily") returns javis_context_fold (the entry contract of RULING-S1-CONTEXT-03 point 1);
    any other name is loaded from ../../ctxstore;
  - fix1_fixture.SCR is a short temporary folder (a unix socket path is limited to 104 bytes);
  - javis_context_fold.SEAT_DIR = "" (the tests name <out>/<role>/<day>.md);
  - a module unit 20 does not copy (settings_writer) is a placeholder; the test functions that drive it are listed in
    NOT_APPLICABLE and taken out of the run by name (they are printed, never silently dropped).
Usage: python3 -I -B run_inherited.py [test file names ...]   (default: every test file of this folder - the inherited
ones and unit 20's own; bin/tests/test_context_invariants.py runs on its own)
"""
import importlib.util
import types
import os
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
CTX = os.path.join(BIN, "ctxstore")
sys.dont_write_bytecode = True
for p in (HERE, CTX, BIN):
    if p not in sys.path:
        sys.path.insert(0, p)
import javis_context_fold as FOLD  # noqa: E402
import fix1_fixture as F  # noqa: E402

FOLD.SEAT_DIR = ""
SCR = tempfile.mkdtemp(prefix="ctxi-", dir="/tmp")
F.SCR = SCR


def load(name):
    if name == "fold_daily":
        return FOLD
    if name in sys.modules:
        return sys.modules[name]
    if not os.path.exists(os.path.join(CTX, name + ".py")):
        return types.ModuleType(name + " (not copied into unit 20)")
    spec = importlib.util.spec_from_file_location(name, os.path.join(CTX, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


F.load = load
INHERITED = ["test_lane_key_units", "test_fix1_m2_sources", "test_fix1_m3_role_time", "test_fix1_r1_pins",
             "test_fix1b_m9a_view", "test_fix1b_m9b_first_delivery", "test_fix2_m11_scratch_parent",
             "test_fix2_m12_ledger_parent", "test_fix2_m13_one_view", "test_fix2_s3_static_links",
             "test_fix2_s4_state_folder", "test_fix2_s9_seat_edit", "test_fix1_m1_confinement",
             "test_role_cases_8_9",     # unit 20's own: the case 8 / 9 rows of concurrency_checks.py and their controls
             "test_lane_key_base", "test_context_gate",   # unit 20's own: the base lane; the gate, the writes, the printer
             "test_ctx_f1a_undelivered", "test_ctx_f1b_link_roots",   # unit 20 FIX 1 (RULING-S1-CONTEXT-04): one file per fix
             "test_ctx_f1c_digest_parts",
             "test_ctx_f2_c1_crosslane", "test_ctx_f2_c2_bounded_reads",
             "test_ctx_f2_c3_verified_append", "test_ctx_f2_c4_corrupt_values",
             "test_ctx_f2_c5_every_delivery", "test_ctx_f2_c6_history_sentence",
             "test_ctx_f2_c7_evidence_day", "test_ctx_f2_c8_truth",
             "test_ctx_f2_c9_date_lock", "test_ctx_f2_c10_bounded_fold",
             "test_ctx_f2_c11_platform", "test_ctx_f2_c8b_fallback_line",
             "test_ctx_u1_upgrade_path",                  # TICKET-S1-CONTEXT-TARGETED U1                  # unit 20 FIX 2 (TICKET-S1-CONTEXT-FIX2): one file per item
             "test_ctx_lane_auto"]                        # TICKET-S1-WIRING-CONTEXT: the schedule row's --lane-auto

# test functions that drive a module unit 20 does not copy (p2-prep/P2-PREP-NOTE.md section 5)
NOT_APPLICABLE = {
    "test_fix1_r1_pins.UndoKeeps.test_m5e_revision_written_into_ours_after_undo_is_kept": "settings_writer is not copied",
    "test_fix1_m1_confinement.Confinement.test_derived_link_refused": "fold_period (the derived layer of the old tool) is not copied",
    "test_fix1_m1_confinement.Confinement.test_backfill_temp_parent_link_refused": "backfill_guard is not copied",
    "test_lane_key_units.Units.test_fold_daily_fails_closed_without_lane": "loads fold_daily.py by path to test its module-level "
        "lane guard; unit 20 keeps no module-level lane state (main() resolves the lane and passes it on)",
    "test_fix2_s9_seat_edit.SeatEdit.test_seat_edit_between_read_and_replace_survives": "seat-written sections and their merge "
        "are not in unit 20 (seats write nothing in the store, rule R4); case 10 tests the one replace site instead",
    "test_fix2_s9_seat_edit.SeatEdit.test_control_without_an_edit_the_record_is_rewritten": "its control - same reason",
}
# the department tool refused the BASE lane outright; unit 20 accepts a base caller (design 3.8). The same INPUTS are still
# refused - by another check or with other words - and these tests in test_lane_key_base.py say so:
SUPERSEDED = {
    "test_lane_key_units.Units.test_base_pack": "test_lane_key_base.Base.test_base_pack_with_a_department_socket_is_refused",
    "test_lane_key_units.Units.test_socket_not_dept": "test_lane_key_base.Base.test_base_socket_path_that_is_not_a_socket_is_refused",
    "test_lane_key_units.Units.test_base_ledger": "test_lane_key_base.Base.test_base_ledger_with_a_department_socket_is_refused",
    "test_lane_key_units.Units.test_epoch_lane_class": "test_lane_key_base.Base.test_department_epoch_naming_base_is_refused",
    # case 8 (RULING-CTXSTORE-CLOSE (8)): these two pinned a role BRIDGED past the view's trusted horizon - now "unknown"
    "test_fix1_m3_role_time.RoleTime.test_wal_hidden_change_not_worker":
        "test_role_cases_8_9.Case8Horizon.test_copy_whose_newest_line_is_before_the_delivery_does_not_bridge_to_the_roster "
        "(its first half - the fold does not name worker - is kept there and in Case8)",
    "test_fix1b_m9a_view.View.test_pin_refused_copy_keeps_the_main_file_answer":
        "test_role_cases_8_9.Case8Horizon.test_refused_copy_uses_the_main_file_inside_its_horizon",
}


def flatten(s):
    for t in s:
        if isinstance(t, unittest.TestSuite):
            yield from flatten(t)
        else:
            yield t


if __name__ == "__main__":
    names = sys.argv[1:] or INHERITED
    suite = unittest.TestSuite()
    seen_na = set()
    for n in names:
        if not os.path.exists(os.path.join(HERE, n + ".py")):
            print("NOT PRESENT %s" % n)
            continue
        for t in flatten(unittest.defaultTestLoader.loadTestsFromName(n)):
            if t.id() in NOT_APPLICABLE:
                seen_na.add(t.id())
                print("NOT APPLICABLE %s - %s" % (t.id(), NOT_APPLICABLE[t.id()]))
                continue
            if t.id() in SUPERSEDED:
                seen_na.add(t.id())
                print("SUPERSEDED %s - by %s" % (t.id(), SUPERSEDED[t.id()]))
                continue
            suite.addTest(t)
    for k in sorted((set(NOT_APPLICABLE) | set(SUPERSEDED)) - seen_na) if not sys.argv[1:] else []:
        print("NOT-APPLICABLE ENTRY MATCHED NO TEST (check the name): %s" % k)
    res = unittest.TextTestRunner(verbosity=2).run(suite)
    shutil.rmtree(SCR, ignore_errors=True)
    sys.exit(0 if res.wasSuccessful() else 1)
