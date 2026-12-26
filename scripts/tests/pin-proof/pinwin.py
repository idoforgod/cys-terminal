# A9421, trial only (goes into no release): does the saved pin follow /clear in the RELEASED cys? One case per machine. Runs on Windows (GitHub) and, for a rehearsal, on a Mac.
#   red    = the released hook as installed: two /clear, restore-check, restart of the service
#   cand   = the same with a trial copy of the hook's two calls (the library's own Python way instead of `timeout`)
#   direct = the same, but the two calls are made directly, without any limit of time
#   late   = released hook, one /clear (the pin is stale now), then the new hook WITHOUT a restart, /clear, restart, /clear
#   status = released hook, one /clear, then status lines for 85 s: does the service's own correction put the pin right?
#   probe  = no /clear: the parents of a command started in each of the three ways, the exit codes, and the hook's other calls (surface-role, reclaim-role, claim-role)
# Every line is a measurement or says NOT MEASURED. The script ends red only when it could not measure; the finding stands in the line RESULT.
import json, os, re, shutil, subprocess, sys, threading, time
case, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__)); assert case in ("red", "cand", "direct", "late", "status", "probe")
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")  # -I ignores PYTHONUTF8; the runner's console is cp1252 (run 1 died of it)
WIN = os.name == "nt"; END = time.time() + 1080; T0 = time.time()
if WIN:
    HOME = os.environ["USERPROFILE"]; APP = os.path.join(os.environ["LOCALAPPDATA"], "cys"); X = ".exe"; PACK = os.path.join(HOME, ".cys", "pack"); SOCK = r"\\.\pipe\cys"
    BIN = os.path.join(HOME, "standin"); E = dict(os.environ, PATH=BIN + ";" + APP + ";" + os.environ["PATH"], A9421_HOME=HOME)
else:
    HOME = sys.argv[2]; assert not os.path.exists(HOME); APP = "/Applications/cys.app/Contents/MacOS"; X = ""; ST = HOME + "/.local/state/cys-dept-dept-9"; SOCK = ST + "/cys.sock"; PACK = HOME + "/.cys/pack-dept-dept-9"; BIN = HOME + "/bin"
    P = HOME + "/way:" + BIN + ":/usr/bin:/bin:/usr/sbin:/sbin"; ACC = HOME + "/.cys/claude-default-dept-9"
    for d in (ST, PACK, HOME + "/.cys/pack", HOME + "/way", BIN, HOME + "/tmp", HOME + "/config", HOME + "/captures", ACC): os.makedirs(d, exist_ok=True)
    for f in (".zprofile", ".zshrc"): open(HOME + "/" + f, "w").write('export PATH="%s"\n' % P)
    json.dump({"depts": {"dept-9": {"socket": SOCK, "pack_dir": PACK, "role": "dept-9", "reserved_at": 1.0, "account_dir": ACC, "cwd": HOME + "/live", "display_name": "stand-in"}}}, open(HOME + "/.cys/depts.json", "w"))
    shutil.copy2(here + "/../kit/cutter", HOME + "/way/timeout"); os.symlink(APP + "/cys", BIN + "/cys")
    E = {"HOME": HOME, "PATH": P, "SHELL": "/bin/zsh", "TERM": "xterm-256color", "LANG": "en_US.UTF-8", "USER": "tester", "LOGNAME": "tester", "TMPDIR": HOME + "/tmp", "CYS_NO_OFFICE_BRIDGE": "1", "CYS_NO_PERSONAL_HOOK_MERGE": "1",
         "PYTHONDONTWRITEBYTECODE": "1", "CYS_CONFIG_DIR": HOME + "/config", "CYS_PACK_CAPTURES_DIR": HOME + "/captures", "CYS_SOCKET": SOCK, "CYS_PACK_DIR": PACK, "CYS_ACCOUNT_DIR": ACC, "A9421_HOME": HOME}
E["CYS_NO_AUTOSTART"] = "1"; CYS, CYSD = os.path.join(APP, "cys" + X), os.path.join(APP, "cysd" + X); GOT = os.path.join(HOME, "got"); WD = os.path.join(HOME, "live")
for d in (GOT, WD, BIN): os.makedirs(d, exist_ok=True)
shutil.copy2(os.path.join(here, "claude" + X if WIN else "claude-mac"), os.path.join(BIN, "claude" + X))
OUT = open(os.path.join(os.getcwd(), "proof-%s.txt" % case), "a", encoding="utf-8")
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
def typed(sid, text): cys("send", "--surface", sid, text, t=30); time.sleep(0.7); r = cys("send-key", "--surface", sid, "Return", t=30); return r[0]
FOUND = []
def clear(sid, name):
    n, top = len(log()), max([e[0] for e in events()] or [0]); h = which(); typed(sid, "/clear"); r = until(lambda: has("CLEARED", n), 180)
    if not r: missed(name, "/clear did not come to its end in the seat"); return None
    new = r[0][4]; time.sleep(1); ev = [e for e in events() if e[0] > top]
    for l in log()[n:]:
        if l[3] == "RAN" and l[4].startswith("hook"): say("   ", l[4])
    for s, k, p in ev: say("    EVENT seq", s, k, json.dumps(p))
    moved = any(k == "usage.session_repinned" and p.get("to") == new and p.get("persisted") for _, k, p in ev); why = next((p.get("reason") for _, k, p in ev if k == "usage.session_repin_skipped"), None)
    say(name, "| hook file:", h, "| new conversation", new, "|", "PIN MOVED, persisted" if moved else "PIN STAYED, reason " + str(why)); FOUND.append("%s=%s" % (name, "MOVED" if moved else "STAYED:" + str(why))); return new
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
    say("CASE", case, time.strftime("%m-%d %H:%M:%S"), sys.platform, "python", sys.version.split()[0])
    if WIN: c, o = cys("init-pack", t=180); say("init-pack rc", c, "|", o[-200:].replace("\n", " / "))
    if cys("list", t=30)[0] == 0:  # the setup may have started one: it is ended by the product's own command, never by a name
        c, o = cys("daemon", "uninstall", t=90); say("a service was up already; daemon uninstall rc", c, "|", o[-160:].replace("\n", " / ")); until(lambda: cys("list", t=30)[0] != 0, 60) or lost("the first service does not end")
    D = start()
    if not until(lambda: os.path.exists(HOOK), 60): lost("no pack with the hook")
    RELEASED = open(HOOK, "rb").read(); s = RELEASED.decode("utf-8"); a = 'cys_timeout_run 10 cys usage-register --transcript "$TP"'; assert s.count(a) == 2, s.count(a)
    TRIAL = s.replace(a, 'case "${OSTYPE:-}" in msys*|cygwin*%s) timeout() { return 1; }; gtimeout() { return 1; } ;; esac\n        ' % ("" if WIN else "|darwin*") + a).encode("utf-8")
    if case == "direct": TRIAL = s.replace(a, a.replace("cys_timeout_run 10 ", "")).encode("utf-8")
    import hashlib; say("hook file as installed, sha256", hashlib.sha256(RELEASED).hexdigest())
    if case in ("cand", "direct"): put_trial()
    q = lambda f: ('bash "%s"' % f.replace("\\", "/")) if WIN else "sh '%s'" % f; hook, stat = q(HOOK), q(os.path.join(PACK, "hooks", "cys-statusline.sh"))
    reg = []
    for f in (os.path.join(HOME, ".cys", "claude", "settings.json"), os.path.join(HOME, ".claude", "settings.json")):  # the commands the product itself registered
        if os.path.exists(f):
            j = json.load(open(f, encoding="utf-8-sig")); reg += [(f, h["command"]) for m in (j.get("hooks") or {}).get("SessionStart", []) for h in m.get("hooks", []) if "session-start.sh" in h.get("command", "")]; sl = (j.get("statusLine") or {}).get("command"); say("registered in", f, "| status line:", sl); stat = sl if sl and "cys-statusline.sh" in sl else stat
    say("registered hook commands:", reg); hook = reg[0][1] if reg else hook; say("used here:", hook, "|", stat)
    probe = '%s "%s" "%s"' % (q(os.path.join(here, "probe.sh")), PACK.replace("\\", "/"), here.replace("\\", "/"))
    for k, v in (("hook", hook), ("status", stat), ("probe", probe)): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
    c, o = cys("launch-agent", "--role", "worker", "--agent", "claude", "--cwd", WD, t=300); say("launch-agent rc", c, "|", o[-350:].replace("\n", " / "))
    r = until(lambda: has("READY"), 180)
    if not r: lost("the stand-in was not started")
    sid, first = r[0][2], r[0][4]; say("seat", sid, "| first conversation", first); time.sleep(14)  # the service reads the first conversation with its next look
    if case == "probe":
        n = len(log()); typed(sid, "/probe"); until(lambda: has("PROBED", n), 400); p = os.path.join(GOT, "probe.out"); [say("    probe:", l) for l in (open(p, encoding="utf-8", errors="replace").read().splitlines() if os.path.exists(p) else ["NOT MEASURED: no probe"])]
        missed("probe", "it did not come to its end") if not has("PROBED", n) else FOUND.append("probe=done")
    else: last = clear(sid, "clear-1")
    if case in ("red", "cand", "direct"): last = clear(sid, "clear-2"); check(); D, sid = restart(D, last, first, sid)
    if case == "late":
        check(); put_trial(); last = clear(sid, "clear-2-new-hook-no-restart"); check(); D, sid = restart(D, last, first, sid); time.sleep(14)
        if which() != "trial copy": say("the restart changed the hook file:", which()); put_trial()
        last = clear(sid, "clear-3-after-the-restart"); check()
    if case == "status":
        top = max([e[0] for e in events()] or [0])
        for k in range(9): typed(sid, "/report"); time.sleep(8.5)
        time.sleep(2); ev = [e for e in events() if e[0] > top]; [say("    EVENT seq", s, k, json.dumps(p)) for s, k, p in ev]; check()
        ok = any(k == "usage.session_repinned" and p.get("source") == "statusline" for _, k, p in ev); FOUND.append("own-correction=" + ("PUT RIGHT" if ok else "NO:" + str([p.get("reason") for _, k, p in ev if p.get("source") == "statusline"])))
    say("RESULT", case, "|", " | ".join(FOUND)); print("::notice title=%s::%s" % (case, " | ".join(FOUND)))
    if MISSED: print("::error title=%s NOT MEASURED::%s" % (case, ", ".join(MISSED))); raise SystemExit(1)
except Exception:
    import traceback; [say("ERROR", l) for l in traceback.format_exc().splitlines()]; lost("the script itself failed")
finally:
    if D is not None and D.poll() is None: stop(D)
