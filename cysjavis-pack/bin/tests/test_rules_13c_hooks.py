#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_rules_13c_hooks.py - unit 13c (TICKET-S1-RULES-13bc, RULING-S1-RULES-13bc-03; FIX 1; TARGETED): the owner's absolute
rules (CORE, directives/ABSOLUTE_RULES.md) reach every seat as TEXT exactly once per event - the hook half.

13c TARGETED (codex r2 R2-M1 - a pointer is not a delivery): counted is the CORE TEXT in what the seat receives; a "read X if
needed" pointer counts 0.
  - inject-context.sh prints the CORE TEXT for EVERY seat with a role (built-in roles, custom roles such as scan-bot, the CEO)
    on every source (startup, resume, clear, compact) - its output stays under Claude Code's 10,000-character inline limit
    here, while session-start.sh's spills (role directive), so session-start.sh prints NO text, only its preview pointer;
  - ONE exception (T2 - no duplicate): the CLI left `state/core-paste.<CYS_SURFACE_ID>` for this very event because its paste
    carries the text (launch-agent `source=launch` before its spawn - startup/resume; cycle-agent `source=clear` right after
    its /clear) - then inject-context.sh prints the conditional pointer and consumes the marker. Any other marker (another
    seat, another source, older than 120 s, from the future, malformed, a link) or none: the text (a duplicate, never an
    absence);
  - the degraded inject path (no child process, no clock) prints the text for every seat, markers ignored;
  - the CEO also gets the 13b detail pointer (P4); a stale env `CYS_ROLE=master` the daemon names as a worker gets the text
    but not the detail pointer.
"Promoted" is the ONE meaning of `cys::pack::ceo_promoted_in`; the hook copy (`_lib.sh` cys_ceo_promoted) is bound here to
bin/tests/fixtures/ceo-promoted-cases.json like the other readers. The pointer texts and the marker format equal the Rust
ones (pinned here). Live-untouched: scratch HOME / pack / cwd per case (each cwd has its own _round/SESSION_STATE.md, so the
hook's upward search stops there), stub `cys` (no daemon), PATH = stubs + /usr/bin:/bin. POSIX only.
Run: python3 -I -B test_rules_13c_hooks.py
"""
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
PACK_SRC = os.path.normpath(os.path.join(SELF, "..", ".."))
REPO = os.path.dirname(PACK_SRC)
HOOKS = os.path.join(PACK_SRC, "hooks")
CORE_SRC = os.path.join(PACK_SRC, "directives", "ABSOLUTE_RULES.md")
FIXTURE = os.path.join(SELF, "fixtures", "ceo-promoted-cases.json")
BASH = shutil.which("bash") or "/bin/bash"
SEPARATOR = "\n---\n\n# [본문 — 표준 MASTER 운영 계약 전문]\n\n"
L0_BANNER = "■ 불변 정체·절대규칙 (L0 · soul.md ANCHOR — 매 부팅 재확립)"
BOTH_FILES = ("★모든 좌석의 절대규칙: directives/ABSOLUTE_RULES.md(영문 핵심 — 세션 시작에 붙는다)와 "
              "directives/ABSOLUTE_RULES_FULL.md(오너 원문 — 경로로 읽는다)")
POINTER_HEAD = "■ ABSOLUTE_RULES.md: if this conversation does not already hold the owner's absolute rules"
DETAIL_HEAD = "■ MASTER_13B_DETAIL.md: the master's 0.15.2 working rules"
PREVIEW_MARK = "Read 도구로 끝까지"
SOURCES = ("startup", "resume", "clear", "compact")
INLINE_LIMIT = 10000   # Claude Code: hook output over 10,000 characters is saved to a file, the model sees a 2,000-char preview
LOUD = "ABSOLUTE_RULES.md (the owner's absolute rules) cannot be read"


def core_first_line():
    with open(CORE_SRC, encoding="utf-8") as fh:
        return fh.readline().rstrip("\n")


def core_text():
    with open(CORE_SRC, encoding="utf-8") as fh:
        return fh.read()


def _exec(path, body):
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(body)
    os.chmod(path, 0o755)


class Seat(object):
    def __init__(self, master="plain", daemon_role=""):
        self.tmp = tempfile.mkdtemp(prefix="r13c-")
        self.home = os.path.join(self.tmp, "home")
        self.pack = os.path.join(self.tmp, "pack")
        self.cwd = os.path.join(self.tmp, "work")
        self.bindir = os.path.join(self.tmp, "stubbin")
        dirs = os.path.join(self.pack, "directives")
        for d in (self.home, dirs, os.path.join(self.cwd, "_round"), self.bindir):
            os.makedirs(d, exist_ok=True)
        with open(os.path.join(self.cwd, "_round", "SESSION_STATE.md"), "w", encoding="utf-8") as fh:
            fh.write("# fixture state\n")
        for d in ("WORKER", "CSO", "REVIEWER"):
            with open(os.path.join(dirs, "%s_DIRECTIVE.md" % d), "w", encoding="utf-8") as fh:
                fh.write("# %s\nDIRECTIVE-BODY-%s\n" % (d, d))
        body = "# MASTER\nDIRECTIVE-BODY-MASTER\n"
        if master == "ceo":
            body = "# CEO 머리말 (master of master)\n" + SEPARATOR + body
        self.master = os.path.join(dirs, "MASTER_DIRECTIVE.md")
        with open(self.master, "w", encoding="utf-8") as fh:
            fh.write(body)
        if master == "unreadable":
            os.chmod(self.master, 0)
        shutil.copyfile(CORE_SRC, os.path.join(dirs, "ABSOLUTE_RULES.md"))
        with open(os.path.join(self.pack, "soul.md"), "w", encoding="utf-8") as fh:
            fh.write("# soul\n## 정체\n- x\n")
        role_answer = ('[ "$1" = surface-role ] && { printf "%%s\\n" "%s"; exit 0; }\n' % daemon_role) if daemon_role else ""
        _exec(os.path.join(self.bindir, "cys"), "#!/bin/sh\n%sexit 0\n" % role_answer)
        _exec(os.path.join(self.bindir, "ps"), "#!/bin/sh\necho '9000 claude /x/claude'\n")
        _exec(os.path.join(self.bindir, "lsof"), "#!/bin/sh\nprintf 'n%s\\n' \"$PWD\"\n")
        self.fakepy = os.path.join(self.bindir, "fakepy")
        _exec(self.fakepy, "#!/bin/sh\nexit 1\n")

    def env(self, role, degraded=False):
        env = {k: v for k, v in os.environ.items() if not k.startswith("CYS_") and not k.startswith("_CYS_")}
        env.update({"PATH": self.bindir + os.pathsep + "/usr/bin" + os.pathsep + "/bin", "HOME": self.home,
                    "CYS_PACK_DIR": self.pack, "CYS_ROOT": self.tmp, "TMPDIR": self.tmp, "CYS_ROLE": role,
                    "CYS_SURFACE_ID": "3"})
        if degraded:
            env["CYS_PY"] = self.fakepy
        return env

    def mark_path(self, sid="3"):
        return os.path.join(self.pack, "state", "core-paste.%s" % sid)

    def mark(self, source, age=0, sid="3", raw=None):
        """The CLI's marker (cys.rs core_paste_mark): `source=<s>\\nts=<epoch s>\\n`, `age` seconds old."""
        os.makedirs(os.path.join(self.pack, "state"), exist_ok=True)
        body = raw if raw is not None else "source=%s\nts=%d\n" % (source, int(time.time()) - age)
        with open(self.mark_path(sid), "w", encoding="utf-8") as fh:
            fh.write(body)
        return self.mark_path(sid)

    def run(self, hook, role, source, degraded=False, env=None):
        payload = json.dumps({"source": source, "cwd": self.cwd, "transcript_path": ""})
        e = self.env(role, degraded)
        e.update(env or {})
        e = {k: v for k, v in e.items() if v is not None}
        return subprocess.run([BASH, os.path.join(HOOKS, hook)], input=payload, capture_output=True, text=True,
                              encoding="utf-8", env=e, cwd=self.cwd, timeout=120)

    def both(self, role, source):
        return self.run("session-start.sh", role, source), self.run("inject-context.sh", role, source)

    def cleanup(self):
        for root, dirs, files in os.walk(self.tmp):
            for n in dirs + files:
                try:
                    os.chmod(os.path.join(root, n), 0o700)
                except OSError:
                    pass
        shutil.rmtree(self.tmp, ignore_errors=True)


def counts(r):
    """(CORE text copies, conditional pointers to CORE) in one hook's stdout. TEXT = the CORE's first line as a line of its own,
    and it must equal the number of WHOLE copies of the file (no partial paste counts); a pointer is either the pointer line or
    the preview line that names directives/ABSOLUTE_RULES.md - reported apart, never counted as text."""
    lines = r.stdout.split("\n")
    text = lines.count(core_first_line())
    assert text == r.stdout.count(core_text()), "a partial CORE copy: %d first lines, %d whole" % (text, r.stdout.count(core_text()))
    ptr = sum(1 for l in lines if l.startswith(POINTER_HEAD))
    ptr += sum(1 for l in lines if PREVIEW_MARK in l and "ABSOLUTE_RULES.md" in l)
    return text, ptr


class ADepartmentWithoutRulesOfItsOwn(unittest.TestCase):
    """0156-DEPTRULES: made after head office switched over, a department has no rule file. No answer of the program: head office's set."""
    def seat(self, own=()):
        seat = Seat()
        self.addCleanup(seat.cleanup)
        office, seat.pack = seat.pack, os.path.join(seat.tmp, "pack-dept-a b")
        for n in ("OVERSEER_DIRECTIVE", "RSI_LEARNING_DIRECTIVE"):
            with open(os.path.join(office, "directives", n + ".md"), "w", encoding="utf-8") as fh:
                fh.write("# %s\n" % n)
        os.makedirs(os.path.join(seat.pack, "directives"))
        os.makedirs(os.path.join(seat.home, ".claude"))
        with open(os.path.join(seat.home, ".claude", "soul.md"), "w", encoding="utf-8") as fh:
            fh.write("## AN-OLD-SOUL\n")
        for rel in own:
            with open(os.path.join(seat.pack, rel), "w", encoding="utf-8") as fh:
                fh.write("## OF-THE-DEPARTMENT\n")
        return seat, office

    def test_the_absolute_rules_and_the_soul_come_from_head_office_and_every_path_is_where_the_file_is(self):
        for own in ((), ("soul.md",)):
            for degraded in (False, True):
                for role in ("worker", "master", "scan-bot"):
                    with self.subTest(own=own, degraded=degraded, role=role):
                        seat, office = self.seat(own)
                        out = seat.run("inject-context.sh", role, "startup", degraded).stdout
                        self.assertIn(core_text().rstrip("\n"), out)
                        self.assertNotIn(LOUD, out)
                        self.assertIn("cat '%s'" % os.path.join(office, "soul.md"), out)
                        self.assertIn(os.path.join(office, "directives", "ABSOLUTE_RULES_FULL.md"), out)
                        for word in ("AN-OLD-SOUL", "OF-THE-DEPARTMENT", BOTH_FILES, seat.pack + "/soul.md", seat.pack + "/directives"):
                            self.assertNotIn(word, out)

    def test_the_pointer_and_the_line_over_the_cap_name_head_offices_file(self):
        seat, office = self.seat()
        law = os.path.join(office, "directives", "ABSOLUTE_RULES.md")
        seat.mark("clear")
        self.assertIn("read %s whole now" % law, seat.run("inject-context.sh", "worker", "clear").stdout)
        self.assertIn("read %s whole now" % law, seat.run("session-start.sh", "scan-bot", "clear").stdout)
        with open(law, "a", encoding="utf-8") as fh:
            fh.write("one more line of a user\n" * 200)
        out = seat.run("inject-context.sh", "worker", "startup").stdout
        self.assertIn("read the whole file: %s" % law, out)
        self.assertNotIn(seat.pack + "/directives", out)


class PredicateMatchesTheSharedFixture(unittest.TestCase):
    def test_every_fixture_row(self):
        with open(FIXTURE, encoding="utf-8") as fh:
            cases = json.load(fh)["cases"]
        lib = os.path.join(HOOKS, "_lib.sh")
        self.assertGreaterEqual(len(cases), 16)
        for c in cases:
            with self.subTest(case=c["name"]):
                t = tempfile.mkdtemp(prefix="r13c-fx-")
                self.addCleanup(shutil.rmtree, t, True)
                dd = os.path.join(t, "directives")
                os.makedirs(dd)
                md = os.path.join(dd, "MASTER_DIRECTIVE.md")
                if c["md"] is not None:
                    with open(md, "wb") as fh:
                        fh.write(c["md"].encode("utf-8"))
                pre, kind = md + ".pre-ceo", c["pre_ceo"]
                if kind == "file":
                    open(pre, "w").close()
                elif kind == "dangling-link":
                    os.symlink(os.path.join(t, "nowhere"), pre)
                elif kind == "directory":
                    os.makedirs(pre)
                elif kind == "unreadable":
                    open(pre, "w").close()
                    os.chmod(pre, 0)
                    self.addCleanup(os.chmod, pre, 0o600)
                r = subprocess.run([BASH, "-c", '_CYS_LIB_DEFINE_ONLY=1; . "$1"; cys_ceo_promoted "$2"; echo "rc=$?"',
                                    "_", lib, t], capture_output=True, text=True, timeout=30)
                self.assertEqual(r.stdout.strip().splitlines()[-1:], ["rc=%d" % (0 if c["promoted"] else 1)], r.stderr)


class CoreTextOncePerEvent(unittest.TestCase):
    # (pack kind, env role): the CEO, a department head, workers (one in the CEO's pack), cso, reviewers, a custom role.
    SEATS = (("ceo", "master"), ("plain", "master"), ("plain", "worker"), ("ceo", "worker-3"), ("plain", "cso-1"),
             ("ceo", "cso"), ("plain", "reviewer-codex"), ("plain", "reviewer-gemini"), ("plain", "scan-bot"))

    def ok(self, r):
        self.assertEqual(r.returncode, 0, r.stderr[-400:])
        return counts(r)

    def detail(self, r):
        return sum(1 for l in r.stdout.split("\n") if l.startswith(DETAIL_HEAD))

    def test_every_seat_gets_the_text_once_from_the_hooks_on_every_source(self):
        """No CLI paste on this event (manual /clear, compaction, a hand-started or --cmd seat, a resume without the CLI):
        inject-context.sh carries the TEXT once; session-start.sh none (its preview line is a pointer)."""
        for kind, role in self.SEATS:
            s = Seat(kind)
            self.addCleanup(s.cleanup)
            for src in SOURCES:
                with self.subTest(role=role, pack=kind, source=src):
                    ss, ic = s.both(role, src)
                    (ss_t, ss_p), (ic_t, ic_p) = self.ok(ss), self.ok(ic)
                    self.assertEqual((ss_t, ic_t), (0, 1), "TEXT: session-start 0 + inject-context 1 = 1")
                    self.assertEqual(ic_p, 0, "inject-context: the text, not a pointer")
                    self.assertEqual(ss_p, 1, "session-start: its preview line (a fallback pointer, counts 0)")
                    self.assertEqual(self.detail(ic), int(kind == "ceo" and role == "master"), "the 13b detail pointer: the CEO only")
                    if role != "scan-bot":
                        preview = next(l for l in ss.stdout.split("\n") if PREVIEW_MARK in l)
                        self.assertEqual("MASTER_13B_DETAIL" in preview, role == "master", "the detail file only for a master")
                    else:
                        self.assertNotIn("DIRECTIVE-BODY-WORKER", ss.stdout, "no worker directive for a custom role")
                    self.assertLess(len(ic.stdout), INLINE_LIMIT, "inject-context stays inline (%d chars)" % len(ic.stdout))

    def test_a_cli_paste_marker_moves_the_text_to_the_paste(self):
        """The CLI's paste carries the text for this event: the hook prints the pointer, consumes the marker, and the next
        event without a paste gets the text again."""
        for kind, role in (("plain", "worker"), ("plain", "master"), ("plain", "scan-bot"), ("ceo", "reviewer-codex")):
            s = Seat(kind)
            self.addCleanup(s.cleanup)
            for mark, src in (("launch", "startup"), ("launch", "resume"), ("clear", "clear")):
                with self.subTest(role=role, marker=mark, source=src):
                    path = s.mark(mark)
                    ss, ic = s.both(role, src)
                    self.assertEqual((self.ok(ss)[0], self.ok(ic)), (0, (0, 1)), "TEXT 0 from the hooks: the paste carries it")
                    self.assertFalse(os.path.exists(path), "the marker is consumed")
                    again = s.run("inject-context.sh", role, src)
                    self.assertEqual(self.ok(again), (1, 0), "consumed: the next event without a paste gets the text")

    def test_a_marker_that_is_not_for_this_event_leaves_the_text(self):
        """A duplicate is acceptable, an absence is not: every marker that does not name THIS seat, THIS source and the last
        120 s leaves the hook to print the text."""
        cells = (
            ("launch on clear", dict(mark="launch"), "clear", None, True),
            ("launch on compact", dict(mark="launch"), "compact", None, True),
            ("clear on startup", dict(mark="clear"), "startup", None, True),
            ("clear on compact", dict(mark="clear"), "compact", None, True),
            ("older than 120 s", dict(mark="clear", age=121), "clear", None, False),
            ("from the future", dict(mark="clear", age=-60), "clear", None, False),
            ("another seat", dict(mark="clear", sid="4"), "clear", None, True),
            ("malformed stamp", dict(mark="clear", raw="source=clear\nts=soon\n"), "clear", None, False),
            ("no stamp", dict(mark="clear", raw="source=clear\n"), "clear", None, False),
            ("no surface id", dict(mark="clear"), "clear", {"CYS_SURFACE_ID": None}, True),
            ("a non-numeric surface id", dict(mark="clear"), "clear", {"CYS_SURFACE_ID": "3;x"}, True),
        )
        for name, mk, src, extra, kept in cells:
            s = Seat("plain")
            self.addCleanup(s.cleanup)
            with self.subTest(cell=name):
                path = s.mark(mk["mark"], age=mk.get("age", 0), sid=mk.get("sid", "3"), raw=mk.get("raw"))
                ic = s.run("inject-context.sh", "worker", src, env=extra)
                self.assertEqual(self.ok(ic), (1, 0), "the text")
                self.assertEqual(os.path.exists(path), kept, "kept (another event may still come) / removed (stale)")
        s = Seat("plain")
        self.addCleanup(s.cleanup)
        target = s.mark("clear", sid="target")
        os.makedirs(os.path.join(s.pack, "state"), exist_ok=True)
        os.symlink(target, s.mark_path("3"))
        with self.subTest(cell="a link"):
            self.assertEqual(self.ok(s.run("inject-context.sh", "worker", "clear")), (1, 0), "a link is never honored")

    def test_a_stale_env_master_that_the_daemon_names_a_worker_gets_the_text_but_no_detail(self):
        s = Seat("ceo", daemon_role="worker")
        self.addCleanup(s.cleanup)
        ic = s.run("inject-context.sh", "master", "startup")
        self.assertEqual(self.ok(ic), (1, 0))
        self.assertEqual(self.detail(ic), 0)

    def test_the_degraded_inject_path_prints_the_text_for_every_seat(self):
        for kind, role in (("ceo", "master"), ("plain", "worker"), ("plain", "scan-bot")):
            s = Seat(kind)
            self.addCleanup(s.cleanup)
            for src in ("startup", "clear"):
                with self.subTest(role=role, source=src):
                    s.mark("launch" if src == "startup" else "clear")
                    ic = s.run("inject-context.sh", role, src, degraded=True)
                    self.assertIn("degraded", ic.stdout)
                    self.assertEqual(self.ok(ic), (1, 0), "degraded: no clock for the marker - the text (a duplicate at most)")

    def test_a_master_that_cannot_be_read_prints_core_never_zero(self):
        if hasattr(os, "geteuid") and os.geteuid() == 0:
            self.skipTest("permission bits are not enforced for root")
        s = Seat("unreadable")
        self.addCleanup(s.cleanup)
        ic = s.run("inject-context.sh", "master", "startup")
        self.assertEqual(self.ok(ic)[0], 1)

    def test_the_l0_block_names_both_files_once(self):
        s = Seat("ceo")
        self.addCleanup(s.cleanup)
        ic = s.run("inject-context.sh", "master", "startup")
        lines = ic.stdout.split("\n")
        self.assertIn(L0_BANNER, lines)
        self.assertEqual(lines.count(BOTH_FILES), 1)

    def test_an_unusable_core_is_one_loud_line_and_never_blocks(self):
        """P2 (FIX 1) on the hook side: a missing, FIFO, folder or blank CORE is never opened for reading (the FIFO would
        block) - ONE loud line, in time; the normal and the degraded paths alike."""
        for kind in ("missing", "fifo", "folder", "blank"):
            for role, degraded in (("worker", False), ("master", False), ("worker", True)):
                s = Seat("ceo" if role == "master" else "plain")
                self.addCleanup(s.cleanup)
                core = os.path.join(s.pack, "directives", "ABSOLUTE_RULES.md")
                os.remove(core)
                if kind == "fifo":
                    os.mkfifo(core)
                elif kind == "folder":
                    os.makedirs(core)
                elif kind == "blank":
                    with open(core, "w", encoding="utf-8") as fh:
                        fh.write("\n  \n\t\n")
                with self.subTest(core=kind, role=role, degraded=degraded):
                    t0 = time.monotonic()
                    ic = s.run("inject-context.sh", role, "clear", degraded=degraded)
                    self.assertLess(time.monotonic() - t0, 60, "the hook returned in time")  # wallclock: guard 60 s only bounds a hook that would block on the FIFO core (s.run has timeout=120); correct code never opens it and returns at once
                    self.assertEqual(self.ok(ic)[0], 0)
                    self.assertEqual(ic.stdout.count(LOUD), 1, ic.stdout[-600:])

    def test_a_core_over_the_cap_is_cut_with_one_loud_line(self):
        s = Seat("plain")
        self.addCleanup(s.cleanup)
        with open(os.path.join(s.pack, "directives", "ABSOLUTE_RULES.md"), "w", encoding="utf-8") as fh:
            fh.write("# BIG CORE\n" + "x" * 9000 + "\n")
        ic = s.run("inject-context.sh", "worker", "clear")
        self.assertEqual(ic.returncode, 0, ic.stderr[-400:])
        self.assertEqual(ic.stdout.count("only the first 8,192 are shown"), 1)
        self.assertIn("# BIG CORE\n" + "x" * 8181 + "\n", ic.stdout)


class MarkerFormatMatchesTheRustOne(unittest.TestCase):
    def test_the_hook_reads_exactly_what_cys_rs_writes(self):
        with open(os.path.join(HOOKS, "_lib.sh"), encoding="utf-8") as fh:
            lib = fh.read()
        with open(os.path.join(REPO, "src", "bin", "cys.rs"), encoding="utf-8") as fh:
            rs = fh.read()
        self.assertIn('dir.join("state").join(format!("core-paste.{sid}"))', rs)
        self.assertIn('format!("source={source}\\nts={ts}\\n")', rs)
        self.assertIn('_cpt_f="${1%/}/state/core-paste.${_cpt_sid}"', lib)
        self.assertIn("launch:startup|launch:resume|clear:clear) rm -f", lib)
        written = set(re.findall(r'core_paste_mark\(&cys::pack::pack_dir\(\), sid, "(\w+)"\);', rs))
        self.assertEqual(written, {"launch", "clear"}, "the sources the CLI writes are the ones the hook honors")


class PointerTextsMatchTheRustOnes(unittest.TestCase):
    def test_the_hook_and_cys_rs_pointer_lines_are_the_same_words(self):
        with open(os.path.join(HOOKS, "_lib.sh"), encoding="utf-8") as fh:
            lib = fh.read()
        with open(os.path.join(REPO, "src", "bin", "cys.rs"), encoding="utf-8") as fh:
            rs = fh.read()
        sh_core = re.search(r'_ccpl="(.*?)"\n', lib).group(1).replace('\\"', '"').replace("${CYS_RULES_ROOT}", "{}")  # the folder of the rules: the pack's own, or head office's (0156-DEPTRULES)
        sh_detail = re.search(r"cys_master_detail_line\(\) \{.*?printf '%s' \"(.*?)\"\n", lib, re.S).group(1).replace("${1%/}", "{}")
        rs_core = re.search(r'fn core_pointer_line\(.*?format!\(\s*"(.*?)",', rs, re.S).group(1).replace('\\"', '"')
        rs_detail = re.search(r'fn master_detail_line\(.*?format!\(\s*"(.*?)",', rs, re.S).group(1)
        self.assertEqual(sh_core, rs_core)
        self.assertEqual(sh_detail, rs_detail)
        self.assertTrue(sh_core.startswith(POINTER_HEAD) and sh_detail.startswith(DETAIL_HEAD))


if __name__ == "__main__":
    unittest.main()
