# Trial only (goes into no release): 0.15.10 with one seat at work, updated by the setup under test (0.15.11) in the real app; its page is read and its buttons are pressed through the local test port of its window.
# One seat, two /clear before the update, two restarts by the button, one /clear between them; at the end the app is closed and started again. Its lines "ROW <name> | <facts>" are judged by rows.py against table.json, fixed before the run.
# New against the older job: the two versions; the look at the Control Center (function look: once as a control in the window of 0.15.10, twice in 0.15.11); the rows that say how far the update came, whether the setup came to its end and brought the app up, whether the seat is there at the last opening and answers in its newest conversation,
# and, at three places, whether every conversation of the seat still begins with its bytes from right before the setup. The app's own updater is not called: it would ask the public feed. Left out: the user's own change of the hook file,
# because that file is the same in both versions; instead nothing may be said about a changed file and no copy may be made. The branches for other cases are not reached.
# Windows: pinupd.py <case> <out> <setup under test>
import base64, hashlib, os, socket, struct, sys, urllib.request
here = os.path.dirname(os.path.abspath(__file__)); _t = open(os.path.join(here, "pinwin.py"), encoding="utf-8").read(); exec(compile(_t[:_t.index("D = None\ntry:\n")], "pinwin.py", "exec"))
window = flow == "update-window"; END = time.time() + (float(os.environ.get("LOOK_LIMIT", 7200)) if case == "update-own" else 1750); PORT = 9333; SETUP = sys.argv[3] if WIN else None; NEWHOOK = open(os.path.join(here, "session-start.mended.sh"), "rb").read(); OWN = case == "update-own"; USERS = None; WRONG = []; SENT = "내용이 바뀌어 있던 파일 대신 새 버전의 파일을 쓰고 있습니다"  # P3
REG = WIN and window and os.environ.get("GITHUB_ACTIONS") == "true"  # ONLY then is the registry written (two places, both under `if REG:`); anywhere else the script writes nothing there
AE = {k: v for k, v in E.items() if k not in ("CYS_NO_AUTOSTART", "CYS_SOCKET") and not k.startswith("WEBVIEW2_")} if WIN else dict(E)  # app, setup and service: as at a user's, no name of ours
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
LAST = "nothing tried yet"
def row(name, **facts): say("ROW", name, "|", json.dumps(facts, ensure_ascii=False, sort_keys=True))
def summed(p): return hashlib.sha256(open(p, "rb").read()).hexdigest()
def app_says(): m = re.search(r"\d+\.\d+\.\d+", str(W.invoke("app_version"))) if WIN else None; return m and m.group(0)
def clear_row(sid, k):  # update-own: one /clear and two rows about it; what the service said, and what stands in its own file afterwards
    new = clear(sid, "clear-%d" % k); row("/clear %d, the line itself" % k, arrived=bool(new))
    if not new: return None
    word = next((f.split("=", 1)[1] for f in reversed(FOUND) if f.startswith("clear-%d=" % k)), ""); by = next((p.get("source") for _, n, p in reversed(events()) if n == "usage.session_repinned" and p.get("to") == new), None); pinned("after /clear %d" % k); p = os.path.join(os.environ["LOCALAPPDATA"], "cys", "topology.json") if WIN else ST + "/topology.json"
    e = [e for e in json.load(open(p, encoding="utf-8"))["entries"] if e.get("role") == "worker"]; row("/clear %d, the saved conversation" % k, service_said="MOVED" if word == "MOVED" else "STAYED" if word.startswith("STAYED:") and word != "STAYED:None" else None, by=by or word, saved_is_the_new_one=e[0].get("session_id") == new if len(e) == 1 else None); return new
BASE = {}  # update-own: conversation -> its bytes when it was last found whole; first filled right before the setup starts
def ever_seen(): return sorted(set(BASE) | {l[4] for l in log() if l[3] in ("READY", "CLEARED")})  # only our seat runs the stand-in, and it writes the file before it notes one of these words
def conversations(place):  # every conversation ever seen in the seat is there and still begins with its earlier bytes; the base grows only with a file that was whole
    ids = ever_seen(); now = files(ids); off = {i: "GONE" if i not in now else "EMPTY" if not now[i] else "IT DOES NOT BEGIN WITH ITS EARLIER BYTES" for i in ids if not now.get(i) or not now[i].startswith(BASE.get(i, b""))}
    say("the conversations", place, brief(now), "| not whole:", off or "none"); BASE.update({i: b for i, b in now.items() if i not in off}); row("the conversations " + place, all_whole=bool(ids) and not off, files=len(now))
def answers_in(who, known, newest):  # the seat is asked one line, typed as in the other steps; which conversation takes it? known = the conversations at the close of the app. Only the file of the newest one may grow, and it still begins with its earlier bytes
    if not who: return "NO SEAT"
    line = "one more question"; was = files(ever_seen()); n = len(log()); typed(who, line)
    if not until(lambda: [l for l in has("TYPED", n) if line in l[4]], 60): return "NOTHING WAS NOTED"
    until(lambda: any(line.encode() in b[len(was.get(i, b"")):] for i, b in files(ever_seen()).items()), 20); now = files(ever_seen()); grew = sorted(i for i in now if now[i] != was.get(i)); born = sorted(set(ever_seen()) - known)  # the program notes the line first and writes the file after that
    say("asked one line at the last opening:", who, "| newest", newest, "| files that changed:", grew, "| born since the close:", born or "none")
    if born: return "A NEW ONE, BORN SINCE THE CLOSE: " + ", ".join(born)
    if grew != [newest]: return "NO FILE GREW" if not grew else "NOT ONLY THE NEWEST: " + ", ".join(grew) if newest in grew else "ANOTHER ONE: " + ", ".join(grew)
    return "THE NEWEST" if newest in BASE and now[newest].startswith(BASE[newest]) and now[newest].startswith(was.get(newest, b"")) and line.encode() in now[newest][len(was.get(newest, b"")):] else "THE NEWEST, BUT ITS EARLIER BYTES ARE NOT THERE"
def look(name, press):  # the Control Center as it stands at its first opening in this window: the marked tab, the shown view, the frames in the whole page. press=False: only read, the panel stays closed (opening it in 0.15.10 would start its 3D screen)
    facts, file = {}, os.path.join(OUTDIR, "proof-%s-%s.png" % (case, name.replace(" ", "-")))
    if press: say("a question is open over it:", W.js(Page.QUESTION) or "none"); W.js("(()=>{if(document.getElementById('cc-panel').hidden)document.getElementById('btn-cc').click()})()", press=True); time.sleep(6)
    a = W.js("JSON.stringify({open:!document.getElementById('cc-panel').hidden,tab:[...document.querySelectorAll('#cc-tabs .cc-tab.active')].map(e=>e.dataset.view).join(),view:[...document.querySelectorAll('#cc-panel [id^=cc-view-]')].filter(e=>!e.hidden).map(e=>e.id).join(),frames:document.querySelectorAll('iframe').length,office_tabs:document.querySelectorAll('#cc-tabs [data-view=office]').length})"); say("look:", name, a)
    try: facts = json.loads(a)
    except (TypeError, ValueError): pass
    if press: W.picture(name.replace(" ", "-")); facts["picture"] = os.path.exists(file); W.js("document.getElementById('btn-cc-close').click()", press=True)
    row(name, **facts)
def restart_row(k, tag):  # update-own: what the restart by the button did, from what again() found
    f = {x.split("=", 1)[0]: x.split("=", 1)[1] for x in FOUND if x.startswith(tag + ":")}; seen = f.get(tag + ":worker", ""); what, _, kept = seen.partition(",newer-file-"); asked = f.get(tag + ":questions", "")
    row("restart %d by the button of the window" % k, service=service()[0], opens={"OPENED-THE-NEWER": "THE NEWEST", "OPENED-THE-OLD": "THE FIRST"}.get(what, what) or None, asked_about_an_old_conversation=None if not asked else asked.endswith("YES"), newest_file=None if not kept else "whole" if kept in ("THERE,unchanged", "THERE,whole,grown") else kept)
MARK = os.environ.get("LOOK_PAGE_MARK")  # Mac only: the runner writes it into our stand-in page
def holder():  # Mac only, looking: the numbers of the programs that listen on the test port; one that answers without a name counts too
    p = [int(x) for x in subprocess.run(["/usr/sbin/lsof", "-nP", "-t", "-iTCP:%d" % PORT, "-sTCP:LISTEN"], capture_output=True, text=True).stdout.split()]
    try: p or socket.create_connection(("127.0.0.1", PORT), 3).close(); return p or ["without a name"]
    except OSError: return []
def page(s=90):
    def one():
        global LAST
        if not WIN and holder() != [A.pid]: LAST = "the port is held by %s and not by our own page alone, number %s; not spoken to" % (holder(), A.pid); return None
        try: p = Page(); there = p.js("!!document.getElementById('btn-restart-daemon')"); LAST = "a page answers, its restart button is there: %s" % there; return p if there is True and (WIN or MARK and p.js("window.__look_mark") == MARK) else None  # on a Mac a page without our mark is never pressed
        except (OSError, StopIteration, AssertionError, ValueError) as e: LAST = repr(e)[:200]; return None
    return until(one, s)
def why(when):  # the page is silent: everything that can tell the reason, read only; one part that fails does not stop the next
    say("WHY IS THE PAGE SILENT |", when, "| last try:", LAST)
    def part(name, f):
        try: say("  ", name + ":", f())
        except Exception as e: say("  ", name + ": no answer,", repr(e)[:200])
    get = lambda p: urllib.request.urlopen("http://127.0.0.1:%d%s" % (PORT, p), timeout=5).read().decode("utf-8", "replace")[:1500].replace("\n", " ")
    part("port %d open" % PORT, lambda: socket.create_connection(("127.0.0.1", PORT), 5).close() or "YES"); part("/json/version", lambda: get("/json/version")); part("/json/list", lambda: get("/json/list"))
    part("what the page holds", lambda: Page().js("JSON.stringify([document.title,document.readyState,location.href,document.body.innerText.slice(0,400)])"))
    if not WIN: return
    ps = lambda x: subprocess.run(["powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8;" + x], capture_output=True, timeout=90, stdin=subprocess.DEVNULL).stdout.decode("utf-8", "replace").strip()
    def processes():
        for l in ps("Get-CimInstance Win32_Process | Where-Object { $_.Name -in 'cys-app.exe','msedgewebview2.exe','cysd.exe' } | ForEach-Object { '{0} parent {1} {2} | {3}' -f $_.ProcessId,$_.ParentProcessId,$_.Name,$_.CommandLine }").splitlines():
            k = re.search(r"--type=(\S+)", l); d = re.search(r'--user-data-dir="?([^"]+?)"?(?: --|$)', l); say("      ", l[:230], "| kind", k.group(1) if k else "main", "| the port stands in its line:", "--remote-debugging-port" in l, "| data folder", d and d.group(1))
        return "all named"
    part("processes", processes); part("who listens on the port", lambda: ps("Get-NetTCPConnection -State Listen -LocalPort %d -ErrorAction SilentlyContinue | ForEach-Object { '{0} number {1}' -f $_.LocalAddress,$_.OwningProcess }" % PORT) or "NOBODY")
    part("the window", lambda: ps("Get-Process cys-app -ErrorAction SilentlyContinue | ForEach-Object { '{0} answers {1} handle {2} title {3}' -f $_.Id,$_.Responding,$_.MainWindowHandle,$_.MainWindowTitle }") or "NO cys-app")
    part("Edge policies of the machine", lambda: ps("reg query HKLM\\Software\\Policies\\Microsoft\\Edge /s").replace("\r\n", " / ")); part("WebView2", lambda: ps("(Get-ItemProperty 'HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}').pv"))
    def data():
        d = os.path.join(os.environ["LOCALAPPDATA"], "com.cysjavis.terminal", "EBWebView"); f = os.path.join(d, "DevToolsActivePort"); return "%s | %s | DevToolsActivePort %s" % (d, sorted(os.listdir(d))[:25] if os.path.isdir(d) else "NOT THERE", open(f).read().split() if os.path.exists(f) else "not there")
    part("data folder of the page", data); part("errors in the event log", lambda: ps("Get-WinEvent -FilterHashtable @{LogName='Application';Level=1,2;StartTime=(Get-Date).AddMinutes(-20)} -MaxEvents 6 -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1} {2}' -f $_.TimeCreated,$_.ProviderName,($_.Message -split [Environment]::NewLine)[0] }").replace("\r\n", " / ") or "none")
    shot = os.path.join(OUTDIR, "proof-%s-screen-%d.png" % (case, int(time.time() - T0))); part("picture of the screen", lambda: ps("Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); $i.Save('%s'); '{0}x{1}' -f $b.Width,$b.Height" % shot) or "none")
def app(why):
    P = subprocess.Popen([os.path.join(APP, "cys-app.exe")], env=AE, cwd=HOME, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); say(why, "| app started, number", P.pid); return P
def service():  # (version, number) of the service that answers now
    c, o = cys("identify", t=30)
    v, d = re.search(r'"version": *"([^"]+)"', o), re.search(r'"daemon_pid": *(\d+)', o); return (v and v.group(1), d and int(d.group(1)))
def seat(who="worker"): m = re.search(r"(surface:\d+)\s+role=%s\s+pid=\d+\s+exited=false" % who, cys("list", t=30)[1]); return m and m.group(1)  # the app may open other seats of its own: only our two count
IDS = {}  # seat -> (its old conversation, the newer one)
def opened(m, who):  # what the restart itself did with the seat; asked before the script gives any restore of its own where the app does it. None = no program was started in it
    s0, w = has("START", m), seat(who); own = [l for l in s0 if l[2] == w]; say("the window of", who, "now:", w, "| started there by itself:", [l[4] for l in own]); a = own[-1][4] if own else ""
    if not own: return None
    done = lambda: [l for l in log()[m:] if l[1] == own[-1][1] and l[3] in ("READY", "REFUSED")]; end = until(done, 120) or []; say("   and then:", [l[3:] for l in end])  # asking for a conversation is not opening it
    if not end or end[-1][3] == "REFUSED": return "REFUSED:" + end[-1][4] if end else "STARTED-BUT-NOT-READY"
    return "OPENED-THE-NEWER" if IDS[who][1] in a and end[-1][4] == IDS[who][1] else "OPENED-THE-OLD" if IDS[who][0] in a and end[-1][4] == IDS[who][0] else "OPENED-ANOTHER"
def files(ids): return {i: open(p, "rb").read() for i in ids for p in [next((os.path.join(d, i + ".jsonl") for d, _, fs in os.walk(os.path.join(HOME, ".cys")) if i + ".jsonl" in fs), None)] if p}
def brief(d): return {i: (hashlib.sha256(b).hexdigest()[:16], len(b)) for i, b in d.items()}
def state(when): say(when, "| cys", cys("--version")[1], "| service (version, number)", service(), "| hook file", {hashlib.sha256(RELEASED).hexdigest(): "released", hashlib.sha256(NEWHOOK).hexdigest(): "mended"}.get(hashlib.sha256(open(HOOK, "rb").read()).hexdigest(), "ANOTHER")); c, o = cys("list", t=30); say("    list:", o[:500].replace("\n", " / "))
CROSSED, RAW = [], {}  # every sight of a start record that names the other seat's conversation; seat -> its raw start record at the last look
def pinned(when):  # what the record says about the seat: a hold counts only while the pin is the one that was listed (governance.rs b2_migrate_listed_in). Gives back seat -> whose conversation the start record names
    told = {}; RAW.clear()
    roots = [os.path.join(os.environ["LOCALAPPDATA"], "cys")] if WIN else [ST]; at = [os.path.join(r, "topology.json") for r in roots if os.path.exists(os.path.join(r, "topology.json"))]
    for e in (json.load(open(at[0], encoding="utf-8"))["entries"] if at else []):
        if e.get("role") in ("worker", "worker-2"):
            w, raw = e["role"], e.get("launch_witness"); i = (raw or {}).get("session_id"); word = "NONE" if not i else next(("OWN" if o == w else "OTHERS" for o in IDS if i in IDS[o]), "NEITHER"); told[w] = "%s(%s)" % (word, i); RAW[w] = raw
            say("record of", w, when, "| pin", e.get("session_id"), "| start record", i, "| held", e.get("unknown_kept"), "| listed", bool(e.get("update_listed")), "| record=" + word, "| raw:", json.dumps(raw, ensure_ascii=False)); word == "OTHERS" and CROSSED.append("%s %s" % (w, when))
    return told
def met(n):  # the closest two seats came since line n of the log: did one write its input while the hook of the other ran, and before that hook had read? Times of the log, in ms
    rows = [(int(r[0]), *r[1:]) for r in log()[n:]]; found = {"NO"}
    for t, who, _, _, _ in [r for r in rows if r[3] == "BEGIN" and r[4].startswith("hook")]:
        end, read = (min([r[0] for r in rows if r[1] == who and r[3] == k and r[0] >= t and r[4].startswith("hook")] or [None]) for k in ("RAN", "READ"))
        for r in rows:
            if r[1] != who and r[3] == "BEGIN" and t < r[0] < (end or 1e15): found.add("READ-NOT-SEEN" if read is None else "BEFORE-ITS-READ" if r[0] < read else "AFTER-ITS-READ")
    return next(k for k in ("BEFORE-ITS-READ", "READ-NOT-SEEN", "AFTER-ITS-READ", "NO") if k in found)
def lines(o): return [l for l in o.splitlines() if "hold" in l or "bring back" in l]
def grown(old, new, who):
    i = IDS[who][1]; return "GONE" if i not in new else "THERE,unchanged" if new[i] == old.get(i) else "THERE,whole,grown" if i in old and new[i].startswith(old[i]) else "THERE,BUT-NOT-THE-SAME"
def again(tag):  # one restart, the way the app does it; returns the lines cys gives about held seats
    global D
    was = files(sum(IDS.values(), ())); m = len(log())
    if window:
        q0 = W.js(Page.QUESTION); say("a question is open by itself:", q0) if q0 else None; old = service(); pinned("before the button"); say(tag, "| button pressed:", W.js("(()=>{const b=document.getElementById('btn-restart-daemon');const t=b.innerText;b.click();return t})()", press=True)); asked, quiet, t = [], 0, time.time()
        while time.time() - t < 300 and quiet < 45:
            a = W.js(Page.QUESTION)
            if a:
                h, text, yes, no = json.loads(a); asked.append(h); say("QUESTION %d:" % len(asked), h, "|", text.replace("\n", " / "), "| buttons:", yes, "/", no); W.picture("%s-question-%d" % (tag, len(asked))); quiet = 0
                if len(asked) > 6: missed(tag + ":questions", "more than six"); break
                W.js("document.querySelectorAll('.modal-overlay .modal-yes')[document.querySelectorAll('.modal-overlay .modal-yes').length-1].click()", press=True)
            elif service()[1] not in (None, old[1]): quiet += 3
            time.sleep(3)
        FOUND.append("%s:questions=%d,old-conversation-asked-%s" % (tag, len(asked), "YES" if any("이전 대화" in h for h in asked) else "NO")); say("NOTES ON THE SCREEN:", W.notes()); W.picture(tag)
        if service()[1] in (None, old[1]): missed(tag, "no new service: before %s, now %s" % (old, service()))
        time.sleep(15); got = {w: opened(m, w) for w in IDS}; m2 = len(log()); c, o = cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); say("what cys says when asked again, restore rc", c, "|", o[:1800].replace("\n", " / "))
        time.sleep(10); more = has("START", m2); say("started by the script's own restore:", [(l[2], l[4][-60:]) for l in more]); FOUND.append("%s:script-restore-started=%s" % (tag, len(more) or "NOTHING"))
    else:
        c, o = cys("restore-check", "--json", "--record"); say(tag, "| restore-check --json --record rc", c, "|", o[:900]); FOUND.append("%s:old-conversation-asked-%s" % (tag, "YES" if '"file"' in o else "NO")); say("drain rc", cys("drain", t=90)[0]); pinned("before the end of the old service"); D.kill(); D.wait(60); say("service", D.pid, "ended hard by its number, as the app does on Windows (taskkill /F):", D.returncode); time.sleep(3); pinned("after it")
        if WIN: D = subprocess.Popen([CYSD], env=AE, cwd=HOME, stdin=subprocess.DEVNULL, stdout=open(os.path.join(GOT, "cysd.log"), "ab"), stderr=subprocess.STDOUT, creationflags=0x08000000); until(lambda: cys("list", t=30)[0] == 0, 90) or lost("the new service does not answer"); say("init-pack rc", cys("init-pack", "--no-install-hook", t=180)[0])
        else: D = start()
        time.sleep(6); c, o = cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); say("restore rc", c, "|", o[:1800].replace("\n", " / ")); time.sleep(15); got = {w: opened(m, w) for w in IDS}
    held = lines(o); now = files(sum(IDS.values(), ())); state("AFTER " + tag); told = pinned("after " + tag); say("the files of the conversations now", brief(now))
    for w in IDS: FOUND.append("%s:%s=%s,newer-file-%s" % (tag, w, got[w] or ("HELD" if any(w + ": hold" in l for l in held) else "NOT-STARTED"), grown(was, now, w)))
    for w in IDS: FOUND.append("%s:%s:record=%s" % (tag, w, told[w])) if w in told else missed("%s:%s:record" % (tag, w), "topology.json has no entry of this seat")
    FOUND.append("%s:a-seat-wrote-its-input-during-another-hook=%s" % (tag, met(m))); check(); return held
def shown(tag):  # what is there to see of a held seat: in the window the cards and the alarm list of the Control Center, else the cards the service keeps
    if window:
        W.js("(()=>{if(document.getElementById('cc-panel').hidden)document.getElementById('btn-cc').click()})()", press=True); text = ""
        for tab, box in (("alarms", "cc-alarm-list"), ("feed", "cc-feed-items")):
            W.js("document.querySelector('#cc-tabs [data-view=%s]').click()" % tab, press=True); time.sleep(6); W.js("[...document.querySelectorAll('#cc-feed-items .feed-item')].find(e=>e.innerText.includes('Seat held'))?.scrollIntoView()", press=True); text = str(W.js("document.getElementById('%s').innerText" % box)); say(tag, "| Control Center,", tab + ":", text[:3500].replace("\n", " / ")); W.picture("%s-%s" % (tag, tab))
        W.js("document.getElementById('btn-cc-close').click()", press=True)
    else:
        c, o = cys("feed", "list"); say(tag, "| feed list rc", c, "|", o[:1500].replace("\n", " / ")); p = os.path.join(os.environ["LOCALAPPDATA"], "cys", "feed.jsonl") if WIN else ST + "/feed.jsonl"
        text = o + "\n" + "\n".join(d.get("title", "") + "\n" + d.get("body", "") for d in map(json.loads, open(p, encoding="utf-8")) if d.get("status") == "pending") if os.path.exists(p) else o
    for w in IDS: FOUND.append("%s:card-of-%s=%s" % (tag, w, "NAMES-THE-NEWER-AND-THE-COMMAND" if "--session " + IDS[w][1] in text else "TITLE-ONLY" if re.search("Seat held: %s(?![-\\w])" % w, text) else "NONE"))
def control(way):  # the OLD way on purpose: one input file for all, and the second seat writes it after the first hook has begun and before that hook reads. No byte of the service or of the hook is changed: the wait stands in front of the hook, in the shell the stand-in starts it with
    pinned("right before the control"); before = RAW.get("worker"); n, G = len(log()), GOT.replace("\\", "/"); say("CONTROL: from here on all stand-ins write into got/in.json"); open(os.path.join(GOT, "shared"), "w").close(); c = os.path.join(GOT, "cmd-hook"); hook = open(c, encoding="utf-8").read()
    open(c, "w", encoding="utf-8", newline="\n").write('for i in %s; do if test -e "%s/go"; then break; fi; sleep 1; done; date +%%s%%3N > "%s/passed-$CYS_SURFACE_ID"; exec %s' % (" ".join(map(str, range(90))), G, G, hook)); P = []
    # CYS_BOOT_LOCK_HELD: cys' own word for "the start lock is held above me": without it the second start waits 10 s for the first one and then goes on all the same (cys.rs launch_lock_within)
    def go(who): P.append(subprocess.Popen(["powershell", "-NoProfile", "-Command", way[who]] if WIN else ["/bin/sh", "-c", way[who]], env=dict(E, CYS_BOOT_LOCK_HELD="1"), cwd=WD, stdin=subprocess.DEVNULL, stdout=open(os.path.join(GOT, "start-" + who), "wb"), stderr=subprocess.STDOUT)); say("kept command for", who, "given, number", P[-1].pid); return until(lambda: next((r for r in has("BEGIN", n) if r[4].startswith("hook") and IDS[who][1] in r[4]), None), 80)
    a = go("worker"); b = a and go("worker-2"); open(os.path.join(GOT, "go"), "w").close()  # the first hook goes on only now
    for who, p in zip(IDS, P):
        try: say("command for", who, "rc", p.wait(200))
        except subprocess.TimeoutExpired: p.terminate(); say("command for", who, "did not end in 200 s: my child", p.pid, "ended by its number")
        say("   ", open(os.path.join(GOT, "start-" + who), encoding="utf-8", errors="replace").read()[-700:].replace("\n", " / "))
    if not a or not b: return missed("control", "a seat's hook did not begin: first %s, second %s" % (a, b))
    until(lambda: {a[1], b[1]} <= {r[1] for r in has("READY", n)}, 120); told, seen, early = {}, [], len(CROSSED)
    for s in (0, 5, 10, 15): time.sleep(s); told = pinned("%d s more after both starts of the control" % s); seen.append(RAW.get("worker"))  # looked at four times: a crossing that is put right again counts too
    rows = log()[n:]
    for s, k, p in events(): say("    EVENT seq", s, k, json.dumps(p, ensure_ascii=False))
    f = os.path.join(GOT, "passed-" + a[2].split(":")[1]); passed = int(open(f).read()) if os.path.exists(f) else None; read = next((r for r in rows if r[1] == a[1] and r[3] == "READ"), None); start = next(int(r[0]) for r in rows if r[1] == b[1] and r[3] == "START")
    t0, wrote = int(a[0]), int(b[0]); say("THE CONTROL, ms since the first hook began: second seat started", start - t0, "| it wrote the one input file", wrote - t0, "| the first hook's wait ended", passed and passed - t0, "| the first hook read", read and int(read[0]) - t0, "| what it read:", read and read[4])
    if not passed or not t0 < start <= wrote < passed: return missed("control", "the two starts did not overlap as they should, so this says nothing about crossing")
    FOUND.append("control:second-seat-wrote-inside-the-first-hook's-wait=YES,%d<%d<%d ms" % (0, wrote - t0, passed - t0)); what = "NOT-SEEN" if not read else "THE-OTHERS" if IDS["worker-2"][1] in read[4] else "ITS-OWN" if IDS["worker"][1] in read[4] else read[4]; FOUND.append("control:first-hook-read=" + what)
    if set(IDS) - set(told) or told["worker"].startswith("NONE"): return missed("control", "there is no start record of the first seat, or no entry of a seat, in topology.json: %s" % told)
    if what not in ("THE-OTHERS", "NOT-SEEN"): return missed("control", "the first hook did not read what the second seat wrote")
    if all(x == before for x in seen): return missed("control", "the service did not take the first hook's call: the start record of the first seat is the one from before the control, %s" % before)  # it writes the record only for a call it accepts, and says nothing when it does not (handlers.rs 12243)
    FOUND.extend("control:%s:record=%s" % (w, told[w]) for w in IDS); FOUND.append("control=" + ("CROSSED" if any(c.startswith("worker ") for c in CROSSED[early:]) else "OVERLAPPED,DID-NOT-CROSS"))
def told_now(rounds):  # the notices on the screen for a while: every text once, the most of ours that stood there at one time, and what the app keeps for the window
    global HEARD
    seen, most, HEARD = [], 0, True
    for _ in range(rounds): x = W.notes(); good = isinstance(x, str) and x.startswith("["); HEARD = HEARD and good; now = json.loads(x) if good else []; most = max(most, sum(SENT in x for x in now)); seen += [x for x in now if x not in seen]; time.sleep(3)
    keeps = str(W.invoke("onboard_notices")); HEARD = HEARD and keeps.startswith("OK ["); say("the window answered every time it was asked for its notices:", HEARD); say("NOTES ON THE SCREEN:", seen, "| most of ours at one time", most); say("notices the app keeps:", keeps); return [x for x in seen if SENT in x], most, keeps
def second_start():  # the app closes by its own exit, then it is started again: my child, by its number
    global A, W; before, known = service(), set(ever_seen())
    try: say("THE APP IS CLOSED by its own exit:", W.ask("Runtime.evaluate", expression="window.__TAURI_INTERNALS__.invoke('plugin:process|exit',{code:0}).catch(e=>String(e))", awaitPromise=True, returnByValue=True))
    except Exception as e: say("THE APP IS CLOSED by its own exit, the line to it broke:", repr(e)[:120])
    def gone():
        try: socket.create_connection(("127.0.0.1", PORT), 3).close(); return False
        except OSError: return True
    if not until(gone, 60): return missed("second-start", "the app did not close")
    time.sleep(5); A = app("second start of the app under test"); W = page(120)
    if not W: why("second start, 120 s"); return missed("second-start", "its window cannot be read")
    say("app_version", W.invoke("app_version")); told, most, keeps = told_now(15); W.picture("3-second-start"); look("the Control Center at the second start", True); again_said = bool(told or most or SENT in keeps); OWN and row("the second start of the app", app=app_says(), said_again=again_said, heard=HEARD); FOUND.append("second-start=" + ("SAID-AGAIN" if again_said else "NOTHING-SAID"))
    if OWN: there = until(seat, 60); after = service(); word = lambda s: "%s, number %s" % s if s[1] else None; say("the window of worker after the second start:", there, "| service before the close", before, "| now", after); row("the seat at the second start of the app", seat=bool(there), answers_in=answers_in(there, known, IDS["worker"][1]), service_before=word(before), service_after=word(after)); conversations("after the second start of the app")
    if not HEARD: missed("second-start", "the window did not answer every time it was asked for its notices")
    if again_said: WRONG.append("the notice came again at the second start")
def result():
    FOUND.append("a-record-named-the-other-seat=" + (" and ".join(CROSSED) or "NEVER")); records = [f for f in FOUND if ":record=" in f]
    if window: FOUND.append("verdict=" + ("STOP,a-run-with-own-files-crossed" if CROSSED else "NOT-MEASURED" if MISSED or not records else "CLEAN" if all(":record=OWN(" in f for f in records) else "NOT-CLEAN,a-record-is-not-OWN"))
    say("RESULT", case, "|", " | ".join(FOUND)); print("::notice title=%s::%s" % (case, " | ".join(FOUND)))
    if WRONG: say("P3 WRONG:", "; ".join(WRONG)); print("::error title=%s P3 WRONG::%s" % (case, "; ".join(WRONG)))
    if MISSED: print("::error title=%s NOT MEASURED::%s" % (case, ", ".join(MISSED)))
    if MISSED or WRONG: raise SystemExit(1)
def seatlog():  # the seats' whole log, at the end of every job, green or red
    p = os.path.join(GOT, "log"); t = open(p, encoding="utf-8", errors="replace").read() if os.path.exists(p) else "NOT THERE\n"; print("::group::the seats' log: ms | number | seat | what"); print(t); print("::endgroup::"); open(os.path.join(OUTDIR, "proof-%s-seats.txt" % case), "w", encoding="utf-8").write(t)
D = A = None
try:
    say("CASE", case, time.strftime("%m-%d %H:%M:%S"), sys.platform)
    if window and not WIN and holder(): say("NOT MEASURED: the port", PORT, "is held by another program, number", holder(), "| nothing started, nothing pressed, nothing ended"); raise SystemExit(1)
    if OWN and WIN: row("the setup that was installed first", sha256=os.environ.get("LOOK_SETUP_SHA256")); row("the setup of the update", sha256=summed(SETUP))
    c, o = cys("init-pack", t=180) if WIN else (0, "by the service"); say("init-pack rc", c)
    if REG:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0, winreg.KEY_ALL_ACCESS) as k:  # the setup starts the new app with the user's own variables, not with ours
            try: old = winreg.QueryValueEx(k, "Path")[0]
            except OSError: old = ""
            winreg.SetValueEx(k, "Path", 0, winreg.REG_EXPAND_SZ, BIN + ";" + old)
        for name in ("cys-app.exe", "*"): winreg.SetValueEx(winreg.CreateKeyEx(winreg.HKEY_LOCAL_MACHINE, r"Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments", 0, winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY), name, 0, winreg.REG_SZ, "--remote-debugging-port=%d" % PORT)  # the test port, for the app of the setup too: with a host that runs as administrator WebView2 ignores the variable WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS (run 5) and takes only this
    say("REGISTRY:", "test port and Path written" if REG else "NOTHING WRITTEN", "| GITHUB_ACTIONS =", os.environ.get("GITHUB_ACTIONS"), "| WEBVIEW2 variables here:", [k for k in os.environ if k.startswith("WEBVIEW2_")])
    if WIN and window:
        say("level of this user:", [" ".join(l.split()) for l in subprocess.run(["whoami", "/groups"], capture_output=True).stdout.decode("utf-8", "replace").splitlines() if "S-1-16-" in l], "(S-1-16-12288 = runs as administrator)")
        A = app("0.15.10"); W = page(120)
        if not W: why("0.15.10, 120 s"); W = page(60) or lost("the window of the 0.15.10 app cannot be read")
        if not until(lambda: cys("list", t=30)[0] == 0, 90): lost("the app brought no service up")
        say("app_version", W.invoke("app_version")); W.picture("1-app-0.15.10"); look("the same look into the window of 0.15.10", False)
    else:
        if not WIN: D = start()
        else: D = subprocess.Popen([CYSD], env=AE, cwd=HOME, stdin=subprocess.DEVNULL, stdout=open(os.path.join(GOT, "cysd.log"), "ab"), stderr=subprocess.STDOUT, creationflags=0x08000000); until(lambda: cys("list", t=30)[0] == 0, 90) or lost("the service does not answer")
    if window and not WIN:  # rehearsal: a page of ours stands in for the window; its button really restarts the test service, hard, as the app does on Windows
        A = subprocess.Popen([shutil.which("bun") or os.path.expanduser("~/.bun/bin/bun"), os.path.join(here, "..", "kit", "standin-port.mjs")], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); W = page(20) or lost("no stand-in page of our own: " + LAST); say("REHEARSAL: stand-in page, number", A.pid); why("REHEARSAL, the page is there")
        def act():
            global D
            w = page(20)
            for k in ("1", "2", "3"):
                while w.js("document.title") != "answered " + k: time.sleep(1)
                cys("restore-check", "--json", "--record"); cys("drain", t=90); D.kill(); D.wait(60); D = start(); cys("restore", "--include-master", CYS_RESTORE_AUTO="1"); w.js("window.__cards=%s" % json.dumps([d["title"] + "\n" + d["body"] for d in map(json.loads, open(ST + "/feed.jsonl", encoding="utf-8"))]))
        threading.Thread(target=act, daemon=True).start()
    if not until(lambda: os.path.exists(HOOK), 60): lost("no pack with the hook")
    RELEASED = open(HOOK, "rb").read(); TRIAL = NEWHOOK; assert hashlib.sha256(RELEASED).hexdigest().startswith("efc7051f"), "not the hook of 0.15.10"
    q = lambda f: ('bash "%s"' % f.replace("\\", "/")) if WIN else "sh '%s'" % f
    for k, v in (("hook", q(HOOK)), ("status", q(os.path.join(PACK, "hooks", "cys-statusline.sh"))), ("probe", "exit 0")): open(os.path.join(GOT, "cmd-" + k), "w", encoding="utf-8", newline="\n").write(v)
    c, o = cys("launch-agent", "--role", "worker", "--agent", "claude", "--cwd", WD, t=300); say("launch-agent rc", c); r = until(lambda: [l for l in has("READY") if l[2] == seat()], 180)
    if not r: say(o[-600:]); lost("the stand-in was not started")
    sid, first = r[0][2], r[0][4]; time.sleep(14)
    if OWN:
        WIN and row("what is measured before the update", app=app_says(), service=service()[0], hook=summed(HOOK))
        one = clear_row(sid, 1); last = clear_row(sid, 2) or lost("no second conversation before the update")
    else: clear(sid, "wrong-1"); last = clear(sid, "wrong-2")
    IDS["worker"] = (first, last)
    if not OWN: WD2 = os.path.join(HOME, "live2"); os.makedirs(WD2, exist_ok=True); n = len(log()); c, o = cys("launch-agent", "--role", "worker-2", "--agent", "claude", "--cwd", WD2, t=300); r = until(lambda: [l for l in has("READY", n) if l[2] == seat("worker-2")], 180); say("worker-2: launch-agent rc", c)
    if OWN: pass
    elif r: time.sleep(14); new = clear(r[0][2], "worker-2-wrong"); IDS.update({"worker-2": (r[0][4], new)} if new else {})
    else: missed("worker-2", "the second seat did not come up: " + o[-300:])
    if not OWN and (not FOUND or any("=MOVED" in f for f in FOUND)): lost("the seat is not wrong: the pin moved with the released hook")
    say("conversations (seat: the old one, the newer one):", IDS, "| their files", brief(files(sum(IDS.values(), ())))); state("BEFORE THE UPDATE"); check()
    if OWN: say("the app's own button 'update' is not pressed and its updater is not called; the setup is started by this script, out of the file whose sum was compared, as the updater starts it")
    elif window:
        a = W.invoke("install_update", force=False); say("ASKED BY THE 0.15.10 APP, 1:", a); a = W.invoke("install_update", force=True, listedOk=False); say("ASKED BY THE 0.15.10 APP, 2:", a); FOUND.append("asked-before-the-update=" + ("YES" if "listed_seats:" in str(a) else "NO"))
        n0 = len(log()); time.sleep(4); say("answered no: anything started or ended?", [l[3] for l in log()[n0:]]); say("answered yes:", W.invoke("install_update", force=True, listedOk=True))
    else: c, o = cys("restore-check", "--json", "--record"); say("restore-check --json --record rc", c, "|", o[:900]); FOUND.append("listed-before-the-update=" + ("YES" if last in o else "NO"))
    n = len(log())
    if OWN: BASE.update(files(ever_seen())); say("the conversations right before the setup:", brief(BASE)); ({first, last} <= set(BASE) and all(BASE.get(i) for i in ever_seen())) or lost("a conversation of the seat has no file before the update")
    if WIN:
        OWN and row("the setup of the update is being started", begins=True); S = subprocess.Popen([SETUP, "/P"] + (["/R"] if window else []) + ["/UPDATE", "/ARGS"], env=AE, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); say("the setup of the update is running, number", S.pid)
        if window: time.sleep(1); A.terminate()  # the app ends itself right after it has started the setup
        code = S.wait(420); say("setup rc", code)
        if window:
            W = page(120); OWN and row("the setup came to its end and brought the app up", setup_code=code, app_came_by_itself=bool(W))
            FOUND.append("app-restarted-by-script=" + ("NO" if W else "YES")); W or why("after the setup, 120 s")
            if not W:  # the setup starts the app with the user's variables; without the port in them the script starts the installed app once more
                say("no window with a test port: the app is started again by the script"); subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Process cys-app -ErrorAction SilentlyContinue | Where-Object Path -like '%s*' | Stop-Process -Force" % APP]); time.sleep(3); A = app("the version under test"); W = page(120)
            if not W: why("the version under test, 120 s"); W = page(60)
            row("the window of the new version", answers=bool(W)); W or lost("the window of the app under test cannot be read")
            say("app_version", W.invoke("app_version")); told, most, keeps = told_now(15); W.picture("2-app-after-the-update"); look("the Control Center after the update", True)
            side = HOOK + ".user"; aside = os.path.exists(side) and open(side, "rb").read(); say("hook now", hashlib.sha256(open(HOOK, "rb").read()).hexdigest(), "| copy beside it:", side if aside else "NONE", "| it is the user's own:", aside == USERS)
            facts = {"the hook under test is in use": open(HOOK, "rb").read() == NEWHOOK}
            facts.update({"nothing said": not told and not most and SENT not in keeps, "no copy made": not aside})
            if OWN: row("what is measured after the update", app=app_says(), hook=summed(HOOK)); row("an unchanged file after the update", heard=HEARD, **facts)
            WRONG += [k for k, v in facts.items() if not v]; say("P3, an untouched hook:", facts); FOUND.append("untouched-hook=%s" % ("RIGHT,in-use,nothing-said" if all(facts.values()) else "WRONG:" + ",".join(k for k, v in facts.items() if not v)))
    else: put_trial(); say("REHEARSAL: no second setup, only the hook")
    state("AFTER THE SETUP, BEFORE THE RESTART"); say("in the seat since the setup:", [l[3:] for l in log()[n:] if l[3] in ("START", "READY", "CLEARED")])
    OWN and conversations("after the update")
    held = again("first-restart"); say("THE LINES THE USER GETS:", held); OWN and restart_row(1, "first-restart"); shown("first-restart"); k = "on that conversation: "
    way = {w: next((l.split(k, 1)[1].strip() for l in held if k in l and w + ": hold" in l), None) for w in IDS}  # the whole command cys names for each seat, kept as a user keeps it
    def shell(c): p = subprocess.run(["powershell", "-NoProfile", "-Command", c] if WIN else ["/bin/sh", "-c", c], env=E, cwd=WD, capture_output=True, timeout=300, stdin=subprocess.DEVNULL); say("command, rc", p.returncode, "|", (p.stdout + p.stderr).decode("utf-8", "replace")[-300:].replace("\n", " / "))
    def came(who, n): return until(lambda: [l for l in has("READY", n) if l[2] == seat(who)], 150)
    def kept(who, window_of_cys):  # the kept command, then NO /clear: the pin at once, after 60 s, after one turn; the next restart shows whether the seat stays on the newer one
        if not way.get(who): return missed("command-for-" + who, "no line names it")
        n = len(log())
        if window_of_cys:  # typed into another window of cys, by its own shell, as a user does
            o = cys("new-surface", "--cwd", WD)[1]; s = re.search(r"surface:\d+", o); say("a new window of cys:", o[:160].strip()); time.sleep(8); say("typed there, rc", typed(s.group(0), way[who]) if s else None)
        else: shell(way[who])
        r = came(who, n); window_of_cys and s and say("what that window shows:", cys("read-screen", "--surface", s.group(0), t=30)[1][-900:].replace("\n", " / "))
        if not r: return missed("opened-by-the-command:" + who, "no seat came up")
        FOUND.append("opened-by-the-command:%s=%s" % (who, "THE-NEWER" if r[-1][4] == IDS[who][1] else "THE-OLD" if r[-1][4] == IDS[who][0] else r[-1][4])); pinned("at once after the command for " + who); say("restore-check", cys("restore-check")[1][:300])
        time.sleep(60); m = len(log()); typed(r[-1][2], "one more question"); until(lambda: has("TYPED", m), 30); time.sleep(5); pinned("60 s and one turn after the command for " + who); check()
    if flow == "update-control":
        if set(way) != {"worker", "worker-2"} or not all(way.values()): lost("no kept command for both seats: %s" % way)
        control(way); result(); raise SystemExit(0)
    if OWN:  # his pin was right before the update: nothing to put right by hand; one /clear with the hook under test, one more restart
        s = seat() or lost("the seat of the worker is not there after the update"); time.sleep(14); new = clear_row(s, 3) or lost("no conversation after the update"); IDS["worker"] = (first, new); check(); say("THE LINES THE USER GETS:", again("second-restart")); restart_row(2, "second-restart"); conversations("after restart 2")
        if window and WIN: second_start()
        result(); raise SystemExit(0)
    kept("worker", False); say("SECOND RESTART: worker has had the command and one turn, no /clear; worker-2 never got the command"); say("THE LINES THE USER GETS:", again("second-restart")); shown("second-restart")
    if "worker-2" in IDS:
        n = len(log())
        if seat("worker-2") is None and way.get("worker-2"): say("worker-2 stayed held: its old conversation is opened by hand, so that there is a window to close"); shell(way["worker-2"].replace(IDS["worker-2"][1], IDS["worker-2"][0])); came("worker-2", n)
        s2 = seat("worker-2"); n = len(log()); say("the window of worker-2 with the old conversation:", s2, "| /exit typed, rc", typed(s2, "/exit") if s2 else None); until(lambda: has("EXIT", n), 30); time.sleep(5); say("exit typed into its shell, rc", typed(s2, "exit") if s2 else None)
        FOUND.append("window-of-worker-2-closed=" + ("YES" if s2 and until(lambda: seat("worker-2") is None, 40) else "NO")); kept("worker-2", True)
        say("THIRD RESTART: worker-2 has had its window closed, the command in another window of cys, 60 s, one turn"); say("THE LINES THE USER GETS:", again("third-restart"))
        if seat("worker-2"):
            if not WIN and open(HOOK, "rb").read() != TRIAL: put_trial()
            IDS["worker-2"] += (clear(seat("worker-2"), "worker-2-clear-at-the-end"),); check(); pinned("after one more /clear in worker-2")
    if WIN and window: second_start()
    result()
except Exception:
    import traceback; say("NOT MEASURED: the script stopped"); say(traceback.format_exc()[-1500:]); dump(); print("::error title=%s NOT MEASURED::the script stopped" % case); raise SystemExit(1)
finally:
    seatlog()
    if window and not WIN and A: A.terminate(); say("stand-in page", A.pid, "ended by its number:", A.wait(20))
    if D and D.poll() is None: D.terminate(); D.wait(120); say("service", D.pid, "ended by its number:", D.returncode)
