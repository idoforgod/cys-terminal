# Helpers of pinupd.py (service, seat, /clear, events, pin); its text is taken over up to the start of the cases. The cases of the older jobs are cut off here. Goes into no release.
# Every line is a measurement or says NOT MEASURED.
import json, os, re, shutil, subprocess, sys, threading, time
case, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__)); flow = {"update-own": "update-window", "user": "final", "hangul": "final", "user-direct": "direct", "hangul-direct": "direct"}.get(case, re.sub(r"-\d$", "", case)); assert flow in ("red", "final", "direct", "late", "status", "codes", "hold", "update-window", "update-calls", "update-control")
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")  # -I ignores PYTHONUTF8; the runner's console is cp1252 (run 1 died of it)
WIN = os.name == "nt"; END = time.time() + 1080; T0 = time.time()
if WIN:
    HOME = os.environ.get("LOOK_HOME") or os.environ["USERPROFILE"]; APP = os.environ["LOOK_APP"]; X = ".exe"; PACK = os.path.join(HOME, ".cys", "pack"); SOCK = r"\\.\pipe\cys"
    BIN = os.path.join(HOME, "standin"); E = dict(os.environ, PATH=BIN + ";" + APP + ";" + os.environ["PATH"], LOOK_HOME=HOME)
    if case.startswith("hangul"): E.update(CYS_PACK_DIR=PACK, CYS_ACCOUNT_DIR=os.path.join(HOME, ".cys", "claude"))  # cys asks Windows for the home folder: only these two can be led elsewhere
else:
    HOME = sys.argv[2]; assert not os.path.exists(HOME); APP = "/Applications/cys.app/Contents/MacOS"; X = ""; ST = HOME + "/.local/state/cys-dept-dept-9"; SOCK = ST + "/cys.sock"; PACK = HOME + "/.cys/pack-dept-dept-9"; BIN = HOME + "/bin"
    P = HOME + "/way:" + BIN + ":/usr/bin:/bin:/usr/sbin:/sbin"; ACC = HOME + "/.cys/claude-default-dept-9"
    for d in (ST, PACK, HOME + "/.cys/pack", HOME + "/way", BIN, HOME + "/tmp", HOME + "/config", HOME + "/captures", ACC): os.makedirs(d, exist_ok=True)
    for f in (".zprofile", ".zshrc"): open(HOME + "/" + f, "w").write('export PATH="%s"\n' % P)
    json.dump({"depts": {"dept-9": {"socket": SOCK, "pack_dir": PACK, "role": "dept-9", "reserved_at": 1.0, "account_dir": ACC, "cwd": HOME + "/live", "display_name": "stand-in"}}}, open(HOME + "/.cys/depts.json", "w"))
    shutil.copy2(here + "/../kit/cutter", HOME + "/way/timeout"); os.symlink(APP + "/cys", BIN + "/cys")
    E = {"HOME": HOME, "PATH": P, "SHELL": "/bin/zsh", "TERM": "xterm-256color", "LANG": "en_US.UTF-8", "USER": "tester", "LOGNAME": "tester", "TMPDIR": HOME + "/tmp", "CYS_NO_OFFICE_BRIDGE": "1", "CYS_NO_PERSONAL_HOOK_MERGE": "1",
         "PYTHONDONTWRITEBYTECODE": "1", "CYS_CONFIG_DIR": HOME + "/config", "CYS_PACK_CAPTURES_DIR": HOME + "/captures", "CYS_SOCKET": SOCK, "CYS_PACK_DIR": PACK, "CYS_ACCOUNT_DIR": ACC, "LOOK_HOME": HOME}
E["CYS_NO_AUTOSTART"] = "1"; CYS, CYSD = os.path.join(APP, "cys" + X), os.path.join(APP, "cysd" + X); GOT = os.path.join(HOME, "got"); WD = os.path.join(HOME, "live")
for d in (GOT, WD, BIN): os.makedirs(d, exist_ok=True)
shutil.copy2(os.path.join(here, "claude" + X if WIN else "claude-mac"), os.path.join(BIN, "claude" + X))
OUT = open(os.path.join(sys.argv[2] if WIN else os.getcwd(), "proof-%s.txt" % case), "a", encoding="utf-8")
def say(*a):
    l = "%5.1fs " % (time.time() - T0) + " ".join(str(x) for x in a).replace(HOME, "~"); print(l, flush=True); OUT.write(l + "\n"); OUT.flush()
def lost(why): say("NOT MEASURED:", why); print("::error title=%s NOT MEASURED::%s" % (case, why)); dump(); raise SystemExit(1)
MISSED = []
def missed(what, why):  # one step that could not be measured does not stop the rest of the job; the job ends red all the same
    say("NOT MEASURED:", what, "|", why); FOUND.append(what + "=NOT-MEASURED"); MISSED.append(what); dump()
def cys(*a, t=120, **e):
    try: p = subprocess.run([CYS, *a], env=dict(E, **e), cwd=WD, capture_output=True, timeout=t, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired: return -1, "no answer in %d s" % t
    return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace").strip()
def events():  # the whole ring since the start of the service, from the client's own stream; the client is my child and is ended after 4 s
    p = subprocess.Popen([CYS, "events", "--after-seq", "0"], env=E, cwd=WD, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL); rows = []
    def read():
        for l in p.stdout:
            try: rows.append(json.loads(l))
            except ValueError: pass
    t = threading.Thread(target=read, daemon=True); t.start(); time.sleep(4); p.kill(); p.wait(); t.join(3)
    return [(r.get("seq") or 0, r.get("name") or "", {k: v for k, v in (r.get("payload") or {}).items() if k != "surface_ref"}) for r in rows if (r.get("name") or "").startswith("usage.session_") or (r.get("name") or "") == "usage.register_denied"]
def log(): p = os.path.join(GOT, "log"); return [l.split("|", 4) for l in open(p, encoding="utf-8", errors="replace").read().splitlines()] if os.path.exists(p) else []
def until(f, s):
    t = time.time()
    while time.time() - t < s and time.time() < END:
        r = f()
        if r: return r
        time.sleep(0.7)
def has(kind, n=0): return [l for l in log()[n:] if l[3] == kind]
def start():
    so = open(os.path.join(GOT, "cysd.log"), "ab"); D = subprocess.Popen([CYSD], env=E, cwd=HOME, stdin=subprocess.DEVNULL, stdout=so, stderr=so, **({"creationflags": 0x08000000} if WIN else {}))
    if not until(lambda: cys("list", t=30)[0] == 0, 60): lost("the service does not answer")
    say("service", cys("--version")[1], "number", D.pid, "answers"); return D
def stop(D): D.terminate(); D.wait(120); say("service", D.pid, "ended by its number:", D.returncode); time.sleep(2)
HOOK = os.path.join(PACK, "hooks", "session-start.sh")
def which():
    b = open(HOOK, "rb").read(); return "released" if b == RELEASED else "trial copy" if b == TRIAL else "ANOTHER FILE"
def put_trial(): open(HOOK, "wb").write(TRIAL); say("hook file now:", which())
def typed(sid, text):  # the exit code and the words of both calls are kept; that the line arrived is known only from the program in the window
    a = cys("send", "--surface", sid, text, t=30); time.sleep(0.7); r = cys("send-key", "--surface", sid, "Return", t=30); say("line for", sid, ascii(text[:60]), "| send rc", a[0], a[1][:160].replace("\n", " / "), "| Return rc", r[0], r[1][:90].replace("\n", " / ")); return r[0]
FOUND = []
def clear(sid, name):
    n, top = len(log()), max([e[0] for e in events()] or [0]); h = which(); typed(sid, "/clear"); r = until(lambda: has("CLEARED", n), 180)
    if not r: missed(name, "/clear did not come to its end in the seat"); return None
    new = r[0][4]; time.sleep(1); ev = [e for e in events() if e[0] > top]
    for l in log()[n:]:
        if l[3] == "RAN" and l[4].startswith("hook"): say("   ", l[4])
    for s, k, p in ev: say("    EVENT seq", s, k, json.dumps(p, ensure_ascii=False))
    file = has("FILE", n)[-1][4]; same = lambda x: os.path.normcase(os.path.normpath(x)) == os.path.normcase(os.path.normpath(file)); told = [p["transcript"] for _, k, p in ev if new in (p.get("transcript") or "")]
    c, o = cys("status", "--json"); back = re.findall(r'"session_file": *("(?:[^"\\]|\\.)*")', o); back = [json.loads(b) for b in back]
    ok = bool(told) and all(map(same, told)) and any(map(same, back)) and os.path.exists(file); say("path in the usage record:", "RIGHT" if ok else "WRONG", "| file", ascii(file), file, "| event", told, "| status", back); FOUND.append(name + "-path=" + ("RIGHT" if ok else "WRONG"))
    moved = any(k == "usage.session_repinned" and p.get("to") == new and p.get("persisted") for _, k, p in ev); why = next((p.get("reason") for _, k, p in ev if k == "usage.session_repin_skipped"), None)
    say(name, "| hook file:", h, "| new conversation", new, "|", "PIN MOVED, persisted" if moved else "PIN STAYED, reason " + str(why)); FOUND.append("%s=%s" % (name, "MOVED" if moved else "STAYED:" + str(why))); return new
def pin(last, first):  # the pin itself, read back from the file of the service: which conversation, and is the folder of the seat written with the right letters?
    roots = [os.path.join(os.environ["LOCALAPPDATA"], "cys"), os.path.join(os.environ["USERPROFILE"], ".cys"), os.path.join(os.environ["USERPROFILE"], ".local"), os.path.join(HOME, ".cys")] if WIN else [ST]
    at = sorted({os.path.join(d, f) for r in roots for d, _, fs in os.walk(r) for f in fs if f == "topology.json"}, key=os.path.getmtime)
    if not at: missed("pin-file", "no topology.json under " + str(roots)); return
    rows = [e for e in json.load(open(at[-1], encoding="utf-8"))["entries"] if e.get("role") == "worker"]
    if len(rows) != 1: missed("pin-file", "%d records of the seat in %s" % (len(rows), at)); return
    e = rows[0]; got = e.get("session_id"); what = "NEW" if got == last else "OLD-first" if got == first else "another:" + str(got); flat = lambda x: os.path.normcase(os.path.normpath((x or "").replace("\\\\?\\", "")))
    right = flat(e.get("cwd")) == flat(WD); say("the pin in", at[-1], "| session_id", got, "=", what, "| start record", (e.get("launch_witness") or {}).get("session_id"), "| cwd", ascii(e.get("cwd")), "| config", ascii(e.get("claude_config_dir")), "| cwd wanted", ascii(WD)); FOUND.append("pin-file=%s,folder-letters-%s" % (what, "RIGHT" if right else "WRONG"))
def check(): c, o = cys("restore-check"); say("restore-check rc", c, "|", o.replace("\n", " / ")[:500]); FOUND.append("restore-check=%s" % ("clean" if c == 0 else "LISTED" if c == 1 else "rc%s" % c))
def restart(D, last, first, sid):
    n = len(log()); stop(D); D = start(); c, o = cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); say("restore rc", c, "|", " / ".join(l for l in o.splitlines() if l.startswith("·") or "restore" in l)[:400])
    r = until(lambda: has("START", n), 150)
    if not r: missed("restart", "the seat was not started again"); return D, sid
    until(lambda: has("READY", n), 180); w = r[-1][4].split(); back = w[w.index("--resume") + 1] if "--resume" in w else None
    what = "NEW" if back == last else "OLD-first" if back == first else "another:" + str(back); say("AFTER THE RESTART the seat starts with --resume", back, "| that is the", what, "conversation"); FOUND.append("restart=" + what); return D, has("READY", n)[-1][2] if has("READY", n) else r[-1][2]
def dump():
    for f in ("log", "hook.out", "status.out", "probe.out", "cysd.log"):
        p = os.path.join(GOT, f)
        if os.path.exists(p): print("::group::" + f); print(open(p, encoding="utf-8", errors="replace").read()[-2500:]); print("::endgroup::")
    c, o = cys("list", t=20); print("list", c, o[:1500]); c, o = cys("read-screen", "--to", "worker", t=20); print("screen of the seat", c, o[-3000:])
D = None
try:
    raise SystemExit("only the helpers of this file are used")
finally: pass
