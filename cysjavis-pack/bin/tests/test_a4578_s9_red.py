#!/usr/bin/env python3
"""test_a4578_s9_red - A4578 slice S9 RED tests: the formation job and dead lanes. Written BEFORE any fix. Status: NOT RUN.

Sources (the dept-5 pack's round/ folder, $CYS_PACK_DIR/round/):
  order A4618 tickets-0156/ORDER-A4618-W693-684.md (tests a-f) · brief _evidence/a4578/BRIEF-S9-RED.md ·
  head ruling 4 point 7 (test g) · head ruling 5 HEAD-RULING5-A4578-FINAL-684.md N1 + N2 (034ceebcadd59ce1, binding,
  it changes what a-f assert) · codex verdict 2 Q4 · _evidence/a4578/S9-FORMATION.md sections 1-3.
  The v3/v4/v5 candidates were NOT used as a source of truth.

Script under test: ONLY ../javis_formation.py of this worktree (v0.15.5 = sha16 71ddd92cbd788c18 at writing time). It is either
loaded in memory from there, or copied byte-for-byte into a scratch pack and run as the heartbeat runs it
(`javis_formation.py ensure --socket <lane> --cwd <home> --json`, schedule.rs:413). Line numbers below are v0.15.5.

Kinds: D = red on v0.15.5, green after the S9 fix · N = new behaviour, red until it exists · C = control, green on v0.15.5.

Nothing real is touched: HOME, CYS_STATE_DIR, CYS_PACK_DIR, JAVIS_ROOT and both sockets are scratch paths, no socket is ever
created. Every `cys` call lands on the stand-in below (first on PATH). Modes of the stand-in for a call on the lane socket:
  refuse    - the A5 client: a lane that is not running is refused, exit 69 (the brief; NOT FOUND in the plan), nothing started
  autostart - the v0.15.5 client: without CYS_NO_AUTOSTART=1 it "starts" the lane (cys.rs:3633, 5168, 5649-5657), then answers
  real      - opt-in, test b3 only: lane calls go to the binary named by S9_REAL_CYS (a 0.15.6 build)
The base daemon (gate-check, feed push) always answers. javis_boot_node.py, javis_event.py and javis_cli_probe.py are
stand-ins in the scratch pack: the node records its call and env and makes the real script's first call (`cys status --json`
on the lane, javis_boot_node.py:226); it starts nothing. Ticks run under a fake clock offset (time.time + N s).

Seams the in-memory tests stub (the same ones tests/test_formation.py:_ensure_harness and _onboard_harness stub):
gate_check, _installed_clis, _live_roles (set = valid roster, None = down or unknown), _resource_ok, _boot_node,
_ensure_master_seat, _emit_evt, _onboard_status, _queue_push, _onboard_registered. `_feed` is NOT stubbed in memory: it runs
and lands on the stand-in, so a fix that starts reading the send's exit code (N2) sees a real one.

Proposals the fix must match (one place each, change them here if the fix chooses otherwise):
  - roster identity: the stand-in's `status --json` carries `socket_path` and `incarnation` (top level and under `daemon`), and
    `identify` answers like system.identify (socket_path, incarnation; handlers.rs:6786-6806). See N1-3.
  - the visible expiry notice (N2-5a) names the proposal (id or team name) and says "만료" or "expired".

Run (nothing else is needed; about 1-2 minutes; rc 1 on any failure):
  python3 -I -B cysjavis-pack/bin/tests/test_a4578_s9_red.py -v    (from the worktree root)
Options: S9_KEEP=1 keeps every scratch rig and prints its path. S9_REAL_CYS=<a 0.15.6 cys> enables b3; pointed at a v0.15.5
binary it WOULD start a real cysd in the scratch HOME, so only a build with A5 rule 2 in it.
Expected on v0.15.5: the 19 runnable D tests fail, the 2 C tests pass, b3 and g are skipped.
CI: like every pack test, this file goes into the release test list when it lands (head ruling on CI registration).
"""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
SCRIPT = os.path.join(BIN, "javis_formation.py")
R = ("master", "cso", "worker", "reviewer-gemini", "reviewer-codex")
ALL_CLI = {"claude", "agy", "codex"}
A5_REFUSE_RC = 69
REAL_CYS = os.environ.get("S9_REAL_CYS", "")
_SEQ = [0]


def _load(path=SCRIPT, stem="jf_s9"):
    _SEQ[0] += 1
    spec = importlib.util.spec_from_file_location("%s_%d" % (stem, _SEQ[0]), path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _sha16(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()[:16]


M = _load()                       # constants only (HELD_FEED_TITLE, _sanitize_key, AWAKEN_ORDER, ONBOARD_TTL_S)
HELD = M.HELD_FEED_TITLE
SCRIPT_SHA16 = _sha16(SCRIPT)


def setUpModule():
    sys.stderr.write("[s9] script under test: %s sha16 %s\n" % (SCRIPT, SCRIPT_SHA16))


def _kind(state):
    return (state or "").split(":", 1)[0]


SHIM = r'''#!@PY@ -I
# Stand-in `cys` for test_a4578_s9_red.py. It never opens a socket. It starts no process, except the real `cys` named in
# cfg "real" in mode "real" (opt-in test b3). Config: $RIG/cfg.json. Log: $RIG/calls.jsonl, one JSON row per call.
import json, os, signal, subprocess, sys
D = os.environ["RIG"]
CFG = os.path.join(D, "cfg.json")
ROLES = ["master", "cso", "worker", "reviewer-gemini", "reviewer-codex"]
with open(CFG, encoding="utf-8") as f:
    cfg = json.load(f)
a = sys.argv[1:]


def val(flag):
    i = a.index(flag) if flag in a else -1
    return a[i + 1] if 0 <= i < len(a) - 1 else ""


cmd, skip = "", False
for x in a:
    if skip:
        skip = False
        continue
    if x == "--socket":
        skip = True
        continue
    if not x.startswith("-"):
        cmd = x
        break
sock = val("--socket") or os.environ.get("CYS_SOCKET", "")
lane = sock == cfg["lane"]
flag = os.environ.get("CYS_NO_AUTOSTART") == "1"
ent = {"cmd": cmd, "argv": [x[:80] for x in a[:8]], "lane": lane, "flag": flag,
       "via": os.environ.get("S9_VIA", "formation")}


def save():
    tmp = "%s.%d.tmp" % (CFG, os.getpid())
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(cfg, f)
    os.replace(tmp, CFG)


def log():
    with open(os.path.join(D, "calls.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps(ent, ensure_ascii=False) + "\n")


def done(rc, out=""):
    ent["rc"] = rc
    log()
    if out:
        sys.stdout.write(out)
        sys.stdout.flush()
    sys.exit(rc)


def ident(s):
    return {"socket_path": s, "incarnation": "inc-base" if s == cfg["base"] else "inc-lane",
            "daemon_pid": 4242, "version": "stand-in", "started_at": 1.0}


def status(s, roles):
    d = ident(s)
    return json.dumps({"socket_path": s, "incarnation": d["incarnation"], "daemon": d, "paused": False,
                       "surfaces": [{"surface_id": i + 1, "role": r, "exited": False, "agent": "claude",
                                     "agent_alive": True, "seat": "occupied"} for i, r in enumerate(roles)]}) + "\n"


def answer_as(s, roles):
    if cmd == "status":
        done(0, status(s, roles))
    if cmd == "list":
        done(0, "".join("surface:%d\trole=%s\tpid=%d\texited=false\tstand-in\t/\n" % (i + 1, r, 900 + i)
                        for i, r in enumerate(roles)))
    if cmd == "identify":
        done(0, json.dumps(ident(s)) + "\n")
    if cmd == "new-surface":
        done(0, "surface:99\n")
    done(0)


if not lane:                                   # the base daemon: always up
    if cmd == "gate-check":
        done(int(cfg.get("gate_rc", 0)))
    if cmd == "feed":
        ent["kind"], ent["title"], ent["body"] = val("--kind"), val("--title"), val("--body")[:400]
        if cfg.get("crash_on_feed") and ent["title"] != cfg.get("held_title"):
            cfg["crash_on_feed"] = False
            save()
            try:
                with open(os.path.join(D, "tick.pid"), encoding="utf-8") as f:
                    pid = int(f.read().strip() or 0)
            except (OSError, ValueError):
                pid = 0
            if pid and pid == os.getppid():    # only the tick this test started, never anything else
                ent["rc"] = "killed-parent"
                log()
                os.kill(pid, signal.SIGKILL)
                sys.exit(1)
            ent["crash_skipped"] = "parent %s is not the tick %s" % (os.getppid(), pid)
            done(1)
        done(int(cfg.get("feed_rc", 0)))
    answer_as(cfg["base"], ROLES)
if cfg.get("mode") == "real":
    r = subprocess.run([cfg["real"]] + a, capture_output=True, text=True, timeout=60)
    sys.stderr.write(r.stderr or "")
    ent["real"] = True
    done(r.returncode, r.stdout or "")
if cfg.get("misroute"):                        # a client that answered a lane call from the base daemon
    ent["answered_by"] = "base"
    answer_as(cfg["base"], ROLES)
if not cfg.get("up"):
    if cfg.get("mode") == "autostart" and not flag:
        cfg["up"] = True                       # the v0.15.5 client: it spawns the lane daemon, then answers
        save()
        ent["autostart"] = True
    else:
        sys.stderr.write("error: the lane daemon is not running and this client does not start one (stand-in)\n")
        done(@RC@ if cfg.get("mode") == "refuse" else 1)
body = cfg.get("body", "ok")
if cmd == "status" and body == "empty":
    done(0, "")
if cmd == "status" and body == "broken":
    done(0, '{"surfaces": [{"role": "mas')
if cmd == "list" and not cfg.get("list_ok", True):
    sys.stderr.write("error: timed out (stand-in)\n")
    done(1)
answer_as(cfg["lane"], cfg.get("roster") or [])
'''

FAKE_NODE = r'''# Stand-in javis_boot_node.py for test_a4578_s9_red.py: it records the call and its environment, makes the same first
# call the real script makes (`cys status --json` on the lane, javis_boot_node.py:226) and starts nothing.
import json, os, subprocess, sys
D = os.environ.get("RIG", "")
a = sys.argv[1:]
role = a[a.index("--role") + 1] if "--role" in a and a.index("--role") + 1 < len(a) else ""
r = subprocess.run(["cys", "status", "--json"], capture_output=True, text=True, timeout=60,
                   env=dict(os.environ, S9_VIA="node"))
with open(os.path.join(D, "cfg.json"), encoding="utf-8") as f:
    cfg = json.load(f)
rc = 0 if (r.returncode == 0 and not cfg.get("misroute") and role in (cfg.get("roster") or [])) else 1
with open(os.path.join(D, "node.jsonl"), "a", encoding="utf-8") as f:
    f.write(json.dumps({"role": role, "flag": os.environ.get("CYS_NO_AUTOSTART") == "1",
                        "sock": os.environ.get("CYS_SOCKET", ""), "status_rc": r.returncode, "rc": rc}) + "\n")
print(json.dumps({"ok": rc == 0, "role": role, "stand_in": True}))
sys.exit(rc)
'''

FAKE_EVENT = r'''# Stand-in javis_event.py for test_a4578_s9_red.py: records `emit <type>`, spools nothing.
import json, os, sys
D = os.environ.get("RIG", "")
if D:
    with open(os.path.join(D, "evt.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps({"argv": sys.argv[1:3]}) + "\n")
'''

PROBE = "def probe_cli(c):\n    return True\n"

# Fake clock for a tick: time.time() + offset, set before the script is imported; records the tick's pid (for N2-3).
CLOCK = ("import os, runpy, sys, time\n"
         "_off = float(sys.argv[1]); _real = time.time\n"
         "time.time = lambda: _real() + _off\n"
         "with open(os.path.join(os.environ['RIG'], 'tick.pid'), 'w') as _f: _f.write(str(os.getpid()))\n"
         "_s = sys.argv[2]; sys.argv = [_s] + sys.argv[3:]\n"
         "runpy.run_path(_s, run_name='__main__')\n")


def _write(path, text, mode=0o644):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write(text)


def _write_json(path, obj):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(obj, f)
    os.replace(tmp, path)


def _read_rows(path):
    try:
        with open(path, encoding="utf-8") as f:
            return [json.loads(x) for x in f if x.strip()]
    except OSError:
        return []


def _tempdir(tc):
    if os.environ.get("S9_KEEP"):
        d = tempfile.mkdtemp(prefix="s9red-")
        sys.stderr.write("[s9] kept rig: %s\n" % d)
        return d
    td = tempfile.TemporaryDirectory(prefix="s9red-")
    tc.addCleanup(td.cleanup)
    return td.name


def _scratch(tc):
    d = _tempdir(tc)
    for sub in ("bin", "home", "state", "root", os.path.join("pack", "bin")):
        os.makedirs(os.path.join(d, sub))
    shim = SHIM.replace("@PY@", sys.executable).replace("@RC@", str(A5_REFUSE_RC))
    _write(os.path.join(d, "bin", "cys"), shim, 0o755)          # executable at creation, no chmod
    return d


def _cfg(d, mode="refuse", real=""):
    return {"mode": mode, "real": real, "lane": os.path.join(d, "cys-dept-s9", "cys.sock"),
            "base": os.path.join(d, "base.sock"), "up": False, "roster": [], "body": "ok", "list_ok": True,
            "misroute": False, "gate_rc": 0, "feed_rc": 0, "crash_on_feed": False, "held_title": HELD}


@contextlib.contextmanager
def quiet():
    err = io.StringIO()
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
        yield err


class Tick(object):
    def __init__(self, rc, state, err, calls, nodes, evts):
        self.rc, self.state, self.err, self.calls, self.nodes, self.evts = rc, state, err, calls, nodes, evts

    def cmds(self, name, lane=None):
        return [c for c in self.calls if c.get("cmd") == name and (lane is None or c.get("lane") == lane)]

    def notices(self, ok_only=True):
        """formation state notices (feed kinds), HELD feeds excluded; ok_only = the send returned 0."""
        return [c.get("kind") for c in self.cmds("feed")
                if c.get("title") != HELD and (not ok_only or c.get("rc") == 0)]

    def all_feeds(self):
        return ["%s|%s" % (c.get("kind"), c.get("title")) for c in self.cmds("feed")]

    def node_roles(self):
        return [n.get("role") for n in self.nodes]

    def __repr__(self):
        return "<tick rc=%s state=%s cmds=%s nodes=%s feeds=%s evts=%d err=%r>" % (
            self.rc, self.state, sorted({c.get("cmd") for c in self.calls}), self.node_roles(), self.all_feeds(),
            len(self.evts), self.err[-200:])


class Rig(object):
    """Subprocess rig: a byte copy of the worktree script in a scratch pack; each tick is the heartbeat's own command."""

    def __init__(self, tc, mode="refuse", real=""):
        d = self.d = _scratch(tc)
        self.home, self.root, self.pack = (os.path.join(d, x) for x in ("home", "root", "pack"))
        pb = os.path.join(self.pack, "bin")
        self.script = os.path.join(pb, "javis_formation.py")
        shutil.copyfile(SCRIPT, self.script)
        tc.assertEqual(_sha16(self.script), SCRIPT_SHA16, "the scratch copy differs from the worktree script")
        _write(os.path.join(pb, "javis_cli_probe.py"), PROBE)
        _write(os.path.join(pb, "javis_boot_node.py"), FAKE_NODE)
        _write(os.path.join(pb, "javis_event.py"), FAKE_EVENT)
        cfg = _cfg(d, mode, real)
        self.lane, self.base = cfg["lane"], cfg["base"]
        _write_json(os.path.join(d, "cfg.json"), cfg)

    def cfg(self):
        with open(os.path.join(self.d, "cfg.json"), encoding="utf-8") as f:
            return json.load(f)

    def set(self, **kw):
        cfg = self.cfg()
        cfg.update(kw)
        _write_json(os.path.join(self.d, "cfg.json"), cfg)

    def env(self):
        return {"HOME": self.home, "PATH": os.path.join(self.d, "bin") + os.pathsep + "/usr/bin:/bin", "RIG": self.d,
                "CYS_PACK_DIR": self.pack, "CYS_STATE_DIR": os.path.join(self.d, "state"), "CYS_SOCKET": self.base,
                "JAVIS_ROOT": self.root, "LANG": "en_US.UTF-8", "LC_ALL": "en_US.UTF-8", "CYS_ONBOARD_WATCH_S": "0"}

    def _rows(self, name):
        return _read_rows(os.path.join(self.d, name + ".jsonl"))

    def tick(self, at):
        n = [len(self._rows(x)) for x in ("calls", "node", "evt")]
        argv = [sys.executable, "-I", "-B", "-c", CLOCK, repr(float(at)), self.script,
                "ensure", "--socket", self.lane, "--cwd", self.home, "--json"]
        p = subprocess.run(argv, env=self.env(), cwd=self.root, capture_output=True, text=True,
                           encoding="utf-8", errors="replace", timeout=600)
        state = None
        for line in reversed((p.stdout or "").splitlines()):
            try:
                o = json.loads(line)
            except ValueError:
                continue
            if isinstance(o, dict) and "state" in o:
                state = o["state"]
                break
        return Tick(p.returncode, state, p.stderr or "", self._rows("calls")[n[0]:],
                    self._rows("node")[n[1]:], self._rows("evt")[n[2]:])

    def state_obj(self):
        p = os.path.join(self.d, "state", "formation", M._sanitize_key(self.lane) + ".json")
        try:
            with open(p, encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def ledger(self):
        o = self.state_obj()
        return o.get("attempts") or {}, o.get("held") or []


class FakeClock(object):
    def __init__(self, now):
        self.now = float(now)

    def time(self):
        return self.now

    def monotonic(self):
        return self.now

    def sleep(self, s):
        self.now += max(0.0, float(s))

    def __getattr__(self, name):
        return getattr(time, name)


def _status_obj(roles):
    return {"surfaces": [{"surface_id": i + 1, "role": r, "exited": False, "agent": "claude", "agent_alive": True,
                          "seat": "occupied"} for i, r in enumerate(sorted(roles))]}


def _spec(pid, display):
    import base64
    return base64.urlsafe_b64encode(json.dumps({"v": 1, "id": pid, "display": display, "purpose": "s9"},
                                               ensure_ascii=False).encode("utf-8")).decode("ascii")


class Mem(object):
    """In-memory rig: a fresh module instance of the worktree script, scratch env, the stand-in `cys` first on PATH."""

    def __init__(self, tc, clock=None):
        d = self.d = _scratch(tc)
        cfg = _cfg(d)
        self.lane, self.base, self.home = cfg["lane"], cfg["base"], os.path.join(d, "home")
        _write_json(os.path.join(d, "cfg.json"), cfg)
        os.environ.update({"CYS_STATE_DIR": os.path.join(d, "state"), "HOME": self.home, "RIG": d,
                           "PATH": os.path.join(d, "bin") + os.pathsep + os.environ.get("PATH", "/usr/bin:/bin"),
                           "CYS_SOCKET": self.base, "JAVIS_ROOT": os.path.join(d, "root"),
                           "CYS_PACK_DIR": os.path.join(d, "pack"), "CYS_ONBOARD_WATCH_S": "0"})
        for k in ("CYS_NO_AUTOSTART", "CYS_FORMATION_EXTERNAL_ROLES", "CYS_FORMATION_IGNORE_GATE",
                  "CYS_ONBOARD_WATCH_POLL_S", "CYS_DEPTS_JSON"):
            os.environ.pop(k, None)
        m = self.m = _load()
        m.PACK_DIR = os.path.join(d, "pack")
        if clock is not None:
            m.time = clock
        self.pushes = []
        m.gate_check = lambda: True
        m._installed_clis = lambda: set(ALL_CLI)
        m._resource_ok = lambda socket=None: True
        m._emit_evt = lambda evt, fields: None
        m._queue_push = lambda socket, text: (self.pushes.append((socket, text)) or True)
        m._onboard_registered = lambda rec: True

    def feed_calls(self):
        return [c for c in _read_rows(os.path.join(self.d, "calls.jsonl")) if c.get("cmd") == "feed"]

    def notice_kinds(self):
        return [c.get("kind") for c in self.feed_calls() if c.get("title") != HELD and c.get("rc") == 0]

    def rec(self):
        return self.m._onboard_read(self.m._onboard_path(self.lane)) or {}

    def heartbeat(self):
        with quiet():
            return self.m._cmd_ensure(["--socket", self.lane, "--cwd", self.home, "--json"])


class _Base(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self._env = dict(os.environ)
        self._problems = []

    def tearDown(self):
        os.environ.clear()
        os.environ.update(self._env)

    def want(self, ok, msg):
        if not ok:
            self._problems.append(msg)

    def verdict(self):
        if self._problems:
            self.fail("\n- " + "\n- ".join(self._problems))


# ───────────────────────────── order A4618 a, b, c, f (subprocess ticks) ─────────────────────────────
class S9OrderTicks(_Base):

    def _down_then_back(self, dead):
        """Valid roster without worker; worker's start fails at t0 (count 1) and is in cooldown at t0+5 s (held).
        Then 3 ticks spaced 600 s (more than the 30/60 s cooldown) with the lane in `dead`, then the same roster back."""
        rig = Rig(self)
        back_roster = [r for r in R if r != "worker"]
        rig.set(up=True, roster=back_roster)
        rig.tick(0)
        rig.tick(5)
        before = rig.ledger()
        self.assertEqual((sorted(before[0]), before[1]), (["worker"], ["worker=cooldown"]),
                         "rig setup: expected one worker attempt and a cooldown hold before the dead ticks")
        rig.set(**dead)
        dead_ticks = [rig.tick(at) for at in (600, 1200, 1800)]
        after = rig.ledger()
        rig.set(up=True, body="ok", list_ok=True, roster=back_roster)
        back = rig.tick(2400)
        self.want(after == before, "attempts/held changed while the roster could not be had: before=%r after=%r"
                  % (before, after))
        self.want("worker" in back.node_roles(),
                  "the first tick with a valid roster did not launch the missing worker: %r" % (back,))
        self.want(not [t for t in dead_ticks if t.nodes or t.cmds("new-surface", lane=True)],
                  "seats were launched while the roster could not be had: %r" % (dead_ticks,))
        self.verdict()

    def test_a1_dead_lane_3_spaced_ticks_then_back(self):
        """S9-a1 (D). Order a + ruling 5 N1: down = wait, attempts and held kept; the next valid roster launches at once.
        Red on v0.15.5: 1640 live_now None -> 1642 carry resets nothing -> 1692-1699 charges every role each tick ->
        third tick worker count 3 = exhausted (709, 751, 748); back tick 748 'exhausted' -> 1694-1698 skips worker."""
        self._down_then_back({"up": False})

    def test_a2_unknown_roster_3_spaced_ticks_then_back(self):
        """S9-a2 (D). As a1 with the lane answering but its roster unknown (rc 0 empty `status --json` body, `list` failing).
        Red on v0.15.5: 474-475 + 435 turn the empty body into set() -> 1692-1699 charge and 1700-1705 launch all five
        each tick; worker exhausted by the back tick (748)."""
        self._down_then_back({"up": True, "body": "empty", "list_ok": False})

    def _stays_down(self, rig):
        t = rig.tick(0)
        started = [c for c in t.calls if c.get("autostart")]
        self.want(not rig.cfg()["up"] and not started,
                  "the tick started the lane: %r" % ([c.get("argv")[:2] for c in started],))
        self.want(not t.cmds("new-surface", lane=True), "new-surface on the dead lane: %r" % (t.cmds("new-surface"),))
        self.want(not t.nodes, "boot_node ran for %r" % (t.node_roles(),))
        self.want(not rig.ledger()[0], "attempts counted: %r" % (rig.ledger()[0],))
        self.verdict()

    def test_b1_dead_lane_stays_down_with_todays_autostarting_client(self):
        """S9-b1 (D). One tick on a dead lane with the v0.15.5 client (starts a daemon unless CYS_NO_AUTOSTART=1).
        Red on v0.15.5: 468-473 `cys status --json` with CYS_SOCKET=<lane> and no CYS_NO_AUTOSTART starts the lane, then
        808-816 new-surface, 1700-1705 boot_node, 1699 attempts. Green needs the belt (ruling 4 point 7, ruling 5 N1)."""
        self._stays_down(Rig(self, mode="autostart"))

    def test_b2_dead_lane_stays_down_with_the_refusing_a5_client(self):
        """S9-b2 (D). One tick on a dead lane with the A5 client (refuses, exit 69). The lane stays down by itself;
        the test is that formation launches nothing and counts nothing.
        Red on v0.15.5: 1692-1699 one attempt per role, 808-816 new-surface on the lane, 1700-1705 boot_node x5."""
        self._stays_down(Rig(self, mode="refuse"))

    @unittest.skipUnless(REAL_CYS and os.path.isfile(REAL_CYS) and os.access(REAL_CYS, os.X_OK),
                         "opt-in: S9_REAL_CYS=<a 0.15.6 cys with A5 rule 2>; a v0.15.5 binary would start a real cysd")
    def test_b3_dead_lane_stays_down_with_the_real_new_cys(self):
        """S9-b3 (D, opt-in). As b2 with every lane call passed to the real 0.15.6 binary (scratch HOME, lane socket path
        in the scratch dir, never created). Asserts each lane call is refused with the fixed code and no socket appears."""
        rig = Rig(self, mode="real", real=os.path.abspath(REAL_CYS))
        t = rig.tick(0)
        lane_calls = [c for c in t.calls if c.get("lane")]
        self.want(lane_calls, "the tick made no lane call, so nothing was tested")
        self.want(all(c.get("rc") == A5_REFUSE_RC for c in lane_calls),
                  "lane calls not refused with %d: %r" % (A5_REFUSE_RC, [(c.get("cmd"), c.get("rc")) for c in lane_calls]))
        self.want(not os.path.exists(rig.lane) and not os.path.exists(os.path.dirname(rig.lane)),
                  "a lane socket or its folder appeared: %s" % rig.lane)
        self.want(not t.cmds("new-surface", lane=True) and not t.nodes, "seats launched: %r" % (t,))
        self.want(not rig.ledger()[0], "attempts counted: %r" % (rig.ledger()[0],))
        self.verdict()

    def _partial_dead_partial(self, n_dead):
        rig = Rig(self)
        roster = [r for r in R if r != "worker"]
        rig.set(up=True, roster=roster)
        first = rig.tick(0)
        self.assertEqual(first.notices(), ["formation-partial"], "rig setup: the first partial was not announced")
        rig.set(up=False)
        dead = [rig.tick(600 * (i + 1)) for i in range(n_dead)]
        rig.set(up=True, roster=roster)
        back = rig.tick(600 * (n_dead + 1))
        extra = rig.tick(600 * (n_dead + 2))
        noise = [(i + 1, t.all_feeds(), len(t.evts)) for i, t in enumerate(dead) if t.all_feeds() or t.evts]
        self.want(not noise, "notices while the lane was down (tick, feeds, evts): %r" % (noise,))
        self.want(back.notices() == ["formation-partial"],
                  "the lane is back and still incomplete: expected the partial told exactly once, got %r" % (back,))
        self.want(extra.notices() == [], "the partial was told again on the next tick: %r" % (extra,))
        self.verdict()

    def test_c_partial_then_3_dead_ticks_then_partial_told_once(self):
        """S9-c (D). Order c as changed by ruling 5 N2: incomplete -> lane down for 3 spaced ticks -> incomplete again.
        Nothing is told while down; the real partial after it is told exactly once (a lane-down tick sets announced "").
        Red on v0.15.5: dead tick 3 makes worker 'exhausted' (748) -> 1695 held -> 1726-1730 HELD feed while the lane is
        down; dead ticks write partial:booting (1708-1711, 1716), so the back tick's partial is suppressed at 1584."""
        self._partial_dead_partial(3)

    def _pause(self, resume_roster):
        rig = Rig(self)
        rig.set(up=True, roster=list(R))
        first = rig.tick(0)
        self.assertEqual(first.notices(), ["formation-complete"], "rig setup: complete was not announced")
        rig.set(gate_rc=4)
        paused = rig.tick(600)
        rig.set(gate_rc=0, roster=resume_roster)
        resumed = rig.tick(1200)
        self.want(paused.notices(False) == [], "the paused tick sent a notice: %r" % (paused,))
        return resumed

    def test_f1_after_a_pause_the_next_partial_is_sent(self):
        """S9-f1 (D). complete announced -> kill-switch pause (gate-check exit 4) -> a real partial: it is sent.
        Red on v0.15.5: the pause branch 1603-1621 writes partial:paused (1614, 1619-1620) and never publishes; the next
        partial has the same kind as that record and is suppressed at 1584."""
        resumed = self._pause([r for r in R if r != "worker"])
        self.want(resumed.notices() == ["formation-partial"], "the partial after the pause was not sent once: %r"
                  % (resumed,))
        self.verdict()

    def test_f2_after_a_pause_the_same_complete_is_not_sent_twice(self):
        """S9-f2 (D). Companion of f1: complete announced -> pause -> complete again: nothing new is told.
        Red on v0.15.5: partial:paused (1614) -> complete is a kind change at 1584, so complete is published a second time."""
        resumed = self._pause(list(R))
        self.want(resumed.notices() == [], "complete was told twice: %r" % (resumed,))
        self.verdict()


# ───────────────────────────── order A4618 d, e (in memory) ─────────────────────────────
class S9InMemory(_Base):

    def test_d_two_overlapping_runs_in_the_s319_order(self):
        """S9-d (D). Two overlapping ensure() runs in the s319-r3 order, real _singleflight on a scratch state dir:
        complete announced; A takes the lock and sees worker missing; B reads the record before A writes and waits in its
        gate; A publishes partial; B gets the lock and cannot read the roster; C sees the full team.
        Expected published kinds: complete, partial, complete (none lost, none doubled).
        Red on v0.15.5: 1599-1600 B's record is read before the lock (1624); B charges and boots blindly, writes
        partial:booting and 1720 compares it with the pre-lock 'complete' -> partial published twice
        (VERDICT-s319-r3: before = complete, partial, partial, complete)."""
        mr = Mem(self)
        m, S = mr.m, mr.lane
        full, part = set(R), set(R) - {"worker"}
        b_in_gate, a_done = threading.Event(), threading.Event()
        seen = {"interleave": None}
        first_a = [True]

        def who():
            return threading.current_thread().name

        def live(socket=None, require_live_agent=True):
            if who() == "s9-A":
                if first_a[0]:
                    first_a[0] = False
                    seen["interleave"] = b_in_gate.wait(20)
                return set(part)
            if who() == "s9-B":
                return None
            return set(full)

        def gate():
            if who() == "s9-B":
                b_in_gate.set()
                a_done.wait(20)
            return True

        def boot(role, socket, cwd=None, timeout=200):
            if who() == "s9-B":
                return False, "stand-in: roster unknown, start refused"
            return role in (part if who() == "s9-A" else full), "stand-in"

        m._live_roles, m.gate_check, m._boot_node = live, gate, boot
        m._ensure_master_seat = lambda socket, cwd: boot("master", socket, cwd)
        errors = []

        def run(name):
            try:
                m.ensure(socket=S)
            except BaseException as e:   # noqa: BLE001 - reported below
                errors.append((name, repr(e)))
            finally:
                if name == "s9-A":
                    a_done.set()

        with quiet():
            m.ensure(socket=S)
            ta = threading.Thread(target=run, args=("s9-A",), name="s9-A")
            tb = threading.Thread(target=run, args=("s9-B",), name="s9-B")
            ta.start()
            tb.start()
            ta.join(60)
            tb.join(60)
            m.ensure(socket=S)
        self.assertEqual(errors, [], "ensure raised")
        self.assertTrue(seen["interleave"], "INVALID rig: B never reached its gate check while A held the lock")
        self.assertEqual(mr.notice_kinds(), ["formation-complete", "formation-partial", "formation-complete"])

    def _watch(self, unreadable_tick):
        T = _load(os.path.join(HERE, "test_formation.py"), "tf_s9")
        mr = Mem(self)
        m, S = mr.m, mr.lane
        req = set(T.REQUIRED)
        _pushes, box, _f = T._onboard_harness(m, req, ALL_CLI, True, T._status(req, master_seat="empty"))
        ok = [True]
        m._live_roles = lambda socket=None, require_live_agent=True: (
            m._roster_from_status(box["status"], require_live_agent) if ok[0] else None)
        dept, pid = ("dept-90", "tp-1790300000-wa") if unreadable_tick else ("dept-91", "tp-1790300000-wd")
        self.assertTrue(m.onboard_arm(S, dept, T._spec_b64(pid)), "rig setup: arm failed")
        with quiet():
            m.ensure(socket=S)
            if unreadable_tick:
                ok[0] = False
                m.ensure(socket=S)
                ok[0] = True
            box["status"] = T._status(req - {"worker"})
            m._onboard_watch_limits = lambda: (1.0, 0.05)
            res = m._onboard_watch(S, "complete")
        rec = mr.rec()
        sent = rec.get("sent") or {}
        self.want(not rec.get("done"), "the order was closed while worker is missing (watch=%s)" % res)
        self.want("master:complete" not in sent, "the head got a 'complete' wake-up while worker is missing")
        self.want("ceo:ready" not in sent, "the CEO got the post-complete notice while worker is missing")
        self.verdict()

    def test_e1_seat_dies_during_the_watch_no_false_complete(self):
        """S9-e1 (D). test_watch_and_notice.py section D as a check: armed launch, team complete with the head seat empty;
        during the launch watch the head sits down and worker dies, no heartbeat between. No false 'complete'.
        Red on v0.15.5: 1563 takes the stage from the file ('complete'); 1470-1478 compute the fresh roster but never
        re-derive the stage; 1481-1482 send master:complete, 1505-1507 ceo:ready, 1510-1512 close (watch-before.log:9)."""
        self._watch(False)

    def test_e2_unreadable_tick_then_seat_dies_during_the_watch(self):
        """S9-e2 (D). test_watch_and_notice.py A1 (s319-r2): as e1 with one heartbeat between that cannot read the roster.
        Red on v0.15.5: 1708-1711 that tick writes 'complete' from boot_node exit codes (live = booted), then as e1
        (watch-before.log FAIL A1)."""
        self._watch(True)


# ───────────────────────────── ruling 5 N1: the roster has four states ─────────────────────────────
class S9N1Roster(_Base):

    def _waits(self, rig, t):
        self.want(not t.cmds("new-surface", lane=True), "new-surface on a lane whose roster is unknown: %r" % (t,))
        self.want(not t.nodes, "boot_node ran for %r" % (t.node_roles(),))
        self.want(not rig.ledger()[0], "attempts counted: %r" % (rig.ledger()[0],))
        self.want(not t.all_feeds() and not t.evts, "a notice went out: %r" % (t,))

    def test_n1_1_empty_status_body_is_unknown_so_wait(self):
        """S9-N1-1 (D). The lane answers, `status --json` returns rc 0 with an empty body, `list` fails: roster unknown,
        so wait. Red on v0.15.5: 474-475 json.loads("" or "{}") -> 435 set() = 'confirmed empty' -> 808-816 new-surface,
        1700-1705 boot_node x5, 1699 attempts, 1720 publishes partial."""
        rig = Rig(self)
        rig.set(up=True, roster=list(R), body="empty", list_ok=False)
        self._waits(rig, rig.tick(0))
        self.verdict()

    def test_n1_2_broken_status_body_is_unknown_so_wait(self):
        """S9-N1-2 (D). As N1-1 with a truncated JSON body. Red on v0.15.5: 474-477 the ValueError is swallowed, 479-484
        `list` fails -> None -> 1692-1699 charges every role, 808-816 and 1700-1705 launch on a lane that answers."""
        rig = Rig(self)
        rig.set(up=True, roster=list(R), body="broken", list_ok=False)
        self._waits(rig, rig.tick(0))
        self.verdict()

    def test_n1_3_a_roster_from_another_daemon_is_not_accepted(self):
        """S9-N1-3 (D). The lane is down and the client answers its calls from the base daemon (full roster, base
        identity: socket_path/incarnation of base). Formation must compare identity and never take base's roster.
        Red on v0.15.5: 468-475 accept whatever answered; 1643-1651 write and publish 'complete' for the dead lane."""
        rig = Rig(self)
        rig.set(up=False, misroute=True)
        t = rig.tick(0)
        self.want("formation-complete" not in t.notices(False), "complete published from base's roster: %r" % (t,))
        self.want(_kind(t.state) != "complete" and rig.state_obj().get("kind") != "complete",
                  "the lane was recorded complete: %r / %r" % (t.state, rig.state_obj().get("state")))
        self.want(not t.cmds("new-surface", lane=True) and not t.nodes, "seats launched: %r" % (t,))
        self.want(not rig.ledger()[0], "attempts counted: %r" % (rig.ledger()[0],))
        self.verdict()

    def test_n1_4_every_child_call_carries_no_autostart(self):
        """S9-N1-4 (D). A live lane with master, worker and reviewer-codex missing, so new-surface and boot_node run:
        every `cys` call of the tick (formation's and boot_node's) and boot_node's own env carry CYS_NO_AUTOSTART=1.
        Red on v0.15.5: only 1228 and 1245 set it; 468-473 status/list, 238 gate-check, 810-816 new-surface, 784-788
        boot_node env and 972 feed push do not."""
        rig = Rig(self)
        rig.set(up=True, roster=["cso", "reviewer-gemini"])
        t = rig.tick(0)
        self.assertTrue(t.cmds("new-surface", lane=True) and t.nodes,
                        "rig setup: new-surface/boot_node not reached, so the check proves nothing: %r" % (t,))
        bare = sorted({"%s@%s(%s)" % (c.get("cmd"), "lane" if c.get("lane") else "base", c.get("via"))
                       for c in t.calls if not c.get("flag")})
        self.want(not bare, "cys calls without CYS_NO_AUTOSTART=1: %r" % (bare,))
        self.want(all(n.get("flag") for n in t.nodes),
                  "boot_node env without CYS_NO_AUTOSTART=1 for %r" % ([n.get("role") for n in t.nodes if not n.get("flag")],))
        self.verdict()

    def test_n1_5_control_confirmed_empty_roster_launches_all_in_the_same_tick(self):
        """S9-N1-5 (C). A valid answer from the named lane with no seats (confirmed empty) still fills the team in the
        same tick: new-surface for the head, boot_node for all five. Green on v0.15.5 (808-816, 1700-1705; a4597 check 5).
        Guards against a fix that folds 'confirmed empty' into 'unknown'."""
        rig = Rig(self)
        rig.set(up=True, roster=[])
        t = rig.tick(0)
        self.want(t.cmds("new-surface", lane=True), "no new-surface for the head seat: %r" % (t,))
        self.want(set(R) <= set(t.node_roles()), "boot_node not run for every role: %r" % (t.node_roles(),))
        self.verdict()


# ───────────────────────────── ruling 5 N2: notices ─────────────────────────────
class S9N2Notices(_Base):
    _partial_dead_partial = S9OrderTicks._partial_dead_partial     # the same sequence as c, with one dead tick

    def test_n2_1_partial_then_one_lane_down_tick_then_partial_told_once(self):
        """S9-N2-1 (D). partial announced -> ONE lane-down tick -> real partial: told exactly once, not again after.
        Red on v0.15.5: the dead tick writes partial:booting (1708-1711, 1716); the back partial has the same kind and is
        suppressed at 1584 (codex v2 Q4 N2: A:407 + 1584)."""
        self._partial_dead_partial(1)

    def test_n2_2_a_failed_send_is_not_announced(self):
        """S9-N2-2 (D). The partial notice's send fails (feed push exit 1); the next tick sends it once; the one after
        stays quiet. Red on v0.15.5: _feed 969-973 drops the exit code; the state is written at 1716 anyway, so the next
        tick compares with it and suppresses the notice at 1584: it is never delivered."""
        rig = Rig(self)
        rig.set(up=True, roster=[r for r in R if r != "worker"], feed_rc=1)
        t1 = rig.tick(0)
        self.assertEqual(t1.notices(False), ["formation-partial"], "rig setup: no failing send in tick 1: %r" % (t1,))
        rig.set(feed_rc=0)
        t2, t3 = rig.tick(600), rig.tick(1200)
        self.want(t2.notices() == ["formation-partial"], "the undelivered partial was not sent on the next tick: %r" % (t2,))
        self.want(t3.notices() == [], "sent again on the tick after: %r" % (t3,))
        self.verdict()

    def test_n2_3_crash_between_state_write_and_publish(self):
        """S9-N2-3 (D). The tick is killed (SIGKILL, by the stand-in, at the partial notice's feed push = after the state
        write, before the send). The next tick tells the partial once. Red on v0.15.5: 1716 writes the state, 1720
        publishes; after the crash the record says partial and the next tick suppresses it at 1584."""
        rig = Rig(self)
        rig.set(up=True, roster=[r for r in R if r != "worker"], crash_on_feed=True)
        t1 = rig.tick(0)
        self.assertEqual(t1.rc, -signal.SIGKILL, "INVALID rig: the crash was not produced: %r" % (t1,))
        t2, t3 = rig.tick(600), rig.tick(1200)
        self.want(t2.notices() == ["formation-partial"], "the partial lost in the crash was not told: %r" % (t2,))
        self.want(t3.notices() == [], "told again on the tick after: %r" % (t3,))
        self.verdict()

    def _onboard_mem(self, clock, up):
        mr = Mem(self, clock)
        m = mr.m
        m._live_roles = lambda socket=None, require_live_agent=True: set(R) if up() else None
        m._boot_node = lambda role, socket, cwd=None, timeout=200: (up(), "stand-in")
        m._ensure_master_seat = lambda socket, cwd: (up(), "stand-in")
        m._onboard_status = lambda socket: _status_obj(R) if up() else None
        return mr

    def test_n2_4_onboarding_wait_stays_armed_through_lane_down(self):
        """S9-N2-4 (D). An armed launch (cys-dept allocate tail: --onboard-dept/--onboard-spec-b64, watch 60 s, poll 10 s)
        meets a lane that does not answer; 10 s later (fake clock) it answers with the whole team and the head seated.
        The bounded watch stays armed and tells the real outcome once: one wake-up to the head, one '[편성 완료' to the CEO,
        no '[편성 부분'. Red on v0.15.5: 1708-1711 record partial:booting for a lane that never answered; the watch
        (1523-1529, 1563-1568) sends the PARTIAL stage from that record although the team is complete. (A fix that only
        makes lane-down non-final is also red: 1525 returns False, 2117 skips the watch, nothing is sent.)"""
        clock = FakeClock(time.time())
        up_at = clock.now + 5
        mr = self._onboard_mem(clock, lambda: clock.now >= up_at)
        os.environ["CYS_ONBOARD_WATCH_S"], os.environ["CYS_ONBOARD_WATCH_POLL_S"] = "60", "10"
        with quiet():
            mr.m._cmd_ensure(["--socket", mr.lane, "--cwd", mr.home, "--json", "--onboard-dept", "dept-97",
                              "--onboard-spec-b64", _spec("tp-1790300000-n24", "대기시험부서")])
        ceo = [t for s, t in mr.pushes if s is None]
        lead = [t for s, t in mr.pushes if s == mr.lane]
        self.want(len(ceo) == 1 and ceo[0].startswith("[편성 완료"), "CEO notices: %r" % ([t[:40] for t in ceo],))
        self.want(len(lead) == 1 and mr.m.AWAKEN_ORDER in lead[0], "head wake-ups: %r" % ([t[:40] for t in lead],))
        self.want(not [t for t in ceo if t.startswith("[편성 부분")], "a partial was told for a complete team")
        self.verdict()

    @staticmethod
    def _mentions_expiry(text, *names):
        return any(n in text for n in names) and ("만료" in text or "expired" in text.lower())

    def test_n2_5a_expired_wait_ends_in_one_visible_notice(self):
        """S9-N2-5a (D). Proposal armed; the lane stays down past its 24 h (ONBOARD_TTL_S, 1076), then answers complete.
        The wait ends in exactly ONE visible notice that names the proposal and says 만료/expired (CEO queue or feed),
        no team-outcome notice after it, the order closed. Red on v0.15.5: 1452-1457 close it with done='expired' and a
        stderr line only; ensure exits 0 (2124) and the scheduler drops stderr on 0 (919-922): silence."""
        clock = FakeClock(time.time())
        t0, ttl = clock.now, M.ONBOARD_TTL_S
        mr = self._onboard_mem(clock, lambda: clock.now >= t0 + ttl + 1200)
        pid, disp = "tp-1790300000-n25", "만료시험부서"
        self.assertTrue(mr.m.onboard_arm(mr.lane, "dept-96", _spec(pid, disp)), "rig setup: arm failed")
        for at in (0, 43200, ttl + 600, ttl + 1200, ttl + 1800):
            clock.now = t0 + at
            mr.heartbeat()
        texts = [t for s, t in mr.pushes if s is None] + \
                ["%s %s" % (c.get("title"), c.get("body")) for c in mr.feed_calls()]
        visible = [t for t in texts if self._mentions_expiry(t, pid, disp)]
        outcome = [t for s, t in mr.pushes if s is None and t.startswith("[편성 ") and t not in visible]
        self.want(len(visible) == 1, "visible expiry notices: %r" % ([t[:60] for t in visible],))
        self.want(not outcome, "a team outcome was told after the expiry: %r" % ([t[:40] for t in outcome],))
        self.want(bool(mr.rec().get("done")), "the order is still open: %r" % (mr.rec(),))
        self.verdict()

    def test_n2_5b_control_expiry_never_for_another_proposal(self):
        """S9-N2-5b (C). P1 armed at t0, the same lane re-armed for P2 at t0+20 h, lane down until t0+25 h, then complete.
        No expiry notice at all (P1's record is gone, P2 is 5 h old); P2's outcome is told once; nothing names P1.
        Green on v0.15.5: 1133-1138 a new proposal replaces the record; 1453 counts from that record's armed_epoch."""
        clock = FakeClock(time.time())
        t0 = clock.now
        mr = self._onboard_mem(clock, lambda: clock.now >= t0 + 90000)
        p1, d1, p2, d2 = "tp-1790300000-p1", "첫제안부서", "tp-1790300000-p2", "둘째제안부서"
        self.assertTrue(mr.m.onboard_arm(mr.lane, "dept-95", _spec(p1, d1)), "rig setup: arm P1 failed")
        mr.heartbeat()
        clock.now = t0 + 72000
        self.assertTrue(mr.m.onboard_arm(mr.lane, "dept-95", _spec(p2, d2)), "rig setup: arm P2 failed")
        mr.heartbeat()
        for at in (90000, 90600):
            clock.now = t0 + at
            mr.heartbeat()
        texts = [t for s, t in mr.pushes if s is None] + \
                ["%s %s" % (c.get("title"), c.get("body")) for c in mr.feed_calls()]
        self.want(not [t for t in texts if "만료" in t or "expired" in t.lower()], "an expiry was told")
        p2_done = [t for s, t in mr.pushes if s is None and t.startswith("[편성 완료") and d2 in t]
        self.want(len(p2_done) == 1, "P2 outcome notices: %d" % len(p2_done))
        self.want(not [t for t in texts if d1 in t or p1 in t], "a notice named the replaced proposal P1")
        self.verdict()


# ───────────────────────────── head ruling 4 point 7 (kept by ruling 5 N1) ─────────────────────────────
class S9Pending(_Base):

    @unittest.skip("PENDING (N): the 30-minute notice belongs to the base watcher (Rust, cysd), 'without new Python' "
                   "(ruling 4 point 7, ruling 5 N1). Its Rust test (A5 P3, A5 order C2): cysd "
                   "a4578_red_tests::a4578_s9g_roster_unknown_for_30_min_is_said_once_by_the_base_watcher.")
    def test_g_roster_unknown_30_min_is_reported_once_by_the_base_watcher(self):
        """S9-g (N, pending). A lane whose socket answers but whose roster cannot be read (N1 'unknown') for 30 min is
        reported exactly once by the base watcher: no notice before 30 min, one at or after it, none again while it stays
        unknown, a new one only after a valid roster in between. Formation's own side (wait, no notice, nothing counted)
        is pinned by N1-1, N1-2 and a2. Red on v0.15.5: nothing watches it; formation keeps charging and launching
        (1692-1705), and the only trace is the state file's held key (1716, 1726-1730)."""
        self.fail("pending")


if __name__ == "__main__":
    unittest.main()
