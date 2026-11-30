#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_mgrloop.py - the nightly research loop (S1-MGRLOOP, unit 21). It FINDS and PROPOSES; it never changes anything.

One night, in order (the run's checklist is resources/mgrloop_brief.md):
  gate        every 10 min (interval job): backfills missed / failed nights, freezes after 3 same-cause nights,
              starts tonight's run inside the run window (cys schedule run-now mgrloop-run), records unanswered
              reports, and delivers ONE pointer line to the head at the morning hour - never before the run finished,
              never for an empty or failed run.
  fetch       the fixed public calls of resources/mgrloop_sources.json (publishers' own hosts, https, no redirect
              followed, paced, a generic client name; every request is logged with its headers).
  prescreen   parse to compact rows; drop seen ids, old items (arXiv <published>, never <updated>), spam clusters;
              an HF / arXiv date disagreement takes the earlier date. Lost or damaged history that the committed
              manifests cannot rebuild is a refusal (history error), never an empty seen list.
  read        the agent reads an item before it may propose it: a paper's abstract, a repository's README (<= 3 per run).
              The agent writes NO file (the run seat has no write tool): it hands its items to finish on standard input.
  finish      the independent judge (code, not the agent): <= 5 items, every field filled, each item new tonight and
              READ, its key sentence found word for word in what was read (not the title), a false-quote control at 0,
              nothing of the install in any request. Then the items, the report, the seen list, and ONE terminal record
              line - finish is the ONLY writer of the report and the record. The run counts as finished only when its
              manifest (written LAST) exists: a failed write before it commits nothing and consumes no item.
  budget      read-only: ONE number, the run seat's newly processed tokens so far (the brief's BUDGET line) - the tool
              reads the usage itself, so the run seat needs no cys verb. Writes nothing.
  choice      the head records the owner's typed numbers. unfreeze: the head lifts a freeze.
Record: <pack>/round/learn/mgrloop/ (runs.jsonl, seen.jsonl, choices.jsonl, runs/<date>/...). Append-only. Every write
is refused outside that folder. gate, finish, choice and unfreeze decide under ONE lock (<record>/.lock); a start and
a pointer are claimed in runs.jsonl before cys is called. Sealed tests: bin/tests/test_mgrloop.py.
Exit: 0 ok (a terminal line may say failed), 1 refused / problem found (nothing written), 2 usage.
"""
import argparse
import contextlib
import datetime as dt
import getpass
import json
import os
import re
import socket
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 layer 4: the sibling import below writes no __pycache__, whatever the caller's env
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

PACK_DIR_ENV_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")
HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:                 # python3 -I leaves the script's own folder off sys.path; the helper is a pack sibling
    sys.path.insert(0, HERE)
import javis_safe_io  # noqa: E402 - the one checked way to read / append a file another process could have planted
SOURCES = os.path.join(os.path.dirname(HERE), "resources", "mgrloop_sources.json")
SOURCES_ROOT = os.path.dirname(HERE)     # the pack holding this script: the stable root its sources file is read under
# read_regular cap, size measured on this machine 2026-11-25 (stat only, nothing opened): the sources file is 2420 bytes
#   (resources/mgrloop_sources.json at 766ca103; no installed copy in any of the 17 packs under ~/.cys) -> the 1 MiB floor.
#   read_jsonl streams through open_regular instead (no whole-file load): besides the record it reads Claude Code session
#   transcripts (usage_from_transcript), the largest of 1841 here 294535319 bytes (280.9 MiB). No caller has a time budget,
#   so no deadline is passed.
CFG_READ_CAP = 1 << 20
TERMINAL = ("done", "empty", "failed", "missed")
ITEM_FIELDS = ("id", "what", "where", "helps", "cost", "confidence", "quote", "why_not")
ALLOWED_HEADERS = ("User-Agent", "Accept")
ATOM = "{http://www.w3.org/2005/Atom}"


# ---------------------------------------------------------------- paths, time, record
def pack_dir():
    """Same keys and order as javis_orchestra.pack_dir()."""
    for key in PACK_DIR_ENV_KEYS:
        v = os.environ.get(key, "")
        if v:
            return v
    return os.path.join(os.path.expanduser("~"), ".cys/pack")


def record_dir():
    return os.path.join(pack_dir(), "round", "learn", "mgrloop")


def run_dir(date):
    return os.path.join(record_dir(), "runs", date)


def guard(path):
    """Every write goes through here: refused outside the record folder (priority 1 of the ticket)."""
    rr = os.path.realpath(record_dir())
    rp = os.path.realpath(path)
    if rp != rr and not rp.startswith(rr + os.sep):
        raise SystemExit("refused: write outside the record folder: %s" % path)
    os.makedirs(os.path.dirname(rp) if rp != rr else rr, exist_ok=True)
    return path


def now():
    v = os.environ.get("MGRLOOP_NOW", "")
    return dt.datetime.fromisoformat(v) if v else dt.datetime.now().astimezone()


def iso(t):
    return t.isoformat(timespec="seconds")


def load_cfg():
    return json.loads(javis_safe_io.read_regular(SOURCES, CFG_READ_CAP, owned_dir=SOURCES_ROOT).decode("utf-8"))


def hhmm(s):
    h, m = s.split(":")
    return dt.time(int(h), int(m))


def pack_root_of(path):
    """pack_dir() when path is lexically inside it (the record), else None (a transcript in the agent's own config
    folder: no stable root of ours, so the leaf alone is checked). Lexical only: nothing is stat'ed or followed."""
    root = os.path.normpath(os.path.abspath(pack_dir()))
    return pack_dir() if os.path.normpath(os.path.abspath(path)).startswith(root + os.sep) else None


def read_jsonl(path):
    out = []
    try:   # no exists() first: it stats through a link before the checked open (gemini r1 2(3)); missing = empty, as before
        fd = javis_safe_io.open_regular(path, owned_dir=pack_root_of(path))
    except FileNotFoundError:
        return out
    with os.fdopen(fd, "r", encoding="utf-8") as fh:
        for ln in fh:
            ln = ln.strip()
            if ln:
                try:
                    out.append(json.loads(ln))
                except ValueError:
                    continue
    return out


def append_jsonl(path, obj):
    guard(path)
    # owned_dir = the pack, the stable root (codex r1 M1): round/learn/mgrloop and every folder below it are walked
    # without following a link; no hard link, no FIFO, not another owner's file; 0o644 as before
    javis_safe_io.append_owned(path, json.dumps(obj, ensure_ascii=False) + "\n", pack_dir())


def write_bytes(path, data):
    """The new content goes into a FRESH file, created exclusively (O_EXCL: no existing name, no link followed) under
    a random name in the directory guard() verified, and the final name is replaced only from that owned file. A
    predictable <name>.tmp is never opened: a link planted there cannot carry the write outside (codex r1 M1)."""
    guard(path)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path), prefix="." + os.path.basename(path) + ".", suffix=".tmp")
    fh = os.fdopen(fd, "wb")
    try:
        guard(tmp)                    # the directory that holds the fresh file is still inside the record folder
        with fh:
            fh.write(data)
        os.replace(tmp, path)
    except BaseException:
        fh.close()
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def write_text(path, text):
    write_bytes(path, text.encode("utf-8"))


def _lock_nb(fd):
    try:
        import fcntl
    except ImportError:                  # Windows (not run here): a byte-range lock on byte 0 of the same file
        import msvcrt
        msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
        return
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)


@contextlib.contextmanager
def store_locked(cfg):
    """ONE lock per record store (codex r1 M5): flock(LOCK_EX) on <record>/.lock, opened without following a link,
    waited for at most caps.lock_wait_secs. Every verb that decides from runs.jsonl / choices.jsonl and appends to them
    (gate, finish, choice, unfreeze) runs its whole decision under it and reads the state under it. The kernel drops
    the lock when the holder ends, however it ends. A verb that cannot get it in time does nothing and says busy."""
    path = guard(os.path.join(record_dir(), ".lock"))
    try:
        fd = os.open(path, os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0), 0o644)
    except OSError as e:
        raise SystemExit("refused: the record lock %s cannot be opened without following a link (%s)" % (path, e.strerror))
    end = time.monotonic() + cfg["caps"]["lock_wait_secs"]
    try:
        while True:
            try:
                _lock_nb(fd)
                break
            except OSError:
                if time.monotonic() >= end:
                    raise SystemExit("busy: the record is locked by another verb for more than %d s - nothing done; "
                                     "the next tick tries again" % cfg["caps"]["lock_wait_secs"])
                time.sleep(0.05)
        yield
    finally:
        os.close(fd)                     # closing the file drops the lock


def runs_path():
    return os.path.join(record_dir(), "runs.jsonl")


def committed_manifests(raw_runs):
    """The manifests of COMMITTED runs (codex r1 M4, r2 R2-M1). finish writes the manifest LAST, then a "committed" marker
    line naming it. A run counts as committed when its manifest exists, OR a marker names it, OR a pointer was claimed for
    its date (the gate delivers committed runs only - the date's last finish attempt). A line naming any other manifest
    belongs to a finish that never committed: the run is still open and nothing of it is seen (the retry stays possible).
    The markers are kept in their own file, commits.jsonl (runs.jsonl keeps its states).
    A committed run whose manifest is later lost keeps its lines: it is rebuilt from them (seen_store), never erased."""
    ok = {r["manifest"] for r in read_jsonl(commits_path()) if isinstance(r.get("manifest"), str)}
    by_date = {}
    for r in raw_runs:
        if r.get("state") in TERMINAL and isinstance(r.get("manifest"), str):
            if os.path.exists(os.path.join(record_dir(), r["manifest"])):
                ok.add(r["manifest"])
            by_date.setdefault(r.get("date"), []).append(r["manifest"])
    sent = {r.get("date") for r in raw_runs if r.get("state") in ("delivering", "delivered")}
    for d, ms in by_date.items():
        if d in sent and not any(m in ok for m in ms):
            ok.add(ms[-1])
    return ok


def commits_path():
    return os.path.join(record_dir(), "commits.jsonl")


def committed(rows, ok):
    return [r for r in rows if not (isinstance(r.get("manifest"), str) and r["manifest"] not in ok)]


def read_runs():
    raw = read_jsonl(runs_path())
    return committed(raw, committed_manifests(raw))


def seen_path():
    return os.path.join(record_dir(), "seen.jsonl")


def read_seen():
    return committed(read_jsonl(seen_path()), committed_manifests(read_jsonl(runs_path())))


def _int(v):
    return v if isinstance(v, int) and not isinstance(v, bool) else 0


def _reported_ids(r):
    """The ids a run reported, from its own items.json; None when the file is absent or unreadable."""
    ip = os.path.join(run_dir(str(r.get("date"))), "items.json")
    if not os.path.exists(ip):
        return None
    try:
        its = json.load(open(ip, encoding="utf-8"))
    except ValueError:
        return None
    return [it["id"] for it in its if isinstance(it, dict) and isinstance(it.get("id"), str)] if isinstance(its, list) else None


def seen_store(runs):
    """The seen ids and a history error (None when the history is whole) - codex r1 M3: a fresh install has no history,
    but LOST or DAMAGED history is never read as an empty seen list.
    Rebuild: every committed manifest (named by a done / empty line) lists the ids its night saw, so seen.jsonl lost or
    damaged after such nights is rebuilt from them. History written before manifests (lines that name none) is rebuilt
    only in part: the ids a run REPORTED are recovered from its items.json. What cannot be recovered is an error: a
    damaged seen line in such history (its content is unknown), a missing seen.jsonl while a run's reported items
    cannot be read, an unreadable items.json, or an unreadable manifest."""
    p = seen_path()
    present = os.path.exists(p)
    raw, damaged = [], []
    if present:
        with open(p, encoding="utf-8", errors="replace") as fh:
            for k, ln in enumerate(fh, 1):
                ln = ln.strip()
                if not ln:
                    continue
                try:
                    o = json.loads(ln)
                except ValueError:
                    o = None
                if isinstance(o, dict) and isinstance(o.get("id"), str):
                    raw.append(o)
                else:
                    damaged.append(k)
    ids = {o["id"] for o in committed(raw, committed_manifests(read_jsonl(runs_path())))}
    problems = []
    fin = [r for r in runs if r.get("state") in ("done", "empty")]
    for r in fin:
        if isinstance(r.get("manifest"), str):
            if not os.path.exists(os.path.join(record_dir(), r["manifest"])):
                # committed (marker or delivery) but its manifest is gone (codex r2 R2-M1): rebuilt from the seen lines
                # and the items that name it; if nothing holds its ids, a stated history error - never an empty night
                held = {o["id"] for o in raw if o.get("manifest") == r["manifest"]} | set(_reported_ids(r) or [])
                ids |= held
                if not held and _int(r.get("items_new")) > 0:
                    problems.append("the manifest of run %s is missing and no seen line or item holds its ids" % r.get("date"))
                continue
            try:
                m = json.load(open(os.path.join(record_dir(), r["manifest"]), encoding="utf-8"))
                got = m.get("seen") if isinstance(m, dict) else None
                if not isinstance(got, list) or not all(isinstance(i, str) for i in got):
                    raise ValueError("no seen list")
                ids |= set(got)
            except (OSError, ValueError) as e:
                problems.append("the manifest of run %s is unreadable (%s)" % (r.get("date"), e))
    legacy = [r for r in fin if not isinstance(r.get("manifest"), str)]
    if damaged and (legacy or any(not isinstance(o.get("manifest"), str) for o in raw)):
        problems.append("seen.jsonl line(s) %s damaged, and the history before manifests cannot be rebuilt"
                        % ",".join(map(str, damaged[:5])))
    for r in legacy:
        if r.get("state") != "done" or _int(r.get("items_reported")) <= 0:
            continue
        ip = os.path.join(run_dir(str(r.get("date"))), "items.json")
        rep = _reported_ids(r)
        if rep is not None:
            ids |= set(rep)      # recovered from the run's own record: what a run reported is seen, whatever seen.jsonl says
        elif not present:
            problems.append("seen.jsonl is missing and the items run %s reported cannot be read" % r.get("date"))
        elif os.path.exists(ip):
            problems.append("the items of run %s are unreadable" % r.get("date"))
    return ids, ("; ".join(problems) if problems else None)


def started(runs, date):
    return next((r for r in runs if r.get("date") == date and r.get("state") == "started"), None)


def terminal(runs, date):
    t = [r for r in runs if r.get("date") == date and r.get("state") in TERMINAL]
    return t[-1] if t else None


def window_start(runs, n, cfg):
    """The last finished run's date minus the announce lag, at most window_max_days back. The lag is needed because a
    source lists an item days after the item's own published date (arXiv over a weekend: 3.3 days measured); the seen
    list, not the window, is what keeps an item from being reported twice."""
    caps = cfg["caps"]
    floor = n.date() - dt.timedelta(days=caps["window_max_days"])
    lag = dt.timedelta(days=caps["announce_lag_days"])
    last = [dt.date.fromisoformat(r["date"]) - lag for r in runs if r.get("state") in ("done", "empty") and r.get("date")]
    return max([floor] + last).isoformat()


def default_run_date(runs, n):
    open_ = [r["date"] for r in runs if r.get("state") == "started" and not terminal(runs, r["date"])]
    return open_[-1] if open_ else n.date().isoformat()


def cys(args):
    """The only outward channel: the product's own `cys` command (queued sends, run-now). Returns (rc, first line)."""
    try:
        p = subprocess.run(["cys"] + args, capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        return 127, str(e)
    first = (p.stdout + p.stderr).strip().splitlines()
    return p.returncode, (first[0] if first else "")


def send_to_head(path):
    return cys(["send", "--queued", "--to", "master", "--file", path])


# ---------------------------------------------------------------- gate
def freeze_state(runs, cfg):
    last_unfreeze = max([i for i, r in enumerate(runs) if r.get("state") == "unfrozen"] or [-1])
    tail = runs[last_unfreeze + 1:]
    announced = any(r.get("state") == "frozen" for r in tail)
    terms = sorted([r for r in tail if r.get("state") in TERMINAL], key=lambda r: r.get("date", ""))
    n = cfg["freeze_after_same_cause_nights"]
    last = terms[-n:]
    cause = None
    if len(last) == n and all(r["state"] in ("failed", "missed") for r in last):
        classes = {(r["state"], r.get("reason", "")) for r in last}
        # a machine that was off (no gate tick) is not a repeated failure of the run: it never freezes the loop
        if len(classes) == 1 and next(iter(classes)) != ("missed", "no gate tick"):
            cause = "%s: %s" % next(iter(classes))
    return (announced or cause is not None), cause, announced


def cmd_gate(a):
    cfg = load_cfg()
    with store_locked(cfg):
        return gate_locked(a, cfg)


def gate_locked(a, cfg):
    n = now()
    today = n.date()
    w0, w1 = hhmm(cfg["run_window"][0]), hhmm(cfg["run_window"][1])
    caps = cfg["caps"]
    runs = read_runs()
    frozen, cause, announced = freeze_state(runs, cfg)
    # 1 backfill: every date from the first one on record (at most 7 back) has exactly one terminal line. A store with
    # no dated line yet observes TODAY (codex r1 M7): a first tick after the window, or a pre-window tick followed by
    # sleep, still records the night as missed - never a silent night, never a run outside the window.
    dates = sorted({r["date"] for r in runs if r.get("date")})
    d = max(dt.date.fromisoformat(dates[0]) if dates else today, today - dt.timedelta(days=caps["window_max_days"]))
    while d <= today:
        ds = d.isoformat()
        if not terminal(runs, ds):
            st = started(runs, ds)
            if st:
                deadline = dt.datetime.fromisoformat(st["t"]) + dt.timedelta(
                    seconds=caps["hard_stop_secs"] + caps["finish_grace_secs"])
                if n >= deadline:
                    append_jsonl(runs_path(), {"date": ds, "state": "failed", "t": iso(n), "reason": "no finish"})
            elif d < today:
                append_jsonl(runs_path(), {"date": ds, "state": "missed", "t": iso(n), "reason": "no gate tick"})
            elif n.time() >= w1:
                append_jsonl(runs_path(), {"date": ds, "state": "missed", "t": iso(n),
                                           "reason": "frozen" if frozen else "not awake in window"})
        d += dt.timedelta(days=1)
    runs = read_runs()
    frozen, cause, announced = freeze_state(runs, cfg)
    if not dates and n.time() < w0:
        # the first tick ever, before the window: the date is observed, so a tick after a sleep backfills from it
        append_jsonl(runs_path(), {"date": today.isoformat(), "state": "observed", "t": iso(n)})
    # 2 freeze: same cause on N consecutive nights -> no run is started; one line, once
    if frozen and not announced:
        append_jsonl(runs_path(), {"state": "frozen", "t": iso(n), "cause": cause})
        p = os.path.join(record_dir(), "frozen-%s.txt" % today.isoformat())
        write_text(p, "[mgrloop] FROZEN after %d nights with the same cause (%s). No run starts until the head runs: "
                      "javis_mgrloop.py unfreeze --by head. Record: %s\n"
                      % (cfg["freeze_after_same_cause_nights"], cause, runs_path()))
        send_to_head(p)
    # 3 start tonight's run inside the window
    ds = today.isoformat()
    if not frozen and w0 <= n.time() < w1 and not started(runs, ds) and not terminal(runs, ds):
        ws = window_start(runs, n, cfg)
        if a.no_fire:
            append_jsonl(runs_path(), {"date": ds, "state": "started", "t": iso(n), "window_start": ws, "fire": "by hand"})
        else:
            # the date is claimed BEFORE cys is called: a tick that dies inside the call leaves a started line, which
            # the deadline above turns into failed - never a second start
            append_jsonl(runs_path(), {"date": ds, "state": "started", "t": iso(n), "window_start": ws, "fire": "run-now"})
            rc, first = cys(["schedule", "run-now", "mgrloop-run"])
            if rc != 0:
                append_jsonl(runs_path(), {"date": ds, "state": "failed", "t": iso(n),
                                           "reason": "fire refused rc %d: %s" % (rc, first[:120])})
        runs = read_runs()
    # 4 reports nobody answered for N days
    choices = read_jsonl(os.path.join(record_dir(), "choices.jsonl"))
    answered = {c.get("report_date") for c in choices}
    for r in runs:
        if r.get("state") == "done" and r.get("items_reported", 0) > 0 and r["date"] not in answered:
            if today >= dt.date.fromisoformat(r["date"]) + dt.timedelta(days=cfg["no_answer_after_days"]):
                append_jsonl(os.path.join(record_dir(), "choices.jsonl"),
                             {"report_date": r["date"], "state": "no-answer", "recorded_at": iso(n), "by": "gate"})
                answered.add(r["date"])
    # 5 morning delivery: ONE pointer per finished run with proposals, at or after the morning hour
    mh = hhmm(cfg["morning_hour"])
    for r in runs:
        if r.get("state") != "done" or r.get("items_reported", 0) <= 0:
            continue
        rd = dt.date.fromisoformat(r["date"])
        if rd < today - dt.timedelta(days=1):
            continue
        if any(x.get("state") == "delivered" and x.get("date") == r["date"] for x in runs):
            continue
        # every attempt is claimed first (state delivering). A claim with no outcome after it is a send whose result is
        # unknown - cys may have accepted it, and cys send has no idempotency key: AT-MOST-ONCE (codex r2 R2-M2, the head's
        # ruling) - it is NEVER resent; the next eligible morning records it once (delivery_uncertain) and the next pointer
        # that goes out carries one line on it. Only a send cys refused (deliver_failed) is tried again, at most 3 claims.
        claims = [x for x in runs if x.get("state") == "delivering" and x.get("date") == r["date"]]
        outcomes = [x for x in runs if x.get("state") in ("delivered", "deliver_failed") and x.get("date") == r["date"]]
        if len(claims) >= 3:
            continue
        # codex r1 M6: the morning hour holds for EVERY report date (a report not delivered on its day waits for the next
        # eligible morning, at most the day after - see above), and never before the report's own date or finish time
        if n.time() < mh or rd > today or _finished_after(r, n):
            continue
        did = "mgrloop-%s" % r["date"]
        if len(claims) > len(outcomes):
            if not any(x.get("state") == "delivery_uncertain" and x.get("date") == r["date"] for x in runs):
                append_jsonl(runs_path(), {"date": r["date"], "state": "delivery_uncertain", "t": iso(n), "delivery_id": did,
                                           "report": os.path.join(run_dir(r["date"]), "report.md")})
            continue
        now_runs = read_runs()
        carried = {d for x in now_runs if x.get("state") == "delivering" for d in (x.get("carries") or [])}
        unc = [x for x in now_runs if x.get("state") == "delivery_uncertain" and x.get("date") not in carried
               and x.get("date") != r["date"]]
        nights = nights_summary(runs, today)
        p = os.path.join(run_dir(r["date"]), "pointer.txt")
        write_text(p, "[mgrloop] %s: %d new, %d proposed, question open - %s (last 7 nights: %s; delivery id %s)\n"
                   % (r["date"], r.get("items_new", 0), r["items_reported"], os.path.join(run_dir(r["date"]), "report.md"),
                      nights, did)
                   + "".join("previous report delivery uncertain: %s (%s)\n" % (x.get("report"), x.get("delivery_id")) for x in unc))
        append_jsonl(runs_path(), {"date": r["date"], "state": "delivering", "t": iso(n), "delivery_id": did,
                                   "carries": [x.get("date") for x in unc]})
        rc, first = send_to_head(p)
        append_jsonl(runs_path(), {"date": r["date"], "state": "delivered" if rc == 0 else "deliver_failed",
                                   "t": iso(n), "rc": rc, "to": "master", "delivery_id": did})
    print("gate %s: frozen=%s runs=%d" % (iso(n), frozen, len(read_runs())))
    return 0


def _finished_after(r, n):
    """True when the record's finish time is later than now (the clock went back)."""
    try:
        return dt.datetime.fromisoformat(r.get("t") or "") > n
    except (TypeError, ValueError):
        return False


def nights_summary(runs, today):
    lo = (today - dt.timedelta(days=7)).isoformat()
    t = [terminal(runs, d) for d in sorted({r["date"] for r in runs if r.get("date") and r["date"] >= lo})]
    t = [x for x in t if x]
    return "%d missed, %d failed" % (sum(x["state"] == "missed" for x in t), sum(x["state"] == "failed" for x in t))


# ---------------------------------------------------------------- fetch
_LAST_HIT = {}


def pace(cfg, host, reqs):
    scale = float(os.environ.get("MGRLOOP_PACE_SCALE", "1") or "1")
    gap = cfg["pace_secs"].get(host, 5) * scale
    last = _LAST_HIT.get(host)
    if last is None:
        prev = [r.get("epoch", 0) for r in reqs if urllib.parse.urlsplit(r.get("url", "")).hostname == host]
        last = max(prev) if prev else None
    if last is not None:
        wait = last + gap - time.time()
        if wait > 0:
            time.sleep(wait)


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """No automatic redirect (codex r1 M8): a 3xx comes back to http_get as an HTTPError and is never followed, so no
    request leaves for a host the allowlist did not check, and every request made is the one in the log."""
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def read_capped(resp, cap):
    """Read the answer in pieces and stop as soon as it passes cap bytes: None then (codex r1 C1 - the whole body was
    read before anything was bounded)."""
    chunks, total = [], 0
    while True:
        b = resp.read(min(65536, cap + 1 - total))
        if not b:
            return b"".join(chunks)
        chunks.append(b)
        total += len(b)
        if total > cap:
            return None


def http_get(cfg, rd, key, url, accept, fname):
    parts = urllib.parse.urlsplit(url)
    if parts.scheme != "https" or parts.hostname not in cfg["allowed_hosts"]:
        raise SystemExit("refused: not an allowed https publisher host: %s" % url)
    headers = {"User-Agent": cfg["user_agent"], "Accept": accept}
    reqp = os.path.join(rd, "requests.jsonl")
    reqs = read_jsonl(reqp)
    rec = {"t": iso(now()), "key": key, "url": url, "headers": headers}
    body, status, err = None, 0, ""
    frozen = os.environ.get("MGRLOOP_FROZEN_DIR", "")
    if frozen:
        rec["frozen"] = True
        mp = os.path.join(frozen, "frozen.json")
        m = json.load(open(mp, encoding="utf-8")) if os.path.exists(mp) else {}
        fn = m.get(key) or m.get(key.split(":")[0])
        src = os.path.join(frozen, fn) if fn else ""
        if src and os.path.exists(src):
            body, status = open(src, "rb").read(), 200
        else:
            err = "frozen input missing"
    else:
        for attempt in (1, 2):
            pace(cfg, parts.hostname, reqs)
            _LAST_HIT[parts.hostname] = time.time()
            rec["attempts"] = attempt              # a 429 retry is a second request to the same URL with the same headers
            try:
                with urllib.request.build_opener(_NoRedirect()).open(urllib.request.Request(url, headers=headers),
                                                                    timeout=cfg["timeout_secs"]) as resp:
                    body, status = read_capped(resp, cfg["max_response_bytes"]), resp.status
                if body is None:
                    status, err = 0, "answer larger than %d bytes: read stopped, nothing kept" % cfg["max_response_bytes"]
                break
            except urllib.error.HTTPError as e:
                status, err = e.code, "HTTP %d" % e.code
                if 300 <= e.code < 400:
                    err = "HTTP %d redirect not followed (Location %s)" % (e.code, str(e.headers.get("Location", ""))[:160])
                if e.code == 429 and attempt == 1:
                    time.sleep(cfg["retry_429_after_secs"] * float(os.environ.get("MGRLOOP_PACE_SCALE", "1") or "1"))
                    continue
                break
            except (urllib.error.URLError, OSError) as e:
                status, err = 0, str(e)[:200]
                break
    rec.update({"epoch": time.time(), "status": status, "bytes": len(body or b""), "error": err})
    if status == 200 and body is not None:
        write_bytes(os.path.join(rd, "raw", fname), body)
        rec["file"] = os.path.join("raw", fname)
    append_jsonl(reqp, rec)
    return status, body


def hf_dates(ws, n, k):
    d, out = dt.date.fromisoformat(ws), []
    while d < n.date():
        if d.weekday() < 5:
            out.append(d.isoformat())
        d += dt.timedelta(days=1)
    return out[-k:]


def chosen_by_source():
    """D6, computed by code from the record (never written by the agent): which call keys yielded chosen items."""
    rec = record_dir()
    choices = read_jsonl(os.path.join(rec, "choices.jsonl"))
    seen = {s["id"]: s for s in read_seen()}
    out = {}
    for c in choices:
        opts = os.path.join(rec, "runs", c.get("report_date", ""), "options.json")
        if not c.get("options") or not os.path.exists(opts):
            continue
        table = {o["n"]: o for o in json.load(open(opts, encoding="utf-8"))}
        for k in c["options"]:
            o = table.get(k)
            if o and o.get("kind") == "item":
                for src in (seen.get(o["id"], {}).get("sources") or []):
                    out[src] = out.get(src, 0) + 1
    return out


def cmd_fetch(a):
    cfg = load_cfg()
    n = now()
    runs = read_runs()
    date = a.run or default_run_date(runs, n)
    rd = run_dir(date)
    st = started(runs, date)
    ws = st["window_start"] if st and st.get("window_start") else window_start(runs, n, cfg)
    yields = chosen_by_source()
    calls = sorted(cfg["calls"], key=lambda c: -yields.get(c["key"], 0))   # re-order only, inside the fixed list
    write_text(os.path.join(rd, "digest.json"), json.dumps({"chosen_by_source": yields, "order": [c["key"] for c in calls]}))
    ok = bad = 0
    for c in calls:
        if c["kind"] == "hf":
            todo = [("%s:%s" % (c["key"], d), c["url"].replace("{date}", d), "hf_daily_%s.json" % d)
                    for d in hf_dates(ws, n, c.get("per_weekday", 2))]
        else:
            ext = "xml" if c["kind"] == "arxiv" else "json"
            todo = [(c["key"], c["url"].replace("{window_start}", ws), "%s.%s" % (c["key"], ext))]
        for key, url, fname in todo:
            status, _ = http_get(cfg, rd, key, url, c["accept"], fname)
            ok += status == 200
            bad += status != 200
    print("fetch %s: window_start %s, calls ok %d, failed %d" % (date, ws, ok, bad))
    return 0


# ---------------------------------------------------------------- prescreen
def norm(s):
    return re.sub(r"\s+", " ", (s or "")).strip()


def found_in(quote, text):
    """The ONE quote check. The false-quote control calls this same function, so a check that says "found" to
    everything is caught by the control instead of passing every quote."""
    return norm(quote).lower() in norm(text).lower()


def canon_arxiv(s):
    s = s.rstrip("/").split("/")[-1]
    return re.sub(r"v\d+$", "", s)


def parse_arxiv(body):
    root = ET.fromstring(body)
    rows = []
    for e in root.findall(ATOM + "entry"):
        aid = canon_arxiv(e.findtext(ATOM + "id", ""))
        rows.append({"id": aid, "kind": "paper", "published": e.findtext(ATOM + "published", "")[:10],
                     "updated": e.findtext(ATOM + "updated", "")[:10], "title": norm(e.findtext(ATOM + "title", "")),
                     "abstract": norm(e.findtext(ATOM + "summary", "")), "url": "https://arxiv.org/abs/" + aid})
    return rows


def _typed(v, kinds, what):
    """A field of an untrusted answer, checked before use (codex r1 M9): the wrong type makes the whole answer a
    failed source (ValueError, caught by prescreen), never a crash."""
    if v is None or (isinstance(v, kinds) and not isinstance(v, bool)):
        return v
    raise ValueError("malformed answer: %s is %s" % (what, type(v).__name__))


def parse_hf(body):
    rows = []
    data = json.loads(body)
    if not isinstance(data, list):
        raise ValueError("malformed answer: the HF list is %s" % type(data).__name__)
    for ent in data:
        if not isinstance(ent, dict):
            raise ValueError("malformed answer: an HF entry is %s" % type(ent).__name__)
        p = ent.get("paper") or {}
        if not isinstance(p, dict):
            raise ValueError("malformed answer: an HF paper is %s" % type(p).__name__)
        for f in ("title", "summary", "publishedAt"):
            _typed(p.get(f), str, "paper." + f)
            _typed(ent.get(f), str, f)
        aid = canon_arxiv(str(_typed(p.get("id", ""), (str, int), "paper.id")))
        if not re.match(r"^\d{4}\.\d{4,5}$", aid):
            continue
        hf = (p.get("publishedAt") or ent.get("publishedAt") or "")[:10]
        yy, mm = int(aid[:2]), int(aid[2:4])
        derived = dt.date(2000 + yy, mm, 1)
        pub = hf
        if hf:
            h = dt.date.fromisoformat(hf)
            if (h.year, h.month) != (derived.year, derived.month):
                pub = min(h, derived).isoformat()    # disagreement: the earlier date wins
        else:
            pub = derived.isoformat()
        rows.append({"id": aid, "kind": "paper", "published": pub, "title": norm(p.get("title") or ent.get("title")),
                     "abstract": norm(p.get("summary") or ent.get("summary")), "url": "https://arxiv.org/abs/" + aid})
    return rows


def parse_github(body):
    rows = []
    data = json.loads(body)
    items = data.get("items", []) if isinstance(data, dict) else None
    if not isinstance(items, list):
        raise ValueError("malformed answer: the GitHub search answer has no list of items")
    for it in items:
        if not isinstance(it, dict):
            raise ValueError("malformed answer: a GitHub item is %s" % type(it).__name__)
        if not isinstance(it.get("id"), int) or isinstance(it.get("id"), bool):
            raise ValueError("malformed answer: a GitHub id is %s" % type(it.get("id")).__name__)
        for f in ("full_name", "created_at", "description", "html_url"):
            _typed(it.get(f), str, f)
        _typed(it.get("stargazers_count"), int, "stargazers_count")
        if it.get("created_at"):
            dt.datetime.fromisoformat(it["created_at"].replace("Z", "+00:00"))   # ValueError here, not in the spam check
        rows.append({"id": "gh:%d" % it["id"], "kind": "repo", "published": (it.get("created_at") or "")[:10],
                     "created_at": it.get("created_at") or "", "title": it.get("full_name", ""),
                     "full_name": it.get("full_name", ""), "abstract": norm(it.get("description") or ""),
                     "stars": it.get("stargazers_count", 0), "url": it.get("html_url", "")})
    return rows


def spam_ids(rows, min_size=3, span_secs=60):
    groups = {}
    for r in rows:
        if r["kind"] == "repo" and r["abstract"]:
            groups.setdefault((r["abstract"].lower(), r["stars"]), {})[r["id"]] = r
    out = set()
    for g in groups.values():
        if len(g) >= min_size:
            ts = sorted(dt.datetime.fromisoformat(r["created_at"].replace("Z", "+00:00")).timestamp() for r in g.values())
            if ts[-1] - ts[0] <= span_secs:
                out |= set(g)
    return out


PARSERS = {"arxiv": parse_arxiv, "hf": parse_hf, "github": parse_github}


def kind_of_key(cfg, key):
    base = key.split(":")[0]
    return next((c["kind"] for c in cfg["calls"] if c["key"] == base), None)


def cmd_prescreen(a):
    cfg = load_cfg()
    n = now()
    runs = read_runs()
    date = a.run or default_run_date(runs, n)
    rd = run_dir(date)
    st = started(runs, date)
    ws = st["window_start"] if st and st.get("window_start") else window_start(runs, n, cfg)
    seen, herr = seen_store(runs)
    if herr:          # lost or damaged history is not an empty seen list: no item is new tonight
        write_text(os.path.join(rd, "rows.tsv"), "id\tkind\tpublished\tsources\ttitle\tabstract_head\n")
        write_text(os.path.join(rd, "rows.json"), "{}")
        write_text(os.path.join(rd, "dropped.tsv"), "")
        write_text(os.path.join(rd, "prescreen.json"), json.dumps({"window_start": ws, "sources_ok": 0, "sources_failed": 0,
                                                                   "items_seen": 0, "items_new": 0, "history_error": herr}))
        print("refused: history error - %s. No item is new until the history is repaired; finish ends the night failed."
              % herr)
        return 1
    rows, per_call, ok, bad = [], [], 0, 0
    for r in read_jsonl(os.path.join(rd, "requests.jsonl")):
        kind = kind_of_key(cfg, r.get("key", ""))
        if kind is None:
            continue                      # deep reads are not fetch calls
        if r.get("status") != 200 or not r.get("file"):
            bad += 1
            per_call.append({"key": r["key"], "status": r.get("status"), "rows": 0, "error": r.get("error", "")})
            continue
        try:
            got = PARSERS[kind](open(os.path.join(rd, r["file"]), "rb").read())
            ok += 1
        except (ValueError, ET.ParseError, KeyError, TypeError) as e:
            bad += 1
            per_call.append({"key": r["key"], "status": 200, "rows": 0, "error": "parse: %s" % str(e)[:120]})
            continue
        for g in got:
            g["source"] = r["key"].split(":")[0]
        rows += got
        per_call.append({"key": r["key"], "status": 200, "rows": len(got)})
    spam = spam_ids(rows)
    merged, dropped = {}, []
    for r in rows:
        if r["id"] in spam:
            dropped.append((r["id"], "spam cluster"))
        elif r["id"] in seen:
            dropped.append((r["id"], "seen"))
        elif r["id"] in merged:
            # every observation of the id is merged FIRST, the window after (codex r1 M2): an old date on one source
            # disqualifies a newer date on another instead of disappearing before the dates are compared
            k = merged[r["id"]]
            k["sources"] = sorted(set(k["sources"]) | {r["source"]})
            dates = [d for d in (k["published"], r["published"]) if d]
            k["published"] = min(dates) if dates else ""
            k["updated"] = max(k.get("updated", ""), r.get("updated", ""))
            if not k["abstract"]:
                k["abstract"] = r["abstract"]
        else:
            r["sources"] = [r.pop("source")]
            merged[r["id"]] = r
    kept = {}
    for i, r in merged.items():
        if not r["published"] or r["published"] < ws:
            dropped.append((i, "old (published %s%s)" % (r["published"], ", revised %s" % r["updated"]
                                                         if r.get("updated", "") >= ws else "")))
        else:
            kept[i] = r
    tsv = ["id\tkind\tpublished\tsources\ttitle\tabstract_head"]
    for r in kept.values():
        tsv.append("\t".join([r["id"], r["kind"], r["published"], ",".join(r["sources"]), r["title"].replace("\t", " "),
                              r["abstract"][:300].replace("\t", " ")]))
    write_text(os.path.join(rd, "rows.tsv"), "\n".join(tsv) + "\n")
    write_text(os.path.join(rd, "rows.json"), json.dumps(kept, ensure_ascii=False))
    write_text(os.path.join(rd, "dropped.tsv"), "".join("%s\t%s\n" % d for d in dropped))
    summary = {"window_start": ws, "sources_ok": ok, "sources_failed": bad, "items_seen": len(rows),
               "items_new": len(kept), "dropped": len(dropped), "per_call": per_call}
    write_text(os.path.join(rd, "prescreen.json"), json.dumps(summary, ensure_ascii=False))
    print("prescreen %s: seen %d, new %d, dropped %d (sources ok %d, failed %d) -> %s"
          % (date, len(rows), len(kept), len(dropped), ok, bad, os.path.join(rd, "rows.tsv")))
    return 0


# ---------------------------------------------------------------- read
def safe(i):
    return re.sub(r"[^A-Za-z0-9._-]", "_", i)


def load_rows(rd):
    p = os.path.join(rd, "rows.json")
    return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else {}


def cmd_read(a):
    cfg = load_cfg()
    n = now()
    date = a.run or default_run_date(read_runs(), n)
    rd = run_dir(date)
    rows = load_rows(rd)
    r = rows.get(a.id)
    if not r:
        print("refused: %s is not in tonight's new rows (seen, old, spam or unknown)" % a.id)
        return 1
    readsp = os.path.join(rd, "reads.jsonl")
    prev = next((x for x in read_jsonl(readsp) if x.get("id") == a.id), None)
    if prev:
        print(open(os.path.join(rd, prev["file"]), encoding="utf-8").read()[:6000])
        return 0
    if r["kind"] == "paper":
        text, kind = r.get("abstract", ""), "abstract"
        if not text:
            print("refused: no abstract for %s in the saved responses" % a.id)
            return 1
    else:
        dr = cfg["deep_read"]
        done = [x for x in read_jsonl(os.path.join(rd, "requests.jsonl")) if x.get("key", "").startswith("readme:")]
        if len(done) >= dr["max_per_run"]:
            print("refused: deep-read cap %d reached for this run" % dr["max_per_run"])
            return 1
        status, body = http_get(cfg, rd, "readme:" + r["full_name"], dr["github_readme"].replace("{full_name}", r["full_name"]),
                                dr["accept"], "readme_%s.md" % safe(r["full_name"]))
        if status != 200:
            print("refused: README not fetched (status %s)" % status)
            return 1
        text, kind = body.decode("utf-8", "replace"), "readme"
    f = os.path.join("reads", safe(a.id) + ".txt")
    write_text(os.path.join(rd, f), text)
    append_jsonl(readsp, {"id": a.id, "kind": kind, "chars": len(text), "file": f, "t": iso(n)})
    print(text[:6000])
    return 0


# ---------------------------------------------------------------- privacy
def install_tokens():
    toks = set()
    for f in (getpass.getuser, socket.gethostname):
        try:
            v = f()
        except Exception:      # an install without a resolvable user or host name still scans the rest
            continue
        if v:
            toks.add(v)
            toks.add(v.split(".")[0])
    home = os.path.expanduser("~")
    toks |= {home, os.path.basename(home), os.path.realpath(pack_dir())}
    toks |= {t for t in os.environ.get("MGRLOOP_PRIVATE_TOKENS", "").split(",") if t}
    return {t for t in toks if len(t) >= 3}


MAIL = re.compile(r"[\w.+-]+@[\w-]+(\.[\w-]+)+")


def privacy_hits(rd):
    toks = install_tokens()
    hits = []
    for r in read_jsonl(os.path.join(rd, "requests.jsonl")):
        hdr = r.get("headers") or {}
        for h in hdr:
            if h not in ALLOWED_HEADERS:
                hits.append((r.get("url", ""), "header not allowed: %s" % h))
        text = r.get("url", "") + " " + json.dumps(hdr, ensure_ascii=False)
        dec = urllib.parse.unquote_plus(urllib.parse.unquote_plus(text))
        low = dec.lower()
        if MAIL.search(dec):
            hits.append((r.get("url", ""), "mail address"))
        for t in toks:
            tl = t.lower()
            if (len(t) < 5 and re.search(r"(?<![a-z0-9])%s(?![a-z0-9])" % re.escape(tl), low)) or (len(t) >= 5 and tl in low):
                hits.append((r.get("url", ""), "install token"))   # the token itself is never printed
    return hits


def cmd_privacy_scan(a):
    n = now()
    date = a.run or default_run_date(read_runs(), n)
    rd = run_dir(date)
    hits = privacy_hits(rd)
    reqs = read_jsonl(os.path.join(rd, "requests.jsonl"))
    print("privacy-scan %s: %d requests, %d hits" % (date, len(reqs), len(hits)))
    for u, why in hits:
        print("  HIT %s - %s" % (why, u[:160]))
    return 1 if hits else 0


# ---------------------------------------------------------------- usage (agent, model, tokens - read, not hard-coded)
def usage_from_transcript(path):
    seen, tok, model, agent = set(), 0, None, "unknown"
    for o in read_jsonl(path):
        m = o.get("message") if isinstance(o.get("message"), dict) else None
        if o.get("type") != "assistant" or not m:
            continue
        agent = "claude"
        if m.get("model"):
            model = m["model"]
        mid = m.get("id") or o.get("uuid")
        if mid in seen:
            continue
        seen.add(mid)
        u = m.get("usage") or {}
        tok += int(u.get("input_tokens") or 0) + int(u.get("cache_creation_input_tokens") or 0) + int(u.get("output_tokens") or 0)
    return agent, model, (tok if seen else None)


def usage_of_own_seat():
    sid = os.environ.get("CYS_SURFACE_ID", "")
    if not sid:
        return "unknown", None, None
    rc, _ = 0, ""
    try:
        p = subprocess.run(["cys", "status", "--json"], capture_output=True, text=True, timeout=30)
        d = json.loads(p.stdout)
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return "unknown", None, None
    me = next((s for s in d.get("surfaces", []) if str(s.get("surface_id")) == sid.split(":")[-1]), None)
    if not me:
        return "unknown", None, None
    agent = (me.get("usage") or {}).get("agent") or me.get("agent") or "unknown"
    sess = me.get("registered_session_id")
    base = os.environ.get("CLAUDE_CONFIG_DIR", "")
    if sess and base:
        for dp, dn, fn in os.walk(os.path.join(base, "projects")):
            if sess + ".jsonl" in fn:
                a2, model, tok = usage_from_transcript(os.path.join(dp, sess + ".jsonl"))
                return agent, model, tok
    return agent, None, None


# ---------------------------------------------------------------- finish (the independent judge)
def cmd_finish(a):
    cfg = load_cfg()
    if a.check:                          # reads only, decides nothing, writes nothing (not even the lock file)
        return finish_locked(a, cfg)
    with store_locked(cfg):              # the gate's "failed: no finish" and finish's terminal line never cross
        return finish_locked(a, cfg)


def finish_locked(a, cfg):
    caps = cfg["caps"]
    n = now()
    runs = read_runs()
    date = a.run or default_run_date(runs, n)
    rd = run_dir(date)
    if terminal(runs, date):
        print("refused: run %s already has its terminal line (%s)" % (date, terminal(runs, date)["state"]))
        return 1
    st = started(runs, date)
    if not st:
        print("refused: no started line for %s (the gate starts a run)" % date)
        return 1
    ws = st.get("window_start") or window_start(runs, n, cfg)
    pre = json.load(open(os.path.join(rd, "prescreen.json"), encoding="utf-8")) if os.path.exists(
        os.path.join(rd, "prescreen.json")) else {"sources_ok": 0, "sources_failed": 0, "items_seen": 0, "items_new": 0}
    base = {"date": date, "t": iso(n), "window_start": ws, "sources_ok": pre["sources_ok"],
            "sources_failed": pre["sources_failed"], "items_seen": pre["items_seen"], "items_new": pre["items_new"]}
    if a.fail and not a.check:
        append_jsonl(runs_path(), dict(base, state="failed", reason=a.fail[:120]))
        print("FAILED %s: %s" % (date, a.fail))
        return 0
    seen, herr = seen_store(runs)      # checked again here, not taken from prescreen.json (codex r1 M3)
    if herr and a.check:
        print("CHECK: the run would end failed (history error - %s)" % herr)
        return 1
    if herr:
        append_jsonl(runs_path(), dict(base, state="failed", reason=("history: " + herr)[:240]))
        print("FAILED %s: history error - %s; nothing reported, nothing marked seen" % (date, herr))
        return 0
    hits = privacy_hits(rd)
    if hits and a.check:
        print("CHECK: the run would end failed (privacy, %d hits)" % len(hits))
        return 1
    if hits:
        write_text(os.path.join(rd, "privacy-hits.json"), json.dumps([{"url": u, "why": w} for u, w in hits]))
        append_jsonl(runs_path(), dict(base, state="failed", reason="privacy", hits=len(hits)))
        print("FAILED %s: privacy - %d hits, nothing reported (privacy-hits.json)" % (date, len(hits)))
        return 0
    if pre["sources_ok"] == 0 and a.check:
        print("CHECK: the run would end failed (network - no source answered)")
        return 1
    if pre["sources_ok"] == 0:
        append_jsonl(runs_path(), dict(base, state="failed", reason="network"))
        print("FAILED %s: network - no source answered" % date)
        return 0
    if not a.items:
        print("refused: give the items on standard input: javis_mgrloop.py finish --items - (a JSON list; [] when nothing "
              "is proposed) - the agent writes no file")
        return 1
    try:
        items = json.loads(sys.stdin.read() if a.items == "-" else open(a.items, encoding="utf-8").read())
    except (OSError, ValueError) as e:
        print("refused: items unreadable: %s" % e)
        return 1
    if not isinstance(items, list):
        print("refused: the items must be a JSON list")
        return 1
    rows = load_rows(rd)
    reads = {x["id"]: x for x in read_jsonl(os.path.join(rd, "reads.jsonl"))}
    problems, control_hits, found = [], 0, 0
    if len(items) > caps["items_in_report"]:
        problems.append("%d items, the cap is %d" % (len(items), caps["items_in_report"]))
    ids = [it.get("id") if isinstance(it, dict) else None for it in items]
    keys = [i for i in ids if isinstance(i, str)]      # an id of another type is refused below, never hashed (codex r1 M9)
    if len(set(keys)) != len(keys):
        problems.append("the same id is proposed twice")
    for k, it in enumerate(items, 1):
        if not isinstance(it, dict):
            problems.append("item %d is not an object" % k)
            continue
        if not isinstance(it.get("id"), str):
            problems.append("item %d: the id must be a string (got %s)" % (k, type(it.get("id")).__name__))
            continue
        empty = [f for f in ITEM_FIELDS if not isinstance(it.get(f), str) or not it.get(f).strip()]
        if empty:
            problems.append("item %d: empty field(s) %s" % (k, ", ".join(empty)))
            continue
        r = rows.get(it["id"])
        if not r or it["id"] in seen:
            problems.append("item %d: %s is not new tonight (seen, old, spam or unknown)" % (k, it["id"]))
            continue
        if r["published"] < ws:
            problems.append("item %d: first published %s, before the window %s" % (k, r["published"], ws))
        rr = reads.get(it["id"])
        if not rr:
            problems.append("item %d: %s was never read (run: javis_mgrloop.py read --id %s)" % (k, it["id"], it["id"]))
            continue
        text = norm(open(os.path.join(rd, rr["file"]), encoding="utf-8").read()).lower()
        q = norm(it["quote"]).strip('"').lower()
        if len(q.split()) < caps["quote_min_words"]:
            problems.append("item %d: key sentence shorter than %d words" % (k, caps["quote_min_words"]))
        elif q in norm(r["title"]).lower():
            problems.append("item %d: key sentence is the title (title-only)" % k)
        elif not found_in(q, text):
            problems.append("item %d: key sentence (quote) not found word for word in the %s" % (k, rr["kind"]))
        else:
            found += 1
            control = " ".join(reversed(q.split())) + " zq-control-%d" % k   # a sentence that is not in the text
            if found_in(control, text):
                control_hits += 1
    if control_hits:
        problems.append("false-quote control matched %d time(s): the quote check cannot tell true from false" % control_hits)
    if problems:
        print("refused (%d problem(s), nothing written):" % len(problems))
        for p in problems:
            print("  - " + p)
        return 1
    if a.check:
        print("CHECK OK: %d item(s) pass; quote check %d/%d found, control %d; nothing written" % (len(items), found, len(items),
                                                                                                    control_hits))
        return 0
    if a.usage_from:
        agent, model, tokens = usage_from_transcript(a.usage_from)
    else:
        agent, model, tokens = usage_of_own_seat()
    state = "done" if rows and items else "empty"     # nothing new, or nothing proposed: no report, no pointer
    line = dict(base, state=state, items_reported=len(items), agent=agent, model=model, tokens_new=tokens)
    # THE COMMIT (codex r1 M4). The terminal line and the seen lines name this attempt's own manifest; the manifest is
    # written LAST, atomically. Until it exists, those lines do not count (read_runs / read_seen): a write that fails
    # anywhere before it leaves the run open and consumes nothing - the same finish can run again, or the gate marks
    # the night failed at its deadline and the items are new the next night. A new name per attempt: a line of a
    # failed attempt can never be committed by a later one.
    man = os.path.join("runs", date, "manifest-%s.json" % os.urandom(6).hex())
    line["manifest"] = man
    chosen = set(ids)
    seen_lines = [{"id": r["id"], "kind": r["kind"], "title": r["title"][:200], "first_published": r["published"],
                   "first_seen_date": date, "reported": r["id"] in chosen, "report_date": date if r["id"] in chosen else None,
                   "sources": r.get("sources", []), "manifest": man} for r in rows.values()]
    try:
        write_text(os.path.join(rd, "items.json"), json.dumps(items, ensure_ascii=False, indent=1))   # finish writes the record
        line["items"] = os.path.join("runs", date, "items.json")
        if state == "done":
            options = [{"n": i, "kind": "item", "id": it["id"]} for i, it in enumerate(items, 1)]
            options += [{"n": len(items) + 1, "kind": "none"}, {"n": len(items) + 2, "kind": "later"}]
            if change_loop_due(runs, cfg):
                options.append({"n": len(items) + 3, "kind": "change"})
            write_text(os.path.join(rd, "options.json"), json.dumps(options))
            write_text(os.path.join(rd, "report.md"), render_report(date, line, items, rows, reads, options, runs, n, cfg))
            line["report"] = os.path.join("runs", date, "report.md")
        append_jsonl(runs_path(), line)
        for s in seen_lines:
            append_jsonl(seen_path(), s)
        write_text(os.path.join(record_dir(), man), json.dumps({"date": date, "committed_at": iso(n), "line": line,
                                                               "seen": [s["id"] for s in seen_lines]}, ensure_ascii=False))
    except OSError as e:
        print("FAILED to commit %s: %s - nothing is committed, nothing is seen; the run stays open (run the same finish "
              "again, or the gate marks the night failed at its deadline)" % (date, e))
        return 1
    try:      # the marker: the run stays committed even if its manifest is lost later (codex r2 R2-M1)
        append_jsonl(commits_path(), {"date": date, "manifest": man, "t": iso(n)})
    except OSError as e:
        print("note: committed by the manifest; the marker line was not written (%s)" % e)
    print("%s %s: %d proposed of %d new; quote check %d/%d found, control %d; tokens %s (%s / %s)"
          % (state.upper(), date, len(items), len(rows), found, len(items), control_hits, tokens, agent, model))
    return 0


def change_loop_due(runs, cfg):
    k = cfg["change_loop_after_reports_without_choice"]
    reports = [r["date"] for r in runs if r.get("state") == "done" and r.get("items_reported", 0) > 0][-k:]
    if len(reports) < k:
        return False
    chosen = set()
    for c in read_jsonl(os.path.join(record_dir(), "choices.jsonl")):
        opts = os.path.join(run_dir(c.get("report_date", "")), "options.json")
        if c.get("options") and os.path.exists(opts):
            kinds = {o["n"]: o["kind"] for o in json.load(open(opts, encoding="utf-8"))}
            if any(kinds.get(k) == "item" for k in c["options"]):    # "none" / "later" are not a choice of an item
                chosen.add(c["report_date"])
    return not any(d in chosen for d in reports)


def render_report(date, line, items, rows, reads, options, runs, n, cfg):
    caps = cfg["caps"]
    out = ["# Nightly research report - %s" % date, "",
           "Window from %s. Sources answered %d of %d. Items seen %d, new %d, proposed %d."
           % (line["window_start"], line["sources_ok"], line["sources_ok"] + line["sources_failed"], line["items_seen"],
              line["items_new"], len(items)),
           "Tokens: %s newly processed (target %d, stop line %d). The hard bounds are the code-bounded inputs and the %d s "
           "stop; the context self-read is a soft stop only." % (line["tokens_new"], caps["tokens_target"],
                                                                  caps["tokens_stop"], caps["hard_stop_secs"]),
           "Agent / model: %s / %s. Last 7 nights: %s." % (line["agent"], line["model"], nights_summary(runs, n.date())),
           "Every proposed item was READ (abstract or README, not the title); its key sentence was found word for word in "
           "what was read; false-quote control 0. Nothing was built or changed: choosing is the owner's.", ""]
    for i, it in enumerate(items, 1):
        r = rows[it["id"]]
        out += ["## %d. %s (%s, first published %s)" % (i, r["title"], it["id"], r["published"]),
                "- What: " + it["what"], "- Where it applies: " + it["where"], "- How it helps: " + it["helps"],
                "- Cost to try: " + it["cost"], "- Confidence: " + it["confidence"],
                "- Key sentence (checked against the %s): \"%s\"" % (reads[it["id"]]["kind"], norm(it["quote"]).strip('"')),
                "- Why it may not apply here: " + it["why_not"], "- Source: " + r.get("url", ""), ""]
    out += ["## QUESTION - which to build or apply? Answer with the numbers; several are allowed (e.g. 1,3).", ""]
    for o in options:
        if o["kind"] == "item":
            out.append("%d) build or apply item %d (%s)" % (o["n"], o["n"], o["id"]))
        elif o["kind"] == "none":
            out.append("%d) none this time (record only)" % o["n"])
        elif o["kind"] == "later":
            out.append("%d) later (ask again in 7 days)" % o["n"])
        else:
            out.append("%d) change the loop itself: one proposal row (sources, topics or caps); applied only after your answer"
                       % o["n"])
    more = line["items_new"] - len(items)
    out += ["", "Not proposed tonight: %d more new items, listed in rows.tsv." % max(more, 0)]
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------- head's verbs
def cmd_choice(a):
    n = now()
    opts = os.path.join(run_dir(a.date), "options.json")
    if not os.path.exists(opts):
        print("refused: no report with options for %s" % a.date)
        return 1
    table = {o["n"] for o in json.load(open(opts, encoding="utf-8"))}
    nums = [int(x) for x in re.findall(r"\d+", a.answer)]
    bad = [x for x in nums if x not in table]
    if not nums or bad:
        print("refused: the answer must name existing options %s; got %r" % (sorted(table), a.answer))
        return 1
    with store_locked(load_cfg()):
        append_jsonl(os.path.join(record_dir(), "choices.jsonl"),
                     {"report_date": a.date, "answer_raw": a.answer, "options": nums, "recorded_at": iso(n), "by": "head"})
    print("choice recorded for %s: %s" % (a.date, nums))
    return 0


def cmd_unfreeze(a):
    with store_locked(load_cfg()):
        append_jsonl(runs_path(), {"state": "unfrozen", "t": iso(now()), "by": a.by})
    print("unfrozen by %s" % a.by)
    return 0


def cmd_budget(a):
    _agent, _model, tokens = usage_of_own_seat()
    print(tokens if tokens is not None else "unknown")
    return 0


def cmd_status(a):
    for r in read_runs()[-8:]:
        print(json.dumps(r, ensure_ascii=False))
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(prog="javis_mgrloop.py", description="nightly research loop - finds and proposes only")
    sp = ap.add_subparsers(dest="verb", required=True)
    g = sp.add_parser("gate")
    g.add_argument("--no-fire", action="store_true", help="record the start but do not call cys schedule run-now (hand-fire)")
    for name in ("fetch", "prescreen", "privacy-scan"):
        x = sp.add_parser(name)
        x.add_argument("--run")
    x = sp.add_parser("read")
    x.add_argument("--run")
    x.add_argument("--id", required=True)
    x = sp.add_parser("finish")
    x.add_argument("--run")
    x.add_argument("--items", help="'-' = the JSON list on standard input (the agent's way: it writes no file); or a path")
    x.add_argument("--usage-from")
    x.add_argument("--fail")
    x.add_argument("--check", action="store_true", help="run every check of finish and write nothing")
    x = sp.add_parser("choice")
    x.add_argument("--date", required=True)
    x.add_argument("--answer", required=True)
    x = sp.add_parser("unfreeze")
    x.add_argument("--by", required=True)
    sp.add_parser("status")
    sp.add_parser("budget", help="read-only: the run seat's newly processed tokens so far, one number")
    a = ap.parse_args(argv)
    fn = {"gate": cmd_gate, "fetch": cmd_fetch, "prescreen": cmd_prescreen, "read": cmd_read, "finish": cmd_finish,
          "privacy-scan": cmd_privacy_scan, "choice": cmd_choice, "unfreeze": cmd_unfreeze, "status": cmd_status,
          "budget": cmd_budget}[a.verb]
    try:
        return fn(a)
    except javis_safe_io.Refused as e:
        if e.reason != "unsupported":
            raise            # a planted link, FIFO or hard link: the OSError goes where the old one went
        # Windows has no checked append, so every record append is refused there. Every verb writes its claim line
        # BEFORE it fires or sends, so nothing was fired or delivered after the refusal: end like guard() does.
        raise SystemExit("refused: the record cannot be appended to on this platform; nothing after it was done (%s)" % e)


if __name__ == "__main__":
    sys.exit(main())
