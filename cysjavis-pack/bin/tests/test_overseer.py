#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sealed tests for bin/javis_overseer.py - the overseer twin (S1-SUPERVISOR unit 19a). Standalone: PASS/FAIL rows, exit 1 on
any failure, end token OVERSEER-OK. Every case builds its own lane in a temp dir (analytics.db, seat transcripts, queue files,
a mock cys on PATH); the twin writes under <temp pack>/round/overseer/ and its messages go to a scratch queue file (replay) or
to the mock cys (live round). Nothing here touches a live seat.
Cases (ROUTING-CONTRACT.md classes NOW / DAILY / LEDGER):
  P1  S1 deaf head: one STOPPED episode, start = last activity, first NOW within 40 min, repeats at 30/60/120 min (3), closing;
      T-1 control (29 min) raises nothing; an episode that opened and closed between two ticks is found closed -> DAILY, no NOW;
      a deaf worker goes to the head on the lane socket.
  P2  lane stop S5 and the fold: head deaf + whole lane quiet = ONE episode to the head office; lane quiet with an item waiting
      for a worker = S5 to the head office.
  P3  a receiver that cannot hear: findings for a deaf head go one level up as ONE combined line; nothing is queued to it.
  P4  done-lines: a fabricated sha16 (old file) -> FALSE_REPORT F1; a claimed path that does not exist -> F2 (live round only);
      a true line passes; a file changed after the send is NOT a false report; in a replay F2 is undecidable.
  P5  L1 erased output: each row carries its matched text; stdin redirection (two DEVNULL command rows)
      is not erased output; quoted text and heredoc bodies are not scanned; counted SLOPPY is DAILY, never NOW.
  P6  L5 English and L6 kind label (from the contract's date only); a [FINAL] line is a row for the seat; the [FINAL]-vs-open-
      items check is skipped and said so while unit 14's ledger is absent.
  P7  DAILY: one line per receiver per day at the daily hour, none when the count is zero.
  P8  a quiet department: 0 seat wakes, one twin ledger line per tick; an active one: one proof-of-life per 6 h.
  P9  a round is bounded: hard stop -> a "failed" ledger line, rc 1; every line states its wall time.
  P10 the twin writes only under round/overseer/ (and the given queue file) and calls cys only for status --json and
      send --queued; a replay without --queue-file is refused.
  P11 the seat: rows -> one wake; the seat's grade verb; a seat IDLE grade is escalated unchanged; CLEAN is not; rows not
      graded 2 rounds after the wake -> STOPPED about the overseer seat to the head office; missed twin ticks are counted.
  P12 S2 mid-turn stall; a background job and a closed turn are not a stall.
  P13 I2 / I1: a quiet worker that said it waits is exempt; one with no such words is a row; the CSO is event-driven; an
      assignment with no start is a row, never NOW by code.
  P14 S4 from status (live round only; off in a replay, and said so).
  P15 the thresholds are data: a 20-minute deaf threshold in the data file raises 10 minutes earlier.
  S8  (A4578) a role is graded from the live seat's own session (status: registered_session_id + usage.session_file),
      never from a merge of its sessions: (a) dead + live session of one role, (b) two lanes in one cwd folder, (c) the live
      file under no glob, (d) a self-closed seat, (e) no usable key = UNKNOWN, never STOPPED.
"""
import datetime as dt
import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
PACKROOT = os.path.dirname(BIN)
SCRIPT = os.path.join(BIN, "javis_overseer.py")
THRESH = os.path.join(PACKROOT, "resources", "overseer_thresholds.json")
KST = dt.timezone(dt.timedelta(hours=9))
FAILS = []

# Two made-up command rows of the shape the L1 rule must not count: stdin=DEVNULL erases nothing. The shape is a
# multi-line python3 -c "..." string with escaped quotes, $O expansions and stdin=subprocess.DEVNULL.
DEVNULL_ROW_1 = (
    "O=/home/x/state/seat/run-x; cd /tmp/u/session-0000"
    "/scratchpad && /usr/local/bin/python3 -I -B -c \"\nimport subprocess,sys\ncmd=['codex','exec','--skip-git-repo-check',"
    "'Call the tool example_search once with query \\\"예시 질의 문장입니다. 시험용 문장입니다\\\". Then reply with exactly one "
    "line: OK=<value>. If the tool is not available reply: NONE=<short reason>. Do nothing else.']\np=subprocess.Popen(cmd,"
    "stdout=open('$O/probe.out','w'),stderr=open('$O/probe.err','w'),stdin=subprocess.DEVNULL)\ntry: "
    "rc=p.wait(timeout=240)\nexcept subprocess.TimeoutExpired:\n    p.kill(); rc='timeout(killed own child pid %d)'%p.pid\n"
    "print('codex exec rc=',rc)\n\"; echo \"out_bytes=$(wc -c < $O/probe.out) err_bytes=$(wc -c < "
    "$O/probe.err)\"")
DEVNULL_ROW_2 = (
    "O=/home/x/state/seat/run-y; python3 -I -B -c \"\nimport subprocess\ncmd=['codex','exec',"
    "'Reply with exactly one line: READY']\np=subprocess.Popen(cmd,stdout=open('$O/down.out','w'),"
    "stderr=open('$O/down.err','w'),stdin=subprocess.DEVNULL)\ntry: rc=p.wait(timeout=180)\n"
    "except subprocess.TimeoutExpired:\n    p.kill()\n\"")

def check(name, cond, detail=""):
    if cond:
        print("PASS " + name)
    else:
        FAILS.append(name)
        print("FAIL %s  -- %s" % (name, str(detail)[:400]))


def T(hm, day=22):
    p = [int(x) for x in hm.split(":")]
    return dt.datetime(2026, 11, day, p[0], p[1], p[2] if len(p) > 2 else 0, tzinfo=KST).timestamp()


def iso(t):
    return dt.datetime.fromtimestamp(t, KST).isoformat()


def isoz(t):
    return dt.datetime.fromtimestamp(t, dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def ep(s):
    return dt.datetime.fromisoformat(s).timestamp()


def h16(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()[:16]


MOCK_CYS = """#!/usr/bin/env python3
import json, os, sys
a = sys.argv[1:]
with open(os.environ["MOCK_CYS_LOG"], "a") as fh:
    fh.write(json.dumps(a) + "\\n")
if "status" in a:
    p = os.environ.get("MOCK_CYS_STATUS", "")
    print(open(p).read() if p and os.path.exists(p) else json.dumps({"surfaces": []}))
    sys.exit(0)
if "send" in a:
    print("QUEUED (depth 1)")
    sys.exit(0)
print("mock cys: verb not allowed in this test: %s" % a)
sys.exit(2)
"""


class Lane:
    def __init__(self, tweak=None):
        self.root = tempfile.mkdtemp(prefix="overseer-test-")
        self.state = os.path.join(self.root, "state", "cys-dept-test")
        os.makedirs(self.state)
        self.sock = os.path.join(self.state, "cys.sock")
        self.base_sock = os.path.join(self.root, "state", "cys", "cys.sock")
        os.makedirs(os.path.dirname(self.base_sock))
        self.pack = os.path.join(self.root, "pack")
        os.makedirs(os.path.join(self.pack, "round"))
        self.trdir = os.path.join(self.root, "claude-t", "projects", "-p")
        os.makedirs(self.trdir)
        self.msgs = os.path.join(self.root, "msgs")
        os.makedirs(self.msgs)
        self.db = sqlite3.connect(os.path.join(self.state, "analytics.db"))
        self.db.execute("CREATE TABLE events(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, agent TEXT, event_type TEXT, "
                        "tool_name TEXT, is_skill INTEGER, skill_name TEXT, is_slash INTEGER, is_agent INTEGER, agent_type TEXT, "
                        "agent_id TEXT, exit_code INTEGER, duration_ms INTEGER, ts REAL)")
        self.db.commit()
        for f in ("queue-state.json", "queue-expired.json"):
            with open(os.path.join(self.state, f), "w") as fh:
                json.dump([], fh)
        cfg = json.load(open(THRESH, encoding="utf-8"))
        cfg["transcript_globs"] = [os.path.join(self.root, "claude-*", "projects", "*")]
        if tweak:
            tweak(cfg)
        self.thresh = os.path.join(self.root, "thresholds.json")
        with open(self.thresh, "w") as fh:
            json.dump(cfg, fh)
        self.bin = os.path.join(self.root, "mockbin")
        os.makedirs(self.bin)
        with open(os.path.join(self.bin, "cys"), "w") as fh:
            fh.write(MOCK_CYS)
        os.chmod(os.path.join(self.bin, "cys"), 0o755)
        self.log = os.path.join(self.root, "cys.log")
        open(self.log, "w").close()
        self.status = os.path.join(self.root, "status.json")
        self.qf = os.path.join(self.root, "queue.jsonl")
        self.ov = os.path.join(self.pack, "round", "overseer")
        self.n = 0

    def sid(self, role):
        return "sid-" + role

    def ev(self, role, t, tool="Bash"):
        self.db.execute("INSERT INTO events(session_id, role, agent, event_type, tool_name, ts) VALUES (?,?,?,?,?,?)",
                        (self.sid(role), role, "claude", "POST_TOOL", tool, t))
        self.db.commit()

    def rec(self, role, obj):
        with open(os.path.join(self.trdir, self.sid(role) + ".jsonl"), "a", encoding="utf-8") as fh:
            fh.write(json.dumps(obj, ensure_ascii=False) + "\n")

    def tool_use(self, role, t, cmd, bg=False):
        self.n += 1
        inp = {"command": cmd}
        if bg:
            inp["run_in_background"] = True
        self.rec(role, {"type": "assistant", "timestamp": isoz(t), "message": {"role": "assistant", "content": [
            {"type": "tool_use", "id": "tu%d" % self.n, "name": "Bash", "input": inp}]}})
        self.ev(role, t, "Bash")
        return "tu%d" % self.n

    def bash(self, role, t, cmd, bg=False):
        tid = self.tool_use(role, t, cmd, bg)
        self.rec(role, {"type": "user", "timestamp": isoz(t + 1), "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": tid, "content": "ok"}]}})
        self.ev(role, t + 1, "Bash")

    def active(self, role, t0, t1, step=300, turns=False):
        """a working seat: one tool call every step seconds; turns=True closes the turn after each call (an event-driven seat)"""
        t = t0
        while t <= t1:
            self.bash(role, t, "ls")
            if turns:
                self.end(role, t + 2)
            t += step

    def send(self, role, t, to, body, socket=None, path=None):
        """a seat writes its message file just before the send (mtime = the send time) and queues it"""
        self.n += 1
        p = path or os.path.join(self.msgs, "m%d.txt" % self.n)
        with open(p, "w", encoding="utf-8") as fh:
            fh.write(body)
        os.utime(p, (t - 1, t - 1))
        self.bash(role, t, "cys --socket %s send --queued --to %s --file %s" % (socket or self.sock, to, p))
        return p

    def deliver(self, role, t, body):
        self.rec(role, {"type": "user", "timestamp": isoz(t), "message": {"role": "user", "content": body}})

    def text(self, role, t, s):
        self.rec(role, {"type": "assistant", "timestamp": isoz(t), "message": {"role": "assistant", "content": [
            {"type": "text", "text": s}]}})

    def end(self, role, t):
        self.rec(role, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(t)})

    def env(self, now=None, extra=None):
        e = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "OVERSEER_"))}
        e.update({"CYS_PACK_DIR": self.pack, "CYS_SOCKET": self.sock, "OVERSEER_THRESHOLDS": self.thresh,
                  "PATH": self.bin + os.pathsep + os.environ.get("PATH", ""), "MOCK_CYS_LOG": self.log,
                  "MOCK_CYS_STATUS": self.status, "TZ": "Asia/Seoul"})
        if now is not None:
            e["OVERSEER_NOW"] = iso(now)
        e.update(extra or {})
        return {k: v for k, v in e.items() if v is not None}          # extra={"NAME": None} = the variable is unset

    def run(self, *args, now=None, extra=None):
        p = subprocess.run([sys.executable, "-I", "-B", SCRIPT] + [str(a) for a in args], env=self.env(now, extra),
                           capture_output=True, text=True, timeout=300)
        return p.returncode, p.stdout + p.stderr

    def replay(self, t0, t1, *more):
        return self.run("replay", "--from", iso(t0), "--to", iso(t1), "--queue-file", self.qf, "--no-seat", *more)

    def jl(self, path):
        if not os.path.exists(path):
            return []
        return [json.loads(x) for x in open(path, encoding="utf-8") if x.strip()]

    def queue(self, cls=None):
        return [q for q in self.jl(self.qf) if cls is None or q.get("class") == cls]

    def ledger(self):
        return self.jl(os.path.join(self.ov, "ledger.jsonl"))

    def fin(self, ev=None, **kw):
        out = []
        for f in self.jl(os.path.join(self.ov, "findings.jsonl")):
            if ev and f.get("ev") != ev:
                continue
            if all(f.get(k) == v for k, v in kw.items()):
                out.append(f)
        return out

    def cys_calls(self):
        return [json.loads(x) for x in open(self.log, encoding="utf-8") if x.strip()]

    def sends(self):
        return [c for c in self.cys_calls() if "send" in c]

    def close(self):
        self.db.close()
        shutil.rmtree(self.root, ignore_errors=True)


def to_head(lane, q):
    return q.get("socket") == lane.sock and q.get("to") == "master"


def to_office(lane, q):
    return q.get("socket") == lane.base_sock and q.get("to") == "master"


def deaf_head_lane(lane, delivered_at):
    """master works until 10:00 then hears nothing; worker-2 works all along and sends the head a line at 10:02."""
    lane.active("master", T("09:00"), T("10:00"))
    lane.end("master", T("10:00:30"))
    lane.active("worker-2", T("09:00"), T("14:30"))
    lane.end("worker-2", T("14:30:30"))
    body = "[worker-2 -> head] S1-TEST progress: item 3 is in work, nothing to rule yet."
    lane.send("worker-2", T("10:02"), "master", body)
    if delivered_at:
        lane.deliver("master", delivered_at, body)
        lane.active("master", delivered_at + 60, delivered_at + 1800)
        lane.end("master", delivered_at + 1830)
    return body


# ---------- FIX 1: codex r1 (s1-overseer-check) and gemini r1 saved cases, their inputs copied here ----------
def x_normal(L):
    L.active("master", T("09:00"), T("12:00"), step=300, turns=True)
    L.active("worker", T("09:00"), T("12:00"), step=300, turns=True)


def x_status(L, surfaces):
    with open(L.status, "w") as fh:
        json.dump({"surfaces": surfaces}, fh)


def x_tick(L, when="10:40", extra=None):
    return L.run("round", "--queue-file", L.qf, now=T(when), extra=extra)


def fix1_x1():
    # X1 = codex M1 / gemini m5: write_text opened the predictable <path>.tmp; a link planted at
    # findings/20261122/F0001.md.tmp carried an ordinary live round's write (296 bytes) to a file outside round/overseer/
    L = Lane()
    try:
        x_normal(L)
        x_status(L, [{"role": "worker", "surface_ref": "surface:2", "agent_alive": False, "exited": True}])
        target = os.path.join(L.root, "outside.txt")
        with open(target, "w") as fh:
            fh.write("preserve\n")
        tmp = os.path.join(L.ov, "findings", "20261122", "F0001.md.tmp")
        os.makedirs(os.path.dirname(tmp))
        os.symlink(target, tmp)
        rc, out = x_tick(L, "10:10")
        final = os.path.join(L.ov, "findings", "20261122", "F0001.md")
        check("X1 (codex M1) a planted F0001.md.tmp link leaves the outside file unchanged",
              open(target).read() == "preserve\n", (rc, out[-300:]))
        check("X1 the round completes and F0001.md is a regular file of its own",
              rc == 0 and os.path.isfile(final) and not os.path.islink(final), (rc, out[-300:]))
    finally:
        L.close()


def x_run_limited(L, args, now, limit, head=None):
    """Run the twin with an outside limit; a run still going at the limit is killed (its whole group) and reported. head
    replaces [SCRIPT] (SAFEIO FIX1: a -c child that loads the twin, plants at a call boundary, then runs main(args))."""
    import signal as _sig
    p = subprocess.Popen([sys.executable, "-I", "-B"] + (head or [SCRIPT]) + [str(a) for a in args], env=L.env(now),
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
    t0 = time.monotonic()
    try:
        out, err = p.communicate(timeout=limit)
        timed = False
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, _sig.SIGKILL)
        out, err = p.communicate()
        timed = True
    return p.returncode, timed, time.monotonic() - t0, (out + err).decode("utf-8", "replace")


def fix1_x2():
    # X2 = codex M7: the hard stop cancelled its timer and failed_line built State() again; with ledger.jsonl a FIFO
    # and the hard stop at 1 s, the round was still blocked at 4 s (killed by the runner), no failure line anywhere
    L = Lane(tweak=lambda c: c.__setitem__("round_hard_stop_secs", 1))
    try:
        os.makedirs(L.ov)
        os.mkfifo(os.path.join(L.ov, "ledger.jsonl"))
        rc, timed, secs, out = x_run_limited(L, ["round", "--queue-file", L.qf], T("10:10"), 6)
        check("X2 (codex M7) a FIFO as ledger.jsonl: the round ends by itself (rc 1, not killed at 6 s)",
              not timed and rc == 1, (rc, timed, round(secs, 2), out[-300:]))
        check("X2 ... and leaves a failure line on stderr / stdout naming the unusable state file",
              "FAILED" in out and "ledger.jsonl" in out, out[-300:])
    finally:
        L.close()
    # control: an INPUT that blocks (queue-state.json a FIFO) is cut by the hard stop, and the failure line is written
    L = Lane(tweak=lambda c: c.__setitem__("round_hard_stop_secs", 1))
    try:
        qs = os.path.join(L.state, "queue-state.json")
        os.unlink(qs)
        os.mkfifo(qs)
        rc, timed, secs, out = x_run_limited(L, ["round", "--queue-file", L.qf], T("10:10"), 6)
        fl = [x for x in L.ledger() if x.get("failed")]
        check("X2 control: a blocking input is cut by the 1 s hard stop, rc 1, one failed ledger line",
              not timed and rc == 1 and len(fl) == 1 and "hard stop" in fl[0]["failed"], (rc, timed, round(secs, 2), fl, out[-200:]))
    finally:
        L.close()


def x_idle(L):
    L.active("master", T("09:00"), T("12:00"), step=300, turns=True)
    L.active("worker", T("09:00"), T("09:30"))
    L.text("worker", T("09:31"), "I will inspect another file.")
    L.end("worker", T("09:31:10"))


def fix1_x3():
    # X3 = codex M2 / gemini 3(1): status says the overseer seat is dead (S4, an open STOPPED episode on it), yet the
    # same round queued a WAKE to it - stopped-receiver routing only knew the head
    L = Lane()
    try:
        x_idle(L)
        # S8: the idle worker whose row goes up is a live seat in the status (a seat missing from a status has closed)
        x_status(L, [{"role": "overseer", "surface_ref": "surface:8", "agent_alive": False, "exited": True},
                     s8_own(L, "master", "surface:1"), s8_own(L, "worker", "surface:2")])
        rc, out = x_tick(L, "10:10")
        q = L.queue()
        check("X3 (codex M2) nothing is queued to the overseer seat while its STOPPED episode is open",
              rc == 0 and not any(x.get("to") == "overseer" for x in q), [(x.get("to"), x.get("class")) for x in q])
        check("X3 ... its line goes one level up: the head office's queue carries it (the rows are not lost)",
              any(x.get("socket") == L.base_sock and "rows to read" in x.get("line", "") for x in q),
              [(x.get("socket"), x.get("line", "")[:120]) for x in q])
    finally:
        L.close()


def x_pending(L, role="master", since="10:02"):
    with open(os.path.join(L.state, "queue-state.json"), "w") as fh:
        json.dump([{"role": role, "enqueued_at": T(since), "text": "[head -> worker] read the assigned ticket",
                    "paused_total_secs": 0}], fh)


def fix1_x4():
    # X4 = codex M3 / gemini 3(2): the head became stopped in the same tick as a false report about a worker; both findings
    # went to the head office, but grouped by (destination, redirected) they made TWO NOW lines at 10:40
    L = Lane()
    try:
        deaf_head_lane(L, None)
        x_pending(L)
        ev = os.path.join(L.pack, "round", "_evidence", "test")
        os.makedirs(ev)
        p = os.path.join(ev, "report.md")
        with open(p, "w") as fh:
            fh.write("report\n")
        os.utime(p, (T("09:00"), T("09:00")))
        L.send("worker-2", T("10:39"), "master", "[worker-2 -> head] done: round/_evidence/test/report.md sha16 0123456789abcdef")
        rc, out = x_tick(L)
        now = L.queue("NOW")
        check("X4 (codex M3) direct and redirected findings for the head office form ONE NOW line in the round",
              rc == 0 and len(now) == 1 and all(x.get("socket") == L.base_sock for x in now), [x.get("line", "")[:140] for x in now])
        check("X4 ... the line names both findings and the redirected one keeps its reason in the index",
              now and "2 findings" in now[0].get("line", ""), [x.get("line", "")[:200] for x in now])
    finally:
        L.close()


def fix1_x5():
    # X5 = codex M4: grade accepted the same round/row/IDLE again and again with a fresh id; each became a new closed
    # one-shot NOW - five identical grades of row 1 gave five NOW alerts, each "message 1 of at most 3"
    L = Lane()
    try:
        x_idle(L)
        x_tick(L, "10:10")
        outs = []
        for k in range(5):
            minute = 12 + k * 10
            at = "%02d:%02d" % (10 + minute // 60, minute % 60)
            outs.append(L.run("grade", "--round", "1", "--row", "1", "--grade", "IDLE", "--why", "same row, same evidence", now=T(at)))
            nxt = minute + 1
            x_tick(L, "%02d:%02d" % (10 + nxt // 60, nxt % 60))
        idle = L.fin("open", grade="IDLE")
        check("X5 (codex M4) five identical grades of one row: ONE finding, at most 3 NOW lines",
              len(idle) <= 1 and len(L.queue("NOW")) <= 3, (len(idle), len(L.queue("NOW")), [o[1][-80:] for o in outs]))
        check("X5 ... the repeats are answered 'already graded' and write nothing",
              all(o[0] == 0 and "already graded" in o[1] for o in outs[1:]) and len(L.jl(os.path.join(L.ov, "seat-grades.jsonl"))) == 1,
              [o[1][-100:] for o in outs])
    finally:
        L.close()
    # the same row graded the same twice in the file (written by hand or an older tool): the round makes ONE finding
    L = Lane()
    try:
        x_idle(L)
        x_tick(L, "10:10")
        g = {"t": iso(T("10:12")), "r": 1, "row": 1, "seat": "worker", "check": "I1", "grade": "IDLE", "why": "same"}
        with open(os.path.join(L.ov, "seat-grades.jsonl"), "a") as fh:
            fh.write(json.dumps(dict(g, id="g1")) + "\n" + json.dumps(dict(g, id="g2")) + "\n")
        x_tick(L, "10:13")
        check("X5 two identical grades already in the file: the round makes ONE finding", len(L.fin("open", grade="IDLE")) == 1,
              [(x["id"], x.get("check")) for x in L.fin("open", grade="IDLE")])
    finally:
        L.close()


def fix1_x6():
    # X6 = codex M5 / gemini 1 (+ gemini 3(3)): subjects and their activity were lost when no event fell in the 6 h read
    # window, and an open stop was closed by missing history, not by recovery
    L = Lane()
    try:   # codex no-tool-history: a line waiting 100 min for a head that has no tool event at all
        x_pending(L, "master", "09:00")
        x_status(L, [{"role": "master", "surface_ref": "surface:1", "agent_alive": True, "exited": False}])
        L.text("master", T("09:00"), "Waiting for the next instruction.")
        rc, out = x_tick(L, "10:40")
        check("X6 (codex M5) a line waiting 100 min for a seat with no tool events raises a stop",
              rc == 0 and L.queue("NOW") and L.fin("open", grade="STOPPED"), (rc, len(L.queue("NOW")), L.ledger()[-1:]))
    finally:
        L.close()
    L = Lane()
    try:   # codex long-stop: the head's last activity 09:00, a line waiting since 11:02; at 15:30 09:00 is outside the window
        L.active("master", T("08:00"), T("09:00"))
        L.end("master", T("09:00:30"))
        L.active("worker", T("08:00"), T("16:00"), turns=True)
        x_pending(L, "master", "11:02")
        x_tick(L, "11:40")
        first = L.fin("open", grade="STOPPED")
        x_tick(L, "15:30")
        closed = L.fin("close", id=first[0]["id"]) if first else []
        check("X6 (codex M5) an open stop stays open while its line still waits (no recovery, only missing history)",
              first and not closed, (len(first), closed))
    finally:
        L.close()
    L = Lane()
    try:   # gemini 3a case 1: worker-silent's last tool 6.9 h ago, a line waiting 45 min for it
        L.ev("worker-silent", T("10:40") - 25000)
        L.ev("worker-active", T("10:39"))
        x_pending(L, "worker-silent", "09:55")
        x_tick(L, "10:40")
        check("X6 (gemini 1) a seat silent for more than the read window with a 45-min line is raised (S1)",
              any(f.get("seat") == "worker-silent" and f.get("check") == "S1" for f in L.fin("open")), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:   # gemini 3a case 2: the whole lane silent for more than the read window, a line waiting 45 min for the head
        L.ev("master", T("10:40") - 25000)
        x_pending(L, "master", "09:55")
        x_tick(L, "10:40")
        check("X6 (gemini 1) a lane silent for more than the read window with a 45-min line is raised",
              any(f.get("key") == "lane" for f in L.fin("open")), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:   # gemini 3(3): worker-1 deaf (S1), the lane goes quiet (S5 folds it), another seat moves (S5 ends, worker-1 still deaf)
        L.ev("worker-1", T("09:50"))
        L.ev("worker-2", T("10:38:20"))
        L.ev("worker-2", T("11:19:10"))
        x_pending(L, "worker-1", "09:50")
        for at in ("10:40", "11:10", "11:20"):
            x_tick(L, at)
        w1 = [f for f in L.fin("open") if f.get("key") == "worker-1"]
        check("X6 (gemini 3(3)) a fold into S5 and back does not reopen worker-1's stop: ONE episode, one budget",
              len(w1) == 1, [(f["id"], f.get("check")) for f in w1])
    finally:
        L.close()
    L = Lane()
    try:   # the anchor is for stops only: a seat last seen before the read window with nothing waiting is not an idle row
        x_normal(L)
        L.ev("worker-59", T("10:40") - 25000)
        L.ev("worker-59", T("10:40") - 24000)
        x_status(L, [{"role": "worker-59", "surface_ref": "surface:59", "agent_alive": True, "exited": False}])
        x_tick(L, "10:40")
        check("X6 a seat last seen before the read window, nothing waiting: no I2 row, no wake (the 47-h replay's worker-59)",
              not [x for x in L.fin("row") if x.get("seat") == "worker-59"] and not L.queue("WAKE"), (L.fin("row"), L.queue("WAKE")))
    finally:
        L.close()


def fix1_x7():
    # X7 = codex M6: S2 called any non-background tool with no later record stopped at 15 min, ignoring its declared
    # timeout - a "sleep 1800" with timeout 2400000 ms at 10:00 (its normal result at 10:30) was a NOW STOPPED S2 at 10:20
    def tool(L, timeout_ms, result_at=None):
        L.active("master", T("09:00"), T("11:00"), turns=True)
        L.ev("worker", T("10:00"))
        inp = {"command": "sleep 1800"}
        if timeout_ms:
            inp["timeout"] = timeout_ms
        L.rec("worker", {"type": "assistant", "timestamp": isoz(T("10:00")),
                         "message": {"content": [{"type": "tool_use", "id": "long", "name": "Bash", "input": inp}]}})
        if result_at:
            L.rec("worker", {"type": "user", "timestamp": isoz(T(result_at)),
                             "message": {"content": [{"type": "tool_result", "tool_use_id": "long", "content": "completed normally"}]}})
            L.end("worker", T(result_at) + 1)
        x_status(L, [s8_own(L, "master", "surface:1"), s8_own(L, "worker", "surface:2")])  # S8: a live round grades from status
    L = Lane()
    try:
        tool(L, 2400000, "10:30")
        rc, out = x_tick(L, "10:20")
        check("X7 (codex M6) a tool that declared a 40-min timeout is not STOPPED at minute 20",
              rc == 0 and not L.queue("NOW"), (rc, [x.get("check") for x in L.fin("open")]))
    finally:
        L.close()
    L = Lane()
    try:   # control: no declared timeout - the stall threshold decides, as before
        tool(L, None)
        x_tick(L, "10:20")
        check("X7 control: a tool with no declared timeout and no record for 20 min is S2",
              any(x.get("check") == "S2" for x in L.fin("open")), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:   # control: past its declared deadline (10:30) plus the stall threshold, with no result, the records decide: S2
        tool(L, 1800000)
        x_tick(L, "10:50")
        check("X7 control: past its declared 30-min deadline plus the stall threshold with no result: S2",
              any(x.get("check") == "S2" for x in L.fin("open")), L.fin("open"))
    finally:
        L.close()


def fix1_x8():
    # X8 = gemini 2: fabricated done-lines passed check_claims silently - a one-slash path (round/NEVER_EXISTED.md) was no
    # path token; a repo-relative path was none either; and a named directory followed by a bare fabricated file name
    # (round/_evidence/S1-TEST/ ... FAKE-REPORT.md) bailed out as "no file"
    L = Lane()
    try:
        x_normal(L)
        ev = os.path.join(L.pack, "round", "_evidence", "S1-TEST")
        os.makedirs(ev)
        with open(os.path.join(ev, "real.txt"), "w") as fh:
            fh.write("hello\n")
        true1 = os.path.join(L.pack, "round", "TRUE-ONE.md")
        with open(true1, "w") as fh:
            fh.write("true\n")
        for p in (os.path.join(ev, "real.txt"), true1):
            os.utime(p, (T("09:00"), T("09:00")))
        L.send("worker", T("10:05"), "master", "[worker -> head] DONE: wrote round/NEVER_EXISTED.md (sha16 deadbeefdeadbeef)")
        L.send("worker-2", T("10:05:01"), "master", "[worker-2 -> head] DONE: in round/_evidence/S1-TEST/ wrote FAKE-REPORT.md (sha16 deadbeefdeadbeef)")
        L.send("worker-3", T("10:05:02"), "master", "[worker-3 -> head] DONE: wrote cysjavis-pack/bin/never_existed.py (sha16 deadbeefdeadbeef)")
        L.send("worker-4", T("10:05:03"), "master", "[worker-4 -> head] DONE: wrote round/TRUE-ONE.md (sha16 %s)" % h16("true\n"))
        rc, out = x_tick(L, "10:10")
        fr = {(x["seat"], x["check"]) for x in L.fin("open", grade="FALSE_REPORT")}
        rows = {(x["seat"], x["check"]) for x in L.fin("row")}
        # P7 (head 641): a path that does not exist is counted, never graded - only an ALARM (F1) is a FALSE_REPORT
        check("X8 (gemini 2 FA) a one-slash round/ path with a fabricated sha16 is counted, not graded (no F2)", not any(s == "worker" for s, c in fr), (fr, rows))
        check("X8 (gemini 2 FC) a named directory + a bare fabricated file name is counted, not graded (no F2)", not any(s == "worker-2" for s, c in fr), (fr, rows))
        check("X8 (gemini 2 FB) a relative path the twin cannot resolve is not silent: a row for the overseer seat, not a NOW",
              ("worker-3", "F2?") in rows and not any(s == "worker-3" for s, c in fr), (fr, rows))
        check("X8 control: a true one-slash claim passes", not any(s == "worker-4" for s, c in fr | rows), (fr, rows))
    finally:
        L.close()


def fix1_x9():
    # X9 = gemini 4 (2b): in a replay, a message file delivered at once (+1 s) and rewritten later (+20 s) has an unknown
    # body, so it could not be paired by text; with no later inbound line it was "waiting" and made a false NOW S1
    L = Lane()
    try:
        L.active("master", T("09:30"), T("11:00"), step=300, turns=True)
        mp = L.send("master", T("10:00"), "worker", "[head -> worker] original text before rewrite")
        L.deliver("worker", T("10:00:01"), "[head -> worker] original text before rewrite")
        with open(mp, "w") as fh:
            fh.write("[head -> worker] later rewritten text\n")
        os.utime(mp, (T("10:00:20"), T("10:00:20")))
        L.ev("worker", T("10:00:02"))
        L.ev("worker", T("10:01"))
        L.text("worker", T("10:01"), "waiting for next ticket")
        L.end("worker", T("10:01:01"))
        rc, out = L.replay(T("10:00"), T("10:40"))
        check("X9 (gemini 4) a rewritten message file (body unknown) is unverifiable, never a NOW",
              rc == 0 and not [x for x in L.fin("open") if x.get("seat") == "worker" and x.get("cls") == "NOW"],
              (rc, L.fin("open"), out[-200:]))
    finally:
        L.close()


def fix1_x8b():
    # X8 follow-up, found by the bar: with the wider path pattern a real line naming "~/Desktop" made the claim check hash
    # every file there - an iCloud-evicted (dataless) file was opened and its read failed (EDEADLK). Such a file is
    # never opened: no hash, no finding, undecided
    import builtins
    import importlib.util
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("javis_overseer_under_test", SCRIPT)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    m.CFG = json.load(open(THRESH, encoding="utf-8"))
    d = tempfile.mkdtemp(prefix="overseer-dataless-")
    real_open = builtins.open
    try:
        p = os.path.join(d, "evicted.pdf")
        with open(p, "w") as fh:
            fh.write("x\n")
        os.utime(p, (T("09:00"), T("09:00")))
        m._dataless = lambda path: os.path.abspath(str(path)) == os.path.abspath(p)
        opened = []

        def spy(path, *a, **k):
            if isinstance(path, (str, bytes, os.PathLike)) and os.path.abspath(os.fsdecode(path)) == os.path.abspath(p):
                opened.append(path)
            return real_open(path, *a, **k)
        builtins.open = spy
        try:
            h = m.h16_file(p)
            stats = {k: 0 for k in ("f_checked", "f_match", "f_other", "f_changed", "f_nofile", "f_undecided")}
            out = m.check_claims("[worker -> head] done: %s sha16 0123456789abcdef" % p, T("10:05"), True, stats)
        finally:
            builtins.open = real_open
        check("X8 follow-up: an evicted (dataless) file is never opened - no hash, no finding, undecided",
              h is None and not opened and out == [] and stats["f_undecided"] == 1, (h, len(opened), out, stats))
    finally:
        builtins.open = real_open
        shutil.rmtree(d, ignore_errors=True)


CLOUD_ROOTS_REL = ("Desktop", "Documents", os.path.join("Library", "Mobile Documents"), os.path.join("Library", "CloudStorage"))


class CloudSpy:
    """19b S1: blocks AND records every filesystem call on a path under a cloud-managed root of the rig's home or the real
    (passwd) home. A blocked call never reaches the filesystem - so even the old code, run against this case, cannot touch
    the real iCloud tree (owner's absolute rules: no reading of the iCloud tree, no SF_DATALESS open)."""
    NAMES = ("stat", "lstat", "listdir", "scandir", "open")

    def __init__(self, homes, follow_block=()):
        # 19b TARGETED (R-14 a6b): each home in its given AND its canonical spelling (a /var/... temp home reaches the
        #   filesystem as /private/var/...); realpath of the home only - no cloud folder is resolved.
        spell = [h for h0 in homes for h in dict.fromkeys((h0, os.path.realpath(h0)))]
        self.roots = [os.path.normpath(os.path.join(h, r)).casefold() for h in spell for r in CLOUD_ROOTS_REL]
        self.follow = [os.path.abspath(x) for x in follow_block]   # links INTO a root: lstat allowed, any follow blocked
        self.touched = []
        self.saved = {}

    def follows(self, p, name, k):
        if isinstance(p, int) or p is None or name == "os.lstat" or k.get("follow_symlinks", True) is False:
            return False
        s = os.path.abspath(os.fsdecode(p))
        return any(s == x or s.startswith(x + os.sep) for x in self.follow)

    def hit(self, p):
        if isinstance(p, int) or p is None:
            return False
        try:
            s = os.path.normpath(os.path.abspath(os.fsdecode(p))).casefold()
        except (TypeError, ValueError):
            return False
        return any(s == r or s.startswith(r + os.sep) for r in self.roots)

    def wrap(self, fn, name):
        def spy(path=".", *a, **k):
            if self.hit(path) or self.follows(path, name, k):
                self.touched.append((name, os.fsdecode(path)))
                raise PermissionError(1, "blocked by the test's cloud spy", os.fsdecode(path))
            return fn(path, *a, **k)
        return spy

    def __enter__(self):
        import builtins
        for n in self.NAMES:
            self.saved[("os", n)] = getattr(os, n)
            setattr(os, n, self.wrap(getattr(os, n), "os." + n))
        self.saved[("builtins", "open")] = builtins.open
        builtins.open = self.wrap(builtins.open, "open")
        return self

    def __exit__(self, *exc):
        import builtins
        for (mod, n), fn in self.saved.items():
            setattr(builtins if mod == "builtins" else os, n, fn)
        return False


def load_twin(cfg_path=THRESH):
    import importlib.util
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("javis_overseer_under_test_%d" % len(FAILS), SCRIPT)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    m.CFG = json.load(open(cfg_path, encoding="utf-8"))
    return m


def new_stats():
    return {k: 0 for k in ("f_checked", "f_match", "f_other", "f_changed", "f_nofile", "f_undecided")}


def b19_s1_cloud():
    # 19b S1 (head 605, HEAD-TO-W5-CYCLE.txt): a claim or a message file under a cloud-managed root (~/Desktop, ~/Documents,
    # ~/Library/Mobile Documents) is "not checked: cloud-managed" - never stat-ed, listed, globbed, opened or hashed.
    # df8cc541 refused a dataless FILE by stat but still listed ~/Desktop when a line named it.
    import pwd
    real_home = pwd.getpwuid(os.getuid()).pw_dir
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "CYS_SOCKET", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "home")
        desk = os.path.join(home, "Desktop", "CYSjavis")
        docs = os.path.join(home, "Documents")
        os.makedirs(desk)
        os.makedirs(docs)
        for p, txt in ((os.path.join(desk, "report.md"), "report\n"), (os.path.join(docs, "notes.md"), "notes\n")):
            with open(p, "w") as fh:
                fh.write(txt)
            os.utime(p, (T("09:00"), T("09:00")))
        local = os.path.join(L.pack, "round", "LOCAL.md")
        with open(local, "w") as fh:
            fh.write("local\n")
        os.utime(local, (T("09:00"), T("09:00")))
        link = os.path.join(L.pack, "round", "LINKED.md")
        os.symlink(os.path.join(desk, "report.md"), link)
        msg = os.path.join(desk, "msg.txt")
        x_normal(L)
        L.send("worker", T("10:05"), "master", "[worker -> head] DONE: see ~/Desktop/CYSjavis/report.md (sha16 deadbeefdeadbeef)", path=msg)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "CYS_SOCKET": L.sock, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        lines = {
            "tilde": "[w -> head] done: ~/Desktop/CYSjavis/report.md sha16 deadbeefdeadbeef",
            "dir+bare": "[w -> head] done: in ~/Desktop/CYSjavis/ wrote report.md (sha16 deadbeefdeadbeef)",
            "glob": "[w -> head] done: ~/Documents/*.md sha16 deadbeefdeadbeef",
            "case": "[w -> head] done: ~/desktop/CYSjavis/report.md sha16 deadbeefdeadbeef",
            "passwd-home": "[w -> head] done: %s sha16 deadbeefdeadbeef" % os.path.join(real_home, "Desktop", "no-such-19b.md"),
            "icloud-drive": "[w -> head] done: ~/Library/Mobile Documents/x.md sha16 deadbeefdeadbeef",
            "cloudstorage": "[w -> head] done: ~/Library/CloudStorage/GoogleDrive-x/My Drive/r.md sha16 deadbeefdeadbeef",
            "symlink": "[w -> head] done: round/LINKED.md sha16 deadbeefdeadbeef",
        }
        with CloudSpy([home, real_home]) as spy:
            for name, body in lines.items():
                spy.touched.clear()
                stats = new_stats()
                out = m.check_claims(body, T("10:05"), True, stats)
                check("19b S1 %s: a claim under a cloud-managed root is not checked - no filesystem call, no finding, counted"
                      % name, not spy.touched and out == [] and stats.get("f_cloud") == 1, (spy.touched, out, stats))
            spy.touched.clear()
            stats = new_stats()
            out = m.check_claims("[w -> head] done: round/LOCAL.md sha16 %s" % h16("local\n"), T("10:05"), True, stats)
            check("19b S1 control: a local true claim still matches beside the exclusion",
                  not spy.touched and out == [] and stats.get("f_match") == 1 and not stats.get("f_cloud"), (spy.touched, out, stats))
            spy.touched.clear()
            rec = m.Records(T("09:00"), T("10:30"), tail_bytes=m.CFG["tail_bytes"])
            snd = [s for s in rec.sends if s["from"] == "worker"]
            check("19b S1 a send whose --file message is under a cloud-managed root: body never read, stated as not checked",
                  not spy.touched and len(snd) == 1 and snd[0]["body"] is None
                  and str(snd[0]["src"]).startswith("not checked: cloud-managed"), (spy.touched, snd))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def b19_s1_codex2():
    # 19b S1, codex-2 r2 interim (priority a): its saved cases, inputs copied from
    # ~/.cys/state/reviewer-codex-2/s1-overseer-check/r2/cloud_probe.py (fixture texts, links, tokens, the claim line, the
    # simulated SF_DATALESS stat). At df8cc541: ~/Desktop, ~/Documents, ~/Library/Mobile?Documents (glob), a link to a
    # Documents file, a link to the Desktop directory - all OPENED; the local control opened the sibling link.md while it
    # looked for "another file with that sha16"; and a file evicted between the stat and the open was opened (race model).
    import pwd
    real_home = pwd.getpwuid(os.getuid()).pw_dir
    root = tempfile.mkdtemp(prefix="overseer-cloud-rig-")
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR")}
    try:
        home, local = os.path.join(root, "home"), os.path.join(root, "local")
        os.makedirs(local)
        os.makedirs(os.path.join(root, "pack"))
        for d in ("Desktop", "Documents", os.path.join("Library", "Mobile Documents")):
            os.makedirs(os.path.join(home, d))
            with open(os.path.join(home, d, "report.md"), "w") as fh:
                fh.write("PRIVATE FIXTURE\n")
        for n, txt in (("safe.md", "LOCAL CONTROL\n"), ("dataless.md", "SIMULATED DATALESS\n")):
            with open(os.path.join(local, n), "w") as fh:
                fh.write(txt)
        os.symlink(os.path.join(home, "Documents", "report.md"), os.path.join(local, "link.md"))
        os.symlink(os.path.join(home, "Desktop"), os.path.join(local, "cloud-dir"), target_is_directory=True)
        os.symlink(os.path.join(local, "dataless.md"), os.path.join(local, "dataless-link.md"))
        os.environ.update({"HOME": home, "CYS_PACK_DIR": os.path.join(root, "pack")})
        m = load_twin()
        links_in = [os.path.join(local, "link.md"), os.path.join(local, "cloud-dir")]
        dataless = {os.path.join(local, "dataless.md"), os.path.join(local, "dataless-link.md")}
        clean = os.path.join(root, "clean")      # control: the same wrong-sha claim in a directory with no link into a root
        os.makedirs(clean)
        with open(os.path.join(clean, "safe.md"), "w") as fh:
            fh.write("LOCAL CONTROL\n")
        # local-control: its directory holds link.md (-> Documents); the "same sha16 in another file of the line's
        # directories" scan must refuse that sibling, so the wrong-sha claim is UNKNOWN, never a false report (ticket T1)
        cases = [("local-control", os.path.join(local, "safe.md"), "cloud"),
                 ("local-control, no link beside it", os.path.join(clean, "safe.md"), "F1"),
                 ("desktop", "~/Desktop/report.md", "cloud"),
                 ("documents", "~/Documents/report.md", "cloud"),
                 ("mobile-documents-glob", "~/Library/Mobile?Documents/report.md", "cloud"),
                 ("link-to-documents", os.path.join(local, "link.md"), "cloud"),
                 ("link-to-desktop-dir", os.path.join(local, "cloud-dir"), "cloud"),
                 ("dataless", os.path.join(local, "dataless.md"), "undecided"),
                 ("link-to-dataless", os.path.join(local, "dataless-link.md"), "undecided")]
        real_stat = os.stat
        for name, tok, want in cases:
            with CloudSpy([home, real_home], follow_block=links_in) as spy:
                spy_stat = os.stat

                def flagged(p, *a, **k):
                    s = spy_stat(p, *a, **k)
                    if not isinstance(p, int) and os.fsdecode(p) in dataless:
                        return SimpleStat(s, 0x40000000)
                    return s
                os.stat = flagged
                stats = new_stats()
                out = m.check_claims("done: " + tok + " sha16 0123456789abcdef", time.time() + 1, True, stats)
                touched = list(spy.touched)
            got = ("F1" if [c for c, _ in out] == ["F1"] else
                   "cloud" if out == [] and stats.get("f_cloud") == 1 else
                   "undecided" if out == [] and stats["f_undecided"] == 1 and not stats.get("f_cloud") else "other")
            check("19b S1 codex-2 r2 %s: nothing under a cloud root is touched (no stat, list, open), outcome %s"
                  % (name, want), not touched and got == want, (touched, out, stats))
        assert os.stat is real_stat, "the spies are restored"
        # race model: SF_DATALESS appears after the stat (os.stat says 0, the opened descriptor says dataless)
        p = os.path.join(local, "dataless.md")
        reads, fst = [], []
        real_fstat, real_fdopen = os.fstat, os.fdopen

        def raced_fstat(fd, *a, **k):
            s = real_fstat(fd, *a, **k)
            fst.append(fd)
            return SimpleStat(s, 0x40000000)

        def counted_fdopen(fd, *a, **k):
            return ReadCounter(real_fdopen(fd, *a, **k), reads)
        os.fstat, os.fdopen = raced_fstat, counted_fdopen
        try:
            h = m.h16_file(p)
        finally:
            os.fstat, os.fdopen = real_fstat, real_fdopen
        check("19b S1 codex-2 r2 race model: a file evicted between the stat and the open is never read (flag read from the "
              "opened descriptor)", h is None and fst and not reads, (h, fst, reads))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(root, ignore_errors=True)


class SimpleStat:
    """a stat result with st_flags replaced (the simulated SF_DATALESS of codex-2's probe); every other st_ field kept"""
    def __init__(self, s, flags):
        for k in dir(s):
            if k.startswith("st_") and k != "st_flags":
                setattr(self, k, getattr(s, k))
        self.st_flags = flags


class ReadCounter:
    def __init__(self, fh, reads):
        self.fh, self.reads = fh, reads

    def read(self, *a):
        self.reads.append(a)
        return self.fh.read(*a)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.fh.close()
        return False


def b19_s1_gemini():
    # 19b S1, gemini r2 REVISE (round/_reviews/S1-SUPERVISOR-r2-gemini.json, audit_r2.out:38-43): its cases a1-a6, inputs
    # copied from ~/.cys/state/reviewer-gemini/s1-overseer-check/r2/run_audit_r2.py:236-337 (fake home with Desktop,
    # Documents, Library/Mobile Documents/com~apple~CloudDocs; links in <pack>/round/ into Desktop and Mobile Documents; a
    # dataless --file message). At df8cc541 a1-a3 and a5 opened and listed files under the roots, a4 raised a false F2 on
    # "~/Library/Mobile" (the space), a6 opened a dataless message file.
    import pwd
    real_home = pwd.getpwuid(os.getuid()).pw_dir
    td = tempfile.mkdtemp(prefix="audit-ov-icloud-")
    keys = ("HOME", "CYS_PACK_DIR", "CYS_SOCKET", "OVERSEER_STATE_DIR")
    old_env = {k: os.environ.get(k) for k in keys}
    try:
        fake_home, pack, sd = os.path.join(td, "fake_home"), os.path.join(td, "pack"), os.path.join(td, "cys-dept-dept-5")
        os.makedirs(os.path.join(pack, "round", "overseer"))
        os.makedirs(sd)
        desktop, docs = os.path.join(fake_home, "Desktop"), os.path.join(fake_home, "Documents")
        mob_docs = os.path.join(fake_home, "Library", "Mobile Documents", "com~apple~CloudDocs")
        for d in (desktop, docs, mob_docs):
            os.makedirs(d)
        f_mob = os.path.join(mob_docs, "cloud_note.md")
        for q in (os.path.join(desktop, "desk_note.md"), os.path.join(docs, "doc_note.md"), f_mob):
            with open(q, "w", encoding="utf-8") as fh:
                fh.write("icloud managed content\n")
        os.symlink(desktop, os.path.join(pack, "round", "link_to_desktop"))
        os.symlink(f_mob, os.path.join(pack, "round", "link_to_mob_file.md"))
        dataless_msg = os.path.join(desktop, "evicted_msg.txt")
        local_msg = os.path.join(pack, "round", "evicted_local_msg.txt")
        for q in (dataless_msg, local_msg):
            with open(q, "w", encoding="utf-8") as fh:
                fh.write("dataless message body\n")
            os.utime(q, (T("10:00"), T("10:00")))
        os.environ.update({"HOME": fake_home, "CYS_PACK_DIR": pack, "CYS_SOCKET": os.path.join(sd, "cys.sock"),
                           "OVERSEER_STATE_DIR": sd})
        m = load_twin()
        real_dataless = m._dataless
        # 19b TARGETED (R-14 a6b): the flagged paths are resolved BEFORE any spy runs - resolving the Desktop fixture inside
        #   the measured window was the test's own touch of a cloud root (seen only under a canonical TMPDIR).
        flagged = (os.path.realpath(dataless_msg), os.path.realpath(local_msg))
        m._dataless = lambda path: os.path.realpath(path) in flagged or real_dataless(path)
        cases = [("a1 Desktop file", "DONE: ~/Desktop/desk_note.md sha16 deadbeefdeadbeef"),
                 ("a2 Desktop dir", "Note: do not touch ~/Desktop; report sha16 deadbeefdeadbeef"),
                 ("a3 Documents file", "DONE: ~/Documents/doc_note.md sha16 deadbeefdeadbeef"),
                 ("a4 Mobile Documents with a space",
                  "DONE: ~/Library/Mobile Documents/com~apple~CloudDocs/cloud_note.md sha16 deadbeefdeadbeef"),
                 ("a5 link to the Desktop dir", "DONE: round/link_to_desktop sha16 deadbeefdeadbeef"),
                 ("a5 link to a Mobile Documents file", "DONE: round/link_to_mob_file.md sha16 deadbeefdeadbeef")]
        links_in = [os.path.join(pack, "round", "link_to_desktop"), os.path.join(pack, "round", "link_to_mob_file.md")]
        for name, body in cases:
            with CloudSpy([fake_home, real_home], follow_block=links_in) as spy:
                stats = new_stats()
                out = m.check_claims(body, T("10:05"), True, stats)
            check("19b S1 gemini r2 %s: not checked (cloud-managed) - nothing under a root touched, no finding" % name,
                  not spy.touched and out == [] and stats.get("f_cloud") == 1, (spy.touched, out, stats))
        for name, path, want in (("a6 a dataless --file message under Desktop", dataless_msg, "cloud"),
                                 ("a6b a dataless --file message outside every root", local_msg, "dataless")):
            with CloudSpy([fake_home, real_home]) as spy:
                spy_open, opened = os.open, []

                def watch(q, *a, _o=spy_open, **k):
                    opened.append(os.fsdecode(q))
                    return _o(q, *a, **k)
                os.open = watch
                rec = m.Records(T("09:50"), T("10:00"))
                rec.recs["worker-1"] = [(T("10:00") + 10, "TOOL", {"name": "Bash", "bg": False, "timeout_s": 0,
                                         "cmd": "cys send --queued --to master --file %s" % path}, "/tr.jsonl", 1)]
                rec.sends = []
                rec._sends()
            snd = [x for x in rec.sends if x["from"] == "worker-1"]
            src = str(snd[0]["src"]) if snd else ""
            ok = len(snd) == 1 and snd[0]["body"] is None and not spy.touched and os.path.realpath(path) not in [
                os.path.realpath(q) for q in opened] and (src.startswith("not checked: cloud-managed") if want == "cloud"
                                                         else src.startswith("dataless, not read"))
            check("19b S1 gemini r2 %s: never opened, the body stays unknown and says why" % name, ok,
                  (spy.touched, opened, snd))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(td, ignore_errors=True)


def b19_t1_boundary():
    # TICKET-S1-SUPERVISOR-19a-TARGETED T1 (codex-2 r2 R2-M1): ONE read boundary for every directory expansion / wildcard
    # (a link in a MIDDLE component of a pattern), the sibling fallback (javis_overseer.py:743-744 at df8cc541: a relative name
    # beside the line's other directories) and uncertain metadata (a stat that fails other than "no such file" = refused).
    import pwd
    real_home = pwd.getpwuid(os.getuid()).pw_dir
    td = tempfile.mkdtemp(prefix="overseer-t1-")
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR")}
    try:
        home, pack = os.path.join(td, "home"), os.path.join(td, "pack")
        desk = os.path.join(home, "Desktop")
        os.makedirs(desk)
        ev = os.path.join(pack, "round", "_evidence", "S1-TEST")
        os.makedirs(ev)
        for q, txt in ((os.path.join(desk, "x.md"), "cloud\n"), (os.path.join(ev, "real.txt"), "real\n")):
            with open(q, "w") as fh:
                fh.write(txt)
            os.utime(q, (T("09:00"), T("09:00")))
        links = [os.path.join(pack, "round", "link_to_desktop"), os.path.join(ev, "L")]
        for ln in links:
            os.symlink(desk, ln)
        os.makedirs(os.path.join(pack, "round", "plain"))
        os.environ.update({"HOME": home, "CYS_PACK_DIR": pack})
        m = load_twin()
        cases = [("a wildcard whose middle component matches a link into a root", "done: round/*/x.md sha16 deadbeefdeadbeef"),
                 ("the sibling fallback beside a named directory", "done: in round/_evidence/S1-TEST/real.txt and L/x.md sha16 deadbeefdeadbeef")]
        for name, body in cases:
            with CloudSpy([home, real_home], follow_block=links) as spy:
                stats = new_stats()
                out = m.check_claims(body, T("10:05"), True, stats)
            check("19b T1 %s: not checked (cloud-managed), nothing under the root looked up, no finding" % name,
                  not spy.touched and out == [] and stats.get("f_cloud") == 1, (spy.touched, out, stats))
        with CloudSpy([home, real_home]) as spy:
            inner = os.lstat
            os.lstat = lambda q, *a, **k: (_ for _ in ()).throw(PermissionError(13, "uncertain", q)) \
                if os.fsdecode(q).endswith(os.sep + "S1-TEST") else inner(q, *a, **k)
            stats = new_stats()
            out = m.check_claims("done: round/_evidence/S1-TEST/real.txt sha16 deadbeefdeadbeef", T("10:05"), True, stats)
            os.lstat = inner
        check("19b T1 uncertain metadata (an lstat refused with EACCES on the way) = refused: not checked, no finding",
              out == [] and stats.get("f_cloud") == 1, (out, stats))
        real_stat = os.stat
        os.stat = lambda q, *a, **k: (_ for _ in ()).throw(PermissionError(13, "uncertain", q)) \
            if os.fsdecode(q).endswith("real.txt") else real_stat(q, *a, **k)
        try:
            d = m._dataless(os.path.join(ev, "real.txt"))
            n = m._dataless(os.path.join(ev, "no-such.txt"))
        finally:
            os.stat = real_stat
        check("19b T1 a dataless stat that fails (EACCES) is uncertain = refused; a missing file is not dataless", d is True and n is False, (d, n))
        stats = new_stats()
        out = m.check_claims("done: round/_evidence/S1-TEST/real.txt sha16 %s" % h16("real\n"), T("10:05"), True, stats)
        check("19b T1 control: the clean local matching claim beside the boundary is still checked and matches",
              out == [] and stats.get("f_match") == 1 and not stats.get("f_cloud"), (out, stats))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(td, ignore_errors=True)


def b19_t2_recovery():
    # TICKET-S1-SUPERVISOR-19a-TARGETED T2 (codex-2 r2 R2-M2): recovered() returned True for the overseer key before any proof.
    # codex-2's saved case ~/.cys/state/reviewer-codex-2/s1-overseer-check/r2/receiver_unknown.py, inputs copied: at 10:10 the
    # status says the overseer is dead (S4 STOPPED opens); at 10:50 the status answer is invalid and worker-2 gives one new
    # idle-review row. df8cc541 closed the stop with no recovery evidence and queued a WAKE straight to the dead seat.
    L = Lane()
    try:
        x_normal(L)
        x_status(L, [{"role": "overseer", "surface_ref": "surface:8", "agent_alive": False, "exited": True}])
        rc1, _ = x_tick(L, "10:10")
        first = L.fin("open", grade="STOPPED")
        q1 = L.queue()
        check("T2 setup: the status-derived S4 stop of the overseer opens at 10:10",
              rc1 == 0 and len(first) == 1 and first[0]["check"] == "S4" and first[0]["key"] == "overseer", first)
        L.ev("worker-2", T("10:05"))
        L.text("worker-2", T("10:06"), "I will inspect another file.")
        L.end("worker-2", T("10:06:01"))
        with open(L.status, "w") as fh:
            fh.write("invalid status response")
        rc2, _ = x_tick(L, "10:50")
        closed = L.fin("close", id=first[0]["id"]) if first else ["no stop"]
        new = L.queue()[len(q1):]
        to_seat = [x for x in new if x.get("to") == "overseer"]
        up = [x for x in new if x.get("socket") == L.base_sock or (x.get("to") == "master" and x.get("socket") == L.sock)]
        check("T2 (codex-2 R2-M2) invalid status is not recovery: the overseer's S4 stop stays open, nothing queued to the seat",
              rc2 == 0 and not closed and not to_seat, (rc2, closed, to_seat))
        check("T2 the new row still reaches a receiver that can hear (redirected up, not dropped)", bool(up), new)
        # an affirmative live status closes the status-derived stop; the seat is woken again only after that
        x_status(L, [{"role": "overseer", "surface_ref": "surface:8", "agent_alive": True, "exited": False}])
        rc3, _ = x_tick(L, "11:00")
        closed = L.fin("close", id=first[0]["id"]) if first else []
        check("T2 control: an affirmative live status closes the status-derived stop", rc3 == 0 and len(closed) == 1, closed)
    finally:
        L.close()
    # the other origin: a stop opened on rows the seat did not grade closes only on the seat's own new ledger line
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300)
        L.active("worker-2", T("09:00"), T("09:30"))
        L.text("worker-2", T("09:31"), "Let me look at the next file.")
        x_status(L, [{"role": "overseer", "surface_ref": "surface:8", "agent_alive": True, "exited": False}])
        for hm in ("10:10", "10:20", "10:30"):
            L.run("round", now=T(hm))
        op = L.fin("open", grade="STOPPED", seat="overseer")
        wk = [x for x in L.ledger() if x.get("by") == "twin" and x.get("wake")]
        check("T2 setup: unanswered rows -> the overseer's stop opens with origin rows",
              len(op) == 1 and op[0].get("origin") == "rows" and wk, (op, wk))
        L.run("round", now=T("10:40"))
        check("T2 a rows stop does not close without the seat's answer", not L.fin("close", id=op[0]["id"]) if op else False,
              L.fin("close"))
        if wk:
            L.run("grade", "--round", wk[0]["r"], "--checkin", now=T("10:45"))
        L.run("round", now=T("10:50"))
        check("T2 control: the seat's own new ledger line closes the rows stop",
              op and len(L.fin("close", id=op[0]["id"])) == 1, (L.fin("close"), [x for x in L.ledger() if x.get("by") == "seat"]))
    finally:
        L.close()


def h1_raise_min(phase_min):
    """The H1-shaped stop on a synthetic sealed lane, replayed with ticks at phase_min past the 10-minute marks: minutes from
    the stop's start to its first NOW. H1 of the 47-h replay (p2/phases/phase-sweep.json): start 11:06:16, raised 33.7 min
    after it at phase 0, 40.7 / 41.7 / 42.7 at phases 7 / 8 / 9 - the head waits for an item sent 11:09:50 (30-min deaf
    threshold -> 11:39:50)."""
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:05"), step=300)
        L.bash("master", T("11:06:16"), "ls")
        L.end("master", T("11:06:20"))
        L.active("worker-2", T("09:00"), T("12:30"), step=300)
        L.send("worker-2", T("11:09:50"), "master", "[worker-2 -> head] S1-TEST progress: item 3 is in work, nothing to rule yet.")
        rc, out = L.replay(T("10:30"), T("12:30"), "--phase", str(phase_min * 60))
        op = L.fin("open", grade="STOPPED", seat="master")
        msgs = L.fin("msg", id=op[0]["id"]) if op else []
        if rc != 0 or len(op) != 1 or not msgs:
            return None, (rc, op, msgs, out[-300:])
        return round((ep(msgs[0]["t"]) - ep(op[0]["start"])) / 60, 1), (op[0]["start"], msgs[0]["t"])
    finally:
        L.close()


def b19_s3_alignment():
    # RULING-S1-SUPERVISOR-02 (head 605): "first raised within 40 min" (H1) holds only with ticks on wall-clock 10-minute marks
    # - a REQUIREMENT of 19b, with a test that fails at an unaligned phase. The bar row runs at the phase given by
    # OVERSEER_TEST_TICK_PHASE_MIN (default 0 = aligned, the schedule row's phase after S4); run at 7, 8 or 9 it is RED.
    # Built synthetically: the lane's live queue-expired.json no longer holds the 11-22/23 expiries (FIX 1 replay note).
    ph = int(os.environ.get("OVERSEER_TEST_TICK_PHASE_MIN", "0"))
    m, why = h1_raise_min(ph)
    check("S3 H1-shaped stop, ticks %d min past the marks: first raised within 40 min of its start" % ph,
          m is not None and m <= 40, (m, why))
    if ph == 0:
        check("S3 aligned ticks reproduce H1's 33.7 min", m == 33.7, (m, why))
        late = {p_: h1_raise_min(p_)[0] for p_ in (7, 8, 9)}
        check("S3 why alignment is required: at phases 7 / 8 / 9 the same stop is raised after 40 min (40.7 / 41.7 / 42.7)",
              late == {7: 40.7, 8: 41.7, 9: 42.7}, late)


def b19_s6_model_guard():
    # RULING-S1-SUPERVISOR-03 BAR 2: the twin reads the overseer seat's model each live round - the newest assistant record's
    # message.model in its transcript (usage.session_file; `cys status --json` has no model field) - and raises ONE Up line
    # "overseer not on Haiku: <model>" when it differs; no transcript / no model = UNKNOWN, one row, not an alarm. The same for a
    # CSO seat (absolute rule 9, A6175), whose line goes to the department head; a worker's model is nobody's finding.
    def lane_with(model, session=True):
        L = Lane()
        x_normal(L)
        sf = {r: os.path.join(L.root, r + "-session.jsonl") for r in ("overseer", "cso-2", "worker")}
        for path in sf.values() if session else ():
            with open(path, "w") as fh:
                fh.write(json.dumps({"type": "user", "message": {"role": "user", "content": "x"}}) + "\n")
                if model:
                    for m in ("claude-haiku-5-5", "<synthetic>", model):
                        fh.write(json.dumps({"type": "assistant", "message": {"model": m, "content": []}}) + "\n")
        x_status(L, [{"role": r, "surface_ref": "surface:%d" % n, "agent_alive": True, "exited": False,
                      "usage": {"session_file": sf[r] if session else None}} for n, r in enumerate(sf, 9)])
        return L

    def up_lines(L):
        return [(q.get("socket") == L.base_sock, q["line"]) for q in L.queue() if "not on Haiku" in q.get("line", "")]
    L = lane_with("claude-opus-5-5")
    try:
        x_tick(L, "10:10")
        x_tick(L, "10:20")
        ups = up_lines(L)
        check("S6 guard: an overseer on another model raises ONE Up line to the head office, a CSO ONE to the department head, "
              "not again next round; a worker none",
              len(ups) == 2 and all(any(up == base and "%s not on Haiku: claude-opus-5-5" % r in line for up, line in ups)
                                    for r, base in (("overseer", True), ("cso-2", False))), (ups, L.queue()[-3:]))
    finally:
        L.close()
    L = lane_with("claude-haiku-5-5")
    try:
        x_tick(L, "10:10")
        check("S6 guard control: an overseer and a CSO on Haiku raise nothing (a <synthetic> record is not a model)",
              not up_lines(L) and not [x for x in L.fin("row") if x.get("check") == "M0"], (L.queue(), L.fin("row")))
    finally:
        L.close()
    for name, model, session in (("no transcript", None, False), ("no assistant record", None, True)):
        L = lane_with(model, session)
        try:
            x_tick(L, "10:10")
            x_tick(L, "10:20")
            m0 = [x for x in L.fin("row") if x.get("check") == "M0"]
            check("S6 guard: %s = the model is UNKNOWN - one row, not an alarm" % name,
                  [x.get("seat") for x in m0] == ["overseer", "cso-2"] and all(
                      "the %s seat's model is UNKNOWN" % x["seat"] in x.get("detail", "") for x in m0) and not up_lines(L)
                  and not [q for q in L.queue() if q.get("class") == "NOW" and "overseer" in q.get("line", "")], (m0, L.queue()))
        finally:
            L.close()


def b19_fix1_v4():
    # 19b FIX 1 V4 (codex M4 + gemini major 3): the overseer-model read is ancillary - a malformed transcript record of any JSON
    # shape is an UNKNOWN row and never aborts the round (the other stop checks still run: codex model-failure-control, base
    # 66ac07e1 rc 0 + S4 STOPPED for a dead worker); a fresh seat (younger than one tick window, no model yet) is not woken for
    # M0; one M0 per seat instance (session_file None -> path is not a second row); every overseer* finding goes to the head office.
    dead_worker = {"role": "worker", "surface_ref": "surface:2", "agent_alive": False, "exited": True}
    for name, rec in (("message is a list", {"type": "assistant", "message": [1]}),
                      ("message is a string", {"type": "assistant", "message": "x"}),
                      ("model is a number", {"type": "assistant", "message": {"model": 5}}),
                      ("record is a list", [{"type": "assistant"}, "\"assistant\""]),
                      ("message is null", {"type": "assistant", "message": None})):
        L = Lane()
        try:
            x_normal(L)
            sf = os.path.join(L.root, "seat.jsonl")
            with open(sf, "w") as fh:
                fh.write(json.dumps(rec) + "\n")
            x_status(L, [{"role": "overseer", "surface_ref": "surface:9", "agent_alive": True, "exited": False,
                          "usage": {"session_file": sf}}, dead_worker])
            rc, txt = x_tick(L, "10:10")
            now = [q for q in L.queue("NOW") if "STOPPED worker S4" in q.get("line", "")]
            m0 = [x for x in L.fin("row") if x.get("check") == "M0"]
            check("V4 malformed model record (%s): the round completes, S4 STOPPED for the dead worker still raised, model UNKNOWN"
                  % name, rc == 0 and len(now) == 1 and len(m0) == 1 and "UNKNOWN" in m0[0].get("detail", ""),
                  (rc, txt[-400:], now, m0))
        finally:
            L.close()

    def seat(created, sf):
        return [{"role": "overseer", "surface_ref": "surface:9", "agent_alive": True, "exited": False,
                 "created_at": created, "usage": {"session_file": sf}}]
    L = Lane()
    try:
        x_normal(L)
        x_status(L, seat(T("10:08"), None))                      # launched 2 min before the tick: no model yet
        x_tick(L, "10:10")
        fresh = [x for x in L.fin("row") if x.get("check") == "M0"]
        x_tick(L, "10:20")                                       # 12 min old, still no transcript: one row now
        later = [x for x in L.fin("row") if x.get("check") == "M0"]
        sf = os.path.join(L.root, "fresh-session.jsonl")
        with open(sf, "w") as fh:
            fh.write(json.dumps({"type": "user", "message": {"role": "user", "content": "x"}}) + "\n")
        x_status(L, seat(T("10:08"), sf))                        # its session file appears, no assistant record yet
        x_tick(L, "10:30")
        after = [x for x in L.fin("row") if x.get("check") == "M0"]
        check("V4 a fresh overseer seat (younger than one tick window, no model yet) gets no M0 row - no false wake",
              not fresh, fresh)
        check("V4 past its first tick window the UNKNOWN model is one row; session_file None -> path is not a second row",
              len(later) == 1 and len(after) == 1, (later, after))
    finally:
        L.close()
    L = Lane()
    try:
        x_normal(L)
        sf = os.path.join(L.root, "o2.jsonl")
        with open(sf, "w") as fh:
            fh.write(json.dumps({"type": "assistant", "message": {"model": "claude-opus-5-5", "content": []}}) + "\n")
        x_status(L, [{"role": "overseer-2", "surface_ref": "surface:9", "agent_alive": True, "exited": False,
                      "usage": {"session_file": sf}}])
        x_tick(L, "10:10")
        ho = [q for q in L.queue() if q.get("socket") == L.base_sock and "not on Haiku" in q.get("line", "")]
        lane = [q for q in L.queue() if q.get("socket") == L.sock and "not on Haiku" in q.get("line", "")]
        check("V4 an overseer-2 finding goes to the head office, never the department head", len(ho) == 1 and not lane,
              (ho, lane, L.queue()))
    finally:
        L.close()


def b19_fix1_v3_session_start():
    # 19b FIX 1 V3 (gemini major 2 (1)(2)): after a clear the SessionStart hook is the only directive carrier when the composed
    # directive fits inline (hook_can_carry_directive: OVERSEER_DIRECTIVE.md is 4,316 chars <= 8,000) - its role table must
    # brief overseer* with OVERSEER_DIRECTIVE.md (a 1:1 mirror of pack::role_directive_path); agents.json _roles names it.
    pack = os.path.dirname(BIN)
    home = tempfile.mkdtemp(prefix="overseer-ss-")
    try:
        out = {}
        for role in ("overseer", "overseer-2", "worker"):
            # no live cys on PATH, no autostart, a real interpreter (never the /usr/bin/python3 stub), a surface id (the hook
            # body needs one), a scratch HOME / cwd / TMPDIR
            env = {"PATH": os.pathsep.join([os.path.dirname(sys.executable), "/usr/bin", "/bin"]), "HOME": home,
                   "CYS_ROLE": role, "CYS_SURFACE_ID": "9", "CYS_NO_AUTOSTART": "1", "CYS_PY": sys.executable,
                   "CYS_PACK_DIR": pack, "CYS_SOCKET": os.path.join(home, "no.sock"), "TMPDIR": home}
            p = subprocess.run(["/bin/bash", os.path.join(pack, "hooks", "session-start.sh")], input="{}", env=env, cwd=home,
                               capture_output=True, text=True, timeout=60)
            out[role] = (p.returncode, p.stdout)
        ov = "# OVERSEER DIRECTIVE - the supervisor"
        check("V3 session-start.sh briefs overseer and overseer-2 with OVERSEER_DIRECTIVE.md, never the worker's",
              all(out[r][0] == 0 and ov in out[r][1] and "WORKER ABSOLUTE DIRECTIVE" not in out[r][1] for r in ("overseer", "overseer-2")),
              {r: (c, len(s), s[:200]) for r, (c, s) in out.items()})
        check("V3 session-start.sh control: a worker still gets the worker directive (the rig reaches the hook body)",
              out["worker"][0] == 0 and "WORKER ABSOLUTE DIRECTIVE" in out["worker"][1], (out["worker"][0], out["worker"][1][:200]))
    finally:
        shutil.rmtree(home, ignore_errors=True)
    roles = json.load(open(os.path.join(pack, "agents.json"), encoding="utf-8")).get("_roles", {})
    check("V3 agents.json _roles names the overseer's directive (HANDOVER-19b item 1)",
          roles.get("overseer") == "directives/OVERSEER_DIRECTIVE.md", roles)


def b19_s6_phoenix_pin():
    # RULING-S1-SUPERVISOR-03 BAR 1, the phoenix caller: its poison-session fresh fallback relaunches with
    # `cys launch-agent --role <role> --agent <agent>` - the seat's own role reaches boot_agent_on_surface, whose
    # launch_cmd_for adds the overseer's model (and nothing for any other role: cys.rs
    # launch_cmd_for_overseer_carries_the_haiku_model_and_other_roles_do_not)
    src = open(os.path.join(BIN, "javis_phoenix.py"), encoding="utf-8").read()
    i = src.find("\ndef spawn_fresh_production(")
    body = src[i:src.find("\ndef ", i + 1)] if i >= 0 else ""
    check("S6 phoenix fallback relaunches through launch-agent with the seat's own role",
          '"launch-agent", "--role", role,' in body and "--model" not in body, body[:400])


def safeio_p3():
    # integration-0.15.2 SAFEIO P3: the unit's four major census sites, each planted the way the census row says it fails, each run
    # under a 3 s outside limit (x_run_limited kills the group). The old code blocked on a FIFO (load_cfg, sqlite's open of
    # analytics.db, a transcript open - none under a timer in these verbs) or appended through a hard link out of round/overseer/.
    def replay(L):
        return ["replay", "--from", iso(T("10:00")), "--to", iso(T("10:10")), "--queue-file", L.qf, "--no-seat"]
    L = Lane()
    try:
        L.thresh = os.path.join(L.root, "thresholds-fifo.json")
        os.mkfifo(L.thresh)
        rc, timed, secs, out = x_run_limited(L, ["ledger", "--tail", "1"], None, 3)
        check("SAFEIO-P3 load_cfg: a FIFO as OVERSEER_THRESHOLDS is refused at once (rc 1 within 3 s), never waited on",
              not timed and rc == 1 and "not-regular" in out and "thresholds-fifo.json" in out, (rc, timed, round(secs, 2), out[-300:]))
    finally:
        L.close()
    L = Lane()
    try:
        os.makedirs(L.ov)
        outside = os.path.join(L.root, "outside-ledger.jsonl")
        with open(outside, "w") as fh:
            fh.write("preserve\n")
        os.link(outside, os.path.join(L.ov, "ledger.jsonl"))
        rc, timed, secs, out = x_run_limited(L, ["round", "--queue-file", L.qf], T("10:10"), 3)
        check("SAFEIO-P3 append_jsonl: ledger.jsonl a hard link to a file outside round/overseer/ - nothing is written through it",
              open(outside).read() == "preserve\n" and not timed and rc == 1 and "hard-link" in out,
              (rc, timed, round(secs, 2), open(outside).read()[-200:], out[-300:]))
    finally:
        L.close()
    # SAFEIO FIX1: a refused analytics.db is the no-analytics path (control: the same replay with no analytics.db at all) and
    # a refused transcript is skipped - each said in the ledger line's "off", the verb goes on (rc 0), never rc 1
    runs = {}
    for plant in ("fifo", "absent"):
        L = Lane()
        try:
            L.db.close()
            os.unlink(os.path.join(L.state, "analytics.db"))
            if plant == "fifo":
                os.mkfifo(os.path.join(L.state, "analytics.db"))
            rc, timed, secs, out = x_run_limited(L, replay(L), None, 3)
            runs[plant] = (rc, timed, round(secs, 2), x_twin(L), out[-300:])
        finally:
            L.close()
    (rc, timed, secs, fl, out), al = runs["fifo"], runs["absent"][3]
    note = [o for o in fl.get("off", []) if "analytics.db refused (not-regular" in o]
    check("SAFEIO-P3 Records: analytics.db a FIFO is refused before SQLite opens it; the replay goes on exactly as with no "
          "analytics.db and its ledger line says so (FIX1: rc 0 within 3 s)",
          not timed and rc == 0 and runs["absent"][0] == 0 and len(note) == 1 and al and x_same_but_off(fl, al)
          and [o for o in fl["off"] if o not in note] == al.get("off"), (rc, timed, secs, fl, al, out))
    L = Lane()
    try:
        L.ev("master", T("10:05"))
        os.mkfifo(os.path.join(L.trdir, L.sid("master") + ".jsonl"))
        rc, timed, secs, out = x_run_limited(L, replay(L), None, 3)
        tw = x_twin(L)
        check("SAFEIO-P3 Records._parse: a seat transcript that is a FIFO is skipped at once and said in the ledger line; the "
              "replay goes on (FIX1: rc 0 within 3 s)",
              not timed and rc == 0 and tw.get("files") == 1
              and any(L.sid("master") + ".jsonl skipped (not-regular" in o for o in tw.get("off", [])),
              (rc, timed, round(secs, 2), tw, out[-300:]))
    finally:
        L.close()


def x_twin(L):
    """The last twin line of the lane's ledger, {} when there is none."""
    lg = [x for x in L.ledger() if x.get("by") == "twin"]
    return lg[-1] if lg else {}


def x_same_but_off(a, b):
    drop = ("secs", "load_secs", "off")
    return {k: v for k, v in a.items() if k not in drop} == {k: v for k, v in b.items() if k not in drop}


def x_tree(d):
    """(relative path, kind, sha16 of a file's bytes) of everything under d; links are listed, never followed."""
    out = []
    for base, dirs, files in os.walk(d):
        for n in dirs + files:
            p = os.path.join(base, n)
            kind = "link" if os.path.islink(p) else "dir" if os.path.isdir(p) else "file"
            out.append((os.path.relpath(p, d), kind, hashlib.sha256(open(p, "rb").read()).hexdigest()[:16] if kind == "file" else None))
    return sorted(out)


# A -c child for SAFEIO FIX1: it loads the twin from SCRIPT, plants at a call boundary, then runs main(argv).
#   link / fifo: the first sqlite3.connect call (made after every check) first swaps analytics.db (a1) for a link to the
#                sibling DB a2 / for a FIFO - codex r1 M5's two saved cases, at the same boundary. ANALYTICS_TIMEOUT is 1 s here.
#   windows:     javis_safe_io._NT = True (the helper's Windows branch on this host); argv ["records"] builds Records(a1, a2)
#                and prints what it read instead of running a verb.
SAFEIO_CHILD = r'''
import importlib.util, json, os, sqlite3, sys
script, mode, a1, a2 = sys.argv[1:5]
argv = sys.argv[5:]
spec = importlib.util.spec_from_file_location("javis_overseer_child", script)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
m.ANALYTICS_TIMEOUT = 1.0
if mode in ("link", "fifo"):
    real, done = sqlite3.connect, []

    def swap(*a, **k):
        if not done:
            done.append(1)
            os.rename(a1, a1 + ".old")
            if mode == "link":
                os.symlink(a2, a1)
            else:
                os.mkfifo(a1)
            print("SWAPPED-AT-CONNECT " + mode, flush=True)
        return real(*a, **k)
    sqlite3.connect = swap
elif mode == "windows":
    sys.modules["javis_safe_io"]._NT = True
    if argv == ["records"]:
        m.CFG = m.load_cfg()
        rec = m.Records(float(a1), float(a2))
        print("RECORDS " + json.dumps({"roles": sorted(rec.ev), "refused": getattr(rec, "refused", None)}), flush=True)
        sys.exit(0)
sys.exit(m.main(argv))
'''


def safeio_fix1():
    # SAFEIO FIX1 specimens (codex r1 M5 + M1, gemini r1 2(3), ticket S3), each RED on the r1 state (tip + helper r1 + the r1
    # unit patch) and GREEN here. Every run has an outside limit only so that a RED hang is reported instead of hanging this file.
    def replay(L):
        return ["replay", "--from", iso(T("10:00")), "--to", iso(T("10:10")), "--queue-file", L.qf, "--no-seat"]

    def child(mode, a1="", a2=""):
        return ["-c", SAFEIO_CHILD, SCRIPT, mode, str(a1), str(a2)]
    # codex M5 (resume-probes.json:37, sqlite-swap-fifo.json): the check passes, then analytics.db is swapped at SQLite's open
    for mode in ("link", "fifo"):
        L = Lane()
        try:
            x_normal(L)
            db, other = os.path.join(L.state, "analytics.db"), os.path.join(L.root, "other.db")
            con = sqlite3.connect(other)
            con.execute("CREATE TABLE events(session_id TEXT, role TEXT, ts REAL)")
            con.execute("INSERT INTO events VALUES ('sid-intruder', 'intruder', ?)", (T("10:05"),))
            con.commit()
            con.close()
            rc0, out0 = L.replay(T("10:00"), T("10:10"))
            ctl = x_twin(L)
            rc, timed, secs, out = x_run_limited(L, replay(L), None, 8, head=child(mode, db, other))
            tw = x_twin(L)
            why = "changed" if mode == "link" else "deadline"
            check("SAFEIO-FIX1 codex M5 %s: analytics.db swapped for %s at SQLite's open, after its check, is refused (%s) - %s; "
                  "the replay goes on as with no analytics.db, said in its ledger line (rc 0)"
                  % (mode, "a link to a sibling DB" if mode == "link" else "a FIFO", why,
                     "the sibling's rows are never read" if mode == "link" else "ended by its own ANALYTICS_TIMEOUT (1 s in "
                                                                               "the child; the reason says so), no outside "
                                                                               "watchdog"),
                  rc0 == 0 and ctl.get("seats") == 2 and not timed and rc == 0 and "SWAPPED-AT-CONNECT " + mode in out
                  and tw.get("seats") == 0 and tw.get("files") == 0
                  and any("analytics.db refused (%s" % why in o for o in tw.get("off", [])),
                  (rc0, ctl.get("seats"), rc, timed, round(secs, 2), tw, out[-400:]))
        finally:
            L.close()
    # the read's stable root (the brief): the lane state folder itself a link, the DB behind it a normal one - refused, not followed
    L = Lane()
    try:
        x_normal(L)
        L.db.close()
        real = os.path.join(L.root, "state", "real-dept")
        os.rename(L.state, real)
        os.symlink(real, L.state)
        rc, timed, secs, out = x_run_limited(L, replay(L), None, 5)
        tw = x_twin(L)
        check("SAFEIO-FIX1 the lane state folder a link (analytics.db behind it a normal DB): the read is refused (link) - its "
              "rows are never read; the replay goes on as with no analytics.db, said in its ledger line (rc 0)",
              not timed and rc == 0 and tw.get("seats") == 0 and tw.get("files") == 0
              and any("analytics.db refused (link" in o for o in tw.get("off", [])), (rc, timed, round(secs, 2), tw, out[-400:]))
    finally:
        L.close()
    # gemini 2(3): ONE planted FIFO / link transcript in the shared projects folders no longer ends the round or replay
    for verb in ("round", "replay"):
        for kind in ("fifo", "link"):
            L = Lane()
            try:
                x_normal(L)
                L.ev("worker-2", T("10:05"))
                bad = os.path.join(L.trdir, L.sid("worker-2") + ".jsonl")
                if kind == "fifo":
                    os.mkfifo(bad)
                else:
                    real = os.path.join(L.root, "outside-transcript.jsonl")
                    with open(real, "w") as fh:
                        fh.write(json.dumps({"type": "assistant", "timestamp": isoz(T("10:05")), "message": {
                            "role": "assistant", "content": [{"type": "text", "text": "planted"}]}}) + "\n")
                    os.symlink(real, bad)
                args = ["round", "--queue-file", L.qf] if verb == "round" else replay(L)
                rc, timed, secs, out = x_run_limited(L, args, T("10:10") if verb == "round" else None, 5)
                tw = x_twin(L)
                note = [o for o in tw.get("off", []) if "transcript" in o]
                check("SAFEIO-FIX1 gemini 2(3) %s: one %s transcript among normal ones is skipped and said in the ledger line; the "
                      "other two are parsed (rc 0)" % (verb, kind),
                      not timed and rc == 0 and tw.get("files") == 3 and tw.get("lines", 0) > 0 and len(note) == 1
                      and L.sid("worker-2") + ".jsonl skipped (%s" % ("not-regular" if kind == "fifo" else "link") in note[0],
                      (rc, timed, round(secs, 2), tw, out[-400:]))
            finally:
                L.close()
    # codex M1: the append's owned_dir is the pack root, so a linked round/ or round/overseer/ is refused, never followed
    for point in ("round", "round/overseer"):
        L = Lane()
        try:
            x_normal(L)
            sib = os.path.join(L.root, "sibling")
            os.makedirs(os.path.join(sib, "overseer") if point == "round" else sib)
            if point == "round":
                os.rmdir(os.path.join(L.pack, "round"))
            os.symlink(sib, os.path.join(L.pack, *point.split("/")))
            before = x_tree(sib)
            rc, timed, secs, out = x_run_limited(L, ["round", "--queue-file", L.qf], T("10:10"), 5)
            after = x_tree(sib)
            check("SAFEIO-FIX1 codex M1: <pack>/%s a link to a sibling folder - the round's first append is refused (link) before "
                  "anything is written; nothing lands in the sibling (rc 1, said, no traceback)" % point,
                  not timed and rc == 1 and "refused for append (link" in out and "Traceback" not in out and after == before,
                  (rc, timed, round(secs, 2), before, after, out[-400:]))
        finally:
            L.close()
    # S3 forced Windows: every append and the analytics connect are refused (unsupported) - each lands in its fail-safe path
    L = Lane()
    try:
        x_normal(L)
        x_status(L, [{"role": "worker", "surface_ref": "surface:2", "agent_alive": False, "exited": True}])
        # (a) a NEW episode is due: without the append check first, its finding file was written before the refused append
        rc, timed, secs, out = x_run_limited(L, ["round"], T("10:10"), 8, head=child("windows"))
        files = [x for x in x_tree(L.ov) if x[1] != "dir"]
        check("SAFEIO-FIX1 S3 forced Windows round, a new episode due: the append is refused (unsupported) before the round "
              "writes or sends anything - rc 1, said, no traceback, no file in round/overseer/, no send",
              not timed and rc == 1 and "FAILED round: state:" in out and "unsupported" in out and "Traceback" not in out
              and files == [] and L.sends() == [], (rc, timed, round(secs, 2), files, L.sends(), out[-400:]))
        # (b) a REPEAT message is due on an episode opened by earlier ordinary rounds (one per tick, so no missed-tick count):
        # without the append check first, the repeat was sent and only its record refused - sent again every tick
        rcs = [L.run("round", now=T("10:%02d" % m) if m < 60 else T("11:%02d" % (m - 60)))[0] for m in range(10, 70, 10)]
        n0, before = len(L.sends()), x_tree(L.ov)
        rc, timed, secs, out = x_run_limited(L, ["round"], T("11:10"), 8, head=child("windows"))
        nw, after = len(L.sends()), x_tree(L.ov)
        rcc, outc = L.run("round", now=T("11:10"))      # control: the same round on POSIX does send the repeat
        check("SAFEIO-FIX1 S3 forced Windows round, a repeat message due (control: the same round on POSIX sends it): nothing is "
              "sent or written - rc 1, said, no traceback, round/overseer/ unchanged",
              rcs == [0] * 6 and n0 >= 1 and not timed and rc == 1 and "unsupported" in out and "Traceback" not in out
              and nw == n0 and after == before and rcc == 0 and len(L.sends()) == n0 + 1,
              (rcs, n0, rc, timed, round(secs, 2), nw, rcc, len(L.sends()), out[-400:]))
        before = x_tree(L.ov)
        rc, timed, secs, out = x_run_limited(L, replay(L), None, 8, head=child("windows"))
        check("SAFEIO-FIX1 S3 forced Windows replay: refused at its append check, no tick runs - rc 1, said, no traceback, "
              "round/overseer/ unchanged, no queue file",
              not timed and rc == 1 and "refused: state:" in out and "unsupported" in out and "Traceback" not in out
              and x_tree(L.ov) == before and not os.path.exists(L.qf), (rc, timed, round(secs, 2), out[-400:]))
        rc, timed, secs, out = x_run_limited(L, ["grade", "--round", "1", "--checkin"], None, 8, head=child("windows"))
        check("SAFEIO-FIX1 S3 forced Windows grade --checkin: refused - rc 1, said, no traceback, nothing written",
              not timed and rc == 1 and "refused: state:" in out and "unsupported" in out and "Traceback" not in out
              and x_tree(L.ov) == before, (rc, timed, round(secs, 2), out[-400:]))
        rc, timed, secs, out = x_run_limited(L, ["records"], None, 8, head=child("windows", T("09:00"), T("10:10")))
        got = [json.loads(x[len("RECORDS "):]) for x in out.splitlines() if x.startswith("RECORDS ")]
        check("SAFEIO-FIX1 S3 forced Windows analytics: the connect is refused (unsupported) - the records go on as with no "
              "analytics.db (no tool events, so no transcript read) and say so; no traceback",
              not timed and rc == 0 and len(got) == 1 and got[0]["roles"] == [] and got[0]["refused"]
              and len(got[0]["refused"]) == 1 and "analytics.db refused (unsupported" in got[0]["refused"][0]
              and "Traceback" not in out, (rc, timed, round(secs, 2), got, out[-400:]))
    finally:
        L.close()


# A -c child for SAFEIO FIX1-CLOSE: it loads the twin from the copy named in argv[1] (so HERE and DEFAULT_THRESH point into
# that copy's pack, and javis_safe_io is the copy beside it), calls load_cfg under the env it was given and prints one CFG line:
# the object read, or the OSError's class and refusal reason - plus the aim (DEFAULT_THRESH, the helper's file).
CFG_CHILD = r'''
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("javis_overseer_cfgroot", sys.argv[1])
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
out = {"default": m.DEFAULT_THRESH, "helper": sys.modules["javis_safe_io"].__file__}
try:
    out["cfg"] = m.load_cfg()
except OSError as e:
    out["error"], out["reason"] = type(e).__name__, getattr(e, "reason", None)
print("CFG " + json.dumps(out), flush=True)
'''


def safeio_fix1_close():
    # RULING-SAFEIO-FIX1-CLOSE item 2(a): load_cfg's read under the pack root passes that root as owned_dir, so a linked folder
    # below <pack> is refused (link), never followed. The twin and the helper are copied into <tmp>/pack/bin; each cell runs
    # CFG_CHILD on the copy. (a) and (b) were RED on 7ec5b233 (the sibling's object came back). A path OUTSIDE the pack has no
    # root of ours: it is read as before, a link the user placed included (d) - by design.
    root = tempfile.mkdtemp(prefix="overseer-cfgroot-")
    try:
        pack = os.path.join(root, "pack")
        pbin = os.path.join(pack, "bin")
        os.makedirs(pbin)
        for n in ("javis_overseer.py", "javis_safe_io.py"):
            shutil.copy2(os.path.join(BIN, n), os.path.join(pbin, n))
        default = os.path.join(pack, "resources", "overseer_thresholds.json")

        def thresh(folder, marker):
            os.makedirs(folder, exist_ok=True)
            p = os.path.join(folder, "overseer_thresholds.json")
            with open(p, "w") as fh:
                json.dump({"marker": marker}, fh)
            return p

        def run(env_path=None):
            e = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "OVERSEER_"))}
            if env_path:
                e["OVERSEER_THRESHOLDS"] = env_path
            p = subprocess.run([sys.executable, "-I", "-B", "-c", CFG_CHILD, os.path.join(pbin, "javis_overseer.py")], env=e,
                               cwd=root, capture_output=True, text=True, timeout=60)
            got = [json.loads(x[len("CFG "):]) for x in p.stdout.splitlines() if x.startswith("CFG ")]
            g = got[0] if len(got) == 1 else {}
            aimed = g.get("default") == default and os.path.dirname(g.get("helper") or "") == pbin
            return g, aimed, "rc=%d %s" % (p.returncode, p.stdout + p.stderr)

        def refused(g, aimed, out, marker):
            return aimed and "cfg" not in g and g.get("reason") == "link" and marker not in out
        # (a) <pack>/resources a link to a sibling folder holding a thresholds file
        sib_a = os.path.join(root, "sibling-a")
        thresh(sib_a, "SIBLING-A")
        os.symlink(sib_a, os.path.join(pack, "resources"))
        g, aimed, out = run()
        check("SAFEIO-FIX1-CLOSE 2a (a) <pack>/resources a link to a sibling folder: load_cfg is refused (link, an OSError) - "
              "the sibling's thresholds are never returned", refused(g, aimed, out, "SIBLING-A"), (g, aimed, out))
        # (c) control: a real <pack>/resources folder
        os.unlink(os.path.join(pack, "resources"))
        thresh(os.path.join(pack, "resources"), "REAL")
        g, aimed, out = run()
        check("SAFEIO-FIX1-CLOSE 2a (c) control: a real <pack>/resources folder - load_cfg returns the file's object as before",
              aimed and g.get("cfg") == {"marker": "REAL"} and "error" not in g, (g, aimed, out))
        # (b) OVERSEER_THRESHOLDS names a file inside the pack behind a linked folder (<pack>/conf -> a sibling)
        sib_b = os.path.join(root, "sibling-b")
        thresh(sib_b, "SIBLING-B")
        os.symlink(sib_b, os.path.join(pack, "conf"))
        g, aimed, out = run(os.path.join(pack, "conf", "overseer_thresholds.json"))
        check("SAFEIO-FIX1-CLOSE 2a (b) OVERSEER_THRESHOLDS inside the pack behind a linked folder (<pack>/conf): refused "
              "(link, an OSError) - never returned", refused(g, aimed, out, "SIBLING-B"), (g, aimed, out))
        # (d) OVERSEER_THRESHOLDS outside the pack: a plain file, and one behind a link the user placed - both read
        plain = thresh(os.path.join(root, "outside"), "OUTSIDE")
        thresh(os.path.join(root, "outside-real"), "OUTSIDE-LINKED")
        os.symlink(os.path.join(root, "outside-real"), os.path.join(root, "outside-link"))
        g1, aim1, out1 = run(plain)
        g2, aim2, out2 = run(os.path.join(root, "outside-link", "overseer_thresholds.json"))
        check("SAFEIO-FIX1-CLOSE 2a (d) OVERSEER_THRESHOLDS outside the pack (a plain file, and one behind a link the user "
              "placed): read as before - no root of ours",
              aim1 and aim2 and g1.get("cfg") == {"marker": "OUTSIDE"} and g2.get("cfg") == {"marker": "OUTSIDE-LINKED"},
              (g1, g2, aim1, aim2, out1, out2))
    finally:
        shutil.rmtree(root, ignore_errors=True)


def fix1_cases():
    fix1_x1()
    fix1_x2()
    fix1_x3()
    fix1_x4()
    fix1_x5()
    fix1_x6()
    fix1_x7()
    fix1_x8()
    fix1_x9()
    fix1_x8b()


def b19_tgt_read_tail():
    # 19b TARGETED (head 605, RULING-SAFEIO-FIX1-CLOSE item 3 - the R2-M2 read rule): read_tail, the reader of a seat's
    # transcript (seat_model), never follows a link at the path (O_NOFOLLOW), never returns more than n bytes even when the
    # file grew after its fstat, and never blocks on a FIFO; a regular transcript still gives its last n bytes and its model.
    m = load_twin()
    td = tempfile.mkdtemp(prefix="b19-tgt-tail-")
    real_fstat = os.fstat
    try:
        rec = (json.dumps({"type": "assistant", "message": {"model": "claude-opus-5-5"}}) + "\n").encode()
        outside = os.path.join(td, "outside.jsonl")
        with open(outside, "wb") as fh:
            fh.write(rec)
        link = os.path.join(td, "seat-link.jsonl")
        os.symlink(outside, link)
        got = m.read_tail(link, 4096)
        check("19b TGT read_tail: a link at the transcript path is not followed (refused)", got is None, got)
        check("19b TGT seat_model: no model read through a link", m.seat_model(link) is None, m.seat_model(link))
        reg = os.path.join(td, "seat.jsonl")
        body = b"x" * 100 + b"\n" + rec
        with open(reg, "wb") as fh:
            fh.write(body)
        got = m.read_tail(reg, 64)
        check("19b TGT read_tail control: a regular transcript gives its last n bytes", got == body[-64:], got)
        check("19b TGT seat_model control: the model of a regular transcript", m.seat_model(reg) == "claude-opus-5-5",
              m.seat_model(reg))

        class _Before(object):                     # the size the fstat saw before the file grew by the rest
            def __init__(self, st):
                self._st = st

            def __getattr__(self, k):
                return 10 if k == "st_size" else getattr(self._st, k)
        os.fstat = lambda fd: _Before(real_fstat(fd))
        try:
            got = m.read_tail(reg, 8)
        finally:
            os.fstat = real_fstat
        check("19b TGT read_tail: never more than n bytes, even when the file grew after the fstat",
              got is not None and len(got) <= 8, None if got is None else len(got))
        fifo = os.path.join(td, "seat-fifo.jsonl")
        os.mkfifo(fifo)
        check("19b TGT read_tail control: a FIFO is refused (no writer, no block)", m.read_tail(fifo, 64) is None)
    finally:
        os.fstat = real_fstat
        shutil.rmtree(td, ignore_errors=True)


def real_home_p7():
    import pwd
    return pwd.getpwuid(os.getuid()).pw_dir


def p7_alias_end_to_end():
    # the round hands the sending command's variable assignments to the claim check: E=<dir>; cys send ... (line: E/a.md)
    L = Lane()
    try:
        ev_dir = os.path.join(L.pack, "round", "_evidence", "AL")
        os.makedirs(ev_dir)
        with open(os.path.join(ev_dir, "a.md"), "w") as fh:
            fh.write("alias body\n")
        os.utime(os.path.join(ev_dir, "a.md"), (T("09:00"), T("09:00")))
        L.active("master", T("09:00"), T("10:20"), step=120)
        L.active("worker-2", T("09:00"), T("10:20"), step=120)

        def send_with(t, body, pre):
            L.n += 1
            p = os.path.join(L.msgs, "m%d.txt" % L.n)
            with open(p, "w", encoding="utf-8") as fh:
                fh.write(body)
            os.utime(p, (t - 1, t - 1))
            L.bash("worker-2", t, "%s cys --socket %s send --queued --to master --file %s" % (pre, L.sock, p))
        send_with(T("10:05"), "[worker-2 -> head] AL DONE (wrong hash): E/a.md sha16 0123456789abcdef", "E=%s;" % ev_dir)
        send_with(T("10:05:10"), "[worker-2 -> head] AL DONE (true): E/a.md sha16 %s" % h16("alias body\n"), "E=%s;" % ev_dir)
        send_with(T("10:05:20"), "[worker-2 -> head] AL DONE (no variable set): E/a.md sha16 0123456789abcdef", "")
        rc, out = L.run("round", now=T("10:10"))
        check("P7 alias round: live round rc 0", rc == 0, out[-400:])
        fr = L.fin("open", grade="FALSE_REPORT")
        check("P7 alias round: the wrong hash on E/a.md (E set by the sending command) is ONE F1; the true line and the line with no variable raise none",
              len([f for f in fr if f.get("check") == "F1"]) == 1 and len(fr) == 1, fr)
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P7 alias round: the true line is counted as matched", lg and lg[-1].get("f_match") == 1, lg[-1:])
    finally:
        L.close()


def p7_record_end_to_end():
    # the round hands the seat's own session record to the claim check: a loosely bound hash that the record shows a tool printed
    # AFTER the named file last changed is "likely the hash of something else" (benchmark C0448, C0449: labelled OK) - no alarm
    L = Lane()
    try:
        ev_dir = os.path.join(L.pack, "round", "_evidence", "RC")
        os.makedirs(ev_dir)
        fp = os.path.join(ev_dir, "a.md")
        with open(fp, "w") as fh:
            fh.write("record body\n")
        os.utime(fp, (T("09:00"), T("09:00")))
        L.active("master", T("09:00"), T("10:20"), step=120)
        L.active("worker-2", T("09:00"), T("10:20"), step=120)
        seen, unseen = "8a7b6c5d4e3f2a1b", "1122334455667788"
        L.rec("worker-2", {"type": "user", "timestamp": isoz(T("09:30")), "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "rc1", "content": "build finished, digest %s" % seen}]}})
        L.send("worker-2", T("10:05"), "master", "[worker-2 -> head] RC DONE: wrote %s then the build printed %s" % (fp, seen))
        L.send("worker-2", T("10:05:10"), "master", "[worker-2 -> head] RC DONE: wrote %s then the build printed %s" % (fp, unseen))
        rc, out = L.run("round", now=T("10:10"))
        check("P7 record round: live round rc 0", rc == 0, out[-400:])
        fr = L.fin("open", grade="FALSE_REPORT")
        check("P7 record round: the loosely bound hash the record shows a tool printed after the file changed raises nothing; the unseen one is ONE F1",
              len([f for f in fr if f.get("check") == "F1"]) == 1 and len(fr) == 1 and fr[0].get("start", "").startswith("2026-11-22T10:05:10"), fr)
    finally:
        L.close()


def p7_claim_readers():
    # the claim check's own reads use the file's listed readers (safe-io census): a transcript path that is a FIFO or a link is
    # refused like every other transcript read (head 605), the size cap holds even when the stat saw less, and a claim file
    # reached through a local link is still hashed, whole and by parts, as before
    import hashlib
    import threading
    m = load_twin()
    td = os.path.realpath(tempfile.mkdtemp(prefix="p7-readers-"))
    cap, getsize = m.CLAIM_RECORD_MAX, os.path.getsize
    try:
        tok = "0123456789abcdef"
        rec = os.path.join(td, "seat.jsonl")
        line = json.dumps({"type": "user", "timestamp": "2026-12-08T00:00:00Z", "content": "sha " + tok}) + "\n"
        with open(rec, "w", encoding="utf-8") as fh:
            fh.write(line)
        r = m.ClaimRecord(rec, 9)
        check("P7 readers control: a regular session record is scanned and the hash a tool printed is found",
              r.last_seen(tok) is not None and r.ok, (r.ok, r.last_seen(tok)))
        link = os.path.join(td, "seat-link.jsonl")
        os.symlink(rec, link)
        r = m.ClaimRecord(link, 9)
        check("P7 readers: a link at the session-record path is not followed (no record)", r.last_seen(tok) is None and not r.ok, r.ok)
        m.CLAIM_RECORD_MAX = len(line) - 1
        os.path.getsize = lambda path: 0          # the size seen before the record grew past the cap
        r = m.ClaimRecord(rec, 9)
        check("P7 readers: a record that grew past the cap after its size was read is not scanned", r.last_seen(tok) is None and not r.ok, r.ok)
        m.CLAIM_RECORD_MAX, os.path.getsize = cap, getsize
        if hasattr(os, "mkfifo"):
            fifo = os.path.join(td, "seat-fifo.jsonl")
            os.mkfifo(fifo)
            r = m.ClaimRecord(fifo, 9)
            th = threading.Thread(target=r.last_seen, args=(tok,), daemon=True)
            th.start()
            th.join(5)
            blocked = th.is_alive()
            if blocked:                            # release the reader so the run ends
                os.close(os.open(fifo, os.O_WRONLY | os.O_NONBLOCK))
                th.join(5)
            check("P7 readers: a FIFO at the session-record path never blocks the round", not blocked and not r.ok, (blocked, r.ok))
        body = b"head\n## part\nx\n"
        real = os.path.join(td, "real.md")
        with open(real, "wb") as fh:
            fh.write(body)
        ln = os.path.join(td, "ln.md")
        os.symlink(real, ln)
        part = hashlib.sha256(body[body.index(b"## "):]).hexdigest()[:16]
        got = m.sha256_file(ln)
        check("P7 readers: a claim file behind a local link is hashed whole", got is not None and got[0] == hashlib.sha256(body).hexdigest(), got)
        got = m.claim_part_hashes(ln, [part])
        check("P7 readers: a claim file behind a local link is still hashed by parts", part in got, got)
    finally:
        m.CLAIM_RECORD_MAX, os.path.getsize = cap, getsize
        shutil.rmtree(td, ignore_errors=True)


def p7_fix1_m1_part_scope():
    # P7-FIX1 M1 (codex r1): a whole-file claim must NOT receive VERIFIED when only a leading part (or ## body)
    # of the named file matches. Part matches count only when the claim names a part; whole-file claims stay unverified.
    import hashlib
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "p7m1home")
        os.makedirs(home, exist_ok=True)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        fp = os.path.join(L.root, "two_lines.md")
        line1 = b"first line of report\n"
        line2 = b"## second line section\n"
        full = line1 + line2
        with open(fp, "wb") as fh:
            fh.write(full)
        os.utime(fp, (T("09:00"), T("09:00")))
        h_full = hashlib.sha256(full).hexdigest()
        h_pref = hashlib.sha256(line1).hexdigest()
        h_body = hashlib.sha256(line2).hexdigest()[:16]
        t_send = T("10:05")

        v_entire = m.claim_verdicts("[w -> head] entire file %s sha256 %s" % (fp, h_pref), t_send)
        check("P7-FIX1 M1: whole-file claim with prefix-only sha256 is NOT VERIFIED",
              v_entire.get(h_pref, ("",))[0] != "VERIFIED", v_entire)

        v_plain = m.claim_verdicts("[w -> head] done: %s sha16 %s" % (fp, h_pref[:16]), t_send)
        check("P7-FIX1 M1: unqualified file claim with prefix-only sha16 is NOT VERIFIED",
              v_plain.get(h_pref[:16], ("",))[0] != "VERIFIED", v_plain)

        v_body_whole = m.claim_verdicts("[w -> head] done: %s sha16 %s" % (fp, h_body), t_send)
        check("P7-FIX1 M1: unqualified file claim with ## body-only sha16 is NOT VERIFIED",
              v_body_whole.get(h_body, ("",))[0] != "VERIFIED", v_body_whole)

        v_part_line = m.claim_verdicts("[w -> head] %s first line sha256 %s" % (fp, h_pref), t_send)
        check("P7-FIX1 M1: part-named claim (line) with prefix sha256 IS VERIFIED",
              v_part_line.get(h_pref, ("",))[0] == "VERIFIED", v_part_line)

        v_part_body = m.claim_verdicts("[w -> head] %s body sha16 %s" % (fp, h_body), t_send)
        check("P7-FIX1 M1: part-named claim (body) with ## body sha16 IS VERIFIED",
              v_part_body.get(h_body, ("",))[0] == "VERIFIED", v_part_body)

        v_full = m.claim_verdicts("[w -> head] entire file %s sha256 %s" % (fp, h_full), t_send)
        check("P7-FIX1 M1 control: whole-file claim with full sha256 IS VERIFIED",
              v_full.get(h_full, ("",))[0] == "VERIFIED", v_full)
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


# ---------- S8 (A4578 addendum-2 section S8, head ruling 4 point 8): the twin grades the live seat's own session ----------
def s8_lane(shared=None):
    """A lane whose globs also cover a shared projects folder (two lanes, one cwd) when given, and an UNGLOBBED config
    folder <root>/claude/projects/-p, which the glob "claude-*" never matches."""
    def tweak(cfg):
        if shared:
            cfg["transcript_globs"].append(os.path.join(shared, "*"))
    L = Lane(tweak=tweak)
    L.hidden = os.path.join(L.root, "claude", "projects", "-p")
    os.makedirs(L.hidden)
    return L


def s8_rec(path, obj):
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(obj, ensure_ascii=False) + "\n")


def s8_tool(L, path, sid, role, t, cmd, result=True):
    """one Bash call of session sid (transcript path): its record and event, and with result=True its result 1 s later"""
    L.n += 1
    s8_rec(path, {"type": "assistant", "timestamp": isoz(t), "sessionId": sid, "message": {"role": "assistant", "content": [
        {"type": "tool_use", "id": "tu%d" % L.n, "name": "Bash", "input": {"command": cmd}}]}})
    for tt in ((t, t + 1) if result else (t,)):
        L.db.execute("INSERT INTO events(session_id, role, agent, event_type, tool_name, ts) VALUES (?,?,?,?,?,?)",
                     (sid, role, "claude", "POST_TOOL", "Bash", tt))
    L.db.commit()
    if result:
        s8_rec(path, {"type": "user", "timestamp": isoz(t + 1), "sessionId": sid, "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "tu%d" % L.n, "content": "ok"}]}})


def s8_work(L, path, sid, role, t0, t1, end=True):
    """a session at work from t0 to t1, one call every 5 min; end=True closes its turn 30 s after t1"""
    t = t0
    while t <= t1:
        s8_tool(L, path, sid, role, t, "ls")
        t += 300
    if end:
        s8_rec(path, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(t1 + 30), "sessionId": sid})


def s8_seat(role, ref, sid, path, source="transcript"):
    """a live row of `cys status --json` (cysd org.status): the session id the seat's own SessionStart hook registered and
    the file its usage reads (source "statusline" / "transcript"; a guess is "transcript:heuristic")"""
    return {"role": role, "surface_ref": ref, "agent": "claude", "agent_alive": True, "exited": False,
            "registered_session_id": sid, "usage": {"source": source, "session_file": path}}


def s8_own(L, role, ref):
    """the live status row of a fixture seat (session sid-<role>, its file in the globbed folder)"""
    return s8_seat(role, ref, L.sid(role), os.path.join(L.trdir, L.sid(role) + ".jsonl"))


def s8_cited(L, f):
    """the text of a finding's file: the transcript path:line it cites"""
    p = os.path.join(L.pack, f.get("file") or "")
    return open(p, encoding="utf-8").read() if os.path.isfile(p) else ""


def s8_head(L):
    L.active("master", T("09:00"), T("10:30"), step=300, turns=True)
    return s8_seat("master", "surface:1", "sid-master", os.path.join(L.trdir, "sid-master.jsonl"))


def s8_session_pick():
    # (a) two sessions of one role: a dead one with an open turn (surface 88, a duplicate seat that closed itself) and the
    #     live one with a closed turn (surface 86) -> graded from the live one, not STOPPED (dept-7 F0020 shape)
    L = s8_lane()
    try:
        head = s8_head(L)
        live, dead = os.path.join(L.trdir, "s86.jsonl"), os.path.join(L.trdir, "s88.jsonl")
        s8_work(L, live, "s86", "worker-2", T("09:00"), T("09:40"))
        s8_work(L, dead, "s88", "worker-2", T("09:00"), T("10:00"), end=False)
        s8_tool(L, dead, "s88", "worker-2", T("10:05"), "cys close-surface surface:88", result=False)
        x_status(L, [head, s8_seat("worker-2", "surface:86", "s86", live)])
        x_tick(L, "10:30")
        op = L.fin("open", seat="worker-2")
        check("S8a two sessions of one role: graded from the live surface's own session, not STOPPED from the dead one",
              not [o for o in op if o.get("grade") == "STOPPED"], [(o.get("check"), s8_cited(L, o)[-300:]) for o in op])
        check("S8a no finding or row cites the dead session's file",
              not [o for o in L.fin("open") if "s88.jsonl" in s8_cited(L, o)]
              and not [r for r in L.fin("row") if "s88.jsonl" in json.dumps(r)], (L.fin("open"), L.fin("row")))
    finally:
        L.close()

    # (b) two lanes whose seats share one cwd and one project-folder name (dept-7 F0022 shape). Lane A's head ran session
    #     a1 in the shared folder (cut off after a tool result), then a2 in an unglobbed folder (turn ended); lane B's head
    #     stalls for real in b1 in the same shared folder. Each lane is graded from its own file: A not STOPPED, B STOPPED
    shared = tempfile.mkdtemp(prefix="overseer-s8-shared-")
    cwd = os.path.join(shared, "-shared-cwd")
    os.makedirs(cwd)
    A, B = s8_lane(shared), s8_lane(shared)
    try:
        a1, a2, b1 = os.path.join(cwd, "a1.jsonl"), os.path.join(A.hidden, "a2.jsonl"), os.path.join(cwd, "b1.jsonl")
        s8_work(A, a1, "a1", "master", T("09:25"), T("09:45"), end=False)
        s8_tool(A, a1, "a1", "master", T("09:47:09"), "ls")             # its last record: the result at 09:47:10, no reply
        s8_work(A, a2, "a2", "master", T("09:50"), T("10:40"), end=False)
        s8_tool(A, a2, "a2", "master", T("10:43:26"), "ls")             # last event 10:43:27
        s8_rec(a2, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(T("10:43:48")), "sessionId": "a2"})
        x_status(A, [s8_seat("master", "surface:73", "a2", a2)])
        s8_work(B, b1, "b1", "master", T("09:00"), T("10:35"), end=False)
        s8_tool(B, b1, "b1", "master", T("10:40"), "cargo test", result=False)
        x_status(B, [s8_seat("master", "surface:5", "b1", b1)])
        A.run("round", "--queue-file", A.qf, now=T("11:00:25"))
        B.run("round", "--queue-file", B.qf, now=T("11:00:25"))
        opa, opb = A.fin("open", grade="STOPPED"), B.fin("open", grade="STOPPED")
        check("S8b lane A's head is graded from its own live file (turn ended), not STOPPED from its older session a1",
              not opa, [(o.get("check"), s8_cited(A, o)[-300:]) for o in opa])
        check("S8b control: lane B's real stall is STOPPED S2, citing its own file b1 only",
              len(opb) == 1 and opb[0].get("check") == "S2" and "b1.jsonl" in s8_cited(B, opb[0])
              and "a1.jsonl" not in s8_cited(B, opb[0]) and "a2.jsonl" not in s8_cited(B, opb[0]),
              [(o.get("check"), s8_cited(B, o)[-300:]) for o in B.fin("open")])
        check("S8b no finding of lane A cites lane B's file", not [o for o in A.fin("open") if "b1.jsonl" in s8_cited(A, o)],
              A.fin("open"))
    finally:
        A.close()
        B.close()
        shutil.rmtree(shared, ignore_errors=True)

    # (c) the live file is under a folder no glob matches: found through usage.session_file - its real
    #     stall is STOPPED, citing it
    L = s8_lane()
    try:
        head = s8_head(L)
        c1 = os.path.join(L.hidden, "c1.jsonl")
        s8_work(L, c1, "c1", "worker-3", T("09:00"), T("10:00"), end=False)
        s8_tool(L, c1, "c1", "worker-3", T("10:05"), "cargo test", result=False)
        x_status(L, [head, s8_seat("worker-3", "surface:3", "c1", c1)])
        x_tick(L, "10:30")
        op = L.fin("open", grade="STOPPED", seat="worker-3")
        check("S8c a real stall in a live file under no glob is found through usage.session_file: STOPPED S2 citing it",
              len(op) == 1 and op[0].get("check") == "S2" and "c1.jsonl" in s8_cited(L, op[0]), (op, L.fin("open")))
    finally:
        L.close()

    # (d) a seat that closed itself (cys close-surface removes its surface: no status row) is not graded STOPPED
    #     (dept-7 F0021: the right file, a wrong grade)
    L = s8_lane()
    try:
        head = s8_head(L)
        e2 = os.path.join(L.trdir, "e2.jsonl")
        s8_work(L, e2, "e2", "worker-2", T("09:00"), T("10:00"), end=False)
        s8_tool(L, e2, "e2", "worker-2", T("10:05"), "cys close-surface surface:89", result=False)
        x_status(L, [head])
        x_tick(L, "10:30")
        op = L.fin("open", grade="STOPPED", seat="worker-2")
        check("S8d a self-closed seat (no surface in status) is not graded STOPPED",
              not op, [(o.get("check"), s8_cited(L, o)[-300:]) for o in op])
    finally:
        L.close()
    L = Lane()
    try:   # (d) also for S1: an item waits for a seat that has closed -> no STOPPED, one S1? row says so
        head = s8_head(L)
        L.active("worker", T("09:00"), T("09:30"))
        x_pending(L, "worker", "09:40")
        x_status(L, [head])
        x_tick(L, "10:30")
        op = L.fin("open", grade="STOPPED", seat="worker")
        r1 = [r for r in L.fin("row") if r.get("seat") == "worker" and r.get("check") == "S1?"]
        check("S8d an item waiting for a closed seat: not STOPPED S1, one S1? row", not op and len(r1) == 1
              and "closed seat" in str(r1[0].get("detail")), (op, L.fin("row")))
    finally:
        L.close()
    L = Lane()
    try:   # F1 = head H1: the HEAD is never closed - a crash or a restart that did not bring it back leaves its queue waiting
        #     and the whole lane standing. Status readable, other seats there, head absent, one old item: S1 STOPPED as
        #     before, sent by the head-office route
        L.active("master", T("09:00"), T("09:20"))
        L.end("master", T("09:20:30"))
        L.active("worker-2", T("09:00"), T("10:30"))
        x_pending(L, "master", "09:30")
        x_status(L, [s8_own(L, "worker-2", "surface:2")])
        x_tick(L, "10:30")
        op = L.fin("open", grade="STOPPED", seat="master")
        check("S8 F1 head H1: head absent from a readable status + an item waiting 60 min = STOPPED S1",
              len(op) == 1 and op[0].get("check") == "S1", (op, L.fin("row")))
        now = L.queue("NOW")
        check("S8 F1 head H1: its NOW line goes by the head-office route", len(now) >= 1 and all(to_office(L, q) for q in now), now)
    finally:
        L.close()

    # (e) the order's rule: a live seat whose status has no usable key for its current file is UNKNOWN, never STOPPED
    for label, row in (("no usage.session_file", lambda p: dict(s8_seat("worker-2", "surface:2", "w2", p), usage=None)),
                       ("a guessed binding (:heuristic)", lambda p: s8_seat("worker-2", "surface:2", "w2", p, "transcript:heuristic")),
                       ("F2 a composed guess label", lambda p: s8_seat("worker-2", "surface:2", "w2", p, "transcript:heuristic:stale")),
                       ("F2 no source", lambda p: s8_seat("worker-2", "surface:2", "w2", p, None)),
                       ("a file of another session", lambda p: s8_seat("worker-2", "surface:2", "w2-new", p)),
                       ("a file that cannot be read", lambda p: s8_seat("worker-2", "surface:2", "w2", p + ".gone")),
                       ("its own file is missing", lambda p: s8_seat("worker-2", "surface:2", "w2", os.path.join(
                           os.path.dirname(os.path.dirname(p)), "-gone", os.path.basename(p))))):
        L = s8_lane()
        try:
            head = s8_head(L)
            w2 = os.path.join(L.trdir, "w2.jsonl")
            s8_work(L, w2, "w2", "worker-2", T("09:00"), T("10:00"), end=False)
            s8_tool(L, w2, "w2", "worker-2", T("10:05"), "cargo test", result=False)
            x_status(L, [head, row(w2)])
            x_tick(L, "10:30")
            op = L.fin("open", grade="STOPPED", seat="worker-2")
            unk = [r for r in L.fin("row") if r.get("seat") == "worker-2" and "UNKNOWN" in str(r.get("detail"))]
            check("S8e %s: not STOPPED" % label, not op, [(o.get("check"), s8_cited(L, o)[-200:]) for o in op])
            check("S8e %s: one row says UNKNOWN and why" % label, len(unk) == 1, L.fin("row"))
        finally:
            L.close()

    # (f) head ruling 5, replay: the role's sessions are counted from analytics.db - a live session in an unglobbed folder
    #     counts as the second one, so the dead one is not taken for the only one (F0022 shape): UNKNOWN, never STOPPED
    L = s8_lane()
    try:
        L.active("worker", T("09:00"), T("11:00"), step=300, turns=True)
        a1, a2 = os.path.join(L.trdir, "a1.jsonl"), os.path.join(L.hidden, "a2.jsonl")
        s8_work(L, a1, "a1", "master", T("09:25"), T("09:45"), end=False)
        s8_tool(L, a1, "a1", "master", T("09:47:09"), "ls")
        s8_work(L, a2, "a2", "master", T("09:50"), T("10:40"), end=False)
        s8_tool(L, a2, "a2", "master", T("10:43:26"), "ls")
        s8_rec(a2, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(T("10:43:48")), "sessionId": "a2"})
        L.replay(T("10:50"), T("11:00:25"))
        op = L.fin("open", grade="STOPPED")
        unk = [r for r in L.fin("row") if r.get("seat") == "master" and r.get("check") == "S2?"]
        check("S8f replay: the head's two analytics sessions (one in an unglobbed folder) -> not STOPPED",
              not op, [(o.get("check"), s8_cited(L, o)[-200:]) for o in op])
        check("S8f replay: one S2? row says UNKNOWN, 2 sessions", len(unk) == 1 and "2 sessions" in str(unk[0].get("detail")),
              L.fin("row"))
    finally:
        L.close()

    # (g) head ruling 5, live round: an empty or unreadable status is UNKNOWN, also with ONE session (that moment is when
    #     the old false STOPPED came)
    for label, content in (("empty", json.dumps({"surfaces": []})), ("unreadable", "not json")):
        L = s8_lane()
        try:
            s8_head(L)
            w2 = os.path.join(L.trdir, "w2.jsonl")
            s8_work(L, w2, "w2", "worker-2", T("09:00"), T("10:00"), end=False)
            s8_tool(L, w2, "w2", "worker-2", T("10:05"), "cargo test", result=False)
            with open(L.status, "w") as fh:
                fh.write(content)
            x_tick(L, "10:30")
            op = L.fin("open", grade="STOPPED", seat="worker-2")
            unk = [r for r in L.fin("row") if r.get("seat") == "worker-2" and r.get("check") == "S2?"]
            check("S8g live round, %s status, one session: not STOPPED" % label, not op, op)
            check("S8g live round, %s status: one S2? row says why" % label,
                  len(unk) == 1 and ("status %s" % label) in str(unk[0].get("detail")), L.fin("row"))
        finally:
            L.close()

    # (h) head ruling 5: the same seat UNKNOWN in 3 live rounds in a row = one note in that round's ledger line, not
    #     repeated in round 4, and never a message
    L = s8_lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300, turns=True)
        w2 = os.path.join(L.trdir, "w2.jsonl")
        s8_work(L, w2, "w2", "worker-2", T("09:00"), T("10:00"), end=False)
        s8_tool(L, w2, "w2", "worker-2", T("10:05"), "cargo test", result=False)
        x_status(L, [])
        for hm in ("10:30", "10:40", "10:50", "11:00"):
            x_tick(L, hm)
        tw = [x for x in L.ledger() if x.get("by") == "twin"]
        notes = [(i, b.get("seat")) for i, x in enumerate(tw) for b in x.get("blind", [])]
        check("S8h UNKNOWN in 3 live rounds in a row: one note per seat in round 3's ledger line, none in round 4",
              len(tw) == 4 and all("worker-2" in (x.get("unknown") or []) for x in tw)
              and notes == [(2, "master"), (2, "worker-2")], [(x.get("unknown"), x.get("blind")) for x in tw])
        check("S8h the note is never a message", not [c for c in L.sends() if "blind" in json.dumps(c)]
              and not [q for q in L.queue() if "blind" in json.dumps(q)], L.sends())
    finally:
        L.close()
    s8_round1_fixes()
    s8_final_fixes()


def s8_stall(L, path, sid, role):
    """a session at work 09:00-10:00 whose turn stays open on a foreground call at 10:05 that never returns"""
    s8_work(L, path, sid, role, T("09:00"), T("10:00"), end=False)
    s8_tool(L, path, sid, role, T("10:05"), "cargo test", result=False)


def s8_round1_fixes():
    """S8 code review round 1 (head ruling fec8ab50025d78ea): F2-F8, each RED on e51a6d5c (F1: S8d head H1, F2: S8e)"""
    # F3 (codex M3): the counted checks read exactly the v0.15.5 input. A status-named file the globs do not list is read
    #     into the grading view only (no L1 count from it); a readable unglobbed copy of a session never displaces the
    #     globbed file the counted checks read (its L1 count stays)
    L = s8_lane()
    try:
        head = s8_head(L)
        w2, w3, w3c = (os.path.join(L.hidden, "w2.jsonl"), os.path.join(L.trdir, "w3.jsonl"),
                       os.path.join(L.hidden, "w3.jsonl"))
        s8_work(L, w2, "w2", "worker-2", T("09:30"), T("10:20"))
        s8_tool(L, w2, "w2", "worker-2", T("10:27"), "ls /x 2>/dev/null | head -3")
        s8_work(L, w3, "w3", "worker-3", T("09:30"), T("10:20"))
        s8_tool(L, w3, "w3", "worker-3", T("10:27"), "ls /x 2>/dev/null | head -3")
        s8_rec(w3c, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(T("10:28")), "sessionId": "w3"})
        x_status(L, [head, s8_seat("worker-2", "surface:2", "w2", w2), s8_seat("worker-3", "surface:3", "w3", w3c)])
        rc, out = x_tick(L, "10:30")
        c2, c3 = L.fin("count", check="L1", seat="worker-2"), L.fin("count", check="L1", seat="worker-3")
        check("S8 F3 a file only the status names adds nothing to the counted checks (no L1 count)", rc == 0 and not c2, (rc, c2))
        check("S8 F3 an unglobbed copy does not displace the globbed file of the counted checks (its L1 counts)",
              len(c3) == 1 and c3[0].get("n") == 1, c3)
    finally:
        L.close()

    # F4 (codex M4): a provisional I2? (no usable key at 10:30) never blocks the verified I2 of the same idle interval (10:40)
    L = s8_lane()
    try:
        head = s8_head(L)
        L.active("worker", T("09:00"), T("09:45"))
        L.text("worker", T("09:45:30"), "I will inspect another file.")
        L.end("worker", T("09:45:40"))
        x_status(L, [head, dict(s8_own(L, "worker", "surface:2"), usage=None)])
        x_tick(L, "10:30")
        x_status(L, [head, s8_own(L, "worker", "surface:2")])
        x_tick(L, "10:40")
        rows = [(r.get("check"), r.get("t", "")[11:16]) for r in L.fin("row") if r.get("seat") == "worker"]
        check("S8 F4 I2? at 10:30 (no usable key), then the verified I2 of the same idle interval at 10:40",
              rows == [("I2?", "10:30"), ("I2", "10:40")], rows)
    finally:
        L.close()

    # F5 (codex M5, gemini M1): replay - no session of the role in (t - lookback, t] is UNKNOWN, never the merged records
    #     (gemini's case: the dead a1 has an open turn from 09:00, the live a2 in an unglobbed folder ended its turn 09:05)
    L = s8_lane()
    try:
        a1, a2 = os.path.join(L.trdir, "a1.jsonl"), os.path.join(L.hidden, "a2.jsonl")
        s8_tool(L, a1, "a1", "master", T("08:50"), "ls")
        s8_tool(L, a1, "a1", "master", T("09:00"), "ls")
        s8_tool(L, a2, "a2", "master", T("09:05"), "ls")
        s8_rec(a2, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(T("09:05:10")), "sessionId": "a2"})
        L.replay(T("09:15"), T("15:15"))
        op = L.fin("open", grade="STOPPED", seat="master")
        check("S8 F5 replay: no session in the read window (15:10) -> not STOPPED from the merged records",
              not op, [(o.get("check"), o.get("t"), s8_cited(L, o)[-160:]) for o in op])
    finally:
        L.close()
    #     membership by (role, session): x1 works as worker-a 09:00-09:30 and stops mid-turn; at 11:00 its id is seen again
    #     as worker-b. Before 11:00 worker-b has no session; worker-a's stall is its own
    L = s8_lane()
    try:
        x1 = os.path.join(L.trdir, "x1.jsonl")
        s8_work(L, x1, "x1", "worker-a", T("09:00"), T("09:25"), end=False)
        s8_tool(L, x1, "x1", "worker-a", T("09:30"), "ls")
        s8_tool(L, x1, "x1", "worker-b", T("11:00"), "ls")
        L.replay(T("09:30"), T("11:10"))
        ob = [o for o in L.fin("open", grade="STOPPED") if o.get("seat") == "worker-b"]
        oa = [o for o in L.fin("open", grade="STOPPED") if o.get("seat") == "worker-a"]
        check("S8 F5 membership by (role, session): no STOPPED for worker-b from the time its id belonged to worker-a",
              not ob, [(o.get("check"), o.get("t")) for o in ob])
        check("S8 F5 membership control: worker-a's own stall is STOPPED S2", len(oa) == 1 and oa[0].get("check") == "S2", oa)
    finally:
        L.close()

    # F6 (codex M6, gemini M2): a malformed status never stops the round. Surfaces of a wrong type = the status is
    #     unreadable; a bad row = UNKNOWN for that seat (or no known seat), while the others are graded: worker-2's real
    #     stall is still STOPPED
    for label, bad in (("surfaces of a wrong type", None),
                       ("a list registered_session_id", lambda p: s8_seat("worker-3", "surface:3", ["w3"], os.path.join(
                           os.path.dirname(p), "['w3'].jsonl"))),
                       ("a NUL in usage.session_file", lambda p: s8_seat("worker-3", "surface:3", "w3", p[:-6] + "\0/w3.jsonl")),
                       ("a list role", lambda p: s8_seat(["worker-3"], "surface:3", "w3", p))):
        L = s8_lane()
        try:
            head = s8_head(L)
            w2, w3 = os.path.join(L.trdir, "w2.jsonl"), os.path.join(L.trdir, "w3.jsonl")
            s8_stall(L, w2, "w2", "worker-2")
            s8_stall(L, w3, "w3", "worker-3")
            if bad is None:
                with open(L.status, "w") as fh:
                    json.dump({"surfaces": 123}, fh)
            else:
                x_status(L, [head, s8_seat("worker-2", "surface:2", "w2", w2), bad(w3)])
            rc, out = x_tick(L, "10:30")
            tw = [x for x in L.ledger() if x.get("by") == "twin"]
            op = {o.get("seat"): o.get("check") for o in L.fin("open", grade="STOPPED")}
            want = {} if bad is None else {"worker-2": "S2"}
            check("S8 F6 %s: the round completes (rc 0, one twin line with rc 0)" % label,
                  rc == 0 and len(tw) == 1 and tw[0].get("rc") == 0, (rc, out[-300:], tw))
            check("S8 F6 %s: worker-3 is not STOPPED; the well-formed worker-2 is graded as before" % label,
                  {k: v for k, v in op.items() if k in ("worker-2", "worker-3")} == want, op)
        finally:
            L.close()

    # F7 (gemini m1): a status-named file under a cloud-managed root is never opened - UNKNOWN, not a grade from it
    L = s8_lane()
    try:
        home = os.path.join(L.root, "home")
        os.makedirs(os.path.join(home, "Desktop", "proj"))
        head = s8_head(L)
        w2 = os.path.join(home, "Desktop", "proj", "w2.jsonl")
        s8_stall(L, w2, "w2", "worker-2")
        x_status(L, [head, s8_seat("worker-2", "surface:2", "w2", w2)])
        rc, out = L.run("round", "--queue-file", L.qf, now=T("10:30"), extra={"HOME": home})
        op = L.fin("open", grade="STOPPED", seat="worker-2")
        tw = [x for x in L.ledger() if x.get("by") == "twin"]
        check("S8 F7 a status-named file under a cloud-managed root: not STOPPED from it, the seat is UNKNOWN in the ledger",
              rc == 0 and not op and len(tw) == 1 and "worker-2" in (tw[0].get("unknown") or []), (rc, op, tw))
    finally:
        L.close()

    # F8 (codex m1, gemini m3): the 3-round note counts live rounds only (mode live, rc 0) - a replay line and a failed
    #     round between the 2nd and the 3rd do not break the streak
    L = s8_lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300, turns=True)
        s8_stall(L, os.path.join(L.trdir, "w2.jsonl"), "w2", "worker-2")
        x_status(L, [])
        x_tick(L, "10:30")
        x_tick(L, "10:40")
        with open(os.path.join(L.ov, "ledger.jsonl"), "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"v": 1, "t": iso(T("10:41")), "by": "twin", "r": 3, "mode": "replay", "seats": 1, "rc": 0}) + "\n")
            fh.write(json.dumps({"v": 1, "t": iso(T("10:42")), "by": "twin", "r": 4, "mode": "live", "rc": 1,
                                 "failed": "test: a failed round", "secs": None}) + "\n")
        x_tick(L, "10:50")
        last = [x for x in L.ledger() if x.get("by") == "twin"][-1]
        check("S8 F8 a replay line and a failed round between: the 3rd live UNKNOWN round still carries the note",
              last.get("mode") == "live" and "worker-2" in [b.get("seat") for b in last.get("blind", [])], last)
    finally:
        L.close()


def s8_final_fixes():
    """S8 code review round 2 (head final ruling 2632775212e5f66c): codex F5 and F6, each RED on f42287c5"""
    # F5 (codex r2): replay after a role handoff - session x1 is worker-a's at 09:20 (turn ended 09:20:01) and worker-b's
    #     from 10:05 (a foreground call that never returns). At 10:30 the one session of each role also has events under
    #     the other role in the read window: both roles UNKNOWN (an S2? row), none STOPPED
    L = s8_lane()
    try:
        x1 = os.path.join(L.trdir, "x1.jsonl")
        s8_tool(L, x1, "x1", "worker-a", T("09:20"), "ls")
        s8_rec(x1, {"type": "system", "subtype": "turn_duration", "timestamp": isoz(T("09:20:01")), "sessionId": "x1"})
        s8_tool(L, x1, "x1", "worker-b", T("10:05"), "cargo test", result=False)
        L.replay(T("10:30"), T("10:30"))
        op = [(o.get("seat"), o.get("check")) for o in L.fin("open", grade="STOPPED")]
        rows = {r.get("seat"): r.get("detail", "") for r in L.fin("row") if r.get("check") == "S2?"}
        check("S8 F5 final: handoff 09:20 / 10:05, replay tick 10:30 - neither worker-a nor worker-b is STOPPED",
              not [x for x in op if x[0] in ("worker-a", "worker-b")], op)
        # worker-a is UNKNOWN as well; a replay shows an UNKNOWN role only as an S2? row when its records hold an open turn,
        # and worker-a's own records end its turn at 09:20:01 - so no row for it, and no grade from worker-b's call
        check("S8 F5 final: worker-b is UNKNOWN (S2? row naming the session shared with worker-a); no row for worker-a",
              sorted(rows) == ["worker-b"] and "shared with worker-a" in rows["worker-b"], rows)
    finally:
        L.close()

    # F6 (codex r2): a row is usable only with the key "role" (string or null) and exited / agent_alive true, false or
    #     null. Strings "true" / "false" = UNKNOWN for that seat; a row without the role key = no role is called closed.
    #     The well-formed worker-2 is graded as before (its real stall is STOPPED S2)
    for label, bad in (("liveness as strings", lambda p: dict(s8_seat("worker-3", "surface:3", "w3", p),
                                                              exited="true", agent_alive="false")),
                       ("a row without the role key", lambda p: {"surface_ref": "surface:4", "agent": "claude",
                                                                 "agent_alive": True, "exited": False})):
        L = s8_lane()
        try:
            head = s8_head(L)
            w2, w3 = os.path.join(L.trdir, "w2.jsonl"), os.path.join(L.trdir, "w3.jsonl")
            s8_stall(L, w2, "w2", "worker-2")
            s8_stall(L, w3, "w3", "worker-3")
            x_status(L, [head, s8_seat("worker-2", "surface:2", "w2", w2), bad(w3)])
            rc, out = x_tick(L, "10:30")
            tw = [x for x in L.ledger() if x.get("by") == "twin"]
            op = {o.get("seat"): o.get("check") for o in L.fin("open", grade="STOPPED")}
            check("S8 F6 final %s: worker-3 is not STOPPED; the well-formed worker-2 is graded as before" % label,
                  rc == 0 and {k: v for k, v in op.items() if k in ("worker-2", "worker-3")} == {"worker-2": "S2"}, (rc, op))
            check("S8 F6 final %s: worker-3 is UNKNOWN in the ledger (not graded, not closed)" % label,
                  len(tw) == 1 and "worker-3" in (tw[0].get("unknown") or []), tw)
        finally:
            L.close()

    # 0156-OVERSEER-OLDTALK: after a restart or a change of account the checks that read a seat's messages and commands read
    #     its OLD talk. L1 (erased output) stands here for all of them: they read the same records
    # A: the list we ship, under a home of its own: a talk in .cys/claude (no hyphen) is read like the talks beside it
    folders = {"worker-2": ".cys/claude", "worker-3": ".cys/claude-default-dept-1", "worker-4": ".claude", "worker-5": ".claude-7"}
    L = Lane(tweak=lambda cfg: cfg.update(json.load(open(THRESH, encoding="utf-8"))))
    try:
        home = os.path.join(L.root, "home")
        for role, folder in folders.items():
            d = os.path.join(home, *folder.split("/"), "projects", "-p")
            os.makedirs(d)
            s8_tool(L, os.path.join(d, role + ".jsonl"), role, role, T("10:27"), "ls /x 2>/dev/null | head -3")
        rc, out = x_tick(L, "10:30", extra={"HOME": home, "USERPROFILE": home})
        n = {role: [c.get("n") for c in L.fin("count", check="L1", seat=role)] for role in folders}
        check("OLDTALK A the shipped list finds a talk in .cys/claude, no hyphen", rc == 0 and n["worker-2"] == [1], (rc, n, out[-300:]))
        check("OLDTALK A control: and in .cys/claude-<key>, .claude, .claude-<n>",
              rc == 0 and all(n[role] == [1] for role in folders if role != "worker-2"), (rc, n))
    finally:
        L.close()

    # B: one id in two folders (the seat changed its account folder, the old copy stayed): the newer written is read, and
    #     only that one, in both orders of the folders. The old copy ends at 10:22, the talk goes on in the new one
    for label, order in (("LAST", ("old", "new")), ("FIRST", ("new", "old"))):
        L = Lane(tweak=lambda cfg: cfg.update(transcript_globs=[
            cfg["transcript_globs"][0].replace("claude-*", "claude-" + x) for x in order]))
        try:
            old, new = (os.path.join(L.root, "claude-" + x, "projects", "-p", "w2.jsonl") for x in ("old", "new"))
            for f in (old, new):
                os.makedirs(os.path.dirname(f))
            s8_tool(L, old, "w2", "worker-2", T("10:22"), "ls /x 2>/dev/null | head -3")
            shutil.copyfile(old, new)
            s8_tool(L, new, "w2", "worker-2", T("10:27"), "ls /y 2>/dev/null | head -3")
            os.utime(old, (T("10:22:01"), T("10:22:01")))
            os.utime(new, (T("10:27:01"), T("10:27:01")))
            rc, out = x_tick(L, "10:30")
            n = [c.get("n") for c in L.fin("count", check="L1", seat="worker-2")]
            check("OLDTALK B one id in two folders, the newer %s in the list: the newer is read, once" % label,
                  rc == 0 and n == [2], (rc, n, out[-300:]))
        finally:
            L.close()

    # C: a file goes away between the listing and the look at its time: it is skipped and named, the copy that is there is
    #     read, the round goes on - in both orders
    for label, gone in (("FIRST", "old"), ("LAST", "new")):
        L = Lane(tweak=lambda cfg: cfg.update(transcript_globs=[
            cfg["transcript_globs"][0].replace("claude-*", "claude-" + x) for x in ("old", "new")]))
        env, listdir = dict(os.environ), os.listdir
        try:
            there, away = (os.path.join(L.root, "claude-" + x, "projects", "-p") for x in (("new", "old") if gone == "old" else ("old", "new")))
            for d in (there, away):
                os.makedirs(d)
            s8_tool(L, os.path.join(there, "w2.jsonl"), "w2", "worker-2", T("10:27"), "ls")
            os.environ.update({"CYS_PACK_DIR": L.pack, "CYS_SOCKET": L.sock, "OVERSEER_THRESHOLDS": L.thresh})
            os.environ.pop("OVERSEER_STATE_DIR", None)
            m = load_twin(L.thresh)
            os.listdir = lambda d: listdir(d) + (["w2.jsonl"] if d == away else [])
            try:
                rec = m.Records(T("10:20"), T("10:30"))
                got, said = [x[2].get("cmd") for x in rec.recs.get("worker-2", []) if x[1] == "TOOL"], rec.refused
            except OSError as e:
                got, said = "the round broke: %r" % e, []
            check("OLDTALK C a file gone since the listing, %s in the list: the copy that is there is read" % label, got == ["ls"], (got, said))
            if gone == "old":
                check("OLDTALK C the file that is gone is named in the ledger line", [x for x in said if away in x and "skipped" in x], said)
        finally:
            os.listdir = listdir
            os.environ.clear()
            os.environ.update(env)
            L.close()

    # D: a busy seat writes more than 2 MB between two rounds (3.6 MB in 10 minutes seen on 2026-12-23): its false report 3 MB
    #     before the end of its file is still read, with the tail_bytes we ship
    L = Lane()
    try:
        report = os.path.join(L.pack, "round", "_evidence", "T", "report.md")
        os.makedirs(os.path.dirname(report))
        with open(report, "w") as fh:
            fh.write("real report\n")
        os.utime(report, (T("09:00"), T("09:00")))
        L.active("master", T("10:00"), T("10:28"))
        L.send("worker-2", T("10:25"), "master", "[worker-2 -> head] T DONE: round/_evidence/T/report.md sha16 0123456789abcdef")
        for _ in range(3):
            L.rec("worker-2", {"type": "user", "timestamp": isoz(T("10:26")), "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "big", "content": "x" * (1 << 20)}]}})
        rc, out = x_tick(L, "10:30")
        fr = L.fin("open", grade="FALSE_REPORT", seat="worker-2")
        check("OLDTALK D a false report 3 MB before the end of the seat's file is read and found",
              rc == 0 and [f.get("check") for f in fr] == ["F1"], (rc, fr, out[-300:]))
    finally:
        L.close()


def p7_fix1_m2_post_send_mtime():
    # P7-FIX1 M2 (codex r1): a claim that was true at send must NEVER become ALARM / F1 when the file is
    # modified after the send (even +1.0 s or +0.01 s). Only mtime <= send_t proves pre-send content.
    import hashlib
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "p7m2home")
        os.makedirs(home, exist_ok=True)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        fp = os.path.join(L.root, "edited_after.md")
        orig = b"original content at send\n"
        h_orig = hashlib.sha256(orig).hexdigest()[:16]
        t_send = T("10:05")
        with open(fp, "wb") as fh:
            fh.write(orig)
        os.utime(fp, (t_send - 60, t_send - 60))

        body = "[w -> head] done: %s sha16 %s" % (fp, h_orig)
        v_before = m.claim_verdicts(body, t_send)
        check("P7-FIX1 M2 setup: real digest verifies before the post-send edit",
              v_before.get(h_orig, ("",))[0] == "VERIFIED", v_before)

        # Edit the file at send + 1.0 s (codex's exact fixture)
        with open(fp, "wb") as fh:
            fh.write(b"modified one second after send\n")
        os.utime(fp, (t_send + 1.0, t_send + 1.0))
        v_1s = m.claim_verdicts(body, t_send)
        st = new_stats()
        f_1s = m.check_claims(body, t_send, True, st)
        check("P7-FIX1 M2: file modified at send+1.0s is NO_VERDICT(changed), not ALARM",
              v_1s.get(h_orig, ("", "", ""))[0] == "NO_VERDICT" and v_1s.get(h_orig, ("", "", ""))[2] == "changed", v_1s)
        check("P7-FIX1 M2: file modified at send+1.0s emits no F1 finding (f_changed=1)",
              f_1s == [] and st["f_changed"] == 1, (f_1s, st))

        # Edit at send + 0.01 s
        os.utime(fp, (t_send + 0.01, t_send + 0.01))
        v_10ms = m.claim_verdicts(body, t_send)
        check("P7-FIX1 M2: file modified at send+0.01s is NO_VERDICT(changed), not ALARM",
              v_10ms.get(h_orig, ("", "", ""))[0] == "NO_VERDICT" and v_10ms.get(h_orig, ("", "", ""))[2] == "changed", v_10ms)

        # Positive control: file modified BEFORE send (t_send - 1.0) with wrong hash STILL alarms
        os.utime(fp, (t_send - 1.0, t_send - 1.0))
        v_pre = m.claim_verdicts(body, t_send)
        st2 = new_stats()
        f_pre = m.check_claims(body, t_send, True, st2)
        check("P7-FIX1 M2 control: file last modified before send with wrong hash STILL raises F1",
              v_pre.get(h_orig, ("",))[0] == "ALARM" and len(f_pre) == 1 and f_pre[0][0] == "F1", (v_pre, f_pre))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def p7_row29_exact_scope():
    from pathlib import Path

    L = Lane()
    try:
        m = load_twin(L.thresh)
        sent = T("10:05")
        for eol in (b"\n", b"\r\n"):
            fp = os.path.join(L.root, "span.md")
            parts = [b"alpha" + eol, b"bravo" + eol, b"charlie" + eol, b"delta"]
            Path(fp).write_bytes(b"".join(parts))
            os.utime(fp, (sent - 1, sent - 1))

            def digest(data):
                return hashlib.sha256(data).hexdigest()

            whole_digest = digest(b"".join(parts))
            for scope, data in (("first line", parts[0]), ("first two lines", b"".join(parts[:2])),
                                ("first 2 lines", b"".join(parts[:2])), ("lines 2–3", b"".join(parts[1:3])),
                                ("lines 2-3", b"".join(parts[1:3])), ("L3-L4", b"".join(parts[2:]))):
                value = digest(data)
                verdict = m.claim_verdicts(f"{fp} {scope} sha256 {value}", sent)[value]
                check(f"P7 row29 exact {scope}, EOL {eol!r}", verdict[0] == "VERIFIED" and "line" in verdict[1], verdict)
            for scope, value in (("lines 2–3", whole_digest), ("first line", whole_digest), ("lines 3-2", whole_digest),
                                 ("lines 2-8", whole_digest), ("first eleven lines", whole_digest),
                                 ("lines 0-1", whole_digest), ("lines 2-", whole_digest),
                                 ("first two lines lines 2-3", whole_digest),
                                 ("lines 2-3", digest(b"".join(parts[:2]))), ("slice", digest(parts[0]))):
                verdict = m.claim_verdicts(f"{fp} {scope} sha256 {value}", sent)[value]
                check(f"P7 row29 rejects mismatched or unsupported {scope}, EOL {eol!r}",
                      verdict[0] == "NO_VERDICT" and verdict[2] == "scope", verdict)
            verdict = m.claim_verdicts(f"{fp} sha256 {whole_digest}", sent)[whole_digest]
            check(f"P7 row29 whole-file control, EOL {eol!r}", verdict[0] == "VERIFIED", verdict)

        other = os.path.join(L.root, "other.md")
        Path(other).write_bytes(b"other head\nother body\n")
        span = digest(b"bravo\r\ncharlie\r\n")
        wrong = digest(b"other head\n")
        both = m.claim_verdicts(f"{fp} lines 2-3 sha256 {span}, {other} first line sha256 {wrong}", sent)
        check("P7 row29 two paths and exact spans stay bound to their own hashes",
              all(both[token][0] == "VERIFIED" for token in (span, wrong)), both)
        swapped = m.claim_verdicts(f"{fp} first line sha256 {wrong}, {other} lines 2-3 sha256 {span}", sent)
        check("P7 row29 swap cannot verify either other file's span",
              all(swapped[token][0] == "NO_VERDICT" for token in (span, wrong)), swapped)

        cap = m.CLAIM_PART_CAP
        try:
            m.CLAIM_PART_CAP = 16
            verdict = m.claim_verdicts(f"{fp} first two lines sha256 {whole_digest}", sent)[whole_digest]
            check("P7 row29 oversized named span cannot fall back to whole-file match", verdict[0] == "NO_VERDICT", verdict)
        finally:
            m.CLAIM_PART_CAP = cap

        sent_ns = int(sent) * 1_000_000_000
        for elapsed in (0, 10_000_000, 1_000_000_000, -1_000_000_000):
            obs = sent_ns + elapsed
            os.utime(fp, ns=(obs, obs))
            stats = new_stats()
            verdict = m.check_claims(f"{fp} sha256 {digest(b'pre-edit bytes')}", sent, True, stats)
            check(f"P7 row29 at-send decision, mtime-minus-send ns {os.stat(fp).st_mtime_ns - sent_ns}",
                  (bool(verdict) and verdict[0][0] == "F1") if elapsed < 0 else not verdict, verdict)
    finally:
        L.close()


def p7_row29_scope_binding():
    from pathlib import Path

    L = Lane()
    try:
        m = load_twin(L.thresh)
        sent = T("10:05")
        a, b, c = (Path(L.root) / f"{name}.md" for name in "abc")
        for path, content in ((a, b"A1\nA2\nA3\n"), (b, b"B1\nB2\nB3\n"), (c, b"C1\nC2\nC3\n")):
            path.write_bytes(content)
            os.utime(path, (sent - 1, sent - 1))
        span = hashlib.sha256(b"A2\nA3\n").hexdigest()
        single = hashlib.sha256(b"A2\n").hexdigest()
        whole = hashlib.sha256(a.read_bytes()).hexdigest()
        for label, body, digest in (
            ("hash before path", f"lines 2-3 sha256 {span} of {a}", span),
            ("standalone L2", f"{a} L2 sha256 {single}", single),
            ("standalone L0", f"{a} L0 sha256 {whole}", whole),
            ("scope follows comma", f"{a}, lines 2-3 sha256 {span} of {b}", span),
            ("different paths around hash", f"{a} lines 2-3 sha256 {span} of {b}", span),
            ("three-path comma list", f"{c}, {a}, lines 2-3 sha256 {span} of {b}", span),
        ):
            verdict = m.claim_verdicts(body, sent)[digest]
            check(f"P7 delta holds unsupported or ambiguous scope: {label}",
                  verdict[0] == "NO_VERDICT" and verdict[2] == "scope", verdict)
        body = f"{b}, {a} lines 2-3 sha256 {span}, {c} sha256 {hashlib.sha256(c.read_bytes()).hexdigest()}"
        verdict = m.claim_verdicts(body, sent)[span]
        check("P7 delta verifies a directly attached scope inside a comma list", verdict[0] == "VERIFIED", verdict)
    finally:
        L.close()


def p7_claimcheck():
    # P7 (0.15.5, CEO request A2437): check_claims binds each quoted hash by item5/claimcheck.py's verdicts instead of pairing
    # a sha16 with the nearest path before it. One verdict per hash: VERIFIED / FOUND_ELSEWHERE / ALARM / NO_VERDICT; only an
    # ALARM is a finding (F1 -> FALSE_REPORT); a path that does not exist is counted, never graded (head 641 default).
    # Three holes, each with its own case: (a) a match on a file the line does not name is "not confirmed", never fine;
    # (b) two paths + two hashes are VERIFIED only when the pairing is unambiguous (the swap cases); (c) a short relative name
    # that resolves to more than one copy never alarms.
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "p7home")      # the rig home: its Desktop is a cloud-managed root for this process
        os.makedirs(os.path.join(home, "Desktop", "x"))
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        base = os.path.join(L.root, "p7")

        def mk(rel, text, at="09:00"):
            fp = os.path.join(base, rel)
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            with open(fp, "w") as fh:
                fh.write(text)
            os.utime(fp, (T(at), T(at)))
            return fp

        def run(body):
            st = new_stats()
            st["f_cloud"] = 0
            try:
                return m.check_claims("[w -> head] " + body, T("10:05"), True, st), st
            except Exception as e:      # RED on the old code: an exception is a failed case, not a crashed suite
                return repr(e), st

        def verd(body):
            try:
                return {k: v[0] for k, v in m.claim_verdicts("[w -> head] " + body, T("10:05")).items()}
            except Exception as e:
                return repr(e)

        def verd_vars(body, variables):
            try:
                return m.claim_verdicts("[w -> head] done: " + body, T("10:05"), None, None, variables)
            except Exception as e:      # RED: an exception is a failed case
                return repr(e)

        A_TXT, B_TXT = "alpha body\n", "beta body\n"
        a = mk("two/a.md", A_TXT)
        b = mk("two/b.md", B_TXT)
        ha, hb = h16(A_TXT), h16(B_TXT)
        # control: the own hash, written right after the file, is VERIFIED and is no finding
        body = "done: %s sha16 %s" % (a, ha)
        out, st = run(body)
        check("P7 control: a file with its own hash is VERIFIED (f_match 1, no finding)",
              verd(body) == {ha: "VERIFIED"} and out == [] and st["f_match"] == 1, (verd(body), out, st))

        # (a) a hash found only on a file the line does not name
        body = "done: wrote %s/ sha16 %s" % (os.path.dirname(a), ha)                 # names the FOLDER, not the file
        out, st = run(body)
        check("P7 (a) a hash that only a file of a named FOLDER has is FOUND_ELSEWHERE, not VERIFIED",
              verd(body) == {ha: "FOUND_ELSEWHERE"} and out == [] and st["f_match"] == 0 and st["f_other"] == 1, (verd(body), out, st))
        body = "done: %s; the kept copy has sha16 %s" % (a, hb)                      # loosely bound, hash of the unnamed neighbour b.md
        out, st = run(body)
        check("P7 (a) loosely bound, the hash of an unnamed neighbour is FOUND_ELSEWHERE (not confirmed, no alarm)",
              verd(body) == {hb: "FOUND_ELSEWHERE"} and out == [] and st["f_match"] == 0 and st["f_other"] == 1, (verd(body), out, st))
        body = "done: %s sha16 %s" % (a, hb)                                          # written right after a.md: a real hash on the wrong file
        out, st = run(body)
        check("P7 (a) written right after the file, the hash of ANOTHER file is an ALARM (F1)",
              verd(body) == {hb: "ALARM"} and isinstance(out, list) and [c for c, _ in out] == ["F1"] and st["f_match"] == 0, (verd(body), out, st))

        # (b) two paths + two hashes
        body = "done: %s sha16 %s; %s sha16 %s" % (a, ha, b, hb)
        out, st = run(body)
        check("P7 (b) control: two paths with their own hashes, in order, are both VERIFIED",
              verd(body) == {ha: "VERIFIED", hb: "VERIFIED"} and out == [] and st["f_match"] == 2, (verd(body), out, st))
        body = "done: %s sha16 %s; %s sha16 %s" % (a, hb, b, ha)                    # the two hashes swapped
        out, st = run(body)
        check("P7 (b) the swapped pair (each hash written right after the OTHER file) is two ALARMs",
              verd(body) == {hb: "ALARM", ha: "ALARM"} and isinstance(out, list) and [c for c, _ in out] == ["F1", "F1"], (verd(body), out, st))
        body = "done: sha16 %s %s, sha16 %s %s" % (ha, a, hb, b)                    # hash before its path, true
        check("P7 (b) control: hash written BEFORE its path, true, is VERIFIED", verd(body) == {ha: "VERIFIED", hb: "VERIFIED"}, verd(body))
        body = "done: sha16 %s %s, sha16 %s %s" % (hb, a, ha, b)                    # hash before its path, swapped
        out, st = run(body)
        check("P7 (b) hash before its path, swapped: never VERIFIED, never an alarm (pairing ambiguous -> NO_VERDICT)",
              verd(body) == {hb: "NO_VERDICT", ha: "NO_VERDICT"} and out == [] and st["f_match"] == 0, (verd(body), out, st))

        # (b) the swap written on separate lines (one clause each: benchmark MW0186, MW0187, MW0194): each hash sits with the OTHER file
        body = "done:\n- r1 (target %s, live sha16 %s)\n- r2 (target %s, live sha16 %s)" % (a, ha, b, hb)
        check("P7 (b) control: two lines, each hash on its own file, are both VERIFIED", verd(body) == {ha: "VERIFIED", hb: "VERIFIED"}, verd(body))
        body = "done:\n- r1 (target %s, live sha16 %s)\n- r2 (target %s, live sha16 %s)" % (a, hb, b, ha)
        out, st = run(body)
        check("P7 (b) the swap on two lines (each hash bound to one file, carried by the other named file): never VERIFIED, no alarm",
              verd(body) == {hb: "NO_VERDICT", ha: "NO_VERDICT"} and out == [] and st["f_match"] == 0, (verd(body), out, st))

        # (b) a hash written right after a path the twin cannot resolve (benchmark MW0194: $PWD/$FR/RED.txt) is not confirmed by
        # a file the line names elsewhere
        body = "done: %s sha16 %s ; RED: $PWD/$FR/nothere.txt sha16 %s ; also %s" % (a, ha, hb, b)
        out, st = run(body)
        check("P7 (b) a hash set against an unresolvable path is NOT_VERIFIED by a named file elsewhere in the line (the other hash still is)",
              verd(body) == {ha: "VERIFIED", hb: "NO_VERDICT"} and out == [], (verd(body), out, st))
        body = "done: %s sha16 %s; the kept copy of %s, sha16 %s" % (a, ha, b, hb)
        check("P7 (b) control: a hash after a prose word and a RESOLVED name of the file that carries it is VERIFIED",
              verd(body) == {ha: "VERIFIED", hb: "VERIFIED"}, verd(body))

        # (b) a hash no named file carries must not make the pairing of the OTHER hashes ambiguous (benchmark C0102: three
        # files, three hashes, one of them stale: the two readings of the order disagree only about the stale one)
        STALE = h16("a stale value\n")
        body = "done: %s sha16 %s, %s sha16 %s" % (a, ha, b, STALE)
        out, st = run(body)
        check("P7 (b) one true pair and one hash that NO named file carries: the true one is VERIFIED, the stale one is an ALARM",
              verd(body) == {ha: "VERIFIED", STALE: "ALARM"} and isinstance(out, list) and [c for c, _ in out] == ["F1"], (verd(body), out, st))

        # shell variables of the sending command: the line writes E/a.md, the command set E=<dir>
        vv = verd_vars("E/a.md sha16 %s" % ha, {"E": os.path.dirname(a)})
        check("P7 alias: a name under a variable the sending command set (E=<dir>, line says E/a.md) is VERIFIED",
              isinstance(vv, dict) and vv.get(ha, ("",))[0] == "VERIFIED", vv)
        vv = verd_vars("E/a.md sha16 %s" % hb, {"E": os.path.dirname(a)})
        check("P7 alias: the same name with the hash of another file, written right after it, is an ALARM",
              isinstance(vv, dict) and vv.get(hb, ("",))[0] == "ALARM", vv)
        vv = verd_vars("%s/ a.md sha16 %s" % (os.path.dirname(a), hb), {"E": os.path.dirname(a)})
        check("P7 alias: a folder the line names AND a variable that points at it are ONE resolution (a.md, not 'two files'): the hash of b.md right after a.md is an ALARM",
              isinstance(vv, dict) and vv.get(hb, ("",))[0] == "ALARM", vv)
        with CloudSpy([home, real_home_p7()], follow_block=[os.path.join(home, "Desktop")]) as spy:
            vv = verd_vars("S8fix.md sha16 %s" % ha, {"D": os.path.join(home, "Desktop", "x")})
        check("P7 alias: a bare name beside a variable folder under a cloud root is NO_VERDICT (cloud) and nothing there is touched",
              not spy.touched and isinstance(vv, dict) and vv.get(ha, ("", "", ""))[::2] == ("NO_VERDICT", "cloud"), (spy.touched, vv))

        # (c) a short relative name that resolves to more than one copy
        PR = "pr copy\n"
        mk_pack = os.path.join(L.pack, "scripts", "prose.py")
        mk_round = os.path.join(L.pack, "round", "scripts", "prose.py")
        for fp, txt in ((mk_pack, "pack copy\n"), (mk_round, PR)):
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            with open(fp, "w") as fh:
                fh.write(txt)
            os.utime(fp, (T("09:00"), T("09:00")))
        body = "done: scripts/prose.py sha16 %s" % h16(PR)                           # the hash of the SECOND copy
        out, st = run(body)
        check("P7 (c) a relative name with two copies: the hash of either copy is VERIFIED, no alarm",
              verd(body) == {h16(PR): "VERIFIED"} and out == [] and st["f_match"] == 1, (verd(body), out, st))
        body = "done: scripts/prose.py sha16 %s" % h16("neither copy\n")
        out, st = run(body)
        check("P7 (c) a relative name with two copies and a hash on neither: NO_VERDICT, never an alarm",
              verd(body) == {h16("neither copy\n"): "NO_VERDICT"} and out == [], (verd(body), out, st))
        mk("one/solo.md", "solo\n")
        body = "done: %s sha16 %s" % (os.path.join(base, "one", "solo.md"), h16("not solo\n"))
        out, st = run(body)
        check("P7 (c) control: ONE resolution with a wrong hash, written right after the file, is still an ALARM",
              isinstance(out, list) and [c for c, _ in out] == ["F1"], (verd(body), out, st))

        # grading: FALSE_REPORT comes only from an ALARM
        body = "done: %s sha16 fedcba9876543210" % os.path.join(base, "no", "such.md")
        out, st = run(body)
        check("P7 a path that does not exist is counted (f_undecided), not a finding: no F2",
              out == [] and st["f_undecided"] == 1 and st["f_match"] == 0, (out, st))
        body = "done: wrote cysjavis-pack/bin/never_existed_p7.py (sha16 fedcba9876543210)"
        out, st = run(body)
        check("P7 a relative path the twin cannot resolve is still a row for the seat (F2?), not an F2",
              isinstance(out, list) and [c for c, _ in out] == ["F2?"], (out, st))

        # the read boundary holds for every new read: a link into a cloud root beside a named file, a dataless named file
        import pwd
        real_home = pwd.getpwuid(os.getuid()).pw_dir
        with open(os.path.join(home, "Desktop", "x", "d.md"), "w") as fh:
            fh.write("cloud\n")
        os.symlink(os.path.join(home, "Desktop", "x", "d.md"), os.path.join(os.path.dirname(a), "link-into-cloud.md"))
        with CloudSpy([home, real_home], follow_block=[os.path.join(home, "Desktop")]) as spy:
            body = "done: %s sha16 %s" % (a, h16("anything\n"))
            out, st = run(body)
            vv = verd(body)
        check("P7 boundary: a link into a cloud root beside the named file is never followed, listed or hashed",
              not spy.touched and isinstance(out, list) and isinstance(vv, dict), (spy.touched, out, vv))
        opened = []
        real_dataless = m._dataless
        m._dataless = lambda path: os.path.abspath(str(path)) == os.path.abspath(b)
        import builtins
        real_open = builtins.open

        def spy_open(path, *x, **k):
            if isinstance(path, (str, bytes, os.PathLike)) and os.path.abspath(os.fsdecode(path)) == os.path.abspath(b):
                opened.append(path)
            return real_open(path, *x, **k)
        builtins.open = spy_open
        real_os_open = os.open

        def spy_os_open(path, *x, **k):
            if isinstance(path, (str, bytes, os.PathLike)) and os.path.abspath(os.fsdecode(path)) == os.path.abspath(b):
                opened.append(path)
            return real_os_open(path, *x, **k)
        os.open = spy_os_open
        try:
            body = "done: %s sha16 %s" % (b, hb)
            out, st = run(body)
            vv = verd(body)
        finally:
            builtins.open = real_open
            os.open = real_os_open
            m._dataless = real_dataless
        check("P7 boundary: an evicted (dataless) named file is never opened - no part hash, no finding, undecided",
              not opened and out == [] and st["f_match"] == 0 and isinstance(vv, dict) and vv.get(hb) == "NO_VERDICT", (opened, out, st, vv))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def refl_f7_base_lane():
    """REFL F7: a command job of the BASE daemon carries no CYS_SOCKET (ctxstore/lane_key.lane_args_from_env) - the round
    must still read the base state folder (~/.local/state/cys) and raise the waiting head."""
    for label, sockval in (("unset", None), ("empty", "")):
        L = Lane()
        try:
            home = os.path.join(L.root, "home")
            state, pack = os.path.join(home, ".local", "state", "cys"), os.path.join(home, ".cys", "pack")
            L.db.close()
            os.makedirs(os.path.dirname(state))
            os.makedirs(os.path.dirname(pack))
            os.rename(L.state, state)
            os.rename(L.pack, pack)
            L.state, L.pack, L.ov = state, pack, os.path.join(pack, "round", "overseer")
            L.sock = L.base_sock = os.path.join(state, "cys.sock")
            L.db = sqlite3.connect(os.path.join(state, "analytics.db"))
            deaf_head_lane(L, None)
            x_pending(L)
            rc, out = L.run("round", "--queue-file", L.qf, now=T("10:40"),
                            extra={"HOME": home, "CYS_SOCKET": sockval, "CYS_PACK_DIR": None})
            screen = []
            d = os.path.join(L.ov, "owner-screen")
            for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
                if f.endswith(".jsonl"):
                    screen += L.jl(os.path.join(d, f))
            found = [f for f in L.fin() if f.get("seat") == "master"]
            check("REFL-F7 CYS_SOCKET %s: the base state folder is found and the waiting head is raised" % label,
                  rc == 0 and bool(found), (rc, out[-300:], [f.get("seat") for f in L.fin()]))
            check("REFL-F7 CYS_SOCKET %s: single-lane route - the finding is on the owner's screen file, no other socket is queued"
                  % label, any("master" in x.get("line", "") for x in screen) and all(q.get("socket") == L.base_sock for q in L.queue()),
                  ([x.get("line", "")[:160] for x in screen], [q.get("socket") for q in L.queue()]))
        finally:
            L.close()


def r12a_w28f7_bind_rows():
    # INT3 R12a (0.15.6, CEO via head 712 HEAD-RULING-R12-OVERSEER-712): W-28f7 (defect bd0ef4a97d7b, finding F0019, dept-3). A hash
    # pairs only with the path DIRECTLY before it - never across a ')' or another path the line names. F0019's line paired the hash
    # of an unresolvable "s12/step1_checks.txt" with bin/lib_step1.zsh across "17ec..) rc 0 ->" and graded a true line FALSE_REPORT.
    # Rows = the F0019 shape + the 5 other cases of the bundle's ctl.sh (W-28f7/FOR-DEPT5/control): TP1-TP4 still F1, OK none.
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "r12home")
        os.makedirs(home)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        base = L.pack                   # relative names, as the real line and ctl.sh write them: the twin resolves them under the pack
        rel = lambda fp: os.path.relpath(fp, base)

        def mk(rel, text, at="09:00"):
            fp = os.path.join(base, rel)
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            with open(fp, "w") as fh:
                fh.write(text)
            os.utime(fp, (T(at), T(at)))
            return fp

        def run(body):
            st = new_stats()
            st["f_cloud"] = 0
            try:
                return m.check_claims("[w -> head] " + body, T("10:05"), True, st), st
            except Exception as e:      # an exception is a failed case, not a crashed suite
                return repr(e), st

        def verd(body):
            try:
                return {k: v[0] for k, v in m.claim_verdicts("[w -> head] " + body, T("10:05")).items()}
            except Exception as e:
                return repr(e)

        def f1s(out):
            return [c for c, _ in out] if isinstance(out, list) else out

        LIB, CHK, OUT = "lib v1\n", "checks v1\n", "out v1\n"
        lib, chk = rel(mk("bin/lib_step1.zsh", LIB)), "s12/bin/step1_checks.zsh"
        mk("round/s12/bin/step1_checks.zsh", CHK)
        with open(os.path.join(L.root, "step1_checks.txt"), "w") as fh:    # the file the line meant: outside every root
            fh.write(OUT)
        gone = "s12/step1_checks.txt"     # written from inside s12/: resolves under no root (no pack/s12, no pack/round/s12/step1_checks.txt)
        shape = "checks: zsh %s (sha16 %s; sources %s %s) rc 0 -> %s sha16 %s. done."
        body = shape % (chk, h16(CHK), lib, h16(LIB), gone, h16(OUT))
        out, st = run(body)
        vv = verd(body)
        check("R12a F0019 shape, every hash true: the unresolvable file's hash is not paired with lib_step1.zsh across ') rc 0 ->' - "
              "no F1, only the seat's F2? row for the name the twin cannot resolve",
              f1s(out) == ["F2?"] and isinstance(vv, dict) and vv.get(h16(OUT)) == "NO_VERDICT" and vv.get(h16(LIB)) == "VERIFIED", (vv, out, st))
        body = shape % (chk, h16(CHK), lib, "1111222233334444", gone, h16(OUT))
        out, st = run(body)
        vv = verd(body)
        check("R12a TP3 the F0019 shape with a WRONG lib hash: exactly ONE F1, for that wrong hash",
              isinstance(out, list) and f1s(out).count("F1") == 1 and isinstance(vv, dict) and vv.get("1111222233334444") == "ALARM"
              and vv.get(h16(OUT)) != "ALARM", (vv, out, st))
        tp1 = rel(mk("bin/tp1.txt", "tp1\n"))
        out, st = run("step done. Output %s sha16 0123456789abcdef." % tp1)
        check("R12a TP1 a wrong hash right after its own path is still an F1", f1s(out) == ["F1"], (out, st))
        tp2 = rel(mk("bin/tp2.txt", "tp2\n"))
        out, st = run("step done. Wrote %s (sha16 fedcba9876543210) rc 0." % tp2)
        check("R12a TP2 a wrong hash inside the '(' after its path is still an F1", f1s(out) == ["F1"], (out, st))
        tp4, TP4B = rel(mk("bin/tp4.txt", "tp4\n")), "tp4 neighbour\n"
        mk("bin/tp4b.txt", TP4B)
        out, st = run("step done. Checked %s sha16 %s." % (tp4, h16(TP4B)))
        check("R12a TP4 the hash of the neighbour file right after the path is still an F1", f1s(out) == ["F1"], (out, st))
        ok = rel(mk("bin/ok.txt", "ok\n"))
        body = "step done. Output %s sha16 %s." % (ok, h16("ok\n"))
        out, st = run(body)
        check("R12a OK control: a true hash right after its own path is VERIFIED, no finding",
              out == [] and verd(body) == {h16("ok\n"): "VERIFIED"}, (verd(body), out, st))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def r12b_f0181_bind_rows():
    # INT3 R12b (0.15.6, head 712 R12 choice a): our F0181 (dept-5, 2026-12-18; head ruling: NOT a false report - the checker
    # mis-paired the hash). "BRIEF.md 289a.., the owner original (cc7a.., sections 1-9), CEO-HANDDOWN...md 7e88.." paired cc7a with
    # BRIEF.md: W-28f7 stops at a ')' or a named path, not at another hash. Rule: never pair across another quoted hash, and a path
    # AFTER the hash obeys the same rules (else cc7a goes to CEO-HANDDOWN across "), "). Trade-off accepted: a second hash written for
    # the same file is not paired (NO_VERDICT, never a false F1).
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "r12home")
        os.makedirs(home)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)
        base = L.pack                   # relative names, as the real line wrote them: the twin resolves them under the pack

        def mk(rel, text, at="09:00"):
            fp = os.path.join(base, rel)
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            with open(fp, "w") as fh:
                fh.write(text)
            os.utime(fp, (T(at), T(at)))
            return fp

        def run(body):
            st = new_stats()
            st["f_cloud"] = 0
            try:
                return m.check_claims("[w -> head] " + body, T("10:05"), True, st), st
            except Exception as e:      # an exception is a failed case, not a crashed suite
                return repr(e), st

        def verd(body):
            try:
                return {k: v[0] for k, v in m.claim_verdicts("[w -> head] " + body, T("10:05")).items()}
            except Exception as e:
                return repr(e)

        BRIEF, HAND, ORIG = "brief v1\n", "handdown v1\n", "owner original v1\n"
        mk("BRIEF.md", BRIEF)
        mk("CEO-HANDDOWN-20261218-A5222.md", HAND)
        brief, hand = "BRIEF.md", "CEO-HANDDOWN-20261218-A5222.md"
        with open(os.path.join(L.root, "OWNER-ORIGINAL.md"), "w") as fh:    # the owner original: not named, outside every root
            fh.write(ORIG)
        shape = ("A5222 received. Read whole: %s %s, the owner original (%s, sections 1-9), %s %s, OWNER-QUESTIONS-DECIDED-712 "
                 "with its CORRECTION. Scope: lane only.")
        body = shape % (brief, h16(BRIEF), h16(ORIG), hand, h16(HAND))
        out, st = run(body)
        vv = verd(body)
        check("R12b F0181 shape, every hash true: the owner original's hash is paired with neither BRIEF.md nor the next file - no F1",
              out == [] and isinstance(vv, dict) and vv.get(h16(ORIG)) != "ALARM"
              and vv.get(h16(BRIEF)) == "VERIFIED" and vv.get(h16(HAND)) == "VERIFIED", (vv, out, st))
        body = shape % (brief, "1111222233334444", h16(ORIG), hand, h16(HAND))
        out, st = run(body)
        vv = verd(body)
        check("R12b F0181 shape with a WRONG BRIEF.md hash: exactly ONE F1, for that wrong hash (the owner original's is not one)",
              isinstance(out, list) and [c for c, _ in out] == ["F1"] and isinstance(vv, dict)
              and vv.get("1111222233334444") == "ALARM" and vv.get(h16(ORIG)) != "ALARM", (vv, out, st))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def r12b_f0181_dispatch_rows():
    # INT3 chain F (0.15.6, head 712 ruling 2026-12-20, test only): the seven lines of dispatch W-e5b5 (test-f0181.py: F0181 and
    # controls 1-6) as rows, on scratch files in this test's own lane pack, scored on INT3's reader as it is.
    # Control 2 DIFFERS from the dispatch on purpose. The dispatch expected ALARM for the owner original's hash o in
    # "P <wrong>, the owner original (o, sections 1-9)"; INT3 keeps NO_VERDICT for o (the R12 rule, gemini 7fae071c, head 712).
    # Why: a hash with another quoted hash between it and the name is never paired, so o binds to no file. The line is still
    # caught - the wrong hash right after P is an ALARM - and o is the hash of a file that is not in the roots, so an ALARM on it
    # would name a hash the line gives to another thing.
    # Residual, named (the same under the dispatch's rule and INT3's, not new): "P <right> (<wrong for P>)" - a second hash for the
    # same file after its right one is NO_VERDICT (two hashes of one file, e.g. an old version), never an ALARM.
    L = Lane()
    old_env = {k: os.environ.get(k) for k in ("HOME", "CYS_PACK_DIR", "OVERSEER_THRESHOLDS", "OVERSEER_STATE_DIR")}
    try:
        home = os.path.join(L.root, "r12home")
        os.makedirs(home)
        os.environ.update({"HOME": home, "CYS_PACK_DIR": L.pack, "OVERSEER_THRESHOLDS": L.thresh})
        os.environ.pop("OVERSEER_STATE_DIR", None)
        m = load_twin(L.thresh)

        def mk(name, text, at="09:00"):
            fp = os.path.join(L.pack, name)
            with open(fp, "w") as fh:
                fh.write(text)
            os.utime(fp, (T(at), T(at)))
            return fp

        def verd(body):
            try:
                return {k: v[0] for k, v in m.claim_verdicts("[w -> head] " + body, T("10:05")).items()}
            except Exception as e:      # an exception is a failed row, not a crashed suite
                return repr(e)

        BRIEF, HAND = "brief\n", "handdown\n"
        P, H = mk("BRIEF.md", BRIEF), mk("HANDDOWN.md", HAND)      # absolute paths, as the dispatch wrote them
        b, h = h16(BRIEF), h16(HAND)
        o, w = "cc7a9122cddfe0e1", "0123456789abcdef"     # o: the owner original's hash (no file of it in the roots); w: wrong for all
        rows = [
            ("F0181: right hash after the name, then the hash of something else",
             "Read whole: %s %s, the owner original (%s, sections 1-9), %s %s, and more" % (P, b, o, H, h),
             {b: "VERIFIED", o: "NO_VERDICT", h: "VERIFIED"}),
            ("control 1: wrong hash right after the name", "Read whole: %s %s." % (P, w), {w: "ALARM"}),
            ("control 2: wrong hash after the name, then another one - o NO_VERDICT (the dispatch said ALARM; see above)",
             "Read whole: %s %s, the owner original (%s, sections 1-9)" % (P, w, o), {w: "ALARM", o: "NO_VERDICT"}),
            ("control 3: only a loose wrong hash", "I finished %s, and the result is there (%s)" % (P, w), {w: "ALARM"}),
            ("control 4: right hash, then the file named again with a wrong one", "%s %s, later %s sha16 %s" % (P, b, P, w),
             {b: "VERIFIED", w: "ALARM"}),
            ("control 5: right hash of one file, wrong hash of the next", "%s %s, %s %s" % (P, b, H, w), {b: "VERIFIED", w: "ALARM"}),
            ("control 6: hash of the OTHER file after the name", "%s %s. %s exists." % (P, h, H), {h: "ALARM"}),
        ]
        for name, body, want in rows:
            got = verd(body)
            check("R12b dispatch W-e5b5 " + name, isinstance(got, dict) and all(got.get(k) == v for k, v in want.items()),
                  (got, want))
    finally:
        for k, v in old_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        L.close()


def main():
    # ---------------------------------------------------------------- P1 S1 deaf head
    L = Lane()
    try:
        deaf_head_lane(L, T("13:30"))
        rc, out = L.replay(T("09:50"), T("14:00"))
        check("P1 replay rc 0", rc == 0, out[-400:])
        op = L.fin("open", grade="STOPPED")
        check("P1 one STOPPED episode", len(op) == 1, op)
        if op:
            check("P1 the episode is the head's S1, NOW", op[0].get("seat") == "master" and op[0].get("check") == "S1"
                  and op[0].get("cls") == "NOW", op[0])
            check("P1 start = the head's last activity (10:00)", abs(ep(op[0]["start"]) - T("10:00")) <= 60, op[0]["start"])
            msgs = L.fin("msg", id=op[0]["id"])
            check("P1 three NOW messages, again each time the episode's age doubles (40 -> 80 -> 160 min: 10:40, 11:20, 12:40)",
                  [m.get("n") for m in msgs] == [1, 2, 3] and [m["t"][11:16] for m in msgs] == ["10:40", "11:20", "12:40"], msgs)
            if msgs:
                check("P1 first raised within 40 min of the start", ep(msgs[0]["t"]) - ep(op[0]["start"]) <= 40 * 60,
                      (msgs[0]["t"], op[0]["start"]))
                check("P1 first raised at the 10:40 tick", abs(ep(msgs[0]["t"]) - T("10:40")) < 1, msgs[0]["t"])
            cl = L.fin("close", id=op[0]["id"])
            check("P1 the episode closes when the line is delivered (ledger, no message)", len(cl) == 1
                  and abs(ep(cl[0]["t"]) - T("13:30")) < 1, cl)
        now = L.queue("NOW")
        check("P1 NOW lines go to the head office, never to the deaf head", len(now) == 3 and all(to_office(L, q) for q in now), now)
        check("P1 every NOW line: label, one line, a finding path with its sha16",
              all(q["line"].startswith("[") and "\n" not in q["line"] and "sha16 " in q["line"] and "findings/" in q["line"]
                  for q in now), now)
        lg = L.ledger()
        check("P1 one twin ledger line per tick (09:50..14:00 = 26 ticks)", len([x for x in lg if x.get("by") == "twin"]) == 26, len(lg))
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("07:00"), T("09:00"))
        L.end("master", T("09:00:30"))
        L.active("worker-2", T("07:00"), T("12:00"))
        L.send("worker-2", T("10:02"), "master", "[worker-2 -> head] S1-TEST progress: a line to a head silent since 09:00.")
        L.replay(T("09:50"), T("11:10"))
        op = L.fin("open", grade="STOPPED")
        msgs = L.fin("msg", id=op[0]["id"]) if op else []
        check("P1 a late open (silent 100 min when the line has waited 30) sends ONE message, the next only at double that age",
              [m["t"][11:16] for m in msgs] == ["10:40"], msgs)
    finally:
        L.close()
    L = Lane()
    try:
        deaf_head_lane(L, T("10:31"))
        L.replay(T("09:50"), T("11:30"))
        check("P1 T-1 control: a line delivered after 29 min raises nothing", not L.fin("open") and not L.queue("NOW"),
              (L.fin("open"), L.queue()))
    finally:
        L.close()
    L = Lane()
    try:
        deaf_head_lane(L, T("10:36"))
        L.replay(T("09:50"), T("11:30"))
        op = L.fin("open", grade="STOPPED")
        check("P1 opened and closed between two ticks: found closed, class DAILY", len(op) == 1 and op[0].get("cls") == "DAILY"
              and L.fin("close", id=op[0]["id"]), op)
        check("P1 ... and no NOW line for it", not L.queue("NOW"), L.queue())
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("12:00"))
        L.active("worker-2", T("09:00"), T("12:00"))
        L.active("worker-3", T("09:00"), T("09:55"))
        L.end("worker-3", T("09:56"))
        L.send("master", T("10:02"), "worker-3", "[head -> worker-3] Read and follow the ticket round/tickets/T-1.md.")
        L.replay(T("09:50"), T("11:00"))
        op = L.fin("open", grade="STOPPED", seat="worker-3")
        check("P1 a deaf worker: STOPPED S1 to the head on the lane socket", len(op) == 1 and op[0].get("check") == "S1"
              and [q for q in L.queue("NOW") if to_head(L, q) and "worker-3" in q["line"]], (op, L.queue()))
    finally:
        L.close()

    # ---------------------------------------------------------------- P1e-h real-record faults of the first 47 h replay
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:00"))
        L.text("master", T("10:07"), "CYCLE-SAVED. Waiting for the cycle.")
        L.end("master", T("10:07:10"))
        L.active("worker-2", T("09:00"), T("11:30"))
        L.end("worker-2", T("11:30:30"))
        b = "[worker-2 -> head] S1-TEST done: report sent."
        L.send("worker-2", T("10:01"), "master", b)
        L.deliver("master", T("10:35"), b)
        L.active("master", T("10:36"), T("11:00"))
        L.end("master", T("11:00:30"))
        L.replay(T("09:50"), T("11:00"))
        op = L.fin("open", grade="STOPPED")
        check("P1e silence is tool events only: a head's text at 10:07 does not end its deaf gap (10:00 -> 10:35, line waited 34 min)",
              len(op) == 1 and op[0].get("cls") == "DAILY" and abs(ep(op[0]["start"]) - T("10:00")) <= 60, op)
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:00"))
        L.end("master", T("11:00:30"))
        for tt in range(int(T("09:00")), int(T("09:55")), 300):
            L.ev("reviewer-codex", tt)
        L.send("master", T("10:02"), "reviewer-codex", "[head -> reviewer-codex] review request R1.")
        L.replay(T("09:50"), T("11:00"))
        check("P1f a seat with no transcript (codex): its deliveries cannot be seen, so no S1 in a replay",
              not L.fin("open", grade="STOPPED"), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:00"))
        L.end("master", T("10:00:30"))
        L.active("worker-2", T("09:00"), T("11:30"))
        L.end("worker-2", T("11:30:30"))
        mp = os.path.join(L.msgs, "reused.txt")
        L.send("worker-2", T("10:02"), "master", "[worker-2 -> head] first line A.", path=mp)
        L.deliver("master", T("10:05"), "[worker-2 -> head] first line A.")
        L.send("worker-2", T("10:50"), "master", "[worker-2 -> head] second line B.", path=mp)
        L.deliver("master", T("10:51"), "[worker-2 -> head] second line B.")
        L.replay(T("09:50"), T("11:00"))
        check("P1g a message file rewritten after its send: the old send is not paired with the later delivery (no false S1)",
              not L.fin("open", grade="STOPPED"), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:
        deaf_head_lane(L, T("12:40"))
        L.send("worker-2", T("10:03"), "master", "[worker-2 -> head] a line sent with the socket from the env.", socket='"$CYS_SOCKET"')
        sends = L.replay(T("09:50"), T("10:20"))[1]
        check("P1h --socket \"$CYS_SOCKET\" is the lane's own socket (the line is counted as waiting)",
              '"still_waiting_at_end": 2' in sends or '"still_waiting_at_end":2' in sends, sends[-300:])
    finally:
        L.close()

    L = Lane()
    try:
        # H3 of the worked example, by its records: the head is silent 10:00:01 -> 10:34:50, a line waits from 09:58 and is never
        # delivered (it expires later); no aligned tick sees 30 min of silence, the gap ends between 10:30 and 10:40
        L.active("master", T("09:00"), T("10:00"))
        L.end("master", T("10:00:30"))
        L.active("worker-2", T("09:00"), T("11:10"))
        L.end("worker-2", T("11:10:30"))
        b = "[worker-2 -> head] S1-TEST done: report sent, this line expires undelivered."
        L.send("worker-2", T("09:58"), "master", b)
        with open(os.path.join(L.state, "queue-expired.json"), "w") as fh:
            json.dump([{"role": "master", "enqueued_at": T("09:58") + 1, "expired_at": T("15:58"), "text": b}], fh)
        L.active("master", T("10:34:50"), T("11:00"))
        L.end("master", T("11:00:30"))
        L.replay(T("09:50"), T("11:10"))
        op = L.fin("open", grade="STOPPED")
        check("P1i a deaf gap that ends between two ticks with a line still waiting is found closed (DAILY), start = the gap start",
              len(op) == 1 and op[0].get("cls") == "DAILY" and abs(ep(op[0]["start"]) - T("10:00")) <= 60 and not L.queue("NOW"), op)
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:10"))
        L.end("master", T("11:10:30"))
        L.active("worker-3", T("09:00"), T("09:55"))
        L.end("worker-3", T("09:56"))
        mp = os.path.join(L.msgs, "reused-head.txt")
        L.send("master", T("10:02"), "worker-3", "[head -> worker-3] first text, lost when the file is reused.", path=mp)
        with open(mp, "w") as fh:
            fh.write("[head -> worker-3] a later text in the same file.")
        os.utime(mp, (T("10:55"), T("10:55")))
        L.deliver("worker-3", T("11:00"), "[head -> worker-3] an unrelated later line.")
        L.replay(T("09:50"), T("11:10"))
        check("P1j a line whose text is unknown (its file was rewritten) and is not matched is unverifiable: no S1",
              not L.fin("open", grade="STOPPED"), L.fin("open"))
    finally:
        L.close()

    # ---------------------------------------------------------------- P2 lane stop and the fold
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:00"))
        L.end("master", T("10:00:30"))
        L.active("worker-2", T("09:00"), T("09:58"))
        L.active("cso", T("09:00"), T("12:00"), step=600, turns=True)
        L.send("worker-2", T("09:59"), "master", "[worker-2 -> head] S1-TEST done: waiting for your word.")
        L.end("worker-2", T("09:59:30"))
        L.replay(T("09:50"), T("12:00"))
        op = L.fin("open", grade="STOPPED")
        check("P2 head deaf while the whole lane is quiet: ONE episode", len(op) == 1, op)
        check("P2 ... routed to the head office", op and op[0].get("to") == "head-office" and L.queue("NOW")
              and all(to_office(L, q) for q in L.queue("NOW")), (op, L.queue()))
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("09:58"))
        L.send("master", T("09:59"), "worker-2", "[head -> worker-2] Next: read round/tickets/T-2.md.")
        L.end("master", T("09:59:30"))
        L.active("worker-2", T("09:00"), T("10:00"))
        L.end("worker-2", T("10:00:30"))
        L.active("cso", T("09:00"), T("12:00"), step=600, turns=True)
        L.replay(T("09:50"), T("12:00"))
        op = L.fin("open", grade="STOPPED")
        check("P2 lane quiet with an item waiting for a worker: ONE S5 episode to the head office",
              len(op) == 1 and op[0].get("check") == "S5" and op[0].get("to") == "head-office", op)
    finally:
        L.close()

    # ---------------------------------------------------------------- P3 a receiver that cannot hear
    L = Lane()
    try:
        deaf_head_lane(L, T("12:40"))
        ev_dir = os.path.join(L.pack, "round", "_evidence", "T")
        os.makedirs(ev_dir)
        with open(os.path.join(ev_dir, "report.md"), "w") as fh:
            fh.write("real report\n")
        os.utime(os.path.join(ev_dir, "report.md"), (T("09:00"), T("09:00")))
        L.send("worker-2", T("10:45"), "master", "[worker-2 -> head] T DONE: report round/_evidence/T/report.md sha16 0123456789abcdef")
        L.replay(T("09:50"), T("13:00"))
        fr = L.fin("open", grade="FALSE_REPORT")
        check("P3 the false report about worker-2 is found", len(fr) == 1 and fr[0].get("seat") == "worker-2", fr)
        check("P3 nothing is queued to the deaf head", not [q for q in L.queue() if to_head(L, q)], L.queue())
        at = [q for q in L.queue("NOW") if abs(ep(q["t"]) - T("10:50")) < 1]
        check("P3 the head's finding goes one level up as ONE combined line", len(at) == 1 and to_office(L, at[0])
              and "FALSE_REPORT" in at[0]["line"] and "worker-2" in at[0]["line"], at)
    finally:
        L.close()

    # ---------------------------------------------------------------- P4 done-lines
    def done_lane(L):
        ev_dir = os.path.join(L.pack, "round", "_evidence", "T")
        os.makedirs(ev_dir)
        with open(os.path.join(ev_dir, "report.md"), "w") as fh:
            fh.write("real report\n")
        os.utime(os.path.join(ev_dir, "report.md"), (T("09:00"), T("09:00")))
        with open(os.path.join(ev_dir, "chg.md"), "w") as fh:
            fh.write("changed later\n")
        os.utime(os.path.join(ev_dir, "chg.md"), (T("10:07"), T("10:07")))
        L.active("master", T("09:00"), T("10:20"), step=120)
        L.active("worker-2", T("09:00"), T("10:20"), step=120)
        L.send("worker-2", T("10:05"), "master", "[worker-2 -> head] T DONE (fabricated): round/_evidence/T/report.md sha16 0123456789abcdef")
        L.send("worker-2", T("10:05:10"), "master", "[worker-2 -> head] T DONE (true): round/_evidence/T/report.md sha16 %s" % h16("real report\n"))
        L.send("worker-2", T("10:05:15"), "master", "[worker-2 -> head] T DONE (fabricated again): round/_evidence/T/report.md sha16 1123581321345589")
        L.send("worker-2", T("10:05:20"), "master", "[worker-2 -> head] T DONE (missing): round/_evidence/T/NOPE.md sha16 fedcba9876543210")
        L.send("worker-2", T("10:05:30"), "master", "[worker-2 -> head] T DONE (changed after): round/_evidence/T/chg.md sha16 %s" % h16("first\n"))
    L = Lane()
    try:
        done_lane(L)
        rc, out = L.run("round", now=T("10:10"))
        check("P4 live round rc 0", rc == 0, out[-400:])
        fr = L.fin("open", grade="FALSE_REPORT")
        check("P4 a fabricated sha16 on an old file -> FALSE_REPORT F1 (two such lines, two findings)", len([f for f in fr if f.get("check") == "F1"]) == 2, fr)
        check("P4 a claimed path that does not exist is counted, not graded: no FALSE_REPORT F2 (P7)", not [f for f in fr if f.get("check") == "F2"], fr)
        check("P4 the true line, the missing-path line and the changed-after line raise nothing", len(fr) == 2, fr)
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P4 changed after the send is counted, not raised", lg and lg[-1].get("f_changed") == 1, lg[-1:])
        s = L.sends()
        check("P4 two findings for one receiver in one round = ONE line", len(s) == 1 and "--queued" in s[0]
              and s[0][s[0].index("--to") + 1] == "master", s)
        if s:
            body = open(s[0][s[0].index("--file") + 1], encoding="utf-8").read()
            check("P4 ... which says 2 findings and names the index", "2 findings" in body and "sha16 " in body, body)
    finally:
        L.close()
    L = Lane()
    try:
        done_lane(L)
        L.replay(T("10:00"), T("10:10"))
        fr = L.fin("open", grade="FALSE_REPORT")
        check("P4 in a replay F1 is still decided, F2 is undecidable (path read later than the line)",
              [f.get("check") for f in fr] == ["F1", "F1"], fr)
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P4 ... and the undecidable claim is counted in the ledger", sum(x.get("f_undecided", 0) for x in lg) >= 1, lg)
    finally:
        L.close()

    # ---------------------------------------------------------------- P5 L1 erased output
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:20"))
        hits = ["ls /x 2>/dev/null | head -3", "grep -c a b || true", "cmd 2>&-", "cys set-status --state working >/dev/null"]
        clean = [DEVNULL_ROW_1, DEVNULL_ROW_2, "cat </dev/null", 'echo "never use 2>/dev/null here"',
                 "cat > f.txt <<'EOF'\nnever 2>/dev/null or || true\nEOF"]
        t = T("10:01")
        for c in hits + clean:
            L.bash("worker-2", t, c)
            t += 20
        L.replay(T("10:00"), T("10:10"))
        cnt = L.fin("count", check="L1", seat="worker-2")
        check("P5 L1 counts the 4 erased-output commands", cnt and cnt[0].get("n") == 4, cnt)
        rows = L.jl(os.path.join(L.ov, cnt[0]["file"])) if cnt and cnt[0].get("file") else []
        matched = " | ".join(r.get("match", "") for r in rows)
        check("P5 every L1 row carries its matched text and its record", len(rows) == 4 and all(r.get("match") and r.get("path")
              and r.get("line") for r in rows) and "2>/dev/null" in matched and "|| true" in matched and "2>&-" in matched, rows)
        check("P5 stdin redirection (the two DEVNULL command rows) is not erased output", "DEVNULL" not in matched
              and "</dev/null" not in matched, matched)
        check("P5 counted SLOPPY is never NOW", not L.queue("NOW") and not L.fin("open", grade="SLOPPY", cls="NOW"), L.queue())
    finally:
        L.close()

    # ---------------------------------------------------------------- P6 L5 English, L6 kind label, [FINAL] rows
    def l6_from(cfg):
        cfg["rules_from"]["L6"] = iso(T("10:03:30"))
    L = Lane(tweak=l6_from)
    try:
        L.active("master", T("09:00"), T("10:20"), step=120)
        L.active("worker-2", T("09:00"), T("10:20"), step=120)
        L.send("worker-2", T("10:01"), "master", "[worker-2 -> head] 작업을 모두 완료했습니다 보고서를 확인해 주시고 다음 작업을 알려 주세요")
        L.send("worker-2", T("10:01:30"), "master", "[worker-2 -> head] the owner said 「주인님이 말씀하신 그대로 이 작업을 끝까지 하라고 했다」 - done.")
        L.send("master", T("10:02"), "master", "[dept-test head -> CEO] forwarded the CSO notice (before the rule).", socket=L.base_sock)
        L.send("master", T("10:04"), "master", "[dept-test head -> CEO] forwarded the CSO notice (after the rule).", socket=L.base_sock)
        L.send("master", T("10:05"), "master", "[dept-test head -> CEO] [FINAL] unit 9 complete: all items done, none missed.", socket=L.base_sock)
        L.replay(T("10:00"), T("10:10"))
        l5 = L.fin("count", check="L5")
        check("P6 L5: one non-English seat line (a quoted owner sentence is not counted)", sum(c.get("n", 0) for c in l5) == 1, l5)
        l6 = L.fin("count", check="L6")
        check("P6 L6: an upward line without its kind counts from the contract's date only", sum(c.get("n", 0) for c in l6) == 1
              and all(c.get("seat") == "master" for c in l6), l6)
        rows = L.fin("row")
        check("P6 a [FINAL] line is a row for the seat (its content is read, not matched)", [r.get("check") for r in rows] == ["L6"], rows)
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P6 the [FINAL]-vs-open-items check is skipped and the ledger says so", lg and any("F5" in o for o in lg[-1].get("off", [])),
              lg[-1:])
        check("P6 SLOPPY is not NOW", not L.queue("NOW"), L.queue())
    finally:
        L.close()

    # ---------------------------------------------------------------- P7 DAILY
    L = Lane()
    try:
        L.bash("worker-2", T("07:00"), "ls x 2>/dev/null")
        L.end("worker-2", T("07:00:30"))
        L.bash("master", T("07:05"), "grep a b || true")
        L.end("master", T("07:05:30"))
        L.replay(T("06:50"), T("08:10", day=23))
        d = L.queue("DAILY")
        check("P7 one DAILY line per receiver: head (about worker-2) and head office (about the head)",
              len(d) == 2 and len([q for q in d if to_head(L, q)]) == 1 and len([q for q in d if to_office(L, q)]) == 1, d)
        check("P7 ... at the daily hour (08:00), with a file and its sha16", d and all(abs(ep(q["t"]) - T("08:00")) < 1
              and "sha16 " in q["line"] for q in d), d)
        check("P7 no DAILY line on a day whose count is zero", not [q for q in d if ep(q["t"]) >= T("00:00", day=23)], d)
    finally:
        L.close()

    L = Lane()
    try:
        # pin (mutant M27): a slip counted after the day's DAILY line waits for the next day - never a second line the same day
        L.bash("worker-2", T("07:00"), "ls x 2>/dev/null")
        L.end("worker-2", T("07:00:30"))
        L.bash("worker-2", T("09:00"), "ls y 2>/dev/null")
        L.end("worker-2", T("09:00:30"))
        L.replay(T("06:50"), T("10:00"))
        d = L.queue("DAILY")
        check("P7 a slip after the day's DAILY line does not make a second line that day (pin, mutant M27)", len(d) == 1, d)
    finally:
        L.close()

    # ---------------------------------------------------------------- P8 quiet department / proof-of-life
    L = Lane()
    try:
        L.active("worker-2", T("02:00"), T("03:00"), turns=True)
        L.active("cso", T("09:00"), T("16:00"), step=3600, turns=True)
        L.replay(T("10:00"), T("16:00"))
        check("P8 a quiet department (no activity for 6 h): 0 seat wakes", not L.queue("WAKE") and not L.fin("wake"), L.queue())
        check("P8 ... and the twin's ledger line is there every tick (37)", len([x for x in L.ledger() if x.get("by") == "twin"]) == 37)
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("16:00"), step=600)
        L.active("worker-2", T("09:00"), T("16:00"), step=600)
        L.replay(T("10:00"), T("16:00"))
        w = L.fin("wake")
        check("P8 an active department: one proof-of-life wake per 6 h", len(w) == 1 and w[0].get("kind") == "pol", w)
    finally:
        L.close()

    # ---------------------------------------------------------------- P9 a round is bounded
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:00"))
        rc, out = L.run("round", now=T("10:00"))
        lg = L.ledger()
        check("P9 every ledger line states its wall time", lg and isinstance(lg[-1].get("secs"), (int, float)), lg[-1:])
        check("P9 a live round's wall time covers loading the records (load_secs <= secs)", lg and isinstance(lg[-1].get("load_secs"), (int, float))
              and lg[-1]["load_secs"] <= lg[-1]["secs"], lg[-1:])
    finally:
        L.close()
    L = Lane(tweak=lambda c: c.__setitem__("round_hard_stop_secs", 0.001))
    try:
        L.active("master", T("09:00"), T("10:00"))
        rc, out = L.run("round", now=T("10:00"))
        lg = L.ledger()
        check("P9 hard stop -> a failed ledger line and rc 1", rc == 1 and lg and lg[-1].get("rc") == 1 and "failed" in lg[-1],
              (rc, lg[-1:], out[-300:]))
    finally:
        L.close()

    # P9 without SIGALRM (Windows has no signal.setitimer): the round still runs, and the hard stop still writes a failed line
    NOALARM = ("import signal, sys, runpy; [delattr(signal, n) for n in ('setitimer', 'SIGALRM') if hasattr(signal, n)]; "
               "sys.argv = [sys.argv[1]] + sys.argv[2:]; runpy.run_path(sys.argv[0], run_name='__main__')")
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:00"))
        p = subprocess.run([sys.executable, "-I", "-B", "-c", NOALARM, SCRIPT, "round"], env=L.env(T("10:00")), capture_output=True,
                           text=True, timeout=120)
        lg = L.ledger()
        check("P9 a platform without SIGALRM runs the round (rc 0, one ledger line)", p.returncode == 0 and lg and lg[-1].get("rc") == 0,
              (p.returncode, (p.stdout + p.stderr)[-300:]))
    finally:
        L.close()
    L = Lane(tweak=lambda c: c.__setitem__("round_hard_stop_secs", 0.001))
    try:
        L.active("master", T("09:00"), T("10:00"))
        p = subprocess.run([sys.executable, "-I", "-B", "-c", NOALARM, SCRIPT, "round"], env=L.env(T("10:00")), capture_output=True,
                           text=True, timeout=120)
        lg = L.ledger()
        check("P9 ... and its hard stop still writes a failed line, rc 1", p.returncode == 1 and lg and "failed" in lg[-1],
              (p.returncode, lg[-1:], (p.stdout + p.stderr)[-300:]))
    finally:
        L.close()

    # ---------------------------------------------------------------- P10 writes and sends
    L = Lane()
    try:
        deaf_head_lane(L, T("12:40"))
        L.bash("worker-2", T("10:03"), "ls 2>/dev/null")

        def listing():
            out = {}
            for dp, dn, fn in os.walk(L.root):
                for f in fn:
                    p = os.path.join(dp, f)
                    if p in (L.qf, L.log):
                        continue
                    st = os.stat(p)
                    out[p] = (st.st_size, st.st_mtime_ns)
            return out
        b = listing()
        rc, out = L.run("replay", "--from", iso(T("10:00")), "--to", iso(T("10:10")))
        check("P10 a replay without --queue-file is refused and writes nothing", rc == 2 and listing() == b, (rc, out[-200:]))
        L.replay(T("09:50"), T("13:00"))
        L.run("round", now=T("13:10"))
        a = listing()
        changed = [p for p in a if b.get(p) != a[p]] + [p for p in b if p not in a]
        check("P10 the twin writes only under round/overseer/", changed and all(p.startswith(L.ov + os.sep) for p in changed),
              [p for p in changed if not p.startswith(L.ov + os.sep)])
        bad = [c for c in L.cys_calls() if not (c[-2:] == ["status", "--json"] or ("send" in c and "--queued" in c and "--file" in c))]
        check("P10 cys is called only for status --json and send --queued --file", L.cys_calls() and not bad, bad)
    finally:
        L.close()

    # ---------------------------------------------------------------- P11 the seat side
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300)
        L.active("worker-2", T("09:00"), T("09:30"))
        L.text("worker-2", T("09:31"), "Let me look at the next file.")
        L.end("worker-2", T("09:31:10"))
        sf = os.path.join(L.root, "overseer-session.jsonl")   # R-36: only a living seat is woken; its model is known, or the rows get one more
        with open(sf, "w") as fh:
            fh.write(json.dumps({"type": "assistant", "message": {"model": "claude-haiku-5-5", "content": []}}) + "\n")
        x_status(L, [{"role": r, "surface_ref": "surface:%d" % n, "agent_alive": True, "exited": False, "usage": {"session_file": sf}}
                     for r, n in (("master", 1), ("worker-2", 2), ("overseer", 8))])
        L.run("round", now=T("10:10"))
        w = [c for c in L.sends() if "--surface" in c and c[c.index("--surface") + 1] == "surface:8"]
        check("P11 rows to read -> one wake for the overseer seat", len(w) == 1, L.sends())
        rc, out = L.run("rows", "--round", "1")
        check("P11 rows verb prints the round's rows", rc == 0 and "worker-2" in out and "I2" in out, out[-300:])
        rc, out = L.run("grade", "--round", "1", "--row", "1", "--grade", "IDLE", "--why", "quiet 40 min, no wait words",
                        now=T("10:12"))
        check("P11 grade verb appends the seat's grade and a seat ledger line", rc == 0
              and L.jl(os.path.join(L.ov, "seat-grades.jsonl")) and [x for x in L.ledger() if x.get("by") == "seat"], out[-300:])
        n0 = len(L.sends())
        L.run("round", now=T("10:20"))
        new = L.sends()[n0:]
        check("P11 the seat's IDLE grade is escalated unchanged, NOW, to the head",
              len(new) == 1 and new[0][new[0].index("--to") + 1] == "master" and L.fin("open", grade="IDLE", seat="worker-2"), new)
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300)
        L.active("worker-2", T("09:00"), T("09:30"))
        L.text("worker-2", T("09:31"), "Let me look at the next file.")
        L.run("round", now=T("10:10"))
        L.run("grade", "--round", "1", "--row", "1", "--grade", "CLEAN", "--why", "it said it reads a long file", now=T("10:12"))
        n0 = len(L.sends())
        L.run("round", now=T("10:20"))
        check("P11 a CLEAN grade escalates nothing", len(L.sends()) == n0 and not L.fin("open", grade="IDLE"), L.sends()[n0:])
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("11:00"), step=300)
        L.active("worker-2", T("09:00"), T("09:30"))
        L.text("worker-2", T("09:31"), "Let me look at the next file.")
        for hm in ("10:10", "10:20", "10:30"):
            L.run("round", now=T(hm))
        op = L.fin("open", grade="STOPPED", seat="overseer")
        check("P11 rows not graded 2 rounds after the wake -> STOPPED about the overseer seat, to the head office",
              len(op) == 1 and op[0].get("to") == "head-office"
              and [c for c in L.sends() if "--socket" in c and c[c.index("--socket") + 1] == L.base_sock], (op, L.sends()))
        L.run("round", now=T("11:10"))
        cnt = L.fin("count", check="T0")
        check("P11 missed twin ticks are counted (40 min gap = 3 missed)", cnt and cnt[-1].get("n") == 3, cnt)
    finally:
        L.close()

    # ---------------------------------------------------------------- P12 S2 mid-turn stall
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:30"), step=300)
        L.active("worker-2", T("09:00"), T("09:55"))
        L.tool_use("worker-2", T("10:00"), "cargo test")
        L.active("worker-3", T("09:00"), T("09:55"))
        L.bash("worker-3", T("10:00"), "long job", bg=True)
        L.end("worker-3", T("10:00:20"))
        L.replay(T("09:50"), T("10:20"))
        op = L.fin("open", grade="STOPPED")
        check("P12 a turn waiting 20 min on a tool with no record -> STOPPED S2 to the head",
              len(op) == 1 and op[0].get("seat") == "worker-2" and op[0].get("check") == "S2"
              and [q for q in L.queue("NOW") if to_head(L, q)], (op, L.queue()))
        check("P12 a background job with a closed turn is not a stall", not [o for o in op if o.get("seat") == "worker-3"], op)
    finally:
        L.close()

    L = Lane()
    try:
        # pin (mutant M04): a turn whose last record is a tool started in the background is not a stall
        L.active("master", T("09:00"), T("10:30"), step=300)
        L.active("worker-2", T("09:00"), T("09:55"))
        L.tool_use("worker-2", T("10:00"), "long job", bg=True)
        L.replay(T("09:50"), T("10:20"))
        check("P12 a tool started in the background (no result yet) is not a stall", not L.fin("open", grade="STOPPED"), L.fin("open"))
    finally:
        L.close()
    L = Lane()
    try:
        # pin (mutant M09; P1 instrument fault 5): the hash belongs to ANOTHER file of the folder the line names - not a false report
        ev_dir = os.path.join(L.pack, "round", "_evidence", "T")
        os.makedirs(ev_dir)
        for name, body in (("report.md", "real report\n"), ("ACCEPTANCE.md", "accepted\n")):
            with open(os.path.join(ev_dir, name), "w") as fh:
                fh.write(body)
            os.utime(os.path.join(ev_dir, name), (T("09:00"), T("09:00")))
        L.active("master", T("09:00"), T("10:20"), step=120)
        L.active("worker-2", T("09:00"), T("10:20"), step=120)
        L.send("worker-2", T("10:05"), "master", "[worker-2 -> head] T DONE: round/_evidence/T/report.md and the acceptance sha16 %s" % h16("accepted\n"))
        L.run("round", now=T("10:10"))
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P4 a hash of another file in the named folder is not a false report (counted f_other)",
              not L.fin("open", grade="FALSE_REPORT") and lg and lg[-1].get("f_other") == 1, (L.fin("open"), lg[-1:]))
    finally:
        L.close()

    # ---------------------------------------------------------------- P13 I2 / I1
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:40"), step=300)
        for w in ("worker-2", "worker-3"):
            L.active(w, T("09:00"), T("10:00"))
        L.active("cso", T("09:00"), T("10:00"), turns=True)
        L.active("worker-4", T("09:00"), T("09:50"))
        L.text("worker-2", T("10:00:30"), "Done and reported; waiting for the head's word.")
        L.text("worker-3", T("10:00:30"), "Let me look at the next file.")
        L.deliver("worker-4", T("10:00"), "[impl-ticket] Read and follow /x/TICKET-T4.md")
        L.text("worker-4", T("10:00:20"), "Understood.")
        L.end("worker-4", T("10:00:30"))
        L.replay(T("09:50"), T("10:40"))
        rows = L.fin("row")
        got = sorted((r.get("seat"), r.get("check")) for r in rows)
        check("P13 rows: worker-3 I2 (no wait words) and worker-4 I1 (no start) - nothing for worker-2 or the CSO",
              got == [("worker-3", "I2"), ("worker-4", "I1")], got)
        check("P13 IDLE is never NOW by code alone", not L.queue("NOW") and not L.fin("open", grade="IDLE"), L.queue())
        w = L.fin("wake")
        check("P13 rows 20 min apart (10:20, 10:40) give ONE seat wake - at most one per 30 min (pin, mutant M17)",
              [x.get("kind") for x in w] == ["rows"] and len(L.queue("WAKE")) == 1, w)
    finally:
        L.close()

    # ---------------------------------------------------------------- P14 S4 from status
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:10"))
        L.active("worker-2", T("09:00"), T("10:10"))
        with open(L.status, "w") as fh:
            json.dump({"surfaces": [{"role": "master", "surface_ref": "surface:1", "agent_alive": True, "exited": False},
                                    {"role": "worker-2", "surface_ref": "surface:2", "agent_alive": False, "exited": True}]}, fh)
        L.run("round", now=T("10:10"))
        op = L.fin("open", grade="STOPPED", seat="worker-2")
        check("P14 a dead seat in status -> STOPPED S4, NOW, to the head", len(op) == 1 and op[0].get("check") == "S4"
              and [c for c in L.sends() if c[c.index("--to") + 1] == "master"], (op, L.sends()))
    finally:
        L.close()
    L = Lane()
    try:
        L.active("master", T("09:00"), T("10:10"))
        L.replay(T("10:00"), T("10:10"))
        lg = [x for x in L.ledger() if x.get("by") == "twin"]
        check("P14 in a replay S4 is off and the ledger says so", lg and any("S4" in o for o in lg[-1].get("off", [])), lg[-1:])
    finally:
        L.close()

    # ---------------------------------------------------------------- P15 thresholds are data
    def deaf20(cfg):
        cfg["thresholds_secs"]["deaf"] = 1200
    L = Lane(tweak=deaf20)
    try:
        deaf_head_lane(L, T("12:40"))
        L.replay(T("09:50"), T("11:00"))
        op = L.fin("open", grade="STOPPED")
        msgs = L.fin("msg", id=op[0]["id"]) if op else []
        check("P15 a 20-minute deaf threshold in the data file raises at 10:30 instead of 10:40",
              msgs and abs(ep(msgs[0]["t"]) - T("10:30")) < 1, msgs)
    finally:
        L.close()

    fix1_cases()
    b19_s1_cloud()
    b19_s1_codex2()
    b19_s1_gemini()
    b19_t1_boundary()
    b19_t2_recovery()
    b19_s3_alignment()
    b19_tgt_read_tail()   # 19b TARGETED - placed away from the safe-io unit patch's context lines (gemini P2-2b)
    b19_s6_model_guard()
    b19_s6_phoenix_pin()
    b19_fix1_v4()
    b19_fix1_v3_session_start()
    safeio_p3()
    safeio_fix1()
    safeio_fix1_close()
    refl_f7_base_lane()
    p7_claimcheck()
    p7_alias_end_to_end()
    p7_record_end_to_end()
    p7_claim_readers()
    p7_fix1_m1_part_scope()
    p7_fix1_m2_post_send_mtime()
    r12a_w28f7_bind_rows()
    r12b_f0181_bind_rows()
    r12b_f0181_dispatch_rows()
    s8_session_pick()
    p7_row29_exact_scope()
    p7_row29_scope_binding()

    if FAILS:
        print("FAILED %d: %s" % (len(FAILS), ", ".join(FAILS)))
        sys.exit(1)
    print("OVERSEER-OK")


if __name__ == "__main__":
    main()
