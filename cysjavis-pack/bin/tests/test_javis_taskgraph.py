#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_javis_taskgraph.py - S1-TASKGRAPH (stage-1 item 22): the task-graph step of work assignment.

Contract (ADDENDUM-1 + RULING-S1-TASKGRAPH-01 + ADDENDUM-2 FIX 1): the head writes <work-id>.tg, the tool never writes into it;
shape verdicts are deterministic; a ticket for a node is refused only on the CLOSED list of shape errors (missing graph file,
missing node, a parse error of a line, unknown token, duplicate node, edge to a missing node, a cycle that contains this node,
branch= without repo, a ref git verifiably reports absent, an unruled flag on this node); everything else is operational - the
ticket goes out with a DID NOT RUN line and javis_orchestra.py writes one ledger row, also when the module cannot be imported.
Files are compared as FILE SETS (every declared entry and measured path becomes a set of repository files; a planned entry stays
a pattern and collides exactly), never as text; renames put both ends in the touch set; seat order is per component.
Fixtures: temporary git repositories and a fake `cys` on PATH (the ticket gate answers "open"), so no daemon and no real ledger
are touched. The FIX 1 RED cases of reviewer-codex (round/_reviews/S1-TASKGRAPH-r1-codex.json) are copied verbatim in CodexR1.

    python3 cysjavis-pack/bin/tests/test_javis_taskgraph.py
"""
import contextlib
import hashlib
import io
import json
import os
import random
import shlex
import shutil
import subprocess
import sys
import tempfile
import types
import unicodedata
import unittest

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(TESTS_DIR)
sys.path.insert(0, BIN)

import javis_taskgraph as tg  # noqa: E402

GATE_OPEN = {"lane": "x", "verdict": "open", "cause": None, "conflict_summary": None}
# Windows: javis_safe_io refuses every append and atomic write by design (release notes 0.15.2, "Windows", task graph): no
# plan file, no ledger row, no PHASE index (phase-plan exits 1 with no ticket) and `check` exits 3. Cells assert that.
NT = os.name == "nt"


def git(repo, *a):
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com", GIT_COMMITTER_NAME="t",
               GIT_COMMITTER_EMAIL="t@example.com", GIT_CONFIG_NOSYSTEM="1")
    r = subprocess.run(["git", "-C", repo] + list(a), capture_output=True, text=True, env=env)
    if r.returncode != 0:
        raise RuntimeError("git %s: %s" % (" ".join(a), r.stderr))
    return r.stdout.strip()


def write(repo, rel, text):
    p = os.path.join(repo, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as f:
        f.write(text)


BIG = "".join("line %d of a file long enough for git's rename detection\n" % k for k in range(30))
NFC_NAME = unicodedata.normalize("NFC", "né/é.txt")


def make_repo(root):
    """base: shared.txt, gone.txt, hidden.txt, own/a.txt, keep.txt, mv/x.txt, mv/y.txt, ne/e.txt (NFC accents). Branches:
    ba/bc change shared.txt the SAME way, bb differently; bd/be delete gone.txt; bh changes hidden.txt only; mvdir renames the
    folder mv/ away, addmv adds mv/z.txt; same1/same2 move keep.txt to moved.txt the same way, delk deletes keep.txt;
    fdfile adds a FILE dd, fddir adds dd/x.txt; withlink adds a symbolic link lnk -> own (from the object store, no checkout)."""
    repo = os.path.join(root, "repo")
    os.makedirs(repo)
    git(repo, "init", "-q", "-b", "main")
    for rel, text in (("shared.txt", "base\n"), ("gone.txt", "g\n"), ("hidden.txt", "h\n"), ("own/a.txt", "a\n"),
                      ("keep.txt", BIG), ("mv/x.txt", "x\n" + BIG), ("mv/y.txt", "y\n" + BIG), (NFC_NAME, "e\n")):
        write(repo, rel, text)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    base = git(repo, "rev-parse", "HEAD")

    def branch(name, edits=(), deletes=(), moves=()):
        git(repo, "checkout", "-q", "-b", name, base)
        for old, new in moves:
            os.makedirs(os.path.dirname(os.path.join(repo, new)) or repo, exist_ok=True)
            git(repo, "mv", old, new)
        for rel, text in edits:
            write(repo, rel, text)
        for rel in deletes:
            git(repo, "rm", "-q", rel)
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-m", name)
        git(repo, "checkout", "-q", "main")

    branch("ba", edits=[("shared.txt", "same change\n"), ("own/a.txt", "a2\n")])
    branch("bb", edits=[("shared.txt", "other change\n")])
    branch("bc", edits=[("shared.txt", "same change\n")])
    branch("bd", deletes=["gone.txt"])
    branch("be", deletes=["gone.txt"])
    branch("bh", edits=[("hidden.txt", "h2\n")])
    branch("mvdir", moves=[("mv", "nd")])
    branch("addmv", edits=[("mv/z.txt", "z\n")])
    branch("same1", moves=[("keep.txt", "moved.txt")])
    branch("same2", moves=[("keep.txt", "moved.txt")])
    branch("delk", deletes=["keep.txt"])
    branch("fdfile", edits=[("dd", "a file\n")])
    branch("fddir", edits=[("dd/x.txt", "a file below\n")])
    git(repo, "checkout", "-q", "-b", "withlink", base)
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1")
    blob = subprocess.run(["git", "-C", repo, "hash-object", "-w", "--stdin"], input="own", capture_output=True,
                          text=True, env=env).stdout.strip()
    git(repo, "update-index", "--add", "--cacheinfo", "120000,%s,lnk" % blob)
    git(repo, "commit", "-q", "-m", "withlink")
    git(repo, "checkout", "-q", "-f", "main")
    empty = subprocess.run(["git", "-C", repo, "mktree"], input="", capture_output=True, text=True, env=env).stdout.strip()
    git(repo, "branch", "orphan", git(repo, "commit-tree", empty, "-m", "orphan: no history shared with base"))
    return repo, base


def make_codex_repo(root):
    """reviewer-codex's repository of its first review, VERBATIM (s1-taskgraph-check/check.py lines 77-103): the same files,
    the same branches, diff.renames=true."""
    repo = os.path.join(root, "repo")
    os.makedirs(repo)
    git(repo, "init", "-q", "-b", "main")
    git(repo, "config", "diff.renames", "true")
    initial = {'src/main.py': 'base\n', 'old.txt': 'old\n' * 30, 'gone.txt': 'gone\n', 'shared.txt': 'base\n',
               'own/a.txt': 'a\n', 'own/b.txt': 'b\n', 'strange [x], 한글.txt': 'base\n',
               'only.txt': 'base\n', 'registry.yml': 'base\n'}
    for name, content in initial.items():
        write(repo, name, content)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    base = git(repo, "rev-parse", "HEAD")

    def branch(name, edits=None, deletes=(), renames=()):
        git(repo, "checkout", "-q", "-b", name, base)
        for old, new in renames:
            git(repo, "mv", old, new)
        for f in deletes:
            git(repo, "rm", "-q", f)
        for f, content in (edits or {}).items():
            write(repo, f, content)
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-m", name)
        git(repo, "checkout", "-q", "main")
    branch('left', {'shared.txt': 'left\n', 'own/a.txt': 'left\n'})
    branch('right', {'shared.txt': 'right\n', 'own/b.txt': 'right\n'})
    branch('same', {'shared.txt': 'left\n'})
    branch('deleted-left', deletes=['gone.txt'])
    branch('deleted-right', deletes=['gone.txt'])
    branch('deleted-one', deletes=['only.txt'])
    branch('edited-one', {'only.txt': 'changed\n'})
    branch('rename-left', renames=[('old.txt', 'left.txt')])
    branch('rename-right', renames=[('old.txt', 'right.txt')])
    branch('edit-old', {'old.txt': 'changed\n'})
    branch('odd-left', {'strange [x], 한글.txt': 'left\n'})
    branch('odd-right', {'strange [x], 한글.txt': 'right\n'})
    return repo, base


def an_of(text):
    return tg.analyze(tg.parse_text(text))


def flag_types(an):
    return [f["type"] for f in an["flags"]]


class Parse(unittest.TestCase):
    def test_comments_blank_lines_and_crlf(self):
        g = tg.parse_text("# head\r\n\r\nnode A seat=w1 files=x.txt   # trailing\r\nnode B seat=w2 needs=A\r\n")
        self.assertEqual(list(g["nodes"]), ["A", "B"])
        self.assertEqual(g["nodes"]["A"]["files"], ["x.txt"])
        self.assertEqual(g["nodes"]["B"]["needs"], ["A"])

    def test_shape_errors(self):
        cases = [
            ("node A files=x", "no seat="),
            ("node A seat=w bogus", "unknown token"),
            ("node A seat=w color=red", "unknown field"),
            ("node A seat=w needs=Z", "unknown node Z"),
            ("node A seat=w\nnode A seat=w", "defined twice"),
            ("node A seat=w needs=A", "itself"),
            ("base x\nnode A seat=w branch=main", "needs a 'repo'"),
            ("repo rel/path\nnode A seat=w", "absolute"),
            ("thing A", "not a repo / base / forbid / node line"),
            ("node A seat=w est=x", "not a number"),
            ("node A seat=w\nnode B seat=v ruled=same-file-two-seats~A:short", "at least 10"),
            ("node A seat=w\nnode B seat=v ruled=same-file-two-seats:a-long-enough-reason", "per pair"),
            ("node A seat=w ruled=context-across-seats:a-long-enough-reason", "per pair"),
            ("node A seat=w ruled=forbidden-file:a-long-enough-reason", "name the file"),
            ("node A seat=w\nnode B seat=v ruled=added-seat-on-bound-work~A:a-long-enough-reason", "no other node"),
            ("node A seat=w ruled=cycle:a-long-enough-reason", "cannot be ruled"),
            ("node A seat=w ruled=nonsense~B:a-long-enough-reason", "unknown flag type"),
            ("node A seat=w ruled=same-file-two-seats~Q:a-long-enough-reason", "unknown node"),
            ("node A seat=w ruled=same-file-two-seats~B", "no ':<reason>'"),
        ]
        for text, frag in cases:
            with self.subTest(text=text):
                with self.assertRaises(tg.ShapeError) as cm:
                    tg.parse_text(text)
                self.assertIn(frag, str(cm.exception))

    def test_graph_path_resolution(self):
        self.assertEqual(tg.resolve_graph_path("w-1", "/p"), os.path.join("/p", "round", "graphs", "w-1.tg"))
        self.assertEqual(tg.resolve_graph_path("/abs/x.tg", "/p"), "/abs/x.tg")
        with self.assertRaises(tg.ShapeError):
            tg.resolve_graph_path("sub/x.tg", "/p")


class Checks(unittest.TestCase):
    def test_same_file_two_seats_flags_and_same_seat_does_not(self):
        an = an_of("node A seat=w1 files=f.txt\nnode B seat=w2 files=f.txt\nnode C seat=w1 files=f.txt")
        self.assertEqual(flag_types(an), ["same-file-two-seats", "same-file-two-seats"])  # A~B and B~C, not A~C
        self.assertEqual(sorted(tuple(f["on"]) for f in an["flags"]), [("A", "B"), ("B", "C")])

    def test_a_needs_path_orders_a_shared_file(self):
        an = an_of("node A seat=w1 files=f.txt\nnode M seat=w3 needs=A\nnode B seat=w2 needs=M files=f.txt")
        self.assertEqual(flag_types(an), [])
        self.assertTrue(any(r.startswith("F-ORDERED A~B") for r in an["rows"]))

    def test_a_done_node_collides_with_nothing(self):
        self.assertEqual(flag_types(an_of("node A seat=w1 done files=f.txt\nnode B seat=w2 files=f.txt")), [])

    def test_case_is_folded_when_the_graph_names_no_repo(self):
        # FIX 1 (M0 reading Q1): without a repo line the volume is unknown - the careful side folds case
        self.assertEqual(flag_types(an_of("node A seat=w1 files=d/*.md\nnode B seat=w2 files=d/X.md")), ["same-file-two-seats"])
        self.assertEqual(flag_types(an_of("node A seat=w1 files=d/*.md\nnode B seat=w2 files=d/X.MD")), ["same-file-two-seats"])
        self.assertEqual(flag_types(an_of("node A seat=w1 files=d/*.md\nnode B seat=w2 files=d/X.txt")), [])

    def test_cycle_is_flagged_on_every_node_in_it(self):
        an = an_of("node A seat=w1 needs=C\nnode B seat=w1 needs=A\nnode C seat=w2 needs=B\nnode D seat=w2")
        self.assertEqual(flag_types(an), ["cycle"])
        for nid in "ABC":
            refused, _ = tg.node_verdict(an, nid)
            self.assertTrue(refused and "cycle" in refused[0], nid)
        self.assertEqual(tg.node_verdict(an, "D"), ([], []))

    def test_context_across_seats_is_on_the_declaring_node(self):
        an = an_of("node A seat=w1\nnode B seat=w2 context=A")
        self.assertEqual(flag_types(an), ["context-across-seats"])
        self.assertEqual(an["flags"][0]["on"], ["B"])
        self.assertEqual(tg.node_verdict(an, "A"), ([], []))
        self.assertEqual(flag_types(an_of("node A seat=w1\nnode B seat=w1 context=A")), [])

    def test_added_seat_on_bound_work(self):
        an = an_of("node A seat=w1\nnode B seat=w9 new needs=A")
        self.assertEqual(flag_types(an), ["added-seat-on-bound-work"])
        self.assertEqual(flag_types(an_of("node A seat=w1 done\nnode B seat=w9 new needs=A")), [])
        self.assertEqual(flag_types(an_of("node A seat=w1\nnode B seat=w9 new")), [])

    def test_forbidden_file_and_the_integrator(self):
        an = an_of("forbid reg.yml\nnode A seat=w1 files=reg.yml,x\nnode I seat=int integrator files=reg.yml")
        self.assertEqual([(f["type"], f["on"]) for f in an["flags"] if f["type"] == "forbidden-file"],
                         [("forbidden-file", ["A"])])

    def test_serial_resource(self):
        an = an_of("node A seat=w1 resource=cargo\nnode B seat=w2 resource=cargo\nnode C seat=w3 resource=cargo needs=A")
        self.assertEqual(sorted(tuple(f["on"]) for f in an["flags"]), [("A", "B"), ("B", "C")])

    def test_unchecked_is_a_line_not_a_flag(self):
        an = an_of("node A seat=w1\nnode H seat=head")
        self.assertEqual(an["flags"], [])
        self.assertIn("A", an["unchecked"])
        self.assertNotIn("H", an["unchecked"])
        self.assertTrue(any(l.startswith("UNCHECKED A(") for l in tg.table_lines(an)))

    def test_the_chain_counts_each_seats_order(self):
        an = an_of("node A seat=w1 est=2\nnode B seat=w1 est=3\nnode C seat=w2 est=4")
        self.assertEqual(an["chain"][0], 5.0)          # A then B on the same seat
        self.assertEqual(an["chain_needs"][0], 4.0)    # needs only: the longest single node
        self.assertEqual(an["seat_order"]["w1"], ["A", "B"])
        self.assertEqual(an["waves"], [["A", "B", "C"]])

    def test_same_graph_same_verdict(self):
        text = ("forbid r.yml\nnode A seat=w1 files=f,r.yml\nnode B seat=w2 files=f context=A\n"
                "node C seat=w9 new needs=A resource=x\nnode D seat=w3 resource=x")
        self.assertEqual(tg.table_lines(an_of(text)), tg.table_lines(an_of(text)))


class FileSets(unittest.TestCase):
    """FIX 1 F1/F2: one representation - spellings normalised or refused, planned patterns compared exactly."""

    def test_spellings_of_one_file_are_one_file(self):
        nfd = unicodedata.normalize("NFD", "caf\u00e9/x.md")
        for a, b in (("src/main.py", "./src/main.py"), ("a/b/c.txt", "a//b/./c.txt"), ("caf\u00e9/x.md", nfd),
                     ("src", "src/x.py"), ("src/", "src/x.py"), ("docs/*", "docs/sub/x.md")):
            with self.subTest(a=a, b=b):
                an = an_of("node A seat=w1 files=%s\nnode B seat=w2 files=%s" % (a, b))
                self.assertEqual(flag_types(an), ["same-file-two-seats"])
        self.assertEqual(tg.parse_text("node A seat=w1 files=./a//b/./c.txt,src/")["nodes"]["A"]["files"],
                         ["a/b/c.txt", "src/*"])

    def test_refused_spellings_are_shape_errors_of_the_line(self):
        for entry in ("../x", "a/../b", "/abs/x", "a\\b", "C:/x", "./", "//"):
            with self.subTest(entry=entry):
                with self.assertRaises(tg.ShapeError):
                    tg.parse_text("node A seat=w1 files=%s" % entry)
        with self.assertRaises(tg.ShapeError):
            tg.parse_text("forbid ../registry.yml\nnode A seat=w1")
        with self.assertRaises(tg.ShapeError):
            tg.parse_text("repo /r\nbase -x\nnode A seat=w1")
        with self.assertRaises(tg.ShapeError):
            tg.parse_text("repo /r\nbase b\nnode A seat=w1 branch=--upload-pack=x")

    def test_planned_patterns_collide_only_when_one_path_could_match_both(self):
        # a planned literal names ONE file (a planned folder is written 'new/'); a file and a folder of one name collide
        collide = (("src/*.py", "src/main.*"), ("a/[bc]x", "a/[!b]x"), ("*.yml", "conf/x.yml"), ("new/", "new/*.py"),
                   ("new", "new/x.py"), ("a/?/c", "a/b/*"), ("ge?", "gen/x.py"))
        apart = (("docs/*.md", "src/*.py"), ("a/[b]x", "a/[!b]x"), ("a/?/c", "a/bb/c"), ("x.py", "x.pyc"),
                 ("d/*.md", "d/X.txt"), ("new", "new/*.py"), ("d/*.md", "d/*.txt"))
        for a, b in collide + apart:
            with self.subTest(a=a, b=b):
                an = an_of("node A seat=w1 files=%s\nnode B seat=w2 files=%s" % (a, b))
                self.assertEqual(flag_types(an), ["same-file-two-seats"] if (a, b) in collide else [])

    def test_the_witness_is_a_real_path_of_both_patterns(self):
        self.assertEqual(tg._witness("a/[bc]x", "a/[!b]x"), "a/cx")
        self.assertIsNone(tg._witness("a/[b]x", "a/[!b]x"))
        w = tg._witness("*.py", "src/*")
        self.assertTrue(w.endswith(".py") and w.startswith("src/"), w)

    def test_a_forbidden_pattern_and_a_planned_file(self):
        an = an_of("forbid reg/*.yml\nnode A seat=w1 files=reg/a.yml\nnode B seat=w2 files=reg/a.txt")
        self.assertEqual([(f["type"], f["on"]) for f in an["flags"]], [("forbidden-file", ["A"])])
        ruled = an_of("forbid r1\nnode A seat=w1 files=./r1 ruled=forbidden-file~./r1:integrator-adds-rows")
        self.assertEqual(tg.node_verdict(ruled, "A")[0], [])


class Cycles(unittest.TestCase):
    """FIX 1 F4: a node is 'in a cycle' only when it lies on one; seat order is built for every other node."""

    def test_a_cycle_in_another_component_leaves_a_node_alone(self):
        an = an_of("node A seat=worker files=a\nnode B seat=worker-2 needs=C\nnode C seat=worker-3 needs=B")
        self.assertEqual([(f["type"], f["on"]) for f in an["flags"]], [("cycle", ["B", "C"])])
        lines = tg.node_lines(an, "A", "/p", "g")
        self.assertIn("SEAT ORDER (worker): before: none | this: A | after: none", lines[2])
        self.assertIn("in a cycle", tg.node_lines(an, "B", "/p", "g")[2])

    def test_a_node_waiting_on_a_cycle_passes_with_a_true_line(self):
        an = an_of("node B seat=w2 needs=C\nnode C seat=w3 needs=B\nnode D seat=w4 needs=B\nnode E seat=w4")
        self.assertEqual(tg.node_verdict(an, "D"), ([], []))
        line = tg.node_lines(an, "D", "/p", "g")[2]
        self.assertIn("waits on a cycle", line)
        self.assertNotIn("is in a cycle", line)
        self.assertIn("this: E", tg.node_lines(an, "E", "/p", "g")[2])
        self.assertEqual(len([f for f in an["flags"] if f["type"] == "cycle"]), 1)

    def test_two_cycles_are_two_flags(self):
        an = an_of("node A seat=w1 needs=B\nnode B seat=w2 needs=A\nnode C seat=w1 needs=D\nnode D seat=w2 needs=C")
        self.assertEqual(sorted(tuple(f["on"]) for f in an["flags"]), [("A", "B"), ("C", "D")])


class Rulings(unittest.TestCase):
    def test_a_pair_ruled_on_either_end_clears_both_ends(self):
        an = an_of("node A seat=w1 files=f\nnode B seat=w2 files=f ruled=same-file-two-seats~A:pins-are-rows-needed")
        self.assertEqual(an["flags"][0]["ruled"], "pins-are-rows-needed")
        self.assertEqual(tg.node_verdict(an, "A")[0], [])
        self.assertEqual(tg.node_verdict(an, "B")[0], [])

    def test_a_ruling_on_one_pair_does_not_clear_another(self):
        an = an_of("node A seat=w1 files=f\nnode B seat=w2 files=f ruled=same-file-two-seats~A:pins-are-rows-needed\n"
                   "node C seat=w3 files=f")
        refused, _ = tg.node_verdict(an, "B")
        self.assertEqual(len(refused), 1)
        self.assertIn("B(w2) ~ C(w3)", refused[0])

    def test_context_and_added_seat_rulings(self):
        an = an_of("node A seat=w1\nnode B seat=w9 new context=A ruled=context-across-seats~A:the-note-is-the-context "
                   "ruled=added-seat-on-bound-work:existing-seat-between-phases")
        self.assertEqual(tg.node_verdict(an, "B")[0], [])
        self.assertEqual(len(tg.node_verdict(an, "B")[1]), 2)

    def test_forbidden_file_is_ruled_per_file(self):
        text = "forbid r1,r2\nnode A seat=w1 files=r1,r2 ruled=forbidden-file~r1:integrator-adds-rows"
        refused, _ = tg.node_verdict(an_of(text), "A")
        self.assertEqual(len(refused), 1)
        self.assertIn("forbidden-file~r2", refused[0])
        self.assertEqual(tg.node_verdict(an_of(text + " ruled=forbidden-file~r2:integrator-adds-rows"), "A")[0], [])

    def test_a_forbidden_file_ruling_matches_in_another_case_where_case_folds(self):
        an = an_of("forbid r1\nnode A seat=w1 files=R1 ruled=forbidden-file~r1:integrator-adds-rows")
        self.assertEqual(tg.node_verdict(an, "A")[0], [])
        self.assertEqual(an["unused_rulings"], [])

    def test_unused_ruling_is_reported(self):
        an = an_of("node A seat=w1\nnode B seat=w2 ruled=same-file-two-seats~A:nothing-collides-here")
        self.assertTrue(any(l.startswith("RULED-UNUSED B") for l in tg.table_lines(an)))


class Branches(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="tg-repo-")
        cls.repo, cls.base = make_repo(cls.tmp)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def g(self, body):
        return tg.parse_text("repo %s\nbase %s\n%s" % (self.repo, self.base, body))

    def test_carried_copy_identical_or_deleted_at_both_is_cleared(self):
        an = tg.analyze(self.g("node A seat=w1 branch=ba\nnode C seat=w2 branch=bc\nnode D seat=w1 branch=bd\n"
                               "node E seat=w2 branch=be"))
        self.assertEqual(an["flags"], [])
        self.assertEqual(sorted(an["carried"]), ["gone.txt", "shared.txt"])

    def test_a_differing_change_is_flagged(self):
        an = tg.analyze(self.g("node A seat=w1 branch=ba\nnode B seat=w2 branch=bb"))
        self.assertEqual(flag_types(an), ["same-file-two-seats"])
        self.assertEqual(an["flags"][0]["files"], ["shared.txt"])

    def test_an_unknown_branch_is_a_shape_error(self):
        with self.assertRaises(tg.ShapeError):
            tg.analyze(self.g("node A seat=w1 branch=no-such-branch"))

    def test_an_absent_base_is_a_shape_error_and_a_missing_repo_folder_is_operational(self):
        with self.assertRaises(tg.ShapeError):
            tg.analyze(tg.parse_text("repo %s\nbase no-such-base\nnode A seat=w1 files=x" % self.repo))
        missing = os.path.join(self.tmp, "no-such-folder")
        with self.assertRaises(tg.OperationalError):
            tg.analyze(tg.parse_text("repo %s\nbase %s\nnode A seat=w1 branch=ba" % (missing, self.base)))

    def test_declared_entries_resolve_against_the_trees(self):
        an = tg.analyze(self.g("node A seat=w1 files=mv\nnode B seat=w2 files=./mv/*.txt"))
        self.assertEqual(an["flags"][0]["files"], ["mv/x.txt", "mv/y.txt"])

    def test_a_path_through_a_symbolic_link_of_the_tree_is_refused(self):
        with self.assertRaises(tg.ShapeError) as cm:
            tg.analyze(self.g("node L seat=w1 branch=withlink\nnode B seat=w2 files=lnk/a.txt"))
        self.assertIn("symbolic link", str(cm.exception))
        self.assertEqual(tg.analyze(self.g("node L seat=w1 branch=withlink\nnode B seat=w2 files=lnk"))["flags"][0]["type"],
                         "same-file-two-seats")      # the link itself is a file of the tree, not refused

    def test_case_folding_follows_the_volume_of_the_repo(self):
        orig = tg._folder
        try:
            tg._folder = lambda repo: (lambda s: s)            # a volume measured case-sensitive
            self.assertEqual(flag_types(tg.analyze(self.g("node A seat=w1 files=d/*.md\nnode B seat=w2 files=d/X.MD"))), [])
            tg._folder = lambda repo: str.casefold
            self.assertEqual(flag_types(tg.analyze(self.g("node A seat=w1 files=d/*.md\nnode B seat=w2 files=d/X.MD"))),
                             ["same-file-two-seats"])
        finally:
            tg._folder = orig
        probe = os.path.join(self.tmp, "Case-Probe")
        os.makedirs(probe)
        folds = os.path.exists(os.path.join(self.tmp, "cASE-pROBE"))
        self.assertEqual(tg._folder(probe)("AbC"), "abc" if folds else "AbC")
        self.assertEqual(tg._folder(None)("AbC"), "abc")

    def test_a_folder_renamed_away_and_a_file_added_into_it_collide(self):
        an = tg.analyze(self.g("node A seat=w1 branch=mvdir\nnode B seat=w2 branch=addmv"))
        self.assertEqual(flag_types(an), ["same-file-two-seats"])
        self.assertEqual(an["flags"][0]["files"], ["mv/z.txt"])

    def test_the_same_move_on_both_sides_is_a_carried_copy_and_a_move_against_a_delete_is_not(self):
        an = tg.analyze(self.g("node A seat=w1 branch=same1\nnode B seat=w2 branch=same2"))
        self.assertEqual(an["flags"], [])
        self.assertEqual(sorted(an["carried"]), ["keep.txt", "moved.txt"])
        an = tg.analyze(self.g("node A seat=w1 branch=same1\nnode B seat=w2 branch=delk"))
        self.assertEqual(an["flags"][0]["files"], ["keep.txt"])

    def test_a_file_against_a_folder_of_the_same_name_collides(self):
        an = tg.analyze(self.g("node A seat=w1 branch=fdfile\nnode B seat=w2 branch=fddir"))
        self.assertEqual(flag_types(an), ["same-file-two-seats"])

    def test_no_merge_base_is_operational(self):
        with self.assertRaises(tg.OperationalError) as cm:
            tg.analyze(self.g("node A seat=w1 branch=orphan"))
        self.assertIn("no merge-base", str(cm.exception))

    def test_a_planned_file_below_an_existing_file_of_that_name_collides(self):
        # A's file comes from its BRANCH (not declared), so only the file-against-folder check of a planned entry can see it
        an = tg.analyze(self.g("node A seat=w1 branch=bh\nnode B seat=w2 files=hidden.txt/x.py"))
        self.assertEqual(flag_types(an), ["same-file-two-seats"])
        self.assertEqual(an["flags"][0]["files"], ["hidden.txt/x.py"])

    def test_a_planned_forbid_file_inside_a_folder_the_node_names(self):
        an = tg.analyze(self.g("forbid mv/new.yml\nnode A seat=w1 files=mv"))
        self.assertEqual([(f["type"], f["files"]) for f in an["flags"]], [("forbidden-file", ["mv/new.yml"])])

    @unittest.skipIf(os.name == "nt", "the slow git stand-in is a shell script")
    def test_a_git_call_that_does_not_end_is_cut_and_is_operational(self):
        slow = os.path.join(self.tmp, "slow-git")
        os.makedirs(slow, exist_ok=True)
        with open(os.path.join(slow, "git"), "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nsleep 5\nexit 0\n")
        os.chmod(os.path.join(slow, "git"), 0o755)
        saved_path, saved_t = os.environ["PATH"], tg.GIT_TIMEOUT
        os.environ["PATH"] = slow + os.pathsep + saved_path
        tg.GIT_TIMEOUT = 1
        try:
            pack = tempfile.mkdtemp(prefix="tg-slow-", dir=self.tmp)
            p = os.path.join(pack, "slow.tg")
            with open(p, "w", encoding="utf-8") as f:
                f.write("repo %s\nbase %s\nnode A seat=w1 branch=ba\n" % (self.repo, self.base))
            lines, rc, error = tg.ticket_step("task-prompt", p, "A", pack, err=io.StringIO())
        finally:
            os.environ["PATH"], tg.GIT_TIMEOUT = saved_path, saved_t
        self.assertEqual((lines, rc), ([], None))
        self.assertIn("TimeoutExpired", error or "")

    def test_recheck_finds_the_hidden_dependency(self):
        path = os.path.join(self.tmp, "hid.tg")
        with open(path, "w", encoding="utf-8") as f:
            f.write("repo %s\nbase %s\nnode H seat=w1 files=hidden.txt\nnode X seat=w9 new files=own/b.txt\n" % (self.repo, self.base))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc_check = tg.main(["check", path])
        self.assertEqual(rc_check, 3 if NT else 0, out.getvalue())   # declared only: X looks independent
        if NT:
            self.assertIn("refused (unsupported)", out.getvalue())   # 3 for the designed reason: the plan write
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = tg.main(["recheck", path, "--node", "X", "--branch", "bh"])
        self.assertEqual(rc, 0, out.getvalue())                 # never a refusal of the hand-in
        self.assertIn("NEW FLAG same-file-two-seats", out.getvalue())
        self.assertIn("RESULT new_flags=1", out.getvalue())


class Step(unittest.TestCase):
    def setUp(self):
        self.pack = tempfile.mkdtemp(prefix="tg-pack-")
        os.makedirs(os.path.join(self.pack, "round", "graphs"))

    def tearDown(self):
        shutil.rmtree(self.pack, ignore_errors=True)

    def graph(self, text, name="w1"):
        p = os.path.join(self.pack, "round", "graphs", name + ".tg")
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        return p

    def step(self, node, graph="w1"):
        """(lines, rc, stderr text); the operational error, if any, is kept in self.error (the CALLER writes its row)."""
        err = io.StringIO()
        lines, rc, self.error = tg.ticket_step("task-prompt", graph, node, self.pack, err=err)
        return lines, rc, err.getvalue()

    def test_unruled_flag_refuses_and_names_it(self):
        self.graph("node A seat=w1 files=f\nnode B seat=w2 files=f")
        lines, rc, err = self.step("A")
        self.assertEqual((lines, rc), ([], 1))
        self.assertIn("same-file-two-seats", err)
        self.assertIn("ruled=same-file-two-seats~B", err)

    def test_ruled_passes_with_the_three_node_lines(self):
        self.check_ruled_three_node_lines()

    @unittest.skipIf(NT, "a Windows pack path always needs quoting; this models one on a POSIX host")
    def test_ruled_node_lines_with_a_pack_path_that_must_be_quoted(self):
        outer = self.pack
        self.addCleanup(shutil.rmtree, outer, True)
        self.pack = os.path.join(outer, "John Smith\\RUNNER~1")  # one POSIX folder name: space, backslash, tilde
        os.makedirs(os.path.join(self.pack, "round", "graphs"))
        lines = self.check_ruled_three_node_lines()
        self.assertIn("python3 '", lines[0], "fixture: the printed tool path is not quoted")

    def check_ruled_three_node_lines(self):
        self.graph("node A seat=w1 files=f\nnode B seat=w2 files=f needs=A ruled=same-file-two-seats~A:ordered-by-hand-in\n"
                   "node C seat=w2 needs=B\nnode D seat=w2")
        lines, rc, err = self.step("B")
        self.assertIsNone(rc, err)
        self.assertEqual(len(lines), 4)
        self.assertIn("NEEDS: A (open)", lines[0])
        # the printed command is shell-quoted (a Windows path always is): read it back as the shell would
        self.assertEqual(shlex.split(lines[0].split(" runs: ", 1)[1]),
                         ["python3", os.path.join(self.pack, "bin", "javis_task.py"), "create", "B", "--id", "B",
                          "--blocked-by", "A"])
        self.assertIn("NEEDED BY: C (w2)", lines[1])
        self.assertIn("SEAT ORDER (w2): before: D | this: B | after: C", lines[2])
        self.assertEqual(os.path.isfile(os.path.join(self.pack, "round", "graphs", "w1.plan.txt")), not NT)
        if NT:
            self.assertIn("plan NOT WRITTEN", err)
        return lines

    def test_order_token_gives_the_fourth_line_and_never_refuses(self):
        # added by the head's line of 2026-11-24 (S1-CONTEXT measured 6 of 12 tickets naming their owner order)
        self.graph("node A seat=w1 order=O-20000101T000000Z-00000000\nnode B seat=w2\nnode C seat=w3 order=none")
        cases = (("A", "ORDER: O-20000101T000000Z-00000000"), ("B", "ORDER: not named"), ("C", "ORDER: none"))
        for node, want in cases:
            with self.subTest(node=node):
                lines, rc, err = self.step(node)
                self.assertIsNone(rc, err)
                self.assertEqual(lines[3].split("] ", 1)[1], want)
        with self.assertRaises(tg.ShapeError):
            tg.parse_text("node A seat=w1 order=")

    def test_the_graph_file_is_never_written(self):
        p = self.graph("node A seat=w1 files=f\nnode B seat=w2 files=f")
        before = hashlib.sha256(open(p, "rb").read()).hexdigest()
        self.step("A")
        self.step("B")
        self.assertEqual(hashlib.sha256(open(p, "rb").read()).hexdigest(), before)

    def test_missing_graph_missing_node_relative_path_and_cycle_refuse(self):
        self.graph("node A seat=w1 needs=B\nnode B seat=w2 needs=A\nnode C seat=w3")
        for node, graph in (("A", "nope"), ("Z", "w1"), ("A", "sub/w1.tg"), ("A", "w1")):
            with self.subTest(node=node, graph=graph):
                lines, rc, err = self.step(node, graph)
                self.assertEqual((lines, rc), ([], 1), err)
        self.assertIsNone(self.step("C")[1])

    def test_an_unreadable_graph_is_operational_not_a_refusal(self):
        # FIX 1 F3 (codex M4): my phase-2 "unreadable = refusal" is taken back - only the closed list refuses
        os.makedirs(os.path.join(self.pack, "round", "graphs", "dir.tg"))   # a directory where the graph should be
        lines, rc, err = self.step("A", "dir")
        self.assertEqual((lines, rc), ([], None), err)
        self.assertTrue(self.error and "Error" in self.error, self.error)
        with open(os.path.join(self.pack, "round", "graphs", "bad.tg"), "wb") as f:
            f.write(b"node A seat=w1\n\xff\xfe")
        self.assertEqual(self.step("A", "bad")[:2], ([], None))
        self.assertIn("UnicodeDecodeError", self.error)

    def test_an_internal_error_is_returned_to_the_caller_and_the_module_writes_no_row(self):
        self.graph("node A seat=w1")
        orig = tg.analyze
        tg.analyze = lambda *a, **k: (_ for _ in ()).throw(RuntimeError("planted"))
        try:
            lines, rc, err = self.step("A")
        finally:
            tg.analyze = orig
        self.assertEqual((lines, rc, self.error), ([], None, "RuntimeError: planted"))
        self.assertEqual(os.listdir(os.path.join(self.pack, "round", "graphs")), ["w1.tg"])

    def test_the_command_line_says_did_not_run_with_exit_3(self):
        os.makedirs(os.path.join(self.pack, "round", "graphs", "dir.tg"))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = tg.main(["check", os.path.join(self.pack, "round", "graphs", "dir.tg")])
        self.assertEqual(rc, 3, out.getvalue())
        self.assertIn("GRAPH CHECK DID NOT RUN", out.getvalue())


# ---------------------------------------------------------------- the wiring in javis_orchestra.py
def make_cys_stub(d):
    os.makedirs(d, exist_ok=True)
    script = os.path.join(d, "cys_stub.py")
    with open(script, "w", encoding="utf-8") as f:
        f.write("import json, sys\na = sys.argv[1:]\nif a[:2] == ['repair', 'gate']:\n"
                "    print(json.dumps(%r)); sys.exit(0)\nsys.exit(3)\n" % (GATE_OPEN,))
    if os.name == "nt":
        with open(os.path.join(d, "cys.cmd"), "w", encoding="utf-8") as f:
            f.write('@"%s" "%s" %%*\r\n' % (sys.executable, script))
    else:
        p = os.path.join(d, "cys")
        with open(p, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexec %s %s \"$@\"\n" % (sys.executable, script))
        os.chmod(p, 0o755)
    return d


def ledger_rows(pack):
    p = os.path.join(pack, "round", "graphs", "graph-ledger.jsonl")
    if not os.path.exists(p):
        return []
    with open(p, encoding="utf-8") as f:
        return [json.loads(x) for x in f if x.strip()]


class _WiringBase(unittest.TestCase):
    def setUp(self):
        import javis_orchestra
        self.orch = javis_orchestra
        self.tmp = tempfile.mkdtemp(prefix="tg-wire-")
        self.pack = os.path.join(self.tmp, "pack")
        os.makedirs(os.path.join(self.pack, "state"))
        os.makedirs(os.path.join(self.pack, "round", "graphs"))
        keys = ("CYS_PACK_DIR", "CYS_SOCKET", "CYS_DEPTS_JSON", "CYS_LOCAL_DIR", "PATH")
        self._env = {k: os.environ.get(k) for k in keys}
        os.environ["CYS_PACK_DIR"] = self.pack
        os.environ.pop("CYS_SOCKET", None)
        os.environ["CYS_DEPTS_JSON"] = os.path.join(self.tmp, "depts.json")
        os.environ["CYS_LOCAL_DIR"] = os.path.join(self.tmp, "local")
        os.environ["PATH"] = make_cys_stub(os.path.join(self.tmp, "bin")) + os.pathsep + (self._env["PATH"] or "")

    def tearDown(self):
        for k, v in self._env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(self.tmp, ignore_errors=True)

    def graph(self, text):
        with open(os.path.join(self.pack, "round", "graphs", "w1.tg"), "w", encoding="utf-8") as f:
            f.write(text)

    def run_tp(self, **kw):
        args = types.SimpleNamespace(task="T", scope="S", success="C", to="worker", surface=None, no_survival_gate=True,
                                     repair=None, merge=None, owner_token=None, owner_token_path=None, graph=None, node=None)
        for k, v in kw.items():
            setattr(args, k, v)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = self.orch.cmd_task_prompt(args)
        return rc, out.getvalue(), err.getvalue()

    def run_pp(self, **kw):
        args = types.SimpleNamespace(task="T", scope="S", success="C", to="worker", phases="design;build", repair=None,
                                     graph=None, node=None)
        for k, v in kw.items():
            setattr(args, k, v)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = self.orch.cmd_phase_plan(args)
        return rc, out.getvalue(), err.getvalue()

    def assert_no_phase_index(self, rc, out, err):
        """The designed Windows answer of phase-plan: exit 1, no ticket, the reason named, no index file."""
        self.assertEqual((rc, out), (1, ""), err)
        self.assertIn("PHASE index not written (refused (unsupported)", err)
        self.assertFalse(os.path.exists(self.orch.phase_index_path("T")))


class Wiring(_WiringBase):
    def test_a_module_that_cannot_be_imported_still_leaves_its_ledger_row(self):
        # gemini r1 minor 2, taken into F3 by the head: the writer of the row is javis_orchestra.py, not the module
        self.graph("node A seat=w1")
        had, saved = "javis_taskgraph" in sys.modules, sys.modules.get("javis_taskgraph")
        sys.modules["javis_taskgraph"] = None                   # the import now fails
        try:
            rc, out, err = self.run_tp(graph="w1", node="A")
        finally:
            if had:
                sys.modules["javis_taskgraph"] = saved
            else:
                sys.modules.pop("javis_taskgraph", None)
        self.assertEqual(rc, 0, err)
        self.assertIn("GRAPH CHECK DID NOT RUN: ", out)
        rows = ledger_rows(self.pack)
        if NT:
            self.assertEqual(rows, [])
            self.assertIn("graph ledger row not written", err)
            return
        self.assertEqual(len(rows), 1)
        self.assertIn("javis_taskgraph", rows[0]["error"])

    def test_without_graph_the_ticket_is_unchanged(self):
        rc, out, err = self.run_tp()
        self.assertEqual(rc, 0, err)
        self.assertNotIn("[graph ", out)
        self.assertNotIn("GRAPH CHECK", out)

    def test_without_graph_the_module_is_not_imported(self):
        code = ("import sys, types, io, contextlib; sys.path.insert(0, %r); import javis_orchestra as o; "
                "a = types.SimpleNamespace(task='T', scope='S', success='C', to='worker', surface=None, no_survival_gate=True, "
                "repair=None, merge=None, owner_token=None, owner_token_path=None, graph=None, node=None); "
                "out = io.StringIO();\nwith contextlib.redirect_stdout(out): rc = o.cmd_task_prompt(a)\n"
                "print('RC', rc, 'IMPORTED', 'javis_taskgraph' in sys.modules)" % BIN)
        r = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, env=os.environ.copy())
        self.assertIn("RC 0 IMPORTED False", r.stdout, r.stderr)

    def test_graph_without_node_is_a_usage_error(self):
        self.assertEqual(self.run_tp(graph="w1")[0], 2)
        self.assertEqual(self.run_tp(node="A")[0], 2)

    def test_unruled_flag_refuses_the_ticket(self):
        self.graph("node A seat=w1 files=f\nnode B seat=w2 files=f")
        rc, out, err = self.run_tp(graph="w1", node="A")
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("same-file-two-seats", err)

    def test_ruled_ticket_carries_the_three_node_lines(self):
        self.graph("node A seat=w1 files=f ruled=same-file-two-seats~B:rows-needed-at-integration\nnode B seat=w2 files=f")
        rc, out, err = self.run_tp(graph="w1", node="A")
        self.assertEqual(rc, 0, err)
        self.assertRegex(out, r"^\[Task delegation [0-9a-f]{8} — includes the four absolute-emphasis rules · work management anchor\]\n")
        for word in ("NEEDS: none", "NEEDED BY: none", "SEAT ORDER (w1)"):
            self.assertIn(word, out)

    def test_cycle_refuses(self):
        self.graph("node A seat=w1 needs=B\nnode B seat=w2 needs=A")
        self.assertEqual(self.run_tp(graph="w1", node="A")[:2], (1, ""))

    def test_internal_error_ticket_goes_out_with_the_line_and_one_ledger_row(self):
        import javis_taskgraph
        self.graph("node A seat=w1")
        orig = javis_taskgraph.analyze
        javis_taskgraph.analyze = lambda *a, **k: (_ for _ in ()).throw(RuntimeError("planted"))
        try:
            rc, out, err = self.run_tp(graph="w1", node="A")
        finally:
            javis_taskgraph.analyze = orig
        self.assertEqual(rc, 0, err)
        self.assertIn("GRAPH CHECK DID NOT RUN: RuntimeError: planted", out)
        if NT:
            self.assertEqual(ledger_rows(self.pack), [])
            self.assertIn("graph ledger row not written", err)
            return
        with open(os.path.join(self.pack, "round", "graphs", "graph-ledger.jsonl"), encoding="utf-8") as f:
            self.assertEqual(len([x for x in f if x.strip()]), 1)

    def test_phase_plan_with_graph(self):
        self.graph("node A seat=w1 files=f\nnode B seat=w2 files=f")
        rc, out, err = self.run_pp(graph="w1", node="A")
        self.assertEqual((rc, out), (1, ""), err)
        self.assertIn("same-file-two-seats", err)                 # refused by the graph, not by anything later
        self.graph("node A seat=w1 files=f ruled=same-file-two-seats~B:rows-needed-at-integration\nnode B seat=w2 files=f")
        rc, out, err = self.run_pp(graph="w1", node="A")
        if NT:
            self.assert_no_phase_index(rc, out, err)
            return
        self.assertEqual(rc, 0, err)
        self.assertIn("SEAT ORDER (w1)", out)
        with open(self.orch.phase_index_path("T"), encoding="utf-8") as f:
            idx = json.load(f)
        self.assertEqual(idx["graph"]["node"], "A")
        self.assertEqual(len(idx["graph"]["lines"]), 4)

    def test_phase_plan_without_graph_writes_the_index_as_before(self):
        rc, out, err = self.run_pp()
        if NT:
            self.assert_no_phase_index(rc, out, err)
            return
        self.assertEqual(rc, 0, err)
        with open(self.orch.phase_index_path("T"), encoding="utf-8") as f:
            self.assertEqual(sorted(json.load(f)), ["phases", "scope", "task"])


class CodexR1(_WiringBase):
    """reviewer-codex, first review at 729043fc: the 11 failing rows of s1-taskgraph-check/rows.tsv, graph bodies VERBATIM,
    through the real ticket builders. 'refuse' = rc 1 and nothing on stdout; 'DID NOT RUN' = rc 0, the warning in the ticket."""

    @classmethod
    def setUpClass(cls):
        cls.rtmp = tempfile.mkdtemp(prefix="tg-codex-")
        cls.repo, cls.base = make_codex_repo(cls.rtmp)
        cls.prefix = f'repo {cls.repo}\nbase {cls.base}\n'

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.rtmp, ignore_errors=True)

    def refused(self, body, verb="tp"):
        self.graph(body)
        rc, out, err = (self.run_tp if verb == "tp" else self.run_pp)(graph="w1", node="A")
        return (rc, out) == (1, ""), err

    def test_m1_two_globs(self):
        ok, err = self.refused(self.prefix + 'node A seat=worker files=src/*.py\nnode B seat=worker-2 files=src/main.*\n')
        self.assertTrue(ok, err)
        self.assertIn("src/main.py", err)

    def test_m1_forbidden_glob(self):
        ok, err = self.refused(self.prefix + 'forbid registry.yml\nnode A seat=worker files=*.yml\n')
        self.assertTrue(ok, err)
        self.assertIn("registry.yml", err)

    def test_m3_path_dot(self):
        ok, err = self.refused(self.prefix + 'node A seat=worker files=src/main.py\nnode B seat=worker-2 files=./src/main.py\n')
        self.assertTrue(ok, err)

    def test_m2_rename_edit(self):
        ok, err = self.refused(self.prefix + 'node A seat=worker branch=rename-left\nnode B seat=worker-2 branch=edit-old\n')
        self.assertTrue(ok, err)
        self.assertIn("old.txt", err)

    def test_m2_rename_both(self):
        ok, err = self.refused(self.prefix + 'node A seat=worker branch=rename-left\nnode B seat=worker-2 branch=rename-right\n')
        self.assertTrue(ok, err)
        merge = subprocess.run(["git", "-C", self.repo, "merge-tree", "--write-tree", "rename-left", "rename-right"],
                               capture_output=True, text=True)
        self.assertEqual(merge.returncode, 1, merge.stdout)                  # git agrees: a conflict

    def test_m2_controls_stay_as_they_were(self):
        self.assertFalse(self.refused(self.prefix + 'node A seat=worker branch=deleted-left\nnode B seat=worker-2 branch=deleted-right\n')[0])
        self.assertFalse(self.refused(self.prefix + 'node A seat=worker branch=left\nnode B seat=worker-2 branch=same\n')[0])
        self.assertTrue(self.refused(self.prefix + 'node A seat=worker branch=odd-left\nnode B seat=worker-2 branch=odd-right\n')[0])
        self.assertTrue(self.refused(self.prefix + 'node A seat=worker branch=not-there\n')[0])

    def did_not_run(self, body_bytes, mode=None, env_path=None):
        p = os.path.join(self.pack, "round", "graphs", "w1.tg")
        with open(p, "wb") as f:
            f.write(body_bytes)
        if mode is not None:
            os.chmod(p, mode)
        saved_path = os.environ["PATH"]
        if env_path:
            os.environ["PATH"] = env_path + os.pathsep + saved_path
        try:
            res = [self.run_tp(graph="w1", node="A"), self.run_pp(graph="w1", node="A")]
        finally:
            os.environ["PATH"] = saved_path
            if mode is not None:
                os.chmod(p, 0o644)
        if NT:
            ticket, plan = res
            self.assertEqual(ticket[0], 0, ticket[2])
            self.assertIn("GRAPH CHECK DID NOT RUN", ticket[1])
            self.assertIn("GRAPH CHECK DID NOT RUN", plan[2])
            self.assert_no_phase_index(*plan)
            self.assertEqual(ledger_rows(self.pack), [])
            return
        for rc, out, err in res:
            self.assertEqual(rc, 0, err)
            self.assertIn("GRAPH CHECK DID NOT RUN", out)
        self.assertEqual(len(ledger_rows(self.pack)), 2)

    @unittest.skipIf(os.name == "nt" or (hasattr(os, "geteuid") and os.geteuid() == 0), "mode 000 does not block this user")
    def test_m4_unreadable(self):
        self.did_not_run(b'node A seat=worker\n', mode=0)

    def test_m4_bad_encoding(self):
        self.did_not_run(b'node A seat=worker\n\xff\xfe')

    @unittest.skipIf(os.name == "nt", "the failing git stand-in is a shell script")
    def test_m4_git_error(self):
        failbin = os.path.join(self.tmp, "git-error")
        os.makedirs(failbin)
        with open(os.path.join(failbin, "git"), "w", encoding="utf-8") as f:
            f.write('#!/bin/sh\nprintf "%s\\n" "fatal: cannot allocate memory" >&2\nexit 128\n')
        os.chmod(os.path.join(failbin, "git"), 0o755)
        self.did_not_run((self.prefix + 'node A seat=worker branch=left\n').encode("utf-8"), env_path=failbin)

    def test_m5_other_cycle(self):
        self.graph('node A seat=worker files=a\nnode B seat=worker-2 needs=C\nnode C seat=worker-3 needs=B\n')
        rc, out, err = self.run_tp(graph="w1", node="A")
        self.assertEqual(rc, 0, err)
        line = next((l for l in out.splitlines() if 'SEAT ORDER' in l), 'missing')
        self.assertTrue('this: A' in line and 'this node is in a cycle' not in line, line)
        for node in ("B", "C"):
            self.assertEqual(self.run_tp(graph="w1", node=node)[:2], (1, ""))


# ---------------------------------------------------------------- FIX 1 F5: the two fuzz controls (short seeded runs here;
# the long runs - 200 graphs, 300 branch pairs - call the same functions from the evidence folder)
SPELL_REAL = ["shared.txt", "gone.txt", "hidden.txt", "own/a.txt", "keep.txt", "mv/x.txt", "mv/y.txt", NFC_NAME]
SPELL_DIRS = ["own", "mv", unicodedata.normalize("NFC", "né")]
SPELL_PATS = ["own/*", "*.txt", "mv/?.txt", "m[uv]/x.txt", "n*/*.txt"]
SPELL_PLAN = ["new/p.py", "own/b.txt", "new/*.py", "plan/q.md", unicodedata.normalize("NFC", "né/neu.txt")]


def _respell(e, k, folds):
    if k == 1:
        return "./" + e
    if k == 2:
        return e.replace("/", "//", 1) if "/" in e else ".//" + e
    if k == 3:
        return e.replace("/", "/./", 1) if "/" in e else "././" + e
    if k == 4:
        return e.swapcase() if folds else "./" + e
    s = unicodedata.normalize("NFD", e)
    return s + "/" if e in SPELL_DIRS else s


def _verdict(text):
    an = tg.analyze(tg.parse_text(text))
    nodes = sorted(an["graph"]["nodes"])
    per = tuple((n, bool(tg.node_verdict(an, n)[0])) for n in nodes)
    flags = sorted((f["type"], tuple(f["on"]), tuple(sorted(x.casefold() for x in f["files"]))) for f in an["flags"])
    return per, tuple(flags)


def fuzz_spellings(n, seed, repo, base):
    """n random graphs over make_repo's repository; each in 6 spellings (canonical + 5 with every entry respelled at random).
    Returns counts: graphs, graphs whose verdict differs between spellings (must be 0), graphs with a flag, graphs whose
    verdict CHANGES when one entry names a different file (the control: must be > 0)."""
    rnd = random.Random(seed)
    folds = tg._folder(repo)("A") == "a"
    pool = SPELL_REAL * 3 + SPELL_DIRS + SPELL_PATS + SPELL_PLAN
    out = {"graphs": 0, "spellings": 0, "differ": 0, "with_flag": 0, "control_changed": 0, "examples": []}
    for gi in range(n):
        k = rnd.randint(2, 5)
        nodes = []
        for i in range(k):
            ents = rnd.sample(pool, rnd.randint(1, 3))
            needs = [nodes[j][0] for j in range(i) if rnd.random() < 0.2]
            nodes.append(("N%d" % i, "w%d" % rnd.randint(1, 3), ents, needs))
        forbid = rnd.choice(SPELL_REAL + SPELL_PATS + SPELL_PLAN) if rnd.random() < 0.3 else None

        def text(spell):
            lines = ["repo %s" % repo, "base %s" % base]
            if forbid:
                lines.append("forbid %s" % spell(forbid))
            for nid, seat, ents, needs in nodes:
                lines.append("node %s seat=%s files=%s%s" % (nid, seat, ",".join(spell(e) for e in ents),
                                                            " needs=" + ",".join(needs) if needs else ""))
            return "\n".join(lines) + "\n"

        ref = _verdict(text(lambda e: e))
        out["graphs"] += 1
        out["with_flag"] += bool(ref[1])
        for v in range(5):
            choice = {}
            out["spellings"] += 1
            got = _verdict(text(lambda e: _respell(e, choice.setdefault(e, rnd.randint(1, 5)), folds)))
            if got != ref:
                out["differ"] += 1
                if len(out["examples"]) < 3:
                    out["examples"].append((gi, text(lambda e: e), dict(choice)))
                break
        real = [e for (_, _, ents, _) in nodes for e in ents if e in SPELL_REAL]
        if real:
            victim = real[0]
            other = next(x for x in SPELL_REAL if x != victim)
            swapped = [(nid, seat, [other if e == victim else e for e in ents], needs) for nid, seat, ents, needs in nodes]
            keep, nodes[:] = list(nodes), swapped
            out["control_changed"] += _verdict(text(lambda e: e)) != ref
            nodes[:] = keep
    return out


def fuzz_merges(n, seed, root):
    """n random branch pairs (edit, add, delete, rename, folder rename, a file against a folder of the same name) on one
    repository. For every pair the tool does NOT flag, `git merge-tree --write-tree` must exit 0. Counts returned."""
    repo = os.path.join(root, "fz")
    os.makedirs(repo)
    git(repo, "init", "-q", "-b", "main")
    files = ["a.txt", "b.txt", "d1/x.txt", "d1/y.txt", "d2/x.txt", "d2/z.txt", "d3/k.txt", "d3/l.txt", "d3/m.txt"]
    for rel in files:
        write(repo, rel, "".join("%s line %d %s\n" % (rel, k, "abcdefghij"[k % 10] * 24) for k in range(16)))
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    base = git(repo, "rev-parse", "HEAD")
    rnd = random.Random(seed)
    out = {"pairs": 0, "not_flagged": 0, "not_flagged_git_conflict": 0, "flagged": 0, "flagged_git_clean": 0,
           "carried_pairs": 0, "ops": {}, "failures": []}

    def free(present, f):
        anc = f.split("/")
        if any("/".join(anc[:i]) in present for i in range(1, len(anc))):
            return False
        return f not in present and not any(p.startswith(f + "/") for p in present)

    def make(name, tag):
        git(repo, "checkout", "-q", "-b", name, base)
        present = set(files)
        done = []
        for _ in range(rnd.randint(1, 3)):
            op = rnd.choice(("edit", "edit", "add", "delete", "rename", "dirrename", "fileq", "dirq"))
            if op == "edit" and present:
                f = rnd.choice(sorted(present))
                with open(os.path.join(repo, f), "a", encoding="utf-8") as fh:
                    fh.write("edit %s\n" % tag)
            elif op == "add":
                f = rnd.choice(["", "d1/", "d2/", "n1/"]) + "new%d.txt" % rnd.randint(1, 2)
                if not free(present, f):
                    continue
                write(repo, f, "added %s %s\n" % (f, tag))
                git(repo, "add", "--", f)                # tracked at once: a later delete or rename uses git rm / git mv
                present.add(f)
            elif op == "delete" and present:
                f = rnd.choice(sorted(present))
                git(repo, "rm", "-q", "-f", "--", f)     # -f: the file may be added in this branch and only in the index
                present.discard(f)
            elif op == "rename" and present:
                f = rnd.choice(sorted(present))
                dst = rnd.choice(["", "d1/", "d2/", "n2/"]) + "r%d.txt" % rnd.randint(1, 2)
                if not free(present - {f}, dst) or dst == f:
                    continue
                os.makedirs(os.path.dirname(os.path.join(repo, dst)) or repo, exist_ok=True)
                git(repo, "mv", f, dst)
                present.discard(f)
                present.add(dst)
            elif op == "dirrename":
                d, nd = rnd.choice(["d1", "d2", "d3"]), rnd.choice(["e1", "e2"])
                inside = [p for p in present if p.startswith(d + "/")]
                if not inside or any(p == nd or p.startswith(nd + "/") for p in present):
                    continue
                git(repo, "mv", d, nd)
                present = (present - set(inside)) | {nd + p[len(d):] for p in inside}
            elif op in ("fileq", "dirq"):
                f = "q" if op == "fileq" else "q/x.txt"
                if not free(present, f):
                    continue
                write(repo, f, "%s %s\n" % (op, tag))
                git(repo, "add", "--", f)
                present.add(f)
            else:
                continue
            done.append(op)
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "--allow-empty", "-m", name)
        git(repo, "checkout", "-q", "-f", "main")
        for op in done:
            out["ops"][op] = out["ops"].get(op, 0) + 1

    for i in range(n):
        tag = "same" if rnd.random() < 0.3 else None
        make("p%dA" % i, tag or "A%d" % i)
        make("p%dB" % i, tag or "B%d" % i)
        an = tg.analyze(tg.parse_text("repo %s\nbase %s\nnode A seat=w1 branch=p%dA\nnode B seat=w2 branch=p%dB\n"
                                      % (repo, base, i, i)))
        flagged = any(f["type"] == "same-file-two-seats" for f in an["flags"])
        merge = subprocess.run(["git", "-C", repo, "merge-tree", "--write-tree", "p%dA" % i, "p%dB" % i],
                               capture_output=True, text=True)
        out["pairs"] += 1
        out["carried_pairs"] += bool(an["carried"])
        if flagged:
            out["flagged"] += 1
            out["flagged_git_clean"] += merge.returncode == 0
        else:
            out["not_flagged"] += 1
            if merge.returncode != 0:
                out["not_flagged_git_conflict"] += 1
                if len(out["failures"]) < 5:
                    conflict = [l for l in merge.stdout.splitlines() if l.startswith("CONFLICT")]
                    out["failures"].append((i, merge.returncode, conflict[:3]))
    return out


class Fuzz(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="tg-fuzz-")
        cls.repo, cls.base = make_repo(cls.tmp)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_spellings_give_one_verdict(self):
        r = fuzz_spellings(25, 20261124, self.repo, self.base)
        self.assertEqual(r["differ"], 0, r["examples"])
        self.assertGreater(r["control_changed"], 0, r)
        self.assertGreater(r["with_flag"], 0, r)

    def test_spellings_without_the_normalising_do_differ(self):
        # the control that the fuzz can fail: switch the canonical form off and the same graphs must give other verdicts
        oc, of = tg.canon_path, tg._folder
        tg.canon_path = lambda raw, where: raw.rstrip("/") or raw
        tg._folder = lambda repo: (lambda s: s)
        try:
            r = fuzz_spellings(25, 20261124, self.repo, self.base)
        finally:
            tg.canon_path, tg._folder = oc, of
        self.assertGreater(r["differ"], 0, r)

    def test_every_pair_the_tool_passes_merges_cleanly_in_git(self):
        r = fuzz_merges(30, 20261124, self.tmp)
        self.assertEqual(r["not_flagged_git_conflict"], 0, r["failures"])
        self.assertGreater(r["not_flagged"], 0, r)
        self.assertGreater(r["flagged"], 0, r)


if __name__ == "__main__":
    unittest.main(verbosity=1)
