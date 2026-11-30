#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c3_verified_append.py - FIX 2 item C3 (codex r1 M4): the fold appends only to a file it verified.

Saved cases (codex rows.tsv:22 "hardlink", rows.tsv:32 "log-pipe"): a hard link at _fold-log.jsonl to another store's
record took 241 bytes (two names of one inode); a FIFO at the same path held the gate in its O_WRONLY open past 11 s
while it held .fold.lock. The bar: an append target is opened non-blocking without following a link, and written only
when the OPEN handle is a regular file with one name (st_nlink == 1) and the same device and inode as the name in its
held folder; a FIFO or a hard link = refuse (rc 9, the REFUSED line on stderr) and nothing is written anywhere.
Run: python3 -I -B run_inherited.py test_ctx_f2_c3_verified_append
"""
import os
import subprocess
import sys
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import test_context_gate as G  # noqa: E402

D0 = F.D0


def gate(f, limit=8.0):
    cmd = [sys.executable, "-I", "-B", G.DRIVER, G.desc(f, os.path.join(f.h, "lane.json")), "--", "--gate", "--json", "--now", str(D0 + 3600)]
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"),
                         start_new_session=True)
    t = time.monotonic()
    try:
        out, err = p.communicate(timeout=limit)
        return p.returncode, out.decode(), err.decode(), False, time.monotonic() - t
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, 9)
        out, err = p.communicate()
        return p.returncode, out.decode(), err.decode(), True, time.monotonic() - t


class VerifiedAppend(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("c3")
        self.addCleanup(self.f.close)
        G.give_roles(self.f)
        G.rows(self.f, [G.boot(F.EP, F.EP), G.q(D0 + 100, 7)])

    def test_saved_case_hard_link_into_another_store(self):
        rec = os.path.join(self.f.other, "record.jsonl")
        with open(rec, "w") as fh:
            fh.write('{"other": "department"}\n')
        before = open(rec, "rb").read()
        os.link(rec, os.path.join(self.f.out, "_fold-log.jsonl"))
        rc, out, err, to, secs = gate(self.f)
        self.assertFalse(to)
        self.assertEqual(open(rec, "rb").read(), before, "the other store's record was written through a hard link")
        self.assertEqual(rc, 9, err)
        self.assertIn("REFUSED", err)
        self.assertIn("_fold-log.jsonl", err)

    def test_saved_case_fifo_at_the_log(self):
        os.mkfifo(os.path.join(self.f.out, "_fold-log.jsonl"))
        rc, out, err, to, secs = gate(self.f)
        self.assertFalse(to, "the gate is held in its open of a FIFO (it holds .fold.lock)")
        self.assertEqual(rc, 9, err)
        self.assertIn("not a regular file", err)

    def test_hard_link_at_an_intake_file(self):
        rec = os.path.join(self.f.other, "intake.jsonl")
        with open(rec, "w") as fh:
            fh.write("x\n")
        os.makedirs(os.path.join(self.f.out, "_intake"))
        os.link(rec, os.path.join(self.f.out, "_intake", "_cursor.jsonl"))
        rc, out, err, to, secs = gate(self.f)
        self.assertFalse(to)
        self.assertEqual(open(rec).read(), "x\n")
        self.assertEqual(rc, 9, err)

    def test_control_plain_log_is_appended(self):
        rc, out, err, to, secs = gate(self.f)
        self.assertEqual(rc, 0, err)
        self.assertGreater(os.path.getsize(os.path.join(self.f.out, "_fold-log.jsonl")), 0)


if __name__ == "__main__":
    unittest.main()
