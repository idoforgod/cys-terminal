#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_inject_budget.py - S1-SMARTWORK item 4: rules-file budget.

(a) javis_inject_budget.py, READ-ONLY: bytes and lines of the files a seat is started with (soul, role directive,
    memory index, CLAUDE.md) against a budget, largest '## ' sections first. Primary (Claude Code docs, memory):
    "target under 200 lines per CLAUDE.md file. Longer files consume more context and reduce adherence."
(b) inject-context.sh: the existing SOUL_CAP bloat line names the tool when the tool is there - one line, nothing
    when under the cap, nothing added when the tool is missing. The hook never runs the tool.

Pinned:
  B1  report: every file with bytes, lines and budget; OVER marks the right ones; sections largest first
  B2  read-only: every input keeps its bytes and mtime; nothing is created in the pack
  B3  all small -> "over budget: 0"; an absent CLAUDE.md is reported as absent, not hidden; no pack -> exit 2
  B4  the tool's soul byte cap equals the hook's SOUL_CAP (one number, two readers)
  B5  hook, soul under the cap            -> no bloat line, no tool name (0 bytes added)
  B6  hook, soul over the cap, tool there  -> the bloat line names the tool, once, on that same line, exit 0
  B7  hook, soul over the cap, tool missing or broken -> bloat line as before (no tool name when missing), exit 0
  B8  the tool text quotes the primary line and says it never trims or rewrites
    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_inject_budget.py
POSIX-only for the hook cases (B5-B7), like the other inject-context pins.
"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
TOOL = os.environ.get("INJECT_BUDGET_UNDER_TEST") or os.path.normpath(
    os.path.join(SELF, "..", "javis_inject_budget.py"))
HOOK = os.environ.get("INJECT_HOOK_UNDER_TEST") or os.path.normpath(
    os.path.join(SELF, "..", "..", "hooks", "inject-context.sh"))
TOOL_NAME = "javis_inject_budget.py"
BLOAT_MARK = "이 주입은 제목 목록이라 잘린 것은 없다"

sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("l0_harness", os.path.join(SELF, "test_inject_context_soul_l0.py"))
l0 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(l0)


def big_soul(n_big=40000):
    return ("# soul\n## 작은 절\n짧다.\n## 큰 절\n" + "가" * (n_big // 3) + "\n## 중간 절\n" + "x\n" * 300)


# runs the tool with a stdout that ends lines with CRLF - what text-mode stdout does on Windows
CRLF_CHILD = ("import runpy, sys\n"
              "sys.stdout.reconfigure(newline='\\r\\n')\n"
              "sys.argv = sys.argv[1:]\n"
              "runpy.run_path(sys.argv[0], run_name='__main__')\n")


def spawn_tool(args, env=None, child=(TOOL,)):
    e = dict(os.environ if env is None else env)
    # -X utf8 = the UTF-8 mode a cys pane gives the tool (PYTHONUTF8=1, which -I drops): without it a Windows pipe is in
    # the ANSI code page and the Korean section titles cannot be printed
    return subprocess.run([sys.executable, "-X", "utf8", "-I", "-B", *child] + list(args), env=e,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)


def run_tool(*args, env=None, child=(TOOL,)):
    p = spawn_tool(args, env=env, child=child)
    out = p.stdout.decode("utf-8", "replace") + p.stderr.decode("utf-8", "replace")
    return p.returncode, out.replace("\r\n", "\n")  # the checks split on "\n"; Windows writes CRLF


class Rig(object):
    def __init__(self):
        self.tmp = tempfile.mkdtemp(prefix="injbud-")
        self.pack = os.path.join(self.tmp, "pack")
        self.cfg = os.path.join(self.tmp, "cfg")
        for d in (os.path.join(self.pack, "directives"), os.path.join(self.pack, "memory"), self.cfg):
            os.makedirs(d)

    def put(self, rel, text):
        p = os.path.join(self.pack, rel) if not rel.startswith("cfg:") else os.path.join(self.cfg, rel[4:])
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        return p

    def args(self, *extra):
        return ["--pack", self.pack, "--role", "worker-3", "--claude-md", os.path.join(self.cfg, "CLAUDE.md")] + list(extra)

    def snapshot(self):
        out = {}
        for root, dirs, files in os.walk(self.tmp):
            for n in files:
                p = os.path.join(root, n)
                st = os.stat(p)
                out[p] = (open(p, "rb").read(), st.st_mtime_ns)
        return out

    def close(self):
        shutil.rmtree(self.tmp, ignore_errors=True)


class ToolTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(os.path.isfile(TOOL), "tool under test missing: %s" % TOOL)
        self.r = Rig()

    def tearDown(self):
        self.r.close()

    def test_b1_report_and_sections_largest_first(self):
        self.check_b1(big_soul())

    def test_b1_same_report_through_a_crlf_stdout(self):
        """Windows on any host: a CRLF soul.md and a child whose stdout ends lines with CRLF - the same report."""
        soul = big_soul().replace("\n", "\r\n")
        child = ("-c", CRLF_CHILD, TOOL)
        self.check_b1(soul, child)
        raw = spawn_tool(self.r.args(), child=child).stdout
        self.assertIn(b"\r\n", raw, "fixture: the child did not write CRLF")
        self.assertNotIn(b"\r\r\n", raw, "the tool passed an input CR through into its output")

    def check_b1(self, soul, child=(TOOL,)):
        """the B1 checks on one soul.md"""
        self.r.put("soul.md", soul)
        self.r.put("directives/WORKER_DIRECTIVE.md", "# w\n" + "line\n" * 250)
        self.r.put("memory/MEMORY.md", "# m\n- one\n")
        self.r.put("cfg:CLAUDE.md", "# c\nrule\n")
        rc, out = run_tool(*self.r.args(), child=child)
        self.assertEqual(rc, 0, out)
        rows = {m.group(2): m.group(1) for m in re.finditer(r"(?m)^(OVER|ok)\s+.*?\s(soul|directive|memory|CLAUDE\.md)\s", out)}
        self.assertEqual(rows, {"soul": "OVER", "directive": "OVER", "memory": "ok", "CLAUDE.md": "ok"}, out)
        self.assertIn("over budget: 2", out)
        secs = re.findall(r"(?m)^\s+\d+ B\s+\d+ L\s+## (.+)$", out)
        self.assertEqual(secs[:3], ["큰 절", "중간 절", "작은 절"], out)

    def test_b2_read_only(self):
        self.r.put("soul.md", big_soul())
        self.r.put("directives/WORKER_DIRECTIVE.md", "# w\n")
        self.r.put("memory/MEMORY.md", "# m\n")
        self.r.put("cfg:CLAUDE.md", "# c\n")
        before = self.r.snapshot()
        rc, out = run_tool(*self.r.args())
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.r.snapshot(), before)

    def test_b3_all_small_absent_and_no_pack(self):
        self.r.put("soul.md", "# s\n## a\nb\n")
        self.r.put("directives/WORKER_DIRECTIVE.md", "# w\n")
        self.r.put("memory/MEMORY.md", "# m\n")
        rc, out = run_tool(*self.r.args())
        self.assertEqual(rc, 0, out)
        self.assertIn("over budget: 0", out)
        self.assertRegex(out, r"(?m)^absent\s.*CLAUDE\.md")
        rc, out = run_tool("--pack", os.path.join(self.r.tmp, "nope"), "--role", "worker")
        self.assertEqual(rc, 2, out)

    def test_b4_one_cap_two_readers(self):
        hook = open(HOOK, encoding="utf-8").read()
        m = re.search(r"(?m)^\s*SOUL_CAP=(\d+)\s*$", hook)
        self.assertIsNotNone(m, "SOUL_CAP= line not found in the hook")
        spec = importlib.util.spec_from_file_location("ib_ut", TOOL)
        ib = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(ib)
        self.assertEqual(ib.SOUL_CAP_BYTES, int(m.group(1)))

    def test_b8_primary_wording_and_never_trims(self):
        self.r.put("soul.md", "# s\n")
        rc, out = run_tool(*self.r.args())
        self.assertIn("target under 200 lines per CLAUDE.md file. Longer files consume more context and reduce adherence.", out)
        self.assertIn("never trims", out)


@unittest.skipIf(os.name == "nt", "the hook cases are POSIX-only, like the other inject-context pins")
class HookTest(unittest.TestCase):
    def setUp(self):
        self.c = l0.Case()

    def tearDown(self):
        self.c.cleanup()

    def bloat_lines(self, out):
        return [ln for ln in out.split("\n") if BLOAT_MARK in ln]

    def put_tool(self, body):
        d = os.path.join(self.c.pack, "bin")
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, TOOL_NAME), "w", encoding="utf-8") as f:
            f.write(body)

    def test_b5_under_cap_nothing(self):
        self.c.write_soul(l0.PLAIN_SOUL)
        self.put_tool(open(TOOL, encoding="utf-8").read() if os.path.isfile(TOOL) else "x\n")
        r = self.c.run("startup")
        self.assertEqual(r.returncode, 0, r.stderr[-400:])
        self.assertEqual(self.bloat_lines(r.stdout), [])
        self.assertNotIn(TOOL_NAME, r.stdout)

    def test_b6_over_cap_tool_present(self):
        self.c.write_soul(big_soul())
        self.put_tool("print('stub')\n")
        r = self.c.run("startup")
        self.assertEqual(r.returncode, 0, r.stderr[-400:])
        lines = self.bloat_lines(r.stdout)
        self.assertEqual(len(lines), 1, r.stdout[-800:])
        self.assertEqual(lines[0].count(TOOL_NAME), 1, lines[0])
        self.assertEqual(r.stdout.count(TOOL_NAME), 1, "the tool is named in the bloat line only")

    def test_b7_over_cap_tool_missing_or_broken(self):
        self.c.write_soul(big_soul())
        r = self.c.run("startup")
        self.assertEqual(r.returncode, 0, r.stderr[-400:])
        lines = self.bloat_lines(r.stdout)
        self.assertEqual(len(lines), 1, r.stdout[-800:])
        self.assertNotIn(TOOL_NAME, r.stdout)
        self.put_tool("\x00\x01 this is not python (\n")
        os.chmod(os.path.join(self.c.pack, "bin", TOOL_NAME), 0o000)
        r2 = self.c.run("startup")
        self.assertEqual(r2.returncode, 0, r2.stderr[-400:])
        self.assertEqual(len(self.bloat_lines(r2.stdout)), 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
