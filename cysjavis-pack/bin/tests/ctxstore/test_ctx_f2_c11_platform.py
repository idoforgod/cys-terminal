#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_f2_c11_platform.py - FIX 2 item C11 (gemini r1 m5, raised into the fix by the head): a platform without a
POSIX feature gets one "not available" line from the injector, never an import crash.

Saved case (gemini audit m5): javis_context_given.py imported javis_context_fold at module top, which imports fcntl
(and confined, which imports fcntl): on Windows the session-start printer died at import with ModuleNotFoundError; it
also uses os.O_NOFOLLOW and dir_fd. The bar: no fcntl import at the injector's module top; a missing feature = ONE
"WORK MAP: not available ..." line and rc 0. Both are simulated here on this Mac in a child interpreter (fcntl made
unimportable; os.O_NOFOLLOW removed) - this is not a Windows run.
Run: python3 -I -B run_inherited.py test_ctx_f2_c11_platform
"""
import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hookcase as H  # noqa: E402

GIVEN = os.path.join(H.BIN, "javis_context_given.py")
CHILD = ("import sys, os, runpy\n{setup}\nsys.argv = [{g!r}, '--pack', {p!r}, '--role', 'worker']\n"
         "runpy.run_path({g!r}, run_name='__main__')\n")


def child(pack, setup):
    r = subprocess.run([sys.executable, "-I", "-B", "-c", CHILD.format(setup=setup, g=GIVEN, p=pack)], capture_output=True, text=True, timeout=30)
    return r.returncode, r.stdout, r.stderr


class Platform(unittest.TestCase):
    def setUp(self):
        self.c = H.Case("c11")
        self.addCleanup(self.c.close)

    def check(self, rc, out, err):
        self.assertEqual(rc, 0, err)
        self.assertNotIn("Traceback", err)
        lines = [x for x in out.split("\n") if x]
        self.assertEqual(len(lines), 1, out)
        self.assertIn("WORK MAP", lines[0])
        self.assertIn("not available", lines[0])

    def test_saved_case_no_fcntl(self):
        self.check(*child(self.c.pack, "sys.modules['fcntl'] = None"))

    def test_no_o_nofollow(self):
        self.check(*child(self.c.pack, "del os.O_NOFOLLOW"))

    def test_control_this_platform_prints_the_block(self):
        rc, out, err = child(self.c.pack, "")
        self.assertEqual(rc, 0, err)
        self.assertIn("EXAMPLE", out)


if __name__ == "__main__":
    unittest.main()
