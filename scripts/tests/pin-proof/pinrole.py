# A9421 step 9, trial only (goes into no release): who holds a role after which start? The same cases on Windows (GitHub) and on a Mac; the Mac is the measure.
# Usage: pinrole.py <group> <Windows: folder for the proof | Mac: a new home folder>. One group per machine / home, each with a service of its own:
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
# A line "ROW <name> | <facts>" is compared between the two systems word for word; everything else is for the reader. Red only when it could not measure.
# Processes: only the services this script started itself are ended, each by its own number. No window is closed, nothing is removed.
import hashlib, json, os, re, shutil, subprocess, sys, time
group, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__)); assert group in ("own", "beside", "empty", "race", "lane", "gone", "wrapper", "two")
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
WIN = os.name == "nt"; END = time.time() + 1200; T0 = time.time(); X = ".exe" if WIN else ""
MENDED = "efc7051f36e3a56d674348c724eca2739e45e4dad5dc4c2612e00cc333ca3ba5"  # hooks/session-start.sh of the commit under test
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
json.dump({"depts": {"dept-9": {"socket": LANE_SOCK, "pack_dir": LANE_PACK, "role": "dept-9", "reserved_at": 1.0, "account_dir": LANE_ACC, "cwd": WD, "display_name": "stand-in"}}}, open(os.path.join(HOME, ".cys", "depts.json"), "w"))
ENV = {"base": dict(BASE, CYS_SOCKET=BASE_SOCK, CYS_PACK_DIR=BASE_PACK, CYS_ACCOUNT_DIR=BASE_ACC), "lane": dict(BASE, CYS_SOCKET=LANE_SOCK, CYS_PACK_DIR=LANE_PACK, CYS_ACCOUNT_DIR=LANE_ACC)}
PACK = {"base": BASE_PACK, "lane": LANE_PACK}
REAL = os.path.join(BIN, "real") if group == "wrapper" else BIN; os.makedirs(REAL, exist_ok=True); shutil.copy2(os.path.join(here, "claude" + X if WIN else "claude-mac"), os.path.join(REAL, "claude" + X))
if group == "wrapper":
    w = os.path.join(BIN, "claude.cmd" if WIN else "claude"); open(w, "w", newline="").write('@ECHO off\r\n"%~dp0real\\claude.exe" %*\r\n' if WIN else '#!/bin/sh\n"$(dirname "$0")/real/claude" "$@"\n'); os.chmod(w, 0o755)
OUT = open(os.path.join(OUTDIR, "proof-role-%s.txt" % group), "a", encoding="utf-8")
def say(*a):
    l = "%5.1fs " % (time.time() - T0) + " ".join(str(x) for x in a).replace(HOME, "~"); print(l, flush=True); OUT.write(l + "\n"); OUT.flush()
def row(name, **facts): say("ROW", name, "|", json.dumps(facts, ensure_ascii=False, sort_keys=True))
def cys(*a, at="base", t=120):
    try: p = subprocess.run([CYS, *a], env=ENV[at], cwd=WD, capture_output=True, timeout=t, stdin=subprocess.DEVNULL)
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
    for f in ("log", "hook.out", "cysd-base.log", "cysd-lane.log"):
        p = os.path.join(GOT, f)
        if os.path.exists(p): say("--", f); say(open(p, encoding="utf-8", errors="replace").read()[-3000:])
    for at in D:
        say(at, "list", cys("list", at=at, t=20)[1][:1500])
        for r in cys("list", at=at, t=20)[1].splitlines()[:6]: say("screen", r.split("\t")[0], cys("read-screen", "--surface", r.split("\t")[0], at=at, t=20)[1][-900:])
    raise SystemExit(1)
D = {}
def start(at="base"):
    so = open(os.path.join(GOT, "cysd-%s.log" % at), "ab"); D[at] = subprocess.Popen([CYSD], env=ENV[at], cwd=HOME, stdin=subprocess.DEVNULL, stdout=so, stderr=so, **({"creationflags": 0x08000000} if WIN else {}))
    if not until(lambda: cys("list", at=at, t=30)[0] == 0, 90): lost("the service of the %s does not answer" % at)
    say("service of the", at, cys("--version", at=at)[1], "number", D[at].pid, "answers")
    h = os.path.join(PACK[at], "hooks", "session-start.sh")
    if not until(lambda: os.path.exists(h), 60): lost("no pack with the hook for the " + at)
    if not WIN: shutil.copy2(os.path.join(here, "session-start.mended.sh"), h)  # the app on this Mac is 0.15.8; on Windows the setup under test brings the file itself
    s = hashlib.sha256(open(h, "rb").read()).hexdigest(); say("hook of the", at, s)
    if s != MENDED: lost("the hook in the pack is not the one under test")
    q = ('bash "%s"' % h.replace("\\", "/")) if WIN else "sh '%s'" % h; st = os.path.join(PACK[at], "hooks", "cys-statusline.sh")
    for k, v in (("hook", q), ("status", ('bash "%s"' % st.replace("\\", "/")) if WIN else "sh '%s'" % st)): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
def stop(at): d = D.pop(at); d.terminate(); d.wait(120); say("service", d.pid, "ended by its number:", d.returncode); time.sleep(2)
def typed(sid, text, at="base"): cys("send", "--surface", sid, text, at=at, t=30); time.sleep(0.7); return cys("send-key", "--surface", sid, "Return", at=at, t=30)[0]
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
def words(since):  # what the hook said about the role since that place of its output: only the lines that speak of it
    p = os.path.join(GOT, "hook.out"); t = open(p, "rb").read()[since:].decode("utf-8", "replace") if os.path.exists(p) else ""; keep = []; on = False
    for l in t.splitlines():
        if l.startswith("■"): on = l.startswith(("■ 고지", "■ 역할 주소 상실", "■ CYSJavis 역할 각성"))
        elif not l.startswith("  ") and not (keep and on and "역할 주소 상실" in "".join(keep[-3:])): on = False
        if on: keep.append(l.replace(HOME, "~").replace(HOME.replace("\\", "/"), "~").rstrip())
    return keep
def place(): p = os.path.join(GOT, "hook.out"); return os.path.getsize(p) if os.path.exists(p) else 0
def did(kind, src, n, sid=None, s=240): return until(lambda: [l for l in log()[n:] if l[3] == kind and (src is None or "source=" + src in l[4]) and (sid is None or l[2] == sid)], s)
def seconds(l): return float(re.search(r" ([0-9.]+)s (?:input|shell)=", l[4]).group(1))
def launch(role, at="base"):
    n, w = len(log()), place(); c, o = cys("launch-agent", "--role", role, "--agent", "claude", "--cwd", WD, at=at, t=300); say("launch-agent", role, "rc", c, "|", o[-250:].replace("\n", " / "))
    r = did("RAN", "startup", n) or lost("the %s did not start" % role); sid = r[0][2]; did("READY", None, n, sid) or lost("no READY of the " + role); time.sleep(3); say("hook of", role, sid, seconds(r[0]), "s"); return sid, words(w)
def window(at="base", cwd=None): c, o = cys("new-surface", "--cwd", cwd or WD, at=at); m = re.search(r"surface:\d+", o) or lost("no new window: " + o[:300]); time.sleep(4); return m.group(0)
def begin(sid, role=None, at="base"): typed(sid, "claude" if role is None else "$env:CYS_ROLE='%s'; claude" % role if WIN else "CYS_ROLE=%s claude" % role, at=at)
def fresh(role=None, at="base", from_folder=None):  # a window opened by hand, Claude started by hand in it; from_folder = opened there, then the user changes to the seats' folder
    sid = window(at, from_folder); from_folder and (typed(sid, "cd '%s'" % WD, at=at), time.sleep(2)); n, w = len(log()), place(); begin(sid, role, at); r = did("RAN", "startup", n, sid) or lost("the program did not start in the new window"); did("READY", None, n, sid); time.sleep(3); say("hook of the new window", sid, seconds(r[0]), "s"); return sid, words(w)
def again(sid, what, at="base"):
    n, w = len(log()), place(); typed(sid, "/" + what, at=at); r = did("RAN", what, n, sid) or lost("/%s did not come to its end" % what); time.sleep(3); say("hook at /" + what, sid, seconds(r[0]), "s"); return words(w)
def age(s): say("waiting %d s: a window younger than 120 s is never taken over" % s); time.sleep(s)
def end(sid, at="base"): n = len(log()); typed(sid, "/exit", at=at); did("EXIT", None, n, sid, 60) or lost("the program did not end"); say("the program in", sid, "has ended, its window stays")
FAST = lambda sid, src: max([seconds(l) for l in log() if l[3] == "RAN" and l[2] == sid and "source=" + src in l[4]] or [999]) < 25
try:
    say("GROUP", group, time.strftime("%m-%d %H:%M:%S"), sys.platform, "python", sys.version.split()[0])
    if WIN:
        if cys("list", t=30)[0] == 0: c, o = cys("daemon", "uninstall", t=90); say("a service was up already; daemon uninstall rc", c, "|", o[-160:]); until(lambda: cys("list", t=30)[0] != 0, 60) or lost("the first service does not end")
    if group != "gone": start()
    if group == "own":
        seats = {}
        for role in ("worker", "master", "cso"): seats[role], w = launch(role); row("start of the %s in its own seat" % role, role=roles().get(seats[role]), said=w)
        if os.environ.get("A9421_NO_COMPACT"): say("NOT MEASURED here: /compact, the stand-in of this Mac does not know it yet")
        for what in ("clear",) if os.environ.get("A9421_NO_COMPACT") else ("clear", "compact"):
            for role, sid in seats.items(): w = again(sid, what); row("/%s of the %s" % (what, role), role=roles().get(sid), said=w, hook_under_25_s=FAST(sid, what))
        n, w = len(log()), place(); stop("base"); start(); ENV["base"]["CYS_RESTORE_AUTO"] = "1"; c, o = cys("restore", "--include-master"); say("restore rc", c, "|", o[-500:].replace("\n", " / "))
        until(lambda: len({l[2] for l in log()[n:] if l[3] == "READY"}) == 3, 240) or lost("not all three seats came back"); time.sleep(5)
        row("after the restart of the service", roles=sorted(roles().values()), said=sorted(set(words(w))))
    if group in ("beside", "wrapper"):
        worker, _ = launch("worker"); master, _ = launch("master"); age(125); row("what the service takes the living seats for", **taken_for(worker=worker, head=master))
        a, w = fresh(); r = roles(); row("a new window beside a living worker and a living head", its_role=r.get(a), worker=r.get(worker), head=r.get(master), said=w); row("the same question afterwards", **taken_for(worker=worker, head=master, the_new_window=a))
    if group == "beside":
        w = again(a, "clear"); r = roles(); row("the same window after /clear", its_role=r.get(a), worker=r.get(worker), head=r.get(master), said=w)
        for role, sid in (("master", master), ("worker", worker)): b, w = fresh(role); r = roles(); row("a new window with CYS_ROLE=%s beside the living one" % role, its_role=r.get(b), the_living_one=r.get(sid), said=w)
        probe = 'bash "%s"' % os.path.join(here, "claim.sh").replace("\\", "/") if WIN else "sh '%s/claim.sh'" % here
        for role in ("master", "cso"):
            open(os.path.join(GOT, "cmd-probe"), "w", encoding="utf-8", newline="\n").write('%s "%s" %s' % (probe, BASE_PACK.replace("\\", "/"), role)); f = os.path.join(GOT, "probe.out"); open(f, "wb").close(); n = len(log()); typed(a, "/probe"); did("PROBED", None, n, a, 120) or lost("the probe did not end")
            r = roles(); row("claim-role %s asked from that window by the hook's own line" % role, answer=open(f, encoding="utf-8", errors="replace").read().replace(a, "surface:ITS").replace(master, "surface:HEAD").replace("live " + master.replace(":", " "), "live surface HEAD").splitlines(), its_role=r.get(a), head=r.get(master))
        other = os.path.join(HOME, "other"); os.makedirs(other, exist_ok=True); end(worker); c, w = fresh(from_folder=other); r = roles(); say("KNOWN", "a new window opened in another folder, then cd to the folder of the empty worker's window |", json.dumps({"its_role": r.get(c), "old_window": r.get(worker), "said": w}, ensure_ascii=False))
    if group == "two":
        first, _ = launch("worker"); second, _ = launch("worker-2"); end(second); n, w = len(log()), place(); begin(second, "worker"); did("RAN", "startup", n, second) or lost("the program did not start again in worker-2's window"); did("READY", None, n, second); time.sleep(3); r = roles()
        row("CYS_ROLE=worker in the window the service knows as worker-2", its_role=r.get(second), the_worker=r.get(first), said=words(w)); end(first); end(second); age(125)
        c, w = fresh(); time.sleep(5); r = roles(); row("a new window beside two empty worker windows", its_role=r.get(c), first=r.get(first), second=r.get(second), said=w)
    if group in ("empty", "race"):
        worker, _ = launch("worker"); master = launch("master")[0] if group == "empty" else None; end(worker)
        if master: end(master)
        c, o = cys("send", "--queued", "--to", "worker", "[test] the one line that waits for the worker"); say("queued line rc", c, "|", o[:200]); age(125); say("before:", roles()); n = len(log())
        if group == "empty":
            a, w = fresh(); time.sleep(8); r = roles(); row("the first new window beside an empty worker's window", its_role=r.get(a), old_window=r.get(worker), said=w)
            b, w = fresh(); r = roles(); row("the second one, only the head's empty window is left", its_role=r.get(b), first_window=r.get(a), old_head=r.get(master), said=w); w = again(b, "clear"); row("the second one after /clear", its_role=roles().get(b), said=w)
        else:
            a, b = window(), window(); begin(a); begin(b); did("READY", None, n, a) or lost("a did not come up"); did("READY", None, n, b) or lost("b did not come up"); time.sleep(8); r = roles(); row("two windows at the same moment", workers=list(r.values()).count("worker"), one_of_the_two=[r.get(a), r.get(b)].count("worker"), old_window=r.get(worker))
        time.sleep(45); got = [l for l in log()[n:] if l[3] == "TYPED"]; say("lines typed into the windows:", got); r = roles(); row("the line that waited", delivered=len(got), to=sorted({r.get(l[2]) for l in got}))
    if group == "lane":
        start("lane"); worker, _ = launch("worker", "lane"); end(worker, "lane"); age(125); start_cmd = open(os.path.join(GOT, "cmd-hook"), encoding="utf-8").read()
        open(os.path.join(GOT, "cmd-hook"), "w", encoding="utf-8", newline="\n").write(start_cmd.replace(LANE_PACK.replace("\\", "/"), BASE_PACK.replace("\\", "/"))); a, w = fresh(); row("a new window of the base beside a department's empty worker", its_role=roles().get(a), workers_in_the_base=list(roles().values()).count("worker"), old_window=roles("lane").get(worker), said=w)
        open(os.path.join(GOT, "cmd-hook"), "w", encoding="utf-8", newline="\n").write(start_cmd); b, w = fresh(at="lane"); time.sleep(5); row("a new window of the department itself", its_role=roles("lane").get(b), old_window=roles("lane").get(worker), workers_in_the_base=list(roles().values()).count("worker"), said=w)
    if group == "gone":
        start(); stop("base"); h = os.path.join(BASE_PACK, "hooks", "session-start.sh"); bash = os.environ.get("CLAUDE_CODE_GIT_BASH_PATH") or r"C:\Program Files\Git\bin\bash.exe"
        inp = json.dumps({"session_id": "c1ea0009-0000-4000-8000-000000000009", "transcript_path": os.path.join(HOME, "x", "c1ea0009-0000-4000-8000-000000000009.jsonl"), "cwd": WD, "hook_event_name": "SessionStart", "source": "startup"}).encode()
        for mode in ("no service", "ok", "norole", "hangrole"):
            e = dict(ENV["base"], CYS_SURFACE_ID="surface:1", STUB_MODE=mode, STUB_LOG=os.path.join(GOT, "stub.log")); stub = os.path.join(here, "stub")
            if mode != "no service": e["PATH"] = stub + (";" if WIN else ":") + e["PATH"]
            t = time.time(); p = subprocess.run([bash, h.replace("\\", "/")] if WIN else ["/bin/sh", h], env=e, cwd=WD, input=inp, capture_output=True, timeout=120); s = time.time() - t; say(mode, "hook took %.1f s" % s)
            open(os.path.join(GOT, "hook.out"), "wb").write(p.stdout); row("hook alone, cys: " + mode, rc=p.returncode, under_25_s=s < 25, said=words(0))
        row("no service was started by it", answers=cys("list", t=20)[0] == 0)
    say("RESULT role-" + group, "measured" if not STOPS else "STOP: " + "; ".join(STOPS))
    if STOPS: print("::error title=role-%s STOP::%s" % (group, "; ".join(STOPS))); raise SystemExit(1)
except Exception:
    import traceback; [say("ERROR", l) for l in traceback.format_exc().splitlines()]; lost("the script itself failed")
finally:
    for at in list(D): stop(at)
