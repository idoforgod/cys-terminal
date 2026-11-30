#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_mgrloop.py - the nightly research loop (S1-MGRLOOP, unit 21): finds and proposes, never changes anything.

Sealed: CYS_PACK_DIR is a fresh temp folder, a mock `cys` leads PATH and logs every call, the fetch reads FROZEN
responses (MGRLOOP_FROZEN_DIR) - no network, no live pack, no live daemon. The clock is MGRLOOP_NOW.

What each case proves (pass line of ADDENDUM-1-S1-MGRLOOP-PHASE2.md in brackets):
  P1  planted set: a revised old paper (new <updated>, old <published>), an HF/arXiv date disagreement, a spam
      cluster, a seen item returning -> 0 of them kept as new                                              [2]
  P2  finish refuses: a quote not in the read text, a title-only quote, an item never read, a seen id, a 6th item;
      the false-quote control stays 0                                                                       [3]
  P3  states by test: done, empty, failed (no source answered), failed (no finish by start + 1800 s + grace),
      missed (window passed), backfill of dates with no line                                                [4]
  P4  an empty run and a failed run send nothing; the pointer is not sent before the morning hour, then once [5]
  P5  a whole frozen run writes only inside <pack>/round/learn/mgrloop/                                     [6]
  P6  privacy scan: clean requests pass; a planted user name / home path / mail address in a URL or header
      is caught, and finish refuses the run                                                                 [7]
  P7  caps: fetch makes at most the fixed calls; deep reads stop at 3                                       [D2]
  P8  freeze after 3 same-cause nights, one line only; unfreeze; no run starts while frozen               [C1]
  P9  the record carries agent, model and newly processed tokens read from a transcript, not hard-coded    [4.4]
  P10 the report's question: one option per item + none + later; the owner's numbers are recorded         [4.5]
Output: PASS/FAIL rows; exit 1 on any FAIL; all pass -> MGRLOOP-OK.
Run (CI shape): CYS_PACK_DIR="$(mktemp -d)" python3 bin/tests/test_mgrloop.py
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
SCRIPT = os.path.join(BIN, "javis_mgrloop.py")
FAILS = []


def check(name, cond, detail=""):
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else "  -- " + str(detail)))
    if not cond:
        FAILS.append(name)


# ---------- fixtures (synthetic, shaped like the trial's raw responses) ----------
def atom_entry(aid, ver, published, updated, title, summary):
    return ("<entry><id>http://arxiv.org/abs/%s%s</id><updated>%sT10:00:00Z</updated>"
            "<published>%sT09:00:00Z</published><title>%s</title><summary>%s</summary></entry>"
            % (aid, ver, updated, published, title, summary))


ABS_A = ("We study how coding agents report completion and find that eleven distinct failure types explain most "
         "false completion claims across four categories of agent behaviour.")
ABS_B = ("Context compaction in long running agents can turn open questions into settled conclusions, and we "
         "measure how often a restored session repeats finished work.")
ABS_OLD = "An older study of agent memory that was revised this week with new figures and typo fixes only."
TITLE_C = "Agents that restore context repeat finished work more often"
ABS_C = TITLE_C + " than agents that keep it, by a factor that we measure on forty long sessions."
ARXIV = ("<?xml version='1.0' encoding='UTF-8'?><feed xmlns='http://www.w3.org/2005/Atom'>"
         + atom_entry("2611.25760", "v1", "2026-11-19", "2026-11-19", "Why agents say done", ABS_A)
         + atom_entry("2611.25673", "v1", "2026-11-19", "2026-11-19", "Compaction turns questions into answers", ABS_B)
         + atom_entry("2611.30003", "v1", "2026-11-19", "2026-11-19", TITLE_C, ABS_C)
         + atom_entry("2603.01234", "v3", "2026-03-02", "2026-11-20", "Agent memory revisited", ABS_OLD)
         + atom_entry("2611.11111", "v1", "2026-11-18", "2026-11-18", "A paper we already reported", "Seen before.")
         + "</feed>")
HF = json.dumps([
    {"paper": {"id": "2611.25760", "publishedAt": "2026-11-19T00:00:00.000Z", "title": "Why agents say done",
               "summary": ABS_A}, "publishedAt": "2026-11-19T00:00:00.000Z"},
    {"paper": {"id": "2609.04444", "publishedAt": "2026-11-20T00:00:00.000Z", "title": "Old paper relisted",
               "summary": "A September paper listed again on a November day."}, "publishedAt": "2026-11-20T00:00:00.000Z"},
])
GH_ITEMS = [{"id": 900001, "full_name": "lab/merge-gate", "created_at": "2026-11-18T08:00:00Z",
             "description": "Trial merge gate for parallel agent branches", "stargazers_count": 120,
             "html_url": "https://github.com/lab/merge-gate"}]
for i in (2, 3, 4):   # three more real repos (distinct descriptions) for the deep-read cap
    GH_ITEMS.append({"id": 900000 + i, "full_name": "lab/r%d" % i, "created_at": "2026-11-18T1%d:00:00Z" % i,
                     "description": "Tool number %d for agent review queues" % i, "stargazers_count": 40 + i,
                     "html_url": "https://github.com/lab/r%d" % i})
for i in (1, 2, 3):   # same description and stars but created on different days: NOT a spam cluster
    GH_ITEMS.append({"id": 900010 + i, "full_name": "lab/s%d" % i, "created_at": "2026-11-1%dT0%d:00:00Z" % (6 + i, i),
                     "description": "Same words on different days", "stargazers_count": 9,
                     "html_url": "https://github.com/lab/s%d" % i})
ALL_NEW = ["2611.25760", "2611.25673", "2611.30003", "gh:900001", "gh:900002", "gh:900003", "gh:900004",
           "gh:900011", "gh:900012", "gh:900013"]
for i in range(8):   # the spam cluster: same description, same stars, created within seconds
    GH_ITEMS.append({"id": 910000 + i, "full_name": "spam%d/agent-kit" % i, "created_at": "2026-11-18T09:00:0%dZ" % i,
                     "description": "Best AI agent kit free", "stargazers_count": 7,
                     "html_url": "https://github.com/spam%d/agent-kit" % i})
GH = json.dumps({"total_count": len(GH_ITEMS), "items": GH_ITEMS})
README = ("# merge-gate\n\nMerge gate runs a trial merge of every parallel agent branch before integration and "
          "reports conflicting files so that the integrator can order the merges.\n")


def make_frozen(root, arxiv=ARXIV, hf=HF, gh=GH, readme=README):
    d = os.path.join(root, "frozen")
    os.makedirs(d, exist_ok=True)
    files = {"arxiv_topics": ("arxiv.xml", arxiv), "hf_daily": ("hf.json", hf), "gh_llm_agent": ("gh1.json", gh),
             "gh_multiagent": ("gh2.json", gh), "readme:lab/merge-gate": ("readme.md", readme)}
    m = {}
    for k, (fn, body) in files.items():
        with open(os.path.join(d, fn), "w", encoding="utf-8") as fh:
            fh.write(body)
        m[k] = fn
    with open(os.path.join(d, "frozen.json"), "w", encoding="utf-8") as fh:
        json.dump(m, fh)
    return d


MOCK_CYS = """#!/bin/sh
printf '%s\\n' "$*" >> "$MOCK_CYS_LOG"
for a in "$@"; do last="$a"; done
case "$*" in *--file*) cat "$last" >> "$MOCK_CYS_LOG" ;; esac
case "$*" in *"status --json"*) [ -n "$MOCK_CYS_STATUS" ] && { cat "$MOCK_CYS_STATUS"; exit 0; } ;; esac
case "$*" in *"schedule run-now"*) [ -n "$MOCK_CYS_RUNNOW_RC" ] && { echo "paused: kill-switch engaged"; exit "$MOCK_CYS_RUNNOW_RC"; } ;; esac
echo QUEUED
exit 0
"""


class Env:
    def __init__(self):
        self.root = tempfile.mkdtemp(prefix="mgrloop-test-")
        self.pack = os.path.join(self.root, "pack")
        os.makedirs(os.path.join(self.pack, "round"))
        self.bin = os.path.join(self.root, "mockbin")
        os.makedirs(self.bin)
        with open(os.path.join(self.bin, "cys"), "w") as fh:
            fh.write(MOCK_CYS)
        os.chmod(os.path.join(self.bin, "cys"), 0o755)
        self.log = os.path.join(self.root, "cys.log")
        open(self.log, "w").close()
        self.frozen = make_frozen(self.root)
        self.rec = os.path.join(self.pack, "round", "learn", "mgrloop")
        self.items = None   # what the agent hands to finish on standard input (the agent writes no file)

    def env_for(self, now, extra=None):
        env = dict(os.environ)
        for k in ("CYS_ROUND_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR", "MOCK_CYS_RUNNOW_RC"):
            env.pop(k, None)
        env.update({"CYS_PACK_DIR": self.pack, "PATH": self.bin + os.pathsep + env.get("PATH", ""),
                    "MOCK_CYS_LOG": self.log, "MGRLOOP_NOW": now, "MGRLOOP_FROZEN_DIR": self.frozen,
                    "MGRLOOP_PACE_SCALE": "0"})
        env.update(extra or {})
        return env

    def run(self, now, *args, extra=None, stdin=None):
        p = subprocess.run([sys.executable, "-I", "-B", SCRIPT] + list(args), env=self.env_for(now, extra),
                           capture_output=True, text=True, timeout=60, input=stdin if stdin is not None else "")
        return p.returncode, p.stdout + p.stderr

    def spawn(self, now, *args, extra=None):
        return subprocess.Popen([sys.executable, "-I", "-B", SCRIPT] + list(args), env=self.env_for(now, extra),
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def lines(self, name):
        p = os.path.join(self.rec, name)
        if not os.path.exists(p):
            return []
        return [json.loads(x) for x in open(p, encoding="utf-8") if x.strip()]

    def cys_calls(self):
        return open(self.log, encoding="utf-8").read()

    def seed_seen(self, ids):
        os.makedirs(self.rec, exist_ok=True)
        with open(os.path.join(self.rec, "seen.jsonl"), "a", encoding="utf-8") as fh:
            for i in ids:
                fh.write(json.dumps({"id": i, "reported": True, "report_date": "2026-11-10"}) + "\n")

    def append_runs(self, rows):
        os.makedirs(self.rec, exist_ok=True)
        with open(os.path.join(self.rec, "runs.jsonl"), "a", encoding="utf-8") as fh:
            for r in rows:
                fh.write(json.dumps(r) + "\n")

    def close(self):
        shutil.rmtree(self.root, ignore_errors=True)


NIGHT = "2026-11-21T01:10:00+09:00"
DATE = "2026-11-21"
GOOD_ITEM = {"id": "2611.25760", "what": "a taxonomy of false completion claims",
             "where": "worker done-lines and the reviewer checklist", "helps": "catches false done at first review",
             "cost": "half a day", "confidence": "medium",
             "quote": "eleven distinct failure types explain most false completion claims",
             "why_not": "studied single coding agents, not a fleet with a head and reviewers"}


def write_items(env, items):
    """The agent's items - kept here and handed to finish on standard input; no file is written (the agent has no write tool)."""
    env.items = items


def finish(env, now, *more):
    if env.items is None:
        return env.run(now, "finish", "--run", DATE, *more)
    return env.run(now, "finish", "--run", DATE, "--items", "-", *more, stdin=json.dumps(env.items))


def pipeline_to_rows(env):
    rc1, o1 = env.run(NIGHT, "gate", "--no-fire")
    rc2, o2 = env.run(NIGHT, "fetch", "--run", DATE)
    rc3, o3 = env.run(NIGHT, "prescreen", "--run", DATE)
    return (rc1, rc2, rc3), o1 + o2 + o3


def kept_ids(env):
    p = os.path.join(env.rec, "runs", DATE, "rows.tsv")
    if not os.path.exists(p):
        return set()
    return {ln.split("\t", 1)[0] for ln in open(p, encoding="utf-8") if ln.strip() and not ln.startswith("id\t")}


# ---------- FIX 1: codex r1 saved cases (round/_reviews/S1-MGRLOOP-r1-codex.json), their inputs copied here ----------
C_DATE = "2026-11-24"
C_NIGHT = C_DATE + "T01:10:00+09:00"
C_PAPER = "2611.99999"
C_QUOTE = "This study measures how agents preserve unfinished work across context changes"


def c_atom(items):
    out = "<?xml version='1.0' encoding='utf-8'?><feed xmlns='http://www.w3.org/2005/Atom'>"
    for x in items:
        out += atom_entry(x.get("id", C_PAPER), "v2", x.get("published", "2026-11-20"), x.get("updated", "2026-11-23"),
                          x.get("title", "Preserving work"), x.get("abstract", C_QUOTE + "."))
    return out + "</feed>"


def c_item(aid=C_PAPER, quote=C_QUOTE):
    return {"id": aid, "what": "a study", "where": "context restore", "helps": "checks unfinished work",
            "cost": "one small experiment", "confidence": "low: not tried here", "quote": quote,
            "why_not": "the measured environment differs from this installation"}


class CEnv(Env):
    """codex's Case: one paper 2611.99999 on arXiv (published 11-20), empty HF and GitHub answers. Verbs without --run,
    as codex ran them (the run date comes from the record)."""
    def __init__(self, papers=None, hf=None, gh=None):
        Env.__init__(self)
        self.frozen = make_frozen(self.root, arxiv=c_atom([{}] if papers is None else papers),
                                  hf=json.dumps([] if hf is None else hf),
                                  gh=json.dumps({"items": []} if gh is None else gh), readme=C_QUOTE + ".")
        self.rd = os.path.join(self.rec, "runs", C_DATE)

    def pipeline(self, at=C_NIGHT):
        return [self.run(at, "gate", "--no-fire"), self.run(at, "fetch"), self.run(at, "prescreen")]

    def finish(self, items=None, at=C_NIGHT):
        return self.run(at, "finish", "--items", "-", stdin=json.dumps([c_item()] if items is None else items))


def fix1_m1():
    # M1 (codex rows 18-19): write_text opened a predictable <name>.tmp; a link planted there carried prescreen's and
    # finish's write to a file outside the record folder, then report.md became that link
    for target, verb in (("rows.tsv", "prescreen"), ("report.md", "finish")):
        e = CEnv()
        try:
            e.pipeline()
            e.run(C_NIGHT, "read", "--id", C_PAPER)
            victim = os.path.join(e.root, "outside.txt")
            with open(victim, "w") as fh:
                fh.write("preserve\n")
            os.symlink(victim, os.path.join(e.rd, target + ".tmp"))
            rc, out = e.finish() if verb == "finish" else e.run(C_NIGHT, "prescreen")
            final = os.path.join(e.rd, target)
            check("M1 a planted %s.tmp link leaves the outside file unchanged (%s)" % (target, verb),
                  open(victim).read() == "preserve\n", (rc, out[-300:], open(victim).read()[:80]))
            check("M1 %s completes and %s is a regular file of its own" % (verb, target),
                  rc == 0 and os.path.isfile(final) and not os.path.islink(final), (rc, out[-300:]))
        finally:
            e.close()


def load_module():
    """The script as a module, for the cases that must reach its code in-process (transport, threads). -B / no bytecode."""
    import importlib.util
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("javis_mgrloop_under_test", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


_NET = []


def _no_network(event, args):
    if event in ("socket.connect", "socket.getaddrinfo") and _NET:
        raise RuntimeError("no network in this test: " + event)


class InProc:
    """Run the module in this process with the case's environment (restored after)."""
    def __init__(self, env, at=C_NIGHT, frozen=False):
        self.env, self.at, self.frozen = env, at, frozen

    def __enter__(self):
        self.saved = dict(os.environ)
        os.environ.update({"CYS_PACK_DIR": self.env.pack, "MGRLOOP_NOW": self.at, "MGRLOOP_PACE_SCALE": "0",
                           "PATH": self.env.bin + os.pathsep + os.environ.get("PATH", ""), "MOCK_CYS_LOG": self.env.log})
        os.environ.pop("MGRLOOP_FROZEN_DIR", None)
        if self.frozen:
            os.environ["MGRLOOP_FROZEN_DIR"] = self.env.frozen
        _NET.append(1)
        return self

    def __exit__(self, *exc):
        _NET.pop()
        os.environ.clear()
        os.environ.update(self.saved)


def offline_https(answers, transport):
    """An HTTPS transport with no network: the n-th request gets answers[n] = (code, headers, body). Every request it
    receives is recorded in transport (url, headers). Installed as urllib's HTTPS handler class for the case."""
    import email.message
    import io
    import urllib.request
    import urllib.response

    class Offline(urllib.request.HTTPSHandler):
        def https_open(self, req):
            transport.append({"url": req.full_url, "headers": dict(req.header_items())})
            code, hdrs, body = answers[min(len(transport), len(answers)) - 1]
            h = email.message.Message()
            for k, v in hdrs.items():
                h[k] = v
            resp = urllib.response.addinfourl(io.BytesIO(body), h, req.full_url, code)
            resp.msg = "Found" if 300 <= code < 400 else "OK"
            return resp
    return Offline


class TransportSwap:
    """urllib builds its openers from its own HTTPSHandler class: swap that class for the offline one, and drop any
    cached default opener, for the case only."""
    def __init__(self, handler_cls):
        self.cls = handler_cls

    def __enter__(self):
        import urllib.request
        self.old, self.old_opener = urllib.request.HTTPSHandler, urllib.request._opener
        urllib.request.HTTPSHandler, urllib.request._opener = self.cls, None
        return self

    def __exit__(self, *exc):
        import urllib.request
        urllib.request.HTTPSHandler, urllib.request._opener = self.old, self.old_opener


def fix1_m8(m):
    # M8 (codex rows 43-44): urllib followed a 302 from export.arxiv.org to https://outside.invalid/private and accepted
    # its body under the first host's request entry; the log held 1 request, the transport saw 2
    e = CEnv()
    transport = []
    try:
        os.makedirs(e.rd, exist_ok=True)
        answers = [(302, {"Location": "https://outside.invalid/private"}, b""), (200, {}, b"local test response")]
        with InProc(e), TransportSwap(offline_https(answers, transport)):
            try:
                status, body = m.http_get(m.load_cfg(), e.rd, "arxiv_topics", "https://export.arxiv.org/api/query",
                                          "application/xml", "reply.xml")
            except Exception as ex:      # noqa - recorded as the case's result
                status, body = "raised %s: %s" % (type(ex).__name__, ex), None
        logged = e.lines(os.path.join("runs", C_DATE, "requests.jsonl"))
        check("M8 a redirect to another host is not followed: the outside host is never reached",
              [t["url"] for t in transport] == ["https://export.arxiv.org/api/query"], (status, [t["url"] for t in transport]))
        check("M8 every request the transport saw is in the request log", len(logged) == len(transport),
              (len(logged), len(transport)))
        check("M8 no body is accepted from the redirect (status not 200, no raw file)",
              status != 200 and body is None and not os.path.exists(os.path.join(e.rd, "raw", "reply.xml")), (status, body))
        check("M8 the log says the redirect was not followed", logged and "redirect not followed" in logged[-1].get("error", ""),
              logged[-1:] if logged else logged)
        # control: a plain 200 through the same transport is still accepted, saved and logged once
        transport[:] = []
        with InProc(e), TransportSwap(offline_https([(200, {}, b"<feed/>")], transport)):
            status, body = m.http_get(m.load_cfg(), e.rd, "hf_daily:2026-11-23", "https://huggingface.co/api/daily_papers",
                                      "application/json", "ok.json")
        logged = e.lines(os.path.join("runs", C_DATE, "requests.jsonl"))
        check("M8 control: a plain 200 is accepted, saved and logged once",
              status == 200 and body == b"<feed/>" and len(transport) == 1 and logged[-1].get("file") == os.path.join("raw", "ok.json")
              and open(os.path.join(e.rd, "raw", "ok.json"), "rb").read() == b"<feed/>", (status, body, logged[-1:]))
    finally:
        e.close()


def fix1_c1(m):
    # C1 (codex row 45, a minor in M8's read code): the response was read whole - read(-1) took a 4 MiB body and wrote it
    import io
    import urllib.response
    e = CEnv()
    sizes = []

    class Body(io.BytesIO):
        def read(self, size=-1):
            sizes.append(size)
            return io.BytesIO.read(self, size)

    def big_https(body):
        import email.message
        import urllib.request

        class Big(urllib.request.HTTPSHandler):
            def https_open(self, req):
                resp = urllib.response.addinfourl(Body(body), email.message.Message(), req.full_url, 200)
                resp.msg = "OK"
                return resp
        return Big
    try:
        os.makedirs(e.rd, exist_ok=True)
        cap = m.load_cfg().get("max_response_bytes")
        with InProc(e), TransportSwap(big_https(b"x" * (4 * 1024 * 1024))):
            status, body = m.http_get(m.load_cfg(), e.rd, "arxiv_topics", "https://export.arxiv.org/api/query",
                                      "application/xml", "big.xml")
        logged = e.lines(os.path.join("runs", C_DATE, "requests.jsonl"))
        check("C1 the response is read in bounded pieces (no read of the whole body)",
              sizes and all(isinstance(s, int) and s > 0 for s in sizes), sizes[:5])
        check("C1 a 4 MiB answer is refused while streaming: not kept, not returned, the log says why",
              isinstance(cap, int) and status != 200 and body is None and not os.path.exists(os.path.join(e.rd, "raw", "big.xml"))
              and "larger than" in logged[-1].get("error", "") and sum(sizes) <= cap + 65536 + 1,
              (cap, status, None if body is None else len(body), logged[-1:], sum(sizes)))
        sizes[:] = []
        real = b"y" * 287694          # the largest answer of the hand-fired run (hf_daily 2026-11-20)
        with InProc(e), TransportSwap(big_https(real)):
            status, body = m.http_get(m.load_cfg(), e.rd, "hf_daily:2026-11-20", "https://huggingface.co/api/daily_papers",
                                      "application/json", "real.json")
        check("C1 control: an answer the size of the largest real one is kept whole",
              status == 200 and body == real and open(os.path.join(e.rd, "raw", "real.json"), "rb").read() == real,
              (status, None if body is None else len(body)))
    finally:
        e.close()


BARRIER_CYS = """#!/usr/bin/env python3
import os, sys, time
args = sys.argv[1:]
with open(os.environ["MOCK_CYS_LOG"], "a") as f:
    f.write(" ".join(args) + "\\n")
    if "--file" in args:
        f.write(open(args[-1]).read())
b = os.environ.get("MOCK_CYS_BARRIER")
if b:   # codex's stand-in: wait in the call until a second caller arrives (or 3 s), so two ticks overlap inside cys
    open(os.path.join(b, str(os.getpid())), "w").close()
    end = time.monotonic() + 3
    while len(os.listdir(b)) < 2 and time.monotonic() < end:
        time.sleep(0.01)
print("QUEUED")
"""


def overlapping_gates(e, at):
    """Two gate ticks (with the real cys subprocess path) overlapping while the first is inside its cys call."""
    with open(os.path.join(e.bin, "cys"), "w") as fh:
        fh.write(BARRIER_CYS)
    os.chmod(os.path.join(e.bin, "cys"), 0o755)
    barrier = os.path.join(e.root, "barrier")
    os.makedirs(barrier)
    extra = {"MOCK_CYS_BARRIER": barrier}
    p1 = e.spawn(at, "gate", extra=extra)
    end = time.monotonic() + 20
    while not os.listdir(barrier) and time.monotonic() < end and p1.poll() is None:
        time.sleep(0.01)
    p2 = e.spawn(at, "gate", extra=extra)
    outs = [p.communicate(timeout=60)[0] for p in (p1, p2)]
    return [p1.returncode, p2.returncode], outs


def fix1_m5(m):
    # M5 (codex rows 37-39): the gate decided from an unlocked snapshot across its cys calls and appends - two ticks
    # overlapping inside the first cys call started one date twice and sent two pointers; two stale ticks held just
    # before the append wrote two failed rows for one date
    import contextlib
    import io
    import threading
    e = CEnv()
    try:
        rcs, outs = overlapping_gates(e, C_NIGHT)
        starts = [r for r in e.lines("runs.jsonl") if r.get("state") == "started" and r.get("date") == C_DATE]
        check("M5 two overlapping ticks start the date once (one started row, one run-now call)",
              len(starts) == 1 and e.cys_calls().count("schedule run-now") == 1, (rcs, starts, e.cys_calls()[-300:], outs))
    finally:
        e.close()
    e = CEnv()
    try:
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        e.finish()
        rcs, outs = overlapping_gates(e, C_DATE + "T08:00:00+09:00")
        sent = e.cys_calls().count("send --queued --to master")
        dl = [r for r in e.lines("runs.jsonl") if r.get("state") == "delivered"]
        check("M5 two overlapping morning ticks send one pointer and record one delivery",
              sent == 1 and len(dl) == 1, (rcs, sent, dl, outs))
    finally:
        e.close()
    e = CEnv()
    try:
        e.run(C_NIGHT, "gate", "--no-fire")                     # started 01:10, never finished
        arrived, results = [], []
        orig = m.append_jsonl

        def held_append(path, obj):                             # hold each tick just before its failed append
            if obj.get("state") == "failed":
                arrived.append(1)
                end = time.monotonic() + 2
                while len(arrived) < 2 and time.monotonic() < end:
                    time.sleep(0.01)
            return orig(path, obj)

        def tick():
            try:
                results.append(m.main(["gate", "--no-fire"]))
            except BaseException as ex:      # noqa - recorded as the case's result
                results.append("%s: %s" % (type(ex).__name__, ex))
        m.append_jsonl = held_append
        try:
            with InProc(e, at=C_DATE + "T02:00:00+09:00"), contextlib.redirect_stdout(io.StringIO()):
                ts = [threading.Thread(target=tick) for _ in range(2)]
                for t in ts:
                    t.start()
                for t in ts:
                    t.join(30)
        finally:
            m.append_jsonl = orig
        terms = [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed", "missed")
                 and r.get("date") == C_DATE]
        check("M5 two stale ticks held at the append write ONE terminal row for the date", len(terms) == 1, (terms, results))
    finally:
        e.close()
    # the lock is time-bounded: a tick that cannot get it gives up, writes nothing, says busy
    e = CEnv()
    try:
        import fcntl
        os.makedirs(e.rec, exist_ok=True)
        fd = os.open(os.path.join(e.rec, ".lock"), os.O_RDWR | os.O_CREAT, 0o644)
        fcntl.flock(fd, fcntl.LOCK_EX)
        cfg = m.load_cfg()
        cfg["caps"]["lock_wait_secs"] = 1
        old = m.load_cfg
        m.load_cfg = lambda: cfg
        out = io.StringIO()
        try:
            with InProc(e), contextlib.redirect_stdout(out):
                t0 = time.monotonic()
                try:
                    rc = m.main(["gate", "--no-fire"])
                except SystemExit as ex:      # a refusal with a message exits 1 (codex's harness maps it the same way)
                    rc = ex.code if isinstance(ex.code, int) else 1
                    out.write(str(ex.code))
                took = time.monotonic() - t0
        finally:
            m.load_cfg = old
            os.close(fd)
        check("M5 a tick that cannot get the lock in lock_wait_secs gives up, writes nothing, says busy",
              rc == 1 and not e.lines("runs.jsonl") and took < 10 and "busy" in (out.getvalue() + str(rc)),
              (rc, took, e.lines("runs.jsonl"), out.getvalue()[-200:]))
    finally:
        e.close()
    # control: the lock file is opened without following a link (a link there is refused, its target is not created)
    e = CEnv()
    try:
        os.makedirs(e.rec, exist_ok=True)
        target = os.path.join(e.root, "lock-target")
        os.symlink(target, os.path.join(e.rec, ".lock"))
        rc, out = e.run(C_NIGHT, "gate", "--no-fire")
        check("M5 control: a link in place of the lock file is refused and its target is not created",
              rc != 0 and not os.path.exists(target) and not e.lines("runs.jsonl"), (rc, out[-300:]))
    finally:
        e.close()


def fix1_m4(m):
    # M4 (codex row 27): finish wrote the report and marked every row seen, then its terminal append failed
    # (runs.jsonl read-only) with an uncaught PermissionError; the gate later said failed: no finish, and the next night
    # dropped the never-delivered item as seen
    import contextlib
    import io
    e = CEnv()
    try:
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        log = os.path.join(e.rec, "runs.jsonl")
        os.chmod(log, 0o444)
        try:
            rc, out = e.finish()
        finally:
            os.chmod(log, 0o644)
        consumed = C_PAPER in {x.get("id") for x in e.lines("seen.jsonl")}
        e.run(C_DATE + "T02:00:00+09:00", "gate", "--no-fire")
        nxt = "2026-11-25T01:10:00+09:00"
        e.run(nxt, "gate", "--no-fire")
        e.run(nxt, "fetch")
        e.run(nxt, "prescreen")
        nextrows = json.load(open(os.path.join(e.rec, "runs", "2026-11-25", "rows.json")))
        check("M4 a failed record write in finish is a deliberate failure (rc 1, no traceback), nothing committed",
              rc == 1 and "Traceback" not in out and not consumed, (rc, out[-300:], consumed))
        check("M4 ... and the item stays eligible: the next night keeps it as new", C_PAPER in nextrows, list(nextrows))
    finally:
        e.close()
    # the manifest write itself fails (after the runs line and the seen lines): nothing is committed either
    e = CEnv()
    try:
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        orig = m.write_text

        def failing_manifest(path, text):
            if os.path.basename(path).startswith("manifest"):
                raise OSError(28, "No space left on device (test)")
            return orig(path, text)
        m.write_text = failing_manifest
        old_stdin = sys.stdin
        sys.stdin = io.StringIO(json.dumps([c_item()]))
        out = io.StringIO()
        try:
            with InProc(e, frozen=True), contextlib.redirect_stdout(out):
                try:
                    rc = m.main(["finish", "--items", "-"])
                except BaseException as ex:      # noqa - recorded
                    rc = "%s: %s" % (type(ex).__name__, ex)
        finally:
            m.write_text = orig
            sys.stdin = old_stdin
        with InProc(e, frozen=True):
            done = [r for r in m.read_runs() if r.get("date") == C_DATE and r.get("state") in ("done", "empty")]
        check("M4 a failed manifest write: finish rc 1, the date is still open (no committed done line)",
              rc == 1 and not done, (rc, out.getvalue()[-300:], done))
        # recovery: the same finish again commits the same report, and it is delivered once
        rc2, out2 = e.finish()
        e.run(C_DATE + "T08:00:00+09:00", "gate", "--no-fire")
        e.run(C_DATE + "T08:10:00+09:00", "gate", "--no-fire")
        check("M4 recovery: finish again commits, ONE pointer at the morning hour",
              rc2 == 0 and e.cys_calls().count("send --queued --to master") == 1, (rc2, out2[-300:], e.cys_calls()[-300:]))
    finally:
        e.close()
    # without the retry, the open date fails at the deadline and the item is new again the next night
    e = CEnv()
    try:
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        orig = m.write_text
        m.write_text = failing_manifest
        old_stdin = sys.stdin
        sys.stdin = io.StringIO(json.dumps([c_item()]))
        try:
            with InProc(e, frozen=True), contextlib.redirect_stdout(io.StringIO()):
                try:
                    m.main(["finish", "--items", "-"])
                except BaseException:      # noqa - the first case checks the result
                    pass
        finally:
            m.write_text = orig
            sys.stdin = old_stdin
        e.run(C_DATE + "T02:00:00+09:00", "gate", "--no-fire")
        e.run(C_DATE + "T08:00:00+09:00", "gate", "--no-fire")
        nxt = "2026-11-25T01:10:00+09:00"
        e.run(nxt, "gate", "--no-fire")
        e.run(nxt, "fetch")
        e.run(nxt, "prescreen")
        nextrows = json.load(open(os.path.join(e.rec, "runs", "2026-11-25", "rows.json")))
        terms = [r["state"] for r in e.lines("runs.jsonl") if r.get("date") == C_DATE and r.get("state") in ("failed",)]
        check("M4 an uncommitted night fails at the deadline, sends nothing, and its item is new the next night",
              terms == ["failed"] and "send --queued" not in e.cys_calls() and C_PAPER in nextrows,
              (terms, e.cys_calls()[-200:], list(nextrows)))
    finally:
        e.close()


def c_prior(e, seen=True):
    """codex's prior(): a done report on 2026-11-19 that reported 2611.99999 (published 11-18 - seen.py's corrected
    fixture), its items.json, and (or not) the seen line."""
    e.append_runs([{"date": "2026-11-19", "state": "done", "t": "2026-11-19T01:20:00+09:00", "items_reported": 1}])
    os.makedirs(os.path.join(e.rec, "runs", "2026-11-19"), exist_ok=True)
    with open(os.path.join(e.rec, "runs", "2026-11-19", "items.json"), "w") as fh:
        json.dump([c_item()], fh)
    if seen:
        with open(os.path.join(e.rec, "seen.jsonl"), "w") as fh:
            fh.write(json.dumps({"id": C_PAPER, "reported": True, "first_seen_date": "2026-11-19",
                                 "report_date": "2026-11-19"}) + "\n")


def fix1_m3():
    # M3 (codex rows 23-24, seen.py's corrected fixture): a missing seen.jsonl was read as no history and a damaged line
    # was skipped - the paper reported on 11-19 was reported as new again on 11-24
    for name in ("seen-intact", "seen-missing", "seen-damaged"):
        e = CEnv(papers=[{"published": "2026-11-18"}])
        try:
            c_prior(e, seen=name != "seen-missing")
            if name == "seen-damaged":
                with open(os.path.join(e.rec, "seen.jsonl"), "w") as fh:
                    fh.write("{broken\n")
            res = e.pipeline()
            e.run(C_NIGHT, "read", "--id", C_PAPER)
            rc, out = e.finish()
            kept = json.load(open(os.path.join(e.rd, "rows.json")))
            terms = [r for r in e.lines("runs.jsonl") if r.get("date") == C_DATE and r.get("state") in ("done", "empty", "failed")]
            if name == "seen-intact":
                check("M3 control: an intact seen list drops the reported paper, no history error",
                      C_PAPER not in kept and "history" not in res[2][1], (list(kept), res[2][1][-200:]))
            elif name == "seen-missing":
                # what a run reported is recoverable from its items.json: recovered, not refused (codex's new-late
                # control has this same store and must keep its genuinely new paper - bar run of fix1)
                check("M3 seen-missing: the paper reported on 11-19 is not new on 11-24", C_PAPER not in kept, list(kept))
                check("M3 seen-missing: recovered from the 11-19 items.json - no history error, finish refuses the old paper",
                      res[2][0] == 0 and "history" not in res[2][1] and rc == 1 and "not new tonight" in out, (res[2], rc, out[-200:]))
            else:
                check("M3 %s: the paper reported on 11-19 is not new on 11-24" % name, C_PAPER not in kept, list(kept))
                check("M3 %s: a stated history error - prescreen refuses, the night ends failed (history), no report" % name,
                      res[2][0] == 1 and "history error" in res[2][1] and terms and terms[-1]["state"] == "failed"
                      and terms[-1].get("reason", "").startswith("history") and not os.path.exists(os.path.join(e.rd, "report.md")),
                      (res[2], terms, out[-200:]))
        finally:
            e.close()
    # codex's new-late control (row 26) on the same store as seen-missing: a paper published 11-18 and announced late
    # is genuinely new and must be kept
    e = CEnv(papers=[{"id": "2611.99998", "published": "2026-11-18"}])
    try:
        c_prior(e, seen=False)
        e.pipeline()
        kept = json.load(open(os.path.join(e.rd, "rows.json")))
        check("M3 codex new-late control: a new paper inside the announce lag is kept on the seen-missing store",
              "2611.99998" in kept, list(kept))
    finally:
        e.close()
    # what cannot be recovered is refused: seen.jsonl missing AND the reporting run's items.json missing
    e = CEnv(papers=[{"published": "2026-11-18"}])
    try:
        c_prior(e, seen=False)
        os.unlink(os.path.join(e.rec, "runs", "2026-11-19", "items.json"))
        rc, out = e.pipeline()[2]
        kept = json.load(open(os.path.join(e.rd, "rows.json")))
        check("M3 seen.jsonl and the reporting run's items both missing: history error, nothing new",
              rc == 1 and "history error" in out and not kept, (rc, out[-300:], list(kept)))
    finally:
        e.close()
    # history kept by committed manifests is rebuilt from them: seen.jsonl lost or damaged after a committed night
    for how in ("deleted", "damaged"):
        e = CEnv()
        try:
            e.pipeline()
            e.run(C_NIGHT, "read", "--id", C_PAPER)
            e.finish()
            sp = os.path.join(e.rec, "seen.jsonl")
            if how == "deleted":
                os.unlink(sp)
            else:
                with open(sp, "a") as fh:
                    fh.write("{broken\n")
            nxt = "2026-11-25T01:10:00+09:00"
            e.run(nxt, "gate", "--no-fire")
            e.run(nxt, "fetch")
            rc, out = e.run(nxt, "prescreen")
            nextrows = json.load(open(os.path.join(e.rec, "runs", "2026-11-25", "rows.json")))
            check("M3 seen.jsonl %s after a committed night: rebuilt from the manifest, the paper is not new" % how,
                  rc == 0 and C_PAPER not in nextrows and "history" not in out, (rc, out[-300:], list(nextrows)))
        finally:
            e.close()


def fix1_m2():
    # M2 (codex row 21): arXiv says 2611.99999 was first published 2026-11-01, HF lists it on 2026-11-23; the window
    # starts 11-17. The arXiv row was dropped as old BEFORE the dates were combined, the HF row was kept, and finish
    # reported the old paper as new (both dates in November, so the HF month check did not catch it)
    e = CEnv(papers=[{"published": "2026-11-01"}],
             hf=[{"paper": {"id": C_PAPER, "publishedAt": "2026-11-23T00:00:00Z", "title": "Relisted", "summary": C_QUOTE + "."}}])
    try:
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        rc, out = e.finish()
        kept = json.load(open(os.path.join(e.rd, "rows.json")))
        terms = [r for r in e.lines("runs.jsonl") if r.get("date") == C_DATE and r.get("state") in ("done", "empty", "failed")]
        check("M2 the earliest first-publication date of all observations decides: the 11-01 paper is not new",
              C_PAPER not in kept and not (terms and terms[-1]["state"] == "done"), (list(kept), rc, out[-200:], terms))
        drop = open(os.path.join(e.rd, "dropped.tsv")).read()
        check("M2 the drop names the merged date (2026-11-01)", (C_PAPER + "\told (published 2026-11-01") in drop, drop[-300:])
    finally:
        e.close()
    # control: the same paper seen on two sources, both inside the window, is kept ONCE with the earlier date
    e = CEnv(papers=[{"published": "2026-11-20"}],
             hf=[{"paper": {"id": C_PAPER, "publishedAt": "2026-11-21T00:00:00Z", "title": "Relisted", "summary": C_QUOTE + "."}}])
    try:
        e.pipeline()
        kept = json.load(open(os.path.join(e.rd, "rows.json")))
        check("M2 control: two in-window observations -> one row, earliest date, both sources",
              C_PAPER in kept and kept[C_PAPER]["published"] == "2026-11-20"
              and kept[C_PAPER]["sources"] == ["arxiv_topics", "hf_daily"], kept.get(C_PAPER))
    finally:
        e.close()


def fix1_m6():
    # M6 (codex rows 35-36): the morning-hour test applied only when the report date was today, and nothing compared
    # the recorded finish time with now - a 2026-11-24 report was sent at 00:30 on 11-25, and with the clock moved back
    # to 08:00 on 11-23 a report finished on 11-24 was sent before its own finish
    def done_night():
        e = CEnv()
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        e.finish()
        return e
    e = done_night()
    try:
        e.run("2026-11-25T00:30:00+09:00", "gate", "--no-fire")
        check("M6 a report not delivered on its day waits for the morning hour of the next day (no send at 00:30)",
              "send --queued" not in e.cys_calls(), e.cys_calls()[-300:])
        e.run("2026-11-25T08:00:00+09:00", "gate", "--no-fire")
        e.run("2026-11-25T08:10:00+09:00", "gate", "--no-fire")
        check("M6 ... and is sent ONCE at the next eligible morning (08:00 on 11-25)",
              e.cys_calls().count("send --queued --to master") == 1, e.cys_calls()[-300:])
    finally:
        e.close()
    e = done_night()
    try:
        e.run("2026-11-23T08:00:00+09:00", "gate", "--no-fire")
        check("M6 the clock moved back: no send before the report's recorded finish time",
              "send --queued" not in e.cys_calls(), e.cys_calls()[-300:])
    finally:
        e.close()


def fix1_m7():
    # M7 (codex rows 32, 47): missed rows were made only when the record already had a dated line - on a fresh record
    # store a tick at 00:30, sleep across the whole 01:00-07:00 window, and a tick at 07:30 left no terminal row; a
    # first tick at 12:00 was silent too
    def terms(e):
        return [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed", "missed")]
    e = CEnv()
    try:
        e.run(C_DATE + "T00:30:00+09:00", "gate", "--no-fire")
        e.run(C_DATE + "T07:30:00+09:00", "gate", "--no-fire")
        e.run(C_DATE + "T07:40:00+09:00", "gate", "--no-fire")
        t = terms(e)
        check("M7 a tick before the window, sleep through it, a tick after: exactly ONE missed row, no run started",
              len(t) == 1 and t[0]["state"] == "missed" and t[0]["date"] == C_DATE
              and not [r for r in e.lines("runs.jsonl") if r.get("state") == "started"], e.lines("runs.jsonl"))
    finally:
        e.close()
    e = CEnv()
    try:
        e.run(C_DATE + "T12:00:00+09:00", "gate", "--no-fire")
        t = terms(e)
        check("M7 a first tick after the window records the night as missed, once",
              len(t) == 1 and t[0]["state"] == "missed" and t[0]["date"] == C_DATE, e.lines("runs.jsonl"))
    finally:
        e.close()
    e = CEnv()
    try:
        e.run(C_DATE + "T00:30:00+09:00", "gate", "--no-fire")
        e.run("2026-11-26T07:30:00+09:00", "gate", "--no-fire")
        t = terms(e)
        check("M7 a tick before the window, then two days asleep: each of the three nights is missed once",
              sorted(r["date"] for r in t) == ["2026-11-24", "2026-11-25", "2026-11-26"]
              and all(r["state"] == "missed" for r in t), e.lines("runs.jsonl"))
    finally:
        e.close()


def fix1_m9():
    # M9 (codex rows 41, 48): an HF answer [{"paper": "wrong type"}] crashed prescreen (AttributeError at p.get), and an
    # item whose id is [] crashed finish (TypeError at set(ids)) before any field check
    bad_gh = {"items": [{"id": 930000 + i, "full_name": "x/y%d" % i, "created_at": "not-a-date", "description": "same",
                         "stargazers_count": 3, "html_url": "https://github.com/x/y%d" % i} for i in range(3)]}
    shapes = [("HF paper is a string (codex)", {"hf": [{"paper": "wrong type"}]}, "hf_daily"),
              ("HF answer is an object", {"hf": {"x": 1}}, "hf_daily"),
              ("GitHub id is a string", {"gh": {"items": [{"id": "12", "full_name": "a/b", "created_at": "2026-11-20T00:00:00Z",
                                                            "description": "d", "stargazers_count": 1,
                                                            "html_url": "https://github.com/a/b"}]}}, "gh_llm_agent"),
              ("GitHub created_at unparsable", {"gh": bad_gh}, "gh_llm_agent")]
    for label, kw, key in shapes:
        e = CEnv(**kw)
        try:
            res = e.pipeline()
            rc, out = res[2]
            pre = json.load(open(os.path.join(e.rd, "prescreen.json"))) if os.path.exists(os.path.join(e.rd, "prescreen.json")) else {}
            failed = [c for c in pre.get("per_call", []) if c.get("key", "").startswith(key) and c.get("error", "").startswith("parse")]
            kept = json.load(open(os.path.join(e.rd, "rows.json"))) if os.path.exists(os.path.join(e.rd, "rows.json")) else {}
            check("M9 %s: a failed source, not a crash (prescreen rc 0, the arXiv row still kept)" % label,
                  rc == 0 and "Traceback" not in out and failed and C_PAPER in kept, (rc, out[-300:], pre.get("per_call")))
        finally:
            e.close()
    for label, bad_id in (("[] (codex)", []), ("5", 5), ("an object", {"a": 1})):
        e = CEnv()
        try:
            e.pipeline()
            e.run(C_NIGHT, "read", "--id", C_PAPER)
            item = c_item()
            item["id"] = bad_id
            rc, out = e.finish([item])
            terms = [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed")]
            check("M9 an item whose id is %s is refused (rc 1, stated), no crash, nothing written" % label,
                  rc == 1 and "refused" in out and "Traceback" not in out and not terms
                  and not os.path.exists(os.path.join(e.rd, "items.json")), (rc, out[-300:], terms))
        finally:
            e.close()


# ---------- FIX 2 (targeted): codex r2 saved cases (r2/history.py, r2/delivery.py), inputs copied here ----------
def fix2_t1():
    # T1 = codex r2 R2-M1: a delivered run whose manifest later went missing - its done and seen lines stopped counting,
    # and on 11-25 the same paper was reported again ("new 1") and a second pointer was sent
    for name in ("manifest-removed", "seen-removed"):
        e = CEnv()
        try:
            e.pipeline()
            e.run(C_NIGHT, "read", "--id", C_PAPER)
            e.finish()
            e.run(C_DATE + "T08:00:00+09:00", "gate", "--no-fire")
            done = [x for x in e.lines("runs.jsonl") if x.get("state") == "done"][-1]
            if name == "manifest-removed":
                os.rename(os.path.join(e.rec, done["manifest"]), os.path.join(e.root, "saved-manifest.json"))
            else:
                os.rename(os.path.join(e.rec, "seen.jsonl"), os.path.join(e.root, "saved-seen.jsonl"))
            at = "2026-11-25T01:10:00+09:00"
            e.run(at, "gate", "--no-fire")
            e.run(at, "fetch")
            e.run(at, "prescreen")
            kept = json.load(open(os.path.join(e.rec, "runs", "2026-11-25", "rows.json")))
            e.run(at, "read", "--id", C_PAPER)
            e.finish(at=at)
            e.run("2026-11-25T08:00:00+09:00", "gate", "--no-fire")
            repeated = os.path.exists(os.path.join(e.rec, "runs", "2026-11-25", "report.md"))
            sends = e.cys_calls().count("send --queued --to master")
            check("T1 (codex r2 %s) the delivered 11-24 paper is not new on 11-25: no second report, ONE pointer in all" % name,
                  C_PAPER not in kept and not repeated and sends == 1, (list(kept), repeated, sends))
            if name == "manifest-removed":
                fails = [x for x in e.lines("runs.jsonl") if x.get("date") == C_DATE and x.get("state") == "failed"]
                check("T1 ... and the committed 11-24 night is not turned into failed: no finish", not fails, fails)
        finally:
            e.close()


def fix2_t2(m):
    # T2 = codex r2 R2-M2: cys accepted the 11-24 pointer (rc 0), then the delivered row could not be written; the claim
    # stayed unresolved and the next eligible morning SENT IT AGAIN (two accepted sends; cys send has no idempotency key)
    import contextlib
    import io

    def done_night(e):
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        e.finish()

    def first_morning(e):
        orig = m.append_jsonl

        def failed_receipt(path, obj):
            if obj.get("state") == "delivered":
                raise OSError(28, "test: no space for the delivered row after the queue accepted")
            return orig(path, obj)
        m.append_jsonl = failed_receipt
        try:
            with InProc(e, at=C_DATE + "T08:00:00+09:00"), contextlib.redirect_stdout(io.StringIO()):
                try:
                    m.main(["gate", "--no-fire"])
                except BaseException:      # noqa - the failing receipt write is the case
                    pass
        finally:
            m.append_jsonl = orig
    e = CEnv()
    try:
        done_night(e)
        first_morning(e)
        first = e.cys_calls().count("send --queued --to master")
        e.run("2026-11-25T08:00:00+09:00", "gate", "--no-fire")
        e.run("2026-11-25T08:10:00+09:00", "gate", "--no-fire")
        sends = e.cys_calls().count("send --queued --to master")
        unc = [x for x in e.lines("runs.jsonl") if x.get("state") == "delivery_uncertain"]
        check("T2 (codex r2 R2-M2) an accepted send whose receipt failed is NEVER resent: one send in all",
              first == 1 and sends == 1, (first, sends))
        check("T2 ... the next morning records the uncertainty once, with the report path and the delivery id",
              len(unc) == 1 and unc[0].get("delivery_id") == "mgrloop-2026-11-24"
              and unc[0].get("report", "").endswith(os.path.join("runs", "2026-11-24", "report.md")), unc)
    finally:
        e.close()
    e = CEnv()
    try:
        done_night(e)
        first_morning(e)
        make_frozen(e.root, arxiv=c_atom([{"id": "2611.99998", "published": "2026-11-23"}]), hf="[]",
                    gh=json.dumps({"items": []}), readme=C_QUOTE + ".")
        at = "2026-11-25T01:10:00+09:00"
        e.pipeline(at=at)
        e.run(at, "read", "--id", "2611.99998")
        e.finish([c_item("2611.99998")], at=at)
        e.run("2026-11-25T08:00:00+09:00", "gate", "--no-fire")
        e.run("2026-11-25T08:10:00+09:00", "gate", "--no-fire")
        calls = e.cys_calls()
        check("T2 the next pointer (11-25's report) carries ONE line on the uncertain 11-24 delivery; 11-24 is not resent",
              calls.count("send --queued --to master") == 2 and calls.count("previous report delivery uncertain") == 1
              and "(mgrloop-2026-11-24)" in calls and calls.count("[mgrloop] 2026-11-24:") == 1, calls[-700:])
    finally:
        e.close()


# ---------- SAFEIO (integration 0.15.2): a FIFO or a hard link planted at a record path never hangs a verb or carries a write out
_SAFEIO_CHILD = ("import importlib.util, os, sys\n"
                 "spec = importlib.util.spec_from_file_location('mgrloop_child', sys.argv[1])\n"
                 "m = importlib.util.module_from_spec(spec)\n"
                 "spec.loader.exec_module(m)\n"
                 "try:\n"
                 "    if sys.argv[2] == 'append':\n"
                 "        m.append_jsonl(sys.argv[3], {'state': 'probe'})\n"
                 "    else:   # the file's own folder stands in for the pack root: this case checks the leaf\n"
                 "        m.SOURCES, m.SOURCES_ROOT = sys.argv[3], os.path.dirname(sys.argv[3])\n"
                 "        m.load_cfg()\n"
                 "    print('DONE')\n"
                 "except OSError as ex:\n"
                 "    print('REFUSED %s' % ex)\n")


def _within(e, argv, secs=60):
    """(rc, output, seconds) of a child run with the case's environment; rc "hang" when the watchdog had to kill it (an
    open of a FIFO waits for a peer, and in these cases none ever comes). The watchdog only ends that hang: every verdict
    is the child's outcome (the refusal reason, where the line landed), never its duration - seconds is only printed."""
    t0 = time.monotonic()
    try:
        p = subprocess.run(  # wallclock: guard 60 s only ends a FIFO open that never returns; the verdict is the outcome
            argv, env=e.env_for(C_NIGHT), capture_output=True, text=True, timeout=secs, stdin=subprocess.DEVNULL)
        return p.returncode, p.stdout + p.stderr, time.monotonic() - t0
    except subprocess.TimeoutExpired:
        return "hang", "", time.monotonic() - t0


def safeio_cases():
    gate = [sys.executable, "-I", "-B", SCRIPT, "gate", "--no-fire"]
    e = CEnv()
    try:   # read_jsonl: the 10-min gate tick reads runs.jsonl under the store lock
        os.makedirs(e.rec)
        os.mkfifo(os.path.join(e.rec, "runs.jsonl"))
        rc, out, took = _within(e, gate)
        check("SAFEIO a FIFO at runs.jsonl: the gate tick ends (no hang), refused as not a regular file (read_jsonl)",
              rc == 1 and "not-regular" in out, (rc, round(took, 2), out[-300:]))
    finally:
        e.close()
    e = CEnv()
    try:   # append_jsonl (a): O_NOFOLLOW stops a symlink only - a hard link carried the gate's line out of the record
        os.makedirs(e.rec)
        victim = os.path.join(e.root, "outside.jsonl")
        with open(victim, "w") as fh:
            fh.write("preserve\n")
        os.link(victim, os.path.join(e.rec, "runs.jsonl"))
        rc, out, took = _within(e, gate)
        kept = open(victim).read()
        check("SAFEIO a hard link at runs.jsonl: the gate's append is refused and the file outside the record is unchanged",
              kept == "preserve\n" and rc == 1 and "hard-link" in out, (rc, round(took, 2), out[-300:], kept[:160]))
    finally:
        e.close()
    e = CEnv()
    try:   # append_jsonl (b): a FIFO swapped in at an append target after the read
        os.makedirs(e.rec)
        fifo = os.path.join(e.rec, "choices.jsonl")
        os.mkfifo(fifo)
        rc, out, took = _within(e, [sys.executable, "-I", "-B", "-c", _SAFEIO_CHILD, SCRIPT, "append", fifo])
        check("SAFEIO a FIFO at an append target: append_jsonl returns (no hang), refused as not a regular file",
              rc == 0 and "REFUSED" in out and "not-regular" in out, (rc, round(took, 2), out[-300:]))
        src = os.path.join(e.root, "sources.json")   # load_cfg: the gate reads the sources file before it takes the lock
        os.mkfifo(src)
        rc, out, took = _within(e, [sys.executable, "-I", "-B", "-c", _SAFEIO_CHILD, SCRIPT, "cfg", src])
        check("SAFEIO a FIFO in place of the sources file: load_cfg returns (no hang), refused as not a regular file",
              rc == 0 and "REFUSED" in out and "not-regular" in out, (rc, round(took, 2), out[-300:]))
    finally:
        e.close()


# ---------- SAFEIO FIX1: the pack is the append's owned root (codex r1 M1), no exists() before the checked open
# (gemini r1 2(3)), and a Windows refusal ends the verb in its fail-safe path (ticket S3; forced with _NT = True)
_NT_CHILD = ("import importlib.util, sys\n"
             "from unittest import mock\n"
             "spec = importlib.util.spec_from_file_location('mgrloop_child', sys.argv[1])\n"
             "m = importlib.util.module_from_spec(spec)\n"
             "spec.loader.exec_module(m)\n"
             "with mock.patch.object(m.javis_safe_io, '_NT', True):\n"
             "    sys.exit(m.main(sys.argv[2:]))\n")


def _files_under(top):
    return sorted(os.path.relpath(os.path.join(dp, f), top) for dp, _dn, fn in os.walk(top) for f in fn)


def _link_record_level(e, level):
    """Replace <pack>/<level> with a link to a sibling folder outside the pack that already holds the rest of the record
    path (so guard()'s makedirs creates nothing); returns the sibling."""
    sib = os.path.join(e.root, "sibling")
    below = os.path.relpath(e.rec, os.path.join(e.pack, level))
    os.makedirs(os.path.join(sib, below) if below != os.curdir else sib)
    at = os.path.join(e.pack, level)
    os.makedirs(os.path.dirname(at), exist_ok=True)
    if os.path.isdir(at):
        os.rmdir(at)
    os.symlink(sib, at)
    return sib


def _forced_nt(e, at, args, stdin=""):
    p = subprocess.run(  # wallclock: guard 60 s only ends a hung child; the verdict is its rc, output and the record
        [sys.executable, "-I", "-B", "-c", _NT_CHILD, SCRIPT] + list(args), env=e.env_for(at),
        capture_output=True, text=True, timeout=60, input=stdin)
    return p.returncode, p.stdout + p.stderr


def safeio_fix1_cases(m):
    from unittest import mock
    for level in ("round", os.path.join("round", "learn"), os.path.join("round", "learn", "mgrloop")):
        e = CEnv()
        try:   # M1: append_jsonl through a linked folder below the pack
            sib = _link_record_level(e, level)
            rc, out, took = _within(e, [sys.executable, "-I", "-B", "-c", _SAFEIO_CHILD, SCRIPT, "append",
                                        os.path.join(e.rec, "runs.jsonl")])
            check("SAFEIO-FIX1 M1 a linked <pack>/%s: append_jsonl is refused (link) and nothing is written outside the pack"
                  % level, rc == 0 and "REFUSED" in out and "(link)" in out and _files_under(sib) == [],
                  (rc, round(took, 2), out[-300:], _files_under(sib)))
        finally:
            e.close()
    e = CEnv()
    try:   # M1, the real verb: the 10-min gate tick through a linked round/learn
        sib = _link_record_level(e, os.path.join("round", "learn"))
        rc, out = e.run(C_NIGHT, "gate", "--no-fire")
        jl = [f for f in _files_under(sib) if f.endswith(".jsonl")]   # (.lock: store_locked's own open, not a census major)
        check("SAFEIO-FIX1 M1 the gate tick through a linked <pack>/round/learn ends refused (link), no record line outside",
              rc == 1 and "(link)" in out and jl == [], (rc, out[-300:], _files_under(sib)))
    finally:
        e.close()
    for linked in (False, True):
        e = CEnv()
        try:   # load_cfg reads under the script's own pack: a linked resources folder is refused (control: a real one)
            spec = os.path.join(e.root, "spec")
            os.makedirs(os.path.join(spec, "bin"))
            shutil.copy(SCRIPT, os.path.join(spec, "bin", "javis_mgrloop.py"))
            shutil.copy(os.path.join(BIN, "javis_safe_io.py"), os.path.join(spec, "bin"))
            res = os.path.join(e.root, "sibling-resources") if linked else os.path.join(spec, "resources")
            os.makedirs(res)
            shutil.copy(os.path.join(os.path.dirname(BIN), "resources", "mgrloop_sources.json"), res)
            if linked:
                os.symlink(res, os.path.join(spec, "resources"))
            p = subprocess.run(  # wallclock: guard 60 s only ends a hung child; the verdict is its rc, output and the record
                [sys.executable, "-I", "-B", os.path.join(spec, "bin", "javis_mgrloop.py"), "gate", "--no-fire"],
                env=e.env_for(C_NIGHT), capture_output=True, text=True, timeout=60, stdin=subprocess.DEVNULL)
            out, started_ = p.stdout + p.stderr, [x for x in e.lines("runs.jsonl") if x.get("state") == "started"]
            if linked:
                check("SAFEIO-FIX1 load_cfg: a linked <script pack>/resources is refused (link); the gate starts nothing",
                      p.returncode == 1 and "(link)" in out and started_ == [], (p.returncode, out[-300:], started_))
            else:
                check("SAFEIO-FIX1 load_cfg control: the same specimen pack with a real resources folder starts the night",
                      p.returncode == 0 and len(started_) == 1, (p.returncode, out[-300:], started_))
        finally:
            e.close()
    e = CEnv()
    try:   # gemini 2(3): read_jsonl stats nothing before the checked open; a missing file or folder is still an empty list
        os.makedirs(e.rec)
        e.append_runs([{"state": "observed", "date": C_DATE}])
        outside = os.path.join(e.root, "transcripts", "missing.jsonl")
        paths = [os.path.join(e.rec, "runs.jsonl"), os.path.join(e.rec, "choices.jsonl"),
                 os.path.join(e.rec, "runs", "2001-01-01", "requests.jsonl"), outside]
        with InProc(e), mock.patch("os.path.exists", wraps=os.path.exists) as ex:
            got = [m.read_jsonl(p) for p in paths]
        asked = [c for c in ex.call_args_list if c[0] and c[0][0] in paths]
        check("SAFEIO-FIX1 gemini 2(3) read_jsonl calls no os.path.exists before the checked open",
              asked == [], asked)
        check("SAFEIO-FIX1 a missing record file, record folder or transcript still reads as [] (control: the file present "
              "gives its row)", got == [[{"state": "observed", "date": C_DATE}], [], [], []], got)
        os.symlink(os.path.join(e.root, "gone.jsonl"), os.path.join(e.rec, "choices.jsonl"))
        with InProc(e):
            try:
                res = m.read_jsonl(os.path.join(e.rec, "choices.jsonl"))
            except OSError as ex2:
                res = ex2
        check("SAFEIO-FIX1 a dangling link at a record path is refused (link), not read as an empty record",
              getattr(res, "reason", None) == "link", res)
    finally:
        e.close()
    e = CEnv()
    try:   # S3 Windows: the gate's claim line is refused before cys is called - no fire, no traceback
        rc, out = _forced_nt(e, C_NIGHT, ["gate"])
        check("SAFEIO-FIX1 S3 forced Windows: the gate ends rc 1 'refused', no traceback, no record line, nothing fired",
              rc == 1 and "Traceback" not in out and "(unsupported)" in out and e.lines("runs.jsonl") == []
              and "schedule run-now" not in e.cys_calls(), (rc, out[-400:], e.lines("runs.jsonl"), e.cys_calls()[-200:]))
    finally:
        e.close()
    e = CEnv()
    try:   # S3 Windows: the morning delivery claim is refused before the send - nothing delivered (at-most-once kept)
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        e.finish()
        morning = C_DATE + "T08:00:00+09:00"
        rc, out = _forced_nt(e, morning, ["gate", "--no-fire"])
        claims = [x for x in e.lines("runs.jsonl") if x.get("state") in ("delivering", "delivered", "deliver_failed")]
        check("SAFEIO-FIX1 S3 forced Windows: the morning gate ends rc 1 'refused', no traceback, no claim, nothing sent",
              rc == 1 and "Traceback" not in out and "(unsupported)" in out and claims == []
              and "send --queued --to master" not in e.cys_calls(), (rc, out[-400:], claims, e.cys_calls()[-300:]))
        rc, out = e.run(morning, "gate", "--no-fire")
        check("SAFEIO-FIX1 S3 control: the same morning gate on this platform delivers once",
              rc == 0 and e.cys_calls().count("send --queued --to master") == 1, (rc, out[-300:], e.cys_calls()[-300:]))
    finally:
        e.close()
    e = CEnv()
    try:   # S3 Windows: finish's commit block - the run stays open, nothing committed, the same finish works later
        e.pipeline()
        e.run(C_NIGHT, "read", "--id", C_PAPER)
        rc, out = _forced_nt(e, C_NIGHT, ["finish", "--items", "-"], stdin=json.dumps([c_item()]))
        mans = [f for f in _files_under(e.rec) if os.path.basename(f).startswith("manifest-")]
        done = [x for x in e.lines("runs.jsonl") if x.get("state") == "done"]
        check("SAFEIO-FIX1 S3 forced Windows: finish answers 'FAILED to commit' rc 1, no traceback, no manifest, no done line",
              rc == 1 and "FAILED to commit" in out and "Traceback" not in out and mans == [] and done == [],
              (rc, out[-400:], mans, done))
        rc, out = e.finish()
        check("SAFEIO-FIX1 S3 control: the run stayed open - the same finish on this platform commits it",
              rc == 0 and len([x for x in e.lines("runs.jsonl") if x.get("state") == "done"]) == 1, (rc, out[-300:]))
    finally:
        e.close()


def fix2_cases():
    fix2_t1()
    fix2_t2(load_module())


def fix1_cases():
    fix1_m1()
    sys.addaudithook(_no_network)
    m = load_module()
    fix1_m8(m)
    fix1_c1(m)
    fix1_m5(m)
    fix1_m4(m)
    fix1_m3()
    fix1_m2()
    fix1_m6()
    fix1_m7()
    fix1_m9()


def main():
    if not os.path.exists(SCRIPT):
        print("FAIL script missing: " + SCRIPT)
        sys.exit(1)

    # P1 planted set
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        rcs, out = pipeline_to_rows(e)
        check("P1 pipeline gate/fetch/prescreen rc 0", rcs == (0, 0, 0), (rcs, out[-600:]))
        k = kept_ids(e)
        check("P1 new papers kept", {"2611.25760", "2611.25673"} <= k, k)
        check("P1 revised old paper (new <updated>, old <published>) not new", "2603.01234" not in k, k)
        check("P1 HF date vs arXiv id disagreement -> earlier date -> not new", "2609.04444" not in k, k)
        check("P1 spam cluster dropped", not any(x.startswith("gh:91000") for x in k), k)
        check("P1 seen item returning not new", "2611.11111" not in k, k)
        check("P1 real repo kept", "gh:900001" in k, k)
        check("P1 same description and stars on different days is not spam", {"gh:900011", "gh:900012", "gh:900013"} <= k, k)
        check("P1 HF + arXiv copies of one paper kept once",
              sum(1 for ln in open(os.path.join(e.rec, "runs", DATE, "rows.tsv")) if ln.startswith("2611.25760\t")) == 1)
        rj = json.load(open(os.path.join(e.rec, "runs", DATE, "rows.json"), encoding="utf-8"))
        check("P1 a paper found by two sources keeps both source keys",
              rj.get("2611.25760", {}).get("sources") == ["arxiv_topics", "hf_daily"], rj.get("2611.25760", {}).get("sources"))
        st0 = [r for r in e.lines("runs.jsonl") if r["state"] == "started"]
        check("P1 first run: window starts 7 days back", st0 and st0[0].get("window_start") == "2026-11-14", st0)
        planted = {"2603.01234", "2609.04444", "2611.11111"} | {"gh:%d" % (910000 + i) for i in range(8)}
        check("P1 planted reported as new = 0", len(planted & k) == 0, planted & k)
    finally:
        e.close()

    # P2 finish refusals + control
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        rc, out = e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        check("P2 read of a paper returns its abstract", rc == 0 and "eleven distinct failure types" in out, out[-300:])
        rc, out = e.run(NIGHT, "read", "--run", DATE, "--id", "2611.11111")
        check("P2 read of an item that is not new tonight is refused", rc == 1 and "not in tonight" in out
              and "Traceback" not in out, out[-300:])
        bad_quote = dict(GOOD_ITEM, quote="nine distinct failure types explain all false completion claims")
        write_items(e, [bad_quote])
        rc, out = finish(e, NIGHT)
        check("P2 quote not in the read text -> refused", rc == 1 and "not found word for word" in out
              and "Traceback" not in out, out[-300:])
        title_only = dict(GOOD_ITEM, id="2611.30003", quote=TITLE_C)   # the title IS inside the abstract here
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.30003")
        write_items(e, [title_only])
        rc, out = finish(e, NIGHT)
        check("P2 title-only quote -> refused", rc == 1 and "is the title" in out and "Traceback" not in out, out[-300:])
        unread = dict(GOOD_ITEM, id="gh:900001", quote="runs a trial merge of every parallel agent branch before integration")
        write_items(e, [unread])
        rc, out = finish(e, NIGHT)
        check("P2 item never read -> refused", rc == 1 and "was never read" in out, out[-300:])
        seen = dict(GOOD_ITEM, id="2611.11111", quote="Seen before.")
        write_items(e, [seen])
        rc, out = finish(e, NIGHT)
        check("P2 seen id -> refused", rc == 1 and "not new tonight" in out, out[-300:])
        six = [dict(GOOD_ITEM) for _ in range(6)]
        write_items(e, six)
        rc, out = finish(e, NIGHT)
        check("P2 six items -> refused (cap 5)", rc == 1 and "the cap is 5" in out, out[-300:])
        write_items(e, [GOOD_ITEM, dict(GOOD_ITEM)])
        rc, out = finish(e, NIGHT)
        check("P2 the same id twice -> refused", rc == 1 and "proposed twice" in out, out[-300:])
        write_items(e, [dict(GOOD_ITEM, quote="eleven distinct failure types")])
        rc, out = finish(e, NIGHT)
        check("P2 a key sentence under 8 words -> refused", rc == 1 and "shorter than 8 words" in out, out[-300:])
        missing = dict(GOOD_ITEM, why_not="")
        write_items(e, [missing])
        rc, out = finish(e, NIGHT)
        check("P2 empty 'why it may not apply' -> refused", rc == 1 and "empty field(s) why_not" in out, out[-300:])
        check("P2 no terminal line written by refusals",
              not [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed")])
        e.run(NIGHT, "read", "--run", DATE, "--id", "gh:900001")
        write_items(e, [GOOD_ITEM, unread])
        rc, out = finish(e, NIGHT, "--check")
        check("P2 finish --check on good items: CHECK OK, nothing written", rc == 0 and "CHECK OK" in out
              and not [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed")]
              and not os.path.exists(os.path.join(e.rec, "runs", DATE, "report.md")), out[-300:])
        write_items(e, [dict(GOOD_ITEM, why_not="")])
        rc, out = finish(e, NIGHT, "--check")
        check("P2 finish --check on a bad item: refused, nothing written", rc == 1 and "why_not" in out
              and not [r for r in e.lines("runs.jsonl") if r.get("state") in ("done", "empty", "failed")], out[-300:])
        write_items(e, [GOOD_ITEM, unread])
        rc, out = finish(e, NIGHT)
        check("P2 two good items -> done", rc == 0, out[-400:])
        check("P2 false-quote control reported 0", "control 0" in out, out[-400:])
        term = [r for r in e.lines("runs.jsonl") if r.get("state") == "done"]
        check("P2 done line written once", len(term) == 1 and term[0].get("items_reported") == 2, term)
        rep = os.path.join(e.rec, "runs", DATE, "report.md")
        body = open(rep, encoding="utf-8").read() if os.path.exists(rep) else ""
        for f in ("What:", "Where it applies:", "How it helps:", "Cost to try:", "Confidence:", "Key sentence",
                  "Why it may not apply here:"):
            check("P2 report has field " + f, f in body)
        seen_ids = {r["id"] for r in e.lines("seen.jsonl")}
        check("P2 every new row is now seen (not only the reported)", set(ALL_NEW) <= seen_ids,
              seen_ids)
        rc, out = finish(e, NIGHT)
        check("P2 second finish on a finished run refused", rc == 1 and "already has its terminal line" in out, out[-200:])
    finally:
        e.close()

    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        rp = os.path.join(e.rec, "runs", DATE, "rows.json")
        rj = json.load(open(rp, encoding="utf-8"))
        rj["2611.25760"]["published"] = "2026-11-01"      # a row whose date was altered after the pre-screen
        json.dump(rj, open(rp, "w", encoding="utf-8"))
        write_items(e, [GOOD_ITEM])
        rc, out = finish(e, NIGHT)
        check("P2 finish re-checks the published date itself", rc == 1 and "before the window" in out, out[-300:])
    finally:
        e.close()

    # P3 states
    e = Env()
    try:
        # empty: sources answer, nothing new
        e.seed_seen(ALL_NEW + ["2611.11111"])
        pipeline_to_rows(e)
        write_items(e, [])
        rc, out = finish(e, NIGHT)
        st = [r["state"] for r in e.lines("runs.jsonl")]
        check("P3 empty run -> state empty", rc == 0 and st[-1] == "empty", (st, out[-300:]))
    finally:
        e.close()
    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        rc, out = e.run(NIGHT, "fetch", "--run", DATE, extra={"MGRLOOP_FROZEN_DIR": os.path.join(e.root, "nofrozen")})
        e.run(NIGHT, "prescreen", "--run", DATE)
        write_items(e, [])
        rc, out = finish(e, NIGHT)
        st = [r for r in e.lines("runs.jsonl") if r["state"] == "failed"]
        check("P3 no source answered -> failed (network)", st and st[-1].get("reason") == "network", (st, out[-300:]))
    finally:
        e.close()
    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        e.run("2026-11-21T01:40:00+09:00", "gate", "--no-fire")
        st = [r["state"] for r in e.lines("runs.jsonl")]
        check("P3 no failure before start + 1800 s + grace", "failed" not in st, st)
        e.run("2026-11-21T01:46:00+09:00", "gate", "--no-fire")
        f = [r for r in e.lines("runs.jsonl") if r["state"] == "failed"]
        check("P3 started, no finish by +1800 s + grace -> failed (no finish)", f and f[-1].get("reason") == "no finish", f)
    finally:
        e.close()
    e = Env()
    try:
        e.append_runs([{"date": "2026-11-17", "state": "done", "t": "2026-11-17T01:30:00+09:00", "items_reported": 0}])
        e.run("2026-11-21T07:30:00+09:00", "gate", "--no-fire")
        rows = e.lines("runs.jsonl")
        miss = {r["date"]: r.get("reason") for r in rows if r["state"] == "missed"}
        check("P3 backfill: 11-18..11-20 missed (no gate tick)",
              all(miss.get(d) == "no gate tick" for d in ("2026-11-18", "2026-11-19", "2026-11-20")), miss)
        check("P3 today after the window with no start -> missed (not awake in window)",
              miss.get("2026-11-21") == "not awake in window", miss)
        check("P3 no start outside the window", not [r for r in rows if r["state"] == "started"], rows)
        e.run("2026-11-21T07:40:00+09:00", "gate", "--no-fire")
        check("P3 backfill is written once", len([r for r in e.lines("runs.jsonl") if r["state"] == "missed"]) == 4)
    finally:
        e.close()
    e = Env()
    try:
        rc, out = e.run(NIGHT, "gate", extra={"MOCK_CYS_RUNNOW_RC": "1"})
        f = [r for r in e.lines("runs.jsonl") if r["state"] == "failed"]
        check("P3 run-now refused (kill-switch) -> failed (fire refused)",
              f and f[-1].get("reason", "").startswith("fire refused"), (f, out[-300:]))
        e2 = Env()
        e2.run(NIGHT, "gate")
        check("P3 gate fires the run through cys schedule run-now", "schedule run-now mgrloop-run" in e2.cys_calls(),
              e2.cys_calls()[-300:])
        e2.close()
    finally:
        e.close()

    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        rc, out = finish(e, NIGHT, "--fail", "quota")
        f = [r for r in e.lines("runs.jsonl") if r["state"] == "failed"]
        check("P3 finish --fail records failed with its reason", rc == 0 and f and f[-1].get("reason") == "quota", (f, out[-200:]))
        check("P3 a failed run writes no report", not os.path.exists(os.path.join(e.rec, "runs", DATE, "report.md")))
        rc, out = e.run(NIGHT, "finish", "--run", "2026-11-19")
        check("P3 finish without a started line is refused", rc == 1 and "no started line" in out, out[-200:])
    finally:
        e.close()
    for label, at in (("before the window (00:30)", "2026-11-21T00:30:00+09:00"), ("first tick ever at noon", "2026-11-21T12:00:00+09:00")):
        e = Env()
        try:
            e.run(at, "gate", "--no-fire")
            check("P3 no run starts %s" % label, not [r for r in e.lines("runs.jsonl") if r["state"] == "started"], e.lines("runs.jsonl"))
        finally:
            e.close()

    # P4 delivery: empty / failed send nothing; pointer only at the morning hour, once
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        finish(e, "2026-11-21T01:25:00+09:00")
        open(e.log, "w").close()
        e.run("2026-11-21T07:50:00+09:00", "gate", "--no-fire")
        check("P4 no pointer before the morning hour", "send" not in e.cys_calls(), e.cys_calls())
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        calls = e.cys_calls()
        check("P4 pointer at the morning hour, queued to master",
              calls.count("send --queued --to master") == 1 and "[mgrloop] 2026-11-21" in calls, calls[-400:])
        e.run("2026-11-21T08:10:00+09:00", "gate", "--no-fire")
        check("P4 pointer sent once", e.cys_calls().count("send --queued --to master") == 1)
        check("P4 delivered line recorded", [r for r in e.lines("runs.jsonl") if r["state"] == "delivered"])
    finally:
        e.close()
    e = Env()
    try:
        e.seed_seen(ALL_NEW + ["2611.11111"])
        pipeline_to_rows(e)
        write_items(e, [])
        finish(e, NIGHT)
        open(e.log, "w").close()
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        check("P4 empty run sends nothing", "send" not in e.cys_calls(), e.cys_calls())
    finally:
        e.close()
    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        open(e.log, "w").close()
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        check("P4 failed run (no finish) sends nothing", "send" not in e.cys_calls(), e.cys_calls())
    finally:
        e.close()

    # P4b a night with new rows whose agent proposes NOTHING is state "empty" (not done), writes no report, still marks the rows
    # seen, and sends nothing (gemini r1 minor 1: finish decided done / empty from rows.tsv, not from the proposed items);
    # a report is not "no-answer" on its own day
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        rows_before = kept_ids(e)
        write_items(e, [])
        rc, out = finish(e, NIGHT)
        fin = [r for r in e.lines("runs.jsonl") if r["state"] in ("done", "empty")]
        check("P4b new rows but 0 proposed -> state empty", rc == 0 and rows_before and fin and fin[-1]["state"] == "empty"
              and fin[-1].get("items_reported") == 0, (fin, out[-300:]))
        check("P4b an empty night writes no report and no options",
              not os.path.exists(os.path.join(e.rec, "runs", DATE, "report.md"))
              and not os.path.exists(os.path.join(e.rec, "runs", DATE, "options.json")))
        check("P4b an empty night still marks its rows seen", rows_before and rows_before <= {x["id"] for x in e.lines("seen.jsonl")})
        open(e.log, "w").close()
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        check("P4b a night that proposed nothing sends nothing", "send" not in e.cys_calls(), e.cys_calls())
    finally:
        e.close()
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        finish(e, NIGHT)
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        e.run("2026-11-27T08:00:00+09:00", "gate", "--no-fire")
        check("P4b no 'no-answer' before 7 days have passed",
              not [c for c in e.lines("choices.jsonl") if c.get("state") == "no-answer"], e.lines("choices.jsonl"))
    finally:
        e.close()
    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        rc, out = finish(e, NIGHT, "--fail", "quota", "--check")
        check("P4b finish --check --fail writes nothing", not [r for r in e.lines("runs.jsonl") if r["state"] == "failed"],
              (e.lines("runs.jsonl"), out[-200:]))
    finally:
        e.close()

    # P4c the false-quote control is live: with a quote check that says "found" to everything, finish refuses
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        spec = tempfile.mkdtemp(prefix="mgrloop-ctl-")
        os.makedirs(os.path.join(spec, "bin"))
        shutil.copytree(os.path.join(os.path.dirname(BIN), "resources"), os.path.join(spec, "resources"))
        src = open(SCRIPT, encoding="utf-8").read()
        broken = src.replace("    return norm(quote).lower() in norm(text).lower()", "    return True")
        check("P4c specimen: the quote check was really replaced", broken != src)
        open(os.path.join(spec, "bin", "javis_mgrloop.py"), "w", encoding="utf-8").write(broken)
        shutil.copy(os.path.join(BIN, "javis_safe_io.py"), os.path.join(spec, "bin"))   # the pack sibling the script imports
        env = dict(os.environ, CYS_PACK_DIR=e.pack, MGRLOOP_NOW=NIGHT, MGRLOOP_FROZEN_DIR=e.frozen,
                   PATH=e.bin + os.pathsep + os.environ.get("PATH", ""), MOCK_CYS_LOG=e.log)
        env.pop("CYS_SURFACE_ID", None)
        pr = subprocess.run([sys.executable, "-I", "-B", os.path.join(spec, "bin", "javis_mgrloop.py"), "finish", "--run", DATE,
                             "--items", "-"], env=env, capture_output=True, text=True, timeout=60, input=json.dumps(e.items))
        check("P4c a broken quote check is caught by the false-quote control", pr.returncode == 1
              and "false-quote control matched" in pr.stdout and not [r for r in e.lines("runs.jsonl") if r["state"] == "done"],
              (pr.returncode, pr.stdout[-300:]))
        shutil.rmtree(spec, ignore_errors=True)
    finally:
        e.close()

    # P5 writes only in the record folder
    e = Env()
    try:
        def listing():
            out = {}
            for dp, dn, fn in os.walk(e.root):
                for f in fn:
                    p = os.path.join(dp, f)
                    st = os.stat(p)
                    out[p] = (st.st_size, st.st_mtime_ns)
            return out
        e.seed_seen(["2611.11111"])
        before = listing()
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        finish(e, NIGHT)
        e.run("2026-11-21T08:00:00+09:00", "gate", "--no-fire")
        after = listing()
        changed = [p for p in after if before.get(p) != after[p]] + [p for p in before if p not in after]
        allowed = (e.rec + os.sep, e.log)
        outside = [p for p in changed if not (p.startswith(e.rec + os.sep) or p == e.log or p.startswith(e.root + "/frozen"))]
        # the agent's items go to finish on standard input: this test writes no file of its own
        check("P5 writes only inside the record folder", not outside, outside)
        check("P5 something was written in the record folder", any(p.startswith(e.rec + os.sep) for p in changed))
    finally:
        e.close()

    e = Env()
    try:
        e.run(NIGHT, "gate", "--no-fire")
        rc, out = e.run(NIGHT, "fetch", "--run", "../../../../escape-x")
        esc = [os.path.join(dp, x) for dp, dn, fn in os.walk(e.root) for x in dn + fn if "escape-x" in x]
        check("P5 a run name that climbs out of the record folder is refused, nothing written",
              rc != 0 and "refused: write outside the record folder" in out and not esc, (rc, out[-300:], esc))
    finally:
        e.close()

    # P6 privacy
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        rc, out = e.run(NIGHT, "privacy-scan", "--run", DATE)
        check("P6 clean requests pass the scan", rc == 0, out[-300:])
        reqs = e.lines(os.path.join("runs", DATE, "requests.jsonl"))
        check("P6 every request is logged with its headers", reqs and all("headers" in r and "url" in r for r in reqs), reqs[:1])
        check("P6 only the three publishers' hosts",
              all(r["url"].split("/")[2] in ("export.arxiv.org", "huggingface.co", "api.github.com") for r in reqs), reqs)
        check("P6 https only", all(r["url"].startswith("https://") for r in reqs))
        ua = {r["headers"].get("User-Agent", "") for r in reqs}
        check("P6 one generic client name, no contact address", len(ua) == 1 and "@" not in "".join(ua) and "http" not in "".join(ua), ua)
        plant = os.path.join(e.rec, "runs", DATE, "requests.jsonl")
        home = os.path.expanduser("~")
        with open(plant, "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"url": "https://api.github.com/search/repositories?q=%s" % home.replace("/", "%2F"),
                                 "headers": {"User-Agent": "x"}, "status": 200}) + "\n")
        rc, out = e.run(NIGHT, "privacy-scan", "--run", DATE)
        check("P6 planted home path in a URL caught (url-encoded)", rc != 0, out[-300:])
        e4 = Env()
        e4.seed_seen(["2611.11111"])
        pipeline_to_rows(e4)
        with open(os.path.join(e4.rec, "runs", DATE, "requests.jsonl"), "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"url": "https://huggingface.co/api/daily_papers?date=2026-11-20",
                                 "headers": {"User-Agent": "loop", "X-Client-Host": "buildbox"}, "status": 200}) + "\n")
        rc, out = e4.run(NIGHT, "privacy-scan", "--run", DATE)
        check("P6 a header outside the two allowed ones is caught", rc == 1 and "header not allowed" in out, out[-300:])
        e4.close()
        e6 = Env()
        e6.seed_seen(["2611.11111"])
        pipeline_to_rows(e6)
        with open(os.path.join(e6.rec, "runs", DATE, "requests.jsonl"), "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"url": "https://api.github.com/search/repositories?q=agents+someone%40example.org",
                                 "headers": {"User-Agent": "loop", "Accept": "application/json"}, "status": 200}) + "\n")
        rc, out = e6.run(NIGHT, "privacy-scan", "--run", DATE)
        check("P6 a mail address inside a URL is caught (url-encoded)", rc == 1 and "mail address" in out, out[-300:])
        e6.close()
        for label, bad_url in (("foreign host", "https://example.org/api?q=agents"),
                               ("plain http", "http://export.arxiv.org/api/query?search_query=agents")):
            spec = tempfile.mkdtemp(prefix="mgrloop-spec-")
            os.makedirs(os.path.join(spec, "bin"))
            os.makedirs(os.path.join(spec, "resources"))
            shutil.copy(SCRIPT, os.path.join(spec, "bin", "javis_mgrloop.py"))
            shutil.copy(os.path.join(BIN, "javis_safe_io.py"), os.path.join(spec, "bin"))   # the pack sibling the script imports
            cfg = json.load(open(os.path.join(os.path.dirname(BIN), "resources", "mgrloop_sources.json"), encoding="utf-8"))
            cfg["calls"] = [{"key": "arxiv_topics", "kind": "arxiv", "accept": "application/atom+xml", "url": bad_url}]
            json.dump(cfg, open(os.path.join(spec, "resources", "mgrloop_sources.json"), "w"))
            e5 = Env()
            e5.run(NIGHT, "gate", "--no-fire")
            env = dict(os.environ, CYS_PACK_DIR=e5.pack, MGRLOOP_NOW=NIGHT, MGRLOOP_FROZEN_DIR=e5.frozen)
            pr = subprocess.run([sys.executable, "-I", "-B", os.path.join(spec, "bin", "javis_mgrloop.py"), "fetch", "--run", DATE],
                                env=env, capture_output=True, text=True, timeout=60)
            logged = e5.lines(os.path.join("runs", DATE, "requests.jsonl"))
            check("P6 a source on a %s is refused before any request" % label,
                  pr.returncode != 0 and "not an allowed https publisher host" in pr.stdout + pr.stderr and not logged,
                  (pr.returncode, (pr.stdout + pr.stderr)[-200:], logged))
            e5.close()
            shutil.rmtree(spec, ignore_errors=True)
        e3 = Env()
        e3.seed_seen(["2611.11111"])
        pipeline_to_rows(e3)
        with open(os.path.join(e3.rec, "runs", DATE, "requests.jsonl"), "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"url": "https://huggingface.co/api/daily_papers?date=2026-11-20",
                                 "headers": {"User-Agent": "loop", "From": "someone@example.com"}, "status": 200}) + "\n")
        e3.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e3, [GOOD_ITEM])
        rc, out = finish(e3, NIGHT)
        f = [r for r in e3.lines("runs.jsonl") if r["state"] in ("done", "failed")]
        check("P6 planted mail address in a header -> finish ends the run failed (privacy)",
              f and f[-1]["state"] == "failed" and f[-1].get("reason") == "privacy", (f, out[-300:]))
        e3.close()
    finally:
        e.close()

    # P7 caps
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        reqs = e.lines(os.path.join("runs", DATE, "requests.jsonl"))
        check("P7 fetch calls within the fixed list (<= 5 before deep reads)", 0 < len(reqs) <= 5, len(reqs))
        frozen_more = os.path.join(e.frozen, "frozen.json")
        m = json.load(open(frozen_more))
        for i in range(4):
            m["readme:lab/r%d" % i] = "readme.md"
        json.dump(m, open(frozen_more, "w"))
        rcs = []
        for rid in ("gh:900001", "gh:900002", "gh:900003", "gh:900004"):
            rc, out = e.run(NIGHT, "read", "--run", DATE, "--id", rid)
            rcs.append(rc)
        deep = [r for r in e.lines(os.path.join("runs", DATE, "requests.jsonl")) if "/readme" in r["url"]]
        check("P7 deep reads stop at 3", len(deep) == 3, len(deep))
        check("P7 the 4th deep read is refused, the first 3 succeed", rcs == [0, 0, 0, 1] or (rcs[:3] == [0, 0, 0] and rcs[3] != 0), rcs)
        rc, out = e.run(NIGHT, "read", "--run", DATE, "--id", "gh:900001")
        check("P7 re-reading an item already read makes no new request",
              len([r for r in e.lines(os.path.join("runs", DATE, "requests.jsonl")) if "/readme" in r["url"]]) == 3 and rc == 0)
    finally:
        e.close()

    # P8 freeze
    e = Env()
    try:
        e.append_runs([{"date": d, "state": "failed", "reason": "no finish", "t": d + "T03:00:00+09:00"}
                       for d in ("2026-11-18", "2026-11-19", "2026-11-20")])
        open(e.log, "w").close()
        e.run(NIGHT, "gate")
        rows = e.lines("runs.jsonl")
        check("P8 three same-cause nights -> frozen", any(r["state"] == "frozen" for r in rows), rows[-2:])
        check("P8 no run started while frozen", not any(r["state"] == "started" for r in rows))
        check("P8 frozen sends one line", e.cys_calls().count("send --queued --to master") == 1, e.cys_calls())
        e.run("2026-11-21T01:20:00+09:00", "gate")
        check("P8 the freeze line is not repeated", e.cys_calls().count("send --queued --to master") == 1)
        e.run("2026-11-21T01:25:00+09:00", "unfreeze", "--by", "head")
        e.run("2026-11-21T01:30:00+09:00", "gate", "--no-fire")
        check("P8 after unfreeze a run starts", any(r["state"] == "started" for r in e.lines("runs.jsonl")))
    finally:
        e.close()

    e = Env()
    try:
        e.append_runs([{"date": d, "state": "missed", "reason": "no gate tick", "t": d + "T09:00:00+09:00"}
                       for d in ("2026-11-18", "2026-11-19", "2026-11-20")])
        e.run(NIGHT, "gate", "--no-fire")
        rows = e.lines("runs.jsonl")
        check("P8 a machine that was off three nights (no gate tick) is not frozen",
              not any(r["state"] == "frozen" for r in rows) and any(r["state"] == "started" for r in rows), rows[-2:])
    finally:
        e.close()

    # P9 agent / model / tokens read from a transcript
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        tr = os.path.join(e.root, "t.jsonl")
        with open(tr, "w") as fh:
            for mid, (i, cc, o) in (("m1", (10, 30000, 500)), ("m1", (10, 30000, 500)), ("m2", (5, 20000, 700))):
                fh.write(json.dumps({"type": "assistant", "message": {"id": mid, "model": "claude-test-model",
                         "usage": {"input_tokens": i, "cache_creation_input_tokens": cc, "output_tokens": o,
                                   "cache_read_input_tokens": 99999}}}) + "\n")
        rc, out = finish(e, NIGHT, "--usage-from", tr)
        d = [r for r in e.lines("runs.jsonl") if r["state"] == "done"]
        check("P9 model read from the transcript", d and d[-1].get("model") == "claude-test-model", d)
        check("P9 agent read from the transcript shape", d and d[-1].get("agent") == "claude", d)
        check("P9 newly processed tokens = input + cache creation + output, deduped by message id",
              d and d[-1].get("tokens_new") == 10 + 30000 + 500 + 5 + 20000 + 700, d)
        rep = open(os.path.join(e.rec, "runs", DATE, "report.md"), encoding="utf-8").read()
        check("P9 report states the soft token stop", "soft stop" in rep, rep[:400])
    finally:
        e.close()

    # P10 question + choice
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        e.run(NIGHT, "read", "--run", DATE, "--id", "gh:900001")
        write_items(e, [GOOD_ITEM, dict(GOOD_ITEM, id="gh:900001",
                                        quote="runs a trial merge of every parallel agent branch before integration")])
        finish(e, NIGHT)
        rep = open(os.path.join(e.rec, "runs", DATE, "report.md"), encoding="utf-8").read()
        check("P10 options: 2 items + none + later", "4)" in rep and "5)" not in rep.split("QUESTION", 1)[-1], rep[-500:])
        rc, out = e.run("2026-11-21T09:00:00+09:00", "choice", "--date", DATE, "--answer", "1, 4")
        ch = e.lines("choices.jsonl")
        check("P10 owner's numbers recorded raw and parsed", rc == 0 and ch and ch[-1].get("options") == [1, 4]
              and ch[-1].get("answer_raw") == "1, 4", (ch, out[-200:]))
        rc, out = e.run("2026-11-21T09:00:00+09:00", "choice", "--date", DATE, "--answer", "9")
        check("P10 an option number that does not exist is refused", rc != 0, out[-200:])
        e.run("2026-11-28T08:10:00+09:00", "gate", "--no-fire")
        check("P10 no 'no-answer' for an answered report",
              not [c for c in e.lines("choices.jsonl") if c.get("state") == "no-answer"])
    finally:
        e.close()
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        finish(e, NIGHT)
        e.run("2026-11-28T08:10:00+09:00", "gate", "--no-fire")
        check("P10 unanswered for 7 days -> no-answer recorded",
              [c for c in e.lines("choices.jsonl") if c.get("state") == "no-answer" and c.get("report_date") == DATE])
    finally:
        e.close()

    # P11 window: the last run minus the announce lag (a paper is announced days after its published date)
    e = Env()
    try:
        arxiv2 = ("<?xml version='1.0' encoding='UTF-8'?><feed xmlns='http://www.w3.org/2005/Atom'>"
                  + atom_entry("2611.20015", "v1", "2026-11-15", "2026-11-15", "Just before the window", "Published before the window start.")
                  + atom_entry("2611.20017", "v1", "2026-11-17", "2026-11-17", "Announced late", "Published before the last run, announced after it.")
                  + "</feed>")
        make_frozen(e.root, arxiv=arxiv2, hf="[]", gh=json.dumps({"items": []}))
        e.append_runs([{"date": "2026-11-20", "state": "started", "t": "2026-11-20T01:10:00+09:00", "window_start": "2026-11-13"},
                       {"date": "2026-11-20", "state": "empty", "t": "2026-11-20T01:20:00+09:00", "items_reported": 0}])
        pipeline_to_rows(e)
        st = [r for r in e.lines("runs.jsonl") if r["state"] == "started" and r["date"] == DATE]
        check("P11 window start = last finished run (11-20) minus the 4-day announce lag", st and st[0].get("window_start") == "2026-11-16", st)
        k = kept_ids(e)
        check("P11 a paper published before the last run but announced after it is new", "2611.20017" in k, k)
        check("P11 a paper published before the window is not new", "2611.20015" not in k, k)
    finally:
        e.close()

    # P12 "change the loop" is offered only after 14 reports in which no item was chosen - as ONE option
    e = Env()
    try:
        e.append_runs([{"date": "2026-11-%02d" % d, "state": "done", "t": "2026-11-%02dT01:30:00+09:00" % d, "items_reported": 1}
                       for d in range(7, 21)])
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        write_items(e, [GOOD_ITEM])
        finish(e, NIGHT)
        opts = json.load(open(os.path.join(e.rec, "runs", DATE, "options.json")))
        check("P12 14 reports with no item chosen -> one 'change the loop' option", [o["kind"] for o in opts] == ["item", "none", "later", "change"], opts)
    finally:
        e.close()

    # P13 the agent writes NO file: it hands its items to finish on standard input, and finish is the ONLY writer of the
    # report and the record - a run whose agent has no write tool still produces the report (RULING-S1-MGRLOOP-01 point 3)
    e = Env()
    try:
        e.seed_seen(["2611.11111"])
        pipeline_to_rows(e)
        e.run(NIGHT, "read", "--run", DATE, "--id", "2611.25760")
        rdir = os.path.join(e.rec, "runs", DATE)
        rc, out = e.run(NIGHT, "finish", "--run", DATE)
        check("P13 finish without --items is refused and names standard input (--items -)", rc == 1 and "--items -" in out
              and not [r for r in e.lines("runs.jsonl") if r["state"] in ("done", "empty")], (rc, out[-300:]))
        rc, out = e.run(NIGHT, "finish", "--run", DATE, "--items", "-", "--check", stdin=json.dumps([GOOD_ITEM]))
        check("P13 --check with the items on standard input passes and writes nothing", rc == 0 and "CHECK OK" in out
              and not os.path.exists(os.path.join(rdir, "items.json")) and not os.path.exists(os.path.join(rdir, "report.md")),
              (rc, out[-300:]))
        rc, out = e.run(NIGHT, "finish", "--run", DATE, "--items", "-", stdin=json.dumps([GOOD_ITEM]))
        check("P13 a run whose agent wrote no file produces the report", rc == 0 and os.path.exists(os.path.join(rdir, "report.md"))
              and [r for r in e.lines("runs.jsonl") if r["state"] == "done"], (rc, out[-300:]))
        ij = os.path.join(rdir, "items.json")
        check("P13 finish itself writes the accepted items into the record", os.path.exists(ij)
              and json.load(open(ij, encoding="utf-8")) == [GOOD_ITEM])
    finally:
        e.close()
    brief = open(os.path.join(os.path.dirname(BIN), "resources", "mgrloop_brief.md"), encoding="utf-8").read()
    check("P13 the brief asks the agent to write no file and hands the items on standard input",
          "progress.md" not in brief and "items.json" not in brief and "write any file except" not in brief
          and "finish --items -" in brief)

    # P14 'budget': the loop's OWN read-only verb for the brief's BUDGET line - the run group gets no cys verb, so the agent
    # never calls cys status itself (head's ruling on the open point of RULING-S1-MGRLOOP-01)
    e = Env()
    try:
        cfgdir = os.path.join(e.root, "cfg")
        os.makedirs(os.path.join(cfgdir, "projects", "-p"))
        with open(os.path.join(cfgdir, "projects", "-p", "sess-1.jsonl"), "w") as fh:
            for mid, (i, cc, o) in (("m1", (10, 30000, 500)), ("m1", (10, 30000, 500)), ("m2", (5, 20000, 700))):
                fh.write(json.dumps({"type": "assistant", "message": {"id": mid, "model": "claude-test-model",
                         "usage": {"input_tokens": i, "cache_creation_input_tokens": cc, "output_tokens": o,
                                   "cache_read_input_tokens": 99999}}}) + "\n")
        st = os.path.join(e.root, "status.json")
        with open(st, "w") as fh:
            json.dump({"surfaces": [{"surface_id": 77, "registered_session_id": "sess-1", "agent": "claude",
                                     "usage": {"agent": "claude"}}]}, fh)

        def snap():
            out = {}
            for dp, dn, fn in os.walk(e.root):
                for f in fn:
                    q = os.path.join(dp, f)
                    if q != e.log:
                        out[q] = (os.stat(q).st_size, os.stat(q).st_mtime_ns)
            return out
        before = snap()
        rc, out = e.run(NIGHT, "budget", extra={"CYS_SURFACE_ID": "surface:77", "CLAUDE_CONFIG_DIR": cfgdir, "MOCK_CYS_STATUS": st})
        check("P14 budget prints ONE number: the newly processed tokens of the run's own seat",
              rc == 0 and out.strip() == str(10 + 30000 + 500 + 5 + 20000 + 700), (rc, out[-300:]))
        check("P14 budget writes nothing", snap() == before)
        rc, out = e.run(NIGHT, "budget", extra={"CYS_SURFACE_ID": ""})
        check("P14 budget without a seat prints unknown, rc 0", rc == 0 and out.strip() == "unknown", (rc, out[-300:]))
    finally:
        e.close()
    check("P14 the brief's BUDGET line calls the loop's own verb and no cys command", "L budget" in brief and "cys status" not in brief)

    fix1_cases()
    fix2_cases()
    safeio_cases()
    safeio_fix1_cases(load_module())

    if FAILS:
        print("FAILED %d: %s" % (len(FAILS), ", ".join(FAILS)))
        sys.exit(1)
    print("MGRLOOP-OK")


if __name__ == "__main__":
    main()
