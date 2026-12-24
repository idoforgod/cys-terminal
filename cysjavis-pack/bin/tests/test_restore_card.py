#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_restore_card.py - RESTORE CARD v1 (S1-RESTORE phase 2, unit 15a): template, save, machine check, SessionStart printer.

What it guards (the head's ruling ADDENDUM-1 2026-11-23, points 5.1-5.5):
  A contract   nine headers in order, whole question first; the shipped template file equals the module's template.
  B card file  master -> round/SESSION_STATE.md, every other role -> round/<ROLE>_TODO.md (cys todo-path naming).
  C save       top block after the TODO declaration / title; REPLACED, never appended; previous card kept as bounded history
               at the end; the rest of the file byte-identical; an unreadable file is never touched; writes even a bad card
               (a refusal would stop or slow a clear - priority 1) and reports the check as WARN lines with rc 0.
  D check      each machine item can fail (one cell per branch); the order-id inclusion is skipped without a ledger and says so;
               controls: an EMPTY card and a card missing an open order id are flagged, a wrong-whole-question card passes
               (the stated limit).
  E printer    source startup / clear / compact print the card whole as its own output under 10,000 characters; resume and
               no role print nothing; exit 0 always; the shell hook prints the same and nothing else.
  F 15a-2      (ADDENDUM-2, 2026-11-24) what CODE knows and no card writer has to remember: the printer states the card's age
               ("CARD SAVED <stamp> - <age> before this session start"), says when the seat's own earlier session has records
               after the card ("THE SEAT WORKED <n> AFTER THIS CARD"), and lists the orders an optional ledger source (file or
               command; unit 14) holds after the card's stamp under "RECEIVED AFTER THIS CARD - not in the card below"; with no
               source it prints "order ledger not installed - orders after <stamp> are not shown". Never a failure: exit 0.
  I REFL-CARD  a damaged or missing end line never lets a save move or drop the text after it (rc 0, said in a WARN); the
               printed save line, run by bash, writes the named file (space, backslash, quote; Windows branch modelled); both
               SessionStart hooks of this unit print UTF-8 under a forced code page (skipped, said, where the host has none).
Sealed: temporary directories, isolated HOME, no daemon (CYS_SURFACE_ID / CYS_SOCKET removed), live files untouched.
Output: PASS/FAIL lines; exit 1 on any failure; RESTORE-CARD-OK when all pass.
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
PACK_SRC = os.path.dirname(BIN)
MODULE = os.path.join(BIN, "javis_restore_card.py")
HOOK = os.path.join(PACK_SRC, "hooks", "restore-card.sh")
TEMPLATE = os.path.join(PACK_SRC, "round", "RESTORE_CARD_TEMPLATE.md")
fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" - " + str(detail)[:300]) if (detail and not cond) else ""))
    if not cond:
        fails.append(name)


def load():
    spec = importlib.util.spec_from_file_location("javis_restore_card_under_test", MODULE)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def wr(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def rd(path):
    with open(path, "r", encoding="utf-8") as f:
        return f.read()


def good_card(root, over=None):
    ticket = os.path.join(root, "round", "tickets", "TICKET-X.md")
    wr(ticket, "ticket\n") if not os.path.exists(ticket) else None
    sec = {
        1: "Owner order O-1 block 1: why restored seats lose the whole question. Verbatim: %s. END: card shipped." % ticket,
        2: "mission S1 -> unit 15a -> step 2 of 9; stages 1-6 of the mission named in the ticket.",
        3: "O-1 (3 open): in work now: save tool, hook, check. Full list: python3 bin/orders.py list --open",
        4: "Write the hook wrapper; assigned by head 2026-11-23 23:08, %s" % ticket,
        5: "waits on: head ruling. waits on me: none",
        6: "- DECIDED: one module for save, check, hook\n- RULED OUT: multi-line RESUME\n- FILE: %s" % ticket,
        7: "branch s1-restore from 67ff59c2; do not redo phase 1 scoring",
        8: "no push; no javis_preflight.py row",
        9: "TODO round/WORKER_4_TODO.md; evidence round/_evidence/S1-RESTORE/",
    }
    sec.update(over or {})
    return "\n".join("### %s\n%s" % (h, sec[i + 1]) for i, h in enumerate(MOD.HEADERS)) + "\n"


def run_cli(args, stdin="", env=None, timeout=30):
    e = dict(os.environ)
    for k in ("CYS_SURFACE_ID", "JAVIS_SURFACE_ID", "AITERM_SURFACE_ID", "CYS_SOCKET", "AITERM_SOCKET", "JAVIS_SOCKET"):
        e.pop(k, None)
    e.update(env or {})
    return subprocess.run([sys.executable, "-I", "-B", MODULE] + args, input=stdin, capture_output=True, text=True,
                          env=e, timeout=timeout)


def run_hook(stdin, env, timeout=30):
    e = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL", "TMPDIR")}
    e.update(env)
    return subprocess.run(["/bin/sh", HOOK], input=stdin, capture_output=True, text=True, env=e, timeout=timeout)


if not os.path.isfile(MODULE):
    check("module exists: cysjavis-pack/bin/javis_restore_card.py", False, MODULE)
    sys.exit(1)
MOD = load()
ROOT = tempfile.mkdtemp(prefix="restore-card-test-")
os.environ["HOME"] = os.path.join(ROOT, "home")
os.makedirs(os.environ["HOME"], exist_ok=True)
PACK = os.path.join(ROOT, "pack")
os.makedirs(os.path.join(PACK, "round"), exist_ok=True)

# ─── A contract ─────────────────────────────────────────────────────────────────────────────────────────────────
print("[A] contract")
check("A1 nine headers numbered 1..9", [h.split(" ", 1)[0] for h in MOD.HEADERS] == [str(i) for i in range(1, 10)])
check("A1 whole question first", MOD.HEADERS[0] == "1 WHOLE QUESTION")
check("A1 nine hints", len(MOD.HINTS) == 9 and all(h.startswith("(") for h in MOD.HINTS))
check("A2 shipped template file equals the module template", os.path.isfile(TEMPLATE) and rd(TEMPLATE) == MOD.template_body(),
      TEMPLATE)
check("A3 cap 3,500 and printer cap under 10,000", MOD.CARD_CAP == 3500 and MOD.HOOK_CAP < 10000)
r = run_cli(["template"], env={"CYS_ROLE": "worker-4", "CYS_PACK_DIR": PACK})
want_file = os.path.join(PACK, "round", "WORKER_4_TODO.md")
check("A4 template CLI rc 0", r.returncode == 0, r.stderr)
pos = [r.stdout.find("### " + h) for h in MOD.HEADERS]
check("A4 template prints the nine headers in order", all(p >= 0 for p in pos) and pos == sorted(pos), pos)
check("A4 template names the role's card file and the save command", want_file in r.stdout and " save --file " in r.stdout,
      r.stdout[-400:])
r = run_cli(["template"], env={"CYS_ROLE": "master", "CYS_PACK_DIR": PACK})
check("A5 template for master names SESSION_STATE.md", os.path.join(PACK, "round", "SESSION_STATE.md") in r.stdout)

# ─── B card file ────────────────────────────────────────────────────────────────────────────────────────────────
print("[B] card file")
check("B1 worker-2", MOD.card_file("worker-2", PACK) == os.path.join(PACK, "round", "WORKER_2_TODO.md"))
check("B1 master", MOD.card_file("master", PACK) == os.path.join(PACK, "round", "SESSION_STATE.md"))
check("B1 cso-1", MOD.card_file("cso-1", PACK) == os.path.join(PACK, "round", "CSO_1_TODO.md"))
proj = os.path.join(ROOT, "proj")
wr(os.path.join(proj, "_round", "REVIEWER_CODEX_TODO.md"), "x\n")
check("B2 project _round used when the pack file is absent",
      MOD.card_file("reviewer-codex", PACK, cwd=proj) == os.path.join(proj, "_round", "REVIEWER_CODEX_TODO.md"))
check("B2 pack path when neither exists", MOD.card_file("planner", PACK, cwd=proj) == os.path.join(PACK, "round", "PLANNER_TODO.md"))

# ─── C save ─────────────────────────────────────────────────────────────────────────────────────────────────────
print("[C] save")
todo = os.path.join(PACK, "round", "WORKER_9_TODO.md")
decl = "<!-- javis:todo v1 owner=worker-9 scope=pack lane=L status=active since=2026-11-23 -->"
body_old = "# WORKER_9 TODO - lane L\n\nAssigned by: head.\n\n- [ ] step one\n- [x] step two\n\n## Notes\n- kept line\n"
wr(todo, decl + "\n" + body_old)
card1 = good_card(PACK)
r = run_cli(["save", "--file", todo], stdin=card1, env={"CYS_PACK_DIR": PACK})
t1 = rd(todo)
lines = t1.split("\n")
check("C1 save rc 0", r.returncode == 0, r.stderr)
check("C1 declaration stays line 1", lines[0] == decl, lines[0])
check("C1 title stays line 2", lines[1] == "# WORKER_9 TODO - lane L", lines[1])
check("C1 card block follows the preamble", MOD.BEGIN_RE.match(lines[3] if len(lines) > 3 else "") is not None, lines[:5])
check("C1 rest of the file kept in order after the card",
      "Assigned by: head.\n\n- [ ] step one\n- [x] step two\n\n## Notes\n- kept line" in t1)
check("C1 check OK on a good card", "CHECK: OK" in r.stdout, r.stdout)
check("C1 no temp file left", not [n for n in os.listdir(os.path.dirname(todo)) if n.endswith(".tmp")])
time.sleep(1.1)
card2 = good_card(PACK, {4: "WAIT for head ruling on the hook row"})
r = run_cli(["save", "--file", todo], stdin=card2, env={"CYS_PACK_DIR": PACK})
t2 = rd(todo)
check("C2 second save rc 0", r.returncode == 0, r.stderr)
check("C2 exactly one active card", sum(1 for ln in t2.split("\n") if MOD.BEGIN_RE.match(ln)) == 1)
pre, act, at_top, rest, hist = MOD.split_file(t2)
check("C2 active card is the new one and at the top", at_top and "WAIT for head ruling" in "\n".join(act or []))
check("C2 previous card kept as one history block", len(hist) == 1 and "Write the hook wrapper" in "\n".join(hist[0]))
check("C2 history sits after the rest of the file", t2.find("## Notes") < t2.find("restore-card v1 previous"))
check("C2 rest still byte-identical", "Assigned by: head.\n\n- [ ] step one\n- [x] step two\n\n## Notes\n- kept line" in t2)
for k in range(4):
    MOD.save(todo, good_card(PACK, {7: "save number %d" % k}), now=time.time() + 10 * (k + 1))
_p, _a, _t, _r, hist = MOD.split_file(rd(todo))
check("C3 history bounded to %d blocks" % MOD.HISTORY_KEEP, len(hist) == MOD.HISTORY_KEEP, len(hist))
check("C3 newest history first", "save number 2" in "\n".join(hist[0]), hist[0][:3])
big = good_card(PACK, {7: "x" * 5000})
r = run_cli(["save", "--file", todo], stdin=big, env={"CYS_PACK_DIR": PACK})
check("C4 oversize card is still written, rc 0", r.returncode == 0 and "x" * 5000 in rd(todo), r.stderr)
check("C4 oversize card reported as WARN", "WARN: card is" in r.stdout, r.stdout)
r = run_cli(["save", "--file", todo], stdin="", env={"CYS_PACK_DIR": PACK})
check("C5 empty card is written (never blocks), rc 0", r.returncode == 0, r.stderr)
check("C5 empty card reported as WARN", "WARN: missing header" in r.stdout, r.stdout)
bad = os.path.join(PACK, "round", "WORKER_8_TODO.md")
with open(bad, "wb") as f:
    f.write(b"\xff\xfe broken \x00 bytes")
before = open(bad, "rb").read()
r = run_cli(["save", "--file", bad], stdin=card1, env={"CYS_PACK_DIR": PACK})
check("C6 unreadable existing file: rc 1", r.returncode == 1, (r.returncode, r.stderr))
check("C6 unreadable existing file left byte-identical", open(bad, "rb").read() == before)
wrapped = "%s\n%s\n%s%s\n" % (MOD.BEGIN_FMT % "2026-01-01T00:00:00Z", MOD.TITLE, card1, MOD.END_LINE)
MOD.save(todo, wrapped)
t7 = rd(todo)
check("C7 markers inside the input are not nested", t7.count("restore-card v1 begin") == 1 and t7.count(MOD.END_LINE) == 1)
newf = os.path.join(PACK, "round", "WORKER_7_TODO.md")
rc, info = MOD.save(newf, card1)
check("C8 save creates a missing file with the card at the top", rc == 0 and MOD.split_file(rd(newf))[2] is True)
sess = os.path.join(PACK, "round", "SESSION_STATE.md")
wr(sess, "# SESSION_STATE.md\n\nold head notes line\n")
MOD.save(sess, card1)
ts = rd(sess)
check("C9 SESSION_STATE title kept first, card second", ts.startswith("# SESSION_STATE.md\n\n<!-- restore-card v1 begin"), ts[:80])

# ─── D check ────────────────────────────────────────────────────────────────────────────────────────────────────
print("[D] check")


def wrap(card, stamp="2026-11-23T14:00:00Z", before="", after=""):
    return before + "%s\n%s\n%s%s\n" % (MOD.BEGIN_FMT % stamp, MOD.TITLE, card, MOD.END_LINE) + after


cp = os.path.join(PACK, "round", "WORKER_5_TODO.md")
g = MOD.check_text(wrap(good_card(PACK)), card_path=cp)
check("D1 good card: ok, no warning", g["ok"] and not g["warn"], g)
check("D2 no card block", not MOD.check_text("# title\n\nnothing\n")["ok"])
r = MOD.check_text(wrap(good_card(PACK), before="# T\n\nsome text first\n\n"), card_path=cp)
check("D3 card not at the top is flagged", any("not the top block" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK).replace("### 5 WAITING\n", "")), card_path=cp)
check("D4 missing header flagged", any("missing header" in w and "5 WAITING" in w for w in r["warn"]), r)
swapped = good_card(PACK).replace("### 7 MUST REMEMBER", "### 7 TMP").replace("### 8 PROHIBITIONS", "### 7 MUST REMEMBER") \
    .replace("### 7 TMP", "### 8 PROHIBITIONS")
r = MOD.check_text(wrap(swapped), card_path=cp)
check("D4 headers out of order flagged", any("order" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {5: ""})), card_path=cp)
check("D5 empty section flagged", any("section 5 WAITING is empty" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {5: "none"})), card_path=cp)
check("D5 'none' is accepted", r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK, {7: MOD.HINTS[6]})), card_path=cp)
check("D6 template hint left in place flagged", any("template hint" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {9: "y" * 4000})), card_path=cp)
check("D7 size over the cap flagged", any("characters (cap 3500)" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK), stamp="2026-11-23T14:00:00Z"), card_path=cp, cycle_start=1795000000.0 + 10 ** 7)
check("D8 stamp older than the cycle start flagged", any("older than the cycle start" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK), stamp="2026-11-23T14:00:00Z"), card_path=cp,
                   cycle_start=MOD._stamp_epoch("2026-11-23T14:00:00Z") - 5)
check("D8 stamp newer than the cycle start passes", r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK)), card_path=cp, cycle_start=None)
check("D8 no cycle start: stamp item skipped and said", any("stamp vs cycle start: skipped" in s for s in r["skipped"]), r)
r = MOD.check_text(wrap(good_card(PACK), stamp="garbage"), card_path=cp, cycle_start=100.0)
check("D8 unreadable stamp flagged when a cycle start is given", any("stamp missing or unreadable" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {1: "the owner asked for it; END: done"})), card_path=cp)
check("D9 section 1 without an existing path flagged", any("section 1" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {1: "order in round/tickets/TICKET-X.md (relative)"})), card_path=cp)
check("D9 relative path resolved against the card's folders", r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK, {1: "order at /nonexistent/zz/TICKET.md"})), card_path=cp)
check("D9 absolute path that does not exist flagged", any("section 1" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {4: "keep going on the build"})), card_path=cp)
check("D10 section 4 without a source path flagged", any("section 4" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK, {4: "WAIT for the head's ruling"})), card_path=cp)
check("D10 section 4 WAIT accepted without a path", r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK)), card_path=cp, open_order_ids=None)
check("D11 no ledger: order-id inclusion skipped and said", MOD.ORDERS_SKIPPED in r["skipped"] and r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK)), card_path=cp, open_order_ids=["O-1", "O-77"])
check("D11 missing open order id flagged by id", any("O-77" in w for w in r["warn"]) and not any("O-1," in w for w in r["warn"]), r)
r = MOD.check_text(wrap(good_card(PACK)), card_path=cp, open_order_ids=["O-1"])
check("D11 all open order ids present passes", r["ok"], r)
six = "\n".join(["- DECIDED: d%d" % i for i in range(4)] + ["- RULED OUT: r1", "- FILE: x"])
r = MOD.check_text(wrap(good_card(PACK, {6: six})), card_path=cp)
check("D12 four DECIDED lines flagged", any("section 6" in w for w in r["warn"]), r)
six = "\n".join(["- DECIDED: d1"] + ["- RULED OUT: r%d" % i for i in range(4)])
r = MOD.check_text(wrap(good_card(PACK, {6: six})), card_path=cp)
check("D12 four RULED OUT lines flagged", any("section 6" in w for w in r["warn"]), r)
r = MOD.check_text(wrap(""), card_path=cp)
check("D13 control EMPTY card flagged", not r["ok"] and any("missing header" in w for w in r["warn"]), r)
wrongq = good_card(PACK, {1: "Port the HUD to Windows (wrong whole question on purpose); verbatim %s" %
                               os.path.join(PACK, "round", "tickets", "TICKET-X.md")})
r = MOD.check_text(wrap(wrongq), card_path=cp)
check("D13 control WRONG-whole-question card passes the machine check (the stated limit)", r["ok"], r)
r = MOD.check_text(wrap(good_card(PACK)), card_path=cp, open_order_ids=["O-1", "O-20000101T000000Z-00000000"])
check("D13 control card missing an open order id flagged", not r["ok"], r)
r = run_cli(["check", "--file", sess], env={"CYS_PACK_DIR": PACK})
check("D14 check CLI rc 0 on a good card", r.returncode == 0, (r.returncode, r.stdout, r.stderr))
oj = os.path.join(ROOT, "orders.json")
wr(oj, json.dumps(["O-404"]))
r = run_cli(["check", "--file", sess, "--orders-json", oj], env={"CYS_PACK_DIR": PACK})
check("D14 check CLI rc 3 with a warning", r.returncode == 3 and "O-404" in r.stdout, (r.returncode, r.stdout))

# ─── E printer ──────────────────────────────────────────────────────────────────────────────────────────────────
print("[E] SessionStart printer")
hp = os.path.join(ROOT, "hookpack")
os.makedirs(os.path.join(hp, "round"), exist_ok=True)
MOD.save(os.path.join(hp, "round", "WORKER_3_TODO.md"), good_card(hp) + "\nTAIL-SENTINEL-77\n")
for src in ("startup", "clear", "compact"):
    r = run_cli(["hook"], stdin=json.dumps({"source": src, "cwd": ROOT}), env={"CYS_ROLE": "worker-3", "CYS_PACK_DIR": hp})
    ok_all = all(("### " + h) in r.stdout for h in MOD.HEADERS) and "TAIL-SENTINEL-77" in r.stdout
    check("E1 %s: card printed whole" % src, r.returncode == 0 and ok_all, (r.returncode, r.stdout[:200], r.stderr))
    check("E1 %s: under 10,000 characters" % src, len(r.stdout) < 10000, len(r.stdout))
    check("E1 %s: names the role and source" % src, "role=worker-3 source=%s" % src in r.stdout)
r = run_cli(["hook"], stdin=json.dumps({"source": "resume"}), env={"CYS_ROLE": "worker-3", "CYS_PACK_DIR": hp})
check("E2 resume prints nothing, exit 0", r.returncode == 0 and r.stdout == "", (r.returncode, r.stdout[:100]))
MOD.save(os.path.join(hp, "round", "WORKER_6_TODO.md"), good_card(hp, {7: "z" * 50000}))
r = run_cli(["hook"], stdin=json.dumps({"source": "clear"}), env={"CYS_ROLE": "worker-6", "CYS_PACK_DIR": hp})
check("E3 oversize card cut under the cap with a pointer", r.returncode == 0 and len(r.stdout) <= MOD.HOOK_CAP
      and "card cut at" in r.stdout, (r.returncode, len(r.stdout)))
r = run_cli(["hook"], stdin=json.dumps({"source": "startup"}), env={"CYS_ROLE": "worker-404", "CYS_PACK_DIR": hp})
check("E4 no card file: one line naming the file, exit 0", r.returncode == 0 and r.stdout.count("\n") == 1
      and "WORKER_404_TODO.md" in r.stdout, r.stdout)
r = run_cli(["hook"], stdin=json.dumps({"source": "startup"}), env={"CYS_ROLE": "", "CYS_PACK_DIR": hp})
check("E5 no role: nothing printed, exit 0", r.returncode == 0 and r.stdout == "", r.stdout[:100])
r = run_cli(["hook"], stdin="{not json", env={"CYS_ROLE": "worker-3", "CYS_PACK_DIR": hp})
check("E6 malformed hook input restores as startup", r.returncode == 0 and "source=startup" in r.stdout, r.stdout[:120])
r = run_cli(["hook", "--role", ""], stdin=json.dumps({"source": "clear"}), env={"CYS_ROLE": "worker-3", "CYS_PACK_DIR": hp})
check("E7 an explicit empty --role is not replaced by the env", r.returncode == 0 and r.stdout == "", r.stdout[:100])
check("E8 shell hook exists", os.path.isfile(HOOK), HOOK)
if os.path.isfile(HOOK):
    henv = {"HOME": os.environ["HOME"], "CYS_ROLE": "worker-3", "CYS_PACK_DIR": hp}
    for src in ("startup", "clear", "compact"):
        t0 = time.time()
        r = run_hook(json.dumps({"source": src, "cwd": ROOT}), henv)
        dt = time.time() - t0
        check("E8 shell hook %s: exit 0" % src, r.returncode == 0, (r.returncode, r.stderr[-300:]))
        check("E8 shell hook %s: stdout is exactly the printer text" % src,
              r.stdout.startswith("[RESTORE CARD] role=worker-3 source=%s" % src) and "TAIL-SENTINEL-77" in r.stdout
              and len(r.stdout) < 10000, r.stdout[:200])
        check("E8 shell hook %s: within 10 s" % src, dt < 10, dt)
    r = run_hook(json.dumps({"source": "resume"}), henv)
    check("E9 shell hook resume: exit 0, no stdout", r.returncode == 0 and r.stdout == "", (r.returncode, r.stdout[:100]))
    r = run_hook(json.dumps({"source": "clear"}), {"HOME": os.environ["HOME"], "CYS_ROLE": "worker-3",
                                                     "CYS_PACK_DIR": hp, "PATH": "/nonexistent-bin"})
    check("E10 shell hook without python on PATH: exit 0, no stdout", r.returncode == 0 and r.stdout == "",
          (r.returncode, r.stdout[:100], r.stderr[-200:]))

# ─── F 15a-2: card age, the seat's later session records, orders received after the card ────────────────────────
print("[F] 15a-2 printer: age, session, orders after the card")
T0 = 1795000000
fp = os.path.join(ROOT, "f-pack")
os.makedirs(os.path.join(fp, "round"), exist_ok=True)
fcard = os.path.join(fp, "round", "WORKER_3_TODO.md")
MOD.save(fcard, good_card(fp) + "\nF-TAIL-SENTINEL\n", now=T0)
STAMP0 = MOD._stamp_now(T0)
FENV = {"CYS_ROLE": "worker-3", "CYS_PACK_DIR": fp}


def stamp(t):
    return MOD._stamp_now(t)


def iso_ms(t):
    return time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(t)) + ".250Z"


def iso_s(t):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t))


def hook(payload, extra=None, env=None, now=T0 + 3300):
    e = dict(FENV)
    e.update(env or {})
    return run_cli(["hook", "--now", str(now)] + (extra or []), stdin=json.dumps(payload), env=e)


def write_transcript(path, rows):
    wr(path, "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))


def pointer_file(pack, role_stem):
    return os.path.join(pack, "round", "_restore_card", "%s.session.json" % role_stem)


def set_pointer(pack, role_stem, sessions):
    wr(pointer_file(pack, role_stem), json.dumps({"sessions": sessions}))


def reset_pointer():
    shutil.rmtree(os.path.join(fp, "round", "_restore_card"), ignore_errors=True)


r = hook({"source": "startup"})
check("F1 age line: CARD SAVED <stamp> - 55 min before this session start",
      ("CARD SAVED %s - 55 min before this session start" % STAMP0) in r.stdout, r.stdout[:400])
check("F1 the card is still printed whole after the new lines", r.returncode == 0 and "F-TAIL-SENTINEL" in r.stdout
      and all(("### " + h) in r.stdout for h in MOD.HEADERS), r.stdout[-200:])
check("F1 the age line comes before the card", 0 < r.stdout.find("CARD SAVED") < r.stdout.find("### 1 WHOLE QUESTION"))
for secs, want in ((41, "41 s before"), (11100, "3 h 05 min before"), (187200, "2 d 04 h before")):
    r = hook({"source": "clear"}, now=T0 + secs)
    check("F2 age text %s" % want, ("- %s this session start" % want) in r.stdout, r.stdout[:300])
r = hook({"source": "clear"}, now=T0 - 600)
check("F2 a stamp later than the session start is said, not shown as an age", "AFTER this session start" in r.stdout
      and "before this session start" not in r.stdout, r.stdout[:300])
nostamp = os.path.join(fp, "round", "WORKER_8_TODO.md")
wr(nostamp, "<!-- restore-card v1 begin saved=garbage -->\n%s\n%s%s\n" % (MOD.TITLE, good_card(fp), MOD.END_LINE))
r = hook({"source": "clear"}, env={"CYS_ROLE": "worker-8"})
check("F2 unreadable stamp: age unknown said, card still printed", "age unknown" in r.stdout and "### 9 MORE" in r.stdout,
      r.stdout[:300])

tr_old = os.path.join(ROOT, "f-sessions", "old.jsonl")
tr_new = os.path.join(ROOT, "f-sessions", "new.jsonl")
write_transcript(tr_old, [
    {"type": "user", "timestamp": iso_ms(T0 + 60), "message": {"content": "go"}},
    {"type": "assistant", "timestamp": iso_ms(T0 + 3286), "message": {"content": []}},
    {"type": "attachment", "timestamp": iso_ms(T0 + 88888)},
    {"type": "user", "isCompactSummary": True, "timestamp": iso_ms(T0 + 99999), "message": {"content": "summary"}},
    {"type": "system", "subtype": "compact_boundary", "timestamp": iso_ms(T0 + 99998)},
])
write_transcript(tr_new, [])
set_pointer(fp, "WORKER_3", [{"session_id": "old", "transcript_path": tr_old, "seen": T0 - 100}])
r = hook({"source": "startup", "session_id": "new", "transcript_path": tr_new})
want = "THE SEAT WORKED 54 min AFTER THIS CARD (newest session record %s)" % stamp(T0 + 3286)
check("F3 earlier session has records after the card: one line with the duration and the record time", want in r.stdout,
      r.stdout[:500])
check("F3 the line says that work is not in the card", "NOT in the card below" in r.stdout, r.stdout[:500])
check("F3 a compact-summary row and a non-conversation row are not the newest record",
      want in r.stdout and stamp(T0 + 99999) not in r.stdout and stamp(T0 + 88888) not in r.stdout, r.stdout[:500])
pf = pointer_file(fp, "WORKER_3")
ptr = json.loads(rd(pf)) if os.path.isfile(pf) else {}
ids = [s.get("session_id") for s in ptr.get("sessions", [])]
check("F8 the hook records the starting session first and keeps the earlier one", ids[:2] == ["new", "old"], ids)

for gap, worked in ((41, False), (299, False), (300, True)):
    write_transcript(tr_old, [{"type": "assistant", "timestamp": iso_s(T0 + gap), "message": {"content": []}}])
    set_pointer(fp, "WORKER_3", [{"session_id": "old", "transcript_path": tr_old, "seen": T0 - 100}])
    r = hook({"source": "clear", "session_id": "new", "transcript_path": tr_new})
    check("F4 record %d s after the save: WORKED line %s" % (gap, "printed" if worked else "not printed"),
          ("THE SEAT WORKED" in r.stdout) == worked and "CARD SAVED" in r.stdout, r.stdout[:400])
    if not worked:
        check("F4 %d s: says where the session records end" % gap, "Session records end" in r.stdout
              and stamp(T0 + gap) in r.stdout, r.stdout[:400])
reset_pointer()
r = hook({"source": "startup", "session_id": "new", "transcript_path": tr_new})
check("F5 no earlier session known: said in one line, no WORKED claim", "Earlier session record not found" in r.stdout
      and "THE SEAT WORKED" not in r.stdout, r.stdout[:400])
reset_pointer()
write_transcript(tr_old, [{"type": "assistant", "timestamp": iso_ms(T0 + 3000), "message": {"content": []}}])
r = hook({"source": "compact", "session_id": "old", "transcript_path": tr_old})
check("F6 compact: the seat's own (same) session is read", "THE SEAT WORKED 50 min AFTER THIS CARD" in r.stdout, r.stdout[:400])
set_pointer(fp, "WORKER_3", [{"session_id": "old", "transcript_path": tr_old, "seen": T0 - 100}])
r = hook({"source": "startup", "session_id": "old", "transcript_path": tr_old})
check("F7 startup on the same transcript file: not counted as earlier work", "THE SEAT WORKED" not in r.stdout
      and "Earlier session record not found" in r.stdout, r.stdout[:400])
tr_child = os.path.join(ROOT, "f-sessions", "child.jsonl")
write_transcript(tr_child, [{"type": "assistant", "timestamp": iso_ms(T0 + 400), "message": {"content": []}}])
write_transcript(tr_old, [{"type": "assistant", "timestamp": iso_ms(T0 + 7200), "message": {"content": []}}])
set_pointer(fp, "WORKER_3", [{"session_id": "child", "transcript_path": tr_child, "seen": T0 + 10},
                             {"session_id": "old", "transcript_path": tr_old, "seen": T0 - 100}])
r = hook({"source": "startup", "session_id": "new", "transcript_path": tr_new}, now=T0 + 9000)
check("F8 a child session recorded last does not hide the seat's later record (newest over the kept sessions)",
      "THE SEAT WORKED 2 h 00 min AFTER THIS CARD" in r.stdout, r.stdout[:400])
set_pointer(fp, "WORKER_3", [{"session_id": "s%d" % i, "transcript_path": tr_old, "seen": T0} for i in range(9)])
hook({"source": "clear", "session_id": "new", "transcript_path": tr_new})
kept = json.loads(rd(pf)).get("sessions", [])
check("F8 the session record file is bounded (4)", len(kept) == 4 and kept[0].get("session_id") == "new", len(kept))
reset_pointer()
r = hook({"source": "resume", "session_id": "resumed", "transcript_path": tr_new})
check("F8 resume prints nothing but still records the session", r.stdout == "" and os.path.isfile(pf)
      and json.loads(rd(pf))["sessions"][0]["session_id"] == "resumed", r.stdout[:100])
reset_pointer()
wr(os.path.join(fp, "round", "_restore_card"), "a file where the folder should be\n")
r = hook({"source": "startup", "session_id": "new", "transcript_path": tr_new})
check("F9 session record not writable: exit 0 and the card is printed", r.returncode == 0 and "F-TAIL-SENTINEL" in r.stdout,
      (r.returncode, r.stderr[-200:]))
os.remove(os.path.join(fp, "round", "_restore_card"))

r = hook({"source": "startup"})
# U2 (0.15.3): with no explicit source the printer reads the pack's own ledger; this pack has none captured yet
check("F10 no explicit source, no ledger store: 'no order ledger in this pack yet' (U2 - was 'not installed')",
      "OPEN OWNER ORDERS: no order ledger in this pack yet" in r.stdout and "not installed" not in r.stdout, r.stdout[:600])
KO = "가나 다라마 바사 아자 차카타 파하가나다라 마바사아자."
of = os.path.join(ROOT, "f-orders.jsonl")
rows = [
    {"id": "O-BEFORE", "at": stamp(T0 - 5), "from": "owner", "text": "an order the card already knows"},
    {"id": "O-LATER", "at": stamp(T0 + 900), "from": "owner", "text": "\n" + KO + "\nsecond line must not be printed"},
    {"id": "O-EQUAL", "at": stamp(T0), "from": "head", "text": "captured in the save second"},
    {"id": "O-NOTIME", "from": "owner", "first_line": "first_line field wins", "text": "text must not be used"},
]
wr(of, "".join(json.dumps(x, ensure_ascii=False) + "\n" for x in rows) + "{not json\n" + json.dumps({"at": stamp(T0 + 1)}) + "\n")
r = hook({"source": "startup"}, extra=["--orders-file", of])
out = r.stdout
check("F11 block header with the count", "RECEIVED AFTER THIS CARD - not in the card below (3" in out, out[:700])
check("F11 an order after the stamp: id and first line verbatim (Korean, NBSP kept)", ("O-LATER" in out) and (KO in out), out[:900])
check("F11 only the first line of an order is printed", KO in out and "second line must not be printed" not in out)
check("F11 an order before the stamp is NOT listed (control)", "O-LATER" in out and "O-BEFORE" not in out, out[:900])
check("F11 an order captured in the save second is listed", "O-EQUAL" in out and "head: captured in the save second" in out, out[:900])
check("F11 a row without a time is listed and marked", "O-NOTIME" in out and "time unknown" in out
      and "first_line field wins" in out and "text must not be used" not in out, out[:900])
check("F11 oldest first", 0 < out.find("O-EQUAL") < out.find("O-LATER"), (out.find("O-EQUAL"), out.find("O-LATER")))
check("F11 unreadable ledger lines are counted, not dropped silently", "2 unreadable" in out, out[:900])
check("F11 the block is before the card and the card is whole", out.find("RECEIVED AFTER THIS CARD") < out.find("### 1 WHOLE QUESTION")
      and "F-TAIL-SENTINEL" in out)
wr(of, json.dumps(rows[0]) + "\n")
r = hook({"source": "clear"}, extra=["--orders-file", of])
check("F12 ledger read, nothing after the card: 'none' said", "RECEIVED AFTER THIS CARD: none" in r.stdout
      and "not installed" not in r.stdout, r.stdout[:600])
r = hook({"source": "clear"}, extra=["--orders-file", os.path.join(ROOT, "no-such-ledger.jsonl")])
check("F12 ledger file missing: 'not readable' said, orders not claimed absent", "order ledger not readable" in r.stdout
      and "RECEIVED AFTER THIS CARD: none" not in r.stdout and "F-TAIL-SENTINEL" in r.stdout, r.stdout[:600])

cmd_py = os.path.join(ROOT, "f-ledger-cmd.py")
argv_log = os.path.join(ROOT, "f-ledger-argv.json")
wr(cmd_py, "import json, sys\njson.dump(sys.argv[1:], open(%r, 'w'))\n"
   "print(json.dumps({'id': 'O-CMD', 'at': %r, 'from': 'owner', 'text': 'from the command source'}))\n"
   % (argv_log, stamp(T0 + 30)))
r = hook({"source": "startup"}, extra=["--orders-cmd", "%s -I -B %s" % (sys.executable, cmd_py)])
got = json.loads(rd(argv_log)) if os.path.isfile(argv_log) else []
check("F13 command source: its rows are listed", "O-CMD" in r.stdout and "from the command source" in r.stdout, r.stdout[:700])
check("F13 command source is given the role and the card stamp", got == ["--role", "worker-3", "--since", STAMP0], got)
wr(cmd_py, "import sys\nsys.stderr.write('boom ledger\\n')\nsys.exit(7)\n")
r = hook({"source": "startup"}, extra=["--orders-cmd", "%s -I -B %s" % (sys.executable, cmd_py)])
check("F14 failing command: exit 0, 'not readable' with its code and message, card printed", r.returncode == 0
      and "order ledger not readable (rc 7: boom ledger)" in r.stdout and "F-TAIL-SENTINEL" in r.stdout, r.stdout[:700])
wr(cmd_py, "import time\ntime.sleep(20)\n")
t0 = time.time()
r = hook({"source": "startup"}, extra=["--orders-cmd", "%s -I -B %s" % (sys.executable, cmd_py)])
dt = time.time() - t0
check("F15 slow command: cut at the time-out, said, exit 0, card printed", r.returncode == 0 and dt < 8
      and "order ledger not readable (time-out" in r.stdout and "F-TAIL-SENTINEL" in r.stdout, (dt, r.stdout[:500]))

many = [{"id": "O-%02d" % i, "at": stamp(T0 + 10 + i), "from": "owner", "text": ("x%02d " % i) + "y" * 600} for i in range(15)]
wr(of, "".join(json.dumps(x) + "\n" for x in many))
r = hook({"source": "startup"}, extra=["--orders-file", of])
out = r.stdout
check("F16 at most 12 orders listed, the rest counted (FIX 1 R7: and named whole in the '+3 more' line)",
      "O-11" in out and not any(ln.startswith("- O-12") for ln in out.splitlines()) and "+3 more: O-12, O-13, O-14" in out,
      out[:300])
check("F16 a long first line is cut with a visible marker", "of 604 characters" in out and ("y" * 300) not in out, out[400:900])
check("F16 output under the cap and the card whole", len(out) <= MOD.HOOK_CAP and "F-TAIL-SENTINEL" in out and "card cut at" not in out,
      len(out))
bigc = os.path.join(fp, "round", "WORKER_9_TODO.md")
MOD.save(bigc, good_card(fp, {7: "z" * 6800}) + "\nBIG-TAIL\n", now=T0)
r = hook({"source": "startup"}, extra=["--orders-file", of], env={"CYS_ROLE": "worker-9"})
out = r.stdout
check("F17 a long card is never cut to make room for the orders: fewer orders are listed instead",
      "BIG-TAIL" in out and "card cut at" not in out and len(out) <= MOD.HOOK_CAP and "more" in out
      and not any(ln.startswith("- O-11") for ln in out.splitlines()),
      (len(out), out[:300]))
# Row 81 of the 0.15.6 cut list: F17 and E3 were green or red by the length of the temporary folder. The folder length is part of the case here:
# each card length is printed without orders, with one and with fifteen; the promise of F17 is then read off the same card.
cut_for_orders, over_cap, not_counted, whole_cards = [], [], [], 0
for more in (20, 60, 100, 140):
    deep = os.path.join(ROOT, "d" * more)
    folder = len(deep)
    dcard = MOD.card_file("worker-9", deep, None)
    os.makedirs(os.path.dirname(dcard), exist_ok=True)
    for size in list(range(5800, 7300, 50)) + [20000]:
        MOD.save(dcard, good_card(fp, {7: "z" * size}) + "\nDEEP-TAIL\n", now=T0)
        outs = [MOD.hook_text("worker-9", "startup", pack=deep, now=T0 + 3300, sessions=[],
                              orders=lambda st: {"state": "ok", "rows": many[:n], "bad": 0, "detail": "", "source": dcard + ".jsonl"})
                for n in (0, 1, 15)]
        fits = "card cut at" not in outs[0] and "DEEP-TAIL" in outs[0]
        whole_cards += fits
        cut_for_orders += [(folder, size, len(o)) for o in outs[1:] if fits and ("card cut at" in o or "DEEP-TAIL" not in o)]
        over_cap += [(folder, size, len(o)) for o in outs if len(o) > MOD.HOOK_CAP]
        not_counted += [(folder, size, n) for o, n in zip(outs[1:], (1, 15)) if "- O-00 " not in o and "%d more" % n not in o]
check("F17b fixture: cards that print whole without orders were measured", whole_cards >= 20, whole_cards)
check("F17b at every folder length a card that prints whole without orders prints whole with them", not cut_for_orders,
      (len(cut_for_orders), cut_for_orders[:3]))
check("F17c at every folder length the output stays under the cap, the cut notice included", not over_cap, (len(over_cap), over_cap[:3]))
check("F17d orders that find no room are at least counted", not not_counted, (len(not_counted), not_counted[:3]))
try:                                             # rule R2 of the printer: the card prints whatever the order ledger holds
    out = MOD.hook_text("worker-9", "startup", pack=fp, now=T0 + 3300, sessions=[],
                        orders=lambda st: {"state": "ok", "rows": [], "bad": "x", "detail": "", "source": ""})
except Exception as e:  # noqa: BLE001 - a raised error is the red of this row
    out = "raised %r" % e
check("F17e an order result that cannot be built takes neither the card nor the start", "BIG-TAIL" in out
      and "the order block could not be built" in out, out[:200])
wr(of, json.dumps({"id": "O-ESC", "at": stamp(T0 + 5), "text": "bell\x07 and esc\x1b[31m here"}) + "\n")
r = hook({"source": "startup"}, extra=["--orders-file", of])
check("F19 control characters of an order line are not printed raw", "O-ESC" in r.stdout and "\x1b" not in r.stdout
      and "\x07" not in r.stdout, repr(r.stdout[200:500]))
wr(of, json.dumps({"id": "O-ENV", "at": stamp(T0 + 5), "from": "owner", "text": "from the env source"}) + "\n")
r = hook({"source": "startup"}, env={"CYS_RESTORE_ORDERS_FILE": of})
check("F18 env CYS_RESTORE_ORDERS_FILE is the source when no argument is given", "O-ENV" in r.stdout, r.stdout[:600])
if os.path.isfile(HOOK):
    r = run_hook(json.dumps({"source": "startup", "cwd": ROOT}),
                 {"HOME": os.environ["HOME"], "CYS_ROLE": "worker-3", "CYS_PACK_DIR": fp, "CYS_RESTORE_ORDERS_FILE": of})
    check("F18 shell hook: the orders block and the age line reach its stdout", r.returncode == 0 and "O-ENV" in r.stdout
          and "CARD SAVED %s - " % STAMP0 in r.stdout and "F-TAIL-SENTINEL" in r.stdout, (r.returncode, r.stdout[:400], r.stderr[-200:]))
r = hook({"source": "startup"}, env={"CYS_ROLE": "worker-404"}, extra=["--orders-file", of])
check("F20 no card file: still one line, no orders block", r.stdout.count("\n") == 1 and "RECEIVED AFTER" not in r.stdout, r.stdout)
r = hook({"source": "startup"}, extra=["--orders-cmd", "python3 'unbalanced"])
check("F22 a command string that cannot be split: 'not readable', exit 0, card printed", r.returncode == 0
      and "order ledger not readable (" in r.stdout and "F-TAIL-SENTINEL" in r.stdout, r.stdout[:500])


def boom(_stamp):
    raise RuntimeError("ledger reader crashed")


txt = MOD.hook_text("worker-3", "startup", pack=fp, now=T0 + 60, sessions=[None], cur_path=None, orders=boom)
check("F23 a crashing ledger reader or a broken session record never loses the card", "F-TAIL-SENTINEL" in txt
      and "order ledger not readable (ledger reader crashed)" in txt and "Earlier session record not found" in txt, txt[:500])
MOD._LEDGER["mod"] = None                      # U2: a pack WITHOUT bin/javis_open_orders.py keeps the old line
txt = MOD.hook_text("worker-3", "startup", pack=fp, now=T0 + 60)
MOD._LEDGER.clear()
check("F23 hook_text in a pack without the ledger module says 'not installed'", (MOD.NO_LEDGER_FMT % STAMP0) in txt, txt[:400])
HINT = "only what your transcript shows; an expected event you have not seen is not an item"
check("F21 template hint in sections 4 and 5 (ADDENDUM-2 c)", HINT in MOD.HINTS[3] and HINT in MOD.HINTS[4]
      and sum(1 for h in MOD.HINTS if HINT in h) == 2, [h[-90:] for h in MOD.HINTS[3:5]])
check("F21 the shipped template file carries the hint twice", rd(TEMPLATE).count(HINT) == 2, rd(TEMPLATE).count(HINT))

# ─── G FIX 1 (codex r1 BLOCK at e6579361 + gemini r1 minors; head TICKET-S1-RESTORE-FIX1) ──────────────────────────────
print("[G] FIX 1")
import signal as _signal


def run_hook_bounded(stdin, env, limit=20):
    """The real /bin/sh hook in its own process group; a hang is killed (with its python child) and reported, never left."""
    e = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL", "TMPDIR")}
    e.update(env)
    t = time.monotonic()
    p = subprocess.Popen(["/bin/sh", HOOK], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=e,
                         start_new_session=True)
    timed = False
    try:
        out, err = p.communicate(stdin.encode("utf-8"), timeout=limit)
    except subprocess.TimeoutExpired:
        timed = True
        os.killpg(p.pid, _signal.SIGKILL)
        out, err = p.communicate()
    return p.returncode, out.decode("utf-8", "replace"), err.decode("utf-8", "replace"), time.monotonic() - t, timed


gp = os.path.join(ROOT, "g-pack")
os.makedirs(os.path.join(gp, "round"), exist_ok=True)
gcard = os.path.join(gp, "round", "WORKER_3_TODO.md")
MOD.save(gcard, good_card(gp) + "\nG-TAIL-SENTINEL\n", now=T0)
GENV = {"HOME": os.environ["HOME"], "CYS_ROLE": "worker-3", "CYS_PACK_DIR": gp}
gdir = os.path.join(ROOT, "g-files")
os.makedirs(gdir, exist_ok=True)
fifo = os.path.join(gdir, "pipe")
os.mkfifo(fifo)
fifo_link = os.path.join(gdir, "pipe-link")
os.symlink(fifo, fifo_link)
limit = MOD.HOOK_DEADLINE_S + 4 if hasattr(MOD, "HOOK_DEADLINE_S") else 12

# R1 / M1 - one total deadline; only regular files are opened
rc, out, err, sec, timed = run_hook_bounded(json.dumps({"source": "startup"}), dict(GENV, CYS_RESTORE_ORDERS_FILE=fifo), limit)
check("G-M1a FIFO as the orders file: the real shell hook returns in time and prints the card", not timed and rc == 0
      and "G-TAIL-SENTINEL" in out and "CARD SAVED" in out, (rc, round(sec, 2), timed, out[:300], err[-200:]))
check("G-M1a ... and says the ledger was not read (not a regular file)", "NOT READ" in out and "fifo" in out
      and "orders after" in out, out[:600])
os.makedirs(os.path.join(gp, "round", "_restore_card"), exist_ok=True)
wr(os.path.join(gp, "round", "_restore_card", "WORKER_3.session.json"),
   json.dumps({"sessions": [{"session_id": "old", "transcript_path": fifo, "seen": T0}]}))
rc, out, err, sec, timed = run_hook_bounded(json.dumps({"source": "startup", "session_id": "new",
                                                        "transcript_path": os.path.join(gdir, "new.jsonl")}), GENV, limit)
check("G-M1b FIFO as the remembered transcript: the real shell hook returns in time and prints the card", not timed and rc == 0
      and "G-TAIL-SENTINEL" in out, (rc, round(sec, 2), timed, out[:300], err[-200:]))
check("G-M1b ... says the session file was not read and cannot tell", "NOT READ" in out and "fifo" in out
      and "cannot tell" in out, out[:600])
shutil.rmtree(os.path.join(gp, "round", "_restore_card"), ignore_errors=True)
rc, out, err, sec, timed = run_hook_bounded(json.dumps({"source": "startup"}), dict(GENV, CYS_RESTORE_ORDERS_FILE=fifo_link), limit)
check("G-M1c a link to a FIFO is skipped and said", not timed and "G-TAIL-SENTINEL" in out and "NOT READ" in out
      and "link" in out, (round(sec, 2), timed, out[:500]))
txt = MOD.hook_text("worker-3", "startup", pack=gp, now=T0 + 60,
                    sessions=[{"session_id": "dev", "transcript_path": "/dev/zero"}], cur_path=None)
check("G-M1d a character device as a session file is skipped and said", "G-TAIL-SENTINEL" in txt and "NOT READ" in txt
      and "device" in txt, txt[:500])
slow = os.path.join(gdir, "slow.py")
wr(slow, "import time\ntime.sleep(20)\n")
if hasattr(MOD, "HOOK_DEADLINE_S"):
    saved_dl = MOD.HOOK_DEADLINE_S
    MOD.HOOK_DEADLINE_S = 1.0
    t1 = time.monotonic()
    txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=gp, now=T0 + 60,
                       orders_cmd="%s -I -B %s" % (sys.executable, slow))
    took = time.monotonic() - t1
    real_read = MOD._read_file

    def stalled(path, *a, **k):
        if path.endswith("stall.jsonl"):
            time.sleep(3)
        return real_read(path, *a, **k)

    stall = os.path.join(gdir, "stall.jsonl")
    write_transcript(stall, [{"type": "assistant", "timestamp": iso_s(T0 + 900)}])
    MOD._read_file = stalled
    t2 = time.monotonic()
    txt2 = MOD.hook_text("worker-3", "startup", pack=gp, now=T0 + 60,
                         sessions=[{"session_id": "s", "transcript_path": stall}], cur_path=None)
    took2 = time.monotonic() - t2
    MOD._read_file = real_read
    MOD.HOOK_DEADLINE_S = saved_dl
else:
    took = took2 = 99
    txt = txt2 = ""
check("G-M1e ONE total deadline cuts a slow ledger command to what is left (deadline 1 s)", took < 2.5
      and "G-TAIL-SENTINEL" in txt and "orders after" in txt, (round(took, 2), txt[:400]))
check("G-M1f a stalled regular-file read is cut by the deadline and said; the card prints", took2 < 2.5
      and "G-TAIL-SENTINEL" in txt2 and "NOT READ" in txt2 and "deadline" in txt2, (round(took2, 2), txt2[:500]))
lp = os.path.join(ROOT, "g-linkpack")
os.makedirs(os.path.join(lp, "round"), exist_ok=True)
real_card = os.path.join(gdir, "real-card.md")
MOD.save(real_card, good_card(lp) + "\nLINKED-CARD-SENTINEL\n", now=T0)
os.symlink(real_card, os.path.join(lp, "round", "WORKER_3_TODO.md"))
txt = MOD.hook_text("worker-3", "startup", pack=lp, now=T0 + 60)
check("G-M1g a link to a regular card file still prints the card (priority 1)", "LINKED-CARD-SENTINEL" in txt, txt[:300])
fp2 = os.path.join(ROOT, "g-fifocard")
os.makedirs(os.path.join(fp2, "round"), exist_ok=True)
os.mkfifo(os.path.join(fp2, "round", "WORKER_3_TODO.md"))
rc, out, err, sec, timed = run_hook_bounded(json.dumps({"source": "startup"}), dict(GENV, CYS_PACK_DIR=fp2), limit)
check("G-M1h a FIFO as the card file: returns in time, one line saying it was not read", not timed and rc == 0
      and "NOT READ" in out and "card" in out, (round(sec, 2), timed, out[:300], err[-200:]))

# R2 / M6 - finite, in-range times only; a row that cannot be rendered is contained
of6 = os.path.join(gdir, "orders-badtime.jsonl")
wr(of6, '{"id":"O-INF","at":1e999,"text":"overflow time"}\n'
        '{"id":"O-HUGE","at":1e18,"text":"year far out of range"}\n'
        '{"id":"O-NEG","at":-5e12,"text":"before the epoch range"}\n'
        '{"id":"O-NAN","at":NaN,"text":"not a number"}\n'
        + json.dumps({"id": "O-GOOD6", "at": iso_s(T0 + 30), "text": "a good order"}) + "\n")
rc, out, err, sec, timed = run_hook_bounded(json.dumps({"source": "startup"}), dict(GENV, CYS_RESTORE_ORDERS_FILE=of6), limit)
check("G-M6a codex bad-time case: an at of 1e999 never removes the card or the age line", rc == 0 and "G-TAIL-SENTINEL" in out
      and "CARD SAVED" in out, (rc, out[:300], err[-300:]))
check("G-M6b the good row is still shown beside the bad ones", "O-GOOD6" in out, out[:800])
check("G-M6c the 4 bad-time rows become ONE explicit warning line, none printed as an order",
      sum(1 for ln in out.splitlines() if ln.startswith("WARNING") and "4 " in ln and "time" in ln) == 1
      and not any(x in out for x in ("O-INF ", "O-HUGE ", "O-NEG ", "O-NAN ")), out[:900])


class _BadRow(dict):
    def get(self, *a, **k):
        raise RuntimeError("row exploded while rendering")


txt = MOD.hook_text("worker-3", "startup", pack=gp, now=T0 + 60,
                    orders=lambda s: {"state": "ok", "rows": [{"id": "O-FINE", "at": T0 + 5, "text": "fine"}, _BadRow(id="O-X")],
                                      "bad": 0, "detail": "", "source": "test"})
check("G-M6d a row that raises while rendering is contained: card, age line, the good row and one warning line",
      "G-TAIL-SENTINEL" in txt and "CARD SAVED" in txt and "O-FINE" in txt
      and sum(1 for ln in txt.splitlines() if ln.startswith("WARNING") and "1 " in ln) == 1, txt[:900])
txt = MOD.hook_text("worker-3", "startup", pack=gp, now=T0 + 60, orders=lambda s: {"state": "ok", "rows": None, "bad": 0,
                                                                                   "detail": "", "source": "test"})
check("G-M6e a broken ledger result shape still prints the card and the age line", "G-TAIL-SENTINEL" in txt
      and "CARD SAVED" in txt and "RECEIVED AFTER THIS CARD" in txt, txt[:500])

# R3 - the lane-redirect line (RULING-LANE-REDIRECT-LINE (b)): R-8's own parse lands on the null-free form
NULL_FREE_REDIRECT = 'case "$(command -v cys_lane_redirect)" in \'\') ;; *) cys_lane_redirect "$@" ;; esac'
import re as _re
hl = rd(HOOK).splitlines()
_start = next((i for i, line in enumerate(hl) if _re.match(r"\s*(?:\.|source)\s", line) and "_lib.sh" in line), None)
_end = next((i for i in range(_start, len(hl)) if _re.search(r"exit 0;\s*}\s*$", hl[i])), None) if _start is not None else None
_following = next((line for line in hl[_end + 1:] if line.strip()), "") if _end is not None else ""
check("G-R3a R-8's parse of restore-card.sh lands on the ruled null-free redirect line", _following == NULL_FREE_REDIRECT,
      (_start, _end, _following))
check("G-R3b restore-card.sh writes nothing to the null device (owner rule, CEO R435 item 1)", "/dev/null" not in rd(HOOK))
check("G-R3c the two-stage prelude path is literal (run_bootstrap_health G-LIB rule)",
      'CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh' in rd(HOOK))

# R4 / M2 - the record dir is resolved under <pack>/round without following an outside link
def gpack(name, sentinel):
    pk = os.path.join(ROOT, name)
    os.makedirs(os.path.join(pk, "round"), exist_ok=True)
    MOD.save(os.path.join(pk, "round", "WORKER_3_TODO.md"), good_card(pk) + "\n%s\n" % sentinel, now=T0)
    return pk


m2 = gpack("g-m2-link", "M2-SENTINEL")
outside = os.path.join(ROOT, "g-m2-outside")
os.makedirs(outside)
os.symlink(outside, os.path.join(m2, "round", "_restore_card"), target_is_directory=True)
txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "s1", "transcript_path": os.path.join(gdir, "t1.jsonl")},
                   pack=m2, now=T0 + 60)
check("G-M2a codex state-link case: nothing is written into the outside folder", os.listdir(outside) == [], os.listdir(outside))
check("G-M2a ... the card still prints and the skipped record is said", "M2-SENTINEL" in txt and "NOT RECORDED" in txt
      and "link" in txt, txt[:600])
m2b = gpack("g-m2-file", "M2B-SENTINEL")
wr(os.path.join(m2b, "round", "_restore_card"), "not a directory\n")
txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "s1", "transcript_path": os.path.join(gdir, "t1.jsonl")},
                   pack=m2b, now=T0 + 60)
check("G-M2b the record dir is a plain file: recording skipped and said, the card prints, the file untouched",
      "M2B-SENTINEL" in txt and "NOT RECORDED" in txt and rd(os.path.join(m2b, "round", "_restore_card")) == "not a directory\n",
      txt[:500])
m2c = gpack("g-m2-filelink", "M2C-SENTINEL")
os.makedirs(os.path.join(m2c, "round", "_restore_card"))
target = os.path.join(ROOT, "g-m2-target.json")
wr(target, '{"preserve": true}\n')
os.symlink(target, os.path.join(m2c, "round", "_restore_card", "WORKER_3.session.json"))
txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "s1", "transcript_path": os.path.join(gdir, "t1.jsonl")},
                   pack=m2c, now=T0 + 60)
rec = os.path.join(m2c, "round", "_restore_card", "WORKER_3.session.json")
check("G-M2c a link at the record file is replaced, never followed (target preserved)", rd(target) == '{"preserve": true}\n'
      and not os.path.islink(rec) and "s1" in rd(rec), (rd(target), os.path.islink(rec)))
m2d = gpack("g-m2-normal", "M2D-SENTINEL")
MOD.hook_run("worker-3", {"source": "startup", "session_id": "s9", "transcript_path": os.path.join(gdir, "t9.jsonl")},
             pack=m2d, now=T0 + 60)
check("G-M2d the normal case still records (the dir is created under <pack>/round)",
      "s9" in rd(os.path.join(m2d, "round", "_restore_card", "WORKER_3.session.json")))

# R5 / M3 - the read / merge / replace of the session list is serialised and re-read under the lock
import threading as _threading
m3 = gpack("g-m3-two", "M3-SENTINEL")
old3, a3, b3 = (os.path.join(gdir, n) for n in ("m3-old.jsonl", "m3-a.jsonl", "m3-b.jsonl"))
write_transcript(old3, [{"type": "assistant", "timestamp": iso_s(T0 + 20)}])
write_transcript(a3, [{"type": "assistant", "timestamp": iso_s(T0 + 600)}])
write_transcript(b3, [{"type": "assistant", "timestamp": iso_s(T0 + 30)}])
set_pointer(m3, "WORKER_3", [{"session_id": "old", "transcript_path": old3, "seen": T0}])
_orig_rec = MOD.record_session
_ready = _threading.Barrier(2)
_a_done = _threading.Event()


def _delayed(path, sessions, sid, tr, now=None):          # codex r1's controlled interleaving (check.py two-starts)
    _ready.wait(timeout=3)
    if sid == "B":
        _a_done.wait(3)
    v = _orig_rec(path, sessions, sid, tr, now)
    if sid == "A":
        _a_done.set()
    return v


MOD.record_session = _delayed
_th = [_threading.Thread(target=MOD.hook_run, args=("worker-3", {"source": "startup", "session_id": sid, "transcript_path": tp}),
                         kwargs={"pack": m3, "now": T0 + 1000}) for sid, tp in (("A", a3), ("B", b3))]
for x in _th:
    x.start()
for x in _th:
    x.join(10)
MOD.record_session = _orig_rec
saved3 = [s.get("session_id") for s in json.loads(rd(pointer_file(m3, "WORKER_3")))["sessions"]]
txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "new", "transcript_path": os.path.join(gdir, "m3-new.jsonl")},
                   pack=m3, now=T0 + 1000)
check("G-M3a codex two-starts case: A's record survives B's write", "A" in saved3 and "B" in saved3, saved3)
check("G-M3a ... and the next start still finds A's later work (THE SEAT WORKED)", "THE SEAT WORKED" in txt, txt[:500])
try:
    import fcntl as _fcntl
except ImportError:
    _fcntl = None
m3b = gpack("g-m3-held", "M3B-SENTINEL")
set_pointer(m3b, "WORKER_3", [{"session_id": "old", "transcript_path": old3, "seen": T0}])
lockp = os.path.join(m3b, "round", "_restore_card", ".WORKER_3.session.json.lock")
before3 = rd(pointer_file(m3b, "WORKER_3"))
if _fcntl is not None:
    _lf = open(lockp, "a+")
    _fcntl.flock(_lf.fileno(), _fcntl.LOCK_EX)
    saved_dl = MOD.HOOK_DEADLINE_S
    MOD.HOOK_DEADLINE_S = 1.5
    t3 = time.monotonic()
    txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "late", "transcript_path": os.path.join(gdir, "late.jsonl")},
                       pack=m3b, now=T0 + 60)
    took3 = time.monotonic() - t3
    MOD.HOOK_DEADLINE_S = saved_dl
    _fcntl.flock(_lf.fileno(), _fcntl.LOCK_UN)
    _lf.close()
else:
    took3, txt = 99, ""
check("G-M3b a held record lock: the start waits only inside the deadline, prints the card, records nothing",
      took3 < 3.0 and "M3B-SENTINEL" in txt and rd(pointer_file(m3b, "WORKER_3")) == before3, (round(took3, 2), txt[:200]))
m3c = gpack("g-m3-locklink", "M3C-SENTINEL")
os.makedirs(os.path.join(m3c, "round", "_restore_card"))
ltarget = os.path.join(ROOT, "g-m3-lock-target")
wr(ltarget, "keep\n")
os.symlink(ltarget, os.path.join(m3c, "round", "_restore_card", ".WORKER_3.session.json.lock"))
txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "s1", "transcript_path": os.path.join(gdir, "t1.jsonl")},
                   pack=m3c, now=T0 + 60)
check("G-M3c a lock file that is a link is not followed (no record, target untouched, card printed)",
      "M3C-SENTINEL" in txt and rd(ltarget) == "keep\n"
      and not os.path.exists(os.path.join(m3c, "round", "_restore_card", "WORKER_3.session.json")), txt[:200])

# R6 / M4 + gemini m1 - a partial read never becomes an absence claim
m4 = gpack("g-m4", "M4-SENTINEL")
big = os.path.join(gdir, "orders-big.jsonl")
old_row = json.dumps({"id": "O-OLD", "at": iso_s(T0 - 1), "text": "old"}) + "\n"
n_old = MOD.READ_CAP // len(old_row)
pad = MOD.READ_CAP - n_old * len(old_row)
wr(big, old_row * n_old + ((" " * (pad - 1) + "\n") if pad else "")
   + json.dumps({"id": "O-LAST", "at": iso_s(T0 + 5), "text": "new order"}) + "\n")
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m4, now=T0 + 60, orders_file=big)
check("G-M4a codex ledger-cap case: the order past the 4 MiB cap is shown, never 'none'", "O-LAST" in txt
      and "none - the order ledger" not in txt, txt[:700])
check("G-M4a ... and the partial read is said: INCOMPLETE with the path", "INCOMPLETE" in txt and big in txt, txt[:900])
big2 = os.path.join(gdir, "orders-big-none.jsonl")
wr(big2, old_row * (n_old + 200))
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m4, now=T0 + 60, orders_file=big2)
check("G-M4b a ledger over the cap with nothing after the card in what was read: INCOMPLETE, not 'none'",
      "none - the order ledger" not in txt and "INCOMPLETE" in txt and "M4-SENTINEL" in txt, txt[:700])
prev_big = os.path.join(gdir, "m4-prev-big.jsonl")
with open(prev_big, "w", encoding="utf-8") as f:
    f.write(json.dumps({"type": "assistant", "timestamp": iso_s(T0 + 900)}) + "\n")
    f.write(json.dumps({"type": "user", "timestamp": iso_s(T0 + 950), "message": {"content": "x" * (MOD.TAIL_BYTES + 4096)}}) + "\n")
older = os.path.join(gdir, "m4-older.jsonl")
write_transcript(older, [{"type": "assistant", "timestamp": iso_s(T0 - 5)}])
txt = MOD.hook_text("worker-3", "startup", pack=m4, now=T0 + 3000,
                    sessions=[{"session_id": "prev", "transcript_path": prev_big},
                              {"session_id": "older", "transcript_path": older}], cur_path=None)
check("G-M4c gemini m1: a newer session file whose tail holds no record is said INCOMPLETE - cannot tell", "INCOMPLETE" in txt
      and prev_big in txt and "cannot tell" in txt, txt[:700])
check("G-M4c ... and no 'records end before the save' claim from the older file", "before the save" not in txt, txt[:700])
worked = os.path.join(gdir, "m4-worked.jsonl")
write_transcript(worked, [{"type": "assistant", "timestamp": iso_s(T0 + 600)}])
txt = MOD.hook_text("worker-3", "startup", pack=m4, now=T0 + 3000,
                    sessions=[{"session_id": "prev", "transcript_path": prev_big},
                              {"session_id": "w", "transcript_path": worked}], cur_path=None)
check("G-M4d a positive 'THE SEAT WORKED' from another file stays, with the INCOMPLETE note", "THE SEAT WORKED" in txt
      and "INCOMPLETE" in txt, txt[:700])

edge = os.path.join(gdir, "orders-edge.jsonl")
last_row = json.dumps({"id": "O-EDGE-FIRST", "at": iso_s(T0 + 7), "text": "starts exactly at the window"}) + "\n"
head_rows = old_row * 50
fill = MOD.READ_CAP - len(last_row)
tail_rows = (json.dumps({"id": "O-FILL", "at": iso_s(T0 - 2), "text": "f"}) + "\n")
n_fill = fill // len(tail_rows)
rest = fill - n_fill * len(tail_rows)
body = last_row + tail_rows * n_fill + ((" " * (rest - 1) + "\n") if rest else "")
assert len(body.encode()) == MOD.READ_CAP
wr(edge, head_rows + body)
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m4, now=T0 + 60, orders_file=edge)
check("G-M4e a window that starts exactly at a line start keeps that whole first row", "O-EDGE-FIRST" in txt, txt[:600])

# R7 / M5 + gemini m2 - order ids in FULL; '+N more: <ids>'; a reserved room for the block even with an oversize card
m5 = gpack("g-m5", "M5-SENTINEL")
pre = "O-" + "a" * 78
ids5 = [pre + "-ONE", pre + "-TWO"]
of5 = os.path.join(gdir, "orders-longid.jsonl")
wr(of5, "".join(json.dumps({"id": x, "at": iso_s(T0 + 20), "text": "an order"}) + "\n" for x in ids5))
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m5, now=T0 + 60, orders_file=of5)
check("G-M5a codex long-id case: both ids with the same 80-character prefix are printed in full", all(x in txt for x in ids5),
      [x in txt for x in ids5])
of5b = os.path.join(gdir, "orders-15.jsonl")
wr(of5b, "".join(json.dumps({"id": "O-%02d-%s" % (i, "z" * 30), "at": iso_s(T0 + 10 + i), "text": "order %d" % i}) + "\n"
                  for i in range(15)))
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m5, now=T0 + 60, orders_file=of5b)
more_line = next((ln for ln in txt.splitlines() if ln.startswith("(+")), "")
check("G-M5b gemini m2: past 12 rows the '+N more' line names the omitted ids in full",
      "+3 more" in more_line and all(("O-%02d-%s" % (i, "z" * 30)) in more_line for i in (12, 13, 14)), more_line)
m5c = os.path.join(ROOT, "g-m5-oversize")
os.makedirs(os.path.join(m5c, "round"), exist_ok=True)
huge = good_card(m5c).replace("### 9 MORE\n", "### 9 MORE\n" + ("long card line. " * 600) + "\n") + "\nOVERSIZE-END\n"
rc_save, _info = MOD.save(os.path.join(m5c, "round", "WORKER_3_TODO.md"), huge, now=T0)
of5c = os.path.join(gdir, "orders-3.jsonl")
wr(of5c, "".join(json.dumps({"id": "O-RESERVED-%d" % i, "at": iso_s(T0 + 10 + i), "text": "order %d" % i}) + "\n"
                  for i in range(3)))
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m5c, now=T0 + 60, orders_file=of5c)
check("G-M5c gemini m2: an oversize card (saved rc 0) does not pop the orders after the card - all 3 ids printed",
      rc_save == 0 and all(("O-RESERVED-%d" % i) in txt for i in range(3)) and "card cut at" in txt and len(txt) < 10000,
      (rc_save, len(txt), [("O-RESERVED-%d" % i) in txt for i in range(3)]))
row_ids = [ln.split(" ")[1] for ln in txt.splitlines() if ln.startswith("- O-")]
check("G-M5d every printed order row carries a whole id from the ledger", row_ids and all(x in ("O-RESERVED-0", "O-RESERVED-1",
                                                                                               "O-RESERVED-2") for x in row_ids), row_ids)

# R8 / gemini m3 + codex C1 - a quoted executable / script path with spaces reaches subprocess without literal quotes
_split = getattr(MOD, "split_cmd", None)
win = _split('"C:\\Program Files\\Python311\\python.exe" -I -B "C:\\cys pack\\bin\\orders.py" --x', nt=True) if _split else None
check("G-R8a Windows parsing (nt) strips the outer double quotes, keeps the spaces and backslashes", win == [
    "C:\\Program Files\\Python311\\python.exe", "-I", "-B", "C:\\cys pack\\bin\\orders.py", "--x"], win)
win2 = _split("'C:\\a b\\py.exe' 'C:\\c d\\o.py'", nt=True) if _split else None
check("G-R8b Windows parsing (nt) strips outer single quotes too", win2 == ["C:\\a b\\py.exe", "C:\\c d\\o.py"], win2)
sp_dir = os.path.join(ROOT, "g dir with spaces")
os.makedirs(sp_dir, exist_ok=True)
sp_script = os.path.join(sp_dir, "orders cmd.py")
wr(sp_script, "import json, sys\nprint(json.dumps({'id': 'O-SPACED', 'at': %r, 'text': 'from a spaced path'}))\n" % iso_s(T0 + 9))
m8 = gpack("g-r8", "R8-SENTINEL")
txt = MOD.hook_run("worker-3", {"source": "startup"}, pack=m8, now=T0 + 60,
                   orders_cmd='"%s" -I -B "%s"' % (sys.executable, sp_script))
check("G-R8c on this host a quoted executable and a quoted script path with spaces run as the ledger command", "O-SPACED" in txt,
      txt[:500])

# ---------------------------------------------------------------------------------------------------- H TARGETED FIX (codex-2 r2)
# V1 (R2-M1, fatal F4): the card is read first, WRITTEN + FLUSHED first; recording is optional work after it under the same single
# deadline. Every stall below is injected by a launcher used as CYS_PY that patches the module (codex r2's own method), through the
# REAL /bin/sh hook. "RECORD-START" is written with os.write(1) (unbuffered) when recording begins: a card that is only buffered
# would come out AFTER it.
HL = os.path.join(ROOT, "h-launcher")
wr(HL, "#!" + sys.executable + "\n" + r'''import importlib.util, os, sys, time
args = sys.argv[1:]
target = next(x for x in args if x.endswith("javis_restore_card.py"))
sp = importlib.util.spec_from_file_location("m", target); m = importlib.util.module_from_spec(sp); sp.loader.exec_module(m)
mode = os.environ.get("H_MODE", "")
real_read, real_write, real_lock = m._read_file, m._write_record, m._lock_record
counts = {}
def read(path, *a, **kw):
    if path.endswith(".session.json"):
        counts[path] = counts.get(path, 0) + 1
        if mode == "stall-read-%d" % counts[path]:
            time.sleep(20)
    return real_read(path, *a, **kw)
def write(path, data, *a, **kw):
    if mode == "stall-write":
        time.sleep(20)
    return real_write(path, data, *a, **kw)
def lock(*a, **kw):
    if mode == "mark-lock":
        os.write(1, b"RECORD-START\n")
    if mode == "stall-lock":
        time.sleep(20)
    return real_lock(*a, **kw)
m._read_file, m._write_record, m._lock_record = read, write, lock
if mode == "no-dirfd":
    m._dirfd_capable = lambda: False
sys.exit(m.main(args[args.index(target) + 1:]))
''')
os.chmod(HL, 0o755)
HLIM = 14     # > codex's 11 s kill: a hang shows as a kill, not as a slow pass


def hpack(name):
    pk = gpack(name, "H-CARD-END")
    os.makedirs(os.path.join(pk, "round", "_restore_card"), exist_ok=True)
    wr(os.path.join(pk, "round", "_restore_card", "WORKER_3.session.json"), '{"sessions": []}')
    return pk


HBOUND = MOD.HOOK_DEADLINE_S + 3 if hasattr(MOD, "HOOK_DEADLINE_S") else 9
for name, mode, why in (("h-v1a", "stall-read-2", "codex r2 reread-under-lock: the locked reread stalls 20 s"),
                        ("h-v1b", "stall-read-1", "codex r2 pointer-before-card: the first record read stalls 20 s"),
                        ("h-v1c", "stall-write", "the record WRITE stalls 20 s"),
                        ("h-v1d", "stall-lock", "the record LOCK stalls 20 s")):
    pk = hpack(name)
    pay = json.dumps({"source": "startup", "session_id": "new", "transcript_path": os.path.join(pk, "new.jsonl")})
    rc, out, err, sec, timed = run_hook_bounded(pay, dict(GENV, CYS_PACK_DIR=pk, CYS_PY=HL, H_MODE=mode), HLIM)
    check("H-V1%s %s: the real hook prints the card inside the deadline (+3 s), exit 0" % (name[-1], why),
          not timed and rc == 0 and "H-CARD-END" in out and sec < HBOUND, (rc, round(sec, 2), timed, out[-240:], err[-200:]))
    if mode != "stall-read-1":
        check("H-V1%s ... and says the session was not recorded (deadline)" % name[-1], "session not recorded: deadline" in out,
              out[-240:])
pk = hpack("h-v1e")
pay = json.dumps({"source": "startup", "session_id": "new", "transcript_path": os.path.join(pk, "new.jsonl")})
rc, out, err, sec, timed = run_hook_bounded(pay, dict(GENV, CYS_PACK_DIR=pk, CYS_PY=HL, H_MODE="mark-lock"), HLIM)
check("H-V1e the card is written AND flushed before recording starts (unbuffered marker comes after the card)",
      not timed and "H-CARD-END" in out and "RECORD-START" in out and out.index("H-CARD-END") < out.index("RECORD-START"),
      (rc, out[-300:]))
check("H-V1e ... and a normal start is still recorded", '"session_id": "new"' in rd(os.path.join(pk, "round", "_restore_card",
                                                                                               "WORKER_3.session.json")),
      rd(os.path.join(pk, "round", "_restore_card", "WORKER_3.session.json")))

# V2 (R2-M2): ONE validated no-follow directory handle through lock, read and replace; the capability is TESTED by calling, not
# read from os.supports_dir_fd; a missing handle or a changed directory identity = not recorded, never a path-based write.
cap = getattr(MOD, "_dirfd_capable", None)
check("H-V2a the dir_fd capability is tested by the call: on this host os.replace is NOT in os.supports_dir_fd and the module "
      "still finds the directory-relative path", os.replace not in os.supports_dir_fd and callable(cap) and cap() is True,
      (os.replace in os.supports_dir_fd, cap() if callable(cap) else None))


def swap_case(name, seam):
    pk = hpack(name)
    rdir = os.path.join(pk, "round", "_restore_card")
    outside = os.path.join(ROOT, name + "-outside")
    os.makedirs(outside)
    old = getattr(MOD, seam)

    def swapped(*a, **kw):
        if not os.path.islink(rdir):
            os.rename(rdir, os.path.join(ROOT, name + "-retained"))
            os.symlink(outside, rdir, target_is_directory=True)
        return old(*a, **kw)
    setattr(MOD, seam, swapped)
    try:
        txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "new", "transcript_path": os.path.join(pk, "n.jsonl")},
                           pack=pk, now=T0 + 60)
    finally:
        setattr(MOD, seam, old)
    return txt, sorted(os.listdir(outside)), rd(os.path.join(ROOT, name + "-retained", "WORKER_3.session.json"))


txt, outl, kept = swap_case("h-v2b", "_write_record")
check("H-V2b codex r2 after-check swap (dir replaced by an outside link just before the write): 0 files outside", outl == [], outl)
check("H-V2b ... the card prints, the record is refused and said, the real record is untouched", "H-CARD-END" in txt
      and "session not recorded" in txt and kept == '{"sessions": []}', (txt[-300:], kept))
txt, outl, kept = swap_case("h-v2c", "_lock_record")
check("H-V2c the dir swapped before the LOCK: no lock and no record outside (one handle through lock, read, replace)",
      outl == [] and "H-CARD-END" in txt and "session not recorded" in txt, (outl, txt[-300:]))
if callable(cap):
    pk = hpack("h-v2d")
    real_cap = MOD._dirfd_capable
    MOD._dirfd_capable = lambda: False
    try:
        txt = MOD.hook_run("worker-3", {"source": "startup", "session_id": "new", "transcript_path": os.path.join(pk, "n.jsonl")},
                           pack=pk, now=T0 + 60)
    finally:
        MOD._dirfd_capable = real_cap
    rec = rd(os.path.join(pk, "round", "_restore_card", "WORKER_3.session.json"))
else:
    txt, rec = "", "no _dirfd_capable"
RULED_W = ("LATER WORK NOT CHECKED - this platform does not record seat sessions safely; open the seat's newest session file before "
           "trusting this card.")
check("H-V2d no directory handle available (capability off): nothing recorded, never a path-based write; the card prints and says "
      "it with the ruled line (RULING-S1-RESTORE-WINDOWS)", rec == '{"sessions": []}' and "H-CARD-END" in txt and RULED_W in txt,
      (rec, txt[-300:]))

# RULING-S1-RESTORE-WINDOWS: where recording is refused by the platform, the "seat worked after this card" check would be SILENTLY
# absent and a fresh seat would read absence as "no later work". The card prints the ruled line IN ITS PLACE; the hook says it once.
pkw = hpack("h-w1")
tw = os.path.join(pkw, "w-old.jsonl")
write_transcript(tw, [{"type": "assistant", "timestamp": iso_s(T0 + 900)}])          # the seat worked AFTER the card (T0)
set_pointer(pkw, "WORKER_3", [{"session_id": "old", "transcript_path": tw, "seen": T0}])
txt_on = MOD.hook_run("worker-3", {"source": "startup", "session_id": "new", "transcript_path": os.path.join(pkw, "w1.jsonl")},
                      pack=pkw, now=T0 + 3600)
set_pointer(pkw, "WORKER_3", [{"session_id": "old", "transcript_path": tw, "seen": T0}])
real_cap = getattr(MOD, "_dirfd_capable", None)
MOD._dirfd_capable = lambda: False
try:
    txt_off = MOD.hook_run("worker-3", {"source": "startup", "session_id": "new2", "transcript_path": os.path.join(pkw, "w2.jsonl")},
                           pack=pkw, now=T0 + 3600)
finally:
    MOD._dirfd_capable = real_cap
check("H-W1a control: with recording available the later work IS reported", "THE SEAT WORKED" in txt_on, txt_on[:400])
check("H-W1b unsupported dir_fd forced on this Mac: the ruled line replaces the session line, exactly once, and no later-work claim",
      txt_off.count(RULED_W) == 1 and "THE SEAT WORKED" not in txt_off and "H-CARD-END" in txt_off, txt_off[:600])
pkn = os.path.join(ROOT, "h-w2-nocard")
os.makedirs(os.path.join(pkn, "round"), exist_ok=True)
MOD._dirfd_capable = lambda: False
try:
    txt_nc = MOD.hook_run("worker-3", {"source": "startup", "session_id": "n", "transcript_path": os.path.join(pkn, "n.jsonl")},
                          pack=pkn, now=T0 + 60)
finally:
    MOD._dirfd_capable = real_cap
check("H-W1c no card file at all: the hook still says the ruled line once (no silent path)", txt_nc.count(RULED_W) == 1,
      txt_nc[:400])
pkh = hpack("h-w3")
pay = json.dumps({"source": "startup", "session_id": "new", "transcript_path": os.path.join(pkh, "new.jsonl")})
rc, out, err, sec, timed = run_hook_bounded(pay, dict(GENV, CYS_PACK_DIR=pkh, CYS_PY=HL, H_MODE="no-dirfd"), HLIM)
check("H-W1d the real /bin/sh hook with the unsupported branch forced: card + the ruled line exactly once on stdout, exit 0",
      not timed and rc == 0 and "H-CARD-END" in out and out.count(RULED_W) == 1, (rc, round(sec, 2), out[-400:], err[-200:]))
check("H-W1e ... and the record is not written", rd(os.path.join(pkh, "round", "_restore_card", "WORKER_3.session.json"))
      == '{"sessions": []}', rd(os.path.join(pkh, "round", "_restore_card", "WORKER_3.session.json")))

# ─── I REFL-CARD (reflection 0.15.2: F1 damaged end line, F9 printed save line, F10 hook under a code page) ────────────
print("[I] REFL-CARD")
ITEMS = ["- [ ] item-%02d" % i for i in range(40)]
BODY = "\n".join(ITEMS) + "\n\n## Notes\n- kept note\n"


def refl_file(name, how):
    """A seat file with a saved card, 40 items below it and the named damage to one marker line.
    -> (path, the text from the damaged block's first line to the end of the file: ordinary text that must stay whole)."""
    pk = os.path.join(ROOT, "refl-" + name)
    p = os.path.join(pk, "round", "SESSION_STATE.md" if how.startswith("master") else "WORKER_9_TODO.md")
    wr(p, "<!-- javis:todo v1 owner=x -->\n# T\n")
    MOD.save(p, good_card(pk, {7: "CARD-ONE"}), now=T0)
    if "history" in how:
        MOD.save(p, good_card(pk, {7: "CARD-TWO"}), now=T0 + 10)
    if how == "history-middle":
        MOD.save(p, good_card(pk, {7: "CARD-THREE"}), now=T0 + 20)
    t = rd(p) + "\n" + BODY
    end = MOD.PREV_END if "history" in how else MOD.END_LINE
    assert end in t, (how, t)
    if how in ("end-changed", "master-end-changed", "history-changed", "history-middle"):
        t = t.replace(end, end[:-1], 1)
    elif how in ("end-deleted", "history-deleted"):
        t = t.replace(end + "\n", "", 1)
    elif how == "end-wrong-kind":
        t = t.replace(end, MOD.PREV_END, 1)
    elif how == "end-changed-history-follows":
        t = rd(p).replace(MOD.END_LINE, "<!-- restore-card v1 end", 1) + "\n" + BODY
    elif how == "quoted-previous-marker":
        t = rd(p) + "\n" + MOD.PREV_FMT % "quoted-in-notes" + "\n" + BODY
    elif how == "end-changed-end-quoted-later":
        t = t.replace(end, "<!-- restore-card v1 end - ->", 1) + "\n```\n" + end + "\n```\n"
    wr(p, t)
    if how == "quoted-previous-marker":
        start = t.index(MOD.PREV_FMT % "quoted-in-notes")
    elif "history" in how and how != "end-changed-history-follows":
        start = t.index("<!-- restore-card v1 previous saved=")
        if how == "history-middle":
            stop = t.index("<!-- restore-card v1 previous saved=", start + 10)
            return p, t[start:stop].rstrip("\n")
    else:
        start = t.index("<!-- restore-card v1 begin")
    if how == "end-changed-history-follows":
        return p, t[start:t.index("<!-- restore-card v1 previous saved=")].rstrip("\n")
    return p, t[start:].rstrip("\n")


for how in ("end-changed", "end-deleted", "end-wrong-kind", "end-changed-history-follows", "master-end-changed",
            "history-changed", "history-deleted", "history-middle", "quoted-previous-marker", "end-changed-end-quoted-later"):
    p, whole = refl_file(how, how)
    seen = []
    for k in range(4):
        r = run_cli(["save", "--file", p], stdin=good_card(ROOT, {7: "SAVE-%d" % k}), env={"CYS_PACK_DIR": os.path.dirname(os.path.dirname(p))})
        now_t = rd(p)
        seen.append((r.returncode, sum(1 for i in ITEMS if i in now_t.split("\n")), whole in now_t))
    check("I1 %s: 4 saves keep 40 of 40 items and the damaged text whole" % how,
          seen == [(0, 40, True)] * 4, seen)
    act = MOD.split_file(rd(p))
    check("I1 %s: the new card is the top block and ends properly" % how,
          act[2] is True and act[1] and act[1][-1] == MOD.END_LINE and "SAVE-3" in "\n".join(act[1]), (act[1] or [])[-3:])
    check("I1 %s: the save says that a card marker stands without its end line" % how,
          "without its end line" in r.stdout and "WARN" in r.stdout, r.stdout[-500:])
pk = os.path.join(ROOT, "refl-marks-in-input")
p = os.path.join(pk, "round", "WORKER_9_TODO.md")
for k in range(2):
    MOD.save(p, good_card(pk, {7: "SAVE-%d\n<!-- restore-card v1 end --\n<!-- restore-card v2 note -->\nquoted <!-- restore-card v1 end --> stays" % k}))
t = rd(p)
check("I1 a card never carries a line the writer reads as a marker (dropped as the exact markers are); a quoted one stays",
      t.count("<!-- restore-card v1 end --\n") == 0 and "v2 note" not in t and "quoted <!-- restore-card v1 end --> stays" in t
      and len(MOD.split_file(t, closed_only=True)[4]) == 1 and not [x for x in MOD.split_file(t, closed_only=True)[3] if x.strip()], t[-900:])
p, _whole = refl_file("reader", "end-changed")
check("I2 readers unchanged: check still says the damaged top block has no end marker",
      any("no end marker" in w for w in MOD.check_text(rd(p))["warn"]), MOD.check_text(rd(p))["warn"])
r = run_cli(["hook", "--role", "worker-9"], stdin=json.dumps({"source": "clear"}), env={"CYS_PACK_DIR": os.path.dirname(os.path.dirname(p))})
check("I2 readers unchanged: the hook still prints the damaged top card", r.returncode == 0 and "CARD-ONE" in r.stdout, r.stdout[:300])
pk = os.path.join(ROOT, "refl-healthy")
p = os.path.join(pk, "round", "WORKER_9_TODO.md")
wr(p, "# T\n\n" + BODY)
out = []
for k in range(5):
    out.append(run_cli(["save", "--file", p], stdin=good_card(pk, {7: "SAVE-%d" % k}), env={"CYS_PACK_DIR": pk}))
t = rd(p)
parts = MOD.split_file(t)
check("I3 healthy file as before: items whole, 3 history blocks, newest first",
      BODY.rstrip("\n") in t and len(parts[4]) == MOD.HISTORY_KEEP and "SAVE-3" in "\n".join(parts[4][0]) and "SAVE-0" not in t, t[:600])
check("I3 healthy file as before: no marker warning", all("without its end line" not in x.stdout and "CHECK: OK" in x.stdout for x in out),
      out[-1].stdout)


def template_line(cwd, target, env):
    r = run_cli_in(cwd, ["template", "--file", target], env=env)
    return [x for x in r.stdout.split("\n") if " save --file " in x][-1]


def run_cli_in(cwd, args, env):
    e = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL", "TMPDIR")}
    e.update(env)
    return subprocess.run([sys.executable, "-I", "-B", MODULE] + args, capture_output=True, text=True, env=e, cwd=cwd, timeout=30)


def tree(d):
    return set(os.path.join(b, f) for b, _s, fs in os.walk(d) for f in fs)


for label, name in (("plain", "plain/WORKER_1_TODO.md"), ("space", "with space/WORKER 1_TODO.md"),
                    ("backslash", "C:\\Users\\x\\WORKER_1_TODO.md"), ("apostrophe", "o'brien/WORKER_1_TODO.md"),
                    ("shell-characters", "a$HOME (x);&/WORKER_1_TODO.md"), ("korean", "\ud329 \ud3f4\ub354/WORKER_1_TODO.md")):
    cwd = os.path.join(ROOT, "refl-t-" + label)
    target = os.path.join(cwd, name)
    wr(target, "# T\n")
    tenv = {"HOME": os.environ["HOME"], "CYS_PACK_DIR": PACK_SRC,
            "PATH": os.path.dirname(sys.executable) + os.pathsep + os.environ.get("PATH", "")}
    line = template_line(cwd, target, tenv)
    before = tree(cwd)
    b = subprocess.run(["bash", "-c", line + "\n" + good_card(ROOT, {7: "VIA-BASH-" + label}) + "CARD\n"], cwd=cwd,
                       capture_output=True, text=True, env=tenv, timeout=30)
    # a save holds a per-card lock '.<card name>.lock' beside the card, and the lock file stays: it is the one name allowed
    lockp = os.path.join(os.path.dirname(target), ".%s.lock" % os.path.basename(target))
    check("I4 %s path: the printed save line, run by bash, writes exactly the named file" % label,
          b.returncode == 0 and "VIA-BASH-" + label in rd(target) and tree(cwd) - {lockp} == before,
          (b.returncode, b.stderr[-200:], sorted(tree(cwd) - before), line))
    check("I4b %s path: the save's only new entry is the card's own lock file, a regular file, not a link" % label,
          tree(cwd) - before == {lockp} and os.path.isfile(lockp) and not os.path.islink(lockp),
          (sorted(tree(cwd) - before), os.path.isfile(lockp), os.path.islink(lockp)))
    if label == "plain":
        check("I4 plain path: printed unchanged (no quoting)", line.endswith(" save --file %s <<'CARD'" % target), line)
cwd = os.path.join(ROOT, "refl-t-tilde")
os.makedirs(cwd)
wr(os.path.join(os.environ["HOME"], "WORKER_1_TODO.md"), "# T\n")
tenv = {"HOME": os.environ["HOME"], "CYS_PACK_DIR": PACK_SRC,
        "PATH": os.path.dirname(sys.executable) + os.pathsep + os.environ.get("PATH", "")}
line = template_line(cwd, "~/WORKER_1_TODO.md", tenv)
b = subprocess.run(["bash", "-c", line + "\n" + good_card(ROOT, {7: "VIA-BASH-TILDE"}) + "CARD\n"], cwd=cwd,
                   capture_output=True, text=True, env=tenv, timeout=30)
check("I4 a ~ path still means the home folder",
      b.returncode == 0 and "VIA-BASH-TILDE" in rd(os.path.join(os.environ["HOME"], "WORKER_1_TODO.md")) and not tree(cwd),
      (b.returncode, b.stderr[-200:], line))


def bash_word(word):
    return subprocess.run(["bash", "-c", "printf '%s' " + word], capture_output=True, text=True, timeout=30).stdout


for label, raw, want in (("drive", "C:\\Users\\x\\.cys\\pack\\round\\WORKER_1_TODO.md", "C:/Users/x/.cys/pack/round/WORKER_1_TODO.md"),
                         ("drive with a space", "C:\\Users\\x\\a b\\round\\WORKER_1_TODO.md", "C:/Users/x/a b/round/WORKER_1_TODO.md"),
                         ("network share", "\\\\srv\\share\\round\\WORKER_1_TODO.md", "\\\\srv\\share\\round\\WORKER_1_TODO.md")):
    try:
        text = MOD.render_template(raw, windows=True)
    except TypeError as e:
        text = "no windows branch: %s" % e
    line = [x for x in text.split("\n") if " save --file " in x]
    word = line[-1].split(" save --file ", 1)[1].rsplit(" <<", 1)[0] if line else ""
    check("I5 Windows branch (modelled on this host), %s: bash hands save the path" % label,
          bool(word) and bash_word(word) == want and ("Your card file: %s\n" % raw) in text, (word, text[:200]))


def forced(loc):
    r = subprocess.run([sys.executable, "-I", "-B", "-c", "import sys; print(sys.stdout.encoding)"], capture_output=True, text=True,
                       env={"LC_ALL": loc, "PATH": os.environ.get("PATH", "")}, timeout=30)
    return r.stdout.strip().lower().replace("-", "").replace("_", "") not in ("utf8", "")


WORDS = "\ud55c\uae00 \uce74\ub4dc \u2014 dash"
cpk = os.path.join(ROOT, "refl-cp")
MOD.save(os.path.join(cpk, "round", "WORKER_3_TODO.md"), good_card(cpk, {7: WORDS}))
seat = os.path.join(cpk, "round", "CONTEXT", "seat", "worker-3")
wr(os.path.join(seat, "2026-11-29.md"), "# entry\n")
wr(os.path.join(seat, "2026-11-29.json"), json.dumps({
    "covered": "2026-11-29", "counts": {"sent": 1, "sent_with_file": 1, "sent_typed": 0, "received": 1}, "units": {},
    "open": {"open": 1, "file": "round/%s.md" % WORDS, "commit": "abc"}}, ensure_ascii=False))
shutil.copytree(BIN, os.path.join(cpk, "bin"), ignore=shutil.ignore_patterns("tests", "__pycache__"))
shim = os.path.join(ROOT, "refl-py-with-role.sh")          # adds --role only: the hook's own interpreter flags are kept
wr(shim, "#!/bin/sh\nexec '%s' \"$@\" --role worker-3\n" % sys.executable)
os.chmod(shim, 0o755)
MAPHOOK = os.path.join(PACK_SRC, "hooks", "inject-work-map.sh")
for loc in ("ko_KR.CP949", "ko_KR.eucKR", "en_US.ISO8859-1"):
    if not forced(loc):
        print("SKIP I6 %s: this host does not force that code page" % loc)
        continue
    for label, hook_path, py, head in (("restore-card.sh", HOOK, sys.executable, b"[RESTORE CARD] role=worker-3 source=clear"),
                                       ("inject-work-map.sh", MAPHOOK, shim, b"WORK MAP - ")):
        e = {"HOME": os.environ["HOME"], "CYS_ROLE": "worker-3", "CYS_PACK_DIR": cpk, "CYS_PY": py, "LC_ALL": loc, "LANG": loc,
             "PATH": os.environ.get("PATH", "")}
        r = subprocess.run(["/bin/sh", hook_path], input=json.dumps({"source": "clear"}).encode(), capture_output=True, env=e, timeout=30)
        check("I6 %s under %s: prints its block, Korean and the dash as UTF-8 bytes" % (label, loc),
              r.returncode == 0 and r.stdout.startswith(head) and WORDS.encode("utf-8") in r.stdout,
              (r.returncode, len(r.stdout), r.stderr[-300:]))
check("I7 both hooks start Python in UTF-8 mode",
      '"$CYS_PY" -I -B -X utf8 "$_rc_py" hook' in rd(HOOK) and '-I -B -X utf8 "$PACK/bin/javis_context_given.py"' in rd(MAPHOOK))

# ─── J history archive + one save at a time (a history block past HISTORY_KEEP held hand-written text that a save cut;
#     two overlapping saves of one card lost a card body) ────────────────────────────────────────────────────────────
print("[J] history archive, one save at a time")
ARCH = getattr(MOD, "ARCHIVE_DIR", "_restore-card-archive")


def jfiles(card):
    d = os.path.join(os.path.dirname(card), ARCH)
    return sorted(os.path.join(d, n) for n in os.listdir(d)) if os.path.isdir(d) else []


def jcard(pk, k):
    return good_card(pk, {7: "J-SAVE-%d HAND-NOTE-%d\nwritten by hand: keep me %d" % (k, k, k)})


jp = os.path.join(ROOT, "j-archive")
jc = os.path.join(jp, "round", "WORKER_9_TODO.md")
wr(jc, "# T\n")
for k in range(4):
    MOD.save(jc, jcard(jp, k), now=T0 + 10 * k)
oldest = "\n".join(MOD.split_file(rd(jc))[4][-1])           # the block the next save drops (J-SAVE-0)
rc5, info5 = MOD.save(jc, jcard(jp, 4), now=T0 + 40)
af = jfiles(jc)
check("J1a five saves: the dropped history block is in a NEW archive file, verbatim",
      len(af) == 1 and oldest in rd(af[0]) and "HAND-NOTE-0" in rd(af[0]), (len(af), af[:1]))
check("J1b the save that drops names its archive file", rc5 == 0 and info5.get("archived") == (af[0] if af else "-"),
      info5.get("archived"))
first = open(af[0], "rb").read() if af else b""
MOD.save(jc, jcard(jp, 5), now=T0 + 50)
af2 = jfiles(jc)
check("J1c a second drop writes a second new file; the first stays byte-identical",
      len(af2) == 2 and bool(af) and af[0] in af2 and open(af[0], "rb").read() == first
      and "HAND-NOTE-1" in rd([x for x in af2 if x != af[0]][0]), (len(af2), bool(af) and af[0] in af2))
jt = rd(jc)
check("J1d control: the card file keeps HISTORY_KEEP blocks and no longer holds the dropped body",
      len(MOD.split_file(jt)[4]) == MOD.HISTORY_KEEP and "HAND-NOTE-0" not in jt and "HAND-NOTE-1" not in jt, len(MOD.split_file(jt)[4]))

kp = os.path.join(ROOT, "j-keep")
kc = os.path.join(kp, "round", "WORKER_9_TODO.md")
wr(kc, "# T\n")
for k in range(4):
    MOD.save(kc, jcard(kp, k), now=T0 + 10 * k)
wr(os.path.join(kp, "round", ARCH), "a file where the archive folder would go\n")
rck, infok = MOD.save(kc, jcard(kp, 4), now=T0 + 40)
kt = rd(kc)
chk = infok.get("check") or {}
check("J2a the archive cannot be written (a file stands at the folder's name): every history block stays in the card",
      len(MOD.split_file(kt)[4]) == MOD.HISTORY_KEEP + 1 and "HAND-NOTE-0" in kt, len(MOD.split_file(kt)[4]))
check("J2b the save says the history was kept (check not ok, a warn names it)",
      chk.get("ok") is False and any("kept in the file" in w for w in chk.get("warn") or []), (chk.get("ok"), chk.get("warn")))
check("J2c control: rc 0 (the save itself succeeded)", rck == 0, (rck, infok))

lk = os.path.join(ROOT, "j-lock")
lc = os.path.join(lk, "round", "WORKER_9_TODO.md")
MOD.save(lc, jcard(lk, 0), now=T0)
before = open(lc, "rb").read()
had_wait = hasattr(MOD, "SAVE_LOCK_WAIT_S")
saved_wait = getattr(MOD, "SAVE_LOCK_WAIT_S", None)
MOD.SAVE_LOCK_WAIT_S = 0.3
held = MOD._lock_record(lc, 1.0)                              # another save of the same card holds its lock
try:
    rcl, infol = MOD.save(lc, jcard(lk, 1), now=T0 + 10)
finally:
    if held is not None:
        MOD._unlock_record(held)
check("J3a a save while another save holds the card's lock waits, then refuses: rc 1, names the card lock, file untouched",
      held is not None and rcl == 1 and "card lock" in str(infol.get("error")) and open(lc, "rb").read() == before,
      (rcl, held is not None, str(infol)[:200]))
rcu, _iu = MOD.save(lc, jcard(lk, 2), now=T0 + 20)
check("J3b control: after the lock is released the save writes, rc 0", rcu == 0 and "J-SAVE-2" in rd(lc), rcu)
if had_wait:
    MOD.SAVE_LOCK_WAIT_S = saved_wait
else:
    del MOD.SAVE_LOCK_WAIT_S

nc = os.path.join(ROOT, "j-new", "deeper", "round", "WORKER_9_TODO.md")
rcn, _in = MOD.save(nc, jcard(os.path.join(ROOT, "j-new"), 0), now=T0)
check("J4 control: a new card in a new folder saves (rc 0, card at the top)",
      rcn == 0 and os.path.isfile(nc) and MOD.split_file(rd(nc))[2] is True, (rcn, _in))

real_round = os.path.join(ROOT, "j-real-round")
os.makedirs(real_round, exist_ok=True)
lpk = os.path.join(ROOT, "j-linkdir")
os.makedirs(lpk, exist_ok=True)
os.symlink(real_round, os.path.join(lpk, "round"))
try:
    _r5 = MOD.save(os.path.join(lpk, "round", "WORKER_9_TODO.md"), jcard(lpk, 0), now=T0)
except Exception as e:                                       # the link refusal itself is the existing rule's, not this row's
    _r5 = ("raised", type(e).__name__)
check("J5 control: a card folder that is a link gets no lock file written through it",
      not os.path.lexists(os.path.join(real_round, ".WORKER_9_TODO.md.lock")), (_r5, os.listdir(real_round)))

shutil.rmtree(ROOT, ignore_errors=True)
if fails:
    print("FAILED %d: %s" % (len(fails), "; ".join(fails)))
    sys.exit(1)
print("RESTORE-CARD-OK")
