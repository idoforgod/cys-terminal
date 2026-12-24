#!/usr/bin/env python3
"""Observe glyph paint on exact approved, offline documents in disposable Chrome."""
from base64 import b64encode
from contextlib import contextmanager
from hashlib import sha256
import json
import os
from pathlib import Path
import re
from secrets import token_hex
import select
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

CHROME = Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
SANDBOX = Path("/usr/bin/sandbox-exec")
WIDTHS = (1024, 400)
HEIGHT = 768
TIMEOUT = 35
MODE = "offline-headless"
ORIGIN = "https://row34.invalid"
PIPE_LAUNCHER = (
    "import os,sys; os.dup2(0,3); os.dup2(1,4); "
    "f=os.open(os.devnull,os.O_RDWR); os.dup2(f,0); os.dup2(f,1); os.close(f); "
    "os.execv(sys.argv[1],sys.argv[1:])"
)
# Probe code runs in an isolated world. It never inserts a node in the checked document.
RANGES = r"""async anchor => {
    if (document.getAnimations().some(a => a.pending || a.playState === "running")) {
      throw Error("running animation would make paired paint unmeasured");
    }
    let node = document.documentElement;
    for (const index of anchor.path) node = node?.children[index];
    if (!node || !node.isConnected) throw Error("render anchor absent");
    node.scrollIntoView({block:"center",inline:"nearest",behavior:"instant"});
    await new Promise(done => requestAnimationFrame(done));
    const text = node.innerText;
    const refusal = reason => ({text, reason});
    const ranges = [], geometry = [];
    let warningCluster = false;
    const segmenter = new Intl.Segmenter(undefined, {granularity:"grapheme"});
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    // Text nodes are only a paint witness. Wording comes from innerText.
    for (let run = walker.nextNode(); run; run = walker.nextNode()) {
      if (!run.data.trim()) continue;
      const styles = [];
      for (let p = run.parentElement; p; p = p.parentElement) styles.push(getComputedStyle(p));
      if (styles.some(s => s.display === "none" || Number(s.opacity) === 0 ||
                          s.contentVisibility === "hidden") || styles[0].visibility !== "visible") {
        return refusal("computed hidden");
      }
      if (parseFloat(styles[0].fontSize) < 12) return refusal("font below 12 CSS pixels");
      if (styles.some(s => s.filter !== "none" || s.textTransform !== "none" ||
                          s.mixBlendMode !== "normal" || s.textShadow !== "none" ||
                          (s.textDecorationLine !== "none" && s.textDecorationColor !== s.color))) {
        throw Error("unsupported text compositing");
      }
      for (const glyph of segmenter.segment(run.textContent)) {
        if (/^\s+$/u.test(glyph.segment)) continue;
        const range = document.createRange();
        range.setStart(run, glyph.index);
        range.setEnd(run, glyph.index + glyph.segment.length);
        const rect = range.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0 || rect.left < 0 || rect.top < 0 ||
            rect.right > innerWidth || rect.bottom > innerHeight) return refusal("empty or clipped glyph geometry");
        const hit = document.elementFromPoint(rect.left + rect.width/2, rect.top + rect.height/2);
        if (!hit || (hit !== run.parentElement && !hit.contains(run.parentElement))) {
          return refusal("covered glyph geometry");
        }
        geometry.push(range);
        if (/[\p{L}\p{N}]/u.test(glyph.segment)) ranges.push(range);
        if (glyph.segment === "\u26a0\ufe0f") warningCluster = true;
      }
    }
    if (!ranges.length) return refusal("no measurable glyph");
    const currentBoxes = items => items.map(range => {
      const r = range.getBoundingClientRect();
      return [r.left,r.top,r.right,r.bottom];
    });
    const crop = rects => {
      const x = Math.floor(Math.min(...rects.map(r=>r[0])));
      const y = Math.floor(Math.min(...rects.map(r=>r[1])));
      const right = Math.ceil(Math.max(...rects.map(r=>r[2])));
      const bottom = Math.ceil(Math.max(...rects.map(r=>r[3])));
      return {x:x+scrollX,y:y+scrollY,width:right-x,height:bottom-y,scale:1};
    };
    const originalDocument = document;
    const originalFrame = window;
    globalThis.cysPaintRanges = ranges;
    globalThis.cysPaintState = () => {
      const rects = currentBoxes(ranges);
      const viewport = visualViewport;
      return {frame: [window === originalFrame, document === originalDocument, node.isConnected],
              document: [location.href, performance.timeOrigin],
              viewport: [innerWidth, innerHeight, devicePixelRatio, viewport.width, viewport.height,
                         viewport.scale, viewport.offsetLeft, viewport.offsetTop, viewport.pageLeft, viewport.pageTop],
              scroll: [scrollX, scrollY], boxes: rects, clip: crop(rects), glyphBoxes: currentBoxes(geometry), text: node.innerText,
              animations: document.getAnimations().map(a=>[a.playState,a.pending,a.currentTime])};
    };
    const state = globalThis.cysPaintState();
    if (state.animations.some(([playState,pending])=>pending || playState==="running")) {
      throw Error("running animation would make paired paint unmeasured");
    }
    const {x,y} = state.clip;
    return {text,state,warningCluster,boxes:state.boxes.map(r=>[r[0]-x+scrollX,r[1]-y+scrollY,r[2]-x+scrollX,r[3]-y+scrollY])};
}"""
PIXELS = r"""async ([normal, muted, boxes, width, height]) => {
    async function pixels(png) {
      const data = Uint8Array.from(atob(png), c=>c.charCodeAt(0));
      const bitmap = await createImageBitmap(new Blob([data],{type:"image/png"}));
      if (bitmap.width !== width || bitmap.height !== height) throw Error("screenshot geometry changed");
      const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
      ctx.drawImage(bitmap,0,0);
      return ctx.getImageData(0,0,bitmap.width,bitmap.height).data;
    }
    const a = await pixels(normal), b = await pixels(muted);
    let minimum = Infinity;
    for (const box of boxes) {
      let matching = 0;
      for (let y=Math.floor(box[1]); y<Math.ceil(box[3]); y++) {
        for (let x=Math.floor(box[0]); x<Math.ceil(box[2]); x++) {
          const i = (y*width+x)*4;
          const delta = Math.max(...[0,1,2].map(c=>Math.abs(a[i+c]-b[i+c])));
          if (delta >= 32) matching++;
        }
      }
      minimum = Math.min(minimum, matching);
    }
    return minimum;
}"""


def sandbox_policy(workdir):
    try:
        user_temp = subprocess.check_output(["/usr/bin/getconf", "DARWIN_USER_TEMP_DIR"], text=True, timeout=3)
    except subprocess.SubprocessError as exc:
        raise ValueError("cannot establish Chrome's private socket directory") from exc
    temp = os.path.realpath(user_temp.strip())
    paths = [f"(subpath {json.dumps(str(workdir))})"]
    for root in {temp, temp.removeprefix("/private")}:
        pattern = "^" + re.escape(root) + "/com[.]google[.]Chrome[.][A-Za-z0-9]+/SingletonSocket$"
        paths.append('(regex #"' + pattern + '")')
    chrome_profile = Path.home() / "Library/Application Support/Google/Chrome"
    return ("(version 1)(allow default)(deny network*)"
            f"(deny file-read* file-write* (subpath {json.dumps(str(chrome_profile))}))"
            f"(allow network-bind network-outbound network-inbound {' '.join(sorted(paths))})")


CANCELLATION_SIGNALS = {signal.SIGINT, signal.SIGTERM}


class Cancellation:
    def __init__(self, read_fd):
        self.read_fd = read_fd
        self.received = set()

    def defer(self, sig, _):
        self.received.add(sig)

    def check(self):
        if self.received:
            names = ", ".join(sorted(signal.Signals(sig).name for sig in self.received))
            raise ValueError(f"offline observer interrupted by {names}")

    def select(self, readers, writers, timeout):
        deadline = time.monotonic() + timeout
        while True:
            self.check()
            ready, writable, _ = select.select([self.read_fd, *readers], writers, [],
                                                max(0, deadline - time.monotonic()))
            self.check()
            if self.read_fd not in ready:
                return ready, writable
            ready.remove(self.read_fd)
            # A Python handler can still be pending on return from a system call.
            self.received.update(CANCELLATION_SIGNALS.intersection(os.read(self.read_fd, 4096)))
            self.check()
            if ready or writable or time.monotonic() >= deadline:
                return ready, writable


def kill_and_reap(proc):
    for pipe in (proc.stdin, proc.stdout):
        pipe.close()
    # Hold the leader unreaped until the group has been signalled. Reaping it
    # first would let its process-group identifier be reused.
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    deadline = time.monotonic() + 3
    try:
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("offline browser group still has live members")
            rows = subprocess.check_output(
                ["/bin/ps", "-axo", "pgid=,stat="], text=True, timeout=remaining)
            if not any(int(group) == proc.pid and "Z" not in state
                       for group, state in (row.split() for row in rows.splitlines())):
                break
            time.sleep(0.01)
    except subprocess.SubprocessError as exc:
        raise ValueError("could not account for the offline browser group") from exc
    finally:
        try:
            proc.wait(timeout=max(0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            raise TimeoutError("offline browser group leader could not be reaped") from None


@contextmanager
def process_group(argv, workdir, *, binary=False):
    env = dict(os.environ, TMPDIR=str(workdir))
    with TemporaryDirectory(prefix="logs-", dir=workdir) as logs:
        with (Path(logs) / "stderr").open("w+b") as stderr:
            read_fd, write_fd = os.pipe()
            prior_mask = signal.pthread_sigmask(signal.SIG_BLOCK, CANCELLATION_SIGNALS)
            prior_handlers = {sig: signal.getsignal(sig) for sig in CANCELLATION_SIGNALS}
            prior_wakeup = None
            cancel = Cancellation(read_fd)
            try:
                for fd in (read_fd, write_fd):
                    os.set_blocking(fd, False)
                prior_wakeup = signal.set_wakeup_fd(write_fd, warn_on_full_buffer=False)
                for sig in CANCELLATION_SIGNALS:
                    signal.signal(sig, cancel.defer)
                proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr,
                                        env=env, start_new_session=True, text=not binary)
                try:
                    signal.pthread_sigmask(signal.SIG_SETMASK, prior_mask)
                    cancel.check()
                    yield proc, stderr, cancel
                finally:
                    signal.pthread_sigmask(signal.SIG_BLOCK, CANCELLATION_SIGNALS)
                    kill_and_reap(proc)
            finally:
                if prior_wakeup is not None:
                    for sig in signal.sigpending() & (CANCELLATION_SIGNALS - prior_mask):
                        cancel.received.add(signal.sigwait({sig}))
                    for sig, handler in prior_handlers.items():
                        signal.signal(sig, handler)
                    signal.set_wakeup_fd(prior_wakeup)
                os.close(read_fd)
                os.close(write_fd)
                signal.pthread_sigmask(signal.SIG_SETMASK, prior_mask)
                cancel.check()


def _run(argv, workdir):
    """Wait on a local test control without reaping it before group cleanup."""
    deadline = time.monotonic() + TIMEOUT
    with process_group(argv, workdir, binary=True) as (proc, _, cancel):
        output = bytearray()
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not cancel.select([proc.stdout], [], remaining)[0]:
                raise TimeoutError("offline browser deadline exceeded")
            block = os.read(proc.stdout.fileno(), 65536)
            if not block:
                return output.decode()
            output.extend(block)


class Browser:
    def __init__(self, proc, cancel):
        self.proc = proc
        self.cancel = cancel
        self.deadline = time.monotonic() + TIMEOUT
        self.buffer = b""
        self.counter = 0
        self.replies = {}
        self.network = set()
        self.resources = {}
        self.served = set()
        self.rejected = []
        os.set_blocking(proc.stdin.fileno(), False)

    def remaining(self):
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("offline browser deadline exceeded")
        return remaining

    def send(self, method, params, session):
        self.counter += 1
        wire = {"id": self.counter, "method": method, "params": params}
        if session:
            wire["sessionId"] = session
        data = memoryview(json.dumps(wire).encode() + b"\0")
        while data:
            if not self.cancel.select([], [self.proc.stdin], self.remaining())[1]:
                raise TimeoutError("offline browser write deadline exceeded")
            try:
                data = data[os.write(self.proc.stdin.fileno(), data):]
            except BlockingIOError:
                continue
        return self.counter

    def read(self):
        while b"\0" not in self.buffer:
            if not self.cancel.select([self.proc.stdout], [], self.remaining())[0]:
                raise TimeoutError("offline browser read deadline exceeded")
            block = os.read(self.proc.stdout.fileno(), 65536)
            if not block or len(self.buffer) + len(block) > 12 * 1024 * 1024:
                raise ValueError("offline browser pipe closed or reply exceeded its limit")
            self.buffer += block
        raw, self.buffer = self.buffer.split(b"\0", 1)
        return json.loads(raw)

    def request(self, message):
        event = message["params"]
        url = event["request"]["url"]
        resource = self.resources.get(url)
        params = {"requestId": event["requestId"]}
        if resource is None or event["resourceType"] != resource[0] or event["request"]["method"] != "GET":
            if url == ORIGIN + "/favicon.ico" and event["resourceType"] == "Other":
                # The browser asks for its default icon; return no bytes and never forward it.
                method = "Fetch.fulfillRequest"
                params.update(responseCode=204, body="")
            else:
                self.rejected.append(url)
                method = "Fetch.failRequest"
                params["errorReason"] = "BlockedByClient"
        else:
            role, mime, body = resource
            self.served.add(url)
            method = "Fetch.fulfillRequest"
            params.update(responseCode=200, body=b64encode(body).decode("ascii"), responseHeaders=[
                {"name": "Content-Type", "value": mime},
                {"name": "Content-Security-Policy", "value": "default-src 'none'; style-src 'self' 'unsafe-inline'"},
            ])
        self.network.add(self.send(method, params, message["sessionId"]))

    def call(self, method, params=None, session=None):
        ident = self.send(method, params or {}, session)
        while ident not in self.replies:
            message = self.read()
            if message.get("method") == "Fetch.requestPaused":
                self.request(message)
            elif message.get("id") in self.network:
                self.network.remove(message["id"])
                if "error" in message:
                    raise ValueError(f"offline resource reply failed: {message['error']}")
            elif "id" in message:
                self.replies[message["id"]] = message
        reply = self.replies.pop(ident)
        if "error" in reply:
            raise ValueError(f"offline browser {method}: {reply['error']}")
        return reply["result"]

    def evaluate(self, expression, session, world=None):
        params = {"expression": expression, "returnByValue": True, "awaitPromise": True}
        if world is not None:
            params["contextId"] = world
        reply = self.call("Runtime.evaluate", params, session)
        if "exceptionDetails" in reply:
            raise ValueError("offline observer evaluation failed: " + reply["result"].get("description", "script error"))
        return reply["result"].get("value")


def approved_resources(raw, styles, url):
    # The stage checks the whole document against its measured static shape
    # before reaching the renderer. The only served resource is its HTML.
    if styles:
        raise ValueError("author stylesheets are outside the measured HTML shape")
    return {url: ("Document", "text/html; charset=utf-8", raw)}


def observe_anchor(browser, session, world, anchor):
    highlight = "cys-paint-" + token_hex(12)
    prepared = browser.evaluate("(" + RANGES + ")(" + json.dumps(anchor) + ")", session, world)
    if not isinstance(prepared, dict):
        raise ValueError("offline observer did not produce text geometry")
    reason = prepared.get("reason", "")
    row = {"anchor": anchor["key"], "text": prepared["text"], "visible": False, "reason": reason}
    if reason:
        return row
    state = prepared["state"]
    clip = state["clip"]

    def stable():
        observed = browser.evaluate("new Promise(done => requestAnimationFrame(() => "
                                    "done(globalThis.cysPaintState())))", session, world)
        if observed != state:
            raise ValueError("offline paired paint state changed")

    def capture():
        stable()
        png = browser.call("Page.captureScreenshot",
                           {"format": "png", "clip": clip, "captureBeyondViewport": False}, session)["data"]
        stable()
        return png

    normal = capture()
    create = """name => {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync("::highlight(" + name + ") { color:transparent; background-color:transparent; " +
                        "text-decoration-line:none; text-shadow:none }");
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
      globalThis.cysPaintSheet = sheet;
      CSS.highlights.set(name, new Highlight(...globalThis.cysPaintRanges));
    }"""
    browser.evaluate("(" + create + ")(" + json.dumps(highlight) + ")", session, world)
    try:
        muted = capture()
    finally:
        clear = """name => {
          CSS.highlights.delete(name);
          document.adoptedStyleSheets = document.adoptedStyleSheets.filter(sheet => sheet !== globalThis.cysPaintSheet);
        }"""
        browser.evaluate("(" + clear + ")(" + json.dumps(highlight) + ")", session, world)
    stable()
    args = [normal, muted, prepared["boxes"], clip["width"], clip["height"]]
    minimum = browser.evaluate("(" + PIXELS + ")(" + json.dumps(args) + ")", session, world)
    if type(minimum) is not int:
        raise ValueError("unmeasured pixel comparison")
    row.update(visible=minimum >= 2, reason="" if minimum >= 2 else "insufficient measured glyph paint",
               minimum_changed_pixels=minimum, warning_cluster_measured=prepared["warningCluster"])
    return row


def read_browser_words(browser, session, world, anchors):
    probe = """anchors => Object.fromEntries(anchors.map(anchor => {
      let node = document.documentElement;
      for (const index of anchor.path) node = node?.children[index];
      if (!node || !node.isConnected) throw Error("wording anchor absent");
      return [anchor.key, node.innerText];
    }))"""
    return browser.evaluate("(" + probe + ")(" + json.dumps(anchors) + ")", session, world)


def observe(documents):
    """Serve exact approved bytes from a closed CDP resource map and observe glyph paint."""
    if sys.platform != "darwin" or not CHROME.is_file() or not SANDBOX.is_file():
        raise ValueError("the proven offline headless runner is unavailable")
    paths = {"page": "/downloads/index.html", "notes": "/notes/index.html", "draft": "/notes/draft.html"}
    resources = {d["surface"]: approved_resources(d["raw"], d["styles"], ORIGIN + paths[d["surface"]])
                 for d in documents}
    viewports = []
    with TemporaryDirectory(prefix="cys-r34-", dir="/private/tmp") as name:
        work = Path(name)
        args = [
            sys.executable, "-B", "-c", PIPE_LAUNCHER, str(SANDBOX), "-p", sandbox_policy(work), str(CHROME),
            "--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--disable-sync",
            "--no-default-browser-check", "--disable-background-networking", "--disable-component-update",
            "--disable-breakpad", "--use-mock-keychain", "--force-color-profile=srgb",
            "--disable-features=kMacAppCodeSignClone,MacAppCodeSignClone",
            f"--user-data-dir={work}/profile", "--remote-debugging-pipe",
        ]
        with process_group(args, work, binary=True) as (proc, _, cancel):
            browser = Browser(proc, cancel)
            product = browser.call("Browser.getVersion")["product"]
            if not re.fullmatch(r"Chrome/\d+(?:\.\d+){3}", product):
                raise ValueError("could not identify the offline renderer")
            target = browser.call("Target.createTarget", {"url": "about:blank"})["targetId"]
            session = browser.call("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]
            browser.call("Page.enable", session=session)
            browser.call("Fetch.enable", {"patterns": [{"urlPattern": "*"}]}, session)
            browser.call("Emulation.setEmulatedMedia", {
                "media": "screen", "features": [{"name": "prefers-color-scheme", "value": "light"}],
            }, session)
            for item in documents:
                surface = item["surface"]
                url = ORIGIN + paths[surface]
                browser.resources = resources[surface]
                browser.served.clear()
                frame = browser.call("Page.navigate", {"url": url}, session)["frameId"]
                world = browser.call("Page.createIsolatedWorld", {"frameId": frame, "worldName": "cys"}, session)["executionContextId"]
                ready = browser.evaluate(
                    "new Promise(r=>{const t=setInterval(()=>{if(document.readyState==='complete')"
                    "{clearInterval(t);r(location.href)}},20)})", session, world)
                if ready != url or browser.served != browser.resources.keys() or browser.rejected:
                    raise ValueError("offline document did not load exactly")
                for width in WIDTHS:
                    browser.call("Emulation.setDeviceMetricsOverride", {
                        "width": width, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": False,
                    }, session)
                    size = browser.evaluate("new Promise(r=>requestAnimationFrame(()=>r(innerWidth)))", session, world)
                    if size != width:
                        raise ValueError("unexpected offline viewport")
                    anchors = item["anchors"]
                    frame_receipt = {"surface": surface, "width": width}
                    if "select" in item:
                        texts = read_browser_words(browser, session, world, anchors)
                        frame_receipt["texts"] = texts
                        anchors, _ = item["select"](width, texts)
                    frame_receipt["observations"] = [
                        observe_anchor(browser, session, world, anchor) for anchor in anchors
                    ]
                    if browser.rejected:
                        raise ValueError("unapproved resource in offline render")
                    viewports.append(frame_receipt)
    return {"mode": MODE, "engine": product.replace("Chrome/", "Google Chrome ", 1),
            "subjects": {item["surface"]: item["sha256"] for item in documents},
            "resources": {d["surface"]: {p: sha256(raw).hexdigest() for p, raw in d["styles"].items()}
                          for d in documents}, "viewports": viewports}
