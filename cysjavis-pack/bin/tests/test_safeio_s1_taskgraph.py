#!/usr/bin/env python3
"""test_safeio_s1_taskgraph.py - integration-0.15.2 SAFEIO, unit s1-taskgraph: the behavioural specimen.

A FIFO planted at <pack>/agents.json must not hang javis_orchestra._agents_json(): the boot reaches it in-process
(javis_bootstrap effective_required_roles -> reviewer_roster -> _agents_json) with no deadline, and a raw open() of a
FIFO blocks until a writer appears. The call runs in a child process, so a hang is cut by a 3 s watchdog and reported
as a failure instead of a stuck suite. The control plants a regular agents.json and asserts it is still read whole.

SAFEIO FIX1 (codex r1 M1 / M6 / M3, gemini r1 2(2)) - the six writers (_summary_told, _graph_ledger_row, cmd_phase_plan,
append_round_event, cmd_silent_failure_catalog, javis_taskgraph.write_plan):
  LinkedFolder   a folder below the pack replaced by a link to a sibling is refused and nothing lands in the sibling
                 (codex's graph-ledger fixture verbatim: round/graphs -> sibling; and round -> sibling, which only the
                 pack as owned_dir catches - the target's own folder is then a real folder reached through a link).
  WriteMode      a new file gets what the accepted open(.., "w"/"a") gave: 0o666 & ~umask (umask 077, 022, 002); an
                 existing private file that the accepted code rewrote in place keeps its mode.
  ForcedWindows  javis_safe_io._NT forced True: every writer is refused "unsupported" and its caller lands in its
                 fail-safe branch (no exception out of the command = no traceback, nothing half written).
                 One ruled exception (REFL-CARD F11): the reviewer row's verdict binding of `round-log --verdict-json` is
                 written with the v0.15.1 append there, so the review gate can converge; other round events stay refused.

    python3 -I -B cysjavis-pack/bin/tests/test_safeio_s1_taskgraph.py
"""
import contextlib
import io
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

BIN = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if BIN not in sys.path:
    sys.path.insert(0, BIN)

import javis_orchestra as orch  # noqa: E402
import javis_safe_io  # noqa: E402
import javis_taskgraph as tg  # noqa: E402
WATCHDOG_S = 3
PACK_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")
CHILD = ("import json, sys\n"
         "sys.path.insert(0, sys.argv[1])\n"
         "import javis_orchestra\n"
         "print(json.dumps(javis_orchestra._agents_json(), sort_keys=True))\n")


def agents_json_in_child(pack):
    """(returncode, parsed stdout, stderr text) of _agents_json() run with pack as the pack; None if the watchdog fired."""
    env = dict((k, v) for k, v in os.environ.items() if k not in PACK_KEYS)
    env["CYS_PACK_DIR"] = pack
    try:
        r = subprocess.run([sys.executable, "-I", "-B", "-c", CHILD, BIN], env=env, stdout=subprocess.PIPE,
                           stderr=subprocess.PIPE, timeout=WATCHDOG_S)
    except subprocess.TimeoutExpired:
        return None
    out = r.stdout.decode("utf-8", "replace").strip()
    return r.returncode, (json.loads(out) if out else None), r.stderr.decode("utf-8", "replace")


@unittest.skipUnless(hasattr(os, "mkfifo"), "needs a FIFO (POSIX)")
class AgentsJsonFifoTest(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory()
        self.pack = os.path.join(self.td.name, "pack")
        os.makedirs(self.pack)
        self.target = os.path.join(self.pack, "agents.json")

    def tearDown(self):
        self.td.cleanup()

    def test_control_regular_agents_json_is_read(self):
        want = {"claude": {"cmd": "claude --x"}, "codex": {"cmd": "codex"}}
        with open(self.target, "w", encoding="utf-8") as f:
            json.dump(want, f)
        got = agents_json_in_child(self.pack)
        self.assertIsNotNone(got, "control: the child did not finish within %d s" % WATCHDOG_S)
        self.assertEqual(got[0], 0, got[2])
        self.assertEqual(got[1], want)

    def test_fifo_agents_json_returns_empty_within_watchdog(self):
        os.mkfifo(self.target)
        got = agents_json_in_child(self.pack)
        self.assertIsNotNone(got, "_agents_json() still blocked on the FIFO at <pack>/agents.json after %d s" % WATCHDOG_S)
        self.assertEqual(got[0], 0, got[2])
        self.assertEqual(got[1], {}, "a refused agents.json reads as no agents (the existing except branch)")


# ---------------------------------------------------------------- SAFEIO FIX1: the six writers
GATE_OPEN = {"lane": "x", "verdict": "open", "cause": None, "conflict_summary": None}
ENV_KEYS = PACK_KEYS + ("CYS_SOCKET", "CYS_DEPTS_JSON", "CYS_LOCAL_DIR", "PATH")
GRAPH = "node A seat=w1\n"


class _PackBase(unittest.TestCase):
    """A temp pack as CYS_PACK_DIR (the other pack keys removed), a sibling folder 'outside', and a fake `cys` on PATH
    whose repair gate answers open - so no daemon, no real ledger and never the live pack."""

    def setUp(self):
        for mod in (orch, javis_safe_io, tg):  # the aim: the modules under test are the ones beside this test
            self.assertEqual(os.path.dirname(os.path.abspath(mod.__file__)), BIN, mod.__name__)
        self.tmp = tempfile.mkdtemp(prefix="safeio-tg-")
        self.pack = os.path.join(self.tmp, "pack")
        self.outside = os.path.join(self.tmp, "outside")
        os.makedirs(self.pack)
        os.makedirs(self.outside)
        self._env = {k: os.environ.get(k) for k in ENV_KEYS}
        for k in PACK_KEYS + ("CYS_SOCKET",):
            os.environ.pop(k, None)
        os.environ["CYS_PACK_DIR"] = self.pack
        os.environ["CYS_DEPTS_JSON"] = os.path.join(self.tmp, "depts.json")
        os.environ["CYS_LOCAL_DIR"] = os.path.join(self.tmp, "local")
        stub = os.path.join(self.tmp, "bin")
        os.makedirs(stub)
        with open(os.path.join(stub, "cys_stub.py"), "w", encoding="utf-8") as f:
            f.write("import json, sys\na = sys.argv[1:]\nif a[:2] == ['repair', 'gate']:\n"
                    "    print(json.dumps(%r)); sys.exit(0)\nsys.exit(3)\n" % (GATE_OPEN,))
        with open(os.path.join(stub, "cys"), "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexec %s %s \"$@\"\n" % (sys.executable, os.path.join(stub, "cys_stub.py")))
        os.chmod(os.path.join(stub, "cys"), 0o755)
        os.environ["PATH"] = stub + os.pathsep + (self._env["PATH"] or "")

    def tearDown(self):
        for k, v in self._env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(self.tmp, ignore_errors=True)

    def link(self, rel, target):
        """<pack>/<rel> becomes a symlink to target (its parents are made real folders)."""
        p = os.path.join(self.pack, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        os.symlink(target, p)

    def files_under(self, d):
        out = []
        for base, _dirs, names in os.walk(d):
            out.extend(os.path.relpath(os.path.join(base, n), d) for n in names)
        return sorted(out)

    def phase_plan(self):
        args = types.SimpleNamespace(task="T", scope="S", success="C", to="worker", phases="design;build", repair=None,
                                     graph=None, node=None)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = orch.cmd_phase_plan(args)
        return rc, out.getvalue(), err.getvalue()

    def catalog(self):
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = orch.cmd_silent_failure_catalog(types.SimpleNamespace(check=False))
        return rc, err.getvalue()

    def round_event(self, lock=True):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            ok = orch.append_round_event("T", {"event": "fixture"}, lock=lock)
        return ok, err.getvalue()

    def reviewer_log(self, evaluator, rnd=1):
        """`round-log --verdict-json` of one reviewer, as the command line runs it. -> (rc, stdout, stderr, verdict path)."""
        vj = os.path.join(self.tmp, "verdict-%s-%d.json" % (evaluator, rnd))
        with open(vj, "w", encoding="utf-8") as f:
            json.dump({"verdict": "ACCEPT", "justification": "read", "issues": [],
                       "evidence": [{"claim": "c", "ref": "f.py:1", "verified": True}]}, f)
        argv = ["javis_orchestra.py", "round-log", "--task", "T", "--round", str(rnd), "--evaluator", evaluator,
                "--verdict-json", vj]
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(sys, "argv", argv), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = orch.main()
        return rc, out.getvalue(), err.getvalue(), vj

    def graph_file(self, folder):
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, "w1.tg"), "w", encoding="utf-8") as f:
            f.write(GRAPH)

    def ticket_step(self):
        err = io.StringIO()
        lines, rc, error = tg.ticket_step("task-prompt", "w1", "A", self.pack, err=err)
        return lines, rc, error, err.getvalue()


@unittest.skipUnless(os.name == "posix" and hasattr(os, "symlink"), "POSIX symlinks")
class LinkedFolder(_PackBase):
    def test_graph_ledger_graphs_link_codex_fixture(self):
        # codex r1 M1 saved case (resume-probes.json:3): <pack>/round/graphs -> a sibling; the row landed in the sibling
        os.makedirs(os.path.join(self.pack, "round"))
        self.link(os.path.join("round", "graphs"), self.outside)
        with self.assertRaises(OSError) as cm:
            orch._graph_ledger_row("task-prompt", "fixture-graph", "node-1", "fixture failure")
        self.assertEqual(getattr(cm.exception, "reason", None), "link", cm.exception)
        self.assertEqual(self.files_under(self.outside), [])

    def test_graph_ledger_round_link_needs_the_pack_as_owned_dir(self):
        # round -> sibling that has a real graphs/: the target's own folder is a real folder reached through the link
        os.makedirs(os.path.join(self.outside, "graphs"))
        self.link("round", self.outside)
        with self.assertRaises(OSError) as cm:
            orch._graph_ledger_row("task-prompt", "fixture-graph", "node-1", "fixture failure")
        self.assertEqual(getattr(cm.exception, "reason", None), "link", cm.exception)
        self.assertEqual(self.files_under(self.outside), [])

    def test_write_plan_round_link_is_not_written_and_the_verdict_stands(self):
        self.graph_file(os.path.join(self.outside, "graphs"))
        self.link("round", self.outside)
        lines, rc, error, err = self.ticket_step()
        self.assertEqual((rc, error), (None, None), err)
        self.assertIn("plan NOT WRITTEN (refused (link)", err)
        self.assertEqual(self.files_under(self.outside), [os.path.join("graphs", "w1.tg")])

    def test_summary_told_state_link(self):
        self.link("state", self.outside)
        self.assertFalse(orch._summary_told("a conflict summary line"))
        self.assertEqual(self.files_under(self.outside), [])

    def test_phase_plan_round_link_prints_no_ticket(self):
        self.link("round", self.outside)
        rc, out, err = self.phase_plan()
        self.assertEqual(rc, 1, err)
        self.assertEqual(out, "")
        self.assertIn("PHASE index not written (refused (link)", err)
        self.assertEqual(self.files_under(self.outside), [])

    def test_round_event_round_link(self):
        self.link("round", self.outside)
        ok, err = self.round_event(lock=False)
        self.assertFalse(ok, err)
        self.assertEqual(self.files_under(self.outside), [])

    def test_reviewer_binding_to_a_linked_sidecar_is_refused_not_retried_raw(self):
        # REFL-CARD F11: the old append is for an UNSUPPORTED platform only - a refused file on this one stays refused
        os.makedirs(os.path.join(self.pack, "round"))
        sink = os.path.join(self.outside, "sink.jsonl")
        with open(sink, "w", encoding="utf-8"):
            pass
        os.symlink(sink, orch.round_events_path("T"))
        rc, _out, err, _vj = self.reviewer_log("gemini")
        self.assertEqual(rc, 2, err)
        self.assertEqual(os.path.getsize(sink), 0, err)
        self.assertNotIn("safe-io unsupported", err)
        self.assertEqual(orch.parse_rounds(orch.round_path("T")), [])

    def test_catalog_round_link(self):
        self.link("round", self.outside)
        rc, err = self.catalog()
        self.assertEqual(rc, 1, err)
        self.assertIn("not written (refused (link)", err)
        self.assertEqual(self.files_under(self.outside), [])


@unittest.skipUnless(os.name == "posix", "umask is POSIX")
class WriteMode(_PackBase):
    """The accepted tip (9bde2bd0) wrote each of these files with open(.., "w") or open(.., "a"): a new file got
    0o666 & ~umask. 022 is the non-discriminating control (0o644 either way); 002 tells 0o666 from a hardcoded 0o644."""

    def writers(self):
        """{name: path of the file it made} after running each of the six writers once in a fresh pack."""
        os.makedirs(os.path.join(self.pack, "round", "graphs"), exist_ok=True)
        self.assertFalse(orch._summary_told("a conflict summary line"))
        orch._graph_ledger_row("task-prompt", "fixture-graph", "node-1", "fixture failure")
        rc, _out, err = self.phase_plan()
        self.assertEqual(rc, 0, err)
        ok, err = self.round_event()
        self.assertTrue(ok, err)
        rc, err = self.catalog()
        self.assertEqual(rc, 0, err)
        self.graph_file(os.path.join(self.pack, "round", "graphs"))
        _lines, rc, error, err = self.ticket_step()
        self.assertEqual((rc, error), (None, None), err)
        return {
            "_summary_told": os.path.join(self.pack, "state", orch.REPAIR_SUMMARY_STATE),
            "_graph_ledger_row": os.path.join(self.pack, "round", "graphs", orch.GRAPH_LEDGER),
            "cmd_phase_plan": orch.phase_index_path("T"),
            "append_round_event": orch.round_events_path("T"),
            "cmd_silent_failure_catalog": os.path.join(self.pack, "round", "SILENT_FAILURE_CATALOG.md"),
            "write_plan": os.path.join(self.pack, "round", "graphs", "w1.plan.txt"),
        }

    def test_write_plan_is_0600_under_umask_077_and_0644_under_022(self):
        # codex r1 M6 saved case (resume-probes.json:10): accepted 0o600, patched r1 0o644 under umask 077
        for mask, want in ((0o077, 0o600), (0o022, 0o644)):
            with self.subTest(umask=oct(mask)):
                shutil.rmtree(os.path.join(self.pack, "round"), ignore_errors=True)
                self.graph_file(os.path.join(self.pack, "round", "graphs"))
                old = os.umask(mask)
                try:
                    _lines, rc, error, err = self.ticket_step()
                finally:
                    os.umask(old)
                self.assertEqual((rc, error), (None, None), err)
                got = stat.S_IMODE(os.stat(os.path.join(self.pack, "round", "graphs", "w1.plan.txt")).st_mode)
                self.assertEqual(oct(got), oct(want))

    def test_every_writer_makes_a_new_file_as_the_accepted_open_did(self):
        for mask in (0o077, 0o022, 0o002):
            shutil.rmtree(self.pack)
            os.makedirs(self.pack)
            old = os.umask(mask)
            try:
                made = self.writers()
            finally:
                os.umask(old)
            for name, path in sorted(made.items()):
                with self.subTest(umask=oct(mask), writer=name):
                    self.assertEqual(oct(stat.S_IMODE(os.stat(path).st_mode)), oct(0o666 & ~mask))

    def test_an_existing_private_file_rewritten_in_place_stays_private(self):
        # the accepted open(p, "w") / open(p, "a") kept an existing file's mode; r1 fchmod'ed 0o644 over it
        targets = {
            "cmd_phase_plan": orch.phase_index_path("T"),
            "cmd_silent_failure_catalog": os.path.join(self.pack, "round", "SILENT_FAILURE_CATALOG.md"),
            "append_round_event": orch.round_events_path("T"),
            "_graph_ledger_row": os.path.join(self.pack, "round", "graphs", orch.GRAPH_LEDGER),
        }
        os.makedirs(os.path.join(self.pack, "round", "graphs"))
        for path in targets.values():
            with open(path, "w", encoding="utf-8") as f:
                f.write("")
            os.chmod(path, 0o600)
        old = os.umask(0o022)
        try:
            self.assertEqual(self.phase_plan()[0], 0)
            self.assertEqual(self.catalog()[0], 0)
            self.assertTrue(self.round_event()[0])
            orch._graph_ledger_row("task-prompt", "fixture-graph", "node-1", "fixture failure")
        finally:
            os.umask(old)
        for name, path in sorted(targets.items()):
            with self.subTest(writer=name):
                self.assertGreater(os.path.getsize(path), 0)
                self.assertEqual(oct(stat.S_IMODE(os.stat(path).st_mode)), oct(0o600))


@unittest.skipUnless(os.name == "posix", "a model of the Windows branch run on POSIX (native Windows is not run)")
class ForcedWindows(_PackBase):
    """javis_safe_io refuses every create/append on Windows ("unsupported"). Each writer's caller must take its
    fail-safe branch: no exception out of it (javis_orchestra.main has no catch-all, so one = a traceback) and nothing
    half written."""

    def setUp(self):
        super().setUp()
        os.makedirs(os.path.join(self.pack, "round", "graphs"))
        os.makedirs(os.path.join(self.pack, "state"))
        nt = mock.patch.object(javis_safe_io, "_NT", True)
        nt.start()
        self.addCleanup(nt.stop)

    def test_summary_told_says_it_again_next_time(self):
        self.assertFalse(orch._summary_told("a conflict summary line"))
        self.assertEqual(self.files_under(os.path.join(self.pack, "state")), [])

    def test_graph_ledger_row_not_written_and_the_ticket_goes_out(self):
        os.makedirs(os.path.join(self.pack, "round", "graphs", "dir.tg"))  # operational error -> the ledger row
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc, lines = orch._graph_step("task-prompt", types.SimpleNamespace(graph="dir", node="A"))
        self.assertIsNone(rc, err.getvalue())
        self.assertTrue(lines and lines[0].startswith("GRAPH CHECK DID NOT RUN"), lines)
        self.assertIn("graph ledger row not written: refused (unsupported)", err.getvalue())
        self.assertEqual(self.files_under(os.path.join(self.pack, "round", "graphs")), [])

    def test_phase_plan_exits_1_and_prints_no_ticket(self):
        rc, out, err = self.phase_plan()
        self.assertEqual(rc, 1, err)
        self.assertEqual(out, "")
        self.assertIn("PHASE index not written (refused (unsupported)", err)
        self.assertNotIn("Traceback", err)
        self.assertEqual(self.files_under(os.path.join(self.pack, "round")), [])

    def test_round_event_is_not_recorded(self):
        ok, err = self.round_event()
        self.assertFalse(ok, err)
        self.assertFalse(os.path.exists(orch.round_events_path("T")))

    def test_reviewer_round_log_writes_the_rows_and_the_gate_reads_them(self):
        # REFL-CARD F11: v0.15.1 wrote the reviewer row on Windows; gate-status cannot converge without it
        said = mock.patch.object(javis_safe_io, "_UNSUPPORTED_SAID", [])
        said.start()
        self.addCleanup(said.stop)
        shas, errs = {}, ""
        for ev in ("gemini", "codex"):
            rc, _out, err, vj = self.reviewer_log(ev)
            self.assertEqual(rc, 0, err)
            errs += err
            with open(vj, "rb") as f:
                shas[(1, ev)] = orch.sha256_bytes(f.read())
        verdicts = orch.gate_verdicts(orch.parse_rounds(orch.round_path("T")), 1)
        self.assertEqual((verdicts["gemini"], verdicts["codex"]), (True, True))
        events = orch.read_round_events("T")
        self.assertEqual([e.get("event") for e in events], ["verdict_src", "verdict_src"])
        bound = orch.verdict_bindings(events, "T")[0]
        self.assertEqual({k: v["sha256"] for k, v in bound.items()}, shas)
        self.assertEqual(errs.count("safe-io unsupported on this platform - round-log verdict binding"), 1, errs)

    def test_reviewer_binding_keeps_a_torn_last_line_apart(self):
        # the first reviewer opens the round; a torn line is then left at the sidecar's end; completing the round is allowed
        rc, _out, err, _vj = self.reviewer_log("gemini")
        self.assertEqual(rc, 0, err)
        p = orch.round_events_path("T")
        with open(p, "ab") as f:
            f.write(b'{"torn')
        rc, _out, err, _vj = self.reviewer_log("codex")
        self.assertEqual(rc, 0, err)
        with open(p, "rb") as f:
            lines = f.read().split(b"\n")
        self.assertEqual(lines[1], b'{"torn')
        got = json.loads(lines[2].decode("utf-8"))
        self.assertEqual((got["event"], got["evaluator"]), ("verdict_src", "codex"))

    def test_override_and_stop_events_stay_refused(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            orch.commit_override("T", orch.round_path("T"), {"round": 2, "stop_round": 1, "reason": "r"})
            stop = orch._record_stagnation_stop("T", 1, 2, ["w"], True, [])
        self.assertFalse(stop)
        self.assertFalse(os.path.exists(orch.round_events_path("T")))

    def test_catalog_exits_1(self):
        rc, err = self.catalog()
        self.assertEqual(rc, 1, err)
        self.assertIn("not written (refused (unsupported)", err)
        self.assertEqual(self.files_under(os.path.join(self.pack, "round")), [])

    def test_write_plan_not_written_and_the_verdict_stands(self):
        g = os.path.join(self.pack, "round", "graphs")
        self.graph_file(g)
        lines, rc, error, err = self.ticket_step()
        self.assertEqual((rc, error), (None, None), err)
        self.assertTrue(lines, err)
        self.assertIn("plan NOT WRITTEN (refused (unsupported)", err)
        # the command line keeps its operational branch: exit 3 "did not run", no traceback
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(tg.main(["check", os.path.join(g, "w1.tg")]), 3)
        self.assertIn("GRAPH CHECK DID NOT RUN: Refused: refused (unsupported)", out.getvalue())
        self.assertEqual(self.files_under(g), ["w1.tg"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
