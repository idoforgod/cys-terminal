#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_role_cases_8_9.py - cases 8 and 9 of unit 20 (RULING-CTXSTORE-CLOSE), with the CONTROLS that must still name.

reviewer-codex's own scripts are run byte-identical by the evidence runner (p2/codex_run.sh: wal_read_check.py,
saved_map_check.py). Its concurrency_checks.py holds the same rows plus the full-copy control, but its first block reads
the department tool's record format ("## 2.") and stops there under unit 20. The four rows below are that script's
wal-growth and saved-span rows with the SAME data, so the controls run: a fix that answered "unknown" everywhere fails here.
Run through run_inherited.py's binding: python3 -I -B run_inherited.py test_role_cases_8_9
"""
import json
import os
import sqlite3
import sys
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fix1_fixture as F  # noqa: E402

FD = F.load("fold_daily")


def fold(f):
    rc, out, err = f.run(FD, ["--date", F.DATE, "--json"])
    return rc, json.loads(out) if out.strip().startswith("{") else None, err


def named(rep):
    return [x["role"] for x in (rep or {}).get("written", [])]


def database(f, data, wal=False):
    c = sqlite3.connect(Path(f.state) / "transcripts.db")
    if wal:
        c.execute("PRAGMA journal_mode=WAL")
        c.execute("PRAGMA wal_autocheckpoint=0")
    c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY,ts REAL,surface_id INTEGER,role TEXT)")
    c.executemany("INSERT INTO lines VALUES(?,?,?,?)", data)
    c.commit()
    if wal:
        c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
    return c


class Case8(unittest.TestCase):
    """The main file shows worker at +10; committed WAL rows show worker-2 at +90 and AT the +100 delivery, then worker."""

    def run_row(self, fallback):
        f = F.Lane("c8-" + str(fallback))
        self.addCleanup(f.close)
        c = database(f, [(1, F.D0 + 10, 7, "worker")], True)
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", [(2, F.D0 + 90, 7, "worker-2"), (3, F.D0 + 100, 7, "worker-2"),
                                                            (4, F.D0 + 400, 7, "worker")])
        c.commit()
        scratch = Path(f.out).parent / ".ctxstore-tmp"
        events = []
        native = sqlite3.connect
        if fallback:
            scratch.mkdir()
            scratch.chmod(0o500)                  # an ordinary permission failure: the copy is refused
            c.execute("INSERT INTO lines VALUES(?,?,?,?)", (5, F.D0 + 600, 7, "worker"))

            def connect(path, *a, **kw):
                if "immutable=1" in str(path) and not events:
                    wp = Path(f.state) / "transcripts.db-wal"
                    before = wp.stat().st_size
                    c.commit()                    # the daemon commits right at the immutable open
                    events.append((before, wp.stat().st_size))
                return native(path, *a, **kw)
            sqlite3.connect = connect
        try:
            rc, rep, err = fold(f)
        finally:
            sqlite3.connect = native
            if fallback:
                scratch.chmod(0o700)
        c.close()
        return rc, rep, err, events

    def test_full_copy_control_names_worker_2(self):
        rc, rep, err, events = self.run_row(False)
        self.assertEqual(rc, 0, err)
        self.assertEqual(named(rep), ["worker-2"])

    def test_nonempty_wal_fallback_does_not_name_worker(self):
        rc, rep, err, events = self.run_row(True)
        self.assertEqual(rc, 0, err)
        self.assertEqual(len(events), 1)
        self.assertGreater(events[0][1], events[0][0])
        self.assertNotIn("worker", named(rep))


class Case8Horizon(unittest.TestCase):
    """The rule itself, on resolve(): a role is named only for deliveries inside the view's trusted horizon."""

    def setUp(self):
        self.f = F.Lane("c8h")
        self.addCleanup(self.f.close)
        self.RS = FD.RS
        self.dbp = os.path.join(self.f.state, "transcripts.db")

    def resolve(self, a, b, live=None):
        k = ("7", F.INC)
        res, diag = self.RS.resolve([k], F.DATE, F.D0, F.D0 + 86400, self.f.state, self.f.out, live or {}, F.INC,
                                    [(F.EP, F.EP)], spans={k: (a, b)}, now=F.D0 + 3000)
        return res[k], diag

    def test_refused_copy_uses_the_main_file_inside_its_horizon(self):
        """Replaces test_fix1b_m9a_view...test_pin_refused_copy_keeps_the_main_file_answer: a refused copy still reads
        the main file (not "no transcripts"), and a delivery inside that file's horizon is named from it."""
        c = database(self.f, [(1, F.D0 + 10, 7, "worker"), (2, F.D0 + 1000, 7, "worker")], True)
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (3, F.D0 + 4000, 7, "worker"))
        c.commit()
        real = self.RS._CLONE

        def moving(src, dst):
            real(src, dst)
            if src == self.dbp:
                st = os.stat(src)
                os.utime(src, ns=(st.st_atime_ns, st.st_mtime_ns + 1000))
        self.RS._CLONE = moving
        try:
            (r, src, note), diag = self.resolve(F.D0 + 20, F.D0 + 20)
        finally:
            self.RS._CLONE = real
            c.close()
        self.assertIn("copy refused", diag["transcripts"])
        self.assertIn("immutable", diag["transcripts"])
        self.assertEqual(r, "worker", note)

    def test_copy_whose_newest_line_is_before_the_delivery_does_not_bridge_to_the_roster(self):
        """Replaces the second half of test_fix1_m3_role_time...test_wal_hidden_change_not_worker: the view (a full copy)
        is trusted to newest - 300 s = D0-210; a delivery at D0+100 is not bridged to the fold-time roster."""
        c = database(self.f, [(1, F.D0 + 10, 7, "worker")], True)
        c.execute("INSERT INTO lines VALUES(?,?,?,?)", (2, F.D0 + 90, 7, "worker-2"))
        c.commit()
        (r, src, note), diag = self.resolve(F.D0 + 100, F.D0 + 100, live={"7": "worker-2"})
        c.close()
        self.assertIsNone(r, note)
        self.assertIn("not bridged", note)


class Case9(unittest.TestCase):
    """A map this version wrote for the +100 delivery (worker) is not reused for a later, larger span (+100..+300)."""

    def run_row(self, retained):
        f = F.Lane("c9-" + str(retained))
        self.addCleanup(f.close)
        f.live = []
        map_path = Path(f.out) / "_role-map" / (F.DATE + ".json")
        self.assertFalse(map_path.exists())
        c = database(f, [(1, F.D0 + 10, 7, "worker"), (2, F.D0 + 110, 7, "worker")])
        rc, first, err = fold(f)
        self.assertEqual((rc, named(first)), (0, ["worker"]), err)
        c.executemany("INSERT INTO lines VALUES(?,?,?,?)", [(3, F.D0 + 200, 7, "worker-2"), (4, F.D0 + 300, 7, "worker-2"),
                                                            (5, F.D0 + 310, 7, "worker-2")])
        c.commit()
        with open(f.ledger, "a") as fh:
            fh.write(json.dumps({"surface": "7", "ts_epoch": F.D0 + 300, "origin": "queue",
                                 "preview": "[SECOND-DELIVERY] fixture", "sha256": "b" * 64}) + "\n")
        if not retained:
            c.execute("DELETE FROM lines")        # ordinary source retention
            c.commit()
        rc, second, err = fold(f)
        c.close()
        self.assertEqual(rc, 0, err)
        return second, json.loads(map_path.read_text())

    def test_history_present_control_is_unknown(self):
        second, m = self.run_row(True)
        self.assertNotIn("worker", named(second))

    def test_saved_map_not_reused_beyond_its_span(self):
        second, m = self.run_row(False)
        self.assertNotIn("worker", named(second))
        self.assertNotIn("saved", second["roles"]["by_source"])

    def test_saved_map_reused_inside_its_span(self):
        """The positive control of the reuse itself: same deliveries, history gone - the saved role is used."""
        f = F.Lane("c9-inside")
        self.addCleanup(f.close)
        f.live = []
        c = database(f, [(1, F.D0 + 10, 7, "worker"), (2, F.D0 + 110, 7, "worker")])
        rc, first, err = fold(f)
        self.assertEqual((rc, named(first)), (0, ["worker"]), err)
        c.execute("DELETE FROM lines")
        c.commit()
        c.close()
        rc, second, err = fold(f)
        self.assertEqual((rc, named(second)), (0, ["worker"]), err)
        self.assertEqual(second["roles"]["by_source"], {"saved": 1})


if __name__ == "__main__":
    unittest.main(verbosity=2)
