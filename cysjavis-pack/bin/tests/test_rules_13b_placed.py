#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_rules_13b_placed.py - stage-1 item 13b (TICKET-S1-RULES-13bc, RULING-S1-RULES-13bc-01): the owner's rules ship, and the
rule lines the units of 0.15.2 need are in the directives the seats read.

(1) CORE (directives/ABSOLUTE_RULES.md) and FULL (directives/ABSOLUTE_RULES_FULL.md) are BYTE-IDENTICAL to 13a FINAL
    (round/_evidence/S1-RULES/p1b-ruling02/, sha16 ec9d57c00b604a36 / 774e0ccba1b9854f) - with their slot lines, which the last
    step of unit 13 fills (RULING-S1-RULES-13bc-01 point 1).
(2) every line of the table is present EXACTLY ONCE in the directive it belongs to, and in no other of the five directives
    it is not listed for. Sources (round/_evidence/S1-RULES/13bc/MAP.md): S1-MGRLOOP P1-NOTE 8 + ruling (RSI_X - in the detail file and the worker block since FIX 1 P4 - and MORNING),
    S1-TASKGRAPH P1-NOTE 7 + ruling (GRAPH_RULE with the owner's sentence verbatim, GRAPH_EDGES), S1-CONTEXT P1-NOTE 4.2 R1/R4/R5/R6,
    S1-RESTORE D8 (CARD), ROUTING-CONTRACT 1/2/5 (CLASSES, RECEIVERS, R5), RULING-S1-OPENITEMS-01 (DONE_CLAIM, DONE_CLOSE),
    INTEGRATION-LIST 10/10c (FILES), S1-HOME P1-NOTE 4.4 (EVICTED).
"""
import hashlib
import os
import unittest

PACK = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DIRS = os.path.join(PACK, "directives")

SHIPPED = {   # re-cut at the 13c slot fill (integration 0.15.2 R-14, head ruling (b)): S1-HOME + S1-OPENITEMS filled; S1-SUPERVISOR from 19b 7be26c4c;
    #   INTEG-CORE-TRIM (C-18): HOME / OPENITEMS sentences to FULL only (one pointer each in CORE) + 3 restatements trimmed;
    #   ADD-RULES8 (owner order 2026-11-30): section 8 in FULL + its one-line pointer heading in CORE;
    #   P15 (owner orders of 2026-12-08): the base pack's files with rule 2.6 and rule 9 (every CSO on claude-haiku-5-5)
    "ABSOLUTE_RULES.md": ("e904a28ca20d22ddfa7b315ca1e7f115a43b2fd261474e559195a445cf2dd9b6", 8191),
    "ABSOLUTE_RULES_FULL.md": ("e4589ae5cb0f6d41f3687bb96af02b1f3e2f221be48f039be9f236d4070e5a36", 21540),
}

HEADER = "## 0.15.2 WORKING RULES (unit 13b - English; the owner's words quoted as he wrote them)"
R1 = ("- R1 HAND-OVER: a message that hands over a ticket, report, ruling or order is sent with `--file` from a file inside the "
      "lane's `round/tickets-*` or `round/_evidence/<unit>/`.")
R4 = ("- R4 CONTEXT STORE: seats never write in `round/CONTEXT/`; a correction goes into a done-line or the seat's TODO, which the "
      "next fold points to.")
R5 = ("- R5 REPORT LINE: a report line to the head starts `[<role> -> head] <UNIT> <STATE>`, STATE one of DONE, WAITING, BLOCKED, "
      "QUESTION, CYCLE; like every seat-to-seat line it starts with a label in square brackets, is English, one line, and points "
      "to a file (path + sha16) (ROUTING-CONTRACT 5).")
R6 = "- R6 TODO BOX: an open TODO box names its unit (`- [ ] <UNIT>: ...`)."
CARD = "- RESTORE CARD: save the restore card again when a new owner or head order arrives and at each stage change."
DONE_CLAIM = ("- OWNER ORDER DONE: an owner order you received may be marked done-claimed with an evidence pointer; only the head "
              "closes it (producer is not evaluator).")
DONE_CLOSE = ("- OWNER ORDER CLOSE: only the head closes an owner order; a seat may mark it done-claimed with an evidence pointer, "
              "and the head's session-start list shows done-claimed orders first.")
FILES = ("- FILES: a temp file is created exclusively in the verified owned folder, never followed through a link; a file you did "
         "not create is opened only if it is a regular file, under a deadline; a path taken from text is never opened, stat-ed or "
         "hashed under ~/Desktop, ~/Documents, ~/Library/Mobile Documents or ~/Library/CloudStorage (lexical test first).")
EVICTED = "- EVICTED FILE: a seat that finds an evicted file reports it unreadable and does not open it."
MORNING = ("- MORNING REPORT: at the owner's first message of a day the head shows an open morning report of the nightly research "
           "loop first, in the owner's language, records his answer, and never leaves the question as an open modal.")
GRAPH_RULE = ("- TASK GRAPH, the owner's order verbatim: 「다음의 기능도 필수로 작동하도록 1단계 배포판에 넣자. --- 부사장이 부서의 "
              "직원에게 업무를 배정할 때, 그래프 엔지니어링 개념을 사용하여 최고의 결과를 도출할 흐름, 계획과 전략을 만들라.」 "
              "No ticket leaves the seat that assigns the work before its node exists in the work's graph and its own flags are "
              "ruled; a single ticket is a 1-node graph and passes at once.")
GRAPH_EDGES = ("- TASK GRAPH, content: the seat that assigns the work writes the needs / context edges and rules on flags; the tool "
               "measures and refuses on shape only.")
CLASSES = ("- SENDING RULE (ROUTING-CONTRACT 1): three classes fixed in code - NOW (the receiver must act and waiting costs; one "
           "message when the episode opens), DAILY (true and worth knowing, nothing is lost by a day; one line per receiver per day "
           "with counts and the file), LEDGER (a line in a file, no message).")
RECEIVERS = ("- RECEIVERS (ROUTING-CONTRACT 2): about a worker, a reviewer or the CSO -> the department head; about the department "
             "head, or a lane-wide stop -> the head office (the base lane's master seat), never the head himself; about the "
             "head-office seat itself -> the owner's once-a-day decision screen; an install with one lane -> the lane's head is the "
             "head-office seat.")
# TICKET-S1-RULES-FIX1 P4: the RSI exception is OFF the CEO composition axis - in the master's detail file and the worker block,
# NOT in RSI_LEARNING_DIRECTIVE.md (which every master composition, the CEO's included, pastes).
RSI_X = ("- RSI EXCEPTION (the owner's order of 2026-11-23): the nightly research loop's morning report is a DAILY owner contact, "
         "not folded into the weekly digest of RSI_LEARNING_DIRECTIVE.md; the loop finds and proposes only, and the owner's numbered "
         "answer is the start approval for RSI steps ③-⑤ on the chosen item (no second feed approval).")

# RULING-S1-RULES-13bc-02 BUDGET: MASTER keeps one-line rules + ONE pointer; the full wording (with the owner's sentence) is in
# directives/MASTER_13B_DETAIL.md, read by path (like FULL), never pasted; MASTER stays at or under its byte cap (100,723 B).
DETAIL_NAME = "MASTER_13B_DETAIL.md"
# TICKET-S1-RULES-FIX1 P4: MASTER_DIRECTIVE.md (and so CEO_TEMPLATE.md) holds NO 13b line - the CEO composition is at its part
# cap; the pointer to the detail file is pasted by CODE next to CORE for every master (cys.rs master_detail_line, _lib.sh
# cys_master_detail_line). The old pointer line is pinned ABSENT.
M_POINTER = ("- 0.15.2 WORKING RULES (unit 13b - morning report, task graph, hand-over, context store, restore card, sending, "
             "owner-order close): read directives/MASTER_13B_DETAIL.md; they bind as if written here.")
D_TITLE = ("# MASTER 13b DETAIL - the master's 0.15.2 working rules (unit 13b; read by path, never pasted; code points here next to "
           "the owner's absolute rules)")
MASTER_CAP = 100723        # test_cso_directive_rev.py:2441 - the cap is not raised in 13b (RULING-S1-RULES-13bc-02)

PLACED = {
    "WORKER_DIRECTIVE.md": [HEADER, R1, R4, R5, R6, CARD, DONE_CLAIM, FILES, EVICTED, RSI_X],
    DETAIL_NAME: [D_TITLE, MORNING, GRAPH_RULE, GRAPH_EDGES, R1, R4, CARD, CLASSES, RECEIVERS, DONE_CLOSE, RSI_X],
    "CSO_DIRECTIVE.md": [HEADER, R4, R5, CARD, CLASSES, RECEIVERS],
    "REVIEWER_DIRECTIVE.md": [HEADER, R4, R5],
}
# The CEO composition axis (FIX 1 P4): these hold no 13b line at all - the header and the old pointer included.
CEO_AXIS = ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md", "RSI_LEARNING_DIRECTIVE.md")


def read(name):
    with open(os.path.join(DIRS, name), "rb") as fh:
        return fh.read()


class Shipped(unittest.TestCase):
    def test_core_and_full_are_byte_identical_to_13a(self):
        for name, (sha, size) in SHIPPED.items():
            b = read(name)
            self.assertEqual((hashlib.sha256(b).hexdigest(), len(b)), (sha, size), name)


class Placed(unittest.TestCase):
    def test_master_stays_under_its_byte_cap(self):
        self.assertLessEqual(len(read("MASTER_DIRECTIVE.md")), MASTER_CAP)

    def test_every_line_exactly_once_in_its_directive(self):
        for name, lines in PLACED.items():
            text = read(name).decode("utf-8").split("\n")
            for ln in lines:
                self.assertEqual(text.count(ln), 1, "%s: %r" % (name, ln[:80]))

    def test_no_line_in_a_directive_it_is_not_listed_for(self):
        for name in list(PLACED) + list(CEO_AXIS):
            text = read(name).decode("utf-8").split("\n")
            for other, lines in PLACED.items():
                for ln in lines:
                    if ln not in PLACED.get(name, []) and ln != HEADER:
                        self.assertNotIn(ln, text, "%s holds a line of %s: %r" % (name, other, ln[:80]))

    def test_the_ceo_axis_holds_no_13b_line(self):
        for name in CEO_AXIS:
            text = read(name).decode("utf-8")
            for ln in (HEADER, M_POINTER, RSI_X, "0.15.2 WORKING RULES", "RSI EXCEPTION", "EXCEPTION (the owner's order of 2026-11-23)"):
                self.assertNotIn(ln, text, "%s holds 13b text: %r" % (name, ln[:60]))


if __name__ == "__main__":
    unittest.main()
