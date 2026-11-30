#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_ctx_lane_auto.py - item 20 wiring (TICKET-S1-WIRING-CONTEXT): ONE builtin schedule row runs the fold gate in the base
lane AND in every department lane. The row passes --lane-auto; the fold takes --ledger / --pack / --socket / --out from the
environment the lane's daemon gives a command job, then runs the SAME lane_key.resolve() - every refusal stays.

MEASURED 2026-11-26 (`ps -E` on the 15 live daemons): a department daemon carries CYS_SOCKET and CYS_PACK_DIR; the base daemon
carries neither and listens on ~/.local/state/cys/cys.sock. schedule.rs fire_command spawns `sh -c <command>` without
env_clear, so a command job inherits that environment.

Cells, through ctx_driver.py (the three identity lookups stubbed, as in every gate test):
  the base lane ok / a department lane ok / a foreign socket refused / a linked ledger refused / a missing or half-set
  environment = a stated refusal (rc 9, the environment named on stderr) / --lane-auto with a lane argument = usage error
  (rc 2) / without --lane-auto the four arguments stay required (rc 2).
FIX 1 (codex r1 WC1): each of the four lane flags under --lane-auto, as "--f X" and "--f=X" (8 cells: rc 2 naming it, nothing
  written); the reviewer's map case (--pack <other lane> is not read as --pack-alias); no option abbreviation in either mode.
And ROW_COMMAND (the command of row I-7) run by `sh -c` under a process named cysd, with the REAL ancestry check and a
stand-in `cys` on PATH: the base lane ok, a department lane ok, a department daemon with its environment stripped refused.
Run: python3 -I -B run_inherited.py test_ctx_lane_auto
"""
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
REPO = os.path.dirname(os.path.dirname(BIN))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(BIN, "ctxstore"))
sys.path.insert(0, BIN)
import javis_lane  # noqa: E402

DRIVER = os.path.join(HERE, "ctx_driver.py")
SCHEDULE_RS = os.path.join(REPO, "src", "bin", "cysd", "schedule.rs")
# Row I-7's command, exactly as the row hands it to `sh -c` (the integrator pastes the row at step 90b; the row text is the
# evidence file ROW-I7-context-fold-gate.txt). test_schedule_row_matches compares it with schedule.rs once the row is there.
ROW_COMMAND = 'python3 -I -B "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_context_fold.py" --lane-auto --gate'
EPOCH = 1000.0
PIDS = {"base": 1001, "dept-5": 1005, "dept-7": 1007}


class Home(object):
    """A fake home with the base lane, dept-5 and dept-7: a real socket, an empty ledger and its epoch file per lane, a pack
    with round/ and NO store root yet (a first run). Short root: a unix socket path is limited to 104 bytes."""

    def __init__(self, extra=""):
        # extra: a deeper home (WC1 needs a pack root longer than the 64-character ledger preview, as in the reviewer's case)
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="lka-", dir="/tmp"))
        self.h = os.path.join(self.root, extra) if extra else self.root
        self.socks = []
        self.lanes = {}
        os.makedirs(os.path.join(self.h, ".cys", "state"))
        for kind in ("base", "dept-5", "dept-7"):
            st = os.path.join(self.h, ".local", "state", "cys" if kind == "base" else "cys-dept-" + kind)
            os.makedirs(st)
            sp = os.path.join(st, "cys.sock")
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.bind(sp)
            self.socks.append(s)
            pack = os.path.join(self.h, ".cys", "pack" if kind == "base" else "pack-dept-" + kind)
            os.makedirs(os.path.join(pack, "round"))
            led = os.path.join(self.h, ".cys", "state", "delivery-%s.jsonl" % javis_lane.lane_key(sp))
            open(led, "w").close()
            self.lanes[kind] = {"socket": sp, "pack": pack, "ledger": led, "epoch": led[:-len(".jsonl")] + ".epoch.json",
                                "lane_class": "base" if kind == "base" else "dept:" + kind}
            self.write_epoch(kind, PIDS[kind])

    def write_epoch(self, kind, pid):
        ln = self.lanes[kind]
        with open(ln["epoch"], "w") as f:
            json.dump({"lane_class": ln["lane_class"], "socket": ln["socket"], "pid": pid, "daemon_epoch": EPOCH}, f)

    def env_of(self, kind):
        """The environment the lane's daemon gives a command job (measured): department = CYS_SOCKET + CYS_PACK_DIR; base = none."""
        if kind == "base":
            return {}
        return {"CYS_SOCKET": self.lanes[kind]["socket"], "CYS_PACK_DIR": self.lanes[kind]["pack"]}

    def snapshot(self):
        found = {}
        for d, dirs, files in os.walk(self.h):
            for n in files + dirs:
                p = os.path.join(d, n)
                st = os.lstat(p)
                found[os.path.relpath(p, self.h)] = (st.st_size, st.st_mtime_ns) if not os.path.isdir(p) else "dir"
        return found

    def close(self):
        for s in self.socks:
            s.close()
        shutil.rmtree(self.root)


def clean_env(extra):
    """The test's own environment without any lane variable (a test may run inside a seat), plus the cell's."""
    env = {k: v for k, v in os.environ.items() if k not in ("CYS_SOCKET", "CYS_PACK_DIR")}
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    env.update(extra)
    return env


class LaneAuto(unittest.TestCase):
    def setUp(self):
        self.fh = Home()

    def tearDown(self):
        self.fh.close()

    def drive(self, caller, env, args, live=()):
        """The fold in its own process under `caller`'s daemon (stubbed ancestry), no lane argument given by the driver."""
        desc = {"home": self.fh.h, "pid": PIDS[caller], "daemon_epoch": EPOCH, "live": list(live), "seat_dir": "seat",
                "lane_auto": True}
        p = os.path.join(self.fh.h, "lane.json")
        with open(p, "w") as f:
            json.dump(desc, f)
        before = self.fh.snapshot()
        r = subprocess.run([sys.executable, "-I", "-B", DRIVER, p, "--"] + args, capture_output=True, text=True,
                           env=clean_env(env), timeout=120)
        after = self.fh.snapshot()
        new = sorted(k for k in after if k not in before)
        changed = sorted(k for k in before if k in after and before[k] != after[k] and k != "lane.json")
        return r, new, changed

    def assert_ran_in(self, kind, r, new, changed):
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["gate"], "ran", r.stdout)
        store = os.path.relpath(os.path.join(self.fh.lanes[kind]["pack"], "round", "CONTEXT"), self.fh.h)
        self.assertIn(store, new, "the store root of %s was not created" % kind)
        self.assertEqual([k for k in new + changed if not (k == store or k.startswith(store + os.sep))], [],
                         "a write outside %s's store root" % kind)

    def assert_refused(self, r, new, changed, check):
        self.assertEqual(r.returncode, 9, "rc %s, stderr: %s" % (r.returncode, r.stderr))
        self.assertIn("LANE-REFUSED check=%s:" % check, r.stderr)
        self.assertEqual((new, changed), ([], []), "a refused run wrote")

    # --- the four ticket cells and their twins ---
    def test_base_lane_ok(self):
        r, new, changed = self.drive("base", self.fh.env_of("base"), ["--lane-auto", "--gate", "--json"])
        self.assert_ran_in("base", r, new, changed)
        self.assertIn("CYS_SOCKET unset (the base socket)", r.stderr)

    def test_department_lane_ok(self):
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"), ["--lane-auto", "--gate", "--json"])
        self.assert_ran_in("dept-5", r, new, changed)
        self.assertIn("CYS_SOCKET=%s" % self.fh.lanes["dept-5"]["socket"], r.stderr)

    def test_foreign_socket_refused(self):
        # a run under dept-5's daemon with an environment naming dept-7 whole: every name agrees, the caller is not dept-7
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-7"), ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "caller")
        # dept-7's socket with dept-5's pack: two lanes named
        env = dict(self.fh.env_of("dept-5"), CYS_SOCKET=self.fh.lanes["dept-7"]["socket"])
        r, new, changed = self.drive("dept-5", env, ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "agree")

    def test_linked_ledger_refused(self):
        # dept-5's ledger name is a link to the base lane's ledger (another lane's records)
        led = self.fh.lanes["dept-5"]["ledger"]
        os.unlink(led)
        os.symlink(self.fh.lanes["base"]["ledger"], led)
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"), ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "ledger")

    def test_missing_env_is_a_stated_refusal(self):
        # a department daemon's job with its environment stripped is taken for the base lane - and refused: the caller
        # runs under dept-5's daemon, not the base daemon. stderr names the variable that was not given.
        r, new, changed = self.drive("dept-5", {}, ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "caller")
        self.assertIn("CYS_SOCKET unset (the base socket)", r.stderr)
        self.assertIn("CYS_PACK_DIR unset (the base pack)", r.stderr)
        # half-set: the pack is given, the socket is not
        r, new, changed = self.drive("dept-5", {"CYS_PACK_DIR": self.fh.lanes["dept-5"]["pack"]},
                                     ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "agree")
        self.assertIn("CYS_SOCKET unset (the base socket)", r.stderr)
        # an empty value counts as not given (the product's rule: CYS_SOCKET '' = base)
        r, new, changed = self.drive("dept-5", {"CYS_SOCKET": "", "CYS_PACK_DIR": ""}, ["--lane-auto", "--gate", "--json"])
        self.assert_refused(r, new, changed, "caller")

    def test_lane_auto_takes_no_lane_argument(self):
        # the rejection must name the lane argument (an rc 2 for an unknown --lane-auto would pass a bare rc check)
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"),
                                     ["--lane-auto", "--gate", "--ledger", self.fh.lanes["dept-5"]["ledger"]])
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("unrecognized arguments: --ledger", r.stderr)
        self.assertEqual((new, changed), ([], []))

    def test_without_lane_auto_the_four_arguments_stay_required(self):
        # control: the explicit mode is unchanged (passes before and after the change)
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"), ["--gate", "--json"])
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("required", r.stderr)
        self.assertEqual((new, changed), ([], []))

    def flag_refused(self, flag, spelling):
        """FIX 1 (codex r1 WC1): under --lane-auto a lane flag ends rc 2 naming it and writes nothing - in BOTH spellings. With
        argparse's prefix matching on, --pack X / --pack=X were read as --pack-alias X (rc 0, records written)."""
        value = self.fh.lanes["dept-7"]["pack"]            # another lane's path
        extra = [flag, value] if spelling == "space" else ["%s=%s" % (flag, value)]
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"), ["--lane-auto", "--gate", "--json"] + extra)
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("unrecognized arguments: %s" % extra[0], r.stderr)
        self.assertEqual((new, changed), ([], []), "a refused run wrote")

    def test_wc1_foreign_pack_is_not_read_as_pack_alias(self):
        """codex r1 WC1, the reviewer's fixture shape (repro_pack.py): caller and env are dept-5; a dept-5 ledger row names a
        dept-7 file; dept-5 holds a DIFFERENT file at the same relative path. Plain --lane-auto: the path is 'could not be
        proven' (no file line). --pack <dept-7> / --pack=<dept-7>: refused, rc 2, no record (before the fix: read as
        --pack-alias, rc 0, the dept-5 map named the file). An intended --pack-alias keeps working (rc 0, the file line)."""
        self.fh.close()
        self.fh = Home(extra="wc1-long-home")                      # tearDown closes this one
        own, foreign = self.fh.lanes["dept-5"], self.fh.lanes["dept-7"]
        self.assertGreater(len("[review] ") + len(foreign["pack"]), 64, "the preview must end inside the pack root")
        now = time.mktime(time.strptime("2026-11-22 12:00:00", "%Y-%m-%d %H:%M:%S"))
        for name, ln in (("own", own), ("foreign", foreign)):
            d = os.path.join(ln["pack"], "round", "_evidence", "CASE")
            os.makedirs(d)
            with open(os.path.join(d, "proof.md"), "w") as f:
                f.write("%s lane record with different content\n" % name)
            os.utime(os.path.join(d, "proof.md"), (now - 20, now - 20))
        msg = "[review] " + os.path.join(foreign["pack"], "round", "_evidence", "CASE", "proof.md")
        row = {"surface": "7", "ts_epoch": now - 10, "origin": "queue", "preview": msg[:64],
               "sha256": hashlib.sha256(msg.encode()).hexdigest(), "chars": len(msg)}
        with open(own["ledger"], "w") as f:
            f.write(json.dumps(row) + "\n")
        with open(os.path.join(os.path.dirname(own["socket"]), "queue-state.json"), "w") as f:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": now - 60}], f)
        live = [{"surface_id": 7, "role": "worker"}]
        store = os.path.join(own["pack"], "round", "CONTEXT")
        base = ["--lane-auto", "--date", "2026-11-22", "--now", str(now), "--json"]

        def records():
            found = {}
            for d, _dirs, files in os.walk(store):
                for n in files:
                    if n.endswith(".md"):
                        with open(os.path.join(d, n), encoding="utf-8") as f:
                            found[os.path.relpath(os.path.join(d, n), store)] = f.read()
            return found

        def run(extra):
            if os.path.isdir(store):
                shutil.rmtree(store)
            r, _new, _changed = self.drive("dept-5", self.fh.env_of("dept-5"), base + extra, live=live)
            return r, records()

        r, rec = run([])
        self.assertEqual(r.returncode, 0, r.stderr)
        text = "\n".join(rec.values())
        self.assertIn("lines with a file: 0", text)
        self.assertIn("lines naming a path that could not be proven: 1", text)
        for extra in (["--pack", foreign["pack"]], ["--pack=" + foreign["pack"]]):
            with self.subTest(extra=extra[0][:7]):
                r, rec = run(extra)
                self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
                self.assertIn("unrecognized arguments: %s" % extra[0], r.stderr)
                self.assertEqual(rec, {}, "a refused run wrote a record")
        r, rec = run(["--pack-alias", foreign["pack"]])           # the intended option still works
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("queue [review] round/_evidence/CASE/proof.md", "\n".join(rec.values()))

    def test_no_abbreviation_in_either_mode(self):
        """FIX 1: no option abbreviation anywhere in the parser - a prefix of --lane-auto does not switch the mode, and in the
        explicit mode a prefix of --pack-alias is refused (measured: no caller passes an abbreviated option)."""
        r, new, changed = self.drive("dept-5", self.fh.env_of("dept-5"), ["--lane-a", "--gate", "--json"])
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertEqual((new, changed), ([], []))
        ln = self.fh.lanes["dept-5"]
        explicit = ["--ledger", ln["ledger"], "--pack", ln["pack"], "--socket", ln["socket"],
                    "--out", os.path.join(ln["pack"], "round", "CONTEXT")]
        r, new, changed = self.drive("dept-5", {}, explicit + ["--gate", "--json", "--pack-al", ln["pack"]])
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("unrecognized arguments: --pack-al", r.stderr)
        self.assertEqual((new, changed), ([], []))


for _flag in ("--ledger", "--pack", "--socket", "--out"):       # the 8 flag cells of FIX 1, one test each
    for _sp in ("space", "equals"):
        setattr(LaneAuto, "test_flag_refused_%s_%s" % (_flag[2:], _sp),
                (lambda f, s: lambda self: self.flag_refused(f, s))(_flag, _sp))


class RowText(unittest.TestCase):
    """ROW_COMMAND run as the daemon runs it: `sh -c` under a process whose executable is named cysd (a link to /bin/bash -
    a copied system binary is killed on macOS), with the real ancestry check (/bin/ps) and a stand-in `cys` answering the
    status query. The pack's bin/ links to this tree's bin/."""

    def setUp(self):
        self.fh = Home()
        self.tool = os.path.realpath(tempfile.mkdtemp(prefix="lkt-", dir="/tmp"))
        os.symlink("/bin/bash", os.path.join(self.tool, "cysd"))
        os.symlink(sys.executable, os.path.join(self.tool, "python3"))
        with open(os.path.join(self.tool, "cys"), "w") as f:
            f.write('#!/bin/sh\nprintf \'{"daemon": {"started_at": %s}, "surfaces": []}\\n\'\n' % EPOCH)
        os.chmod(os.path.join(self.tool, "cys"), 0o755)
        for ln in self.fh.lanes.values():
            os.symlink(BIN, os.path.join(ln["pack"], "bin"))

    def tearDown(self):
        self.fh.close()
        shutil.rmtree(self.tool)

    def run_row(self, daemon_of, env):
        """`cysd` writes ITS pid into daemon_of's epoch file, then runs the row with `sh -c` - as fire_command does."""
        ln = self.fh.lanes[daemon_of]
        script = ('printf \'{"lane_class": "%s", "socket": "%s", "pid": %%d, "daemon_epoch": %s}\' $$ > "%s"; '
                  '/bin/sh -c "$ROW"; rc=$?; exit $rc' % (ln["lane_class"], ln["socket"], EPOCH, ln["epoch"]))
        full = {"HOME": self.fh.h, "PATH": self.tool + ":/usr/bin:/bin:/usr/sbin:/sbin", "LANG": "en_US.UTF-8",
                "ROW": ROW_COMMAND}
        full.update(env)
        before = self.fh.snapshot()
        r = subprocess.run([os.path.join(self.tool, "cysd"), "-c", script], capture_output=True, text=True, env=full,
                           timeout=300)
        after = self.fh.snapshot()
        new = sorted(k for k in after if k not in before)
        changed = sorted(k for k in before if k in after and before[k] != after[k]
                         and not k.endswith(".epoch.json"))
        return r, new, changed

    def test_row_runs_in_the_base_lane(self):
        r, new, changed = self.run_row("base", self.fh.env_of("base"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), "gate ran", r.stdout + r.stderr)
        store = os.path.join(".cys", "pack", "round", "CONTEXT")
        self.assertIn(store, new)
        self.assertEqual([k for k in new + changed if not (k == store or k.startswith(store + os.sep))], [])

    def test_row_runs_in_a_department_lane(self):
        r, new, changed = self.run_row("dept-5", self.fh.env_of("dept-5"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), "gate ran", r.stdout + r.stderr)
        store = os.path.join(".cys", "pack-dept-dept-5", "round", "CONTEXT")
        self.assertIn(store, new)
        self.assertEqual([k for k in new + changed if not (k == store or k.startswith(store + os.sep))], [])

    def test_row_under_a_department_daemon_without_its_env_is_refused(self):
        r, new, changed = self.run_row("dept-5", {})
        self.assertEqual(r.returncode, 9, r.stdout + r.stderr)
        self.assertIn("LANE-REFUSED check=caller:", r.stderr)
        self.assertIn("CYS_SOCKET unset (the base socket)", r.stderr)
        self.assertEqual((new, changed), ([], []))

    def test_schedule_row_matches(self):
        """Row I-7 in schedule.rs (added by the integrator at step 90b) hands ROW_COMMAND to `sh -c`, every 30 minutes, with
        no delivery target and no base_only. Until the row is there this says so and is skipped (printed, never a pass)."""
        with open(SCHEDULE_RS, encoding="utf-8") as f:
            src = f.read()
        m = re.search(r'json!\(\{\s*"id": "context-fold-gate",(.*?)\}\),', src, re.S)
        if m is None:
            self.skipTest("row I-7 context-fold-gate is not in schedule.rs yet (integration step 90b adds it)")
        body = m.group(1)
        cmd = re.search(r'"command": "((?:[^"\\]|\\.)*)"', body)
        self.assertIsNotNone(cmd, body)
        self.assertEqual(json.loads('"%s"' % cmd.group(1)), ROW_COMMAND)
        self.assertIn('"every_minutes": 30,', body)
        self.assertIn('"action": "command",', body)
        for absent in ('"to"', '"text"', '"text_command"', '"base_only"'):
            self.assertNotIn(absent, body)


if __name__ == "__main__":
    unittest.main(verbosity=2)
