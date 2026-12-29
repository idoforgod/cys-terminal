# The fetch look (goes into no release, publishes nothing, holds no secret). The question: does an installed 0.15.10 find the PUBLIC 0.15.11 by itself, fetch it, install it, and does its seat come back?
# Fixed before the run: the nine rows and what is wanted stand in table.json (page: TABLE-FETCH.md, made from it). GREEN = 9 of 9. What is not read is NOT MEASURED, never green.
# HOW LONG: up to 25 min till the old app has said "no update" (about 2 min were measured in trial 2); then it waits up to 180 min for the public address; then up to 60 min of measuring. The job's own limit is 300.
#           THE END OF THE WAITING: 180 min over = every row NOT MEASURED. Nothing is asked again and nothing is started later.
# The course: 0.15.10 is installed, one seat, two /clear with the user's own mend in the hook (as update-own in trial 2). The old app is asked once: "no update" (line NO UPDATE). It is closed by its own exit (line WAITING).
#           When the address names 0.15.11 (line PUBLIC) it is started anew, so that it looks by itself. Then the same calls as its buttons make: check_update, install_update ONCE, and one press of the restart button.
#           The case itself starts no setup of 0.15.11, starts no app after the update and ends none of the programs it asks about.
# The helpers (window, seat, /clear, restart, what the seat opened) are those of trial 2 but for the first comment lines: pinupd.py up to the start of its cases, which takes pinwin.py in the same way. Judge: rows.py, likewise.
#   fetch.py start <out>                     starts the course beside the steps of the job and comes back at once
#   fetch.py follow <out> <word> <min> [no]  shows its lines till one begins with <word> (0), with [no] (1), it has ended (1) or the minutes are over (1). END = to its end, 0 only when it says RESULT
#   fetch.py judge <proof file>              every row, and ONE LAST LINE that tells the kinds apart. 0 GREEN, 1 RED ROWS 3 TO 6, 2 RED ROWS 7 TO 9, 3 NOT MEASURED
#   fetch.py prove                           the sums of these files, and the last line on made-up results: each row once wrong, once missing
import glob, hashlib, importlib.util, json, os, re, subprocess, sys, tempfile, threading, time, traceback, urllib.request
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
HERE = os.path.dirname(os.path.abspath(__file__)); OLD, NEW = "0.15.10", "0.15.11"; BEFORE, WAIT, MEASURE = 25 * 60, 180 * 60, 60 * 60
RELEASES = "https://github.com/idoforgod/cys-terminal/releases/"; LATEST = RELEASES + "latest/download/latest.json"  # the one address in the settings of 0.15.10 (src-tauri/tauri.conf.json l.48-54)
SETUP_NEW = RELEASES + "download/v%s/cys_%s_x64-setup.exe" % (NEW, NEW); SUMS_NEW = RELEASES + "download/v%s/SHA256SUMS.txt" % NEW

# What only this case asks. It stands BEFORE the helpers are taken in, so that a try with stand-ins can put its own in their place.
def fetch(url): return urllib.request.urlopen(url, timeout=30).read().decode("utf-8")  # no sign-in, as every user
def public():  # (version, address of the Windows setup) as the public address names them now; not read = (None, why)
    try: d = json.loads(fetch(LATEST)); return str(d["version"]).removeprefix("v"), d["platforms"]["windows-x86_64"]["url"]
    except Exception as e: return None, repr(e)[:160]
def public_sum():  # the sum of the setup in the public list; None = not read
    try: s = [l.split()[0].lower() for l in fetch(SUMS_NEW).splitlines() if len(l.split()) == 2 and l.split()[1].lstrip("*") == SETUP_NEW.rsplit("/", 1)[1]]; return s[0] if len(s) == 1 and re.fullmatch("[0-9a-f]{64}", s[0]) else None
    except Exception as e: say("the public list of sums is not read:", repr(e)[:160]); return None
def apps_in(text): return {int(a): b for a, b in (l.split("|", 1) for l in text.splitlines() if re.match(r"\d+\|", l))}
def apps():  # number -> file of every cys-app that lives now
    return apps_in(subprocess.run(["powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Process cys-app -ErrorAction SilentlyContinue | ForEach-Object { '{0}|{1}' -f $_.Id,$_.Path }"], capture_output=True, timeout=90, stdin=subprocess.DEVNULL).stdout.decode("utf-8", "replace"))
def fetched():  # what 0.15.10's updater wrote before it started it; the file stays there (src/update_launch.rs l.11)
    return sorted({os.path.realpath(p) for d in {os.environ.get("TEMP"), os.environ.get("TMP"), tempfile.gettempdir()} if d for p in glob.glob(os.path.join(glob.escape(d), "*-%s-updater-*" % NEW, "*-installer.exe"))})
def registry():  # the test port of the window and the user's Path, as in trial 2 (pinupd.py, the block under `if REG:`), on GitHub's throwaway machine only
    if not REG: say("REGISTRY: NOTHING WRITTEN"); return
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0, winreg.KEY_ALL_ACCESS) as k:
        try: old = winreg.QueryValueEx(k, "Path")[0]
        except OSError: old = ""
        winreg.SetValueEx(k, "Path", 0, winreg.REG_EXPAND_SZ, BIN + ";" + old)
    for name in ("cys-app.exe", "*"): winreg.SetValueEx(winreg.CreateKeyEx(winreg.HKEY_LOCAL_MACHINE, r"Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments", 0, winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY), name, 0, winreg.REG_SZ, "--remote-debugging-port=%d" % PORT)
    say("REGISTRY: test port and Path written")

def quiet(f, *a):  # a helper of trial 2 that writes rows of its own table: its facts are shown and given back, not judged here
    facts, was = {}, globals()["row"]
    def keep(name, **k): facts.update(k); say("seen:", name, "|", json.dumps(k, ensure_ascii=False))
    globals()["row"] = keep
    try: return f(*a), facts
    finally: globals()["row"] = was
def the_window(why_not):
    w = page(120)
    if not w: why(why_not + ", 120 s"); w = page(60)
    return w
def saved():  # the conversation in the service's own file that a restart would bring back
    p = os.path.join(os.environ["LOCALAPPDATA"], "cys", "topology.json") if WIN else ST + "/topology.json"; e = [e for e in json.load(open(p, encoding="utf-8"))["entries"] if e.get("role") == "worker"]; return e[0].get("session_id") if len(e) == 1 else None
def mark():  # the update mark at the top of the window (index.html l.24, main.ts l.8394-8401): shown?, its class, its sign, its words
    x = W.js("(()=>{const b=document.getElementById('update-badge');return JSON.stringify(b?[!b.hidden,b.className,b.textContent,b.title]:null)})()")
    try: m = json.loads(x); return m if isinstance(m, list) and len(m) == 4 else None
    except (TypeError, ValueError): return None
def on(m): return bool(m[0]) and "ok" not in m[1].split()
def names_it(m): return re.search(r"새 본체(?: 버전)? %s(?!\d)" % re.escape(NEW), m[3]) is not None  # updateplan.ts, "binary" and "pack-and-binary"
def over(n): say("RESULT fetch ended at row %d: what comes after it cannot be asked" % n)

def before():  # up to "no update"; these lines are those of update-own (pinupd.py), without its rows
    global A, W, RELEASED, TRIAL, USERS
    say("CASE fetch", time.strftime("%m-%d %H:%M:%S"), sys.platform, "| the setup that was installed:", os.environ.get("A9421_SETUP_SHA256")); say("init-pack rc", cys("init-pack", t=180)[0]); registry()
    A = app(OLD); W = the_window(OLD) or lost("the window of the 0.15.10 app cannot be read")
    until(lambda: cys("list", t=30)[0] == 0, 90) or lost("the app brought no service up")
    say("app_version", W.invoke("app_version")); W.picture("1-app-0.15.10"); until(lambda: os.path.exists(HOOK), 60) or lost("no pack with the hook")
    RELEASED = open(HOOK, "rb").read(); TRIAL = NEWHOOK; hashlib.sha256(RELEASED).hexdigest().startswith("efc7051f") or lost("not the hook of 0.15.10")
    q = lambda f: ('bash "%s"' % f.replace("\\", "/")) if WIN else "sh '%s'" % f
    for k, v in (("hook", q(HOOK)), ("status", q(os.path.join(PACK, "hooks", "cys-statusline.sh"))), ("probe", "exit 0")): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
    c, o = cys("launch-agent", "--role", "worker", "--agent", "claude", "--cwd", WD, t=300); say("launch-agent rc", c); r = until(lambda: [l for l in has("READY") if l[2] == seat()], 180)
    if not r: say(o[-600:]); lost("the stand-in was not started")
    sid, first = r[0][2], r[0][4]; time.sleep(14)
    a = b'cys_timeout_run 10 cys usage-register --transcript "$TP"'; USERS = RELEASED.replace(a, a.replace(b"cys_timeout_run 10 ", b"")); USERS != RELEASED or lost("the user's own change does not fit the hook"); open(HOOK, "wb").write(USERS)  # his mend lies in the hook before he clears for the first time
    quiet(clear_row, sid, 1); last = quiet(clear_row, sid, 2)[0] or lost("no second conversation with the user's own hook"); IDS["worker"] = (first, last)
    say("conversations (the first, the newest):", IDS["worker"]); state("BEFORE THE UPDATE")
    for n in (1, 2, 3):  # one answer is wanted; asked again only when there was none
        said = str(W.invoke("check_update")); say("the 0.15.10 app is asked for an update, %d:" % n, said[:300])
        if said.startswith("OK "): break
        time.sleep(30)
    v, m = public(), mark(); say(*(("NO UPDATE | the installed 0.15.10 was asked and says: no update |",) if said == "OK null" else ("NO CONTROL | the installed 0.15.10 did not say 'no update' but:", said[:200], "|")), "the public address names", v[0] or v, "| its own mark:", json.dumps(m, ensure_ascii=False))
    try: say("THE OLD APP IS CLOSED by its own exit:", W.ask("Runtime.evaluate", expression="window.__TAURI_INTERNALS__.invoke('plugin:process|exit',{code:0}).catch(e=>String(e))", awaitPromise=True, returnByValue=True))
    except Exception as e: say("THE OLD APP IS CLOSED by its own exit, the line to it broke:", repr(e)[:120])
    until(lambda: A.poll() is not None and shut(), 60) or lost("the old app did not close")
    say("the service goes on:", service(), "| the seat:", seat())
def shut():  # nobody listens on the test port any more
    try: socket.create_connection(("127.0.0.1", PORT), 3).close(); return False
    except OSError: return True
def wait():
    global END
    t, till, seen, right = time.time(), time.time() + WAIT, None, 0; END = till + MEASURE
    say("WAITING | for %s at %s, without sign-in, every 20 s, at most %d min; over = every row NOT MEASURED" % (NEW, LATEST, WAIT // 60))
    while time.time() < till:
        now = public(); right = right + 1 if now == (NEW, SETUP_NEW) else 0
        if now != seen: say("the public address names:", *now); seen = now
        if right == 2:  # two looks, 20 s apart: the first moment of a public step is nobody's measure
            END = time.time() + MEASURE; s = int(time.time() - t); say("PUBLIC | the address names %s after %d s" % (NEW, s)); row("1 the public address", version=now[0], setup=now[1], waited="%d s" % s); return True
        time.sleep(20)
    say("NOT MEASURED: the public address did not name %s with its setup in %d min; the last look: %s %s" % (NEW, WAIT // 60, *(seen or ("none", "")))); return False
def after():
    global A, W
    A = app("0.15.10, started anew"); old = A.pid; W = the_window("0.15.10 anew") or lost("the window of the 0.15.10 app cannot be read"); a, s, there, k = app_says(), service()[0], bool(seat()), saved()
    row("2 the old app", setup=os.environ.get("A9421_SETUP_SHA256"), app=a, service=s, seat_lives=there, newest_is_saved=None if k is None else k == IDS["worker"][1], number=old)
    if not (a == s == OLD and there and k == IDS["worker"][1]): return over(2)
    m = until(lambda: next((m for m in [mark()] if m and on(m) and names_it(m)), None), 180) or mark(); row("3 it finds by itself", mark_is_shown=m and on(m), names_the_new_one=m and names_it(m), seen=json.dumps(m, ensure_ascii=False)); W.picture("2-it-finds-by-itself")
    said = str(W.invoke("check_update")); d = json.loads(said[3:]) if said.startswith("OK {") else {}; none = "no update" if said == "OK null" else "REFUSED" if said.startswith("REFUSED") else None
    row("4 it finds when asked", version=d.get("version") or none, current=d.get("current") or none, answer=said[:300])
    if d.get("version") != NEW: return over(4)
    t = time.time()
    try: W.js("(window.__fetch='',window.__TAURI_INTERNALS__.invoke('install_update',{force:true,listedOk:true}).then(v=>{window.__fetch='OK '+JSON.stringify(v)},e=>{window.__fetch='REFUSED '+String(e)}),'asked')", press=True)
    except RuntimeError as e: say("the line that asked it broke:", e)  # it is NOT asked a second time
    def answer():  # asked once; from here on only looked at. A line that breaks is no answer: the app ends itself when the setup has started (main.rs l.9707)
        if A.poll() is not None: return "THE APP IS GONE"
        try: return (W.ask("Runtime.evaluate", expression="window.__fetch", returnByValue=True).get("result") or {}).get("value") or None
        except Exception: return None
    got = until(answer, 600); no = got is not None and got.startswith("REFUSED"); say("install_update, asked once, after %d s:" % (time.time() - t), got)
    if not no: until(lambda: A.poll() is not None, max(1, 600 - (time.time() - t)))
    gone = A.poll() is not None; files = fetched(); have = {f: summed(f) for f in files}; want = until(public_sum, 120); say("fetched:", have, "| the public sum:", want)
    row("5 it fetches, the signature is right", refused=None if got is None else no, fetched_is_the_public_setup=None if not have or not want else set(have.values()) == {want}, answer=got, sum=", ".join(sorted(set(have.values()))))
    if no: return over(5)
    row("6 it makes way", old_app_gone=gone, number=old, end_code=A.poll(), seconds=int(time.time() - t))
    if not gone: return over(6)
    t = time.time(); new = until(lambda: {n: p for n, p in apps().items() if n != old}, 600); s = int(time.time() - t); say("another cys-app after %d s:" % s, new); W = the_window("after the update") if new else None
    says = app_says() if W else None; new = {n: p for n, p in apps().items() if n != old}; f = os.path.join(APP, "cys-install-failure.txt"); bad = os.path.exists(f); i = os.path.join(APP, "cys-installed-version.txt")
    if bad: say("cys-install-failure.txt:", open(f, encoding="utf-8", errors="replace").read()[:1500])
    say("the installer's own mark:", open(i, encoding="utf-8", errors="replace").read().strip() if os.path.exists(i) else "NOT THERE")
    row("7 it installs and comes back", another_number=bool(new), app=says, no_failure_file=not bad, number=", ".join(map(str, sorted(new))), seconds=s)
    if not W: return over(7)
    told_now(15); W.picture("3-app-after-the-update"); state("AFTER THE UPDATE, BEFORE THE RESTART"); was = service(); again("first-restart")  # as in trial 2: one press, the window's own questions answered yes
    now = until(lambda: next((x for x in [service()] if x[0]), None), 60) or (None, None); row("8 the service after one press", answers=bool(now[0]), version=now[0] or "none", another_number=now[1] not in (None, was[1]), number="%s, before %s" % (now[1], was[1]))
    f = quiet(restart_row, 1, "first-restart")[1]; row("9 the seat", **{k: f.get(k) for k in ("opens", "asked_about_an_old_conversation", "newest_file")}); say("RESULT fetch measured to its end")

def run(out):
    global case, OUT, OUTDIR, END
    whole = "broken"; at = lambda n: os.path.join(out, n)
    def beat():
        while True: open(at("alive"), "a").close(); os.utime(at("alive")); stop.wait(10)
    stop = threading.Event(); threading.Thread(target=beat, daemon=True).start()
    try:
        sys.argv = ["pinupd.py", "update-own", out, "no setup of ours: the app itself fetches it"]; text = open(os.path.join(HERE, "pinupd.py"), encoding="utf-8").read(); exec(compile(text[:text.index("D = A = None\ntry:\n")], "pinupd.py", "exec"), globals())
        case, OUTDIR, END = "fetch", out, time.time() + BEFORE; OUT.close(); OUT = open(at("proof-fetch.txt"), "a", encoding="utf-8")
        try: before(); wait() and after(); whole = "whole"
        except Exception: say("NOT MEASURED: the script stopped"); say(traceback.format_exc()[-1500:]); dump()
        finally: seatlog()
    finally: open(at("ended"), "w").write(whole)
def begin(out):
    os.makedirs(out, exist_ok=True); p = subprocess.Popen([sys.executable, "-X", "utf8", "-I", "-B", "-u", os.path.abspath(__file__), "run", out], stdin=subprocess.DEVNULL, stdout=open(os.path.join(out, "run.log"), "ab"), stderr=subprocess.STDOUT, **({"creationflags": 0x08000200} if os.name == "nt" else {"start_new_session": True}))
    print("the course runs beside the steps, number", p.pid); return 0
def follow(out, word, minutes, no=None):
    at = lambda n: os.path.join(out, n); t = time.time(); pos = int(open(at("followed")).read()) if os.path.exists(at("followed")) else 0
    def end(code, why): open(at("followed"), "w").write(str(pos)); print(why, flush=True); return code
    while True:
        ended = open(at("ended")).read() if os.path.exists(at("ended")) else ""
        with open(at("run.log"), "rb") as f: f.seek(pos); new = f.read()
        for l in new[:new.rfind(b"\n") + 1].splitlines(keepends=True):
            pos += len(l); s = l.decode("utf-8", "replace").rstrip(); print(s, flush=True); s = re.sub(r"^ *[0-9.]+s ", "", s)
            if word != "END" and s.startswith(word): return end(0, "-- reached: " + word)
            if no and s.startswith(no): return end(1, "::error title=%s::%s" % (no, s[:300]))
        if ended: return end(0 if word == "END" and ended == "whole" else 1, "-- the course has ended, " + ended)
        if os.path.exists(at("alive")) and time.time() - os.path.getmtime(at("alive")) > 120: return end(1, "::error title=NOT MEASURED::the course does not run any more")
        if time.time() - t > float(minutes) * 60: return end(1, "::error title=NOT MEASURED::%s minutes over" % minutes)
        time.sleep(2)

def rows_py(): s = importlib.util.spec_from_file_location("rows", os.path.join(HERE, "rows.py")); m = importlib.util.module_from_spec(s); s.loader.exec_module(m); return m
def kind(bad):  # what the last line says. Harm first: a row 7 to 9 with another value counts before everything else
    wrong = {int(b[1][0]) for b in bad if b[0] == "WRONG" and re.match(r"\d ", b[1])}
    if not bad: return 0, "GREEN - 9 of 9 rows: an installed %s found, fetched and installed the public %s by itself, and its seat came back" % (OLD, NEW)
    names = "; ".join(sorted({"%s (%s)" % (b[1], b[0]) for b in bad}))
    if wrong & {7, 8, 9}: return 2, "RED, ROWS 7 TO 9 - " + names
    if wrong & {3, 4, 5, 6}: return 1, "RED, ROWS 3 TO 6 - " + names
    return 3, "NOT MEASURED - " + names
def judge(path):
    r = rows_py(); code, word = kind(r.verdict("fetch", r.read(path))[0]); print("::%s title=the fetch look::%s" % ("error" if code else "notice", word[:1500])); print("# RESULT " + word); return code
def prove():
    bad, n, r = [], 0, rows_py(); names = [x["row"] for x in r.JOBS["fetch"]]
    for l in open(os.path.join(HERE, "SHA256SUMS.txt"), encoding="utf-8"):
        s, f = l.split(); n += 1
        if hashlib.sha256(open(os.path.join(HERE, f), "rb").read()).hexdigest() != s: bad.append("another file: " + f)
    def case(what, want, text): nonlocal n; n += 1; got = kind(r.judge("fetch", text)[0]); (got[0] == want[0] and got[1].startswith(want[1])) or bad.append("%s: %s" % (what, got[1][:120]))
    G, S, H, M = (0, "GREEN"), (1, "RED, ROWS 3 TO 6"), (2, "RED, ROWS 7 TO 9"), (3, "NOT MEASURED"); wrong = lambda x: {f: r.other(f, w) for f, w in x["want"].items()}
    def world(w=(), m=()): return r.made_up("fetch", lambda i, x, facts: [] if i + 1 in m else [dict(facts, **wrong(x))] if i + 1 in w else [facts])
    case("all right", G, world()); case("nothing at all", M, ""); case("all rows missing", M, world(m=range(1, 10)))
    for i in range(1, 10): case("wrong: " + names[i - 1], M if i < 3 else S if i < 7 else H, world(w=[i])); case("missing: " + names[i - 1], M, world(m=[i]))
    case("5 wrong, the rest not asked", S, world([5], range(6, 10))); case("7 wrong, the rest not asked", H, world([7], [8, 9])); case("3 and 9 wrong", H, world([3, 9])); case("4 wrong, 8 missing", S, world([4], [8])); case("broken off after row 6", M, r.made_up("fetch", lambda i, x, f: [f] if i < 6 else [], end=False))
    print("::%s title=the last line itself::%d looks, wrong %d%s" % ("error" if bad else "notice", n, len(bad), ": " + "; ".join(bad)[:900] if bad else "")); return 1 if bad else 0
if __name__ == "__main__":
    a = sys.argv[1:]; sys.exit({"start": begin, "run": run, "follow": follow, "judge": judge, "prove": prove}[a[0]](*a[1:]))
