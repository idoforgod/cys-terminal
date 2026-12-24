#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_a4578_s2b.py - A4578 S2b RED rows b1-b12: a lane's queued notices reach that lane's own master, drained by
the master's SessionStart hook (design round/_evidence/a4578-s2/s2b/S2B-DESIGN-ADD2-705.md, accepted by
HEAD-RULING-S2B-ADD2-707.md with one change: the block's stderr goes to <pack>/_round/wakeups/session-drain.log too).
The head's answer to the race at the hook's end (coordinator, 2026-12-17): right after os.setsid() the drain writes ONE line
"detached <its pid>" to its stdout (= the lane's session-drain.log); the block, after `nohup ... &`, waits for "detached $!"
in that log in steps of 0.1 s, at most 1 s, then returns either way - only when the pending folder exists.
Written before the block exists: every row but the controls fails today, with the text in s2b-red-texts-v2.tsv.

A start = one run of the REAL hooks/session-start.sh with `sh`, as the SessionStart of a seat:
  scratch HOME (one per row; the two lanes of b1 share it), scratch CYS_LOCAL_DIR, a scratch lane pack
  <HOME>/.cys/pack-dept-<name> (directives, soul.md, memory/MEMORY.md; bin/ = a symlink to this pack's bin/; no hooks/,
  so the lane guard lets the real hook run), CYS_ROLE, CYS_SOCKET = a scratch path (no socket behind it),
  CYS_SURFACE_ID, CYS_PY = this interpreter, and a stub `cys` FIRST in PATH (then /usr/bin:/bin:/usr/sbin:/sbin only).
  The hook runs in its OWN session (start_new_session=True: its process group id = its pid; the test process is never
  in it). Right after the hook returns, the rig sends SIGTERM, then SIGHUP, to that group, as a harness that kills the
  hook's group would: a drain that stayed in the hook's group (nohup alone does not leave it) dies there, and the
  drain-waiting helper (Rig.wait_drain) fails the row with its own text. This makes --detach-session provable.
  Rows b1 and b8 ALSO send SIGKILL to the group after those two: only a drain that has really left the group survives it.
The stub appends one JSON line per call (argv, CYS_SOCKET, send text, its answer) to <folder of CYS_SOCKET>/stub-cys.log,
so each lane has its own log. It answers surface-role / reclaim-role / claim-role like a daemon that agrees with the
seat; `list` shows a live master unless <socket folder>/dead exists; `send` exits 1 if <socket folder>/fail exists,
sleeps 30 s and exits 1 if <socket folder>/hang exists, else answers "QUEUED (depth 1) durable=true".
Notices come from the real tools only: javis_wakeup.py enqueue (JAVIS_ROOT = the lane's pack, where the fixed preflight
puts them) or javis_preflight's own notice path (b1, b2, b4: Preflight._parked_merge_wakes / c68_merge_pending_age, run
in this process with a stand-in seat, fix=True). The one hand-made file is b4's old "sent" mark.
The detached drain is awaited by a bounded poll of the lane's session-drain.log and the process table, never by sleep
alone; teardown kills every process whose command line names the row's scratch folder. No daemon, no real socket, no
real pack. The test never reads the hook's source.

  b1  two lanes, same kind (parked-merge, merge-review), one home folder: each master gets its own text, once
  b2  a lane without `_round` in its process folder is told
  b3  a failed send: the notice waits and goes with the next master session start
  b4  the old shared-queue notice is left and said anew, once
  b5  control: no CYS_SOCKET = nothing sent
  b6  the master is not there at the start's drain: nothing lost; delivered once at the next master session start
  b7  three failed sends (three starts): still pending; the fourth start with an answering master delivers it once
  b8  the cap: 7 items: the first start sends one digest of the 5 oldest, 2 stay; the next start the 2; none lost, none twice
  b9  a hung drain (stub send sleeps 30 s): when the hook returned its log already held "detached <pid>" of this drain;
      the hook added under 1.0 s against the same seat's start without notices and returned long before the hang ended;
      stdout and exit code as without pending notices; the drain ends by its limit (a line in its log)
  b10 a worker start and a CSO start with pending notices: nothing starts, nothing sent, hook stdout unchanged
  b11 Windows skip (`uname` stub prints MINGW64_NT-10.0): nothing starts, hook stdout and exit code unchanged
  b12 the 1 s timeout case (no line) = the hook returns, notice still pending: the lane's bin/ is a real folder of
      symlinks to every real bin file but javis_wakeup.py, which is a stub that sleeps 5 s and writes nothing

  env -u CYS_PACK_DIR python3 -I -B cysjavis-pack/bin/tests/test_a4578_s2b.py
"""
import hashlib
import importlib.util
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

sys.dont_write_bytecode = True   # the preflight import must not write __pycache__ into the pack's bin/

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
PACK_SRC = os.path.dirname(BIN)
HOOK = os.path.join(PACK_SRC, "hooks", "session-start.sh")

WAIT_S = 20.0            # bound of every wait for a detached drain to end
QUIET_S = 3.0            # rows where nothing may start: watch at least this long
POLL_S = 0.1
HARD_LIMIT_S = 10.0      # the block's --hard-limit (design ADD2)
B9_END_S = HARD_LIMIT_S + 5.0   # b9: the hung drain has ended this long after the start began
B9_ADDED_S = 1.0         # b9: the hook adds less than this against the same seat's start without notices (head)
HANG_S = 30.0            # b9: the stub send sleeps this long
B9_HOOK_MAX_S = HANG_S / 3   # b9: "long before the hang ended" = the hook returned within a third of the hang
B12_ADDED_MIN_S = 0.9    # b12: the hook waited (head)
B12_ADDED_MAX_S = 4.0    # b12: the hook stopped waiting: never more than this (measured 2.36 s at GitHub on 12-23, the limit was 2.0; the stub sleeps 5 s) ...
B12_SPARE_S = 1.0        # ... and less than this and twice what the hook's ten turns take on this machine in the same run
TOOL_STUB = "import time\ntime.sleep(5)\n"   # b12: the pack's javis_wakeup.py - sleeps 5 s, writes nothing
DETACHED = re.compile(r"^detached (\d+)\s*$", re.M)
SYS_PATH = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
PARKED = {"bin/javis_x.py": {"kind": "user-kept", "version": "0.15.5"}}
WID = re.compile(r"W-[0-9a-f]{10}")
BASE = None

STUB_PY = r'''import json, os, sys, time
NOSOCK = @NOSOCK@
a = sys.argv[1:]
cmd = a[0] if a else ""
sock = os.environ.get("CYS_SOCKET", "")
d = os.path.dirname(sock) if sock else NOSOCK


def marker(name):
    return os.path.exists(os.path.join(d, name))


answer = ""
if cmd == "send":
    answer = "hang" if marker("hang") else "fail" if marker("fail") else "ok"
os.makedirs(d, exist_ok=True)
with open(os.path.join(d, "stub-cys.log"), "a", encoding="utf-8") as f:
    f.write(json.dumps({"argv": a, "socket": sock, "text": a[-1] if cmd == "send" and len(a) > 1 else "",
                        "answer": answer}) + "\n")
if cmd == "reclaim-role":
    role = a[a.index("--env-role") + 1] if "--env-role" in a[:-1] else os.environ.get("CYS_ROLE", "")
    sys.stdout.write("role=%s\nreason=already_roled\nenv_role=self\ndetail=\n" % role)
elif cmd == "claim-role":
    sys.stdout.write("claimed\n")
elif cmd == "list":
    if not marker("dead"):
        sys.stdout.write("surface:1\trole=master\n")
    sys.stdout.write("surface:2\trole=worker\n")
elif cmd == "send":
    if answer == "hang":
        time.sleep(30)
    while marker("hold"):   # r1, r2: the send waits while the test holds it
        time.sleep(0.05)
    if answer != "ok":
        sys.stderr.write("stub cys: send not taken (%s)\n" % answer)
        sys.exit(1)
    sys.stdout.write("QUEUED (depth 1) durable=%s\n" % ("false" if marker("nondurable") else "true"))   # r5: durable=false
sys.exit(0)
'''
CYS_WRAP = '#!/bin/sh\nexec %s -I -S -B %s "$@"\n'
UNAME_STUB = "#!/bin/sh\necho MINGW64_NT-10.0\n"


def setUpModule():
    global BASE
    for k in list(os.environ):
        if k.startswith(("CYS_", "JAVIS_", "AITERM_", "_CYS_")) or k == "CLAUDE_CONFIG_DIR":
            del os.environ[k]
    BASE = os.path.realpath(tempfile.mkdtemp(prefix="s2b-"))
    os.makedirs(os.path.join(BASE, "home0"))
    os.environ.update({"HOME": os.path.join(BASE, "home0"), "PYTHONDONTWRITEBYTECODE": "1"})


def tearDownModule():
    if BASE:
        kill_under(BASE)
        shutil.rmtree(BASE, ignore_errors=True)


def _write(path, text, mode=None):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    if mode is not None:
        os.chmod(path, mode)


def _size(path):
    try:
        return os.path.getsize(path)
    except OSError:
        return 0


def _bytes(path):
    try:
        with open(path, "rb") as f:
            return f.read()
    except OSError:
        return None


def _records(path):
    out = []
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            for ln in f:
                try:
                    r = json.loads(ln)
                except ValueError:
                    continue
                if isinstance(r, dict):
                    out.append(r)
    except OSError:
        pass
    return out


def _ps():
    """[(pid, full command line)] of every process but this one."""
    try:
        out = subprocess.run(["ps", "-A", "-ww", "-o", "pid=", "-o", "command="], capture_output=True, timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return []
    rows = []
    for ln in out.decode("utf-8", "replace").splitlines():
        pid, _sep, cmd = ln.strip().partition(" ")
        if pid.isdigit() and int(pid) != os.getpid():
            rows.append((int(pid), cmd))
    return rows


def _drain_pids(lane):
    return [p for p, c in _ps() if "javis_wakeup.py" in c and lane.pack + "/" in c]


def _drain_lines(lane):
    """Lines the lane's session-drain.log got since the last start, without the drain's own "detached <pid>" line."""
    new = (_bytes(lane.log) or b"")[lane.mark:].decode("utf-8", "replace")
    return [ln for ln in new.splitlines() if ln.strip() and not DETACHED.match(ln)]


def _group_kill(pgid, sigkill=False, reaped=False):
    """SIGTERM, then SIGHUP, to the hook's own process group right after the hook returned and was reaped; with `sigkill`
    (rows b1, b8) SIGKILL after those two. The group id is the hook's pid (start_new_session=True); the test process is in
    another session, and the guard below refuses its own group. True = the group still had a member: something the hook
    started had not left the hook's group. ProcessLookupError = the group is empty. PermissionError (head 712 ruling b3):
    with `reaped` (we hold the leader's exit status) the pgid may belong to someone else now - not ours any more, nothing
    more is signalled; with a live leader it stays an error (a sandbox that blocks our own child must stay visible)."""
    if pgid in (os.getpid(), os.getpgrp()):
        raise RuntimeError("SETUP: the hook's process group is the test's own")
    hit = False
    for sig in (signal.SIGTERM, signal.SIGHUP) + ((signal.SIGKILL,) if sigkill else ()):
        try:
            os.killpg(pgid, sig)
            hit = True
        except ProcessLookupError:
            pass
        except PermissionError:
            if not reaped:
                raise
            break
    return hit


def kill_under(root):
    """Teardown: kill every process whose command line names `root` (a detached drain, a hung stub send); bounded."""
    end = time.monotonic() + 10
    while time.monotonic() < end:
        pids = [p for p, c in _ps() if root in c]
        if not pids:
            return
        for p in pids:
            try:
                os.kill(p, signal.SIGKILL)
            except OSError:
                pass
        time.sleep(POLL_S)


_PF = []


def _preflight():
    """javis_preflight of this pack, loaded once into this process (HOME is the scratch one by then)."""
    if not _PF:
        spec = importlib.util.spec_from_file_location("pf_s2b", os.path.join(BIN, "javis_preflight.py"))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        _PF.append(mod)
    return _PF[0]


class _Seat:
    """The parts of a Preflight the two notice callers use; fix = the boot's standard call (--fix)."""
    fix = True

    def skipped(self, _cid):
        return False

    def add(self, *_a):
        pass


class Lane:
    """One department lane: its pack, its socket (a path only), its stub log, its drain log. tool_stub (b12): the pack's bin/
    is a real folder of symlinks to every entry of this pack's bin/ but javis_wakeup.py, which is TOOL_STUB."""

    def __init__(self, rig, name, tool_stub=False, pack_name=None):
        self.name = name
        self.pack = os.path.join(rig.home, ".cys", pack_name or "pack-dept-" + name)
        self.sockdir = os.path.join(rig.home, ".local", "state", "cys-dept-" + name)   # the lane's own socket path (lib.rs dept_socket_path)
        self.sock = os.path.join(self.sockdir, "cys.sock")
        self.stublog = os.path.join(self.sockdir, "stub-cys.log")
        self.wk = os.path.join(self.pack, "_round", "wakeups")
        self.log = os.path.join(self.wk, "session-drain.log")
        self.mark = 0
        self.t_start = 0.0
        self.group_hit = False
        self.at_return = b""      # what the drain log got since the start, read right after the hook returned (before the kill)
        os.makedirs(os.path.join(self.pack, "directives"))
        for d in ("MASTER", "WORKER", "CSO", "REVIEWER"):
            _write(os.path.join(self.pack, "directives", "%s_DIRECTIVE.md" % d), "DIRECTIVE-BODY-%s\n" % d)
        _write(os.path.join(self.pack, "soul.md"), "SOUL-BODY\n")
        os.makedirs(os.path.join(self.pack, "memory"))
        _write(os.path.join(self.pack, "memory", "MEMORY.md"), "MEMORY-INDEX\n")
        if tool_stub:
            pbin = os.path.join(self.pack, "bin")
            os.makedirs(pbin)
            for n in sorted(os.listdir(BIN)):
                if n != "javis_wakeup.py":
                    os.symlink(os.path.join(BIN, n), os.path.join(pbin, n))
            _write(os.path.join(pbin, "javis_wakeup.py"), TOOL_STUB)
        else:
            os.symlink(BIN, os.path.join(self.pack, "bin"))
        # the real tool for enqueue (in a tool_stub lane the pack's copy is the stub); same file either way
        self.tool = os.path.join(BIN if tool_stub else os.path.join(self.pack, "bin"), "javis_wakeup.py")
        os.makedirs(self.sockdir)


class Rig:
    """One scratch HOME with the stub `cys` (and a stub `uname` for b11); lanes live in it."""

    def __init__(self, tc):
        self.tc = tc
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="rig-", dir=BASE))
        self.home = os.path.join(self.root, "home")
        self.stubbin = os.path.join(self.root, "stubbin")
        self.unamebin = os.path.join(self.root, "unamebin")
        self.nosock = os.path.join(self.root, "no-socket")
        for d in (self.home, self.stubbin, self.unamebin, self.nosock):
            os.makedirs(d)
        stub = os.path.join(self.stubbin, "cys_stub.py")
        _write(stub, STUB_PY.replace("@NOSOCK@", repr(self.nosock)))
        _write(os.path.join(self.stubbin, "cys"), CYS_WRAP % (shlex.quote(sys.executable), shlex.quote(stub)), 0o755)
        _write(os.path.join(self.unamebin, "uname"), UNAME_STUB, 0o755)
        tc.addCleanup(self.close)

    def close(self):
        kill_under(self.root)
        shutil.rmtree(self.root, ignore_errors=True)

    def lane(self, name, tool_stub=False, pack_name=None):
        return Lane(self, name, tool_stub, pack_name)

    def path(self, windows=False):
        return os.pathsep.join(([self.unamebin] if windows else []) + [self.stubbin] + SYS_PATH)

    def env(self, lane, role, socket, windows):
        env = {"HOME": self.home, "PATH": self.path(windows), "CYS_PACK_DIR": lane.pack, "CYS_ROLE": role,
               "CYS_SURFACE_ID": "3", "CYS_PY": sys.executable, "CYS_LOCAL_DIR": os.path.join(self.root, "no-local")}
        if socket:
            env["CYS_SOCKET"] = socket if isinstance(socket, str) else lane.sock
        for k in ("LANG", "LC_ALL", "LC_CTYPE"):
            if os.environ.get(k):
                env[k] = os.environ[k]
        return env

    def start(self, lane, role="master", socket=True, windows=False, sigkill=False):
        """One SessionStart of a seat of `lane`: the real hook with `sh`, stdin /dev/null, process folder = this home, in its
        own session. Right after it returns: lane.at_return = what the drain log got since the start; then SIGTERM, SIGHUP
        (and SIGKILL with `sigkill`) to its process group (lane.group_hit = the kill reached a process). Returns (exit code,
        stdout bytes, seconds from the hook's spawn to its return - the read and the kill not counted)."""
        env = self.env(lane, role, socket, windows)
        if windows:
            u = subprocess.run(["sh", "-c", "uname -s"], env=env, capture_output=True, timeout=30)
            if not u.stdout.startswith(b"MINGW"):
                raise RuntimeError("SETUP: the uname stub is not first in PATH: %r" % u.stdout)
        lane.mark = _size(lane.log)
        lane.t_start = time.monotonic()
        p = subprocess.Popen(["sh", HOOK], cwd=self.home, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, start_new_session=True)
        try:
            out, err = p.communicate(timeout=60)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            p.communicate()
            raise RuntimeError("SETUP: the hook did not return within 60 s")
        secs = time.monotonic() - lane.t_start
        lane.at_return = (_bytes(lane.log) or b"")[lane.mark:]
        lane.group_hit = _group_kill(p.pid, sigkill, reaped=p.returncode is not None)
        if p.returncode != 0 or b"MEMORY-INDEX" not in out:
            raise RuntimeError("SETUP: the hook did not reach its end as a %s seat (rc %s): %r"
                               % (role, p.returncode, (out + err)[-600:]))
        return p.returncode, out, secs

    def wait_drain(self, lane, bound=WAIT_S):
        """Bounded poll: True once the drain of the last start has ended - the lane's session-drain.log got a line since that
        start other than the drain's "detached <pid>" line, and no javis_wakeup.py process of this lane is left. No such
        end within `bound`: if the group kill of that start reached a process and the drain left neither a line nor a live
        process, the drain died with the hook's group (this helper fails the row); else False, and the row's own text
        fails."""
        end = time.monotonic() + bound
        while True:
            if _drain_lines(lane) and not _drain_pids(lane):
                return True
            if time.monotonic() >= end:
                break
            time.sleep(POLL_S)
        died = lane.group_hit and _size(lane.log) <= lane.mark and not _drain_pids(lane)
        self.tc.assertFalse(died, "the drain died with the hook's process group")
        return False

    def quiet(self, lane):
        """Rows where nothing may start: watch at least QUIET_S, longer (up to WAIT_S) while a drain process of the lane
        lives. True = something started: a drain process was seen, or the lane's session-drain.log got a line."""
        seen, t0 = False, time.monotonic()
        while True:
            alive = bool(_drain_pids(lane))
            seen = seen or alive
            el = time.monotonic() - t0
            if (el >= QUIET_S and not alive) or el >= WAIT_S:
                return seen or _size(lane.log) > lane.mark
            time.sleep(POLL_S)

    def enqueue(self, lane, task, reason, root=None, key=None):
        """The real tool: javis_wakeup.py enqueue --to master; queue root = the lane's pack unless `root`. Returns the W-id."""
        cmd = [sys.executable, "-I", "-B", lane.tool, "enqueue", "--to", "master", "--task", task, "--reason", reason]
        if key:
            cmd += ["--idempotency-key", key]
        env = dict(os.environ, HOME=self.home, PATH=self.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=root or lane.pack)
        r = subprocess.run(cmd, cwd=self.home, env=env, capture_output=True, timeout=60)
        out = r.stdout.decode("utf-8", "replace")
        try:
            return json.loads(out.strip().splitlines()[-1])["id"]
        except (ValueError, IndexError, KeyError, TypeError):
            raise RuntimeError("SETUP: the real enqueue failed (rc %s): %s%s"
                               % (r.returncode, out, r.stderr.decode("utf-8", "replace")))

    def check(self, lane, kind):
        """One notice check of the lane through javis_preflight's own path, as the lane's boot runs it: CYS_PACK_DIR = the
        lane, its CYS_SOCKET, JAVIS_ROOT unset, process folder = this rig's home folder, --fix."""
        pf = _preflight()
        saved, old = dict(os.environ), os.getcwd()
        os.environ.pop("JAVIS_ROOT", None)
        os.environ.update({"HOME": self.home, "PATH": self.path(), "CYS_PACK_DIR": lane.pack, "CYS_SOCKET": lane.sock})
        os.chdir(self.home)
        try:
            if kind == "merge-review":
                _write(os.path.join(lane.pack, ".merge-pending.json"),
                       json.dumps({"bin/javis_y.py": {"kind": "conflicted", "ts": time.time() - 40 * 86400}}))
                pf.Preflight.c68_merge_pending_age(_Seat())
            else:
                pf.Preflight._parked_merge_wakes(_Seat(), PARKED)
        finally:
            os.chdir(old)
            os.environ.clear()
            os.environ.update(saved)

    def sends(self, lane, answer="ok"):
        """Texts of the `cys send` calls made through this lane's socket (answer None = whatever the stub answered)."""
        return [r.get("text", "") for r in _records(lane.stublog) if r.get("argv", [""])[:1] == ["send"]
                and (answer is None or r.get("answer") == answer)]

    def all_sends(self):
        """Every `cys send` call of this rig, through any socket or none."""
        out, state = [], os.path.join(self.home, ".local", "state")
        for d in [os.path.join(self.root, n) for n in sorted(os.listdir(self.root))] + (
                [os.path.join(state, n) for n in sorted(os.listdir(state))] if os.path.isdir(state) else []):
            out += [r for r in _records(os.path.join(d, "stub-cys.log")) if r.get("argv", [""])[:1] == ["send"]]
        return out

    def pending(self, lane):
        d = os.path.join(lane.wk, "pending")
        return sorted(n for n in os.listdir(d) if n.endswith(".json")) if os.path.isdir(d) else []

    def queued_ids(self, lane):
        """W-ids the lane's OWN queue took (its ledger's "queued" events)."""
        return [r["wakeup_id"] for r in _records(os.path.join(lane.wk, "queue.jsonl"))
                if r.get("event") == "queued" and r.get("wakeup_id")]

    def marker(self, lane, name, on):
        p = os.path.join(lane.sockdir, name)
        if on:
            _write(p, "")
        elif os.path.exists(p):
            os.remove(p)

    def next_second(self):
        """queued_at has whole seconds: the next enqueue starts in a new second, so 'oldest' is never a tie."""
        s = int(time.time())
        while int(time.time()) == s:
            time.sleep(0.02)


class S2bRows(unittest.TestCase):

    def test_a4578_s2b_b1_two_lanes_same_kind_each_master_gets_its_own_text_once(self):
        """b1: two lanes, the same kind, ONE home folder as process folder (with `_round`, as today): each master gets
        its own text, once. Both kinds of preflight's lane-blind past: parked-merge (coalesced) and merge-review
        (suppressed). "Own" = the W-id its own lane's queue took. Every start's group kill ends with SIGKILL."""
        for kind in ("parked-merge", "merge-review"):
            with self.subTest(kind=kind):
                rig = Rig(self)
                os.makedirs(os.path.join(rig.home, "_round"))
                l1, l2 = rig.lane("b1-one"), rig.lane("b1-two")
                rig.check(l1, kind)
                rig.check(l2, kind)
                rig.start(l1, sigkill=True)
                rig.wait_drain(l1)
                s1 = rig.sends(l1)
                self.assertEqual(len(s1), 1, "nobody was told: lane 1's master did not get one notice")
                rig.start(l2, sigkill=True)
                rig.wait_drain(l2)
                s2 = rig.sends(l2)
                self.assertEqual(len(s2), 1, "lane 2's notice was swallowed: lane 2's master did not get one notice")
                own1, own2 = set(rig.queued_ids(l1)), set(rig.queued_ids(l2))
                got1, got2 = set(WID.findall(s1[0])), set(WID.findall(s2[0]))
                self.assertTrue(own1 and own1 <= got1, "lane 1's master did not get lane 1's own notice")
                self.assertFalse(own2 & got1, "lane 1's master got lane 2's notice")
                self.assertTrue(own2 and own2 <= got2, "lane 2's master did not get lane 2's own notice")
                self.assertFalse(own1 & got2, "lane 2's master got lane 1's notice")

    def test_a4578_s2b_b2_a_lane_without_round_in_its_process_folder_is_told(self):
        """b2: the process folder (the home folder) has no `_round`: the lane's notice is written in its own queue and
        its master is told at its next session start; nothing lands below the process folder."""
        rig = Rig(self)
        lane = rig.lane("b2")
        rig.check(lane, "parked-merge")
        self.assertTrue(os.path.isfile(os.path.join(lane.wk, "queue.jsonl")), "no notice was written in the lane's queue")
        rig.start(lane)
        rig.wait_drain(lane)
        self.assertEqual(len(rig.sends(lane)), 1, "the lane's master was not told")
        self.assertFalse(os.path.exists(os.path.join(rig.home, "_round")), "the queue was written below the process folder")

    def test_a4578_s2b_b3_a_failed_send_waits_and_goes_with_the_next_master_session_start(self):
        """b3: the send of the first start fails: the notice waits and goes with the NEXT master session start."""
        rig = Rig(self)
        lane = rig.lane("b3")
        wid = rig.enqueue(lane, "b3-task", "b3 notice")
        rig.marker(lane, "fail", True)
        rig.start(lane)
        rig.wait_drain(lane)
        self.assertEqual(len(rig.sends(lane, "fail")), 1, "the first start did not try the send")
        self.assertEqual(len(rig.pending(lane)), 1, "the notice was lost after a failed send")
        rig.marker(lane, "fail", False)
        rig.start(lane)
        rig.wait_drain(lane)
        ok = rig.sends(lane)
        self.assertEqual(len(ok), 1, "the notice did not go with the next master session start")
        self.assertIn(wid, ok[0], "the next master session start sent another text")

    def test_a4578_s2b_b4_the_old_shared_queue_notice_is_left_and_said_anew_once(self):
        """b4: a notice the 0.15.5 tools left in the shared queue of the home folder, marked "sent" with the 0.15.5
        fingerprint: it is left as it is and sent to nobody; the lane says it anew into its own queue, once - not a
        third time."""
        rig = Rig(self)
        lane = rig.lane("b4")
        name = os.path.basename(lane.pack)
        parked = sorted("%s:%s:%s" % (r, v["kind"], v["version"]) for r, v in PARKED.items())
        fp_old = hashlib.sha1("\n".join(parked).encode("utf-8")).hexdigest()[:16]   # the 0.15.5 fingerprint, frozen here
        rig.enqueue(lane, "parked-merge", "old notice of %s" % name, root=rig.home,
                    key="parked-merge-%s-%s" % (name, fp_old))
        marks = os.path.join(lane.pack, "state", "notice-marks")
        os.makedirs(marks)
        _write(os.path.join(marks, "parked-merge.%s.sent" % fp_old),
               json.dumps({"pid": 1, "at": time.time() - 3600, "fp": fp_old}))
        old = os.path.join(rig.home, "_round", "wakeups", "pending", "master__parked-merge.json")
        before = _bytes(old)
        if before is None:
            raise RuntimeError("SETUP: the old shared-queue notice was not written")
        rig.check(lane, "parked-merge")
        rig.start(lane)
        rig.wait_drain(lane)
        self.assertEqual(len(rig.sends(lane)), 1, "marked as sent, never raised again")
        rig.check(lane, "parked-merge")
        rig.start(lane)
        rig.wait_drain(lane)
        self.assertEqual(len(rig.sends(lane)), 1, "said a third time")
        self.assertFalse([r for r in rig.all_sends() if "old notice" in r.get("text", "")],
                         "the old notice of the shared queue was sent")
        self.assertEqual(_bytes(old), before, "the old notice in the shared queue was changed or removed")

    def test_a4578_s2b_b5_control_no_cys_socket_nothing_sent(self):
        """b5 (control, green today): a master start of a department lane without CYS_SOCKET sends nothing."""
        rig = Rig(self)
        lane = rig.lane("b5")
        rig.enqueue(lane, "b5-task", "b5 notice")
        rig.start(lane, socket=False)
        rig.quiet(lane)
        self.assertEqual(rig.all_sends(), [], "CONTROL: a master start without CYS_SOCKET sent a notice")

    def test_a4578_s2b_b6_master_not_there_nothing_lost_delivered_once_at_the_next_start(self):
        """b6: at the start's drain `cys list` shows no master: nothing is sent and nothing lost; the next master
        session start delivers it, once."""
        rig = Rig(self)
        lane = rig.lane("b6")
        wid = rig.enqueue(lane, "b6-task", "b6 notice")
        rig.marker(lane, "dead", True)
        rig.start(lane)
        rig.wait_drain(lane)
        self.assertEqual(rig.sends(lane, None), [], "sent to a master that is not there")
        self.assertEqual(len(rig.pending(lane)), 1, "the notice was lost while the master was not there")
        rig.marker(lane, "dead", False)
        rig.start(lane)
        rig.wait_drain(lane)
        ok = rig.sends(lane)
        self.assertEqual(len(ok), 1, "the master came back and was never told")
        self.assertIn(wid, ok[0], "the master came back and got another text")

    def test_a4578_s2b_b7_three_failed_sends_still_pending_the_fourth_start_delivers_once(self):
        """b7: three starts, each send fails: the notice is still pending; the fourth start, with a master that
        answers, delivers it once."""
        rig = Rig(self)
        lane = rig.lane("b7")
        wid = rig.enqueue(lane, "b7-task", "b7 notice")
        rig.marker(lane, "fail", True)
        for n in (1, 2, 3):
            rig.start(lane)
            rig.wait_drain(lane)
            self.assertEqual(len(rig.sends(lane, "fail")), n, "a start did not try the send")
        self.assertEqual(len(rig.pending(lane)), 1, "lost after three failed sends")
        rig.marker(lane, "fail", False)
        rig.start(lane)
        rig.wait_drain(lane)
        ok = rig.sends(lane)
        self.assertEqual(len(ok), 1, "the fourth start did not deliver it once")
        self.assertIn(wid, ok[0], "the fourth start sent another text")

    def test_a4578_s2b_b8_cap_five_oldest_first_the_two_left_at_the_next_start(self):
        """b8: 7 pending items for the master. The first start sends ONE digest of the 5 oldest, 2 stay pending; the
        next start sends the 2; none lost, none twice. cap-7 is the oldest, cap-1 the newest, so file-name order is
        the reverse of age. Every start's group kill ends with SIGKILL."""
        rig = Rig(self)
        lane = rig.lane("b8")
        ids = []
        for n in range(7, 0, -1):
            rig.next_second()
            ids.append(rig.enqueue(lane, "cap-%d" % n, "cap notice %d" % n))
        oldest5, newest2 = ids[:5], ids[5:]
        rig.start(lane, sigkill=True)
        rig.wait_drain(lane)
        ok = rig.sends(lane)
        self.assertEqual(len(ok), 1, "the first start did not send one digest")
        self.assertEqual(set(WID.findall(ok[0])), set(oldest5), "the first digest is not the 5 oldest")
        self.assertEqual(rig.pending(lane), ["master__cap-1.json", "master__cap-2.json"], "the 2 newest did not stay pending")
        rig.start(lane, sigkill=True)
        rig.wait_drain(lane)
        ok = rig.sends(lane)
        self.assertEqual(len(ok), 2, "the next start did not send the 2 left")
        self.assertEqual(set(WID.findall(ok[1])), set(newest2), "the next start did not send the 2 left")
        self.assertEqual([sum(i in t for t in ok) for i in ids], [1] * 7, "a notice was lost or sent twice")
        self.assertEqual(rig.pending(lane), [], "a delivered notice is still pending")

    def test_a4578_s2b_b9_a_hung_drain_does_not_hold_the_session_start(self):
        """b9: the stub's send sleeps HANG_S (30 s).
        (a) When the hook returned, the lane's session-drain.log already held "detached <pid>" of this drain: the log is
            read right after the hook's return, before the group kill (Rig.start: lane.at_return); "this drain" = the
            pid in that line is a live javis_wakeup.py process of this lane (the hung drain is the only one).
        (b) The hook's added time against the same seat's start without notices is under B9_ADDED_S: t1 - t0, each the
            seconds from the hook's spawn to its return; t0 = the same rig, lane and env before any notice was queued
            (no pending folder, so the block waits nothing).
        (c) The hook returned long before the hang ended: t1 under B9_HOOK_MAX_S (a third of the hang).
        Stdout and exit code as without pending notices; the drain ends by its limit, with a line in its log, within
        B9_END_S of the start."""
        rig = Rig(self)
        lane = rig.lane("b9")
        rc0, out0, t0 = rig.start(lane)
        rig.enqueue(lane, "b9-task", "b9 notice")
        rig.marker(lane, "hang", True)
        _load_line("b9")   # 0.15.6 G3 (R4 m1): the load before the timed step
        rc1, out1, t1 = rig.start(lane)
        said = [int(n) for n in DETACHED.findall(lane.at_return.decode("utf-8", "replace"))]
        live = _drain_pids(lane)
        self.assertTrue([n for n in said if n in live],
                        'when the hook returned, the log did not hold "detached <pid>" of this drain')
        self.assertLess(t1 - t0, B9_ADDED_S, "the hook added 1.0 s or more against the same seat's start without notices")
        self.assertLess(t1, B9_HOOK_MAX_S, "the hook did not return long before the hang ended")
        self.assertEqual((rc1, out1), (rc0, out0), "a start with a pending notice changed the hook's stdout or exit code")
        ended = rig.wait_drain(lane, bound=max(0.0, B9_END_S - (time.monotonic() - lane.t_start)))
        self.assertTrue(ended, "the hung drain did not end by its limit with a line in its log")

    def test_a4578_s2b_b10_worker_and_cso_starts_drain_nothing(self):
        """b10 (control, green today): a worker start and a CSO start with pending notices: nothing starts, nothing is
        sent, the hook's stdout is the same as that seat's start before the notice was queued."""
        for role in ("worker", "cso"):
            with self.subTest(role=role):
                rig = Rig(self)
                lane = rig.lane("b10")
                _rc0, out0, _t0 = rig.start(lane, role=role)
                rig.enqueue(lane, "b10-task", "b10 notice")
                _rc1, out1, _t1 = rig.start(lane, role=role)
                self.assertFalse(rig.quiet(lane), "a non-master start started a drain")
                self.assertEqual(rig.all_sends(), [], "a non-master start sent a notice")
                self.assertEqual(out1, out0, "a non-master start changed the hook's stdout")

    def test_a4578_s2b_b11_windows_start_drains_through_the_tool(self):
        """b11 (S2B-WIN-DRAIN, 0.15.6; before: Windows skipped the drain): `uname` prints MINGW64_NT-10.0 (Git Bash): a master
        start with a pending notice runs the same drain; stdout and exit code are those of the start before the notice was
        queued. Here the tool is a POSIX Python and drains itself; its Windows child is row b11w."""
        rig = Rig(self)
        lane = rig.lane("b11")
        rc0, out0, _t0 = rig.start(lane, windows=True)
        rig.enqueue(lane, "b11-task", "b11 notice")
        rc1, out1, _t1 = rig.start(lane, windows=True)
        self.assertTrue(rig.wait_drain(lane), "a Windows start ran no drain")
        self.assertEqual(len(rig.all_sends()), 1, "a Windows start did not send the notice once")
        self.assertEqual(rig.pending(lane), [], "the sent notice is still pending")
        self.assertEqual((rc1, out1), (rc0, out0), "a Windows start changed the hook's stdout or exit code")

    def test_a4578_s2b_b11w_the_windows_child_and_the_windows_lane_names(self):
        """b11w (S2B-WIN-DRAIN): on Windows the tool starts a child of its own - no window, its own group, none of the hook's
        handles, without --detach-session (else it would start children for ever) - and the lane's endpoint is its pipe."""
        import importlib.util
        import ntpath
        spec = importlib.util.spec_from_file_location("javis_wakeup_b11w", os.path.join(os.path.dirname(HOOK), "..", "bin", "javis_wakeup.py"))
        tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(tool)
        calls = []

        class Child:
            pid = 4711

            def __init__(self, argv, **kw):
                calls.append((argv, kw))
        self.assertEqual(tool._detach_nt(["drain", "--max", "5", "--detach-session", "--require-lane"], Child), 0)
        (argv, kw), = calls
        self.assertEqual(argv[:3] + argv[4:], [sys.executable, "-I", "-B", "drain", "--max", "5", "--require-lane"])
        self.assertEqual(os.path.basename(argv[3]), "javis_wakeup.py")
        self.assertEqual((kw["stdin"], kw["close_fds"], kw["creationflags"]), (subprocess.DEVNULL, True, 0x08000000 | 0x00000200))
        home = "C:\\Users\\x"
        for pack, want in [("C:/Users/x/.cys/pack", "\\\\.\\pipe\\cys"), ("c:\\users\\X\\.cys\\pack-dept-dept-5", "\\\\.\\pipe\\cys-dept-dept-5"),
                           ("C:/Users/x/.cys/pack-dept-", None), ("C:/Users/x/other/pack", None), ("D:/.cys/pack", None)]:
            self.assertEqual(tool._lane_pipe(pack, home, ntpath), want, pack)

    def test_a4578_s2b_b12_the_1_s_timeout_case_no_line_the_hook_returns_notice_still_pending(self):
        """b12, the head's words: "the 1 s timeout case (no line) = the hook returns, notice still pending". The lane's bin/
        is a real folder of symlinks to every entry of this pack's bin/ but javis_wakeup.py, which is TOOL_STUB: it sleeps
        5 s and writes nothing, so no "detached" line comes. The notice is queued by the REAL tool (lane.tool). Added time
        = t1 - t0 (t0 = the fastest of three starts of the same seat before any notice was queued). The hook waited (added at least
        B12_ADDED_MIN_S), stopped waiting (added under the limit, measured on this machine in the same run), and the notice's pending file is still there,
        unchanged, after the stub ends (bounded poll of the process table). Teardown (Rig.close) kills the stub."""
        rig = Rig(self)
        lane = rig.lane("b12", tool_stub=True)
        t0 = min(rig.start(lane)[2] for _ in range(3))   # the fastest: noise only adds time, and a slow t0 hides the hook's wait
        rig.enqueue(lane, "b12-task", "b12 notice")
        names = rig.pending(lane)
        if len(names) != 1:
            raise RuntimeError("SETUP: the real enqueue did not leave one pending file: %r" % names)
        pfile = os.path.join(lane.wk, "pending", names[0])
        before = _bytes(pfile)
        turns = _ten_turns()
        _load_line("b12")   # 0.15.6 G3 (R4 m1): the load before the timed step
        _rc1, _out1, t1 = rig.start(lane)
        turns = max(turns, _ten_turns())
        limit = min(B12_ADDED_MAX_S, B12_SPARE_S + 2 * turns)
        print("b12 added %.2f s, ten turns %.2f s, limit %.2f s" % (t1 - t0, turns, limit), file=sys.stderr, flush=True)
        self.assertGreaterEqual(t1 - t0, B12_ADDED_MIN_S, "the hook did not wait: it added under 0.9 s")
        self.assertLess(t1 - t0, limit, "the hook did not stop waiting: it added %.2f s or more" % limit)
        end = time.monotonic() + WAIT_S
        while _drain_pids(lane):
            if time.monotonic() >= end:
                raise RuntimeError("SETUP: the javis_wakeup.py stub did not end within %s s" % WAIT_S)
            time.sleep(POLL_S)
        self.assertEqual(_bytes(pfile), before, "the notice's pending file is gone or changed after the stub ended")


def _ten_turns():
    """b12: the seconds the hook's own wait takes here and now (session-start.sh: ten turns of grep and sleep 0.1)."""
    t = time.monotonic()
    subprocess.run(["sh", "-c", '_i=0; while [ $_i -lt 10 ] && ! grep -qx "detached 0" /dev/null; do sleep 0.1; _i=$((_i + 1)); done'],
                   check=True, timeout=60)
    return time.monotonic() - t


def _load_line(row):
    """CEO load rule (HEAD-RULING-TIMING-UNDER-LOAD-712.md): the 1-min load at a timing row's timing step, on stderr."""
    print("LOAD %s %.2f" % (row, getattr(os, "getloadavg", lambda: (-1.0,))()[0]), file=sys.stderr, flush=True)


class S2bRigRows(unittest.TestCase):
    """Head 712 ruling b3 (way B, narrow; class (i) test-rig change): the rig's _group_kill treats EPERM as "not ours any more" only after
    the group leader was reaped; with a live leader EPERM stays an error."""

    def test_a4578_s2b_rig1_group_kill_eperm_is_not_ours_only_after_the_leader_was_reaped(self):
        real = os.killpg

        def eperm(_pgid, _sig):
            raise PermissionError(1, "Operation not permitted")
        os.killpg = eperm
        try:
            with self.subTest(case="reaped"):   # its pgid may belong to someone else now: nothing more is signalled, no error
                self.assertFalse(_group_kill(999999, reaped=True))
            with self.subTest(case="live"):     # a sandbox that blocks our own child must stay visible
                with self.assertRaises(PermissionError):
                    _group_kill(999999, reaped=False)
        finally:
            os.killpg = real


class S2bR1Rows(unittest.TestCase):
    """codex S2b r1 M0-M3 (HEAD-RULING-S2B-R1-PLAN-712.md; texts s2b-r1-red-texts.tsv)."""

    def _drain(self, rig, lane, *extra, deliver=True):
        """The real tool: drain --target master [--deliver] (+ extra) of the lane's queue, the lane's own endpoint; not waited."""
        env = dict(os.environ, HOME=rig.home, PATH=rig.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=lane.pack, CYS_SOCKET=lane.sock)
        return subprocess.Popen([sys.executable, "-I", "-B", lane.tool, "drain", "--target", "master"] + (["--deliver"] if deliver else []) + list(extra),
                                cwd=rig.home, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def _wait(self, cond, what):
        end = time.monotonic() + WAIT_S
        while not cond():
            if time.monotonic() >= end:
                raise RuntimeError("SETUP: %s within %s s" % (what, WAIT_S))
            time.sleep(POLL_S)

    def _reasons(self, lane):
        return [json.loads(_bytes(os.path.join(lane.wk, "pending", n)).decode("utf-8")).get("reason") for n in self._pend(lane)]

    def _pend(self, lane):
        d = os.path.join(lane.wk, "pending")
        return sorted(n for n in os.listdir(d) if n.endswith(".json") and not n.endswith(".lock")) if os.path.isdir(d) else []

    def test_a4578_s2b_r1_m0_a_notice_changed_during_the_send_stays_pending(self):
        rig = Rig(self)
        lane = rig.lane("a")
        rig.enqueue(lane, "r1-task", "REASON-A")
        rig.marker(lane, "hold", True)
        p = self._drain(rig, lane)
        self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
        q = self._enqueue_bg(rig, lane, "r1-task", "REASON-B")   # r2 F1: B waits for the drain's queue lock (HEAD-RULING-S2B-R1ROW-712.md)
        end = time.monotonic() + 3.0
        while q.poll() is None and time.monotonic() < end:  # wallclock: guard 3 s only gives B time to reach the queue lock; late or not, A's send stays A's alone and B stays pending
            time.sleep(POLL_S)
        rig.marker(lane, "hold", False)
        p.communicate(timeout=WAIT_S)
        _qo, qe = q.communicate(timeout=WAIT_S)
        sends = rig.sends(lane, None)
        self.assertEqual(q.returncode, 0, "M0: B's enqueue failed: %r" % qe)
        self.assertEqual(self._reasons(lane), ["REASON-B"], "M0: the newer notice B was removed with A's send: sends %r" % sends)
        self.assertEqual([("REASON-A" in t, "REASON-B" in t) for t in sends], [(True, False)], "M0: the send was not A's text alone")
        self._drain(rig, lane).communicate(timeout=WAIT_S)
        self.assertEqual([("REASON-B" in t) for t in rig.sends(lane, None)], [False, True], "M0: the next drain did not send B once")

    def test_a4578_s2b_r2_m1_two_drains_of_one_queue_send_once(self):
        rig = Rig(self)
        lane = rig.lane("a")
        rig.enqueue(lane, "r2-task", "REASON-ONE")
        rig.marker(lane, "hold", True)
        p1 = self._drain(rig, lane)
        self._wait(lambda: rig.sends(lane, None), "the first drain's send did not start")
        p2 = self._drain(rig, lane)
        end = time.monotonic() + WAIT_S
        while p2.poll() is None and len(rig.sends(lane, None)) < 2 and time.monotonic() < end:  # wallclock: guard ends on the event (the second drain ends: nothing to claim); the bound only ends a hang
            time.sleep(POLL_S)
        rig.marker(lane, "hold", False)
        o1, e1 = p1.communicate(timeout=WAIT_S)
        o2, e2 = p2.communicate(timeout=WAIT_S)
        self.assertEqual(len(rig.sends(lane, None)), 1, "M1: two drains of one queue sent the same notice: %r" % rig.sends(lane, None))
        self.assertEqual(p2.returncode, 5, "M1: the second drain did not end with rc 5 (nothing for it): %r %r" % (o2, e2))   # r4: drains partition by claims
        self.assertNotIn(b"Traceback", e1 + e2, "M1: a drain died: %r" % (e1 + e2))

    def test_a4578_s2b_r3_m2_a_notice_goes_only_through_its_own_lanes_endpoint(self):
        for case in ("a", "b", "c"):
            with self.subTest(case=case):
                rig = Rig(self)
                lane = rig.lane("a", pack_name="pack-x" if case == "c" else None)
                other = {"a": rig.lane("b").sock, "b": os.path.join(rig.root, "base-sock", "cys.sock"), "c": lane.sock}[case]
                rig.enqueue(lane, "r3-task", "REASON-R3")
                rig.start(lane, socket=other)
                rig.wait_drain(lane)
                self.assertEqual(rig.all_sends(), [], "M2 (%s): pack A's notice went through another endpoint" % case)
                self.assertEqual(self._reasons(lane), ["REASON-R3"], "M2 (%s): the notice is not kept" % case)
                self.assertIn(b"not one lane", _bytes(lane.log), "M2 (%s): no log line" % case)

    def test_a4578_s2b_r4_m3_an_ordinary_drain_keeps_the_preflight_notice(self):
        rig = Rig(self)
        lane = rig.lane("a")
        rig.check(lane, "merge-review")
        self.assertEqual(len(self._pend(lane)), 1, "SETUP: preflight queued no notice")
        rig.marker(lane, "dead", True)
        self._drain(rig, lane).communicate(timeout=WAIT_S)
        self.assertEqual(len(self._pend(lane)), 1, "M3: an ordinary drain removed the preflight notice (master not listed)")
        rig.marker(lane, "dead", False)
        rig.marker(lane, "fail", True)
        for extra in (["--keep-on-fail"], ["--keep-on-fail"], []):
            self._drain(rig, lane, *extra).communicate(timeout=WAIT_S)
        self.assertEqual(len(self._pend(lane)), 1, "M3: the third failed send (an ordinary drain) removed the preflight notice")

    def _enqueue_bg(self, rig, lane, task, reason):
        """The real tool's enqueue in its own process, not waited (r5: after the fix it waits for the drain's queue lock)."""
        env = dict(os.environ, HOME=rig.home, PATH=rig.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=lane.pack)
        return subprocess.Popen([sys.executable, "-I", "-B", lane.tool, "enqueue", "--to", "master", "--task", task, "--reason", reason],
                                cwd=rig.home, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def test_a4578_s2b_r5_m0_a_notice_queued_during_an_unconfirmed_send_is_kept(self):
        for case in ("a", "b"):  # wallclock: guard its 3 s only gives B time to reach the queue lock; a late B is pending all the same
            with self.subTest(case=case):
                rig = Rig(self)
                lane = rig.lane("a")
                rig.enqueue(lane, "r5-task", "REASON-A")
                if case == "b":
                    _write(os.path.join(lane.wk, "unconfirmed"), "a file: parking cannot make its folder\n")
                rig.marker(lane, "nondurable", True)
                rig.marker(lane, "hold", True)
                p = self._drain(rig, lane)
                self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
                q = self._enqueue_bg(rig, lane, "r5-task", "REASON-B")
                end = time.monotonic() + 3.0
                while q.poll() is None and time.monotonic() < end:
                    time.sleep(POLL_S)
                rig.marker(lane, "hold", False)
                p.communicate(timeout=WAIT_S)
                _qo, qe = q.communicate(timeout=WAIT_S)
                self.assertIn("REASON-B", self._reasons(lane), {"a": "M0 (a): B was parked with A's unconfirmed send",
                              "b": "M0 (b): marked A was written over B"}[case] + ": %r %r" % (self._reasons(lane), qe))

    def test_a4578_s2b_r6_m1a_a_paused_drain_of_an_absent_queue_makes_nothing(self):
        rig = Rig(self)
        lane = rig.lane("a")
        _write(os.path.join(lane.pack, "AUTOPILOT_PAUSED"), "")
        p = self._drain(rig, lane)
        o, e = p.communicate(timeout=WAIT_S)
        self.assertFalse(os.path.exists(lane.wk), "M1a: the drain made the absent queue folder (rc %s)" % p.returncode)
        self.assertEqual(p.returncode, 4, "M1a: not the paused answer (EXIT_PAUSED): %r %r" % (o, e))

    def test_a4578_s2b_r7_m1b_a_killed_or_stale_holder_does_not_stop_or_split_the_queue(self):
        with self.subTest(case="a"):
            rig = Rig(self)
            lane = rig.lane("a")
            rig.enqueue(lane, "r7-task", "REASON-R7")
            rig.marker(lane, "hold", True)
            p1 = self._drain(rig, lane)
            self._wait(lambda: rig.sends(lane, None), "the first drain's send did not start")
            p1.kill()
            p1.communicate(timeout=WAIT_S)  # wallclock: guard p1 was just SIGKILLed: its end is certain; 20 s only ends a hang
            rig.marker(lane, "hold", False)
            p2 = self._drain(rig, lane)
            o2, e2 = p2.communicate(timeout=WAIT_S)
            self.assertNotIn(b"drain busy", o2, "M1b (a): a killed holder blocks the queue: %r" % o2)
            self.assertEqual(self._pend(lane), [], "M1b (a): the next drain did not deliver: %r %r" % (o2, e2))
        with self.subTest(case="b"):
            rig = Rig(self)
            lane = rig.lane("a")
            rig.enqueue(lane, "r7b-task", "REASON-R7B")
            stale = os.path.join(lane.wk, "drain.lock")
            os.makedirs(stale)
            t = time.time() - 60
            os.utime(stale, (t, t))
            rig.marker(lane, "hold", True)
            ps = [self._drain(rig, lane), self._drain(rig, lane)]
            end = time.monotonic() + WAIT_S
            while all(p.poll() is None for p in ps) and len(rig.sends(lane, None)) < 2 and time.monotonic() < end:
                time.sleep(POLL_S)
            rig.marker(lane, "hold", False)
            for p in ps:
                p.communicate(timeout=WAIT_S)
            self.assertEqual(len(rig.sends(lane, None)), 1, "M1b (b): two contenders over a stale lock both sent")

    def test_a4578_s2b_r8_m2_a_base_notice_goes_only_through_the_base_default_socket(self):
        for case in ("a", "b", "c"):
            with self.subTest(case=case):
                rig = Rig(self)
                lane = rig.lane("x", pack_name="pack")
                st = os.path.join(rig.home, ".local", "state")
                other = {"a": os.path.join(st, "cys", "cys.sock"), "b": os.path.join(st, "CYS-DEPT-" + rig.lane("y").name, "cys.sock"),
                         "c": os.path.join(rig.root, "base-sock", "cys.sock")}[case]
                rig.enqueue(lane, "r8-task", "REASON-R8")
                rig.start(lane, socket=other)
                rig.wait_drain(lane)
                if case == "a":
                    self.assertEqual((len(rig.all_sends()), self._reasons(lane)), (1, []),
                                     "CONTROL: the base notice did not go through the base default socket")
                    continue
                self.assertEqual(len(rig.all_sends()), 0, "M2 (%s): the base notice went through a socket that is not the base default" % case)
                self.assertEqual(self._reasons(lane), ["REASON-R8"], "M2 (%s): the notice is not kept" % case)
                self.assertIn(b"not one lane", _bytes(lane.log), "M2 (%s): no log line" % case)

    def test_a4578_s2b_r9_m3_a_dry_run_removes_nothing(self):
        rig = Rig(self)
        lane = rig.lane("a")
        rig.check(lane, "merge-review")
        names = self._pend(lane)
        self.assertEqual(len(names), 1, "SETUP: preflight queued no notice")
        before = [_bytes(os.path.join(lane.wk, "pending", n)) for n in names]
        self._drain(rig, lane, deliver=False).communicate(timeout=WAIT_S)
        after = [_bytes(os.path.join(lane.wk, "pending", n)) for n in self._pend(lane)]
        self.assertEqual(after, before, "M3: a dry run removed the retained notice")
        self._drain(rig, lane).communicate(timeout=WAIT_S)
        self.assertEqual((len(rig.sends(lane, None)), self._pend(lane)), (1, []), "M3: the next real drain did not deliver it once")

    def test_a4578_s2b_r10_a_critical_wake_during_a_slow_send_b_crash_in_flight(self):
        with self.subTest(case="a"):
            rig = Rig(self)
            lane = rig.lane("a")
            rig.enqueue(lane, "r10-task", "REASON-A")
            rig.marker(lane, "hold", True)
            p = self._drain(rig, lane)
            self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
            env = dict(os.environ, HOME=rig.home, PATH=rig.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=lane.pack, CYS_NO_AUTOSTART="1")
            _load_line("r10a")   # 0.15.6 G3 (R4 m1): the load before the timed step
            try:   # the completion guard's call shape (javis_completion_guard.py _wakeup: timeout 5 s, rc 0 or 5 = taken)
                r = subprocess.run([sys.executable, lane.tool, "enqueue", "--to", "master", "--task", "guard-alert", "--reason", "CRITICAL-WAKE",
                                    "--severity", "critical"], cwd=rig.home, env=env, capture_output=True, timeout=5)
                taken = r.returncode in (0, 5)
            except subprocess.TimeoutExpired:
                taken = False
            rig.marker(lane, "hold", False)
            p.communicate(timeout=WAIT_S)
            self.assertTrue(taken and "CRITICAL-WAKE" in self._reasons(lane), "M1: the critical wake was lost while a slow send held the drain: "
                            "taken=%r pending=%r" % (taken, self._reasons(lane)))
        with self.subTest(case="b"):   # CONTROL (green at 1511e7de): after a crash in flight the next drain delivers A, nothing stays in flight
            rig = Rig(self)
            lane = rig.lane("a")
            rig.enqueue(lane, "r10b-task", "REASON-R10B")
            rig.marker(lane, "hold", True)
            p1 = self._drain(rig, lane)
            self._wait(lambda: rig.sends(lane, None), "the first drain's send did not start")
            p1.kill()
            p1.communicate(timeout=WAIT_S)  # wallclock: guard p1 was just SIGKILLed: its end is certain; 20 s only ends a hang
            rig.marker(lane, "hold", False)
            self._drain(rig, lane).communicate(timeout=WAIT_S)
            left = sorted(os.listdir(os.path.join(lane.wk, "pending")))
            self.assertEqual((self._pend(lane), [n for n in left if ".inflight" in n], len(rig.sends(lane, None))), ([], [], 2),
                             "CONTROL: after a crash in flight the next drain did not deliver A once and clear the claim: %r" % left)

    def test_a4578_s2b_r11_r12_r5_same_key_retry_in_flight_and_put_back_beside_a_newer_record(self):
        with self.subTest(case="r11"):   # M1: the same idempotency key retried while its record is claimed makes no second wake
            rig = Rig(self)
            lane = rig.lane("a")
            rig.enqueue(lane, "r11-task", "REASON-A", key="K-r11")
            rig.marker(lane, "hold", True)
            p = self._drain(rig, lane)
            self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
            env = dict(os.environ, HOME=rig.home, PATH=rig.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=lane.pack)
            r = subprocess.run([sys.executable, "-I", "-B", lane.tool, "enqueue", "--to", "master", "--task", "r11-task", "--reason", "REASON-A",
                                "--idempotency-key", "K-r11"], cwd=rig.home, env=env, capture_output=True, timeout=WAIT_S)
            rig.marker(lane, "hold", False)
            p.communicate(timeout=WAIT_S)
            self._drain(rig, lane).communicate(timeout=WAIT_S)
            self.assertEqual((r.returncode, len(rig.sends(lane, None)), self._pend(lane)), (0, 1, []),
                             "M1: a same-key retry during the send made a second wake: %r" % r.stdout)
        with self.subTest(case="r12"):   # M2: A put back beside a newer B never replaces C, a task named r12-task.<A's W-id>
            rig = Rig(self)
            lane = rig.lane("a")
            wid = rig.enqueue(lane, "r12-task", "REASON-A")
            rig.marker(lane, "fail", True)
            rig.marker(lane, "hold", True)
            p = self._drain(rig, lane)
            self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
            rig.enqueue(lane, "r12-task", "REASON-B")
            rig.enqueue(lane, "r12-task." + wid, "REASON-C")
            rig.marker(lane, "hold", False)
            p.communicate(timeout=WAIT_S)
            self.assertEqual(sorted(self._reasons(lane)), ["REASON-A", "REASON-B", "REASON-C"],
                             "M2: a put-back replaced an occupied path or lost a record: %r" % self._pend(lane))

    def test_a4578_s2b_r13_r14_r6_only_published_records_are_candidates(self):
        with self.subTest(case="r13"):   # M1 r6: a complete temp file never published (crash before its replace) does not suppress a retry
            rig = Rig(self)
            lane = rig.lane("a")
            os.makedirs(os.path.join(lane.wk, "pending"), exist_ok=True)
            _write(os.path.join(lane.wk, "pending", "master__r13-task.json.tmp.999.abcd1234"), json.dumps({
                "id": "W-tmp0000001", "target": "master", "task_key": "r13-task", "reason": "TMP", "idempotency_keys": ["K-r13"]}))
            wid = rig.enqueue(lane, "r13-task", "REASON-R13", key="K-r13")
            self.assertEqual((wid != "W-tmp0000001", self._reasons(lane)), (True, ["REASON-R13"]),
                             "M1 r6: an unpublished temp file suppressed the retry: %r" % wid)
        with self.subTest(case="r14"):   # M2 r6: a P5 lock directory left after the upgrade does not break an enqueue
            rig = Rig(self)
            lane = rig.lane("a")
            for n in ("master__r14-task.json.lock", "master__r14-task.json.lock.stale.1765000000"):
                os.makedirs(os.path.join(lane.wk, "pending", n))
            env = dict(os.environ, HOME=rig.home, PATH=rig.path(), CYS_PACK_DIR=lane.pack, JAVIS_ROOT=lane.pack)
            r = subprocess.run([sys.executable, "-I", "-B", lane.tool, "enqueue", "--to", "master", "--task", "r14-task", "--reason", "REASON-R14",
                                "--idempotency-key", "K-r14"], cwd=rig.home, env=env, capture_output=True, timeout=WAIT_S)
            self.assertEqual((r.returncode, self._reasons(lane)), (0, ["REASON-R14"]),
                             "M2 r6: a leftover P5 lock directory broke the enqueue: %r" % r.stderr[-300:])


    def _gen(self, lane, file_task, wid, sev, queued_at, ns=None, task=None):
        """A queue record written as the tool writes it (fields of enqueue), under a chosen file name: <file_task> may carry the
        put-back form +<W-id>+<n>; queued_ns only when given (records from before G1 have none)."""
        rec = {"id": wid, "target": "master", "task_key": task or file_task, "reason": "REASON-" + wid, "payload": {}, "severity": sev,
               "idempotency_keys": [], "coalesced_count": 0, "queued_at": queued_at, "updated_at": queued_at}
        if ns is not None:
            rec["queued_ns"] = ns
        os.makedirs(os.path.join(lane.wk, "pending"), exist_ok=True)
        _write(os.path.join(lane.wk, "pending", "master__%s.json" % file_task), json.dumps(rec))

    def _order(self, text):
        return re.findall(r"^- \[(W-[0-9a-f]+)\]", text, re.M)

    def test_a4578_s2b_r15_r16_g1_generations_of_one_task_oldest_first_with_created_time(self):
        with self.subTest(case="r15"):   # R4 M3: older warn A (put back beside) and newer critical B of one task: A first, each with its time
            rig = Rig(self)
            lane = rig.lane("a")
            qa, qb = "2026-12-19T10:00:00-0800", "2026-12-19T10:00:05-0800"
            self._gen(lane, "r15-task+W-00000a0015+0", "W-00000a0015", "warn", qa, task="r15-task")
            self._gen(lane, "r15-task", "W-00000b0015", "critical", qb)
            self._gen(lane, "r15-crit", "W-00000c0015", "critical", qb)
            self._gen(lane, "r15-zinfo", "W-0000010015", "info", qa)
            self._drain(rig, lane).communicate(timeout=WAIT_S)
            text = "\n".join(rig.sends(lane))
            lines = {w: next((ln for ln in text.splitlines() if "[%s]" % w in ln), "") for w in ("W-00000a0015", "W-00000b0015")}
            got = (self._order(text), ["queued=" + qa in lines["W-00000a0015"], "queued=" + qb in lines["W-00000b0015"]])
            self.assertEqual(got, (["W-00000c0015", "W-00000a0015", "W-00000b0015", "W-0000010015"], [True, True]),
                             "R4 M3: generations of one task are not oldest first with their created time: %r" % text)
        with self.subTest(case="r16"):   # R4 M3: a same-second tie is ordered by creation (queued_ns), not by file name
            rig = Rig(self)
            lane = rig.lane("a")
            q = "2026-12-19T11:00:00-0800"
            self._gen(lane, "r16-task", "W-00000b0016", "warn", q, ns=1797714000000000001)
            self._gen(lane, "r16-task+W-00000a0016+0", "W-00000a0016", "warn", q, ns=1797714000000000002, task="r16-task")
            self._drain(rig, lane).communicate(timeout=WAIT_S)
            text = "\n".join(rig.sends(lane))
            self.assertEqual(self._order(text), ["W-00000b0016", "W-00000a0016"],
                             "R4 M3: a same-second tie is not ordered by creation (queued_ns): %r" % text)

    def test_a4578_s2b_r17_g2_park_failed_names_the_file_that_really_holds_the_record(self):
        # R4 m2: A's send is accepted durable=false, B of the same task arrives during the send, the park of A fails (the park folder is a
        # file): park_failed must name the path A is really restored to (beside B), with A's W-id - not the canonical path B owns.
        rig = Rig(self)
        lane = rig.lane("a")
        wid = rig.enqueue(lane, "r17-task", "REASON-A")
        _write(os.path.join(lane.wk, "unconfirmed"), "the park folder's name is taken by a file")
        rig.marker(lane, "nondurable", True)
        rig.marker(lane, "hold", True)
        p = self._drain(rig, lane)
        self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
        rig.enqueue(lane, "r17-task", "REASON-B")
        rig.marker(lane, "hold", False)
        p.communicate(timeout=WAIT_S)
        holder = [n for n in self._pend(lane) if json.loads(_bytes(os.path.join(lane.wk, "pending", n)).decode("utf-8")).get("id") == wid]
        rows = [r for r in _records(os.path.join(lane.wk, "queue.jsonl")) if r.get("event") == "park_failed" and r.get("wakeup_id") == wid]
        got = [(os.path.basename(r.get("pending") or ""), r.get("wakeup_id")) for r in rows]
        self.assertEqual((len(holder), got), (1, [(holder[0] if holder else "?", wid)]),
                         "R4 m2: park_failed does not name the file that holds A: %r, files %r" % (got, self._pend(lane)))

    def test_a4578_s2b_r18_g3_a_put_back_never_replaces_a_dangling_link(self):
        # R5 M3: B owns the canonical slot and the first beside-name of A is a dangling link: the put-back of A must not replace or remove
        # any entry (no-replace publish, no link followed); A lands on the next free name.
        rig = Rig(self)
        lane = rig.lane("a")
        wid = rig.enqueue(lane, "r18-task", "REASON-A")
        rig.marker(lane, "fail", True)
        rig.marker(lane, "hold", True)
        p = self._drain(rig, lane)
        self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
        rig.enqueue(lane, "r18-task", "REASON-B")
        link = os.path.join(lane.wk, "pending", "master__r18-task+%s+0.json" % wid)
        os.symlink(os.path.join(rig.home, "no-such-target.json"), link)
        rig.marker(lane, "hold", False)
        p.communicate(timeout=WAIT_S)
        d = os.path.join(lane.wk, "pending")
        regular = [n for n in self._pend(lane) if not os.path.islink(os.path.join(d, n))]
        got = (os.path.islink(link), sorted(json.loads(_bytes(os.path.join(d, n)).decode("utf-8")).get("reason") for n in regular))
        self.assertEqual(got, (True, ["REASON-A", "REASON-B"]), "R5 M3: a put-back replaced an occupied entry (a dangling link): %r" % (got,))

    def test_a4578_s2b_r19_g3_a_put_back_that_fails_leaves_the_claim_and_is_never_logged_as_recovered(self):
        # R5 M3, the approved G3 choice "any other OSError leaves the claim for recovery and is logged": the pending folder turns read-only
        # while A's send is held, so A's put-back fails with EACCES (not "name taken"). The claim stays and put_back_failed names A; a later
        # drain whose recovery also fails logs no claim_recovered; once the folder is writable again ONE recovery puts A back.
        rig = Rig(self)
        lane = rig.lane("a")
        wid = rig.enqueue(lane, "r19-task", "REASON-A")
        d = os.path.join(lane.wk, "pending")
        ledger = os.path.join(lane.wk, "queue.jsonl")
        mine = "master__r19-task.json.inflight-"

        def claims():
            return [n for n in os.listdir(d) if n.startswith(mine)]

        def count(event):
            return len([r for r in _records(ledger) if r.get("event") == event
                        and (r.get("wakeup_id") == wid or (r.get("claim") or "").startswith(mine))])
        rig.marker(lane, "fail", True)
        rig.marker(lane, "hold", True)
        p = self._drain(rig, lane)
        self._wait(lambda: rig.sends(lane, None), "the drain's send did not start")
        os.chmod(d, 0o555)
        try:
            if os.access(d, os.W_OK):
                raise RuntimeError("SETUP: the pending folder is still writable after chmod 555 (run as root?)")
            rig.marker(lane, "hold", False)
            p.communicate(timeout=WAIT_S)
            first = (len(claims()), count("put_back_failed") > 0)
            rig.marker(lane, "fail", False)
            self._drain(rig, lane).communicate(timeout=WAIT_S)
            second = count("claim_recovered")
        finally:
            os.chmod(d, 0o755)
        self._drain(rig, lane).communicate(timeout=WAIT_S)
        got = first + (second, len(claims()), count("claim_recovered"))
        self.assertEqual(got, (1, True, 0, 0, 1), "R5 M3: a put-back that failed did not leave the claim, was not logged as put_back_failed, "
                         "or was logged as recovered: %r" % (got,))

if __name__ == "__main__":
    unittest.main()
