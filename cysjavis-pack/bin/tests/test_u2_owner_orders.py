#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_u2_owner_orders.py - 0.15.3 U2 (owner defect ledger row 13): a restored head gets its open owner orders back by itself,
and the completion guard names open owner orders when a task's completion passes.

  A restore   the SessionStart restore card, with NO environment variable set, shows the seat's open owner orders from the
              pack's own ledger (javis_open_orders.py store <pack>/round/_open_orders): a count and the newest order heads.
              A worker sees only the orders typed at its own seat. A closed order is not shown.
  B guard     when a task's completion passes the completion guard (verdict PASS), the guard records the seat's open owner orders
              in <task>.guard.json and raises ONE coalesced alert naming them; it never adds a block (exit 2 stays VERIFY_FAIL).
  C no flood  1,200 open orders print a count, the newest SUMMARY_NEWEST heads and '+N more' (card and guard, bounded size);
              zero open says 0; an unreadable ledger (folder or log not readable, store a link) says NOT READABLE, never 0/none;
              a damaged ledger (bad event line, order file gone) prints a WARNING; a write in progress is not damage.
Sealed: temporary directories, isolated HOME, no daemon (CYS_SURFACE_ID / CYS_SOCKET removed), live files untouched.
Output: PASS/FAIL lines; exit 1 on any failure; U2-OWNER-ORDERS-OK when all pass.
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
PACK_SRC = os.path.dirname(BIN)
CARD = os.path.join(BIN, "javis_restore_card.py")
LEDGER = os.path.join(BIN, "javis_open_orders.py")
fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" - " + str(detail)[:400]) if (detail and not cond) else ""))
    if not cond:
        fails.append(name)


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def wr(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


RC = load(CARD, "u2_restore_card")
OO = load(LEDGER, "u2_open_orders")
ROOT = tempfile.mkdtemp(prefix="u2-owner-orders-")
HOME = os.path.join(ROOT, "home")
os.makedirs(HOME, exist_ok=True)
T0 = 1795000000


def clean_env(extra):
    e = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL", "TMPDIR")}
    e["HOME"] = HOME
    e.update(extra)
    return e


def card_text(order_note):
    sec = {i + 1: "section %d text; %s" % (i + 1, order_note) for i in range(9)}
    return "\n".join("### %s\n%s" % (h, sec[i + 1]) for i, h in enumerate(RC.HEADERS)) + "\n"


def new_pack(name):
    pack = os.path.join(ROOT, name)
    os.makedirs(os.path.join(pack, "round"), exist_ok=True)
    RC.save(os.path.join(pack, "round", "SESSION_STATE.md"), card_text("head card") + "\nU2-TAIL\n", now=T0)
    RC.save(os.path.join(pack, "round", "WORKER_3_TODO.md"), card_text("worker card") + "\nU2-TAIL\n", now=T0)
    return pack


def order(pack, text, t, surface="605", role="master", sid="s-head"):
    pl = {"session_id": sid, "transcript_path": "/x/%s.jsonl" % sid, "cwd": "/x", "hook_event_name": "UserPromptSubmit",
          "prompt": text}
    assert OO.capture(pack, pl, {"CYS_SURFACE_ID": surface, "CYS_ROLE": role}, now=t)


def ingest(pack, t):
    return OO.ingest(pack, budget=20.0, now=t, ledger_paths=[], seats=[])


def oid_of(pack, needle):
    for o in OO.orders(pack).values():
        if needle in o.get("text", ""):
            return o["oid"]
    return None


def sample(name, text):
    """U2_SAMPLE_DIR set = keep a printed view as evidence (read by a reviewer); unset = nothing written."""
    d = os.environ.get("U2_SAMPLE_DIR")
    if d:
        wr(os.path.join(d, name), text)


def card_hook(pack, role, source="clear", now=T0 + 3300, env=None):
    e = clean_env({"CYS_ROLE": role, "CYS_PACK_DIR": pack})
    e.update(env or {})
    return subprocess.run([sys.executable, "-I", "-B", CARD, "hook", "--now", str(now)], input=json.dumps({"source": source}),
                          capture_output=True, text=True, env=e, timeout=60)


# ─── A restore ────────────────────────────────────────────────────────────────────────────────────────────────────
print("[A] restore card shows the seat's open owner orders with no environment variable")
PA = new_pack("pack-dept-dept-9")
order(PA, "U2-A old order: rebuild the release notes before the card.", T0 - 600)
order(PA, "U2-A new order: ship the fix after the card.", T0 + 600)
order(PA, "U2-A worker order typed at worker-3's seat.", T0 + 700, surface="611", role="worker-3", sid="s-w3")
order(PA, "U2-A closed order: already done.", T0 + 800)
ingest(PA, T0 + 900)
ids = {k: oid_of(PA, k) for k in ("old order", "new order", "worker order", "closed order")}
check("A0 rig: four orders captured", all(ids.values()), ids)
CLOSED = OO.close(PA, ids["closed order"], "master", "answered",
                  evidence="answered in round/_evidence/u2-rig/ANSWER.md line 1 (rig)", now=T0 + 850) \
    if ids["closed order"] else (False, "no id")
st = {k: OO.orders(PA).get(v, {}).get("state") for k, v in ids.items()}
check("A0b rig: three open, one closed", st == {"old order": "open", "new order": "open", "worker order": "open",
                                                  "closed order": "closed"}, st)
r = card_hook(PA, "master")
out = r.stdout
sample("A-head-card.txt", out)
check("A1 exit 0 and the card is printed whole", r.returncode == 0 and "U2-TAIL" in out, (r.returncode, r.stderr[-300:]))
check("A2 no 'order ledger not installed' line when the pack has its ledger", "not installed" not in out, out[:900])
check("A3 head card names the open order received after the card", bool(ids["new order"]) and ids["new order"] in out, out[:1500])
check("A4 head card names the open order older than the card (still open, maybe not in section 3)",
      bool(ids["old order"]) and ids["old order"] in out, out[:1500])
check("A5 head card gives the open count", "3 open" in out, out[:1500])
check("A6 a closed order is not named", bool(ids["closed order"]) and ids["closed order"] not in out, out[:1500])
check("A7 the orders block comes before the card body", 0 <= out.find(ids["new order"] or "?") < out.find("### 1 WHOLE QUESTION"),
      out[:1500])
r = card_hook(PA, "worker-3")
out = r.stdout
check("A8 worker card names the order typed at its own seat", bool(ids["worker order"]) and ids["worker order"] in out, out[:1500])
check("A9 worker card does not name the head's orders", (ids["new order"] or "?") not in out and (ids["old order"] or "?") not in out,
      out[:1500])
r = card_hook(PA, "master", source="resume")
check("A10 resume prints nothing (unchanged)", r.returncode == 0 and r.stdout == "", r.stdout[:200])
of = os.path.join(ROOT, "explicit-orders.jsonl")
wr(of, json.dumps({"id": "EXPLICIT-1", "at": RC._stamp_now(T0 + 60), "from": "owner", "text": "explicit source row"}) + "\n")
r = card_hook(PA, "master", env={"CYS_RESTORE_ORDERS_FILE": of})
check("A11 an explicit source still works as before (RECEIVED AFTER THIS CARD block)",
      "EXPLICIT-1" in r.stdout and "RECEIVED AFTER THIS CARD" in r.stdout, r.stdout[:900])

# ─── B guard ──────────────────────────────────────────────────────────────────────────────────────────────────────
print("[B] completion guard names open owner orders when a task's completion passes (mark, never a new block)")
import time as _time
GUARD_SRC = os.path.join(BIN, "javis_completion_guard.py")


def guard_rig(name):
    """A rig pack: a copy of this bin/ (the guard's event spool is <rig>/state/evt_spool.jsonl) that is also the ledger pack."""
    rig = os.path.join(ROOT, name)
    shutil.copytree(BIN, os.path.join(rig, "bin"), ignore=shutil.ignore_patterns("__pycache__", "tests"))
    os.makedirs(os.path.join(rig, "round"), exist_ok=True)
    root = os.path.join(rig, "jroot")
    tasks = os.path.join(root, "_round", "tasks")
    os.makedirs(tasks, exist_ok=True)
    shim = os.path.join(rig, "shim")
    os.makedirs(shim)
    status = os.path.join(rig, "status.json")
    sess = os.path.join(rig, "sess.jsonl")
    wr(sess, "{}\n")
    wr(status, json.dumps({"surfaces": [{"surface_id": 7, "role": "master", "usage": {
        "source": "statusline", "ctx_pct": 20.0, "ctx_tokens": 1000, "session_file": sess, "updated_at": _time.time()}}]}))
    # surface-role answers like the daemon (the guard's role label comes from it, not from CYS_ROLE)
    wr(os.path.join(shim, "cys"), '#!/bin/sh\ncase "$1" in\n  status) cat "%s" ;;\n  surface-role) echo "$U2_SHIM_ROLE" ;;\n'
       '  *) exit 0 ;;\nesac\n' % status)
    os.chmod(os.path.join(shim, "cys"), 0o755)
    boot = os.path.join(rig, "boot.marker")
    wr(boot, "boot\n")
    os.utime(boot, (_time.time() - 3600, _time.time() - 3600))
    return rig, root, tasks, shim, boot


def guard_task(tasks, tid, ok=True):
    spec = {"mode": "command", "cmd": "exit 0" if ok else "echo boom; exit 7",
            "pass_rule": {"kind": "exit_map", "pass_exits": [0]}, "timeout_s": 5}
    now = _time.strftime("%Y-%m-%dT%H:%M:%SZ", _time.gmtime())
    wr(os.path.join(tasks, "%s.json" % tid), json.dumps({"id": tid, "title": tid, "status": "in_progress", "created_at": now,
                                                         "updated_at": now, "verify_spec": spec}))
    wr(os.path.join(tasks, ".guard-claim.7"), json.dumps({"task_id": tid, "pid": os.getpid(), "pid_source": "test", "ts": now}))


def run_guard(rigt, role="master"):
    rig, root, _tasks, shim, boot = rigt
    e = clean_env({"GRILL_MARKER": os.path.join(root, ".grill-absent.json"), "JAVIS_ROOT": root,
                   "CYS_PROBE_RUNS": os.path.join(root, "probe_runs.jsonl"), "CYS_NO_AUTOSTART": "1",
                   "CYS_GUARD_BOOT_MARKER": boot, "CYS_GUARD_LIVENESS": "alive", "CYS_ROLE": role,
                   "CYS_GUARD_RESOURCE_ARGS": "--servers-override 0 --nodes-override 0 --load-override 0.0",
                   "JAVIS_WAKEUP_LIVENESS": "alive", "JAVIS_FASTFAIL_MAX": "99", "CYS_COMPLETION_GUARD": "1",
                   "CYS_SURFACE_ID": "7", "CYS_PACK_DIR": rig, "U2_SHIM_ROLE": role, "PATH": shim + os.pathsep + os.environ.get("PATH", "")})
    r = subprocess.run([sys.executable, os.path.join(rig, "bin", "javis_completion_guard.py")],
                       input=json.dumps({"stop_hook_active": False, "transcript_path": "/nonexistent.jsonl"}),
                       capture_output=True, text=True, env=e, timeout=120)
    return r


def gstate(rigt, tid):
    try:
        with open(os.path.join(rigt[2], "%s.guard.json" % tid), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def spool_text(rigt):
    p = os.path.join(rigt[0], "state", "evt_spool.jsonl")
    try:
        with open(p, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return ""


GB = guard_rig("guard-b")
order(GB[0], "U2-B open order one: finish the migration notes.", T0 + 10)
order(GB[0], "U2-B open order two: add the Windows check.", T0 + 20)
order(GB[0], "U2-B closed order: answered already.", T0 + 30)
ingest(GB[0], T0 + 40)
gids = {k: oid_of(GB[0], k) for k in ("order one", "order two", "closed order")}
OO.close(GB[0], gids["closed order"], "master", "answered", evidence="answered in round/_evidence/u2-rig/ANSWER.md (rig)",
         now=T0 + 50)
guard_task(GB[2], "T-U2")
r = run_guard(GB)
st = gstate(GB, "T-U2")
oo = st.get("open_orders") or {}
check("B0 rig: the task's verify passes (unchanged verdict PASS)", st.get("last_verdict") == "PASS", (r.returncode, st, r.stderr[-300:]))
check("B1 exit 0 - open orders MARK the completion, they never add a block (exit 2 stays VERIFY_FAIL only)", r.returncode == 0,
      (r.returncode, r.stderr[-300:]))
check("B2 guard.json records the open owner orders of the seat's view (count 2)", oo.get("state") == "ok" and oo.get("open") == 2,
      oo)
named = [x.get("id") for x in oo.get("newest") or []]
check("B3 the record names both open orders and not the closed one",
      gids["order one"] in named and gids["order two"] in named and gids["closed order"] not in named, named)
sp = spool_text(GB)
sample("B-guard-spool.jsonl", sp)
sample("B-guard-record.json", json.dumps(oo, ensure_ascii=False, indent=1))
check("B4 one alert names the open orders (event spool)", "open owner order" in sp and (gids["order two"] or "?") in sp, sp[-600:])
r2 = run_guard(GB)
check("B5 the same open set is alerted once (coalesced), the record stays", spool_text(GB).count("open owner order") == 1
      and (gstate(GB, "T-U2").get("open_orders") or {}).get("open") == 2, spool_text(GB)[-400:])
GZ = guard_rig("guard-zero")
guard_task(GZ[2], "T-ZERO")
r = run_guard(GZ)
oz = gstate(GZ, "T-ZERO").get("open_orders") or {}
check("B6 no ledger store: exit 0, recorded as absent, no alert", r.returncode == 0 and oz.get("state") == "absent"
      and "open owner order" not in spool_text(GZ), (r.returncode, oz, spool_text(GZ)[-300:]))
GF = guard_rig("guard-fail")
order(GF[0], "U2-B open order while the task fails.", T0 + 10)
ingest(GF[0], T0 + 20)
guard_task(GF[2], "T-FAIL", ok=False)
r = run_guard(GF)
check("B7 a failing verify still blocks exactly as before (exit 2 VERIFY_FAIL)", r.returncode == 2
      and gstate(GF, "T-FAIL").get("last_verdict") == "VERIFY_FAIL", (r.returncode, r.stderr[-300:]))

GS = guard_rig("guard-slow")
order(GS[0], "U2-B open order while the ledger read stalls.", T0 + 10)
ingest(GS[0], T0 + 20)
slow_mod = os.path.join(GS[0], "bin", "javis_open_orders.py")
with open(slow_mod, "a", encoding="utf-8") as f:       # the rig's copy only: a ledger read that stalls (an evicted file)
    f.write("\n\ndef open_summary(pack, role, newest=5):\n    import time\n    time.sleep(60)\n")
guard_task(GS[2], "T-SLOW")
t_slow = _time.time()
r = run_guard(GS)
t_slow = _time.time() - t_slow
os_ = gstate(GS, "T-SLOW").get("open_orders") or {}
print("INFO B8 guard with a stalled ledger read: %.2f s, rc %s" % (t_slow, r.returncode))
check("B8 a stalled ledger read does not hold the Stop hook: exit 0 within 10 s, verdict PASS, recorded as not read",
      r.returncode == 0 and t_slow < 10 and gstate(GS, "T-SLOW").get("last_verdict") == "PASS"
      and os_.get("state") == "unreadable" and "not read within" in (os_.get("detail") or ""), (r.returncode, t_slow, os_))

# ─── C no flood, unreadable is never none ─────────────────────────────────────────────────────────────────────────
print("[C] a count and the newest heads, never the whole list; unreadable or damaged is said, never 'none'")
import re as _re
ORDER_LINE = _re.compile(r"^- O-\S+ (OPEN|DONE-CLAIMED|CLAIMED)\b", _re.M)


def block_of(out):
    """The OPEN OWNER ORDERS block of a printed card (up to the card body)."""
    i = out.find("OPEN OWNER ORDERS")
    j = out.find("### 1 WHOLE QUESTION")
    return out[i:j] if 0 <= i < j else (out[i:] if i >= 0 else "")


FLOOD_N = 1200
PF = new_pack("pack-dept-dept-7")
t_ing = _time.time()
for i in range(FLOOD_N):
    order(PF, "U2-C flood order %04d: one owner order of many, kept open." % i, T0 - 86400 + i)
ingest(PF, T0)
t_ing = _time.time() - t_ing
sf = OO.open_summary(PF, "master")
check("C0 rig: %d open orders in the ledger" % FLOOD_N, sf.get("open") == FLOOD_N, {k: sf.get(k) for k in ("state", "open")})
t_card = _time.time()
r = card_hook(PF, "master")
t_card = _time.time() - t_card
out = r.stdout
blk = block_of(out)
sample("C-flood-card-block.txt", blk)
print("INFO C flood: ingest of %d captures %.2f s; card hook %.2f s; orders block %d chars; card output %d chars"
      % (FLOOD_N, t_ing, t_card, len(blk), len(out)))
check("C1 flood card gives the count", ("%d open" % FLOOD_N) in blk, blk[:600])
check("C2 flood card names exactly %d order heads (the newest), not the list" % OO.SUMMARY_NEWEST,
      len(ORDER_LINE.findall(blk)) == OO.SUMMARY_NEWEST and "flood order %04d" % (FLOOD_N - 1) in blk
      and "flood order 0000" not in blk, blk[:900])
check("C3 flood card says how many more and where the full list is", ("+%d more" % (FLOOD_N - OO.SUMMARY_NEWEST)) in blk
      and "open = the full list" in blk, blk[-400:])
check("C4 flood orders block stays short (< 1,500 characters) and the card stays under the printer cap",
      0 < len(blk) < 1500 and len(out) <= RC.HOOK_CAP, (len(blk), len(out), RC.HOOK_CAP))
GFL = guard_rig("guard-flood")
shutil.rmtree(os.path.join(GFL[0], "round"))
shutil.copytree(os.path.join(PF, "round"), os.path.join(GFL[0], "round"), symlinks=True)
guard_task(GFL[2], "T-FLOOD")
r = run_guard(GFL)
of_ = gstate(GFL, "T-FLOOD").get("open_orders") or {}
sp = spool_text(GFL)
summ = ""
for ln in sp.splitlines():
    try:
        summ = (json.loads(ln).get("payload") or {}).get("summary") or summ
    except ValueError:
        pass
sample("C-flood-guard-alert.txt", summ)
check("C5 flood guard: exit 0, count %d, %d heads recorded, one alert under 1,500 characters" % (FLOOD_N, OO.SUMMARY_NEWEST),
      r.returncode == 0 and of_.get("open") == FLOOD_N and len(of_.get("newest") or []) == OO.SUMMARY_NEWEST
      and 0 < len(summ) < 1500 and ("%d open owner order" % FLOOD_N) in summ, (r.returncode, of_.get("open"), len(summ)))

# zero open: the store exists, every order is closed
PZ = new_pack("pack-dept-dept-6")
order(PZ, "U2-C zero: the only order, answered.", T0 + 10)
ingest(PZ, T0 + 20)
OO.close(PZ, oid_of(PZ, "the only order"), "master", "answered", evidence="answered in round/_evidence/u2-rig/ANSWER.md (rig)",
         now=T0 + 30)
blk = block_of(card_hook(PZ, "master").stdout)
check("C6 zero open: the card says 0 open, names no order, says nothing of unreadable or damaged",
      "0 open" in blk and not ORDER_LINE.findall(blk) and "NOT READABLE" not in blk and "WARNING" not in blk, blk[:600])
GZ2 = guard_rig("guard-zero2")
shutil.rmtree(os.path.join(GZ2[0], "round"))
shutil.copytree(os.path.join(PZ, "round"), os.path.join(GZ2[0], "round"), symlinks=True)
guard_task(GZ2[2], "T-Z2")
r = run_guard(GZ2)
oz = gstate(GZ2, "T-Z2").get("open_orders") or {}
check("C7 zero open: the guard records ok/0 and raises no alert", r.returncode == 0 and oz.get("state") == "ok"
      and oz.get("open") == 0 and "open owner order" not in spool_text(GZ2) and "NOT READABLE" not in spool_text(GZ2),
      (r.returncode, oz))


def variant(name):
    """A copy of a small healthy ledger (2 open orders) to break in one way."""
    d = new_pack(name)
    order(d, "U2-C variant order alpha.", T0 + 10)
    order(d, "U2-C variant order beta.", T0 + 20)
    ingest(d, T0 + 30)
    return d, OO.store_dir(d)


def say_unreadable(blk):
    return "NOT READABLE" in blk and not _re.search(r"\b0 open\b", blk) and "none" not in blk.replace("not 'none'", "")


VU1, SU1 = variant("pack-dept-dept-u1")
os.chmod(os.path.join(SU1, "orders"), 0)
try:
    blk = block_of(card_hook(VU1, "master").stdout)
    s = OO.open_summary(VU1, "master")
finally:
    os.chmod(os.path.join(SU1, "orders"), 0o700)
check("C8 orders folder not readable: the card says NOT READABLE, never '0 open'", say_unreadable(blk), blk[:600])
check("C9 orders folder not readable: the summary state is unreadable", s.get("state") == "unreadable", s)

VU2, SU2 = variant("pack-dept-dept-u2")
os.chmod(os.path.join(SU2, "events.jsonl"), 0)
try:
    blk = block_of(card_hook(VU2, "master").stdout)
finally:
    os.chmod(os.path.join(SU2, "events.jsonl"), 0o600)
check("C10 event log not readable: NOT READABLE, never '0 open'", say_unreadable(blk), blk[:600])

VU3, SU3 = variant("pack-dept-dept-u3")
real = SU3 + ".real"
os.rename(SU3, real)
os.symlink(real, SU3)
blk = block_of(card_hook(VU3, "master").stdout)
check("C11 the store is a link: NOT READABLE (a link is never followed)", say_unreadable(blk), blk[:600])

VU4, SU4 = variant("pack-dept-dept-u4")
GU = guard_rig("guard-unreadable")
shutil.rmtree(os.path.join(GU[0], "round"))
shutil.copytree(os.path.join(VU4, "round"), os.path.join(GU[0], "round"), symlinks=True)
os.chmod(os.path.join(OO.store_dir(GU[0]), "orders"), 0)
guard_task(GU[2], "T-U")
try:
    r = run_guard(GU)
finally:
    os.chmod(os.path.join(OO.store_dir(GU[0]), "orders"), 0o700)
ou = gstate(GU, "T-U").get("open_orders") or {}
check("C12 guard with an unreadable ledger: exit 0, recorded unreadable, one alert saying NOT READABLE",
      r.returncode == 0 and ou.get("state") == "unreadable" and "NOT READABLE" in spool_text(GU), (r.returncode, ou))

VD1, SD1 = variant("pack-dept-dept-d1")
with open(os.path.join(SD1, "events.jsonl"), "rb") as f:
    lines = f.read().split(b"\n")
lines.insert(1, b"{this line is not json")
with open(os.path.join(SD1, "events.jsonl"), "wb") as f:
    f.write(b"\n".join(lines))
blk = block_of(card_hook(VD1, "master").stdout)
check("C13 a broken event line inside the log: counts shown with a WARNING naming the check command",
      "2 open" in blk and "WARNING" in blk and "verify = the event chain" in blk, blk[:700])

VD2, SD2 = variant("pack-dept-dept-d2")
os.remove(os.path.join(SD2, "orders", oid_of(VD2, "alpha") + ".json"))
blk = block_of(card_hook(VD2, "master").stdout)
check("C14 an order event whose order file is gone: WARNING (the count may be low), the other order still named",
      "WARNING" in blk and "1 open" in blk and (oid_of(VD2, "beta") or "?") in blk, blk[:700])

VL1, SL1 = variant("pack-dept-dept-l1")
with open(os.path.join(SL1, "events.jsonl"), "ab") as f:
    f.write(b'{"kind": "order", "oid": "O-torn')                     # a write in progress: no newline yet
blk = block_of(card_hook(VL1, "master").stdout)
check("C15 a torn LAST line (a write in progress) is not damage: 2 open, no WARNING", "2 open" in blk and "WARNING" not in blk,
      blk[:700])

VL2, SL2 = variant("pack-dept-dept-l2")
wr(os.path.join(SL2, "orders", "O-20991231T000000Z-0000000000.json"),
   json.dumps({"oid": "O-20991231T000000Z-0000000000", "text": "U2-C order file written, its event not yet", "at": T0 + 40}))
blk = block_of(card_hook(VL2, "master").stdout)
check("C16 an order file whose event is not written yet (ingest in progress) is not damage and not counted",
      "2 open" in blk and "WARNING" not in blk and "O-20991231T000000Z-0000000000" not in blk, blk[:700])

# ─── C (G-R1 case 2) control characters, a very long line, the worst-case block size ──────────────────────────────
VC, _SC = variant("pack-dept-dept-ctl")
order(VC, "U2-C ctl \x1b[2J\x1b[31mRED\x1b[0m\r\nsecond third\x85fourth\x07bell\x7fdel\tTAB end.", T0 + 40)
order(VC, "U2-C long " + ("x" * 60000) + " tail-not-shown", T0 + 50)
ingest(VC, T0 + 60)
blk = block_of(card_hook(VC, "master").stdout)
sample("C-ctl-long-block.txt", blk)
bad = sorted({hex(ord(c)) for c in blk if (ord(c) < 0x20 and c != "\n") or 0x7f <= ord(c) < 0xa0 or c in "  "})
check("C17 an order with control characters prints its first line clean (no ESC, CR, C1, U+2028, BEL, DEL in the block)",
      not bad and "U2-C ctl" in blk and "RED" in blk, (bad, blk[:500]))
longest = max((len(x) for x in blk.split("\n")), default=0)
check("C18 a 60,000-character order line is cut to the head cap (block < 1,500 characters, tail not shown)",
      "U2-C long xxx" in blk and "tail-not-shown" not in blk and len(blk) < 1500, (len(blk), longest))

deep = os.path.join(ROOT, "d" * 60, "e" * 60, "f" * 60)
os.makedirs(deep)
PW = os.path.join(deep, "pack-dept-dept-worst")
os.makedirs(os.path.join(PW, "round"))
big = card_text("worst card " + "w" * 300)
big = big + ("z" * max(0, RC.CARD_CAP - len(big) - 40)) + "\n"
RC.save(os.path.join(PW, "round", "SESSION_STATE.md"), big + "\nU2-TAIL\n", now=T0)
for i in range(7):
    order(PW, "U2-C worst %d " % i + ("y" * 400), T0 + 100 + i)
ingest(PW, T0 + 200)
with open(os.path.join(OO.store_dir(PW), "events.jsonl"), "ab") as f:          # damage too: the WARNING line is printed
    f.write(b"{broken line\n")
out = card_hook(PW, "master").stdout
blk = block_of(out)
sample("C-worst-card.txt", out)
print("INFO C19 worst case: card body %d chars; orders block %d chars; card output %d chars (HOOK_CAP %d)"
      % (len(big), len(blk), len(out), RC.HOOK_CAP))
check("C19 worst case (5 long heads, a 200-character pack path, the WARNING line, a full %d-character card): the card is NOT "
      "cut and the output stays under HOOK_CAP" % RC.CARD_CAP, "card cut at" not in out and "U2-TAIL" in out
      and "WARNING" in blk and len(out) <= RC.HOOK_CAP and len(blk) <= RC.ORDERS_MIN_ROOM + len(OO.tool_cmd(PW)),
      (len(blk), len(out), len(OO.tool_cmd(PW))))

# ─── C20 (G-R1 case 1) a write that lands between the reader's two reads is not damage ───────────────────────────────
VR, _SR = variant("pack-dept-dept-race")
_orig_load = OO._load_events
_hit = {"n": 0}


def _writer_between(sd, problems=None):
    """The ingest of one new order lands at the moment the reader reads the event log (the writer writes the order file, then
    the event): measured live as 208 false 'damaged' reads of 767 (scripts/race_stress.py)."""
    if _hit["n"] == 0:
        _hit["n"] += 1
        order(VR, "U2-C race order written during the read.", T0 + 70)
        ingest(VR, T0 + 80)
    return _orig_load(sd, problems)


OO._load_events = _writer_between
try:
    s = OO.open_summary(VR, "master")
finally:
    OO._load_events = _orig_load
check("C20 a write landing between the reader's two reads is not reported as damage", _hit["n"] == 1 and not s.get("damaged")
      and s.get("state") == "ok" and s.get("open") in (2, 3), s)

shutil.rmtree(ROOT, ignore_errors=True)
print("U2-OWNER-ORDERS-OK" if not fails else "FAILED: %d" % len(fails))
sys.exit(1 if fails else 0)
