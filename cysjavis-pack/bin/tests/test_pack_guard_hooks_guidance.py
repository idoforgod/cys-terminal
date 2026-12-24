#!/usr/bin/env python3
"""F10-B (0.14.50): pack-guard.sh carries the guidance sentence for an edit under hooks/ - and only there.

Pins (lane A's Rust test pins the const + CLI output; this file pins the hook side, per INTERFACE-F10-laneA.md section 2):
  (A5795, rule 0: the hook holds no sentence of its own any more - it prints what `cys pack-ownership <rel> --guide pack-guard`
   returns; the stub hands out the words of src/pack.rs, so the pins below read the same words through the whole path)
  1. the three literal strings are in the one origin: `~/.cys/local/hooks/<이벤트>.d/`, `cys repair begin --files`, `cys repair record`
     (0.15.0 M2, design v0.5 §2-1/§4-2: the old third route "make a proposal patch for the product" pointed the fix away
     from this Jarvis; the guidance now names the repair ledger and must not carry the old route — asserted below)
  2. the hook, run for an edit of a hooks/ file of a system-owned pack file, prints the sentence with `<rel>` = that path
  3. an edit outside hooks/ does not get the sentence (no spread of the text)
  4. the sentence in the hook is the SAME words as the const HOOKS_LOCAL_GUIDANCE in src/pack.rs (one origin; only <rel> differs)
  5. the hook stays non-blocking: exit 0, valid JSON additionalContext
POSIX only (bash hook); Windows runs pack-guard through run_bootstrap_health H-WIN-6."""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
PACK = os.path.dirname(os.path.dirname(HERE))
ROOT = os.path.dirname(PACK)
HOOK = os.path.join(PACK, "hooks", "pack-guard.sh")
PACK_RS = os.path.join(ROOT, "src", "pack.rs")
BASH = shutil.which("bash") or "/bin/bash"
LITERALS = ("~/.cys/local/hooks/<이벤트>.d/", "cys repair begin --files", "cys repair record")
# RULINGS AH1: the taught call is the one the daemon accepts (--trigger is required, AD10), begin comes BEFORE
# the edit, and a boot-critical / protection-related hook goes through the working copy + submit.
CALL_LITERALS = ("--trigger <계기>(owner-order · grant · update 중 하나)", "고치기 전에", "repairs/R-<n>/staging/",
                 "리뷰어1의 검증과 리뷰어2의 감사 서명을 받은 뒤 cys repair submit")
# RULINGS AM2: a line an agent can run verbatim carries no shell pipe — `a|b|c` run as is pipes the command and
# records a false `owner-order` origin (AD10). AM1: the general message ③ says worker / begin BEFORE / working copy.
GENERAL_3 = ("「스스로 해결」 수리는 워커가 한다 — 고치기 전에 cys repair begin 으로 시작하고", "cys repair submit 으로 최종 승인")
# the old route, split so this file itself carries no such phrase (shipped-string sweep A-1-05)
OLD_ROUTE = ("--pro" + "pose", "제안" + " 패치", "pack-merge --file hooks/guard.sh --pro" + "pose")


def rust_const(name="HOOKS_LOCAL_GUIDANCE"):
    with open(PACK_RS, encoding="utf-8") as f:
        m = re.search(r'pub const %s: &str = "((?:[^"\\]|\\.)*)";' % name, f.read())
    return m.group(1) if m else None


def rust_guide(rel):
    """What `cys pack-ownership <rel> --guide pack-guard` prints on a Mac (src/pack.rs script_guide)."""
    words = rust_const("GUIDE_PACK_GUARD")
    if rel.startswith("hooks/"):
        words += " " + rust_const()
    return words.replace("<rel>", rel)


def run_hook(rel, own="system", guide=None, guide_rc=0):
    tmp = tempfile.mkdtemp(prefix="f10b-")
    try:
        binp = os.path.join(tmp, "bin")
        os.makedirs(binp)
        stub = os.path.join(binp, "cys")
        said = os.path.join(tmp, "guide.txt")
        with open(said, "w", encoding="utf-8") as f:
            f.write(rust_guide(rel) if guide is None else guide)
        with open(stub, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\ncase \"$*\" in 'pack-ownership %s --guide pack-guard') cat '%s'; exit %d;; *--guide*) exit 2;; esac\n"
                    'case "$1" in pack-ownership) echo %s; exit 0;; esac\nexit 0\n' % (rel, said, guide_rc, own))
        os.chmod(stub, 0o755)
        pack = os.path.join(tmp, "pack")
        os.makedirs(os.path.join(pack, "hooks"))
        env = {k: v for k, v in os.environ.items() if not k.startswith("CYS_") and not k.startswith("_CYS_")}
        env.update({"HOME": os.path.join(tmp, "home"), "CYS_PACK_DIR": pack, "TMPDIR": os.path.join(tmp, "stamps"),
                    "PATH": binp + os.pathsep + "/usr/bin" + os.pathsep + "/bin"})
        payload = json.dumps({"tool_input": {"file_path": os.path.join(pack, rel)}, "session_id": "s1"})
        r = subprocess.run([BASH, HOOK], input=payload, capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
        return r
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def context_of(r):
    if not r.stdout.strip():
        return ""
    return json.loads(r.stdout)["hookSpecificOutput"]["additionalContext"]


class PackGuardHooksGuidance(unittest.TestCase):
    def test_1_literals_are_in_the_one_origin_and_the_hook_asks_for_them(self):
        with open(HOOK, encoding="utf-8") as f:
            src = f.read()
        for lit in LITERALS:
            self.assertIn(lit, rust_const(), "HOOKS_LOCAL_GUIDANCE must carry %r" % lit)
        for old in OLD_ROUTE[:2]:
            self.assertNotIn(old, src, "pack-guard.sh still carries the old proposal route %r" % old)
        self.assertIn('cys pack-ownership "$REL" --guide pack-guard', src, "a5795 B12 pack-guard: does not ask cys for its words")
        for own_words in ("cys repair submit", "승인"):
            self.assertNotIn(own_words, src, "a5795 B12 pack-guard: still carries its own words %r" % own_words)

    def test_2_edit_under_hooks_prints_the_sentence_with_the_path(self):
        r = run_hook("hooks/guard.sh")
        self.assertEqual(r.returncode, 0, r.stderr[-300:])
        ctx = context_of(r)
        for lit in LITERALS:
            self.assertIn(lit, ctx, "hook output lacks %r: %r" % (lit, ctx[:400]))
        self.assertIn("cys repair begin --files hooks/guard.sh --trigger <계기>(owner-order · grant · update 중 하나)", ctx)
        self.assertNotIn("owner-order|", ctx, "a filled-in runnable line must not carry shell pipe alternatives (AM2)")
        for lit in CALL_LITERALS:
            self.assertIn(lit, ctx, "hook output lacks %r" % lit)
        for old in OLD_ROUTE:
            self.assertNotIn(old, ctx, "the hook still sends the fix away: %r" % old)

    def test_3_edit_outside_hooks_does_not_get_the_sentence(self):
        r = run_hook("bin/javis_x.py")
        self.assertEqual(r.returncode, 0)
        ctx = context_of(r)
        self.assertIn("pack-guard", ctx, "control: the ordinary warning still prints")
        for lit in GENERAL_3:
            self.assertIn(lit, ctx, "general message ③ lacks %r (RULINGS AM1)" % lit)
        self.assertNotIn("begin·record", ctx)
        self.assertNotIn("~/.cys/local/hooks/<이벤트>.d/", ctx)
        self.assertNotIn("hooks/ 아래 vendor 파일의 수정은", ctx)

    def test_4_same_words_as_the_rust_const(self):
        const = rust_const()
        self.assertIsNotNone(const, "HOOKS_LOCAL_GUIDANCE not found in src/pack.rs")
        r = run_hook("hooks/guard.sh")
        ctx = context_of(r)
        self.assertIn(const.replace("<rel>", "hooks/guard.sh"), ctx,
                      "the hook's sentence differs from the one origin in src/pack.rs")
        for old in OLD_ROUTE[:2]:
            self.assertNotIn(old, const, "HOOKS_LOCAL_GUIDANCE still carries the old proposal route %r" % old)
        for lit in CALL_LITERALS:
            self.assertIn(lit, const, "HOOKS_LOCAL_GUIDANCE lacks %r (RULINGS AH1, AM2, AM3)" % lit)
        self.assertNotIn("|", const, "no shell pipe character in the printed guidance (RULINGS AM2)")
        self.assertLess(const.index("cys repair begin"), const.index("cys repair record"),
                        "begin must be taught before record (begin stores the pre-image)")

    def test_6_prints_exactly_what_cys_returns(self):
        # A5795 (rule 0 · CEO A5840): Rust decides what this system's user can do; the hook prints it as it came
        for rel in ("hooks/guard.sh", "bin/javis_x.py"):
            said = "[pack-guard] '%s' 이 운영체제의 문장 — `x` $HOME \"q\" 최종 승인은 아직 윈도우에서 받을 수 없습니다" % rel
            r = run_hook(rel, guide=said)
            self.assertEqual(r.returncode, 0, r.stderr[-300:])
            self.assertEqual(context_of(r), said, "a5795 B12 pack-guard: not the words cys returned")

    def test_7_a_cys_without_the_sentence_gets_a_line_that_promises_nothing(self):
        for said, rc in (("", 2), ("system\n", 0)):     # an older binary: no such flag · an answer that is no sentence
            r = run_hook("hooks/guard.sh", guide=said, guide_rc=rc)
            self.assertEqual(r.returncode, 0, r.stderr[-300:])
            ctx = context_of(r)
            self.assertIn("[pack-guard] 'hooks/guard.sh'", ctx)
            self.assertNotIn("승인", ctx, "a5795 B12 pack-guard: promises without an answer")
            self.assertNotIn("repair submit", ctx)

    def test_5_non_system_file_is_silent_and_exit_zero(self):
        r = run_hook("hooks/mine.sh", own="custom")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(r.stdout.strip(), "", "a custom (non vendor) file must stay silent")


if __name__ == "__main__":
    if os.name == "nt":
        print("SKIP: POSIX-only (bash hook); Windows: run_bootstrap_health H-WIN-6")
        sys.exit(0)
    unittest.main(verbosity=2)
