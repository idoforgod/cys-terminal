# A9421 step 6, trial only (goes into no release): a seat that is ALREADY wrong on 0.15.8, updated to 0.15.9. What is asked, what is held, which conversation opens,
# is the newer one still there? The helpers (service, seat, /clear, events, pin) are those of pinwin.py, taken over by its own text up to the start of the cases.
#   update-window = the real app; its page is read and its buttons are pressed through the local test port of its window
#   update-calls  = the calls the app makes at the same places (src-tauri/src/main.rs: install_update, rotate_daemon, maybe_apply_pending_update), without the window
# Windows: pinupd.py <case> <out> <setup of 0.15.9>   Mac, rehearsal: pinupd.py <case> <new HOME>; no second setup there, only the mended hook is laid in.
import base64, hashlib, os, socket, struct, sys, urllib.request
here = os.path.dirname(os.path.abspath(__file__)); _t = open(os.path.join(here, "pinwin.py"), encoding="utf-8").read(); exec(compile(_t[:_t.index("D = None\ntry:\n")], "pinwin.py", "exec"))
window = case == "update-window"; END = time.time() + 1500; PORT = 9333; SETUP = sys.argv[3] if WIN else None; NEWHOOK = open(os.path.join(here, "session-start.final.sh"), "rb").read()
AE = {k: v for k, v in E.items() if k not in ("CYS_NO_AUTOSTART", "CYS_SOCKET")} if WIN else dict(E)  # app, setup and service: as at a user's, no name of ours
E["CYS_SOCKET"] = SOCK  # only the script's own calls name the target (run 4 did not: code 93)
class Page:  # the window's page, by the DevTools protocol: one text frame per call, no other program needed
    def __init__(s):
        t = next(t for t in json.load(urllib.request.urlopen("http://127.0.0.1:%d/json/list" % PORT, timeout=5)) if t["type"] == "page"); u = t["webSocketDebuggerUrl"].split("/", 3)
        s.c = socket.create_connection(("127.0.0.1", PORT), 10); s.c.settimeout(90); s.n = 0
        s.c.sendall(("GET /%s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n" % (u[3], u[2], base64.b64encode(os.urandom(16)).decode())).encode())
        s.f = s.c.makefile("rb"); assert b" 101 " in s.f.readline(), "no web socket"
        while s.f.readline().strip(): pass
    def call(s, method, **p):  # a reply that does not come (a picture that hangs) must not end the job
        try: return s.ask(method, **p)
        except (OSError, ValueError, TypeError) as e:
            say("no reply from the window to", method, repr(e)[:90], "- connected again"); w = page(60)
            if not w: raise RuntimeError("the window is gone")
            s.c, s.f, s.n = w.c, w.f, w.n; return {"lost": True}
    def ask(s, method, **p):
        s.n += 1; d = json.dumps({"id": s.n, "method": method, "params": p}).encode(); k = os.urandom(4); l = len(d); head = bytes([0x81]) + (bytes([0x80 | l]) if l < 126 else bytes([0xFE]) + struct.pack(">H", l) if l < 65536 else bytes([0xFF]) + struct.pack(">Q", l))
        s.c.sendall(head + k + bytes(b ^ k[i % 4] for i, b in enumerate(d))); body = b""
        while True:
            a, b = s.f.read(2); l = b & 127; l = struct.unpack(">H", s.f.read(2))[0] if l == 126 else struct.unpack(">Q", s.f.read(8))[0] if l == 127 else l; part = s.f.read(l)
            if a & 15 in (0, 1): body += part
            if not a & 128 or a & 15 not in (0, 1): continue
            m = json.loads(body); body = b""
            if m.get("id") == s.n: return m.get("result") or {"error": m.get("error")}
    def js(s, x, press=False):
        r = s.call("Runtime.evaluate", expression=x, awaitPromise=True, returnByValue=True)
        if "lost" in r: r = {"result": {"value": "NO REPLY"}} if press else s.call("Runtime.evaluate", expression=x, awaitPromise=True, returnByValue=True)
        return (r.get("result") or {}).get("value", str(r)[:300])
    def invoke(s, cmd, **a): return s.js("window.__TAURI_INTERNALS__.invoke(%s,%s).then(v=>'OK '+JSON.stringify(v),e=>'REFUSED '+String(e))" % (json.dumps(cmd), json.dumps(a)), press=cmd != "app_version")
    def picture(s, name):
        d = s.call("Page.captureScreenshot", format="png").get("data")
        if d: open(os.path.join(OUTDIR, "proof-%s-%s.png" % (case, name)), "wb").write(base64.b64decode(d)); say("picture", name)
        else: say("no picture", name)
    QUESTION = "(()=>{const o=[...document.querySelectorAll('.modal-overlay')].filter(e=>e.querySelector('.modal-yes')).pop();return o?JSON.stringify([...['h3','p','.modal-yes','.modal-no'].map(q=>o.querySelector(q)?.textContent??'')]):''})()"
    def notes(s): return s.js("JSON.stringify([...document.querySelectorAll('.toast')].map(e=>e.innerText.replace(/\\s+/g,' ').trim()).filter(Boolean))")
OUTDIR = sys.argv[2] if WIN else os.getcwd()
def page(s=90):
    def one():
        try: p = Page(); return p if p.js("typeof document.getElementById('btn-restart-daemon')") == "object" and p.js("!!document.getElementById('btn-restart-daemon')") is True else None
        except (OSError, StopIteration, AssertionError, ValueError): return None
    return until(one, s)
def app(why):
    P = subprocess.Popen([os.path.join(APP, "cys-app.exe")], env=dict(AE, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=%d" % PORT), cwd=HOME, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); say(why, "| app started, number", P.pid); return P
def service():  # (version, number) of the service that answers now
    c, o = cys("identify", t=30)
    v, d = re.search(r'"version": *"([^"]+)"', o), re.search(r'"daemon_pid": *(\d+)', o); return (v and v.group(1), d and int(d.group(1)))
def seat(): m = re.search(r"(surface:\d+)\s+role=worker\b", cys("list", t=30)[1]); return m and m.group(1)  # the app may open other seats of its own: only the worker's window counts
def outcome():  # what the update itself did with the seat; asked before the script gives any restore of its own where the app does it
    s0, w = has("START", n), seat(); own = [l for l in s0 if l[2] == w]; say("the worker's window now:", w, "| started there by itself:", [l[4] for l in own], "| started elsewhere:", [(l[2], l[4][-60:]) for l in s0 if l[2] != w])
    return "HELD" if not own else "OPENED-THE-NEWER" if last in own[-1][4] else "OPENED-THE-OLD" if first in own[-1][4] else "OPENED-ANOTHER"
def files(ids): return {i: open(p, "rb").read() for i in ids for p in [next((os.path.join(d, i + ".jsonl") for d, _, fs in os.walk(os.path.join(HOME, ".cys")) if i + ".jsonl" in fs), None)] if p}
def brief(d): return {i: (hashlib.sha256(b).hexdigest()[:16], len(b)) for i, b in d.items()}
def state(when): say(when, "| cys", cys("--version")[1], "| service (version, number)", service(), "| hook file", {hashlib.sha256(RELEASED).hexdigest(): "released", hashlib.sha256(NEWHOOK).hexdigest(): "mended"}.get(hashlib.sha256(open(HOOK, "rb").read()).hexdigest(), "ANOTHER")); c, o = cys("list", t=30); say("    list:", o[:500].replace("\n", " / "))
def pinned(when):  # what the record says about the seat: a hold counts only while the pin is the one that was listed (governance.rs b2_migrate_listed_in)
    roots = [os.path.join(os.environ["LOCALAPPDATA"], "cys")] if WIN else [ST]; at = [os.path.join(r, "topology.json") for r in roots if os.path.exists(os.path.join(r, "topology.json"))]
    for e in (json.load(open(at[0], encoding="utf-8"))["entries"] if at else []):
        if e.get("role") == "worker": say("record", when, "| pin", e.get("session_id"), "| start record", (e.get("launch_witness") or {}).get("session_id"), "| held", e.get("unknown_kept"), "| listed", bool(e.get("update_listed")))
def lines(o): return [l for l in o.splitlines() if "hold" in l or "bring back" in l]
D = None
try:
    say("CASE", case, time.strftime("%m-%d %H:%M:%S"), sys.platform)
    c, o = cys("init-pack", t=180) if WIN else (0, "by the service"); say("init-pack rc", c)
    if WIN and window:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0, winreg.KEY_ALL_ACCESS) as k:  # the setup starts the new app with the user's own variables, not with ours
            try: old = winreg.QueryValueEx(k, "Path")[0]
            except OSError: old = ""
            winreg.SetValueEx(k, "Path", 0, winreg.REG_EXPAND_SZ, BIN + ";" + old)
        subprocess.run(["setx", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--remote-debugging-port=%d" % PORT], stdout=subprocess.DEVNULL)
        A = app("0.15.8"); W = page(120)
        if not W: lost("the window of the 0.15.8 app cannot be read")
        if not until(lambda: cys("list", t=30)[0] == 0, 90): lost("the app brought no service up")
        say("app_version", W.invoke("app_version")); W.picture("1-app-0.15.8")
    else:
        if not WIN: D = start()
        else: D = subprocess.Popen([CYSD], env=AE, cwd=HOME, stdin=subprocess.DEVNULL, stdout=open(os.path.join(GOT, "cysd.log"), "ab"), stderr=subprocess.STDOUT, creationflags=0x08000000); until(lambda: cys("list", t=30)[0] == 0, 90) or lost("the service does not answer")
    if window and not WIN:  # rehearsal: a page of ours stands in for the window; its button really restarts the test service, hard, as the app does on Windows
        A = subprocess.Popen([shutil.which("bun") or os.path.expanduser("~/.bun/bin/bun"), os.path.join(here, "..", "kit", "standin-port.mjs")], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); W = page(20) or lost("no stand-in page"); say("REHEARSAL: stand-in page, number", A.pid)
        def act():
            global D
            w = Page()
            while w.js("document.title") != "both answered": time.sleep(1)
            cys("restore-check", "--json", "--record"); cys("drain", t=90); D.kill(); D.wait(60); D = start(); cys("restore", "--include-master", CYS_RESTORE_AUTO="1")
        threading.Thread(target=act, daemon=True).start()
    if not until(lambda: os.path.exists(HOOK), 60): lost("no pack with the hook")
    RELEASED = open(HOOK, "rb").read(); TRIAL = NEWHOOK; assert hashlib.sha256(RELEASED).hexdigest().startswith("5c696cf2"), "not the hook of 0.15.8"
    q = lambda f: ('bash "%s"' % f.replace("\\", "/")) if WIN else "sh '%s'" % f
    for k, v in (("hook", q(HOOK)), ("status", q(os.path.join(PACK, "hooks", "cys-statusline.sh"))), ("probe", "exit 0")): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
    c, o = cys("launch-agent", "--role", "worker", "--agent", "claude", "--cwd", WD, t=300); say("launch-agent rc", c); r = until(lambda: [l for l in has("READY") if l[2] == seat()], 180)
    if not r: say(o[-600:]); lost("the stand-in was not started")
    sid, first = r[0][2], r[0][4]; time.sleep(14); clear(sid, "wrong-1"); last = clear(sid, "wrong-2")
    if not FOUND or any("=MOVED" in f for f in FOUND): lost("the seat is not wrong: the pin moved with the released hook")
    before = files([first, last]); say("conversations: the old one", first, "| the newer one", last, "| their files", brief(before)); state("BEFORE THE UPDATE"); check()
    if window:
        a = W.invoke("install_update", force=False); say("ASKED BY THE 0.15.8 APP, 1:", a); a = W.invoke("install_update", force=True, listedOk=False); say("ASKED BY THE 0.15.8 APP, 2:", a); FOUND.append("asked-before-the-update=" + ("YES" if "listed_seats:" in str(a) else "NO"))
        n0 = len(log()); time.sleep(4); say("answered no: anything started or ended?", [l[3] for l in log()[n0:]]); say("answered yes:", W.invoke("install_update", force=True, listedOk=True))
    else: c, o = cys("restore-check", "--json", "--record"); say("restore-check --json --record rc", c, "|", o[:900]); FOUND.append("listed-before-the-update=" + ("YES" if last in o else "NO"))
    n = len(log())
    if WIN:
        S = subprocess.Popen([SETUP, "/P"] + (["/R"] if window else []) + ["/UPDATE", "/ARGS"], env=AE, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); say("the setup of the draft is running, number", S.pid)
        if window: time.sleep(1); A.terminate()  # the app ends itself right after it has started the setup
        say("setup rc", S.wait(420))
        if window:
            W = page(120)
            FOUND.append("app-restarted-by-script=" + ("NO" if W else "YES"))
            if not W:  # the setup starts the app with the user's variables; without the port in them the script starts the installed app once more
                say("no window with a test port: the app is started again by the script"); subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Process cys-app -ErrorAction SilentlyContinue | Where-Object Path -like '%s*' | Stop-Process -Force" % APP]); time.sleep(3); A = app("0.15.9"); W = page(120)
            if not W: lost("the window of the 0.15.9 app cannot be read")
            say("app_version", W.invoke("app_version")); time.sleep(45); say("NOTES ON THE SCREEN:", W.notes()); W.picture("2-app-0.15.9")
    else: put_trial(); say("REHEARSAL: no second setup, only the hook")
    state("AFTER THE SETUP, BEFORE THE RESTART"); say("in the seat since the setup:", [l[3:] for l in log()[n:] if l[3] in ("START", "READY", "CLEARED")]); held = []
    if window:
        q0 = W.js(Page.QUESTION); say("a question is open by itself:", q0) if q0 else None; old = service(); pinned("before the button"); say("button pressed:", W.js("(()=>{const b=document.getElementById('btn-restart-daemon');const t=b.innerText;b.click();return t})()", press=True)); asked, quiet, t = [], 0, time.time()
        while time.time() - t < 300 and quiet < 45:
            a = W.js(Page.QUESTION)
            if a:
                h, text, yes, no = json.loads(a); asked.append(h); say("QUESTION %d:" % len(asked), h, "|", text.replace("\n", " / "), "| buttons:", yes, "/", no); W.picture("3-question-%d" % len(asked)); quiet = 0
                if len(asked) > 6: missed("questions", "more than six"); break
                W.js("document.querySelectorAll('.modal-overlay .modal-yes')[document.querySelectorAll('.modal-overlay .modal-yes').length-1].click()", press=True)
            elif service()[1] not in (None, old[1]): quiet += 3
            time.sleep(3)
        FOUND.append("questions-at-the-restart=%d" % len(asked)); say("NOTES ON THE SCREEN:", W.notes()); W.picture("4-after-the-restart")
        if service()[1] in (None, old[1]): missed("restart", "no new service: before %s, now %s" % (old, service()))
        time.sleep(15); what = outcome(); n2 = len(log()); c, o = cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); held = lines(o); say("what cys says when asked again, restore rc", c, "|", o[:900].replace("\n", " / "))
        time.sleep(10); more = has("START", n2); say("started by the script's own restore:", [(l[2], l[4][-60:]) for l in more]); FOUND.append("script-restore-started=" + (str(len(more)) if more else "NOTHING"))
    else:
        c, o = cys("restore-check", "--json", "--record"); say("restore-check --json --record rc", c, "|", o[:900]); say("drain rc", cys("drain", t=90)[0]); pinned("before the end of the old service"); D.kill(); D.wait(60); say("service", D.pid, "ended hard by its number, as the app does on Windows (taskkill /F):", D.returncode); time.sleep(3); pinned("after it")
        if WIN: D = subprocess.Popen([CYSD], env=AE, cwd=HOME, stdin=subprocess.DEVNULL, stdout=open(os.path.join(GOT, "cysd.log"), "ab"), stderr=subprocess.STDOUT, creationflags=0x08000000); until(lambda: cys("list", t=30)[0] == 0, 90) or lost("the new service does not answer"); say("init-pack rc", cys("init-pack", "--no-install-hook", t=180)[0])
        else: D = start()
        time.sleep(6); c, o = cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); held = lines(o); say("restore rc", c, "|", o[:1200].replace("\n", " / "))
    if not window: time.sleep(15); what = outcome()
    state("AFTER THE RESTART"); pinned("after the restart"); FOUND.append("after-the-restart=" + what)
    now = files([first, last]); say("the files of the two conversations now", brief(now)); FOUND.append("newer-file=" + ("GONE" if last not in now else "THERE,unchanged" if now[last] == before.get(last) else "THERE,whole,grown" if last in before and now[last].startswith(before[last]) else "THERE,BUT-NOT-THE-SAME")); check()
    k = "on that conversation: "; way = next((l.split(k, 1)[1].strip() for l in held if k in l), None); say("THE LINE THE USER GETS:", held)
    if not way: missed("command", "no line names the command")
    else:
        n = len(log()); p = subprocess.run(["powershell", "-NoProfile", "-Command", way] if WIN else ["/bin/sh", "-c", way], env=E, cwd=WD, capture_output=True, timeout=300, stdin=subprocess.DEVNULL); say("the command, rc", p.returncode, "|", (p.stdout + p.stderr).decode("utf-8", "replace")[-300:].replace("\n", " / ")); r = until(lambda: [l for l in has("READY", n) if l[2] == seat()], 180)
        if not r: missed("started-by-the-command", "no seat came up")
        else:
            FOUND.append("started-by-the-command=" + ("THE-NEWER" if r[-1][4] == last else "THE-OLD" if r[-1][4] == first else r[-1][4])); time.sleep(14)
            if not WIN and open(HOOK, "rb").read() != TRIAL: put_trial()
            newest = clear(r[-1][2], "clear-after-it"); check(); pin(newest, first)
    say("RESULT", case, "|", " | ".join(FOUND)); print("::notice title=%s::%s" % (case, " | ".join(FOUND)))
    if MISSED: print("::error title=%s NOT MEASURED::%s" % (case, ", ".join(MISSED))); raise SystemExit(1)
except Exception:
    import traceback; say("NOT MEASURED: the script stopped"); say(traceback.format_exc()[-1500:]); dump(); print("::error title=%s NOT MEASURED::the script stopped" % case); raise SystemExit(1)
finally:
    if window and not WIN: A.terminate(); say("stand-in page", A.pid, "ended by its number:", A.wait(20))
    if D and D.poll() is None: D.terminate(); D.wait(120); say("service", D.pid, "ended by its number:", D.returncode)
