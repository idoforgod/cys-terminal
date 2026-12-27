# A9421 step 9, trial only (goes into no release): who holds a role after which start? The same cases on Windows (GitHub) and on a Mac; the Mac is the measure.
# Usage: pinrole.py <group> <Windows: folder for the proof | Mac: a new home folder>. One group per machine / home, each with a service of its own:
#   head   = the heart of this trial: a head and a cso, /clear, /clear, restart, /clear, restart. After every /clear the saved conversation (the pin), after every restart the conversation it really opens.
#            The line for the head goes the way of the product: into the queue, from there into the window, to the program, to the hook, to the service
#   head-0158 = the same steps with the published 0.15.8 and its own hook: it must SHOW the fault, else the job proves nothing
#   own    = a worker, a head and a cso in their own seats: start, /clear, /compact, restart of the service (the head's and the cso's hook also asks claim-role)
#   beside = a new window beside a living worker and a living head: without a role, with CYS_ROLE=master, with CYS_ROLE=worker; and claim-role master asked from there
#   empty  = the worker's and the head's program have ended, their windows stand empty, one line waits for the worker: two new windows, one after the other
#   race   = the worker's window stands empty: two new windows start at the same moment
#   lane   = an empty worker's window in a department; a new window of the BASE, then a new window of the department
#   gone   = the hook without a service, and with a `cys` that is silent or does not know the question
#   wrapper = the first case of "beside", Claude started through a wrapper that calls the program (Windows: claude.cmd, as npm makes it)
#   two    = CYS_ROLE=worker in the window the service knows as worker-2 (correction); then two empty worker windows and a new one (nothing is taken)
# In "beside" and "wrapper" the service is asked what it takes the LIVING seats for, 125 s after the last key: "empty" for one of them = STOP (second reader, b1).
# A line "KNOWN" is a known difference and is not compared: PowerShell keeps the folder its process was started in when the user changes the folder (b5).
# A line "ROW <name> | <facts>" is judged by rows.py against table.json, the table that was fixed before the run; everything else is for the reader. This script itself is red only when it broke off.
# A line for a window counts as typed only when the program in the window has noted it. When the service leaves it in the queue, that is said in a row of its own ("arrived": false), and the line is given by hand so that what comes after it can still be measured.
# Processes: only the services this script started itself are ended, each by its own number. No window is closed, nothing is removed.
import hashlib, json, os, re, shutil, subprocess, sys, threading, time
group, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__)); assert group in ("head", "head-0158", "own", "beside", "empty", "race", "lane", "gone", "wrapper", "two")
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
WIN = os.name == "nt"; END = time.time() + float(os.environ.get("A9421_LIMIT", 7200)); T0 = time.time(); X = ".exe" if WIN else ""
MENDED = "efc7051f36e3a56d674348c724eca2739e45e4dad5dc4c2612e00cc333ca3ba5"  # hooks/session-start.sh of the commit under test
OLDHOOK = "5c696cf2a63111b4e14780912b66254a243d4c2e2b4d4d3b48b8f69b5ca51f1d"  # the same file of the published 0.15.8
CONTROL = group == "head-0158"; HOOKSUM = OLDHOOK if CONTROL else MENDED
if WIN:
    HOME = os.environ["USERPROFILE"]; APP = os.environ["A9421_APP"]; OUTDIR = sys.argv[2]; BIN = os.path.join(HOME, "standin"); BASE = dict(os.environ, PATH=BIN + ";" + APP + ";" + os.environ["PATH"], A9421_HOME=HOME)
    BASE_PACK, BASE_SOCK, LANE_SOCK = os.path.join(HOME, ".cys", "pack"), r"\\.\pipe\cys", r"\\.\pipe\cys-dept-9"
else:
    HOME = sys.argv[2]; assert not os.path.exists(HOME); APP = "/Applications/cys.app/Contents/MacOS"; OUTDIR = os.getcwd(); BIN = HOME + "/bin"; P = BIN + ":/usr/bin:/bin:/usr/sbin:/sbin"
    for d in (BIN, HOME + "/tmp", HOME + "/config", HOME + "/captures", HOME + "/.local/state/cys", HOME + "/.local/state/cys-dept-dept-9"): os.makedirs(d, exist_ok=True)
    for f in (".zprofile", ".zshrc"): open(HOME + "/" + f, "w").write('export PATH="%s"\n' % P)
    os.symlink(APP + "/cys", BIN + "/cys"); BASE_PACK, BASE_SOCK, LANE_SOCK = HOME + "/.cys/pack", HOME + "/.local/state/cys/cys.sock", HOME + "/.local/state/cys-dept-dept-9/cys.sock"
    BASE = {"HOME": HOME, "PATH": P, "SHELL": "/bin/zsh", "TERM": "xterm-256color", "LANG": "en_US.UTF-8", "USER": "tester", "LOGNAME": "tester", "TMPDIR": HOME + "/tmp", "CYS_NO_OFFICE_BRIDGE": "1", "CYS_NO_PERSONAL_HOOK_MERGE": "1",
            "PYTHONDONTWRITEBYTECODE": "1", "CYS_CONFIG_DIR": HOME + "/config", "CYS_PACK_CAPTURES_DIR": HOME + "/captures", "A9421_HOME": HOME}
BASE["CYS_NO_AUTOSTART"] = "1"
for k in [k for k in BASE if k.startswith(("CYS_", "AITERM_", "CLAUDE")) and k not in ("CYS_NO_AUTOSTART", "CYS_NO_OFFICE_BRIDGE", "CYS_NO_PERSONAL_HOOK_MERGE", "CYS_CONFIG_DIR", "CYS_PACK_CAPTURES_DIR", "CLAUDE_CODE_GIT_BASH_PATH")]: del BASE[k]
LANE_PACK, LANE_ACC, BASE_ACC = [os.path.join(HOME, ".cys", n) for n in ("pack-dept-dept-9", "claude-default-dept-9", "claude")]
GOT, WD = os.path.join(HOME, "got"), os.path.join(HOME, "live"); CYS, CYSD = os.path.join(APP, "cys" + X), os.path.join(APP, "cysd" + X)
for d in (GOT, WD, BIN, LANE_PACK, LANE_ACC, BASE_PACK, BASE_ACC): os.makedirs(d, exist_ok=True)
if group == "lane": json.dump({"depts": {"dept-9": {"socket": LANE_SOCK, "pack_dir": LANE_PACK, "role": "dept-9", "reserved_at": 1.0, "account_dir": LANE_ACC, "cwd": WD, "display_name": "stand-in"}}}, open(os.path.join(HOME, ".cys", "depts.json"), "w"))  # only here, as in the first trial, where this group was green and nothing of a dept-9 came up; a restore elsewhere would start that department by itself
ENV = {"base": dict(BASE, CYS_SOCKET=BASE_SOCK, CYS_PACK_DIR=BASE_PACK, CYS_ACCOUNT_DIR=BASE_ACC), "lane": dict(BASE, CYS_SOCKET=LANE_SOCK, CYS_PACK_DIR=LANE_PACK, CYS_ACCOUNT_DIR=LANE_ACC)}
PACK = {"base": BASE_PACK, "lane": LANE_PACK}
REAL = os.path.join(BIN, "real") if group == "wrapper" else BIN; os.makedirs(REAL, exist_ok=True); shutil.copy2(os.path.join(here, "claude" + X if WIN else "claude-mac"), os.path.join(REAL, "claude" + X))
if group == "wrapper":
    w = os.path.join(BIN, "claude.cmd" if WIN else "claude"); open(w, "w", newline="").write('@ECHO off\r\n"%~dp0real\\claude.exe" %*\r\n' if WIN else '#!/bin/sh\n"$(dirname "$0")/real/claude" "$@"\n'); os.chmod(w, 0o755)
STATE = os.path.join(os.environ["LOCALAPPDATA"], "cys") if WIN else HOME + "/.local/state/cys"
if not WIN and os.environ.get("A9421_CUTTER"): shutil.copy2(os.environ["A9421_CUTTER"], BIN + "/timeout")  # rehearsal: a `timeout` that cuts the line of parents, as the one of Windows does
OUT = open(os.path.join(OUTDIR, "proof-role-%s.txt" % group), "a", encoding="utf-8")
def say(*a):
    l = "%5.1fs " % (time.time() - T0) + " ".join(str(x) for x in a).replace(HOME, "~"); print(l, flush=True); OUT.write(l + "\n"); OUT.flush()
def row(name, **facts): say("ROW", name, "|", json.dumps(facts, ensure_ascii=False, sort_keys=True))
def cys(*a, at="base", t=120, **e):
    try: p = subprocess.run([CYS, *a], env=dict(ENV[at], **e), cwd=WD, capture_output=True, timeout=t, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired: return -1, "no answer in %d s" % t
    return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace").strip()
def until(f, s):
    t = time.time()
    while time.time() - t < s and time.time() < END:
        r = f()
        if r: return r
        time.sleep(0.7)
def log(): p = os.path.join(GOT, "log"); return [l.split("|", 4) for l in open(p, encoding="utf-8", errors="replace").read().splitlines()] if os.path.exists(p) else []
def lost(why):
    say("NOT MEASURED:", why); print("::error title=role-%s NOT MEASURED::%s" % (group, why))
    say("the queue:", cys("queue", "list", t=20)[1][:1500])
    for f in ("log", "hook.out", "hook.err", "cysd-base.log", "cysd-lane.log"):
        p = os.path.join(GOT, f)
        if os.path.exists(p): say("--", f); say(open(p, encoding="utf-8", errors="replace").read()[-3000:])
    for at in D:
        say(at, "list", cys("list", at=at, t=20)[1][:1500])
        for r in cys("list", at=at, t=20)[1].splitlines()[:6]: say("screen", r.split("\t")[0], cys("read-screen", "--surface", r.split("\t")[0], at=at, t=20)[1][-900:])
    raise SystemExit(1)
D = {}; VERSION = {}
def told(*a): c, o = cys(*a); return o if c == 0 and o else ""  # an empty or a failed answer of cys: the field stays empty, its row is red, the script goes on
def measured(hook): v, i = told("--version"), told("identify"); return {"version": v.split()[-1] if v else None, "service": (re.search(r'"version": *"([^"]+)"', i) or [None, None])[1], "hook": hook}
def start(at="base"):
    so = open(os.path.join(GOT, "cysd-%s.log" % at), "ab"); D[at] = subprocess.Popen([CYSD], env=ENV[at], cwd=HOME, stdin=subprocess.DEVNULL, stdout=so, stderr=so, **({"creationflags": 0x08000000} if WIN else {}))
    if not until(lambda: cys("list", at=at, t=30)[0] == 0, 90): lost("the service of the %s does not answer" % at)
    say("service of the", at, cys("--version", at=at)[1], "number", D[at].pid, "answers")
    h = os.path.join(PACK[at], "hooks", "session-start.sh")
    if not until(lambda: os.path.exists(h), 60): lost("no pack with the hook for the " + at)
    if not WIN and not CONTROL: shutil.copy2(os.path.join(here, "session-start.mended.sh"), h)  # the app on this Mac is 0.15.8; on Windows the setup under test brings the file itself
    s = hashlib.sha256(open(h, "rb").read()).hexdigest(); say("hook of the", at, s)
    if s != HOOKSUM: say("NOTE: the hook in the pack is not the one this job is about; it is measured all the same, the row below says so")
    if at == "base" and not VERSION: VERSION.update(measured(s)); row("what is measured", **VERSION)
    if not WIN and not CONTROL and os.environ.get("A9421_CUTTER"): b = open(h, "rb").read(); assert b.count(b"msys*|cygwin*)") >= 1; open(h, "wb").write(b.replace(b"msys*|cygwin*)", b"msys*|cygwin*|darwin*)")); say("REHEARSAL on a Mac: the mended line answers here too")
    q = ('bash "%s"' % h.replace("\\", "/")) if WIN else "sh '%s'" % h; st = os.path.join(PACK[at], "hooks", "cys-statusline.sh")
    for k, v in (("hook", q), ("status", ('bash "%s"' % st.replace("\\", "/")) if WIN else "sh '%s'" % st)): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
def stop(at, hard=False):  # hard = at once, as every end on Windows is; own child, by its number
    d = D.pop(at); d.kill() if hard else d.terminate(); d.wait(120); say("service", d.pid, "ended by its number:", d.returncode); time.sleep(2)
def typed(sid, text, at="base"):  # the exit code and the words of both calls are kept. "queue" = the service has put the line into the window's queue; that is not yet typed
    a = cys("send", "--surface", sid, text, at=at, t=30); time.sleep(0.7); b = cys("send-key", "--surface", sid, "Return", at=at, t=30)
    way = "queue" if a[0] == 0 and a[1].startswith("QUEUED") else "direct" if a[0] == b[0] == 0 and a[1].startswith("OK") else "refused"
    say("line for", sid, ascii(text[:60]), "|", way, "| send rc", a[0], a[1][:160].replace("\n", " / "), "| Return rc", b[0], b[1][:90].replace("\n", " / ")); return way
def waiting(sid=None, at="base"):  # what lies undelivered in the queue, from the product's own list; None = it did not say
    c, o = cys("queue", "list", "--json", "--full", *(("--surface", sid) if sid else ()), at=at, t=30)
    try: return json.JSONDecoder().raw_decode(o[o.index("["):])[0] if c == 0 else None
    except ValueError: return None
def bring(sid, text, kind, at="base"):  # a line for the program in a window, up to the program's own note that it has done it. Gives back: that note or None, the facts for the row about the line, and how it came: queue, direct, file or None
    n, t = len(log()), time.time(); way = typed(sid, text, at); r = did(kind, None, n, sid, 200 if way == "queue" else 100); say("   seconds until it was done:", "%.0f" % (time.time() - t) if r else "NOT DONE", "|", text, "for", sid); facts = {"way": way, "arrived": bool(r)}
    if r: return r[0], facts, way
    p = os.path.join(STATE, "queue-blocked.json"); q = waiting(sid, at) or []
    say("NOT ARRIVED:", text, "for", sid, "| the queue holds:", [{k: str(e.get(k))[:120] for k in ("age_secs", "blocked_by", "remedy_code", "draft_visible")} for e in q]); say("   blocked:", open(p, encoding="utf-8").read()[:900] if os.path.exists(p) else "no such file"); say("   the console on the cursor:", [l[4] for l in log() if l[3] == "SCREEN" and l[2] == sid][-1:])
    if way == "queue": say("   taken out of the queue, so that it does not come late:", cys("queue", "clear", sid, at=at, t=30))
    r = did(kind, None, n, sid, 1)
    if r: return r[0], facts, way  # it came while we looked: still not in time, so the row stays red
    open(os.path.join(GOT, "hand-" + sid.split(":")[1]), "w", encoding="utf-8", newline="\n").write(text + "\n"); r = did(kind, None, n, sid, 120); say("given by the file:", bool(r)); return (r[0] if r else None), facts, ("file" if r else None)
def roles(at="base"):  # surface -> role, only windows that live
    r = {}
    for l in cys("list", at=at)[1].splitlines():
        c = l.split("\t")
        if len(c) > 3 and c[0].startswith("surface:") and c[3] == "exited=false": r[c[0]] = c[1].replace("role=", "").strip("- ") or "none"
    return r
STOPS = []
def taken_for(at="base", **sids):  # what the SERVICE takes a living seat for: it judges by the programs below the window's shell
    c, o = cys("status", "--json", at=at, t=60); d = {s["surface_ref"]: s for s in json.JSONDecoder().raw_decode(o[o.index("{"):])[0]["surfaces"]}; r = {k: d.get(v, {}).get("seat") for k, v in sids.items()}
    say("the service on the living seats:", {k: {f: d.get(v, {}).get(f) for f in ("seat", "agent_alive", "seat_agent", "idle_secs", "pending_input_human_bytes")} for k, v in sids.items()})
    for k, v in r.items():
        if v != "occupied": STOPS.append("%s is living and the service says %s" % (k, v)); say("STOP:", STOPS[-1])
    return r
def words(since, sid):  # what the hook said about the role in THIS window since that place of the file: only the lines that speak of it. "heard" = the window's hook said anything at all: without it an empty answer is no answer
    p = os.path.join(GOT, "hook.out"); t = open(p, "rb").read()[since:].decode("utf-8", "replace") if os.path.exists(p) else ""; keep = []; on = mine = heard = False
    for l in t.splitlines():
        if l.startswith("#WORDS "): f = l.split(); mine = sid is None or f[1] == sid; heard = heard or mine and int(l.split("bytes=")[1].split()[0]) > 0; on = False; continue
        if not mine: continue
        if l.startswith("■"): on = l.startswith(("■ 고지", "■ 역할 주소 상실", "■ CYSJavis 역할 각성"))
        elif not l.startswith("  ") and not (keep and on and "역할 주소 상실" in "".join(keep[-3:])): on = False
        if on: keep.append(l.replace(HOME, "~").replace(HOME.replace("\\", "/"), "~").rstrip())
    return {"said": keep, "heard": heard}
def place(): p = os.path.join(GOT, "hook.out"); return os.path.getsize(p) if os.path.exists(p) else 0
def answers(): c = cys("list", t=20)[0]; return None if c == -1 else c == 0  # no answer in time is not "no service"
def did(kind, src, n, sid=None, s=240): return until(lambda: [l for l in log()[n:] if l[3] == kind and (src is None or "source=" + src in l[4]) and (sid is None or l[2] == sid)], s)
def seconds(l): return float(re.search(r" ([0-9.]+)s (?:input|shell)=", l[4]).group(1))
def launch(role, at="base", must=True):
    n, w = len(log()), place(); c, o = cys("launch-agent", "--role", role, "--agent", "claude", "--cwd", WD, at=at, t=300); say("launch-agent", role, "rc", c, "|", o[-250:].replace("\n", " / "))
    r = did("RAN", "startup", n); sid = r[0][2] if r else None
    if not sid or not did("READY", None, n, sid): must and lost("the %s did not start" % role); say("NOT MEASURED: the %s did not start" % role); return None, {}
    time.sleep(3); say("hook of", role, sid, seconds(r[0]), "s"); return sid, words(w, sid)
def window(at="base", cwd=None): c, o = cys("new-surface", "--cwd", cwd or WD, at=at); m = re.search(r"surface:\d+", o) or lost("no new window: " + o[:300]); time.sleep(4); return m.group(0)
def begin(sid, role=None, at="base"): typed(sid, "claude" if role is None else "$env:CYS_ROLE='%s'; claude" % role if WIN else "CYS_ROLE=%s claude" % role, at=at)
def fresh(role=None, at="base", from_folder=None):  # a window opened by hand, Claude started by hand in it; from_folder = opened there, then the user changes to the seats' folder
    sid = window(at, from_folder); from_folder and (typed(sid, "cd '%s'" % WD, at=at), time.sleep(2)); n, w = len(log()), place(); begin(sid, role, at); r = did("RAN", "startup", n, sid) or lost("the program did not start in the new window"); did("READY", None, n, sid); time.sleep(3); say("hook of the new window", sid, seconds(r[0]), "s"); return sid, words(w, sid)
def again(sid, what, at="base"):  # /clear or /compact in a window: what its hook said, and the facts about the line itself
    n, w = len(log()), place(); r, facts, how = bring(sid, "/" + what, {"clear": "CLEARED", "compact": "COMPACTED"}[what], at)
    if not r: say("NOT MEASURED: /%s did not come to its end in" % what, sid); return facts
    time.sleep(3); h = did("RAN", what, n, sid, 1); say("hook at /" + what, sid, h and seconds(h[0]), "s, the line came by:", how); return dict(words(w, sid), **facts)
def age(s): say("waiting %d s: a window younger than 120 s is never taken over" % s); time.sleep(s)
def end(sid, at="base"): r, facts, how = bring(sid, "/exit", "EXIT", at); r or lost("the program did not end"); say("the program in", sid, "has ended, its window stays; the line came by:", how); return facts
FAST = lambda sid, src: max([seconds(l) for l in log() if l[3] == "RAN" and l[2] == sid and "source=" + src in l[4]] or [999]) < 25
def left(role, text): c, o = cys("send", "--queued", "--to", role, text); say("queued line for the", role, "rc", c, "|", o[:200]); return c == 0
def the_line_that_waited(n, laid):  # known by its own text: other texts of the product come into these windows too
    here = lambda: [l for l in log()[n:] if l[3] == "TYPED" and "[test] the one line that waits for the worker" in l[4]]; until(here, 150); time.sleep(25); got = here(); say("all lines typed into the windows:", [(l[2], l[4][:90]) for l in log()[n:] if l[3] == "TYPED"]); r = roles()
    row("the line that waited", laid_down=laid, arrived=bool(got), delivered=len(got), to=sorted({r.get(l[2]) or "a window that is gone" for l in got}))
# --- the heart
def events(sid):  # what the service itself said about the saved conversation of this window, from the client's own stream since its start; the client is my child and is ended after 4 s
    p = subprocess.Popen([CYS, "events", "--after-seq", "0"], env=ENV["base"], cwd=WD, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL); rows = []
    def read():
        for l in p.stdout:
            try: rows.append(json.loads(l))
            except ValueError: pass
    t = threading.Thread(target=read, daemon=True); t.start(); time.sleep(4); p.kill(); p.wait(); t.join(3)
    return [(r.get("seq") or 0, r["name"], r.get("payload") or {}) for r in rows if (r.get("name") or "").startswith("usage.session_") and (r.get("payload") or {}).get("surface_ref", sid) == sid]
def saved(role):  # the record of the seat in the service's own file: what a restart will go by
    try: e = [e for e in json.load(open(os.path.join(STATE, "topology.json"), encoding="utf-8"))["entries"] if e.get("role") == role]
    except (OSError, ValueError, KeyError) as x: say("   topology.json:", repr(x)[:160]); return None
    return e[0] if len(e) == 1 else None
def which(now, first, new): return "EMPTY" if not now else "THE NEW ONE" if now == new else "THE FIRST" if now == first else "ANOTHER: " + now
def cleared(role, sid, k, first):
    if not sid: return say("NOT MEASURED: /clear %d, there is no window of the %s" % (k, role))
    top, n = max([e[0] for e in events(sid)] or [0]), len(log()); r, facts, how = bring(sid, "/clear", "CLEARED"); row("/clear %d for the %s, the line itself" % (k, role), **facts)
    if not r: return say("NOT MEASURED: no /clear in the window of the %s, by no way" % role)
    new = r[4]; until(lambda: (saved(role) or {}).get("session_id") == new, 15); e = saved(role); ev = [e for e in events(sid) if e[0] > top]
    for l in log()[n:]:
        if l[2] == sid and l[3] == "RAN": say("   ", l[4])
    for s, name, p in ev: say("    EVENT seq", s, name, json.dumps(p, ensure_ascii=False))
    moved = [p for _, name, p in ev if name == "usage.session_repinned" and p.get("to") == new and p.get("persisted")]; stayed = [p for _, name, p in ev if name == "usage.session_repin_skipped" and new in (p.get("transcript") or "")]
    say("the record of the", role, "| new conversation", new, "| saved", (e or {}).get("session_id"), "| start record", ((e or {}).get("launch_witness") or {}).get("session_id"))
    row("/clear %d for the %s, the saved conversation" % (k, role), line_came_by=how, service_said="MOVED" if moved else "STAYED" if stayed else None, by=(moved or stayed or [{}])[0].get("source" if moved else "reason"), saved_is_the_new_one=None if e is None else e.get("session_id") == new, saved_is=None if e is None else which(e.get("session_id"), first, new))
def opened(rows, want, first):  # what one window's program did since the restart, by its own notes. Asking for a conversation is not opening it: only READY counts, and only with the conversation it was asked for
    s, r, x = [[l for l in rows if l[3] == kind] for kind in ("START", "READY", "REFUSED")]
    if not s: return None
    w = s[-1][4].split(); asked = w[w.index("--resume") + 1] if "--resume" in w[:-1] else None; r = [l for l in r if l[1] == s[-1][1]]
    if not r: return "REFUSED: " + x[-1][4] if x else "NOT READY: " + (asked or "a new one")
    if asked != r[-1][4]: return "A NEW ONE" if not asked else "ASKED FOR %s, OPEN IS %s" % (asked, r[-1][4])
    return None if not want or want == first else "THE NEWEST" if asked == want else "THE FIRST" if asked == first else "ANOTHER: " + asked
def reboot(k, first, seats, m):  # m = where the present programs begin in the log. the service ends and comes back; what does each seat open? The newest conversation is known from the program itself, and only when a /clear really came since the last start
    want = {}
    for role, sid in seats.items(): c = [l[4] for l in log()[m:] if l[2] == sid and l[3] == "CLEARED"] if sid else []; want[role] = c[-1] if c else None
    say("before restart %d, the newest conversation of each:" % k, want); n = len(log()); stop("base", hard=True); start(); c, o = cys("restore", "--include-master", t=300, CYS_RESTORE_AUTO="1"); say("restore rc", c, "|", o.replace("\n", " / ")); back = {}
    def of(role): w = [s for s, r in roles().items() if r == role]; return next((l for l in log()[n:] if l[3] == "START" and l[2] in w), None)
    for role in seats:
        s = until(lambda: of(role), 150); mine = lambda: [l for l in log()[n:] if s and l[2] == s[2]]; ready = s and until(lambda: any(l[3] == "READY" for l in mine()) or any(l[3] == "REFUSED" for l in mine()), 180) and did("READY", None, n, s[2], 10); back[role] = s[2] if ready else None; say("restart %d," % k, role, s and s[2], [(l[3], l[4][-200:]) for l in mine() if l[3] in ("START", "READY", "REFUSED")])
        what = opened(mine(), want[role], first.get(role)) if s else "HELD, no program" if role + ": hold" in o else None
        row("restart %d, what the %s opens" % (k, role), opens=what, the_newest_was=want[role] and "made by /clear in this window")
    time.sleep(14); return back, n
try:
    say("GROUP", group, time.strftime("%m-%d %H:%M:%S"), sys.platform, "python", sys.version.split()[0])
    if WIN:
        row("the setup that was installed", sha256=os.environ.get("A9421_SETUP_SHA256"))
        if cys("list", t=30)[0] == 0: c, o = cys("daemon", "uninstall", t=90); say("a service was up already; daemon uninstall rc", c, "|", o[-160:]); until(lambda: cys("list", t=30)[0] != 0, 60) or lost("the first service does not end")
    if group != "gone": start()
    if group in ("head", "head-0158"):
        first, seats = {}, {}
        for role in ("master", "cso"): seats[role], w = launch(role, must=False); first[role] = next((l[4] for l in log() if l[3] == "READY" and l[2] == seats[role]), None); row("start of the %s" % role, role=roles().get(seats[role]), first_conversation=first[role] and "known", **w)
        time.sleep(14); m = 0  # the service reads the first conversation with its next look
        for k in (1, 2):
            for role, sid in seats.items(): cleared(role, sid, k, first.get(role))
        seats, m = reboot(1, first, seats, m)
        for role, sid in seats.items(): cleared(role, sid, 3, first.get(role))
        reboot(2, first, seats, m)
    if group == "own":
        seats = {}
        for role in ("worker", "master", "cso"): seats[role], w = launch(role); row("start of the %s in its own seat" % role, role=roles().get(seats[role]), **w)
        for what in ("clear", "compact"):
            for role, sid in seats.items(): w = again(sid, what); row("/%s of the %s" % (what, role), role=roles().get(sid), hook_under_25_s=FAST(sid, what), **w)
        n, w = len(log()), place(); stop("base"); start(); c, o = cys("restore", "--include-master", t=300, CYS_RESTORE_AUTO="1"); say("restore rc", c, "|", o[-500:].replace("\n", " / "))
        back = lambda: {l[2] for l in log()[n:] if l[3] == "READY"}; until(lambda: len(back()) == 3, 240) or lost("not all three seats came back"); time.sleep(5); ws = [words(w, s) for s in back()]
        row("after the restart of the service", roles=sorted(roles().values()), said=sorted({l for x in ws for l in x["said"]}), heard=all(x["heard"] for x in ws))
    if group in ("beside", "wrapper"):
        worker, _ = launch("worker"); master, _ = launch("master"); age(125); row("what the service takes the living seats for", **taken_for(worker=worker, head=master))
        a, w = fresh(); r = roles(); row("a new window beside a living worker and a living head", its_role=r.get(a), worker=r.get(worker), head=r.get(master), **w); row("the same question afterwards", **taken_for(worker=worker, head=master, the_new_window=a))
    if group == "beside":
        w = again(a, "clear"); r = roles(); row("the same window after /clear", its_role=r.get(a), worker=r.get(worker), head=r.get(master), **w)
        for role, sid in (("master", master), ("worker", worker)): b, w = fresh(role); r = roles(); row("a new window with CYS_ROLE=%s beside the living one" % role, its_role=r.get(b), the_living_one=r.get(sid), **w)
        probe = 'bash "%s"' % os.path.join(here, "claim.sh").replace("\\", "/") if WIN else "sh '%s/claim.sh'" % here
        for role in ("master", "cso"):
            open(os.path.join(GOT, "cmd-probe"), "w", encoding="utf-8", newline="\n").write('%s "%s" %s' % (probe, BASE_PACK.replace("\\", "/"), role)); f = os.path.join(GOT, "probe.out"); open(f, "wb").close(); n = len(log()); typed(a, "/probe"); did("PROBED", None, n, a, 120) or lost("the probe did not end")
            r = roles(); row("claim-role %s asked from that window by the hook's own line" % role, answer=open(f, encoding="utf-8", errors="replace").read().replace(a, "surface:ITS").replace(master, "surface:HEAD").replace("live " + master.replace(":", " "), "live surface HEAD").splitlines() or None, its_role=r.get(a), head=r.get(master))
        other = os.path.join(HOME, "other"); os.makedirs(other, exist_ok=True); end(worker); c, w = fresh(from_folder=other); r = roles(); say("KNOWN", "a new window opened in another folder, then cd to the folder of the empty worker's window |", json.dumps(dict(w, its_role=r.get(c), old_window=r.get(worker)), ensure_ascii=False))
    if group == "two":
        first, _ = launch("worker"); second, _ = launch("worker-2"); end(second); n, w = len(log()), place(); begin(second, "worker"); did("RAN", "startup", n, second) or lost("the program did not start again in worker-2's window"); did("READY", None, n, second); time.sleep(3); r = roles()
        row("CYS_ROLE=worker in the window the service knows as worker-2", its_role=r.get(second), the_worker=r.get(first), **words(w, second)); end(first); end(second); age(125)
        c, w = fresh(); time.sleep(5); r = roles(); row("a new window beside two empty worker windows", its_role=r.get(c), first=r.get(first), second=r.get(second), **w)
    if group in ("empty", "race"):
        worker, _ = launch("worker"); master = launch("master")[0] if group == "empty" else None; end(worker)
        if master: row("/exit for the head, the line itself", **end(master))
        laid = left("worker", "[test] the one line that waits for the worker"); laid_head = left("master", "[test] the one line that waits for the head") if master else None; age(125); say("before:", roles()); n = len(log())
        if group == "empty":
            a, w = fresh(); time.sleep(8); r = roles(); row("the first new window beside an empty worker's window", its_role=r.get(a), old_window=r.get(worker), **w)
            b, w = fresh(); r = roles(); row("the second one, only the head's empty window is left", its_role=r.get(b), first_window=r.get(a), old_head=r.get(master), **w); w = again(b, "clear"); r = roles(); row("the second one after /clear", its_role=r.get(b), old_head=r.get(master), **w)
        else:
            a, b = window(), window(); begin(a); begin(b); did("READY", None, n, a) or lost("a did not come up"); did("READY", None, n, b) or lost("b did not come up"); time.sleep(8); r = roles(); row("two windows at the same moment", workers=list(r.values()).count("worker"), one_of_the_two=[r.get(a), r.get(b)].count("worker"), old_window=r.get(worker))
        the_line_that_waited(n, laid)
        if master: q = waiting(); row("the line that waits for the head", laid_down=laid_head, still_waiting=None if q is None else sum("[test] the one line that waits for the head" in str(e.get("text")) for e in q), typed_into_a_window=sum("[test] the one line that waits for the head" in l[4] for l in log()[n:] if l[3] == "TYPED"))
    if group == "lane":
        start("lane"); worker, _ = launch("worker", "lane"); end(worker, "lane"); age(125); start_cmd = open(os.path.join(GOT, "cmd-hook"), encoding="utf-8").read()
        open(os.path.join(GOT, "cmd-hook"), "w", encoding="utf-8", newline="\n").write(start_cmd.replace(LANE_PACK.replace("\\", "/"), BASE_PACK.replace("\\", "/"))); a, w = fresh(); row("a new window of the base beside a department's empty worker", its_role=roles().get(a), workers_in_the_base=list(roles().values()).count("worker"), old_window=roles("lane").get(worker), **w)
        open(os.path.join(GOT, "cmd-hook"), "w", encoding="utf-8", newline="\n").write(start_cmd); b, w = fresh(at="lane"); time.sleep(5); row("a new window of the department itself", its_role=roles("lane").get(b), old_window=roles("lane").get(worker), workers_in_the_base=list(roles().values()).count("worker"), **w)
    if group == "gone":
        start(); stop("base"); h = os.path.join(BASE_PACK, "hooks", "session-start.sh"); bash = os.environ.get("CLAUDE_CODE_GIT_BASH_PATH") or r"C:\Program Files\Git\bin\bash.exe"
        inp = json.dumps({"session_id": "c1ea0009-0000-4000-8000-000000000009", "transcript_path": os.path.join(HOME, "x", "c1ea0009-0000-4000-8000-000000000009.jsonl"), "cwd": WD, "hook_event_name": "SessionStart", "source": "startup"}).encode()
        for mode in ("no service", "ok", "norole", "hangrole"):
            e = dict(ENV["base"], CYS_SURFACE_ID="surface:1", STUB_MODE=mode, STUB_LOG=os.path.join(GOT, "stub.log")); stub = os.path.join(here, "stub")
            if mode != "no service": e["PATH"] = stub + (";" if WIN else ":") + e["PATH"]
            t = time.time(); p = subprocess.run([bash, h.replace("\\", "/")] if WIN else ["/bin/sh", h], env=e, cwd=WD, input=inp, capture_output=True, timeout=120); s = time.time() - t; say(mode, "hook took %.1f s" % s)
            open(os.path.join(GOT, "hook.out"), "wb").write(b"#WORDS surface:1 0 source=startup bytes=%d whole=True\n" % len(p.stdout) + p.stdout); row("hook alone, cys: " + mode, rc=p.returncode, under_25_s=s < 25, **words(0, None))
        row("no service was started by it", answers=answers())
    say("RESULT role-" + group, "measured to its end" if not STOPS else "STOP: " + "; ".join(STOPS))
    if STOPS: print("::error title=role-%s STOP::%s" % (group, "; ".join(STOPS))); raise SystemExit(1)
except Exception:
    import traceback; [say("ERROR", l) for l in traceback.format_exc().splitlines()]; lost("the script itself failed")
finally:
    for at in list(D): stop(at)
