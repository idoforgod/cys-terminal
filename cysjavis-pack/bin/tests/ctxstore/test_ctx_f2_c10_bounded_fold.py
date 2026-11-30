#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c10_bounded_fold.py - FIX 2 item C10 (gemini r1 m4, raised into the fix by the head): nothing the fold
does under its lock can hang it, and no read follows a link.

Saved case (gemini audit.out 2b and m4): git_out (under the lock) and lane_key.ancestor_cysd ran subprocesses with no
timeout; read_cards and read_small opened files with no O_NOFOLLOW / O_NONBLOCK / regular-file check (a FIFO at
SESSION_STATE.md holds the gate); pointer hashing checked os.path.isfile (follows a link) and the LINK's own size, so a
link to a large file was hashed whole. The bar: every subprocess call has a timeout (census + a hanging `git`); every
record read is a bounded read of a regular file; a link is not hashed.
Run: python3 -I -B run_inherited.py test_ctx_f2_c10_bounded_fold
"""
import ast
import json
import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import foldcase as C  # noqa: E402

D0, DATE = C.D0, C.DATE


def fold(f, env_extra=None, limit=20):
    d = {"home": f.h, "pid": 4242, "daemon_epoch": C.F.EP, "ledger": f.ledger, "pack": f.pack, "socket": f.socket, "out": f.out,
         "live": f.live, "seat_dir": "seat"}
    p = os.path.join(f.h, "lane.json")
    C.save(p, d)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "JAVIS_", "AITERM_"))}
    env.update(PYTHONDONTWRITEBYTECODE="1", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
    env.update(env_extra or {})
    pr = subprocess.Popen([sys.executable, "-I", "-B", C.DRIVER, p, "--", "--date", DATE, "--json", "--now", str(D0 + 90000)],
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, start_new_session=True)
    try:
        out, err = pr.communicate(timeout=limit)
        return pr.returncode, out.decode(), err.decode(), False
    except subprocess.TimeoutExpired:
        os.killpg(pr.pid, 9)
        out, err = pr.communicate()
        return pr.returncode, out.decode(), err.decode(), True


def base(f):
    rnd = os.path.join(f.pack, "round")
    p = C.write(os.path.join(rnd, "_evidence", "EXAMPLE", "report.md"), "[worker report] result\n", D0 + 1800)
    C.ledger(f, [C.sent(p, D0 + 3600)])


class SubprocessCensus(unittest.TestCase):
    def test_every_subprocess_call_has_a_timeout(self):
        missing = []
        for rel in ("javis_context_fold.py", os.path.join("ctxstore", "lane_key.py"), os.path.join("ctxstore", "role_source.py")):
            t = ast.parse(open(os.path.join(BIN, rel), encoding="utf-8").read())
            for n in ast.walk(t):
                if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute) and isinstance(n.func.value, ast.Name) \
                        and n.func.value.id == "subprocess" and n.func.attr in ("run", "Popen", "check_output", "call", "check_call"):
                    if not any(k.arg == "timeout" for k in n.keywords):
                        missing.append("%s:%d" % (rel, n.lineno))
        self.assertEqual(missing, [])


class HangingGit(unittest.TestCase):
    def test_a_hanging_git_does_not_hold_the_fold(self):
        f = C.lane("c10git")
        self.addCleanup(f.close)
        base(f)
        os.makedirs(os.path.join(f.h, ".cys", "state", "lane-history", "pack-dept-dept-5.git"))
        fake = os.path.join(f.h, "fakebin")
        os.makedirs(fake)
        g = os.path.join(fake, "git")
        with open(g, "w") as fh:
            fh.write("#!/bin/sh\nsleep 30\n")
        os.chmod(g, 0o755)
        rc, out, err, to = fold(f, {"PATH": fake + os.pathsep + os.environ.get("PATH", ""), "CYS_CONTEXT_SUBPROCESS_TIMEOUT_S": "1"}, limit=20)
        self.assertFalse(to, "the fold waited on a git that never returns")
        self.assertEqual(rc, 0, err)


class BoundedReads(unittest.TestCase):
    def test_a_fifo_at_session_state_does_not_hold_the_fold(self):
        f = C.lane("c10ss")
        self.addCleanup(f.close)
        base(f)
        ss = os.path.join(f.pack, "round", "SESSION_STATE.md")
        os.unlink(ss)
        os.mkfifo(ss)
        rc, out, err, to = fold(f, limit=15)
        self.assertFalse(to, "read_cards waited on a FIFO")
        self.assertEqual(rc, 0, err)

    def test_saved_case_a_linked_pointer_is_not_hashed(self):
        f = C.lane("c10ln")
        self.addCleanup(f.close)
        base(f)
        big = os.path.join(f.h, "outside-big.txt")
        with open(big, "wb") as fh:
            fh.write(b"x" * (3 * 1024 * 1024))
        todo = os.path.join(f.pack, "round", "WORKER_TODO.md")
        os.unlink(todo)
        os.symlink(big, todo)
        rc, out, err, to = fold(f)
        self.assertEqual(rc, 0, err)
        side = json.load(open(os.path.join(f.out, "seat", "worker", DATE + ".json")))
        linked = [p for p in side["pointers"] if p["path"].endswith("WORKER_TODO.md")]
        self.assertTrue(linked, side["pointers"])
        self.assertNotIn("sha256", linked[0], "a link was hashed through to its target")


if __name__ == "__main__":
    unittest.main()
