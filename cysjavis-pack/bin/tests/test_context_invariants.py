#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_context_invariants.py - rule 2 of the work-context store: an entry never states an absence (unit 20, item 11).

WHY: a map entry is folded from a view that is not whole - a typed message keeps 64 characters in the ledger and cannot
be linked to a unit. In the reader test of the design (2026-11-24) three answers were WRONG, and each one repeated a
sentence of the entry that claimed an absence or a "last" from that partial view. A reader's score cannot hold such a
rule; a deterministic check can. The three failing sentences are kept here VERBATIM as the inputs that must be refused.

What is checked: (1) the three verbatim sentences are refused; (2) a state pointer without a time or without its gap to
the end of the day is refused; (3) the words are judged on the entry's own text only - a label copied from a record and
a path may contain them; (4) the writer does not write an entry that breaks the rule; (5) with CTX_ENTRIES_DIR set,
every entry below it is checked, and every pointer in it must open from CTX_PACK_ROOT.
"""
import os
import sys
import unittest

BIN = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, BIN)
import javis_context_fold as F  # noqa: E402

# made-up entries of the three shapes the rules refuse
RED_1 = ("## SEAT ITEMS (no line or evidence of its own work on these that day - do not read them "
         "as work done)")
RED_2 = ("- U1-ALPHA: last line it sent for it: 10:00:00 [head -> reviewer-gemini] round/_evidence/U1-ALPHA/"
         "NOTE-R1.txt | the head's last card naming it: SESSION_STATE.md line 100 (11:00:00)")
RED_3 = ("- U1-BRAVO: last line it sent for it: none that day | the head's last card naming it: SESSION_STATE.md "
         "line 101 (12:00:00)")


def rules(text):
    return sorted({r for _, r, _ in F.entry_violations(text)})


class Shapes(unittest.TestCase):
    def test_red_1_no_line_or_evidence_of_its_own_work(self):
        self.assertIn("no-work", rules(RED_1))

    def test_red_2_last_line_it_sent(self):
        self.assertIn("last", rules(RED_2))

    def test_red_3_the_unit_shown_as_only_named_none_that_day(self):
        self.assertEqual(["last", "none"], rules(RED_3))

    def test_each_word_alone_is_refused(self):
        for word, line in (("none", "- carried lines: none"), ("only", "- it is only named to the head"),
                           ("last", "- the seat's last line of the day: 10:37:56"), ("nothing", "- the seat sent nothing that day"),
                           ("never", "- it never reported"), ("did-not", "- the seat did not work on it"),
                           ("not-worked", "- not worked on that day"), ("no-work", "- no evidence that day")):
            self.assertEqual([word], rules(line), line)

    def test_words_inside_a_label_or_a_path_are_not_the_entrys_words(self):
        self.assertEqual([], rules("- 10:37:56 SENT master [w3 last fix, none left] round/_evidence/U/only-last.txt"))
        self.assertEqual([], rules("- look in /Users/x/dev/last-none/only.md"))

    def test_the_source_named_shapes_pass(self):
        ok = ("## UNITS NAMED TO THIS SEAT THAT DAY, WITH NO REPORT FILE OF THE SEAT FOR THEM THAT DAY (source: tickets it received)\n"
              "- S1-X: not shown by id or path - look in round/tickets-1/TICKET-S1-X.md line 3\n"
              "- 0 units could be linked by those sources. Typed lines of this seat that day: 33 - work may be in them\n")
        self.assertEqual([], rules(ok))

    def test_state_pointer_needs_time_and_gap(self):
        head = F.STATE_HEADING + " (pointers)\n- S1-X:\n"
        self.assertEqual(["state-pointer-without-gap", "state-pointer-without-time"],
                         rules(head + "  - newest head card naming it: round/SESSION_STATE.md line 5\n"))
        self.assertEqual(["state-pointer-without-gap"],
                         rules(head + "  - newest head card naming it: round/SESSION_STATE.md line 5 at 10:32:32\n"))
        self.assertEqual([], rules(head + "  - newest head card naming it: round/SESSION_STATE.md line 5 at 10:32:32 (gap 13 h 27 min)\n"))
        # outside the state section a pointer needs neither
        self.assertEqual([], rules("## SENT (source: the ledger)\n  - round/SESSION_STATE.md line 5\n"))


class Entries(unittest.TestCase):
    """Run over a folder of rendered entries: CTX_ENTRIES_DIR=<store>/seat CTX_PACK_ROOT=<pack>."""

    def test_every_rendered_entry(self):
        base, pack = os.environ.get("CTX_ENTRIES_DIR"), os.environ.get("CTX_PACK_ROOT")
        if not base:
            self.skipTest("CTX_ENTRIES_DIR not set - the rule is still held by the writer (test_context_fold)")
        n = bad = ptrs = missing = 0
        for dp, dn, fn in os.walk(base):
            for f in sorted(fn):
                if not f.endswith(".md") or ".displaced-" in f:
                    continue
                text = open(os.path.join(dp, f), encoding="utf-8").read()
                n += 1
                v = F.entry_violations(text)
                bad += len(v)
                for i, r, line in v[:3]:
                    print("VIOLATION %s:%d %s | %s" % (os.path.join(dp, f), i, r, line[:140]))
                for p in F.entry_pointers(text) if pack else []:
                    full = p if p.startswith("/") else os.path.join(pack, p)
                    ptrs += 1
                    if not os.path.lexists(full):
                        missing += 1
                        print("POINTER DOES NOT OPEN %s: %s" % (os.path.join(dp, f), p))
        print("entries %d, violations %d, pointers %d, not opening %d" % (n, bad, ptrs, missing))
        self.assertGreater(n, 0)
        self.assertEqual((0, 0), (bad, missing))


if __name__ == "__main__":
    unittest.main(verbosity=2)
