#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_javis_review_send.py - ADD-REVIEWSEND (owner order 2026-11-30, report R-10): a long review request typed into a codex
seat stays in the composer (codex swallows the Enter that came with the paste). javis_review_send.py keeps the body in its FILE,
types ONE line <= 200 characters pointing at a request file, and reports delivery only from the ack file the reviewer writes.

A stand-in seat replaces `cys`: it records every argv, and when the line reaches it (Return, or a queued send) it does what the
line and the request file say - writes the ack. No real daemon, no codex. Portable (no POSIX-only call).
Run: python3 -I -B test_javis_review_send.py
"""
import contextlib
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile
import types
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
sys.dont_write_bytecode = True
sys.path.insert(0, BIN)

MARKER = "BODY-MARKER-7c1e: review the lane key and the row text. " * 40      # ~2.3K characters: a real long request


class Seat(object):
    """Stand-in for `cys` and the reviewer seat behind it."""

    def __init__(self, ack=True, fail=None, queued_by_daemon=False):
        self.calls, self.ack, self.fail, self.queued_by_daemon = [], ack, fail or {}, queued_by_daemon
        self.line = None

    def __call__(self, argv):
        self.calls.append(list(argv))
        verb = argv[1]
        key = verb + (" --queued" if "--queued" in argv else "")
        if key in self.fail:
            return types.SimpleNamespace(returncode=1, stdout="", stderr=self.fail[key])
        if verb == "send":
            self.line = argv[-1]
            if "--queued" in argv or self.queued_by_daemon:
                self.deliver()
                return types.SimpleNamespace(returncode=0, stdout="QUEUED (depth 1)\n", stderr="")
        elif verb == "send-key":
            self.deliver()
        return types.SimpleNamespace(returncode=0, stdout="", stderr="")

    def deliver(self):
        if not self.ack:
            return
        req = re.search(r'"([^"]+\.req\.md)"', self.line).group(1)
        with open(req, encoding="utf-8") as f:
            text = f.read()
        ack = re.search(r'ack file: (.+\.ack)$', text, re.M).group(1)
        with open(ack, "w", encoding="utf-8") as f:
            f.write("ACK\n")


class Send(unittest.TestCase):
    def setUp(self):
        # a short root, so pack paths have an install's length (macOS $TMPDIR alone is ~60 characters)
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="rs-", dir="/tmp" if os.path.isdir("/tmp") else None))
        self.pack = os.path.join(self.tmp, "pack dept 5")              # a space: Windows user folders have them
        os.makedirs(os.path.join(self.pack, "round"))
        self.body = os.path.join(self.tmp, "request body.md")
        with open(self.body, "w", encoding="utf-8") as f:
            f.write(MARKER)
        self.saved = os.environ.get("CYS_PACK_DIR")
        os.environ["CYS_PACK_DIR"] = self.pack

    def tearDown(self):
        if self.saved is None:
            os.environ.pop("CYS_PACK_DIR", None)
        else:
            os.environ["CYS_PACK_DIR"] = self.saved
        shutil.rmtree(self.tmp)

    def run_send(self, seat, args=None, timeout="2"):
        import javis_review_send as RS
        argv = args if args is not None else ["--to", "reviewer-codex", "--body", self.body, "--timeout", timeout]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = RS.main(argv, run=seat, cys="cys")
        return rc, out.getvalue(), err.getvalue()

    def reviews(self):
        d = os.path.join(self.pack, "round", "_reviews")
        return sorted(os.listdir(d)) if os.path.isdir(d) else []

    def test_pointer_line_is_short_and_the_body_is_never_typed(self):
        seat = Seat()
        rc, out, err = self.run_send(seat)
        self.assertEqual(rc, 0, out + err)
        self.assertIn("ACKED", out)
        self.assertLessEqual(len(seat.line), 200, seat.line)
        self.assertNotIn("\n", seat.line)
        rid = re.search(r"\[review-request (rv-[0-9]+-[0-9a-f]+)\]", seat.line).group(1)
        self.assertEqual(self.reviews(), [rid + ".ack", rid + ".req.md"])
        for call in seat.calls:
            self.assertNotIn("BODY-MARKER", " ".join(call), "the body is never typed")
        with open(os.path.join(self.pack, "round", "_reviews", rid + ".req.md"), encoding="utf-8") as f:
            req = f.read()
        self.assertIn(self.body, req, "the request file names the body file")
        self.assertLess(req.index(".ack"), req.index(self.body), "the ack comes first")

    def test_direct_send_is_one_send_and_one_return(self):
        seat = Seat()
        rc, _o, _e = self.run_send(seat)
        self.assertEqual(rc, 0)
        self.assertEqual([c[1] for c in seat.calls], ["send", "send-key"])
        self.assertEqual(seat.calls[1][-1], "Return")
        self.assertIn("reviewer-codex", seat.calls[0])

    def test_no_ack_is_a_stated_rc_1(self):
        seat = Seat(ack=False)
        rc, out, _e = self.run_send(seat, timeout="0.3")  # wallclock: guard this seat never writes the ack, so the wait always ends in NOACK
        self.assertEqual(rc, 1, out)
        self.assertIn("NOACK", out)
        self.assertEqual([c[1] for c in seat.calls], ["send", "send-key"], "no extra key after the timeout")

    def test_queued_flag_and_surface_target_send_no_key(self):
        seat = Seat()
        rc, out, err = self.run_send(seat, ["--surface", "surface:7", "--body", self.body, "--queued", "--timeout", "2",
                                            "--socket", "/x/cys.sock"])
        self.assertEqual(rc, 0, out + err)
        self.assertEqual([c[1] for c in seat.calls], ["send"])
        c = seat.calls[0]
        self.assertEqual(c[c.index("--surface") + 1], "surface:7")
        self.assertEqual(c[c.index("--socket") + 1], "/x/cys.sock")

    def test_daemon_queued_answer_sends_no_key(self):
        seat = Seat(queued_by_daemon=True)
        rc, _o, _e = self.run_send(seat)
        self.assertEqual(rc, 0)
        self.assertEqual([c[1] for c in seat.calls], ["send"])

    def test_busy_seat_falls_back_to_queued(self):
        seat = Seat(fail={"send": "typing_guard: seat busy"})
        rc, out, err = self.run_send(seat)
        self.assertEqual(rc, 0, out + err)
        self.assertEqual([(c[1], "--queued" in c) for c in seat.calls], [("send", False), ("send", True)])

    def test_refused_by_cys_is_rc_2(self):
        seat = Seat(fail={"send": "no such role", "send --queued": "no such role"})
        rc, out, _e = self.run_send(seat)
        self.assertEqual(rc, 2, out)
        self.assertIn("REFUSED", out)

    def test_return_refused_is_stated_and_rc_1(self):
        seat = Seat(fail={"send-key": "typing_guard: held"})
        rc, out, err = self.run_send(seat, timeout="0.3")  # wallclock: guard no Return, so no ack is ever written: the wait always ends in NOACK
        self.assertEqual(rc, 1, out + err)
        self.assertIn("typing_guard: held", out + err)

    def test_refusals_send_nothing(self):
        empty = os.path.join(self.tmp, "empty.md")
        open(empty, "w").close()
        for args in (["--to", "reviewer-codex", "--body", os.path.join(self.tmp, "missing.md")],
                     ["--to", "reviewer-codex", "--body", empty],
                     ["--to", "reviewer-*", "--body", self.body]):
            with self.subTest(args=args[1:]):
                seat = Seat()
                rc, out, _e = self.run_send(seat, args)
                self.assertEqual(rc, 2, out)
                self.assertEqual(seat.calls, [])
        os.environ["CYS_PACK_DIR"] = os.path.join(self.tmp, "p" * 150)
        os.makedirs(os.environ["CYS_PACK_DIR"])
        seat = Seat()
        rc, out, _e = self.run_send(seat)
        self.assertEqual(rc, 2, out)
        self.assertIn("200", out)
        self.assertEqual(seat.calls, [])
        os.environ["CYS_PACK_DIR"] = os.path.join(self.tmp, "no-such-pack")
        rc, out, _e = self.run_send(seat)
        self.assertEqual((rc, seat.calls), (2, []), out)

    @unittest.skipIf(os.name != "posix", "the stand-in cys here is a /bin/sh script")
    def test_command_line_with_a_stand_in_cys(self):
        fake = os.path.join(self.tmp, "cys")
        with open(fake, "w") as f:
            f.write('#!/bin/sh\necho "$@" >> "%s/argv.log"\nexit 0\n' % self.tmp)
        os.chmod(fake, 0o755)
        env = dict(os.environ, CYS_BIN=fake)
        r = subprocess.run([sys.executable, "-I", "-B", os.path.join(BIN, "javis_review_send.py"), "--to", "reviewer-gemini",
                            "--body", self.body, "--timeout", "0.3"], capture_output=True, text=True, env=env, timeout=60)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        with open(os.path.join(self.tmp, "argv.log"), encoding="utf-8") as f:
            self.assertEqual([l.split()[0] for l in f.read().splitlines()], ["send", "send-key"])


RULE = "\u2500" * 60


class OneGuardedReturn(unittest.TestCase):
    """The pointer line stayed in the composer (the seat swallowed the Return): one look, at most ONE more Return."""
    setUp, tearDown, run_send = Send.setUp, Send.tearDown, Send.run_send

    class Stuck(Seat):
        def __init__(self, screen=None, composer=None, raw=None, ack_on_read=False):
            Seat.__init__(self, ack=False)
            self.screen, self.composer, self.raw, self.ack_on_read = screen, composer, raw, ack_on_read

        def __call__(self, argv):
            if argv[1] != "read-screen":
                r = Seat.__call__(self, argv)
                if argv[1] == "send":
                    self.ack = False
                return r
            self.calls.append(list(argv))
            if self.ack_on_read:
                self.ack = True
                self.deliver()
            self.ack = True                              # from here on a Return submits the line
            import json
            text = (self.screen or "old output\n%(rule)s\n\u203a %(line)s\n%(rule)s\n") % {"rule": RULE, "line": self.line}
            comp = {"modal": False, "human_bytes": 0, "before_cursor_empty": None}
            comp.update(self.composer or {})
            comp = {k: v for k, v in comp.items() if v != "absent"}
            return types.SimpleNamespace(returncode=0, stdout=self.raw if self.raw is not None
                                         else json.dumps({"composer": comp, "text": text}), stderr="")

    class Clock(object):
        """The module's `time`, with waits that pass at once: no test here depends on the speed of the machine."""
        now = 0.0

        def monotonic(self):
            return self.now

        def sleep(self, s):
            self.now += s

        def __getattr__(self, name):
            import time
            return getattr(time, name)

    def look(self, seat):
        import javis_review_send as RS
        real, RS.time = RS.time, self.Clock()
        try:
            rc, out, err = self.run_send(seat, timeout="180")
        finally:
            RS.time = real
        return rc, out, err, [c[1] for c in seat.calls]

    def test_a_stuck_line_gets_exactly_one_more_return(self):
        for before in (None, False):
            with self.subTest(before_cursor_empty=before):
                seat = self.Stuck(composer={"before_cursor_empty": before})
                rc, out, err, verbs = self.look(seat)
                self.assertEqual((rc, verbs), (0, ["send", "send-key", "read-screen", "send-key"]), out + err)
                self.assertEqual(seat.calls[3][-1], "Return")
                self.assertIn("one extra Return", out)

    def test_anything_else_in_the_composer_gets_no_key(self):
        seen = [("a dialog is open", {"composer": {"modal": True}}), ("the dialog state is not known", {"composer": {"modal": None}}),
                ("a person typed", {"composer": {"human_bytes": 3}}), ("a count that is no number", {"composer": {"human_bytes": False}}),
                ("the count is missing", {"composer": {"human_bytes": "absent"}}),
                ("the input is empty", {"composer": {"before_cursor_empty": True}}),
                ("the input state is missing", {"composer": {"before_cursor_empty": "absent"}}),
                ("another line was typed", {"screen": "%(rule)s\n\u203a something else\n%(rule)s\n"}),
                ("more text after the line", {"screen": "%(rule)s\n\u203a %(line)s and more\n%(rule)s\n"}),
                ("an echo in the transcript", {"screen": "\u203a %(line)s\nworking\n%(rule)s\n"}),
                ("a draft of two rows", {"screen": "%(rule)s\n\u203a %(line)s\n  second row\n%(rule)s\n"}),
                ("no input line on the screen", {"screen": "plain output\n"}),
                ("an answer that cannot be read", {"raw": "not json"}), ("an answer of another shape", {"raw": "[1]"})]
        for why, kw in seen:
            with self.subTest(why):
                seat = self.Stuck(**kw)
                rc, out, err, verbs = self.look(seat)
                self.assertEqual((rc, verbs), (1, ["send", "send-key", "read-screen"]), why + out + err)
                self.assertIn("no extra Return", err)

    def test_an_ack_that_comes_during_the_look_gets_no_key(self):
        seat = self.Stuck(ack_on_read=True)
        rc, out, err, verbs = self.look(seat)
        self.assertEqual((rc, verbs), (0, ["send", "send-key", "read-screen"]), out + err)


class ReviewPromptWording(unittest.TestCase):
    def test_review_prompt_names_the_helper_and_the_ack_first(self):
        import javis_orchestra as O
        tmp = tempfile.mkdtemp(prefix="rsp-")
        self.addCleanup(shutil.rmtree, tmp)
        saved = os.environ.get("CYS_PACK_DIR"), O.cys_status
        os.environ["CYS_PACK_DIR"] = tmp
        O.cys_status = lambda: None
        try:
            args = types.SimpleNamespace(task="T", scope="a.py", round=1, success=None, manifest=None, phase=None,
                                         reviewer="codex", reviewer_role=None, slug=None, prepare_verdict_dir=False)
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(O.cmd_review_prompt(args), 0)
        finally:
            O.cys_status = saved[1]
            if saved[0] is None:
                os.environ.pop("CYS_PACK_DIR", None)
            else:
                os.environ["CYS_PACK_DIR"] = saved[0]
        text = out.getvalue()
        self.assertIn("javis_review_send.py", text)
        self.assertIn("--to reviewer-codex", text)
        self.assertIn("[review-request <id>]", text)
        self.assertRegex(text, r"^\[Review-request [0-9a-f]{8} — strict constraints, specified scope only\]\n")
        self.assertIn("acknowledgement (ack) file first", text)

    def test_reviewer_directive_says_the_ack_comes_first(self):
        with open(os.path.join(BIN, "..", "directives", "REVIEWER_DIRECTIVE.md"), encoding="utf-8") as f:
            text = f.read()
        self.assertIn("[review-request <id>]", text)
        self.assertIn(".ack", text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
