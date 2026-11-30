#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c6_history_sentence.py - FIX 2 item C6 (codex r1 M6): the history-absence sentence follows the history read.

Saved case (codex rows.tsv:29 "history-denial"): a real per-turn history commit (02:00) holding WORKER_TODO.md and no
head card that day. The entry cited the commit and counted its open box, then said "this lane keeps no per-turn history
of WORKER_TODO.md before the end of that day" - the absence branch hung on head-card presence. The bar: that sentence
is decided by the history read alone; no two sentences of an entry contradict. Controls: with no history folder the
entry says so (and cites no commit); with head cards and history both are printed.
Run: python3 -I -B run_inherited.py test_ctx_f2_c6_history_sentence
"""
import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

D0 = C.D0
ABSENT = "keeps no per-turn history"


def history(f):
    work = os.path.join(f.h, "history-work")
    gitdir = os.path.join(f.h, ".cys", "state", "lane-history", "pack-dept-dept-5.git")
    os.makedirs(os.path.dirname(gitdir), exist_ok=True)
    env = dict(os.environ, GIT_AUTHOR_NAME="Review", GIT_AUTHOR_EMAIL="review@example.com", GIT_COMMITTER_NAME="Review",
               GIT_COMMITTER_EMAIL="review@example.com", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null",
               GIT_AUTHOR_DATE="%d +0900" % int(D0 + 7200), GIT_COMMITTER_DATE="%d +0900" % int(D0 + 7200))
    subprocess.run(["git", "init", "-q", "--separate-git-dir", gitdir, work], env=env, check=True, capture_output=True)
    C.write(os.path.join(work, "round", "WORKER_TODO.md"), "# TODO\n- [ ] Recorded work\n", D0 + 7200)
    subprocess.run(["git", "-C", work, "add", "-A"], env=env, check=True, capture_output=True)
    subprocess.run(["git", "-C", work, "-c", "core.hooksPath=/dev/null", "commit", "-q", "-m", "history"], env=env, check=True, capture_output=True)


def fold(f, cards=False):
    rnd = os.path.join(f.pack, "round")
    p = C.write(os.path.join(rnd, "_evidence", "EXAMPLE", "report.md"), "[worker report] result\n", D0 + 1800)
    if cards:
        C.write(os.path.join(rnd, "SESSION_STATE.md"), "# State\n- [2026-11-22T03:00:00+0900] [head] a card of the day\n", D0 + 10800)
    C.ledger(f, [C.sent(p, D0 + 3600)])
    rc, out, err = C.day(f)
    if rc != 0:
        raise AssertionError(err)
    md, side = C.entry(f)
    return md


class HistorySentence(unittest.TestCase):
    def test_saved_case_history_and_no_card(self):
        f = C.lane("c6")
        self.addCleanup(f.close)
        history(f)
        md = fold(f)
        self.assertIn("history commit ", md)
        self.assertNotIn(ABSENT, md, "the entry denies the history it cites")
        self.assertEqual(FOLD.entry_violations(md), [])

    def test_history_with_cards_prints_both(self):
        f = C.lane("c6b")
        self.addCleanup(f.close)
        history(f)
        md = fold(f, cards=True)
        self.assertIn("history commit ", md)
        self.assertNotIn(ABSENT, md)
        self.assertIn("AFTER the newest head card of the day", md)

    def test_control_no_history_folder_says_so(self):
        f = C.lane("c6c")
        self.addCleanup(f.close)
        md = fold(f)
        self.assertNotIn("history commit ", md)
        self.assertIn(ABSENT, md)
        self.assertEqual(FOLD.entry_violations(md), [])


if __name__ == "__main__":
    unittest.main()
