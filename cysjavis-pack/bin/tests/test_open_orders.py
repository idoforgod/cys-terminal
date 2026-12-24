#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_open_orders.py - the open-order ledger (S1-OPENITEMS phase 2, stage-1 item 14): an owner order is never dropped.

What it guards (design round/_evidence/S1-OPENITEMS/P1-NOTE.md section 3; head ruling RULING-S1-OPENITEMS-01, 2026-11-24):
  A classes     first match decides, nothing split, nothing rewritten: H harness, K CEO hand-down, D daemon (delivery-ledger sha,
                every part of a digest; a whole directive this pack ships), M machine label, S seat label, B bare, O owner (the whole
                verbatim text). Q1: a pasted block IS the owner's unless D or S. The label vocabulary is DATA (one list) and is
                tested with the label shapes below and with a heartbeat line (not the owner's).
  B sections    reference numbering of an order (§1..§n) is lossless: the parts joined again equal the text.
  C capture     door 1 (UserPromptSubmit): one appended spool line, nothing printed, exit 0 on anything.
  D ingest      verdict + evidence written per record; only O and K become orders; re-ingest never doubles an order; the same
                text at the same seat while open is "received again"; a partial spool line waits; a rotated spool loses nothing.
  E sweep       door 2 (the seat-change fix): every claude seat's session file from `cys status --json` is read from its offset -
                typed rows and queued rows - so a seat whose config dir has no hook is still captured; rows older than the store
                are ignored; a prompt both doors saw is one record.
  F verbs       only the head (role master) closes; the receiving seat (or the head) marks done-claimed (Q3); done needs the
                checklist covered and ticked + an artifact + evidence; deferred stays listed; the event chain detects tampering.
  G check (Q2)  a checklist exists AND names every § of the order (a task line or "§n not an order: <reason>").
  H start       head <= 2,000 characters, done-claimed first, then open oldest first, "+N more"; a worker sees its own seat's orders.
  I since       the 15a-2 seam: `since --role R --since STAMP` -> JSON Lines {id, at, from, first_line} after the stamp.
  J hook        hooks/owner-orders.sh: capture silent; SessionStart prints the list; Stop silent; exit 0 always.
  K portable    no fcntl, no signal; a held lock skips ingest (the list still prints); a stale lock is broken.
Sealed: temporary directories, isolated HOME, no daemon (CYS_SOCKET / CYS_SURFACE_ID / CYS_ROLE removed), live files untouched.
Output: PASS/FAIL lines; exit 1 on any failure; OPEN-ORDERS-OK when all pass.
"""
import ast
import datetime
import hashlib
import importlib.util
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
PACK_SRC = os.path.dirname(BIN)
MODULE = os.path.join(BIN, "javis_open_orders.py")
HOOK = os.path.join(PACK_SRC, "hooks", "owner-orders.sh")
fails = []
T0 = 1795500000.0   # 2026-11-24T05:20:00Z

HEARTBEAT = ("[heartbeat] phoenix 세대 스냅샷 정기화(6h·P2-4) — 손상 치유 소스 최신화.\n"
             "[snapshot] 세대 생성: 20000101T000000Z  (파일 100건, 누락 0건, 선택부재 2건)\n[gc] 1세대 삭제, 10세대 보관")

# first-line label shapes (made-up unit names, numbers and ids) with the class each gets by label alone
WINDOW_LABELS = (
    ("[CEO -> dept-9 head]", "S"), ("[CEO handdown r903 · pointer only, body on disk]", "K"),
    ("[CEO handdown r904 · pointer only, body on disk]", "K"), ("[CEO handdown r905 · pointer only, body on disk]", "K"),
    ("[CEO handdown r906 · pointer only, body on disk]", "K"), ("[CEO handdown r907 · pointer only, body on disk]", "K"),
    ("[CRITIQUE]", "S"), ("[CSO]", "S"), ("[CYCLE]", "M"), ("[S1-ALPHA worker-2 -> head]", "S"), ("[S1-BRAVO FIX 1 hand-in]", "S"),
    ("[S1-BRAVO FIX 2 hand-in]", "S"), ("[S1-BRAVO FIX 2 question]", "S"), ("[S1-BRAVO run note]", "S"),
    ("[S1-BRAVO run note, item 2]", "S"), ("[S1-BRAVO ask 1]", "S"), ("[S1-BRAVO ask 2 - topic]", "S"),
    ("[S1-BRAVO fix 3 note]", "S"), ("[S1-CHARLIE P1 done - worker-4]", "S"), ("[S1-DELTA P1b done]", "S"),
    ("[S1-ECHO done]", "S"), ("[alert-codex]", "M"), ("[alert]", "M"), ("[chief -> dept-9 head]", "S"), ("[cycle-result]", "M"),
    ("[dept-9 head -> CSO]", "S"), ("[dept-9 head]", "S"), ("[head -> ALL WORKERS]", "S"), ("[head -> worker-2]", "S"),
    ("[head -> worker-3, worker-2]", "S"), ("[head -> worker-3]", "S"), ("[head -> worker-4]", "S"), ("[head -> worker-5]", "S"),
    ("[head -> worker]", "S"), ("[head background session 0000000a -> head]", "S"), ("[heartbeat]", "M"), ("[impl-ticket]", "S"),
    ("[queue.expired]", "M"), ("[reviewer-codex]", "S"), ("[schedule cso-alert-inbox-check-60m]", "M"), ("[w2 S1-ALPHA]", "S"),
    ("[w2]", "S"), ("[w3 STORE FIX 2 table]", "S"), ("[w3 STORE-FIX2]", "S"), ("[w3 CYCLE-ASK]", "S"),
    ("[w3 S1-FOXTROT FIX 1 done]", "S"), ("[w3 S1-GOLF]", "S"), ("[w3 S1-HOTEL]", "S"), ("[w3 S1-ECHO FIX 3 done]", "S"),
    ("[w3 cycle request]", "S"), ("[w3 cycle]", "S"), ("[w59]", "S"), ("[wakeup W-0000000001]", "M"), ("[wakeup W-0000000002]", "M"),
    ("[wakeup W-0000000003]", "M"), ("[wakeup digest 2건]", "M"), ("[wakeup digest 3건]", "M"), ("[wakeup worker-2 self-check]", "M"),
    ("[wakeup worker-9 self-check]", "M"), ("[wakeup]", "M"), ("[worker -> head]", "S"), ("[worker S1-BRAVO]", "S"),
    ("[worker-2 -> head]", "S"), ("[worker-2 S1-INDIA]", "S"), ("[worker-3 -> head]", "S"),
    ("[worker-3 STORE FIX 1b done]", "S"), ("[worker-3 STORE-COPY]", "S"), ("[worker-3 S1-ECHO]", "S"), ("[worker-3]", "S"),
    ("[worker-4 -> head]", "S"), ("[worker-5 -> head]", "S"), ("[worker-5]", "S"), ("[리뷰]", "S"), ("[큐 다이제스트 2건 · 발신 daemon]", "M"),
    ("[큐 다이제스트 2건 · 발신 surface:106]", "M"), ("[큐 다이제스트 2건 · 발신 surface:108]", "M"), ("[큐 다이제스트 2건 · 발신 surface:109]", "M"),
    ("[큐 다이제스트 2건 · 발신 surface:100]", "M"), ("[큐 다이제스트 2건 · 발신 surface:101]", "M"), ("[큐 다이제스트 2건 · 발신 unknown]", "M"),
    ("[큐 다이제스트 3건 · 발신 daemon]", "M"), ("[큐 다이제스트 3건 · 발신 surface:106]", "M"), ("[큐 다이제스트 4건 · 발신 daemon]", "M"),
    ("[큐 다이제스트 5건 · 발신 daemon]", "M"),
)


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" - " + str(detail)[:300]) if (detail and not cond) else ""))
    if not cond:
        fails.append(name)


def load():
    spec = importlib.util.spec_from_file_location("javis_open_orders_under_test", MODULE)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def iso(t):
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


def sha(s):
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def wr(path, text, mode="w"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, mode, encoding="utf-8") as f:
        f.write(text)


def jl(path, rows, mode="a"):
    wr(path, "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows), mode)


def readjl(path):
    try:
        with open(path, encoding="utf-8") as f:
            return [json.loads(x) for x in f if x.strip()]
    except (OSError, ValueError):
        return []


def nlines(path):
    try:
        with open(path, encoding="utf-8") as f:
            return len(f.read().splitlines())
    except OSError:
        return 0


def first(seq, default=None):
    seq = list(seq)
    return seq[0] if seq else default


def new_pack(root, name="pack-dept-dept-9"):
    pack = os.path.join(root, name)
    os.makedirs(os.path.join(pack, "round"), exist_ok=True)
    return pack


def payload(prompt, sid="sess-a"):
    return {"session_id": sid, "transcript_path": "/x/%s.jsonl" % sid, "cwd": "/x", "hook_event_name": "UserPromptSubmit",
            "prompt": prompt}


def env_for(surface="601", role="worker-3"):
    return {"CYS_SURFACE_ID": surface, "CYS_ROLE": role}


def typed_row(text, t, sid):
    return {"type": "user", "message": {"role": "user", "content": text}, "timestamp": iso(t), "sessionId": sid}


def queued_row(text, t, sid):
    return {"type": "attachment", "attachment": {"type": "queued_command", "prompt": text, "origin": {"kind": "human"}},
            "timestamp": iso(t), "sessionId": sid}


def sub_env(home):
    e = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "AITERM_", "JAVIS_"))}
    e["HOME"] = home
    return e


def run(args, env, stdin=""):
    p = subprocess.run([sys.executable, "-I", "-B", MODULE] + args, input=stdin.encode("utf-8"), capture_output=True,
                       env=env, timeout=60)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


try:
    M = load()
except Exception as e:                      # RED: the module does not exist yet
    check("load javis_open_orders.py", False, "%s: %s" % (type(e).__name__, e))
    print("%d FAIL" % len(fails))
    sys.exit(1)
check("load javis_open_orders.py", True)
TMP = tempfile.mkdtemp(prefix="oo-test-")
HOME = os.path.join(TMP, "home")
os.makedirs(HOME)

# ---------------------------------------------------------------------------------------------------------- A classes
C = M.classify
check("A01 owner text -> O", C("이 화면을 표 모양으로 바꾸자. 예시 줄은 남겨라.")[0] == "O")
long_order = "\n".join("%d. 이 문장은 오너의 긴 지시의 한 줄이다 - 빠지면 안 된다." % i for i in range(1, 400))
check("A02 planted long order (%d chars) -> O, one order" % len(long_order), C(long_order)[0] == "O")
pasted = "<pasted_content id=\"ab12\">\n" + long_order + "\n</pasted_content id=\"ab12\">\n위 내용대로 진행하라."
check("A03 Q1: a pasted block the owner sent IS his -> O", C(pasted)[0] == "O")
check("A04 Q1: a pasted block opened by a seat label -> S",
      C("<pasted_content id=\"x\">\n[worker-4 -> head] S1 done: report at p.md\n</pasted_content id=\"x\">")[0] == "S")
check("A05 ruling: a heartbeat line is NOT the owner's (M)", C(HEARTBEAT)[0] == "M", C(HEARTBEAT))
check("A06 [snapshot] first line -> M", C("[snapshot] 세대 생성: 20000101T000000Z")[0] == "M")
check("A07 [gc] first line -> M", C("[gc] 1세대 삭제, 61세대 보관")[0] == "M")
check("A08 planted machine line [wakeup worker-9 self-check] -> M",
      C("[wakeup worker-9 self-check] read /tmp/x and continue the census")[0] == "M")
check("A09 CEO hand-down -> K", C("[CEO handdown r433 · pointer only, body on disk] R433 - do X")[0] == "K")
check("A10 seat arrow label -> S", C("[head 605 -> worker-4] Read and follow X.md")[0] == "S")
check("A10b an arrow alone does not make a seat line: an unknown first word stays the owner's (FIX 1 Y8, gemini 3c)",
      C("[ops bot -> head] the build is done")[0] == "O" and C("[ops bot → head] the build is done")[0] == "O")
check("A11 queue digest -> M", C("[큐 다이제스트 2건 · 발신 surface:605]\n[1/2] [head -> worker-4] x")[0] == "M")
tn = "<task-notification>\n<task-id>a1</task-id>\n<status>completed</status>\n<summary>done</summary>\n</task-notification>\n"
check("A12 a whole task-notification -> H", C(tn)[0] == "H")
check("A13 owner words beside a task-notification -> O, words kept", C(tn + "이제 2단계로 가자.")[0] == "O")
RESUME = ("Your claude.ai usage limit has reset. Continue the task you were working on when the limit was reached; "
          "do not repeat work that is already complete.")     # INTEG-MACHLABELS: the client's measured wording, sha256 e6e0ddf9...
check("A14 the client's usage-limit reset prompt (its measured wording) -> H", C(RESUME)[0] == "H")
check("A15 compaction summary -> H", C("This session is being continued from a previous conversation that ran out")[0] == "H")
check("A16 interrupted marker -> H", C("[Request interrupted by user]")[0] == "H")
check("A17 local command echo -> H", C("<local-command-stdout>ok</local-command-stdout>")[0] == "H")
check("A18 housekeeping command /model -> H",
      C("<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>opus</command-args>")[0] == "H")
check("A19 an owner slash command with words -> O",
      C("<command-name>/loop</command-name>\n<command-message>loop</command-message>\n<command-args>5m check the queue</command-args>")[0] == "O")
check("A20 bare '계속' -> B", C("계속")[0] == "B")
check("A21 bare 'ok' / '3' -> B", C("ok")[0] == "B" and C("3")[0] == "B")
check("A22 image-only prompt is an owner action -> O", C("[Image #1]")[0] == "O")
big = "# WORKER ABSOLUTE DIRECTIVE\n" + ("x" * 21000)
check("A23 a directive title over 20 KB that nothing proves stays the owner's -> O (was D until A7624)", C(big)[0] == "O", C(big))
check("A24 a short text with a directive header stays the owner's -> O", C("# WORKER ABSOLUTE DIRECTIVE\nread it again")[0] == "O")
check("A25 an unknown bracket label stays the owner's -> O", C("[아이디어] 이걸 해보자")[0] == "O"
      and M.label_class("[아이디어] 이걸 해보자") is None)
check("A26 a label later in the text does not decide -> O", C("이걸 먼저 하라.\n[head -> worker] 아래는 참고")[0] == "O")
# the ledger (D)
st = os.path.join(TMP, "state")
os.makedirs(st)
led = os.path.join(st, "delivery-test.jsonl")
d_text = "please read the file and continue the census"
d_digest_part = "[1/2] [head -> worker-4] part one text"
jl(led, [{"sha256": sha(d_text), "ts_epoch": T0 - 30, "surface": "603", "preview": d_text[:40]},
         {"sha256": "0" * 64, "ts_epoch": T0 - 20, "surface": "603", "digest_parts": [{"sha256": sha(d_digest_part)}]},
         {"sha256": "1" * 64, "ts_epoch": T0 - 10, "surface": "603", "preview": "[ops note] the build of 18:00 is done and"},
         {"sha256": sha("receipt body"), "kind": "receipt", "ts_epoch": T0 - 5, "surface": "603", "body_sha256": sha("receipt body")},
         {"sha256": sha("tombstone body"), "kind": "tombstone", "ts_epoch": T0 - 4, "surface": "603", "reason": "surface_closed"}])
idx = M.LedgerIndex([led], T0 - 100, T0 + 100)
check("A27 delivery-ledger sha match -> D", C(d_text, idx, T0, "603")[0] == "D")
check("A28 the same text with no ledger -> O (labels only)", C(d_text)[0] == "O")
check("A29 ledger match on another seat does not count -> O", C(d_text, idx, T0, "604")[0] == "O")
check("A30 ledger row outside the time window does not count -> O", C(d_text, idx, T0 + 3 * 86400, "603")[0] == "O")
check("A31 a digest of which the ledger knows a part and not the whole is not proven -> O (was D or M until row 92)",
      C("[큐 다이제스트 2건]\n" + d_digest_part, idx, T0, "603")[0] == "O")
check("A32 a label line that only BEGINS as a delivered one is not proven by the ledger -> O (was D until 0156-ORDERDIGEST)",
      C("[ops note] the build of 18:00 is done and tested", idx, T0, "603")[0] == "O", C("[ops note] the build of 18:00 is done and tested", idx, T0, "603"))
check("A33 hand-down is checked before the ledger -> K", C("[CEO handdown r9] x", M.LedgerIndex([], None, None), T0, "603")[0] == "K")
check("A34 receipt and tombstone rows are not deliveries (even when their sha field equals the text's)",
      C("receipt body", idx, T0, "603")[0] == "O" and C("tombstone body", idx, T0, "603")[0] == "O")
# ---- 0156-ORDERTITLE (CEO A7624): a text is a directive only when its WHOLE content equals a shipped file or the delivery ledger
# proves the machine as origin of the whole text; title and size decide nothing, in doubt it stays the owner's order.
# The four mixed prompts are codex' (R-75: PROJECT / OVERSEER / WORKER title, a report, a request), here at 4, 22 and 273 KB.
ASK, EXAMPLE = "Please summarize this document.", '<pasted_content id="a">\nExample\n</pasted_content id="a">\n'
P_OPEN, P_CLOSE = '<pasted_content id="7f">\n', '\n</pasted_content id="7f">\n'
TITLES = ("# PROJECT DIRECTIVE", "# OVERSEER DIRECTIVE", "# WORKER ABSOLUTE DIRECTIVE", "# CEO (master of master) DIRECTIVE")
MIXED = (("codex 1: title and request typed, the report pasted", lambda h, r: h + "\n" + ASK + "\n" + P_OPEN + r + P_CLOSE),
         ("codex 2: raw, the request after it", lambda h, r: h + "\n" + r + "\n" + ASK),
         ("codex 3: raw, an example paste, the request after it", lambda h, r: h + "\n" + r + "\n" + EXAMPLE + ASK),
         ("codex 4: raw, the request before it", lambda h, r: ASK + "\n" + h + "\n" + r),
         ("raw, the request between", lambda h, r: h + "\n" + r + ASK + "\n" + r),
         ("pasted, the request before it", lambda h, r: ASK + "\n" + P_OPEN + h + "\n" + r + P_CLOSE),
         ("pasted, the request after it", lambda h, r: P_OPEN + h + "\n" + r + P_CLOSE + ASK),
         ("two pastes, the request between", lambda h, r: P_OPEN + h + "\n" + r + P_CLOSE + ASK + "\n" + P_OPEN + h + "\n" + r + P_CLOSE),
         ("the request inside the paste", lambda h, r: P_OPEN + h + "\n" + r + ASK + P_CLOSE),
         ("no request, nothing proves it", lambda h, r: P_OPEN + h + "\n" + r + P_CLOSE))
for form, make in MIXED:
    lost = [(h, kb, C(make(h, "Report line.\n" * n), ix, T0, "603")[0]) for h in TITLES for kb, n in ((4, 320), (22, 1700), (273, 21000))
            for ix in (None, idx) if C(make(h, "Report line.\n" * n), ix, T0, "603")[0] != "O"]
    check("A39 (A7624) %s: stays the owner's order, 4 titles x 3 sizes, with and without a ledger" % form, not lost, "%d of 24 lost: %s" % (len(lost), lost[:3]))
SHIPPED = sorted(Path(BIN).parent.joinpath("directives").glob("*.md"))
texts = [(p.name, p.read_text(encoding="utf-8")) for p in SHIPPED]
half = [(n, t[:t.index("\n", len(t) // 2)], t[t.index("\n", len(t) // 2):]) for n, t in texts]
bad = [(n, w) for n, t in texts for w, x in (("raw", t), ("pasted", "\n\n" + P_OPEN + t.rstrip("\n") + P_CLOSE)) if C(x)[0] != "D"]
check("A40 (A7624) every shipped directive whole (%d files, raw and pasted, any size, no ledger) is no order -> D" % len(texts), len(texts) > 10 and not bad,
      "%d of %d are orders: %s" % (len(bad), 2 * len(texts), bad[:4]))
bad = [(n, w, C(x)[0]) for (n, t), (_n, a, b) in zip(texts, half) for w, x in (
    ("one line more in the middle", a + "\n" + ASK + b), ("the same, pasted", P_OPEN + a + "\n" + ASK + b + P_CLOSE), ("the end cut off", a),
    ("a request after it", t + "\n" + ASK), ("a request after the paste", P_OPEN + t + P_CLOSE + ASK), ("a request before the paste", ASK + "\n" + P_OPEN + t + P_CLOSE))
    if C(x)[0] != "O"]
check("A41 (A7624) a shipped directive that somebody edited or wrote beside stays the owner's order -> O", not bad, "%d of %d lost: %s" % (len(bad), 6 * len(texts), bad[:4]))
# An installed pack: shipped = the untouched copy (.pristine) and the version of an update that still waits (*.md.new). A directive the
# user edited in his pack and a paper of his own beside it are his words, pasted as an order they stay one.
box = os.path.join(TMP, "installed")
paper = {k: "# WORKER ABSOLUTE DIRECTIVE\n" + "Rule line.\n" * 2200 + k + "\n" for k in ("shipped", "waiting", "edited", "charter")}
for rel, k in ((".pristine/directives/WORKER_DIRECTIVE.md", "shipped"), ("directives/WORKER_DIRECTIVE.md.new", "waiting"),
               ("directives/WORKER_DIRECTIVE.md", "edited"), ("directives/MY_CHARTER.md", "charter")):
    os.makedirs(os.path.dirname(os.path.join(box, rel)), exist_ok=True)
    Path(box, rel).write_text(paper[k], encoding="utf-8")
with patch.object(M, "__file__", os.path.join(box, "bin", "javis_open_orders.py")):
    got = {k: C(x)[0] for k, x in list(paper.items()) + [("shipped, Windows line ends", paper["shipped"].replace("\n", "\r\n"))]}
check("A44 (A7624) installed pack: the shipped copy and the waiting version are no order, an edited one and the user's own paper are",
      got == {"shipped": "D", "waiting": "D", "edited": "O", "charter": "O", "shipped, Windows line ends": "D"}, got)
# Proven origin. The launcher pastes directive + rules + soul + indexes as ONE text that equals no shipped file, inside the terminal's paste
# codes (paste_fence::wrap), and the daemon hashes what it typed: codes included, whitespace folded (delivery.rs normalize).
launch = "# OVERSEER DIRECTIVE - the supervisor seat\n" + "Rule line.\n" * 2200 + "\n■ soul.md\nLast line."
led2 = os.path.join(st, "delivery-launch.jsonl")
jl(led2, [{"sha256": sha(" ".join(("\x1b[200~" + x + "\x1b[201~").split())), "ts_epoch": T0 - 2, "surface": "603", "origin": "send", "chars": len(x)}
          for x in (launch, launch.replace("Last", "Next") + "\n")])
idx2 = M.LedgerIndex([led2], T0 - 100, T0 + 100)
seen = "\n\n" + P_OPEN + launch + P_CLOSE
check("A42 (A7624) a launcher paste that the ledger knows with the paste codes around it -> D, whatever its title", C(seen, idx2, T0, "603") == ("D", "ledger-sha"),
      C(seen, idx2, T0, "603"))
check("A42b ... also when its text ends with a line end, and when it reaches the seat without the client's paste tags",
      C(seen.replace("Last", "Next"), idx2, T0, "603")[0] == "D" and C(launch, idx2, T0, "603")[0] == "D",
      (C(seen.replace("Last", "Next"), idx2, T0, "603"), C(launch, idx2, T0, "603")))
bad = [(w, C(x, i, t, sf)[0]) for w, x, i, t, sf in (
    ("a request after it", seen + ASK, idx2, T0, "603"), ("a request before it", ASK + seen, idx2, T0, "603"), ("one word changed", seen.replace("Last", "My"), idx2, T0, "603"),
    ("a request inside", seen.replace("Last line.", "Last line.\n" + ASK), idx2, T0, "603"), ("another seat", seen, idx2, T0, "604"),
    ("three days later", seen, idx2, T0 + 3 * 86400, "603"), ("no ledger", seen, None, T0, "603")) if C(x, i, t, sf)[0] != "O"]
check("A43 (A7624) control: the same paste with a word of the owner, at another seat, too late or without a ledger stays an order -> O", not bad, bad)
# ---- 0156-ORDERDIGEST (second part of the same rule): a queue digest is the daemon's only when the ledger proves all of it. The row is
# written as the daemon writes it (governance.rs render_queue_digest): the hash of the whole body and of each item without its number.
Q_HDR, Q1, Q2 = "[큐 다이제스트 2건 · 발신 surface:9]\n", "[head -> worker-4] part one text\nits second line", "second part text"
q_all = "%s[1/2] %s\n[2/2] %s\n" % (Q_HDR, Q1, Q2)
q_note = "[ops note] the build of 18:00 is done and every test of the long list in it was green"
led3 = os.path.join(st, "delivery-digest.jsonl")
wsha = lambda x: sha(" ".join(x.split()))
jl(led3, [{"sha256": wsha("an older line"), "ts_epoch": T0 - 50, "surface": "603"},
          {"sha256": wsha(q_all), "ts_epoch": T0 - 5, "surface": "603", "origin": "queue", "preview": " ".join(q_all.split())[:64],
           "digest_parts": [{"sha256": wsha(Q1)}, {"sha256": wsha(Q2)}]},
          {"sha256": wsha(q_note), "ts_epoch": T0 - 4, "surface": "603", "origin": "send", "preview": q_note[:64]}])
idx3 = M.LedgerIndex([led3], T0 - 100, T0 + 100)
got = {k: C(x, idx3, T0, "603")[0] for k, x in (("raw", q_all), ("pasted", P_OPEN + q_all + P_CLOSE), ("label line", q_note), ("label line, pasted", P_OPEN + q_note + P_CLOSE))}
check("A45 (ORDERDIGEST) what the ledger proves whole stays the daemon's -> D", set(got.values()) == {"D"}, got)
Q_MIX = (("behind the last part", q_all + ASK), ("behind it after a blank line", q_all + "\n\n" + ASK), ("between two parts", "%s[1/2] %s\n%s\n[2/2] %s\n" % (Q_HDR, Q1, ASK, Q2)),
         ("between the header and the first part", q_all.replace("\n", "\n" + ASK + "\n", 1)), ("before the header", ASK + "\n" + q_all),
         ("one part changed", q_all.replace("second part", "my part")), ("one part more", q_all + "[3/3] " + ASK), ("the header alone, then the sentence", Q_HDR + ASK),
         ("behind a delivered label line", q_note + "\n" + ASK), ("every part known, the whole not", Q_HDR + "[1/2] " + Q2 + "\n[2/2] " + Q1 + "\n"),
         # codex, row 92, finds 1 and 2: his exact prompts, then the same with the other digest label
         ("codex 1, inside the header's brackets", "[큐 다이제스트 2건 · 발신 surface:9 · 오늘 보고서를 작성하라.]\n[1/2] [head -> worker-4] part one text\nits second line\n[2/2] second part text"),
         ("codex 2, behind the bracket on the header's line", "[큐 다이제스트 2건 · 발신 surface:9] 오늘 보고서를 작성하라."),
         ("behind the bracket, the digest below", q_all.replace("surface:9]", "surface:9] " + ASK, 1)), ("behind a wakeup digest's bracket", "[wakeup digest 2건] " + ASK))
bad = [(k, w, C(x, idx3, T0, "603")[0]) for k, t in Q_MIX for w, x in (("raw", t), ("pasted", P_OPEN + t + P_CLOSE)) if C(x, idx3, T0, "603")[0] != "O"]
bad += [(k, C(x, idx3, T0, "603")[0]) for k, x in (("digest pasted, sentence typed behind", P_OPEN + q_all + P_CLOSE + ASK), ("digest pasted, sentence typed before", ASK + "\n" + P_OPEN + q_all + P_CLOSE),
        ("digest raw, sentence pasted behind", q_all + P_OPEN + ASK + P_CLOSE)) if C(x, idx3, T0, "603")[0] != "O"]
check("A46 (ORDERDIGEST) a sentence of the owner in, before or behind a digest or a label line stays his order -> O", not bad, "%d of 31 lost: %s" % (len(bad), bad))
q_old = q_all.replace("part", "piece")                   # a digest whose row was rotated away
check("A46b control: empty paste blocks alone are proven by nothing", M._ledger_rule(P_OPEN + P_CLOSE, idx3, T0, "603") == (None, None))
check("A47 (ORDERDIGEST) control: without a ledger, and at a time before its first row, the digest's label decides as before -> M",
      C(q_all)[0] == "M" and C(q_old, idx3, T0 - 60, "603")[0] == "M", (C(q_all), C(q_old, idx3, T0 - 60, "603")))
# codex, row 92, find 3: how far back the ledger reaches is asked before the window of the batch drops a row (his times and his prompt)
C3, C4, T3 = "[큐 다이제스트 2건 · 발신 surface:9]\n오늘 보고서를 작성하라.", "오늘 보고서를 작성하라.", 1800000000.0
led4 = os.path.join(st, "delivery-reach.jsonl")
jl(led4 + ".1", [{"sha256": wsha("row one"), "ts_epoch": 1799913599, "surface": "603"}])
jl(led4, [{"sha256": wsha("row two"), "ts_epoch": 1800000001, "surface": "603"}])
got = [C(C3, M.LedgerIndex(order, t, t), t, "603")[0] for t in (T3, 1799913598.0) for order in ([led4 + ".1", led4], [led4, led4 + ".1"])]
check("A48 (codex 3) a row from before the batch's window shows that the ledger reaches back -> O; a prompt older than the ledger stays -> M",
      got == ["O", "O", "M", "M"], got)
# codex, row 92, find 4: one damaged row costs itself, never the batch, and it does not stretch the ledger's reach
DAMAGED = ['{"ts_epoch":1800000000,"digest_parts":1}', '{"ts_epoch":1800000000,"digest_parts":{"sha256":1},"sha256":["x"],"parent":7,"surface":{"a":1},"kind":["receipt"]}',
           '{"ts_epoch":[1],"ts":{"x":1}}', '{"ts_epoch":"soon","ts":"0000-99-99"}', '{"ts_epoch":true,"sha256":"x"}', '{"ts_epoch":1e999,"sha256":"x"}', '{"ts_epoch":NaN,"sha256":"x"}',
           '{"ts_epoch":1' + "0" * 400 + ',"sha256":"x"}', '{"ts_epoch":17', '{"ts_epoch":1.2.3}', '[1,2]', '"text"', 'null', "", "[" * 200000, '{"kind":"receipt"}']
machine, lost4 = "please read the file and go on with the census", []
for k, row in enumerate(DAMAGED + [None]):
    led5 = os.path.join(st, "delivery-damaged-%d.jsonl" % k)
    with open(led5, "w", encoding="utf-8") as f:
        f.write("\n".join((DAMAGED if row is None else [row]) + [json.dumps({"sha256": wsha(machine), "ts_epoch": T3 - 1, "surface": "603"})]) + "\n")
    pk = new_pack(TMP, "pack-dept-damaged-%d" % k)
    for txt, t in ((C4, T3), (machine, T3 + 0.5), (C3, T3 - 5)):
        M.capture(pk, payload(txt, "s-w4"), env_for("603", "worker-4"), now=t)
    res = M.ingest(pk, budget=5.0, now=T3 + 10, ledger_paths=[led5], seats=[])
    if [o["text"] for o in M.orders(pk).values()] != [C4] or res.get("state") != "ok":
        lost4.append(((row or "all together")[:44], res.get("state"), len(M.orders(pk))))
check("A49 (codex 4) a damaged ledger row beside a sound one: the order is taken, the machine's line is known, an older digest stays as it is",
      not lost4, "%d of %d: %s" % (len(lost4), len(DAMAGED) + 1, lost4))
# ---- 0156-LABELBLOCK: the same for every line with a machine's or a seat's label. The owner's words stand behind such a line when the daemon
# typed it into the box he was writing in, so the ledger is asked wherever the daemon has typed to THIS seat by then. A seat it has not typed to
# yet (a first order on the command line; a session moved to a new seat, whose old lines the sweep reads there) leaves the label its word.
B_LINES = ("[wakeup] go on with the next step", "[리뷰] ACCEPT 0/0 a.json", "[head -> worker-4] read the ticket\nand begin", "[alert] watchdog.load_high load_1m=259.4")
led6 = os.path.join(st, "delivery-labels.jsonl")
jl(led6, [{"sha256": wsha(x), "ts_epoch": T0 - 9 + n, "surface": "603", "preview": x[:64]} for n, x in enumerate(B_LINES + (q_all,))]
   + [{"sha256": wsha("body never typed"), "kind": "tombstone", "ts_epoch": T0 - 9, "surface": "605"}, {"sha256": wsha("the first line at its new seat"), "ts_epoch": T0 + 5, "surface": "604"}])
idx6 = M.LedgerIndex([led6], T0 - 100, T0 + 100)
B_MIX = [(x[:10], w, y) for x in B_LINES for w, y in (("next line", x + "\n" + ASK), ("same line", x + " " + ASK), ("a line before", ASK + "\n" + x), ("inside", x.replace(" ", " " + ASK + " ", 1)),
         ("the line pasted, his words typed", P_OPEN + x + P_CLOSE + ASK), ("all pasted", P_OPEN + x + "\n" + ASK + P_CLOSE))]
bad = [(k, w, C(y, idx6, T0, "603")[0]) for k, w, y in B_MIX if C(y, idx6, T0, "603")[0] != "O"]
check("A50 (LABELBLOCK) a sentence of the owner behind, before or in a line with a machine's or a seat's label stays his order -> O", not bad,
      "%d of %d lost: %s" % (len(bad), len(B_MIX), bad))
got = [C(x, idx6, T0, "603")[0] for x in B_LINES] + [C(P_OPEN + x + P_CLOSE, idx6, T0, "603")[0] for x in B_LINES]
check("A51 (LABELBLOCK) control: the same lines alone are the daemon's -> D; without a ledger, and before the daemon typed to the seat, the label decides",
      set(got) == {"D"} and [C(x)[0] for x in B_LINES] == ["M", "S", "S", "M"] and [C(x + " more", idx6, T0 - 20, "603")[0] for x in B_LINES] == ["M", "S", "S", "M"], got)
got = {k: "".join(C(x, idx6, T0, sf)[0] for x in B_LINES + (q_all,)) for k, sf in (("moved to seat 604", "604"), ("seat 605, a dropped line only", "605"), ("seat 606, never typed to", "606"))}
check("A52 (LABELBLOCK) lines typed at the old seat, read at the session's new one, and a first order on the command line are no orders of his -> M, S",
      set(got.values()) == {"MSSMM"}, got)
check("A53 (LABELBLOCK) a prompt whose seat is not known: any seat's row shows that the ledger reaches back -> O, the line alone -> D",
      C(B_LINES[0] + "\n" + ASK, idx6, T0, None)[0] == "O" and C(B_LINES[0], idx6, T0, None)[0] == "D")
# ---- 0156-ACKPING (CEO A7646): the program asks a seat whether it still has its rules. Only a prompt that is WHOLLY such pings is the machine's.
PING = "지침 각성 확인 핑: 너의 절대지침(디렉티브)이 컨텍스트에 살아있다면, 다음 두 토큰을 공백 없이 이어붙인 한 줄을 plain으로 출력하라: 'DIRECTIVE-ACK-' 그리고 '%s'"
one, two = PING % "25494152", PING % "9421007"
RS = os.path.join(os.path.dirname(PACK_SRC), "src", "bin", "cys.rs")
if os.path.isdir(os.path.dirname(RS)):                   # a source tree (an installed pack has no Rust beside it): the text the program really makes
    src = open(RS, encoding="utf-8").read()
    head = re.findall(r'const REINJECT_PING_HEAD: &str = "([^"]*)";', src)
    body = re.findall(r'fn reinject_ping_text\(nonce: &str\) -> String \{\s*format!\(\s*"([^"]*)"', src)
    made = re.sub(r"\\\n\s*", "", body[0]).replace("{REINJECT_PING_HEAD}", head[0]) if len(head) == len(body) == 1 else ""
    check("A54 (ACKPING) the ping that cys.rs makes is the text known here: change both together", made == PING % "{nonce}", (len(head), len(body), made))
got = [C(x)[0] for x in (one, one + "\n\n", one + two, one + "\n" + two + "\n", PING % "1000", PING % "4294967295999")]
check("A55 (ACKPING) one ping, two in a row, blank lines behind, the shortest and the longest number (process id and milliseconds) -> M", set(got) == {"M"}, got)
bad = [(k, C(x)[0]) for k, x in (("a word behind", one + " " + ASK), ("a line behind", one + "\n" + ASK), ("before", ASK + "\n" + one), ("between two", one + "\n" + ASK + "\n" + two),
       ("one word changed", one.replace("plain", "bold")), ("words for the number", PING % ASK), ("a word beside the number", PING % "2549 4152"), ("the head alone", one[:11]), ("cut", one[:-1]),
       ("behind two", one + two + "go")) if C(x)[0] != "O"]
check("A56 (ACKPING) one word more before, between, behind or in it is an order -> O", not bad, bad)
P1, P2 = "[1/2] [head -> worker] part one", "[2/2] [head -> worker] part two"
led7 = os.path.join(st, "delivery-a7646.jsonl")
jl(led7, [{"sha256": wsha(x), "ts_epoch": T0 - 5, "surface": "603", "preview": x[:64], "digest_parts": [{"sha256": wsha(P1[6:])}, {"sha256": wsha(P2[6:])}]}
          for x in ("[큐 다이제스트 2건 · 발신 surface:403]\n%s\n%s" % (P1, P2),)])
idx7 = M.LedgerIndex([led7], T0 - 100, T0 + 100)
got = [C(x, idx7, T0, "603")[0] for x in ("[큐 다이제스트 2건 · 발신 surface:403]\n%s\n%s" % (P1, P2), "[큐 다이제스트 2건 · 발신 surface:403]\n%s\n%s\n%s" % (P1, P2, ASK),
       "[큐 다이제스트 2건 · 발신 surface:403 %s]\n%s\n%s" % (ASK, P1, P2), "[Queue digest: %s]\n%s\n%s" % (ASK, P1, P2), "[digest]\n%s\n%s" % (P1, P2),
       "[큐 다이제스트 2건 · 발신 surface:403]\n%s\n[2/2] %s" % (P1, ASK))]
check("A57 (A7646, the note's digest cases) the proven digest -> D; a request behind it with its preview on record, words in its header, a part no row proves -> O",
      got == ["D", "O", "O", "O", "O", "O"], got)
# the label vocabulary is DATA, one list, and covers every label seen in the window
check("A35 label vocabulary is one data list of (pattern, class K/M/S, reason) rows",
      isinstance(getattr(M, "LABEL_VOCAB", None), (list, tuple)) and len(M.LABEL_VOCAB) > 0
      and all(isinstance(r, tuple) and len(r) == 3 and r[1] in ("K", "M", "S") and r[2] for r in M.LABEL_VOCAB))
bad = [(lbl, exp, M.label_class(lbl + " body text")) for lbl, exp in WINDOW_LABELS if M.label_class(lbl + " body text") != exp]
check("A36 every listed label shape (%d) classifies by label alone as expected" % len(WINDOW_LABELS), not bad, bad[:5])
bad2 = [(lbl, C(lbl + " body text")[0]) for lbl, exp in WINDOW_LABELS if C(lbl + " body text")[0] not in ("M", "S", "K")]
check("A37 no window label is counted as the owner's without the ledger (Q4 fallback)", not bad2, bad2[:5])
check("A38 the rule is recorded with the verdict", isinstance(C(HEARTBEAT)[1], str) and C(HEARTBEAT)[1] != "")

# ---------------------------------------------------------------------------------------------------------- B sections
for name, text, want in (("ko", "첫째 문장이다. 둘째 문장이다!\n셋째 줄\n\n넷째? 다섯째.", 5),
                         ("paste", pasted, 400), ("long", long_order, 399), ("crlf", "a. b.\r\nc\r\n", 3), ("empty", "", 0)):
    parts = M.split_sections(text)
    got = len([n for n, _p in parts if n is not None])
    check("B01 sections lossless and counted (%s: %d)" % (name, want), "".join(p for _n, p in parts) == text and got == want,
          got)
nums = [n for n, _p in M.split_sections("첫째 문장이다. 둘째 문장이다!\n셋째 줄\n\n넷째? 다섯째.") if n is not None]
check("B02 sections numbered 1..5 on sentence and line ends", nums == [1, 2, 3, 4, 5], nums)
tagn = [p for n, p in M.split_sections(pasted) if n is not None and "pasted_content" in p]
tagu = [p for n, p in M.split_sections(pasted) if n is None and "pasted_content" in p]
check("B03 paste tag lines are kept but not numbered", not tagn and len(tagu) == 2, (tagn[:2], len(tagu)))
check("B04 a list marker '12.' is not a section of its own",
      [p.strip() for n, p in M.split_sections("12. 먼저 하라.\n13. 다음 하라.") if n is not None] == ["12. 먼저 하라.", "13. 다음 하라."])

# ---------------------------------------------------------------------------------------------------------- C capture
P1 = new_pack(TMP, "pack-dept-dept-9")
S1 = M.store_dir(P1)
check("C01 store is round/_open_orders (not the live _owner_orders)", S1 == os.path.join(P1, "round", "_open_orders"))
ok = M.capture(P1, payload("첫 지시: 테스트를 먼저 써라."), env_for(), now=T0)
spool = os.path.join(S1, "spool.jsonl")
rows = readjl(spool)
check("C02 capture appends one spool line with the verbatim prompt", ok and len(rows) == 1 and rows[0].get("prompt") == "첫 지시: 테스트를 먼저 써라.")
check("C03 capture records seat and session", rows and rows[0].get("surface") == "601" and rows[0].get("session_id") == "sess-a"
      and rows[0].get("door") == "hook")
check("C04 capture of a non-string prompt writes nothing", not M.capture(P1, {"prompt": None}, env_for(), now=T0)
      and nlines(spool) == 1)
henv = sub_env(HOME)
henv.update({"CYS_PACK_DIR": P1, "CYS_SURFACE_ID": "601"})
rc, out, err = run(["capture"], henv, json.dumps(payload("둘째 지시다.")))
check("C05 CLI capture: rc 0, stdout empty, appended", rc == 0 and out == "" and nlines(spool) == 2, (rc, out, err))
rc, out, err = run(["capture"], henv, "not json {")
check("C07 CLI capture on garbage stdin: rc 0, stdout empty, nothing appended",
      rc == 0 and out == "" and nlines(spool) == 2, (rc, out))
ro = new_pack(TMP, "pack-dept-dept-ro")
os.chmod(os.path.join(ro, "round"), 0o500)
renv = dict(henv, CYS_PACK_DIR=ro)
rc, out, err = run(["capture"], renv, json.dumps(payload("x")))
os.chmod(os.path.join(ro, "round"), 0o700)
check("C08 CLI capture with an unwritable store: rc 0, stdout empty", rc == 0 and out == "", (rc, out))

# ---------------------------------------------------------------------------------------------------------- D ingest
P00 = new_pack(TMP, "pack-dept-dept-71")
for txt, t in ((q_all, T0), (q_all + ASK, T0 + 0.5)):
    M.capture(P00, payload(txt, "s-w4"), env_for("603", "worker-4"), now=t)
res = M.ingest(P00, budget=5.0, now=T0 + 10, ledger_paths=[led3], seats=[])
got = [o["text"] for o in M.orders(P00).values()]
check("D000 (ORDERDIGEST) end to end: the owner's sentence behind a queue digest is in the order list, the digest alone is not",
      got == [q_all + ASK], (res, [len(x) for x in got]))
PB = new_pack(TMP, "pack-dept-labelblock")
trb = os.path.join(TMP, "moved-session.jsonl")
jl(trb, [{"type": "user", "timestamp": M.iso_utc(T0 + n), "uuid": "u%d" % n, "promptId": "p%d" % n, "sessionId": "s-moved", "message": {"role": "user", "content": x}} for n, x in enumerate((B_LINES[0], B_LINES[2], q_all))])
for n, (sf, txt) in enumerate((("603", B_LINES[0]), ("603", B_LINES[0] + "\n" + ASK), ("606", B_LINES[2]))):
    M.capture(PB, payload(txt, "s-%d" % n), env_for(sf, "worker-4"), now=T0 + n / 10.0)
res = M.ingest(PB, budget=5.0, now=T0 + 10, ledger_paths=[led6], seats=[{"role": "cso", "surface": "604", "agent": "claude", "session_file": trb}])
got = [o["text"] for o in M.orders(PB).values()]
check("D001 (LABELBLOCK) end to end, both doors: only the owner's sentence is in the order list; the daemon's line, a new seat's first order and three "
      "lines of a moved session are not", got == [B_LINES[0] + "\n" + ASK] and res.get("records") == 6, (res, [x[:40] for x in got]))
PP = new_pack(TMP, "pack-dept-ackping")
trp = os.path.join(TMP, "ping-session.jsonl")
jl(trp, [{"type": "attachment", "timestamp": M.iso_utc(T0 + 1), "uuid": "a1", "sessionId": "s-ping", "attachment": {"type": "queued_command", "prompt": two}},
         {"type": "user", "timestamp": M.iso_utc(T0 + 2), "uuid": "a2", "promptId": "p-a2", "sessionId": "s-ping", "message": {"role": "user", "content": one}}])
for n, txt in enumerate((one, one + "\n" + ASK)):
    M.capture(PP, payload(txt, "s-%d" % n), env_for("603", "worker-4"), now=T0 + n / 10.0)
res = M.ingest(PP, budget=5.0, now=T0 + 10, ledger_paths=[], seats=[{"role": "worker-5", "surface": "604", "agent": "claude", "session_file": trp}])
got = [o["text"] for o in M.orders(PP).values()]
check("D002 (ACKPING) end to end, both doors: a ping is in no order list, a ping with a sentence of the owner behind it is", got == [one + "\n" + ASK] and res.get("records") == 4, (res, [len(x) for x in got]))
# 0156-ORDERLINE: the one line of an order that begins with machine text shows the owner's first words, not the machine's
HDR, WORDS = Q_HDR.strip(), "use PASS" + "WORD=swordfish-77-blue for the upload"
LINES = [(k, w, x, ASK) for k, t in Q_MIX if k in ("behind the last part", "behind it after a blank line", "between two parts", "between the header and the first part",
          "before the header", "behind a delivered label line") for w, x in (("raw", t), ("pasted", P_OPEN + t + P_CLOSE))]
LINES += [("digest pasted, sentence typed behind", "", P_OPEN + q_all + P_CLOSE + ASK, ASK), ("digest raw, sentence pasted behind", "", q_all + P_OPEN + ASK + P_CLOSE, ASK),
          ("label line pasted, sentence typed behind", "", P_OPEN + "[wakeup] go on" + P_CLOSE + ASK, ASK), ("three lines between two parts", "", q_all.replace("\n[2/2]", "\n" + ASK + "\nsecond\nthird\n[2/2]"), ASK),
          ("eighty lines behind it", "", q_all + ASK + "\nmore" * 80, ASK), ("one part more", "", q_all + "[3/3] " + ASK, "[3/3] " + ASK),
          ("a secret in his words", "", q_all + WORDS, M.seat_text(WORDS)),
          # the place is not known: the first line, and that more follows
          ("one part changed", "", q_all.replace("second part", "my part"), HDR + " (+ 3 lines)"), ("the header alone, then the sentence", "", Q_HDR + ASK, HDR + " (+ 1 line)"),
          # controls: as before
          ("a hand-down of the CEO", "", "[CEO handdown A1] read the file\nand go on\nto the end", "[CEO handdown A1] read the file"), ("the CEO's label typed by the owner", "", "[CEO 지시] do it\nnow", "[CEO 지시] do it"),
          ("a label of the owner's own", "", "[중요] first\nsecond", "[중요] first"), ("an order of three lines", "", "one\ntwo\nthree", "one")]
jl(led3 + ".2", [json.loads(x) for x in open(led3, encoding="utf-8")] + [{"sha256": wsha("[wakeup] go on"), "ts_epoch": T0 - 3, "surface": "603"}])
PL = new_pack(TMP, "pack-dept-orderline")
for n, (k, w, x, want) in enumerate(LINES):
    M.capture(PL, payload(x, "s-w4"), env_for("603", "worker-4"), now=T0 + n / 100.0)
res = M.ingest(PL, budget=5.0, now=T0 + 10, ledger_paths=[led3 + ".2"], seats=[])
by_text = {o["text"]: o for o in M.orders(PL).values()}
since = {r["id"]: r["first_line"] for r in M.since_rows(PL, "master", 0)}
bad = [(k, w, since.get(by_text.get(x, {}).get("oid"))) for k, w, x, want in LINES if since.get(by_text.get(x, {}).get("oid")) != want]
check("D001 (ORDERLINE) the line of an order that begins with machine text shows the owner's first words, else how much follows",
      len(by_text) == len(LINES) and not bad, "%d of %d: %s" % (len(bad), len(LINES), bad))
o = by_text[q_all + ASK]
check("D002 (ORDERLINE) the same in every view of one line: the list, the newest of the card and guard, open --json",
      ASK in M._order_line(o, T0 + 60) and ASK in M._order_line(o, T0 + 60, full=True) and ASK in [r["head"] for r in M.open_summary(PL, "master", newest=99)["newest"]] and M._json_view(o)["first_line"] == ASK,
      (M._order_line(o, T0 + 60), M._json_view(o)["first_line"]))
old = dict(o)
old.pop("own_at", None)
long = M._order_line(dict(old, text=P_OPEN + "[wakeup] " + "look at it " * 20 + P_CLOSE + ASK), T0 + 60)
check("D003 (ORDERLINE) an order filed before this version: the first line and how much follows, in sight behind a long line too",
      M._disp_first(old) == HDR + " (+ 4 lines)" and long.endswith("(+ 1 line)") and M._disp_first({"first_line": "only a line"}) == "only a line", (M._disp_first(old), long[-90:]))
P0 = new_pack(TMP, "pack-dept-dept-70")
lost_text = "# WORKER ABSOLUTE DIRECTIVE\n" + "Report line.\n" * 1700 + "\n" + EXAMPLE + ASK
for txt, t in ((lost_text, T0), (seen, T0 + 0.5)):
    M.capture(P0, payload(txt, "s-w4"), env_for("603", "worker-4"), now=t)
res = M.ingest(P0, budget=5.0, now=T0 + 10, ledger_paths=[led2], seats=[])
got = [o["text"] for o in M.orders(P0).values()]
check("D00 (A7624) end to end: the owner's sentence behind a directive title is in the order list word for word, the launcher's paste is not",
      got == [lost_text], (res, [len(x) for x in got]))
P2 = new_pack(TMP, "pack-dept-dept-8")
S2 = M.store_dir(P2)
for i, (txt, sid, surf, role, t) in enumerate((
        ("오너 지시 하나: 보고서를 고쳐라.", "s-head", "605", "master", T0 + 1),
        (HEARTBEAT, "s-head", "605", "master", T0 + 2),
        ("[head -> worker-4] Read and follow X.md", "s-w4", "603", "worker-4", T0 + 3),
        ("계속", "s-head", "605", "master", T0 + 4),
        ("[CEO handdown r500] 전 부서: 기록을 남겨라.", "s-head", "605", "master", T0 + 5),
        (tn, "s-head", "605", "master", T0 + 6),
        ("오너 지시 하나: 보고서를 고쳐라.", "s-head", "605", "master", T0 + 7200),    # again, same seat, still open
        ("오너 지시 하나: 보고서를 고쳐라.", "s-w2", "600", "worker-2", T0 + 7300))):  # same text, another seat
    M.capture(P2, payload(txt, sid), env_for(surf, role), now=t)
res = M.ingest(P2, budget=5.0, now=T0 + 7400, ledger_paths=[], seats=[])
od = M.orders(P2)
check("D01 ingest ok", isinstance(res, dict) and res.get("state") == "ok", res)
cls = sorted(o["cls"] for o in od.values())
check("D02 only O and K become orders (O x2 seats + K)", cls == ["K", "O", "O"], cls)
again = [o for o in od.values() if o["cls"] == "O" and o["role"] == "master"]
check("D03 same text, same seat, while open -> received 2x, one order", len(again) == 1 and again[0]["received"] == 2,
      [(o["role"], o["received"]) for o in again])
check("D04 the same text at another seat is its own order", any(o["role"] == "worker-2" for o in od.values()))
log = readjl(os.path.join(S2, "log.jsonl"))
check("D05 every record has a logged verdict with its rule (8 records)", len(log) == 8 and all(r.get("cls") and r.get("rule") for r in log),
      len(log))
check("D06 logged classes H/M/S/B/K/O present", {r["cls"] for r in log} >= {"H", "M", "S", "B", "K", "O"}, {r["cls"] for r in log})
check("D07 the order keeps the verbatim text", again and again[0]["text"] == "오너 지시 하나: 보고서를 고쳐라.")
check("D08 an order file per order", os.path.isdir(os.path.join(S2, "orders")) and len(os.listdir(os.path.join(S2, "orders"))) == 3)
res2 = M.ingest(P2, budget=5.0, now=T0 + 7500, ledger_paths=[], seats=[])
check("D09 re-ingest adds nothing", len(M.orders(P2)) == 3 and res2.get("records", 0) == 0, res2)
# a lost cursor (crash before the cursor write) must not double an order
if os.path.isfile(os.path.join(S2, "cursor.json")):
    os.remove(os.path.join(S2, "cursor.json"))
M.ingest(P2, budget=5.0, now=T0 + 7600, ledger_paths=[], seats=[])
log_before = len(readjl(os.path.join(S2, "log.jsonl")))
check("D10 re-reading the whole spool never doubles an order (cursor removed: %s)" % (not os.path.isfile(os.path.join(S2, "cursor.json"))),
      len(M.orders(P2)) == 3
      and [o["received"] for o in M.orders(P2).values() if o["role"] == "master" and o["cls"] == "O"] == [2])
check("D10b ... and logs nothing twice (every record already handled is skipped)",
      len(readjl(os.path.join(S2, "log.jsonl"))) == log_before == 8, (log_before, len(readjl(os.path.join(S2, "log.jsonl")))))
# a partial last line waits for its end
os.makedirs(S2, exist_ok=True)
with open(os.path.join(S2, "spool.jsonl"), "a", encoding="utf-8") as f:
    f.write('{"v": 1, "ts": %f, "door": "hook", "surface": "605", "role": "master", "session_id": "s-head", "prompt": "반쪽' % (T0 + 7700))
M.ingest(P2, budget=5.0, now=T0 + 7710, ledger_paths=[], seats=[])
n_before = len(M.orders(P2))
with open(os.path.join(S2, "spool.jsonl"), "a", encoding="utf-8") as f:
    f.write(' 지시를 끝까지 써라."}\n')
M.ingest(P2, budget=5.0, now=T0 + 7720, ledger_paths=[], seats=[])
check("D11 a partial spool line waits, then becomes one order", n_before == 3 and len(M.orders(P2)) == 4, (n_before, len(M.orders(P2))))
with open(os.path.join(S2, "spool.jsonl"), "a", encoding="utf-8") as f:
    f.write(json.dumps({"v": 1, "ts": T0 + 7800, "door": "hook", "surface": "605", "role": "master", "session_id": "s-head",
                        "prompt": "완전한 줄의 지시."}, ensure_ascii=False) + "\n")
    f.write('{"v": 1, "ts": %f, "door": "hook", "surface": "605", "role": "master", "session_id": "s-head", "prompt": "뒤에 붙은' % (T0 + 7801))
M.ingest(P2, budget=5.0, now=T0 + 7802, ledger_paths=[], seats=[])
with open(os.path.join(S2, "spool.jsonl"), "a", encoding="utf-8") as f:
    f.write(' 반쪽 지시."}\n')
M.ingest(P2, budget=5.0, now=T0 + 7803, ledger_paths=[], seats=[])
texts2 = [o["text"] for o in M.orders(P2).values()]
check("D11b a complete line and a partial line read together: the partial one still waits and is not lost",
      "완전한 줄의 지시." in texts2 and "뒤에 붙은 반쪽 지시." in texts2, len(texts2))
# ledger verdict written at ingest time (D6)
P3 = new_pack(TMP, "pack-dept-dept-7")
M.capture(P3, payload(d_text, "s-w4"), env_for("603", "worker-4"), now=T0)
M.ingest(P3, budget=5.0, now=T0 + 5, ledger_paths=[led], seats=[])
lg = readjl(os.path.join(M.store_dir(P3), "log.jsonl"))
check("D12 a ledger match is logged as D with its evidence", lg and lg[0]["cls"] == "D" and lg[0].get("evidence"), lg[:1])
check("D13 a D record is not an order", lg and not M.orders(P3))
# rotation: the spool rotates once read, and a line appended to the old file after the rotation is still read
P4 = new_pack(TMP, "pack-dept-dept-6")
S4 = M.store_dir(P4)
M.capture(P4, payload("회전 전 지시."), env_for(), now=T0)
saved = M.SPOOL_ROTATE_BYTES
M.SPOOL_ROTATE_BYTES = 10
M.ingest(P4, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
rot = os.path.isfile(os.path.join(S4, "spool.jsonl.1"))
os.makedirs(S4, exist_ok=True)
jl(os.path.join(S4, "spool.jsonl.1"), [{"v": 1, "ts": T0 + 2, "door": "hook", "surface": "601", "role": "worker-3",
                                        "session_id": "sess-a", "prompt": "회전 직후 늦게 붙은 지시."}])
M.capture(P4, payload("회전 후 지시."), env_for(), now=T0 + 3)
M.ingest(P4, budget=5.0, now=T0 + 4, ledger_paths=[], seats=[])
M.SPOOL_ROTATE_BYTES = saved
texts = sorted(o["text"] for o in M.orders(P4).values())
check("D14 a rotated spool loses nothing (late line in the old file read)", rot and texts == sorted(
    ["회전 전 지시.", "회전 직후 늦게 붙은 지시.", "회전 후 지시."]), (rot, texts))

P15 = new_pack(TMP, "pack-dept-dept-15")
M.capture(P15, payload("다시 지시: 표를 고쳐라.", "s-h"), env_for("605", "master"), now=T0)
M.ingest(P15, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
o15 = first(M.orders(P15), "O-none-15")
M.close(P15, o15, "master", "answered", evidence="answered in the head's reply of 05:21, round/x.md section 1", now=T0 + 2)
M.capture(P15, payload("다시 지시: 표를 고쳐라.", "s-h2"), env_for("605", "master"), now=T0 + 3600)
M.ingest(P15, budget=5.0, now=T0 + 3601, ledger_paths=[], seats=[])
check("D15 the same text again AFTER its order was closed is a NEW order (priority 1)", len(M.orders(P15)) == 2
      and sorted(o["state"] for o in M.orders(P15).values()) == ["closed", "open"], [(o["state"]) for o in M.orders(P15).values()])

# ---------------------------------------------------------------------------------------------------------- E sweep
P5 = new_pack(TMP, "pack-dept-dept-5x")
S5 = M.store_dir(P5)
M.capture(P5, payload("앞 좌석에서 친 지시.", "s-old"), env_for("595", "master"), now=T0)   # old head seat, hook registered
M.ingest(P5, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
tr_new = os.path.join(TMP, "claude-default", "projects", "-x", "s-new.jsonl")
jl(tr_new, [typed_row("이전 지시 (가게 생기기 전).", T0 - 3600, "s-new"),                      # before the store existed
            typed_row("새 좌석에서 친 지시 하나.", T0 + 100, "s-new"),
            {"type": "user", "message": {"content": [{"type": "tool_result", "content": "x"}]}, "timestamp": iso(T0 + 101)},
            {"type": "user", "isMeta": True, "message": {"content": "meta text"}, "timestamp": iso(T0 + 102)},
            queued_row("작업 중에 줄 세운 지시.", T0 + 103, "s-new"),
            typed_row(HEARTBEAT, T0 + 104, "s-new")])
seats = [{"role": "master", "surface": "605", "agent": "claude", "session_file": tr_new},
         {"role": "reviewer-codex", "surface": "599", "agent": "codex", "session_file": os.path.join(TMP, "codex.jsonl")}]
r = M.ingest(P5, budget=5.0, now=T0 + 200, ledger_paths=[], seats=seats)
heads = sorted(o["text"] for o in M.orders(P5).values() if o["surface"] == "605")
check("E01 seat change: a seat with no hook is captured by the sweep (typed + queued)",
      heads == sorted(["새 좌석에서 친 지시 하나.", "작업 중에 줄 세운 지시."]), heads)
log5 = readjl(os.path.join(S5, "log.jsonl"))
check("E02 the sweep logs the heartbeat as M, not an order", any(r.get("cls") == "M" and r.get("door") == "typed" for r in log5)
      and heads and all(HEARTBEAT != o["text"] for o in M.orders(P5).values()))
check("E03 rows older than the store are not captured", heads and all("가게 생기기 전" not in (r.get("first_line") or "") for r in log5))
check("E04 tool results and meta rows are not prompts (4 sweep records: 2 orders, heartbeat, none else)",
      len([r for r in log5 if r.get("door") in ("typed", "queued")]) == 3, [r.get("first_line") for r in log5])
check("E05 the old seat's hook order is still there", any(o["surface"] == "595" for o in M.orders(P5).values()))
check("E06 the sweep reports the seats it read", isinstance(r.get("sweep"), dict) and r["sweep"].get("seats") == 1, r.get("sweep"))
jl(tr_new, [typed_row("새 좌석 두 번째 지시.", T0 + 300, "s-new")])
M.ingest(P5, budget=5.0, now=T0 + 400, ledger_paths=[], seats=seats)
check("E07 the sweep continues from its offset (no re-read doubles)", len([o for o in M.orders(P5).values() if o["surface"] == "605"]) == 3)
# both doors saw the same prompt -> one record. TARGETED T4: the two doors are paired on the event identity the CLI gives
# both of them (hook input prompt_id = transcript row promptId), so the fixture carries it; the id-less form is L-T4h.
_pl5 = payload("두 문으로 들어온 지시.", "s-new")
_pl5["prompt_id"] = "pid-e08"
M.capture(P5, _pl5, env_for("605", ""), now=T0 + 500)
_row5 = typed_row("두 문으로 들어온 지시.", T0 + 500.4, "s-new")
_row5["promptId"] = "pid-e08"
jl(tr_new, [_row5])
M.ingest(P5, budget=5.0, now=T0 + 600, ledger_paths=[], seats=seats)
both = [o for o in M.orders(P5).values() if o["text"] == "두 문으로 들어온 지시."]
check("E08 a prompt both doors saw is ONE order received once", len(both) == 1 and both[0]["received"] == 1,
      [(o["received"]) for o in both])
check("E09 the hook record's empty role is resolved from the daemon's seat list", both and both[0]["role"] == "master",
      both[0]["role"] if both else None)
# typed with NBSP in the transcript, plain spaces in the hook payload
M.capture(P5, payload("공백 이 다른 지시.", "s-new"), env_for("605", ""), now=T0 + 700)
jl(tr_new, [typed_row("공백 이 다른 지시.", T0 + 700.2, "s-new")])
M.ingest(P5, budget=5.0, now=T0 + 800, ledger_paths=[], seats=seats)
check("E10 NBSP vs space: still one record", len([o for o in M.orders(P5).values() if "다른" in o["text"]]) == 1)
# a session file that shrank (replaced) is read again from 0 without doubling
wr(tr_new, "")
jl(tr_new, [typed_row("교체된 파일의 새 지시.", T0 + 900, "s-new")])
M.ingest(P5, budget=5.0, now=T0 + 1000, ledger_paths=[], seats=seats)
check("E11 a shrunk session file is read from 0", any(o["text"] == "교체된 파일의 새 지시." for o in M.orders(P5).values()))
# no daemon -> the sweep is skipped and says so; capture by hook still works
r = M.ingest(P5, budget=5.0, now=T0 + 1100, ledger_paths=[], seats=None, status_file=os.path.join(TMP, "missing.json"))
check("E12 no seat list -> sweep skipped with a reason, ingest still ok", r.get("state") == "ok" and r["sweep"].get("skipped"), r)
stf = os.path.join(TMP, "status.json")
wr(stf, json.dumps({"surfaces": [{"surface_ref": "surface:605", "role": "master", "agent": "claude",
                                    "usage": {"session_file": tr_new}}]}))
sts = first(M.seats_from_status(json.load(open(stf))), {})
check("E13 the seat list is read from `cys status --json` shape", sts.get("session_file") == tr_new and sts.get("surface") == "605"
      and sts.get("role") == "master", sts)

# ---------------------------------------------------------------------------------------------------------- F verbs
od = M.orders(P2)
o_head = first(o["oid"] for o in od.values() if o["role"] == "master" and o["cls"] == "O")
o_w2 = first(o["oid"] for o in od.values() if o["role"] == "worker-2")
o_k = first(o["oid"] for o in od.values() if o["cls"] == "K")
check("F00 the orders for the verb tests exist", o_head and o_w2 and o_k)
o_head, o_w2, o_k = o_head or "O-none-1", o_w2 or "O-none-2", o_k or "O-none-3"
ev = "evidence pointer: round/_evidence/X/REPORT.md section 2, test rc 0"
def refused(res, word):
    return isinstance(res, tuple) and not res[0] and word in (res[1] or "")


check("F01 a worker cannot close (refusal names the head)", refused(M.close(P2, o_w2, "worker-2", "answered", evidence=ev), "head"))
check("F02 another worker cannot claim an order it did not receive", refused(M.claim(P2, o_w2, "worker-3", ev), "worker-2"))
ok, msg = M.claim(P2, o_w2, "worker-2", ev, now=T0 + 8000)
check("F03 the receiving seat marks done-claimed (Q3)", ok and M.orders(P2).get(o_w2, {}).get("state") == "claimed", msg)
check("F04 a claim needs an evidence pointer", refused(M.claim(P2, o_head, "master", ""), "evidence"))
check("F05 done needs a covered, ticked checklist", refused(M.close(P2, o_w2, "master", "done", evidence=ev, artifact=MODULE),
                                                            "checklist"))
ck = os.path.join(M.store_dir(P2), "checklists", o_w2 + ".md")
wr(ck, "- [x] §1 보고서를 고쳤다 -> REPORT.md\n")
wr(ck, "- [ ] §1 보고서를 고쳤다 -> REPORT.md\n")
check("F06b done needs every checklist line ticked", refused(M.close(P2, o_w2, "master", "done", evidence=ev, artifact=MODULE),
                                                          "unticked"))
wr(ck, "- [x] §1 보고서를 고쳤다 -> REPORT.md\n")
check("F06 done needs an artifact that exists", refused(M.close(P2, o_w2, "master", "done", evidence=ev, artifact="/nope/x"),
                                                         "artifact"))
ok, msg = M.close(P2, o_w2, "master", "done", evidence=ev, artifact=MODULE, now=T0 + 8100)
check("F07 the head closes done", ok and M.orders(P2).get(o_w2, {}).get("state") == "closed", msg)
check("F08 answered needs evidence", refused(M.close(P2, o_k, "master", "answered", evidence=""), "evidence"))
ok, msg = M.close(P2, o_k, "master", "deferred", reason="waits for the CEO's release of r500", release="CEO word on r500")
check("F09 deferred with reason + release stays listed as deferred", ok and M.orders(P2).get(o_k, {}).get("state") == "deferred", msg)
check("F10 not-an-order needs a reason", refused(M.close(P2, o_head, "master", "not-an-order", reason=""), "reason"))
check("F11 duplicate-of needs an existing order", refused(M.close(P2, o_head, "master", "duplicate-of", dup_of="O-nope"), "O-nope"))
ok, msg = M.close(P2, o_head, "master", "not-an-order", reason="the owner's question was answered in the same turn - no work")
check("F11b not-an-order with a reason closes", ok and M.orders(P2).get(o_head, {}).get("state") == "closed", msg)
M.reopen(P2, o_head, "master", "reopened for the start-list tests below")
ok, msg = M.reopen(P2, o_w2, "master", "the fix did not hold - reopened by the head", now=T0 + 8200)
check("F12 the head reopens", ok and M.orders(P2).get(o_w2, {}).get("state") == "open", msg)
check("F13 the event chain verifies", M.verify_chain(P2)[0], M.verify_chain(P2))
evp = os.path.join(M.store_dir(P2), "events.jsonl")
raw = open(evp, encoding="utf-8").read() if os.path.isfile(evp) else ""
wr(evp, raw.replace('"claim"', '"close"', 1))
check("F14 a rewritten event breaks the chain", '"claim"' in raw and not M.verify_chain(P2)[0])
wr(evp, raw)


def test_p1_verify_empty_boundary():
    env = sub_env(HOME)
    for shape, events in (("missing", None), ("empty", ""), ("LF-only", "\n\n")):
        for label, head, expected_rc, diagnostic in (
            ("absent head", None, 0, "events"),
            ("genesis", M.GENESIS, 0, "events"),
            ("non-genesis head", "a" * 64, 1, "LOSS"),
            ("malformed head", "not a digest", 1, "unavailable"),
        ):
            pack = new_pack(TMP, "p1-empty-" + shape + "-" + label.replace(" ", "-"))
            store = Path(M.store_dir(pack))
            store.mkdir()
            if events is not None:
                (store / "events.jsonl").write_bytes(events.encode("ascii"))
            if head is not None:
                (store / "events.head").write_text(head, encoding="ascii")
            rc, out, err = run(["--pack", pack, "verify"], env)
            check("test_p1_verify_empty_boundary: " + shape + " / " + label,
                  rc == expected_rc and diagnostic in out and not err, (rc, out, err))

    pack = new_pack(TMP, "p1-moving")
    store = Path(M.store_dir(pack))
    store.mkdir()
    event_path = store / "events.jsonl"
    event_path.write_bytes(b"")
    real_read = M._read_bytes
    first_read = True

    def publish_after_empty_sample(path, *args, **kwargs):
        nonlocal first_read
        observed = real_read(path, *args, **kwargs)
        if Path(path) == event_path and first_read:
            first_read = False
            # The shipped writer publishes E and then H. Pause verification at exactly this boundary.
            M._append_event(str(store), {"kind": "order", "oid": "first"})
        return observed

    output = []
    with patch.object(M, "_read_bytes", publish_after_empty_sample), patch.object(M, "_out", output.append):
        rc = M.main(["--pack", pack, "verify"])
    check("test_p1_verify_empty_boundary: first event arrives between samples",
          rc == 1 and len(output) == 1 and "changed" in output[0] and "LOSS" not in output[0], (rc, output))
    check("test_p1_verify_empty_boundary: retry sees the clean first event",
          M.verify_chain(pack) == (True, "1 events, chain intact"))

    for filename in ("events.jsonl", "events.head"):
        pack = new_pack(TMP, "p1-permission-" + filename)
        store = Path(M.store_dir(pack))
        store.mkdir()
        M._append_event(str(store), {"kind": "order", "oid": "permission-control"})
        target = store / filename
        original_mode = stat.S_IMODE(target.stat().st_mode)
        target.chmod(0o000)
        try:
            try:
                target.read_bytes()
            except PermissionError:
                rc, out, err = run(["--pack", pack, "verify"], env)
                observed = (rc, out, err)
                ok = rc == 1 and "unavailable" in out and filename in out and not err
            else:
                # Privileged and Windows runners may still read mode 000. Exercise their error path explicitly.
                def read_with_denial(path, *args, **kwargs):
                    if Path(path) == target:
                        raise PermissionError("fixture read denied")
                    return real_read(path, *args, **kwargs)

                with patch.object(M, "_read_bytes", read_with_denial):
                    try:
                        observed = M.verify_chain(pack)
                    except OSError as exc:
                        observed = (None, str(exc))
                ok = observed[0] is False and "unavailable" in observed[1] and filename in observed[1]
        finally:
            target.chmod(original_mode)
        check("test_p1_verify_empty_boundary: unreadable " + filename, ok, observed)


def test_p1_verify_empty_boundary_read_only():
    def snapshot(root):
        return {
            str(path.relative_to(root)): (path.lstat().st_mode, path.read_bytes() if path.is_file() else None)
            for path in root.rglob("*")
        }

    for shape in ("absent store", "stable loss", "healthy chain"):
        pack = new_pack(TMP, "p1-read-only-" + shape.replace(" ", "-"))
        store = Path(M.store_dir(pack))
        if shape != "absent store":
            store.mkdir()
            (store / "spool.jsonl").write_bytes(b"retained input\n")
        if shape == "stable loss":
            (store / "events.head").write_text("a" * 64, encoding="ascii")
        elif shape == "healthy chain":
            M._append_event(str(store), {"kind": "order", "oid": "healthy-control"})
        before = snapshot(Path(pack))
        rc, out, err = run(["--pack", pack, "verify"], sub_env(HOME))
        check("test_p1_verify_empty_boundary_read_only: " + shape + " result",
              rc == (1 if shape == "stable loss" else 0) and not err, (rc, out, err))
        check("test_p1_verify_empty_boundary_read_only: " + shape + " file names, bytes and modes",
              snapshot(Path(pack)) == before)


def test_p1_verify_event_tail():
    pack = new_pack(TMP, "p1-event-tail")
    store = Path(M.store_dir(pack))
    events, head = store / "events.jsonl", store / "events.head"
    env = sub_env(HOME)
    M.capture(pack, payload("Keep the first order."), env_for(), now=T0)
    M.ingest(pack, now=T0 + 1, ledger_paths=[], seats=[])
    original = events.read_bytes()
    witness = head.read_bytes()
    initial_orders = set(M.orders(pack))
    rc, out, err = run(["--pack", pack, "verify"], env)
    check("P1-tail: healthy emitted row verifies", len(initial_orders) == 1 and original.endswith(b"\n")
          and (rc, out, err) == (0, "1 events, chain intact\n", ""), (rc, out, err))

    incomplete = original[:-1]
    events.write_bytes(incomplete)
    rc, out, err = run(["--pack", pack, "verify"], env)
    check("P1-tail: stable missing LF is damaged", rc == 1 and "missing terminating LF" in out and not err, (rc, out, err))
    check("P1-tail: verifier did not repair either file", events.read_bytes() == incomplete and head.read_bytes() == witness)

    real_read = M._read_bytes

    def finish_after_sample(path, *args, **kwargs):
        sampled = real_read(path, *args, **kwargs)
        if Path(path) == events and sampled[0] == incomplete:
            with events.open("ab") as writer:
                writer.write(b"\n")
        return sampled

    with patch.object(M, "_read_bytes", finish_after_sample):
        ok, why = M.verify_chain(pack)
    check("P1-tail: LF arrives between samples", not ok and "retry" in why and "damaged" not in why, (ok, why))
    check("P1-tail: completed row verifies on retry", M.verify_chain(pack) == (True, "1 events, chain intact"))

    # A separate writer acts on the torn fixture, never the verifier.
    events.write_bytes(incomplete)
    M.capture(pack, payload("Keep a second separate order."), env_for(), now=T0 + 2)
    result = M.ingest(pack, now=T0 + 3, ledger_paths=[], seats=[])
    joined = events.read_bytes()
    # The appender closes a torn last line with LF before its own line (a cut writer left no LF): both records stand.
    shown = (len(joined.splitlines()), len(M.orders(pack)), M.verify_chain(pack)[0])
    check("P1-tail: next real append closes the torn tail first: both records stand, both orders listed, chain intact",
          result["state"] == "ok" and result["orders"] == 1 and joined.startswith(incomplete + b"\n{")
          and len(list((store / "orders").glob("*.json"))) == 2 and shown == (2, 2, True)
          and M.verify_chain(pack) == (True, "2 events, chain intact"), (shown, result))
    events.write_bytes(b'{"cut": 1')
    M._append_line(str(events), {"next": 2})
    check("P1-tail: a half-written line keeps its bytes, the new one stands alone",
          events.read_bytes() == b'{"cut": 1\n{"next": 2}\n', events.read_bytes())

    for value in ([], None, "text", True, 7):
        events.write_bytes(json.dumps(value).encode("ascii") + b"\n")
        rc, out, err = run(["--pack", pack, "verify"], env)
        check("P1-tail: non-object event " + type(value).__name__,
              rc == 1 and "event 1" in out and "not a JSON object" in out and not err, (rc, out, err))


def test_p1_verify_head_publication():
    pack = new_pack(TMP, "p1-head-publication")
    store = Path(M.store_dir(pack))
    store.mkdir()
    M._append_event(str(store), {"kind": "order", "oid": "first"})
    head = store / "events.head"
    prior_head = head.read_bytes()
    real_read, real_replace = M._read_bytes, M._write_atomic
    observations = []

    def check_before_head_replace(path, new_head):
        # An unchanged mismatch has no positive proof of a concurrent writer.
        observations.append(M.verify_chain(pack))

        def publish_after_head_sample(read_path, *args, **kwargs):
            sampled = real_read(read_path, *args, **kwargs)
            if Path(read_path) == head and sampled[0] == prior_head:
                real_replace(path, new_head)
            return sampled

        with patch.object(M, "_read_bytes", publish_after_head_sample):
            observations.append(M.verify_chain(pack))

    with patch.object(M, "_write_atomic", check_before_head_replace):
        M._append_event(str(store), {"kind": "order", "oid": "second"})
    stable, moving = observations
    check("P1-head: unchanged mismatch retains the mismatch result",
          stable[0] is False and "rewritten or cut" in stable[1], stable)
    check("P1-head: head replacement between samples asks for retry",
          moving[0] is False and "retry" in moving[1] and "rewritten or cut" not in moving[1], moving)
    check("P1-head: settled two-record chain verifies", M.verify_chain(pack) == (True, "2 events, chain intact"))


def test_p1_verify_short_append():
    env = sub_env(HOME)
    real_write = os.write

    def snapshot(store):
        return {path.name: (path.lstat().st_mode, path.read_bytes()) for path in store.iterdir()}

    for existing in (0, 1):
        pack = new_pack(TMP, "p1-short-append-%d" % existing)
        store = Path(M.store_dir(pack))
        store.mkdir()
        if existing:
            M._append_event(str(store), {"kind": "order", "oid": "earlier"})
        prior = snapshot(store)
        prefix = prior.get("events.jsonl", (None, b""))[1]
        writes, observations = [], []

        def leave_lf_for_second_write(fd, data):
            if not writes and len(data) > 1 and data[-1] == 10:
                writes.append((fd, bytes(data[:-1])))
                return real_write(fd, data[:-1])
            if writes and fd == writes[0][0] and bytes(data) == b"\n":
                # The actual append loop has received the short return. Pause before it writes the remaining LF.
                before = snapshot(store)
                result = run(["--pack", pack, "verify"], env)
                observations.append((before, result, snapshot(store)))
            return real_write(fd, data)

        with patch.object(M.os, "write", leave_lf_for_second_write):
            M._append_event(str(store), {"kind": "order", "oid": "new"})

        label = "P1-short-write: append %d " % (existing + 1)
        before, result, after = observations[0] if len(observations) == 1 else ({}, (None, "", ""), {})
        rc, out, err = result
        check(label + "paused with old head and missing LF",
              len(observations) == 1 and len(writes) == 1
              and before["events.jsonl"][1] == prefix + writes[0][1]
              and not before["events.jsonl"][1].endswith(b"\n")
              and before.get("events.head") == prior.get("events.head"))
        check(label + "asks for retry without damage", rc == 1 and "retry" in out and "damaged" not in out and not err,
              result)
        check(label + "preserves names, bytes and modes", bool(before) and before == after)
        check(label + "verifies after LF and head publish",
              run(["--pack", pack, "verify"], env) == (0, "%d events, chain intact\n" % (existing + 1), ""))


def test_p1_verify_incomplete_tail_head():
    pack = new_pack(TMP, "p1-incomplete-tail-head")
    store = Path(M.store_dir(pack))
    store.mkdir()
    events, head = store / "events.jsonl", store / "events.head"
    env = sub_env(HOME)
    M._append_event(str(store), {"kind": "order", "oid": "prior"})
    first_row = events.read_bytes()
    M._append_event(str(store), {"kind": "order", "oid": "new"})
    crlf_tail = events.read_bytes()[len(first_row):-1] + b"\r"

    for label, tail, terminator, expected_rc, diagnostic in (
        ("complete CRLF", crlf_tail, b"\n", 0, "chain intact"),
        ("head-covered CRLF missing LF", crlf_tail, b"", 1, "damaged"),
        ("head-covered truncated UTF-8", b'{"oid":"\xe2\x82', b"", 1, "damaged"),
    ):
        events.write_bytes(first_row + tail + terminator)
        head.write_bytes(hashlib.sha256(tail).hexdigest().encode("ascii"))
        rc, out, err = run(["--pack", pack, "verify"], env)
        check("P1-incomplete-head: " + label, rc == expected_rc and diagnostic in out and not err, (rc, out, err))

    events.write_bytes(first_row + crlf_tail)
    matching_head = hashlib.sha256(crlf_tail).hexdigest().encode("ascii")
    unrelated_head = b"a" * 64
    head.write_bytes(unrelated_head)
    rc, out, err = run(["--pack", pack, "verify"], env)
    check("P1-incomplete-head: stable unrelated digest leaves tail unconfirmed",
          rc == 1 and "missing terminating LF" in out and "retry" in out and "damaged" not in out and not err,
          (rc, out, err))

    head.write_bytes(matching_head)
    real_read = M._read_bytes

    def move_head_after_sample(path, *args, **kwargs):
        sampled = real_read(path, *args, **kwargs)
        if Path(path) == head and sampled[0] == matching_head:
            head.write_bytes(unrelated_head)
        return sampled

    with patch.object(M, "_read_bytes", move_head_after_sample):
        observed = M.verify_chain(pack)
    check("P1-incomplete-head: head moves while events are unchanged",
          observed == (False, "ledger boundary changed during verify; retry"), observed)

    def refuse_head_read(path, *args, **kwargs):
        if Path(path) == head:
            raise PermissionError("fixture read denied")
        return real_read(path, *args, **kwargs)

    with patch.object(M, "_read_bytes", refuse_head_read):
        observed = M.verify_chain(pack)
    check("P1-incomplete-head: unreadable head stays unavailable",
          observed[0] is False and "events.head unavailable" in observed[1], observed)


def test_r50_torn_tail_append():
    """A cut writer leaves a last line without LF; the next append must not merge into it (both lines were lost)."""
    d = tempfile.mkdtemp(prefix="r50-torn-", dir=TMP)
    p = os.path.join(d, "torn.jsonl")
    Path(p).write_bytes(b'{"a": 1}')
    got = M._append_line(p, {"b": 2})
    raw = Path(p).read_bytes()
    check("R50a a torn last line is closed with LF before the new line; the returned bytes are the new line only",
          raw == b'{"a": 1}\n{"b": 2}\n' and got == b'{"b": 2}\n', (raw, got))
    p = os.path.join(d, "whole.jsonl")
    Path(p).write_bytes(b'{"a": 1}\n')
    M._append_line(p, {"b": 2})
    check("R50b control: a file that ends with LF gets no extra LF", Path(p).read_bytes() == b'{"a": 1}\n{"b": 2}\n',
          Path(p).read_bytes())
    p = os.path.join(d, "new.jsonl")
    got = M._append_line(p, {"b": 2})
    check("R50c control: a new (empty) file gets no leading LF", Path(p).read_bytes() == b'{"b": 2}\n' == got,
          Path(p).read_bytes())
    p = os.path.join(d, "cut.jsonl")
    Path(p).write_bytes(b'{"a": "cut in the mid')
    M._append_line(p, {"b": 2})
    problems = []
    recs = M._read_jsonl(p, problems)
    check("R50d a line cut mid-object stays visible as damage; the new record after it is read",
          recs == [{"b": 2}] and problems == ["cut.jsonl line 1 is not JSON"], (recs, problems))


test_r50_torn_tail_append()
test_p1_verify_empty_boundary()
test_p1_verify_empty_boundary_read_only()
test_p1_verify_event_tail()
test_p1_verify_head_publication()
test_p1_verify_short_append()
test_p1_verify_incomplete_tail_head()

# ---------------------------------------------------------------------------------------------------------- G check (Q2)
P6 = new_pack(TMP, "pack-dept-dept-4")
M.capture(P6, payload("첫째로 테스트를 써라. 둘째로 고쳐라.\n셋째, 보고하라.", "s-h"), env_for("605", "master"), now=T0)
M.ingest(P6, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
oid6 = first(M.orders(P6), "O-none-6")
probs = M.check(P6)
check("G01 no checklist -> a problem naming the order", oid6 != "O-none-6" and any(oid6 in p for p in probs), probs)
ck6 = os.path.join(M.store_dir(P6), "checklists", oid6 + ".md")
wr(ck6, "- [ ] §1 테스트 -> S1-X\n")
probs = M.check(P6)
check("G02 a checklist that leaves §2-§3 out -> a problem naming them", any("§2" in p and "§3" in p for p in probs), probs)
wr(ck6, "- [ ] §1-§2 테스트와 수정 -> S1-X\n- §3 not an order:\n")
check("G03 'not an order' without a reason does not cover", any("§3" in p for p in M.check(P6)), M.check(P6))
wr(ck6, "- [ ] §1-§2 테스트와 수정 -> S1-X\n- §3 not an order: the report is the head's own step\n")
check("G04 covered by a range + a reasoned 'not an order' -> no problem", oid6 != "O-none-6" and M.check(P6) == [], M.check(P6))
wr(ck6, "- [ ] §1, §2 테스트와 수정\n- [x] §3 보고\n")
check("G05 a list '§1, §2' covers both", oid6 != "O-none-6" and M.check(P6) == [], M.check(P6))
wr(ck6, "- [ ] §1-§3 all\n- [ ] §4 not in the order\n")
check("G06 a § beyond the order -> a problem", any("§4" in p for p in M.check(P6)), M.check(P6))
wr(ck6, "")
check("G07 an empty checklist -> a problem", any(oid6 in p for p in M.check(P6)))
henv6 = dict(sub_env(HOME), CYS_PACK_DIR=P6)
rc, out, err = run(["check"], henv6)
check("G08 CLI check rc 1 with a gap", rc == 1 and oid6 in out, (rc, out[:200]))
wr(ck6, "- [x] §1-§3 done\n")
rc, out, err = run(["check"], henv6)
check("G09 CLI check rc 0 when covered", oid6 != "O-none-6" and rc == 0, (rc, out[:200], err[:200]))

# ---------------------------------------------------------------------------------------------------------- H start
P7 = new_pack(TMP, "pack-dept-dept-3")
for i in range(40):
    M.capture(P7, payload("지시 %02d: 이 일을 해라. " % i + "내용 " * 40, "s-h"), env_for("605", "master"), now=T0 + i * 60)
M.capture(P7, payload("워커 좌석에서 받은 지시.", "s-w2"), env_for("600", "worker-2"), now=T0 + 3000)
M.ingest(P7, budget=10.0, now=T0 + 4000, ledger_paths=[], seats=[])
od7 = M.orders(P7)
w2o = first((o["oid"] for o in od7.values() if o["role"] == "worker-2"), "O-none-7")
M.claim(P7, w2o, "worker-2", ev, now=T0 + 4100)
txt = M.start_text(P7, "master", now=T0 + 5000)
lines = txt.splitlines()
check("H01 head list <= 2,000 characters", 0 < len(txt) <= 2000, len(txt))
check("H02 done-claimed first (Q3)", len(lines) > 1 and w2o in lines[1] and "CLAIMED" in lines[1], lines[:3])
open_ids = [ln.split()[1] for ln in lines[2:] if ln.startswith("OPEN ")]
check("H03 open orders oldest first", open_ids == sorted(open_ids) and len(open_ids) >= 5, open_ids[:4])
last = lines[-1] if lines else ""
check("H04 '+N more' with the command", "more" in last and "javis_open_orders.py open" in last, last)
check("H05 the header counts everything", bool(lines) and "41 open" in lines[0], lines[:1])
# the order's part of each order line (after ' | '); the header and the '+N more' line carry the tool path and are not measured
order_lines = [ln for ln in lines[1:] if not ln.startswith("+")]
check("H06 a line shows at most 80 characters of the order",
      len(order_lines) > 2 and all(" | " in ln and len(ln.split(" | ", 1)[1]) <= M.FIRST_LINE_CAP for ln in order_lines),
      [len(ln.split(" | ", 1)[-1]) for ln in order_lines][:5])
wtxt = M.start_text(P7, "worker-2", now=T0 + 5000)
check("H07 a worker sees the order typed at its seat", w2o in wtxt and "지시 00" not in wtxt, wtxt[:200])
check("H08 a worker with no order prints nothing", w2o in wtxt and M.start_text(P7, "worker-5", now=T0 + 5000) == "")
P8 = new_pack(TMP, "pack-dept-dept-2")
t9 = M.start_text(P8, "master", now=T0)
check("H09 head with no store prints one short line (the tool path, which depends on where the pack sits, not counted)",
      0 < len(t9.replace(M.tool_cmd(P8), "<cmd>")) < 200, len(t9))


def test_r50_reserve_long_pack_path():
    """The head's list keeps HEAD_BUDGET whatever the pack path: the '+N more' line carries the tool path, so its room is the real
    line's length, never a fixed reserve. ~244 characters of pack path: past ~190 the overrun shows whatever room the rows leave."""
    seg = "long-folder-name-" + "x" * 33
    pk = new_pack(os.path.join(TMP, "r50-reserve", seg, seg, seg), "pack-dept-dept-4")
    for i in range(40):
        M.capture(pk, payload("지시 %02d: 이 일을 해라. " % i + "내용 " * 40, "s-r"), env_for("605", "master"), now=T0 + i * 60)
    M.ingest(pk, budget=10.0, now=T0 + 4000, ledger_paths=[], seats=[])
    txt = M.start_text(pk, "master", now=T0 + 5000)
    tl = txt.splitlines()
    last = tl[-1] if tl else ""
    check("R50e a head list stays within HEAD_BUDGET with a long pack path (the '+N more' line carries the path)",
          0 < len(txt) <= M.HEAD_BUDGET, (len(pk), len(txt), len(last)))
    check("R50f control: the list still ends with '+N more' and the full command, and the header counts all 40",
          last.startswith("+") and (M.tool_cmd(pk) + " open") in last and "40 open" in (tl[0] if tl else ""),
          ((tl[0] if tl else "")[:80], last[-40:]))


test_r50_reserve_long_pack_path()

# ---------------------------------------------------------------------------------------------------------- I since
rows = M.since_rows(P7, "master", T0 + 39 * 60 - 1)
check("I01 since: only orders at/after the stamp", len(rows) == 2, len(rows))
check("I02 since: rows carry id, at, from, first_line", rows and set(rows[0]) >= {"id", "at", "from", "first_line"}
      and rows[0]["from"].startswith("owner") and len(rows[0]["from"]) <= 24, rows[:1])
check("I03 since: a worker gets its own seat's orders only", [r["id"] for r in M.since_rows(P7, "worker-2", 0)] == [w2o])
penv = dict(sub_env(HOME), CYS_PACK_DIR=P7)
rc, out, err = run(["since", "--role", "master", "--since", iso(T0 + 39 * 60 - 1)], penv)
jrows = [json.loads(x) for x in out.splitlines() if x.strip()]
check("I04 CLI since: rc 0, JSON Lines", rc == 0 and len(jrows) == 2 and jrows[0]["id"].startswith("O-"), (rc, out[:200], err[:200]))
rc, out, err = run(["since", "--role", "master", "--since", "not-a-time"], penv)
check("I05 CLI since with an unreadable stamp: rc 2", rc == 2, rc)

# ---------------------------------------------------------------------------------------------------------- J hook
check("J01 hooks/owner-orders.sh exists and is executable", os.path.isfile(HOOK) and os.access(HOOK, os.X_OK))
if os.path.isfile(HOOK):
    P9 = new_pack(TMP, "pack-dept-dept-1")
    hk = sub_env(HOME)
    hk.update({"CYS_PACK_DIR": P9, "CYS_SURFACE_ID": "601", "CYS_ROLE": "master"})

    def hook(ev, prompt=None, source=None):
        pl = {"session_id": "s-hook", "transcript_path": "/x/s-hook.jsonl", "cwd": "/x", "hook_event_name": ev}
        if prompt is not None:
            pl["prompt"] = prompt
        if source is not None:
            pl["source"] = source
        p = subprocess.run(["sh", HOOK], input=json.dumps(pl).encode("utf-8"), capture_output=True, env=hk, timeout=60)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

    rc, out, err = hook("UserPromptSubmit", prompt="훅으로 들어온 오너 지시.")
    check("J02 UserPromptSubmit: rc 0, stdout empty, spooled", rc == 0 and out == ""
          and os.path.isfile(os.path.join(M.store_dir(P9), "spool.jsonl")), (rc, out, err[:200]))
    rc, out, err = hook("SessionStart", source="startup")
    check("J03 SessionStart: rc 0, prints the open order", rc == 0 and "훅으로 들어온 오너 지시." in out, (rc, out[:300], err[:300]))
    rc, out, err = hook("SessionStart", source="resume")
    check("J03b SessionStart on resume: rc 0, prints nothing", rc == 0 and out == "", (rc, out[:200]))
    rc, out, err = hook("Stop")
    check("J04 Stop: rc 0, stdout empty", rc == 0 and out == "", (rc, out[:200]))
    hk2 = dict(hk, PATH="/nonexistent", CYS_PY="")
    p = subprocess.run(["/bin/sh", HOOK], input=b"{}", capture_output=True, env=hk2, timeout=60)
    check("J05 no python: rc 0, stdout empty", p.returncode == 0 and p.stdout == b"", (p.returncode, p.stdout[:100]))

# ---------------------------------------------------------------------------------------------------------- K portable
tree = ast.parse(open(MODULE, encoding="utf-8").read())
imported = set()
for node in ast.walk(tree):
    if isinstance(node, ast.Import):
        imported.update(a.name.split(".")[0] for a in node.names)
    elif isinstance(node, ast.ImportFrom) and node.module:
        imported.add(node.module.split(".")[0])
check("K01 no fcntl / signal / msvcrt-only path (POSIX-only modules absent)", not (imported & {"fcntl", "signal", "termios"}), imported)
P10 = new_pack(TMP, "pack-dept-dept-0")
M.capture(P10, payload("잠금 중에도 보여야 할 지시."), env_for("605", "master"), now=T0)
M.ingest(P10, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
M.capture(P10, payload("잠금 때문에 아직 안 들어간 지시."), env_for("605", "master"), now=T0 + 2)
lockp = os.path.join(M.store_dir(P10), ".lock")
wr(lockp, json.dumps({"pid": os.getpid(), "ts": time.time()}))
r = M.ingest(P10, budget=0.5, now=T0 + 3, ledger_paths=[], seats=[])
check("K02 a held lock skips ingest (state locked), nothing lost", r.get("state") == "locked" and len(M.orders(P10)) == 1, r)
check("K03 the list still prints under a held lock", "잠금 중에도" in M.start_text(P10, "master", now=T0 + 4))
wr(lockp, json.dumps({"pid": 999999, "ts": time.time() - 3600}))
os.utime(lockp, (time.time() - 3600, time.time() - 3600))
r = M.ingest(P10, budget=5.0, now=T0 + 5, ledger_paths=[], seats=[])
check("K03b a stale lock is broken and ingest runs", r.get("state") == "ok" and len(M.orders(P10)) == 2, r)
check("K04 the lock is released after ingest", not os.path.exists(lockp))

# ---------------------------------------------------------------------------------------------------------- L FIX 1 (codex-2 r1 + gemini r1)
# Y1 SECRETS - the ledger keeps the owner's text verbatim; every printed / seat-visible form masks secret-shaped spans
TOKA = "FAKE_OWNER_TOKEN_a31d7f9c"
# Synthetic tokens, built from fragments so this source file holds no secret-shaped literal (the repo's secret scan
# would - rightly - refuse it). Each value has the SHAPE the masker must catch; none is a real credential.
def _fake(*parts):
    return "".join(parts)


_ALNUM = "abcdEFGH1234ijklMNOP5678qrstUVWX"
KEYS = {"openai": _fake("sk", "-proj-", _ALNUM[:24]), "github": _fake("gh", "p_", _ALNUM),
        "github-oauth": _fake("gh", "o_", _ALNUM[:28]), "github-pat": _fake("github", "_pat_", "11ABCDEFG0123456789_abcdefghij"),
        "slack": _fake("xo", "xb-", "1234567890-abcdefghijkl"), "aws": _fake("AK", "IA", "IOSFODNN7EXAMPLE"),
        "aws-session": _fake("AS", "IA", "IOSFODNN7EXAMPLE"), "google": _fake("AI", "za", "SyA1234567890abcdefghijklmnopqrstu"),
        "gitlab": _fake("gl", "pat-", _ALNUM[:20])}
mask = getattr(M, "mask_secrets", None)
for kind, tok in KEYS.items():
    got = mask("use " + tok + " now") if mask else ""
    check("L-Y1a token prefix masked (%s)" % kind, tok not in got and "«secret:" in got and got.startswith("use ") and got.endswith(" now"), got)
pem = _fake("-----BEGIN OPENSSH PRIV", "ATE KEY-----\n", "b3BlbnNzaC1rZXktdjEAAAAABG5vbmU", "\n-----END OPENSSH PRIV", "ATE KEY-----")
got = mask("key:\n" + pem + "\nthanks") if mask else ""
check("L-Y1b a PEM key block is masked whole", "BEGIN OPENSSH" not in got and "b3BlbnNz" not in got and "«secret:" in got
      and got.endswith("thanks"), got)
for line in ("API_TOKEN=" + TOKA, "export OPENAI_API_KEY='" + TOKA + "'", "password: " + TOKA, "db_passwd = " + TOKA,
             "AUTH=" + TOKA, "client_secret: \"" + TOKA + "\"", "aws_credentials=" + TOKA, "apiKey: " + TOKA):
    got = mask(line) if mask else line
    check("L-Y1c NAME=value masked: %s" % line.split(TOKA)[0].strip()[:24], TOKA not in got and "«secret:" in got, got)
for kind, span in (("hex", "deadbeef" * 5), ("base64", "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo5ODc2")):
    got = mask("value " + span + " end") if mask else ""
    check("L-Y1d a run of >= 32 %s characters is masked" % kind, span not in got and "«secret:" in got, got)
for plain in ("author: Kim, keyboard: 2 keys", "이 화면을 표 모양으로 바꾸자. 예시 줄은 남겨라.", "O-20000101T000000Z-00000000 closed",
              "see round/_evidence/S1-OPENITEMS/p2/REPORT-S1-OPENITEMS-P2.md section 2"):
    check("L-Y1e ordinary text is not masked: %s" % plain[:30], mask(plain) == plain if mask else False, mask(plain) if mask else None)
check("L-Y1f the mask format is «secret:<kind>:<length>»", mask is not None and mask("x API_TOKEN=" + TOKA) == "x API_TOKEN=«secret:assignment:%d»" % len(TOKA),
      mask("x API_TOKEN=" + TOKA) if mask else None)
PY1 = new_pack(TMP, "pack-dept-dept-31")
paste1 = "<pasted_content>\nAPI_TOKEN=" + TOKA + "\nPlease rotate this test credential.\n</pasted_content>"
M.capture(PY1, payload(paste1, "s-y1"), env_for("605", "master"), now=T0)
M.capture(PY1, payload(KEYS["github"] + " 이 토큰을 폐기하라.", "s-y1"), env_for("605", "master"), now=T0 + 5)
M.ingest(PY1, budget=5.0, now=T0 + 10, ledger_paths=[], seats=[])
od1 = M.orders(PY1)
raw_orders = "".join(open(os.path.join(M.store_dir(PY1), "orders", n), encoding="utf-8").read()
                     for n in os.listdir(os.path.join(M.store_dir(PY1), "orders")))
check("L-Y1g the ledger keeps the owner's text VERBATIM (ruling Q1)", TOKA in raw_orders and len(od1) == 2)
st1 = M.start_text(PY1, "master", now=T0 + 60)
check("L-Y1h the session-start list masks it", TOKA not in st1 and KEYS["github"] not in st1 and "«secret:" in st1, st1)
sr1 = json.dumps(M.since_rows(PY1, "master", 0), ensure_ascii=False)
check("L-Y1i since rows (the restore-card seam) mask it", TOKA not in sr1 and KEYS["github"] not in sr1, sr1[:300])
penv1 = dict(sub_env(HOME), CYS_PACK_DIR=PY1)
outs = [run(["open"], penv1)[1], run(["open", "--json"], penv1)[1]] + [run(["show", o], penv1)[1] for o in od1]
check("L-Y1j open, open --json and show mask it (every printed form)", all(TOKA not in x and KEYS["github"] not in x for x in outs)
      and all("«secret:" in x for x in outs[2:]), [x[:120] for x in outs])
logt = open(os.path.join(M.store_dir(PY1), "log.jsonl"), encoding="utf-8").read()
check("L-Y1k log.jsonl first lines are masked", TOKA not in logt and KEYS["github"] not in logt, logt[:300])
for tag in ("<local-command-stdout>", "<local-command-stderr>", "<bash-stdout>", "<bash-stderr>"):
    end = tag.replace("<", "</")
    c = C(tag + "TOKEN=" + TOKA + end)
    check("L-Y1l %s rows are never owner orders" % tag, c[0] == "H", c)
PY2 = new_pack(TMP, "pack-dept-dept-32")
M.capture(PY2, payload("<local-command-stdout>SECRET_KEY=" + TOKA + "</local-command-stdout>", "s-y2"), env_for("605", "master"), now=T0)
M.ingest(PY2, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
check("L-Y1m a local command echo leaves no text in the log", TOKA not in open(os.path.join(M.store_dir(PY2), "log.jsonl"),
                                                                                 encoding="utf-8").read() and not M.orders(PY2))
modes = {}
for cur, dirs, files in os.walk(M.store_dir(PY1)):
    for n in files:
        if not n.startswith(".") or n == ".lock":
            modes[os.path.relpath(os.path.join(cur, n), M.store_dir(PY1))] = stat.S_IMODE(os.stat(os.path.join(cur, n)).st_mode)
check("L-Y1n every ledger file is 0600", modes and all(v == 0o600 for v in modes.values()), {k: oct(v) for k, v in modes.items()})
check("L-Y1o the ledger folders are 0700", stat.S_IMODE(os.stat(M.store_dir(PY1)).st_mode) == 0o700
      and stat.S_IMODE(os.stat(os.path.join(M.store_dir(PY1), "orders")).st_mode) == 0o700)
if os.path.isfile(HOOK):
    PY3 = new_pack(TMP, "pack-dept-dept-33")
    hk3 = dict(sub_env(HOME), CYS_PACK_DIR=PY3, CYS_SURFACE_ID="605", CYS_ROLE="master")
    for hev, extra in (("UserPromptSubmit", {"prompt": paste1}), ("SessionStart", {"source": "startup"})):
        pl = dict({"session_id": "s-hook-y1", "transcript_path": "/x/s.jsonl", "cwd": "/x", "hook_event_name": hev}, **extra)
        p3 = subprocess.run(["sh", HOOK], input=json.dumps(pl).encode("utf-8"), capture_output=True, env=hk3, timeout=60)
        o3 = p3.stdout.decode("utf-8", "replace")
        check("L-Y1p real hook %s: the token is in no stdout" % hev, p3.returncode == 0 and TOKA not in o3
              and (hev == "UserPromptSubmit" or "«secret:" in o3), (p3.returncode, o3[:300]))
# Y1b (THE BAR run 1, gemini run_audit.py priority 1): a Stripe-form secret key (sk_/rk_ + live_/test_) - standalone, or joined
# to a name by "_" as in gemini's planted SECRET_OWNER_PASTE_sk_live_6666 - is masked as the WHOLE word run.
STRIPE = {"sk-live": _fake("sk", "_live_", _ALNUM[:24]), "sk-test": _fake("sk", "_test_", _ALNUM[:24]),
          "rk-live": _fake("rk", "_live_", _ALNUM[:24]), "rk-test": _fake("rk", "_test_", _ALNUM[:24])}
for kind, tok in STRIPE.items():
    got = mask("use " + tok + " now") if mask else ""
    check("L-Y1q Stripe-form key masked (%s)" % kind, tok not in got and "«secret:stripe:%d»" % len(tok) in got
          and got.startswith("use ") and got.endswith(" now"), got)
GEM_TOK = _fake("SECRET_OWNER_PASTE_", "sk", "_live_", "6666")
got = mask("배포 설정값 " + GEM_TOK + " 확인하고 적용하라.") if mask else ""
check("L-Y1r a Stripe-form key joined to a name is masked as the whole run", GEM_TOK not in got and "live_6666" not in got
      and got == "배포 설정값 «secret:stripe:%d» 확인하고 적용하라." % len(GEM_TOK), got)
for plain in ("desk_live_feed is on", "use " + _fake("sk", "_live_") + " keys only", "task_test_runner passed", "risk_live_view"):
    check("L-Y1s a word that merely contains the letters is not masked: %s" % plain[:24], mask(plain) == plain if mask else False,
          mask(plain) if mask else None)
for kind, tok in list(KEYS.items())[:3] + [("stripe", STRIPE["sk-live"])]:
    got = mask("use " + tok + " now") if mask else ""
    check("L-Y1u a mark is never masked again: exact «secret:%s:<n>» (%s)" % (kind, kind), got == "use «secret:%s:%d» now" % (kind, len(tok))
          and (mask(got) == got if mask else False), got)
PY4 = new_pack(TMP, "pack-dept-dept-34")
paste4 = "<pasted_content id=\"o1\">\n배포 설정값 " + GEM_TOK + " 확인하고 적용하라.\n</pasted_content id=\"o1\">"
M.capture(PY4, payload(paste4, "s-y1b"), env_for("605", "master"), now=T0)
M.ingest(PY4, budget=5.0, now=T0 + 10, ledger_paths=[], seats=[])
st4 = M.start_text(PY4, "master", now=T0 + 60)
check("L-Y1t gemini's owner-paste case: the token is in no session-start text", len(M.orders(PY4)) == 1 and GEM_TOK not in st4
      and "«secret:stripe:" in st4, st4[:400])

# Y2 START / PROMPT SAFETY - only regular files, no link follow, everything under the hook's deadline, status asked once
import signal as _sig


def hook_bounded(pack, event, extra_env=None, limit=12, prompt="Y2 안전 점검 지시."):
    e = dict(sub_env(HOME), CYS_PACK_DIR=pack, CYS_SURFACE_ID="605", CYS_ROLE="master")
    e.update(extra_env or {})
    pl = {"session_id": "s-y2", "transcript_path": "/x/s.jsonl", "cwd": "/x", "hook_event_name": event, "prompt": prompt,
          "source": "startup"}
    t1 = time.monotonic()
    pr = subprocess.Popen(["/bin/sh", HOOK], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=e,
                          start_new_session=True)
    timed = False
    try:
        o, er = pr.communicate(json.dumps(pl).encode("utf-8"), timeout=limit)
    except subprocess.TimeoutExpired:
        timed = True
        os.killpg(pr.pid, _sig.SIGKILL)
        o, er = pr.communicate()
    return pr.returncode, o.decode("utf-8", "replace"), er.decode("utf-8", "replace"), time.monotonic() - t1, timed


DEADLINE = getattr(M, "HOOK_DEADLINE_S", 4.0)
if os.path.isfile(HOOK):
    for name in ("store.json", "spool.jsonl", "spool.jsonl.1", "cursor.json", "seen.json", "log.jsonl", "events.jsonl",
                 "events.head", ".lock"):
        for event in ("UserPromptSubmit", "SessionStart"):
            pk = new_pack(TMP, "pack-y2-%s-%s" % (name.strip(".").replace(".", "-"), event[:4]))
            M.capture(pk, payload("먼저 들어온 지시.", "s-y2"), env_for("605", "master"), now=T0)
            M.ingest(pk, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
            fpath = os.path.join(M.store_dir(pk), name)
            if os.path.exists(fpath):
                os.remove(fpath)
            os.mkfifo(fpath)
            rc, o, er, sec, timed = hook_bounded(pk, event)
            good = (not timed and rc == 0 and sec < DEADLINE + 3
                    and (o == "" if event == "UserPromptSubmit" else ("ledger not read" in o or "먼저 들어온 지시" in o)))
            check("L-Y2a FIFO at %s: the real %s hook returns in its bound, exit 0, %s" % (
                name, event, "silent" if event == "UserPromptSubmit" else "list or one 'ledger not read' line"), good,
                (rc, round(sec, 2), timed, o[:160], er[-160:]))
    pko = new_pack(TMP, "pack-y2-order-fifo")
    M.capture(pko, payload("주문 파일 FIFO.", "s-y2"), env_for("605", "master"), now=T0)
    M.ingest(pko, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
    oidf = first(M.orders(pko), "O-none")
    os.mkfifo(os.path.join(M.store_dir(pko), "checklists", oidf + ".md")) if os.path.isdir(os.path.join(M.store_dir(pko), "checklists")) \
        else (os.makedirs(os.path.join(M.store_dir(pko), "checklists")), os.mkfifo(os.path.join(M.store_dir(pko), "checklists", oidf + ".md")))
    rc, o, er, sec, timed = hook_bounded(pko, "SessionStart")
    check("L-Y2b FIFO as a checklist: SessionStart returns in its bound", not timed and rc == 0 and sec < DEADLINE + 3, (rc, round(sec, 2), o[:200]))
    pkl = new_pack(TMP, "pack-y2-dirlink")
    outside = os.path.join(TMP, "y2-outside-dir")
    os.makedirs(outside)
    os.symlink(outside, M.store_dir(pkl), target_is_directory=True)
    for event in ("UserPromptSubmit", "SessionStart"):
        rc, o, er, sec, timed = hook_bounded(pkl, event)
        check("L-Y2c the ledger folder is a link: %s writes nothing outside, exit 0" % event, not timed and rc == 0
              and os.listdir(outside) == [] and (o == "" if event == "UserPromptSubmit" else "ledger not read" in o),
              (rc, os.listdir(outside), o[:200]))
    pks = new_pack(TMP, "pack-y2-spoollink")
    M.capture(pks, payload("링크 전 지시.", "s-y2"), env_for("605", "master"), now=T0)
    victim = os.path.join(TMP, "y2-victim.txt")
    wr(victim, "KEEP\n")
    os.remove(os.path.join(M.store_dir(pks), "spool.jsonl"))
    os.symlink(victim, os.path.join(M.store_dir(pks), "spool.jsonl"))
    rc, o, er, sec, timed = hook_bounded(pks, "UserPromptSubmit")
    check("L-Y2d the spool is a link: the prompt is not appended outside (codex C1)", rc == 0 and open(victim).read() == "KEEP\n", open(victim).read())
    stub = os.path.join(TMP, "slow-cys")
    count = os.path.join(TMP, "slow-cys.count")
    wr(stub, "#!/bin/sh\necho x >> %s\nsleep 2.25\nprintf '{\"surfaces\": []}'\n" % count)
    os.chmod(stub, 0o755)
    pkt = new_pack(TMP, "pack-y2-slowstatus")
    M.capture(pkt, payload("느린 상태 지시.", "s-y2"), env_for("605", "master"), now=T0)
    rc, o, er, sec, timed = hook_bounded(pkt, "SessionStart", {"CYS_BIN": stub, "CYS_SOCKET": os.path.join(TMP, "absent.sock")})
    calls = len(open(count).read().splitlines()) if os.path.isfile(count) else 0
    check("L-Y2e a slow `cys status`: asked ONCE per hook and the start stays inside its deadline", calls == 1 and not timed
          and sec < DEADLINE + 1.5 and "느린 상태 지시" in o, (calls, round(sec, 2), o[:200]))

# Y3 OVERSIZED LINES - a line longer than the read cap is skipped AS A LINE; later orders are still captured; never stuck
PY3a = new_pack(TMP, "pack-dept-dept-y3a")
M.capture(PY3a, payload("앞선 지시.", "s-y3"), env_for("605", "master"), now=T0)
M.ingest(PY3a, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
tr3 = os.path.join(TMP, "y3-big.jsonl")
jl(tr3, [{"type": "user", "message": {"content": [{"type": "tool_result", "content": "x" * (M.SWEEP_READ_CAP + 4096)}]},
          "timestamp": iso(T0 + 10), "sessionId": "s-y3t"},
         typed_row("큰 도구 출력 뒤에 친 오너 지시.", T0 + 11, "s-y3t")], mode="w")
seat3 = [{"role": "master", "surface": "605", "agent": "claude", "session_file": tr3}]
for _ in range(2):
    M.ingest(PY3a, budget=10.0, now=T0 + 20, ledger_paths=[], seats=seat3)
cur3 = json.load(open(os.path.join(M.store_dir(PY3a), "cursor.json")))
check("L-Y3a an oversized transcript row is skipped as a line and the order behind it is captured",
      any(o["text"] == "큰 도구 출력 뒤에 친 오너 지시." for o in M.orders(PY3a).values())
      and cur3["files"].get(tr3) == os.path.getsize(tr3), (cur3.get("files"), [o["text"][:20] for o in M.orders(PY3a).values()]))
log3 = readjl(os.path.join(M.store_dir(PY3a), "log.jsonl"))
check("L-Y3a ... with ONE 'skipped oversized row' record", sum(1 for r in log3 if r.get("cls") == "SKIP") == 1, [r.get("cls") for r in log3])
PY3b = new_pack(TMP, "pack-dept-dept-y3b")
M.capture(PY3b, payload("y" * (M.SPOOL_BATCH_BYTES + 512), "s-y3b"), env_for("605", "master"), now=T0)
M.capture(PY3b, payload("거대한 스풀 줄 뒤의 작은 지시.", "s-y3b"), env_for("605", "master"), now=T0 + 1)
for _ in range(2):
    M.ingest(PY3b, budget=10.0, now=T0 + 5, ledger_paths=[], seats=[])
texts3 = [o["text"] for o in M.orders(PY3b).values()]
log3b = readjl(os.path.join(M.store_dir(PY3b), "log.jsonl"))
check("L-Y3b an oversized spool line is skipped as a line; the small order behind it is captured; one SKIP record",
      "거대한 스풀 줄 뒤의 작은 지시." in texts3 and sum(1 for r in log3b if r.get("cls") == "SKIP") == 1,
      ([x[:20] for x in texts3], [r.get("cls") for r in log3b]))
PY3c = new_pack(TMP, "pack-dept-dept-y3c")
M.capture(PY3c, payload("초기 지시.", "s-y3c"), env_for("605", "master"), now=T0)
M.ingest(PY3c, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
tr3c = os.path.join(TMP, "y3-many.jsonl")
rows3c = [{"type": "assistant", "message": {"content": "z" * (1024 * 1024)}, "timestamp": iso(T0 + 10 + i)} for i in range(6)]
jl(tr3c, rows3c + [typed_row("6 MiB 뒤의 지시.", T0 + 30, "s-y3c")], mode="w")
M.ingest(PY3c, budget=10.0, now=T0 + 40, ledger_paths=[], seats=[{"role": "master", "surface": "605", "agent": "claude",
                                                                   "session_file": tr3c}])
check("L-Y3c more than 4 MiB of rows before an order are caught up in ONE ingest (the sweep loops to the end)",
      any(o["text"] == "6 MiB 뒤의 지시." for o in M.orders(PY3c).values()), [o["text"][:20] for o in M.orders(PY3c).values()])

# Y4 DECODER - a JSON-valid row of an unexpected shape is skipped with a record and never blocks the other rows
PY4 = new_pack(TMP, "pack-dept-dept-y4")
M.capture(PY4, payload("이미 스풀에 든 정상 지시.", "s-y4"), env_for("605", "master"), now=T0)
tr4 = os.path.join(TMP, "y4.jsonl")
jl(tr4, [{"type": "user", "message": "schema damaged", "timestamp": iso(T0 + 1), "sessionId": "s-y4t"},
         {"type": "user", "message": {"content": [{"type": "text", "text": "이 화면의 문제를 고쳐라."},
                                                  {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "ZmFrZQ=="}}]},
          "timestamp": iso(T0 + 2), "sessionId": "s-y4t"},
         {"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t", "content": "tool says hi"}]},
          "timestamp": iso(T0 + 3), "sessionId": "s-y4t"},
         {"type": "user", "message": {"content": 42}, "timestamp": iso(T0 + 4), "sessionId": "s-y4t"},
         {"type": "user", "message": {"content": "시간 없는 줄."}, "timestamp": "not a time", "sessionId": "s-y4t"},
         ["a", "list", "row"],
         typed_row("뒤따르는 정상 지시.", T0 + 6, "s-y4t")], mode="w")
seat4 = [{"role": "master", "surface": "605", "agent": "claude", "session_file": tr4}]
r4 = M.ingest(PY4, budget=10.0, now=T0 + 10, ledger_paths=[], seats=seat4)
t4 = sorted(o["text"] for o in M.orders(PY4).values())
check("L-Y4a codex case: a corrupt envelope beside valid records - ingest ok, the spooled order and the later order captured",
      r4.get("state") == "ok" and "이미 스풀에 든 정상 지시." in t4 and "뒤따르는 정상 지시." in t4, (r4.get("state"), r4.get("detail"), t4))
check("L-Y4b owner text + image blocks are the owner's (text kept, image marked); tool_result blocks are not",
      any(x.startswith("이 화면의 문제를 고쳐라.") and "[Image" in x for x in t4) and not any("tool says hi" in x for x in t4), t4)
log4 = readjl(os.path.join(M.store_dir(PY4), "log.jsonl"))
bad4 = [r for r in log4 if r.get("cls") == "BAD"]
check("L-Y4c every unexpected row leaves ONE 'BAD' record with its reason (string message, numeric content, no time, a list row)",
      len(bad4) == 4 and all(r.get("evidence") for r in bad4), [(r.get("cls"), r.get("evidence")) for r in log4])
PY4b = new_pack(TMP, "pack-dept-dept-y4b")
os.makedirs(M.store_dir(PY4b), exist_ok=True)
with open(os.path.join(M.store_dir(PY4b), "spool.jsonl"), "w", encoding="utf-8") as f:
    f.write(json.dumps({"v": 1, "ts": T0, "door": "hook", "prompt": 12345}) + "\n")
    f.write(json.dumps([1, 2, 3]) + "\n")
    f.write(json.dumps({"v": 1, "ts": "x", "door": "hook", "prompt": "시간이 문자열."}) + "\n")
    f.write(json.dumps({"v": 1, "ts": T0 + 1, "door": "hook", "surface": "605", "role": "master", "session_id": "s",
                        "prompt": "모양이 맞는 지시."}, ensure_ascii=False) + "\n")
r4b = M.ingest(PY4b, budget=5.0, now=T0 + 5, ledger_paths=[], seats=[])
log4b = readjl(os.path.join(M.store_dir(PY4b), "log.jsonl"))
check("L-Y4d wrong-shaped spool rows are skipped with records; the good row is an order", r4b.get("state") == "ok"
      and [o["text"] for o in M.orders(PY4b).values()] == ["모양이 맞는 지시."] and sum(1 for r in log4b if r.get("cls") == "BAD") == 3,
      (r4b.get("state"), [(r.get("cls"), r.get("evidence")) for r in log4b]))

# Y5 DEDUP - only the SAME source event seen through both doors; a re-issue after a close is a NEW order (choice, stated)
PY5 = new_pack(TMP, "pack-dept-dept-y5a")
M.capture(PY5, payload("Please repeat the verification.", "s-y5"), env_for("605", "master"), now=T0)
M.ingest(PY5, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
o5 = first(M.orders(PY5), "O-none")
M.close(PY5, o5, "master", "answered", evidence="answered in the private test fixture, section 1", now=T0 + 2)
M.capture(PY5, payload("Please repeat the verification.", "s-y5"), env_for("605", "master"), now=T0 + 30)
M.ingest(PY5, budget=5.0, now=T0 + 31, ledger_paths=[], seats=[])
check("L-Y5a codex case: the same order re-issued 30 s after its close is a NEW open order",
      sorted(o["state"] for o in M.orders(PY5).values()) == ["closed", "open"], [o["state"] for o in M.orders(PY5).values()])
PY5b = new_pack(TMP, "pack-dept-dept-y5b")
code_a = "Use this code:\nif ready:\n    run()\nfinish()"
code_b = "Use this code:\nif ready:\n    run()\n    finish()"
M.capture(PY5b, payload(code_a, "s-y5b"), env_for("605", "master"), now=T0)
M.capture(PY5b, payload(code_b, "s-y5b"), env_for("605", "master"), now=T0 + 60)
M.ingest(PY5b, budget=5.0, now=T0 + 61, ledger_paths=[], seats=[])
check("L-Y5b two pastes that differ only in indentation are TWO orders (no whitespace collapsing for identity)",
      sorted(o["text"] for o in M.orders(PY5b).values()) == sorted([code_a, code_b]), [o["text"] for o in M.orders(PY5b).values()])
PY5c = new_pack(TMP, "pack-dept-dept-y5c")
M.capture(PY5c, payload("같은 지시를 두 번 보낸다.", "s-y5c"), env_for("605", "master"), now=T0)
M.capture(PY5c, payload("같은 지시를 두 번 보낸다.", "s-y5c"), env_for("605", "master"), now=T0 + 120)
M.ingest(PY5c, budget=5.0, now=T0 + 121, ledger_paths=[], seats=[])
o5c = list(M.orders(PY5c).values())
check("L-Y5c the same text sent twice through the SAME door while open = one order received 2x (no receipt lost)",
      len(o5c) == 1 and o5c[0]["received"] == 2, [(o["received"]) for o in o5c])
PY5d = new_pack(TMP, "pack-dept-dept-y5d")
tr5 = os.path.join(TMP, "y5d.jsonl")
_y5d = []
for _k, (_th, _tr) in enumerate(((T0 + 10, T0 + 10.3), (T0 + 40, T0 + 40.2))):   # TARGETED T4: each pair shares its prompt id
    _p = payload("두 문으로 두 번 들어온 지시.", "s-y5d")
    _p["prompt_id"] = "pid-y5d-%d" % _k
    M.capture(PY5d, _p, env_for("605", ""), now=_th)
    _r = typed_row("두 문으로 두 번 들어온 지시.", _tr, "s-y5d")
    _r["promptId"] = "pid-y5d-%d" % _k
    _y5d.append(_r)
jl(tr5, _y5d, mode="w")
os.makedirs(M.store_dir(PY5d), exist_ok=True)
M.ingest(PY5d, budget=5.0, now=T0 + 50, ledger_paths=[], seats=[{"role": "master", "surface": "605", "agent": "claude",
                                                                  "session_file": tr5}])
o5d = list(M.orders(PY5d).values())
log5d = readjl(os.path.join(M.store_dir(PY5d), "log.jsonl"))
check("L-Y5d two submissions, each seen by both doors: one order received 2x, and exactly 2 DUP records (one per pair)",
      len(o5d) == 1 and o5d[0]["received"] == 2 and sum(1 for r in log5d if r.get("cls") == "DUP") == 2,
      ([o["received"] for o in o5d], [r.get("cls") for r in log5d]))

# Y6 IDS - an order id is unique per (seat, source event); a collision is verified, never silently reused
PY6 = new_pack(TMP, "pack-dept-dept-y6a")
M.capture(PY6, payload("Please run the scoped review.", "a"), env_for("1", "worker-1"), now=float(int(T0)) + 0.1)
M.capture(PY6, payload("Please run the scoped review.", "b"), env_for("2", "worker-2"), now=float(int(T0)) + 0.2)
r6 = M.ingest(PY6, budget=5.0, now=T0 + 5, ledger_paths=[], seats=[])
roles6 = sorted(o["role"] for o in M.orders(PY6).values())
check("L-Y6a codex case: the same text at two seats in the same second = TWO orders, each in its seat's view",
      roles6 == ["worker-1", "worker-2"] and M.since_rows(PY6, "worker-2", 0) and M.since_rows(PY6, "worker-1", 0), (roles6, r6.get("orders")))
PY6b = new_pack(TMP, "pack-dept-dept-y6b")
M.capture(PY6b, payload("한 초 안에 닫고 다시.", "s"), env_for("605", "master"), now=float(int(T0)) + 0.1)
M.ingest(PY6b, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
M.close(PY6b, first(M.orders(PY6b)), "master", "answered", evidence="answered inside the same second, fixture text", now=T0 + 1)
M.capture(PY6b, payload("한 초 안에 닫고 다시.", "s"), env_for("605", "master"), now=float(int(T0)) + 0.6)
M.ingest(PY6b, budget=5.0, now=T0 + 2, ledger_paths=[], seats=[])
check("L-Y6b a close and a re-issue inside one second: two ids, both orders kept", len(M.orders(PY6b)) == 2,
      list(M.orders(PY6b)))
PY6c = new_pack(TMP, "pack-dept-dept-y6c")
M.capture(PY6c, payload("충돌 검증 지시.", "s"), env_for("605", "master"), now=T0)
real_oid = M._oid
M._oid = lambda *a, **k: "O-20991231T000000Z-collision"
os.makedirs(os.path.join(M.store_dir(PY6c), "orders"), exist_ok=True)
wr(os.path.join(M.store_dir(PY6c), "orders", "O-20991231T000000Z-collision.json"),
   json.dumps({"v": 1, "oid": "O-20991231T000000Z-collision", "rid": "someone-else", "text": "다른 주문", "role": "worker-9",
               "surface": "9", "at": T0 - 5, "at_iso": iso(T0 - 5), "cls": "O"}, ensure_ascii=False))
M._append_event(M.store_dir(PY6c), {"kind": "order", "oid": "O-20991231T000000Z-collision", "rid": "someone-else", "ts": T0 - 5, "cls": "O"})
M.ingest(PY6c, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
M._oid = real_oid
o6c = {o["oid"]: o["text"] for o in M.orders(PY6c).values()}
check("L-Y6c a planted id collision (an existing order WITH its event): the new order gets its own id, the old one is untouched",
      o6c.get("O-20991231T000000Z-collision") == "다른 주문" and any(k != "O-20991231T000000Z-collision" and v == "충돌 검증 지시."
                                                                  for k, v in o6c.items()) and len(o6c) == 2, o6c)
PY6d = new_pack(TMP, "pack-dept-dept-y6d")
M.capture(PY6d, payload("승계 뒤에 친 지시.", "s"), env_for("605", "worker-1"), now=T0)
M.ingest(PY6d, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[{"role": "master", "surface": "605", "agent": "codex",
                                                                 "session_file": ""}])
check("L-Y6d gemini case: the daemon's live role wins over a stale env CYS_ROLE", [o["role"] for o in M.orders(PY6d).values()] == ["master"],
      [o["role"] for o in M.orders(PY6d).values()])

# Y7 WRITE ORDER - an order is visible only with its event; a half-written order is completed on the next ingest
PY7 = new_pack(TMP, "pack-dept-dept-y7")
M.capture(PY7, payload("이벤트 쓰기가 한 번 실패하는 지시.", "s"), env_for("605", "master"), now=T0)
_real_ae = M._append_event
_state7 = {"n": 0}


def _fail_once(sd, ev):
    if ev.get("kind") == "order" and _state7["n"] == 0:
        _state7["n"] += 1
        raise OSError("injected transient event append failure")
    return _real_ae(sd, ev)


M._append_event = _fail_once
r7a = M.ingest(PY7, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
M._append_event = _real_ae
seen_before = len(M.orders(PY7))
r7b = M.ingest(PY7, budget=5.0, now=T0 + 2, ledger_paths=[], seats=[])
ev7 = [e for e in readjl(os.path.join(M.store_dir(PY7), "events.jsonl")) if e.get("kind") == "order"]
check("L-Y7a codex case: after one failed event append the order is invisible, and the next ingest COMPLETES it",
      seen_before == 0 and len(M.orders(PY7)) == 1 and len(ev7) == 1 and M.verify_chain(PY7)[0], (seen_before, len(M.orders(PY7)), len(ev7)))
PY7b = new_pack(TMP, "pack-dept-dept-y7b")
os.makedirs(os.path.join(M.store_dir(PY7b), "orders"), exist_ok=True)
wr(os.path.join(M.store_dir(PY7b), "orders", "O-20261124T050000Z-half.json"),
   json.dumps({"v": 1, "oid": "O-20261124T050000Z-half", "cls": "O", "text": "반쯤 쓰인 주문.", "rid": "r-half", "role": "master",
               "surface": "605", "at": T0, "at_iso": iso(T0), "door": "hook"}, ensure_ascii=False))
invisible = len(M.orders(PY7b)) == 0
M.ingest(PY7b, budget=5.0, now=T0 + 3, ledger_paths=[], seats=[])
check("L-Y7b an order file without its event is not visible until an ingest reconciles it (event marked reconciled)",
      invisible and len(M.orders(PY7b)) == 1 and any(e.get("reconciled") for e in readjl(os.path.join(M.store_dir(PY7b), "events.jsonl"))))
M.ingest(PY7b, budget=5.0, now=T0 + 4, ledger_paths=[], seats=[])
M.ingest(PY7b, budget=5.0, now=T0 + 5, ledger_paths=[], seats=[])
check("L-Y7c reconciling is idempotent - one order event per order", sum(1 for e in readjl(os.path.join(M.store_dir(PY7b), "events.jsonl"))
                                                                         if e.get("kind") == "order") == 1)

# Y8 ATTRIBUTION - the daemon's normalisation, the lane's ledger path, every machine label of the lane, owner text kept
mission = None
try:
    import importlib.util as _ilu
    _sp = _ilu.spec_from_file_location("jm_for_test", os.path.join(BIN, "javis_mission.py"))
    mission = _ilu.module_from_spec(_sp)
    _sp.loader.exec_module(mission)
except Exception as _e:
    print("javis_mission not loadable: %r" % _e)
ld8 = os.path.join(TMP, "y8-ledger.jsonl")
plain = "Please continue the census"
jl(ld8, [{"ts_epoch": T0, "surface": "1", "sha256": mission.delivery_digest(plain) if mission else "x", "preview": plain},
         {"ts_epoch": T0 - 700, "surface": "1", "sha256": mission.delivery_digest("[cys-supervisor] surface:605 idle for 15m\nnext step") if mission else "x",
          "preview": "[cys-supervisor] surface:605 idle for 15m next step"},
         {"ts_epoch": T0, "surface": "1", "sha256": mission.delivery_digest("restart the lane check now  please") if mission else "x",
          "preview": "restart the lane check now please"}], mode="w")
idx8 = M.LedgerIndex([ld8], T0, T0)
check("L-Y8a codex case: the daemon hashes NORMALISED text - a multi-space / newline variant of a delivered text is D",
      C(plain, idx8, T0, "1")[0] == "D" and C("Please  continue\nthe census", idx8, T0, "1")[0] == "D", C("Please  continue\nthe census", idx8, T0, "1"))
check("L-Y8b gemini 3b: an unlabelled multi-line / double-space delivery and an 11-min-old queued [cys-supervisor] delivery are D by sha",
      C("restart the lane\ncheck now  please", idx8, T0, "1")[0] == "D"
      and C("[cys-supervisor] surface:605 idle for 15m\nnext step", idx8, T0, "1")[0] == "D")
st8 = os.path.join(TMP, "y8-state")
os.makedirs(st8)
canon = os.path.join(st8, "delivery-private_test_cys-dept-test_cys.sock.jsonl")
wr(canon, "")
_old_env = {k: os.environ.get(k) for k in ("CYS_STATE_DIR", "CYS_SOCKET")}
os.environ["CYS_STATE_DIR"] = st8
os.environ["CYS_SOCKET"] = "/private/test/cys-dept-test/cys.sock"
paths8 = M.default_ledger_paths(new_pack(TMP, "pack-dept-test"))
for k, v in _old_env.items():
    if v is None:
        os.environ.pop(k, None)
    else:
        os.environ[k] = v
check("L-Y8c codex case: the ledger is found under CYS_STATE_DIR with the lane key of javis_lane (one owner of the name)",
      canon in paths8, paths8)
TODAY_LABELS = ["[1/2]", "[CEO -> dept-9 CSO]", "[CEO -> dept-9 head]", "[CSO]", "[S1-DELTA P1b done]", "[alert]", "[cys-supervisor]",
                "[dept-9 head -> CSO]", "[dept-9 head]", "[gc]", "[head -> ALL WORKERS]", "[head -> reviewer-codex]", "[head -> worker-3]",
                "[head -> worker]", "[head 101 -> reviewer-codex]", "[head 101 -> reviewer-gemini]", "[head 101 -> worker-3]",
                "[head 101 -> worker]", "[head 101 -> you]", "[head surface:105 -> reviewer-gemini]", "[heartbeat]", "[impl-ticket]",
                "[queue.expired]", "[reviewer-codex]", "[schedule cso-alert-inbox-check-60m]", "[snapshot]", "[wakeup W-0000000001]",
                "[wakeup digest 2건]", "[worker -> head 101]", "[worker-3 -> head]", "[worker-5 -> head 101]", "[worker-5]", "[리뷰]",
                "[큐 다이제스트 2건 · 발신 daemon]", "[큐 다이제스트 2건 · 발신 surface:105]",
                # gemini r1's list of the lane's machine labels (boot_supervisor / overseer / cycle / drain)
                "[supervisor]", "[cys-overseer]", "[CYCLE-PRE]", "[CYCLE-AUTOPILOT]", "[DRAIN]", "[DRAIN-VERIFY]"]
bad8 = [(lbl, C(lbl + " body text")[0]) for lbl in TODAY_LABELS if C(lbl + " body text")[0] == "O"]
check("L-Y8d every listed machine / seat label shape + 6 more classifies by label alone, not O", not bad8, bad8)
OWNER8 = ["<pasted_content>\n[worker-4 -> head] S1 done: report at p.md\n</pasted_content>\n위 보고를 보고 다음 단계를 진행하라.",
          "<pasted_content>\n[CYCLE] 컨텍스트 순환 절차 개시.\n</pasted_content>\n이 순환 절차를 문서로 정리하라.",
          "[목표: A -> B 전환] 이 구조로 리팩토링하라.", "[일간 다이제스트 화면] 요약 탭을 추가하라.", "[리뷰 기준] 모든 함수에 타입 검사를 넣어라."]
for txt in OWNER8:
    check("L-Y8e gemini 3c: an owner order stays O - %s" % txt.replace("\n", " ")[:40], C(txt)[0] == "O", C(txt))

# Y8b (pack suite test_pyseal_census, SEAL-1 layer 4): the sibling loader must not write bytecode beside the pack's modules
# whatever the caller's flags - run the module WITHOUT -B on a copy of the three modules and load javis_lane through the ledger path
PKB = new_pack(TMP, "pack-dept-dept-y8b")
BINB = os.path.join(TMP, "y8b-bin")
os.makedirs(BINB)
for _n in ("javis_open_orders.py", "javis_mission.py", "javis_lane.py"):
    shutil.copy2(os.path.join(BIN, _n), os.path.join(BINB, _n))
M.capture(PKB, payload("봉인 점검 지시.", "s-y8b"), env_for("605", "master"), now=T0)
_pb = subprocess.run([sys.executable, "-I", os.path.join(BINB, "javis_open_orders.py"), "--pack", PKB, "ingest"], capture_output=True,
                     env=dict(sub_env(HOME), CYS_SOCKET=os.path.join(TMP, "y8b.sock"), CYS_STATE_DIR=os.path.join(TMP, "y8b-state"),
                              CYS_BIN="/usr/bin/false"),   # never the real cys: a missing socket must not start a daemon
                     timeout=60)
check("L-Y8f run without -B, a sibling loaded: no __pycache__ beside the pack's modules (SEAL-1 layer 4)", _pb.returncode == 0
      and not os.path.exists(os.path.join(BINB, "__pycache__")),
      (_pb.returncode, sorted(os.listdir(BINB)), _pb.stderr.decode("utf-8", "replace")[-200:]))

# Y9 (codex C3) - mutant M32 was "killed" by a FileNotFoundError, not by an assertion: a row that tells the coverage check apart
PY9 = new_pack(TMP, "pack-dept-dept-y9")
M.capture(PY9, payload("첫째로 테스트를 써라. 둘째로 고쳐라.\n셋째, 보고하라.", "s-y9"), env_for("605", "master"), now=T0)
M.ingest(PY9, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
o9 = first(M.orders(PY9), "O-none")
os.makedirs(os.path.join(M.store_dir(PY9), "checklists"), exist_ok=True)
wr(M.checklist_path(PY9, o9), "- [x] §1 테스트를 썼다 -> S1-X\n")
ev9 = "evidence pointer: round/_evidence/Y9/REPORT.md section 1, rc 0"
r9a = M.close(PY9, o9, "master", "done", evidence=ev9, artifact=MODULE)
check("L-Y9a done is refused when a ticked checklist leaves sections uncovered (every OTHER done condition met)",
      refused(r9a, "not covered"), r9a)
os.remove(M.checklist_path(PY9, o9))
os.mkfifo(M.checklist_path(PY9, o9))
t9 = time.monotonic()
r9 = M.close(PY9, o9, "master", "done", evidence=ev9, artifact=MODULE)
check("L-Y9b a FIFO checklist at close: refused at once, never a hang", not r9[0] and time.monotonic() - t9 < 3, (r9, time.monotonic() - t9))

# ---------------------------------------------------------------------------------------------------------- TARGETED FIX (codex-2 r2 + gemini r2)
# T1 SECRETS (codex R2-M1 + gemini r2 b): ONE display boundary - the WHOLE owner text is masked (multiline, in context) before
# any splitting or formatting. Every shape below goes through EVERY printed / seat-visible view; the ledger stays verbatim.
JWT = _fake("ey", "JhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9", ".", "ey", "JzdWIiOiJvd25lci10ZXN0Ii-_wibmFtZSI6Im5vYm9keSJ9", ".",
            "Sfl_KxwRJSMeKKF2QT4fwpMeJf36POk6yJV-adQssw5c")
URLPW = _fake("Super", "SecretPass", "123!")
URLC = _fake("https://", "admin:", URLPW, "@db.example.com/prod")
PEM_B1 = _fake("MIIEpAIBAAKCAQEA0Z3", "VS5JJcds3xfn")
PEM_NODIGIT = ("AbCdEfGhIjKlMnOpQrStUvWxYz" * 3)[:64]          # a 64-character body line without a digit (gemini r2)
PEM_TAIL = _fake("c2hvcnRwZW10", "YWlsZGF0YTk5==")
PEM2 = _fake("-----BEGIN RSA PRIV", "ATE KEY-----\n", PEM_B1, "\n", PEM_NODIGIT, "\n", PEM_TAIL, "\n-----END RSA PRIV", "ATE KEY-----")
JSEC = _fake("my_short", "_secret_99")
PWSEC = _fake("hunter", "2_pw_value")
BEAR1 = _fake("my-secret", "-bearer-tok-999")
BEAR2 = _fake("abc123", "DEF456ghiJKL")
SK, RK, SL = STRIPE["sk-live"], STRIPE["rk-live"], KEYS["slack"]
B64URL = _fake("A1b2C3d4E5f6G7h8I9j0", "-kLmNoPqRsTuVwXyZ_q1")       # a random-looking base64url key (not a JWT)
JWT_NONE = _fake("ey", "JhbGciOiJub25lIn0", ".", "ey", "JzdWIiOiJ4eXoifQ", ".")    # alg none: every part < 32 chars
BEAR3 = _fake("Xk9", "pQ2mLz7Wv")                                     # Bearer with no header name in front
BASIC = _fake("dXNlcjpw", "YXNzMTIz")                                 # Authorization: Basic <short base64>
PGP_BODY = _fake("lQOYBGN", "pZ2QBCAC7xs5d")
PGP = _fake("-----BEGIN PGP PRIV", "ATE KEY BLOCK-----\n", PGP_BODY, "\n-----END PGP PRIV", "ATE KEY BLOCK-----")
URLTOK = _fake("q8Zt3Lw0", "Rm5Yx2Vb")                                # a token used as the URL user alone
T1_CORES = {"jwt": JWT, "jwt-payload": JWT.split(".")[1], "jwt-sig": JWT.split(".")[2], "url-password": URLPW,
            "pem-begin": "BEGIN RSA PRIV", "pem-body": PEM_B1, "pem-nodigit": PEM_NODIGIT, "pem-tail": PEM_TAIL,
            "json-api_key": JSEC, "json-password": PWSEC, "bearer": BEAR1, "bearer-auth": BEAR2, "stripe-sk": SK, "stripe-rk": RK,
            "slack": SL, "base64url": B64URL, "jwt-none": JWT_NONE, "bearer-bare": BEAR3, "basic": BASIC, "pgp": PGP_BODY,
            "url-token-user": URLTOK}
T1_ORDERS = [
    "DB 접속 " + URLC + " 로 마이그레이션하라.",
    "토큰 " + JWT + " 을 폐기하라.",
    '설정 {"api_key": "' + JSEC + '"} 을 반영하라.',
    "헤더 Authorization: Bearer " + BEAR1 + " 로 호출하라.",
    "Auth: Bearer " + BEAR2 + " 로 다시 호출하라.",
    "키 " + SK + " 와 " + RK + " 를 회전하라.",
    "슬랙 " + SL + " 토큰을 교체하라.",
    "새 서명 키 " + B64URL + " 를 등록하라.",
    "서명 없는 토큰 " + JWT_NONE + " 도 막아라.",
    "프록시에 X-Api: Bearer " + BEAR3 + " 를 넣어라.",
    "Authorization: Basic " + BASIC + " 로 접속 시험하라.",
    "이 PGP 키를 옮겨라.\n" + PGP + "\n끝.",
    "저장소 https://" + URLTOK + "@git.example.com/r.git 를 받아라.",
    '{"password": "' + PWSEC + '"} 로 로그인 시험하라.',
    PEM2 + "\n이 키를 서버에 넣어라.",
    "아래 설정을 적용하라.\n```json\n{\n  \"api_key\": \"" + JSEC + "\",\n  \"password\": \"" + PWSEC + "\"\n}\n```\n끝.",
    "이 키로 배포하라.\n" + PEM2 + "\n완료 후 보고하라.",
    "다음 명령을 실행하라.\n```\ncurl -H 'Authorization: Bearer " + BEAR1 + "' " + URLC + "\n```\n그리고 " + JWT + " 확인.",
]
PT1 = new_pack(TMP, "pack-dept-dept-41")
for i, txt in enumerate(T1_ORDERS):
    M.capture(PT1, payload(txt, "s-t1"), env_for("605", "master"), now=T0 + i)
M.ingest(PT1, budget=5.0, now=T0 + 30, ledger_paths=[], seats=[])
odT1 = M.orders(PT1)
rawT1 = "".join(open(os.path.join(M.store_dir(PT1), "orders", n), encoding="utf-8").read()
                for n in os.listdir(os.path.join(M.store_dir(PT1), "orders")))
check("L-T1a control: %d orders captured and the ledger holds every planted shape VERBATIM" % len(T1_ORDERS),
      len(odT1) == len(T1_ORDERS) and all(v in rawT1 or json.dumps(v)[1:-1] in rawT1 for v in T1_CORES.values()),
      (len(odT1), [k for k, v in T1_CORES.items() if json.dumps(v)[1:-1] not in rawT1 and v not in rawT1]))
penvT1 = dict(sub_env(HOME), CYS_PACK_DIR=PT1, CYS_SURFACE_ID="605", CYS_ROLE="master")
viewsT1 = {"start_text": M.start_text(PT1, "master", now=T0 + 60),
           "since_rows": json.dumps(M.since_rows(PT1, "master", 0), ensure_ascii=False),
           "cli start": run(["start", "--role", "master"], penvT1)[1],
           "cli open": run(["open"], penvT1)[1],
           "cli open --all": run(["open", "--all"], penvT1)[1],
           "cli open --json": run(["open", "--json"], penvT1)[1],
           "cli since": run(["since", "--role", "master", "--since", iso(T0 - 60)], penvT1)[1],
           "cli check": run(["check"], penvT1)[1],
           "cli ingest": run(["ingest"], penvT1)[1]}
for oid in sorted(odT1):
    viewsT1["cli show " + oid] = run(["show", oid], penvT1)[1]
viewsT1["log.jsonl"] = open(os.path.join(M.store_dir(PT1), "log.jsonl"), encoding="utf-8").read()
if os.path.isfile(HOOK):
    pl = {"session_id": "s-hook-t1", "transcript_path": "/x/s.jsonl", "cwd": "/x", "hook_event_name": "SessionStart", "source": "startup"}
    viewsT1["real hook SessionStart"] = subprocess.run(["sh", HOOK], input=json.dumps(pl).encode("utf-8"), capture_output=True,
                                                       env=penvT1, timeout=60).stdout.decode("utf-8", "replace")


def _leaks(text):
    return [k for k, v in T1_CORES.items() if v in text or json.dumps(v)[1:-1] in text]


for name, out in viewsT1.items():
    check("L-T1b %s: no planted secret shape in it" % name, not _leaks(out), (_leaks(out), out[:200]))
check("L-T1c every view printed something (the views were really exercised)",
      all(viewsT1[k] for k in viewsT1 if k not in ("cli check", "cli ingest")), [k for k, v in viewsT1.items() if not v])
shT1 = {oid: viewsT1["cli show " + oid] for oid in odT1}
for oid, o in sorted(odT1.items()):
    nsec = M.section_count(o["text"])
    nshown = sum(1 for ln in shT1[oid].split("\n")[1:] if ln.startswith("§"))
    check("L-T1d show %s keeps the section numbers of the verbatim text (%d)" % (oid, nsec), nshown == nsec, (nshown, nsec, shT1[oid][:300]))
bl = [oid for oid, o in odT1.items() if o["text"].startswith("아래 설정을 적용하라")]
check("L-T1e meaning kept around a mask: instruction words, host and the closing line stay readable",
      "db.example.com" in viewsT1["start_text"] and "마이그레이션" in viewsT1["start_text"] and bl
      and "아래 설정을 적용하라" in shT1[bl[0]] and "끝." in shT1[bl[0]] and "«secret:" in shT1[bl[0]], viewsT1["start_text"][:400])
for plain in ("TICKET-S1-OPENITEMS-TARGETED-20261124 first", "s1-openitems_check-r2_new-cases_v2 dir", "3f2a1c4e-8b7d-4e2f-9a1b-0c3d5e7f9a2b",
              "https://www.cysinsight.com/downloads/ page", "mail user@example.com today", "use a Bearer token here",
              "Bearer authentication is described", "RULING-S1-OPENITEMS-01.md sha16 9441ba0836c9d64f"):
    check("L-T1f ordinary text is not masked: %s" % plain[:34], mask(plain) == plain if mask else False, mask(plain) if mask else None)
for tok in (JWT, URLC, PEM2, '"api_key": "' + JSEC + '"', "Authorization: Bearer " + BEAR1):
    got = mask("x " + tok + " y") if mask else ""
    check("L-T1g a mark is never masked again: %s" % tok[:16], mask(got) == got if mask else False, (got, mask(got) if mask else None))

# T2 BAD BEFORE TS (codex R2-M2): malformed records are split off before any timestamp / LedgerIndex use - with a delivery
# ledger PRESENT (the ordinary deployment) a corrupt transcript row never blocks a valid spool or session order; BAD once.
PT2 = new_pack(TMP, "pack-dept-dept-42")
M.capture(PT2, payload("유효한 지시는 살아남아야 한다.", "s-t2"), env_for("605", "master"), now=T0)
tr2 = os.path.join(TMP, "t2.jsonl")
jl(tr2, [{"type": "user", "message": "bad envelope", "timestamp": iso(T0 + 1), "sessionId": "s-t2"},
         typed_row("세션 문으로만 들어온 유효한 지시.", T0 + 2, "s-t2")], mode="w")
led2 = os.path.join(TMP, "t2-delivery.jsonl")
wr(led2, "")
seat2 = [{"role": "master", "surface": "605", "agent": "claude", "session_file": tr2, "session_id": "s-t2"}]
r2a = M.ingest(PT2, budget=5.0, now=T0 + 10, ledger_paths=[led2], seats=seat2)
r2b = M.ingest(PT2, budget=5.0, now=T0 + 20, ledger_paths=[led2], seats=seat2)
log2 = readjl(os.path.join(M.store_dir(PT2), "log.jsonl"))
txt2 = sorted(o["text"] for o in M.orders(PT2).values())
check("L-T2a codex case: a corrupt transcript row + a present delivery ledger - the ingest is ok and BOTH valid orders exist",
      r2a.get("state") == "ok" and r2b.get("state") == "ok" and txt2 == sorted(["유효한 지시는 살아남아야 한다.", "세션 문으로만 들어온 유효한 지시."]),
      (r2a.get("state"), r2a.get("detail"), r2b.get("state"), txt2))
check("L-T2b the corrupt row is recorded BAD exactly once over two ingests", sum(1 for r in log2 if r.get("cls") == "BAD") == 1,
      [(r.get("cls"), r.get("evidence")) for r in log2])

# T3 STORAGE FAILURE IS NOT BAD (codex R2-M3): a write failure leaves the record RETRYABLE (a recovery intent persisted
# before the cursor moves); only malformed data is BAD. A record that keeps failing never starves the records after it.
_real_wa3 = M._write_atomic
_hits3 = []


def _fail_order_write(match):
    def f(path, data):
        if os.sep + "orders" + os.sep in path and path.endswith(".json") and match.encode("utf-8") in data:
            _hits3.append(path)
            raise OSError(28, "synthetic ENOSPC on the order write")
        return _real_wa3(path, data)
    return f


PT3 = new_pack(TMP, "pack-dept-dept-43")
M.capture(PT3, payload("이 지시는 파일 쓰기 실패를 견뎌야 한다.", "s-t3"), env_for("605", "master"), now=T0)
M._write_atomic = _fail_order_write("파일 쓰기 실패")
try:
    r3a = M.ingest(PT3, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
finally:
    M._write_atomic = _real_wa3
n3a = len(M.orders(PT3))
r3b = M.ingest(PT3, budget=5.0, now=T0 + 2, ledger_paths=[], seats=[])
log3 = readjl(os.path.join(M.store_dir(PT3), "log.jsonl"))
check("L-T3a codex case: one order-file write failure - the record is kept, the next healthy ingest creates the order",
      bool(_hits3) and n3a == 0 and r3a.get("state") == "error" and len(M.orders(PT3)) == 1 and r3b.get("state") == "ok",
      (len(_hits3), n3a, r3a.get("state"), r3a.get("detail"), len(M.orders(PT3)), r3b.get("state")))
check("L-T3b a storage failure is never recorded BAD", sum(1 for r in log3 if r.get("cls") == "BAD") == 0,
      [(r.get("cls"), r.get("evidence")) for r in log3])
PT3c = new_pack(TMP, "pack-dept-dept-43c")
M.capture(PT3c, payload("계속 실패하는 지시 STUCK.", "s-t3c"), env_for("605", "master"), now=T0)
M._write_atomic = _fail_order_write("STUCK")
try:
    for k in range(3):
        M.capture(PT3c, payload("뒤에 온 정상 지시 %d." % k, "s-t3c"), env_for("605", "master"), now=T0 + 10 + k)
        M.ingest(PT3c, budget=5.0, now=T0 + 20 + k, ledger_paths=[], seats=[])
    later = sorted(o["text"] for o in M.orders(PT3c).values())
finally:
    M._write_atomic = _real_wa3
M.ingest(PT3c, budget=5.0, now=T0 + 40, ledger_paths=[], seats=[])
after = sorted(o["text"] for o in M.orders(PT3c).values())
check("L-T3c a record that keeps failing never starves the records after it; it is created once the fault ends",
      later == ["뒤에 온 정상 지시 0.", "뒤에 온 정상 지시 1.", "뒤에 온 정상 지시 2."] and len(after) == 4 and "계속 실패하는 지시 STUCK." in after,
      (later, after))
PT3d = new_pack(TMP, "pack-dept-dept-43d")
M.capture(PT3d, payload("BROKEN-ROW 이 지시는 분류 중 예외를 낸다.", "s-t3d"), env_for("605", "master"), now=T0)
M.capture(PT3d, payload("정상 지시 하나.", "s-t3d"), env_for("605", "master"), now=T0 + 1)
_real_cl3 = M.classify_ev


def _broken_classify(text, *a, **k):
    if text.startswith("BROKEN-ROW"):
        raise ValueError("synthetic malformed record")
    return _real_cl3(text, *a, **k)


M.classify_ev = _broken_classify
try:
    M.ingest(PT3d, budget=5.0, now=T0 + 5, ledger_paths=[], seats=[])
    M.ingest(PT3d, budget=5.0, now=T0 + 6, ledger_paths=[], seats=[])
finally:
    M.classify_ev = _real_cl3
log3d = readjl(os.path.join(M.store_dir(PT3d), "log.jsonl"))
check("L-T3d malformed data (a non-storage error) is still BAD - once, never retried - and the other record is an order",
      sum(1 for r in log3d if r.get("cls") == "BAD") == 1 and [o["text"] for o in M.orders(PT3d).values()] == ["정상 지시 하나."],
      ([(r.get("cls"), r.get("evidence")) for r in log3d], [o["text"] for o in M.orders(PT3d).values()]))

# T4 REISSUE (codex R2-M4 + gemini r2 c): two observations are ONE submission only on same-event identity - the same
# session and the same prompt id (UserPromptSubmit input prompt_id = the transcript row's promptId). Never text + time.
# A closed order's receipt never consumes a later submission; only an OPEN order takes an 'again'; a re-issue of a
# deferred / claimed / closed order is a NEW order (the Y5 choice).
def pl_id(text, sid, pid):
    p = payload(text, sid)
    if pid:
        p["prompt_id"] = pid
    return p


def row_id(text, t, sid, pid):
    r = typed_row(text, t, sid)
    if pid:
        r["promptId"] = pid
    return r


def seat_for(tr, sid):
    return [{"role": "master", "surface": "605", "agent": "claude", "session_file": tr, "session_id": sid}]


def t4_case(name, pid_old, pid_new, text="Please run the review again."):
    pk = new_pack(TMP, "pack-dept-dept-44-" + name)
    os.makedirs(M.store_dir(pk), exist_ok=True)
    M._ensure_meta(M.store_dir(pk), T0 - 1)
    tr = os.path.join(TMP, "t4-%s.jsonl" % name)
    jl(tr, [row_id(text, T0, "s-t4", pid_old)], mode="w")
    M.ingest(pk, budget=5.0, now=T0 + 1, ledger_paths=[], seats=seat_for(tr, "s-t4"))
    oid = first(M.orders(pk), "O-none")
    ok = M.close(pk, oid, "master", "answered", evidence="answered in the private test fixture, section 1", now=T0 + 5)[0]
    M.capture(pk, pl_id(text, "s-t4", pid_new), env_for("605", "master"), now=T0 + 30)
    M.ingest(pk, budget=5.0, now=T0 + 31, ledger_paths=[], seats=[])            # the sweep is unavailable (supported path)
    M.ingest(pk, budget=5.0, now=T0 + 32, ledger_paths=[], seats=[])
    return ok, sorted(o["state"] for o in M.orders(pk).values())


ok4a, st4a = t4_case("noid", "", "")
check("L-T4a codex case: a sweep-only receipt is closed; a NEW hook receipt 30 s later (no ids) is a NEW open order", ok4a and st4a == ["closed", "open"], st4a)
ok4b, st4b = t4_case("ids", "pid-old-1", "pid-new-2")
check("L-T4b the same case with different prompt ids: a NEW open order", ok4b and st4b == ["closed", "open"], st4b)
PT4c = new_pack(TMP, "pack-dept-dept-44c")
tr4c = os.path.join(TMP, "t4c.jsonl")
M.capture(PT4c, pl_id("한 번 보낸 지시.", "s-t4c", "pid-c1"), env_for("605", "master"), now=T0)
M.ingest(PT4c, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
oid4c = first(M.orders(PT4c), "O-none")
M.close(PT4c, oid4c, "master", "answered", evidence="answered in the private test fixture, section 1", now=T0 + 2)
jl(tr4c, [row_id("한 번 보낸 지시.", T0 + 0.4, "s-t4c", "pid-c1")], mode="w")
M.ingest(PT4c, budget=5.0, now=T0 + 600, ledger_paths=[], seats=seat_for(tr4c, "s-t4c"))     # the transcript door, late
log4c = readjl(os.path.join(M.store_dir(PT4c), "log.jsonl"))
check("L-T4c the SAME event seen late through the other door (same session + prompt id) after the close: DUP, no new order",
      len(M.orders(PT4c)) == 1 and sum(1 for r in log4c if r.get("cls") == "DUP") == 1, ([o["state"] for o in M.orders(PT4c).values()],
                                                                                       [r.get("cls") for r in log4c]))
PT4d = new_pack(TMP, "pack-dept-dept-44d")
tr4d = os.path.join(TMP, "t4d.jsonl")
M.capture(PT4d, pl_id("두 번 보낸 같은 글.", "s-t4d", "pid-d1"), env_for("605", "master"), now=T0)
jl(tr4d, [row_id("두 번 보낸 같은 글.", T0 + 20, "s-t4d", "pid-d2")], mode="w")
M.ingest(PT4d, budget=5.0, now=T0 + 30, ledger_paths=[], seats=seat_for(tr4d, "s-t4d"))
o4d = list(M.orders(PT4d).values())
log4d = readjl(os.path.join(M.store_dir(PT4d), "log.jsonl"))
check("L-T4d same text, different prompt ids, other door, inside 15 min: NOT a DUP - the open order gets it as 'again'",
      len(o4d) == 1 and o4d[0]["received"] == 2 and not any(r.get("cls") == "DUP" for r in log4d), ([o["received"] for o in o4d], [r.get("cls") for r in log4d]))
for kind in ("deferred", "claimed"):
    pk = new_pack(TMP, "pack-dept-dept-44-" + kind)
    M.capture(pk, pl_id("보류되거나 청구된 지시를 다시 낸다.", "s-k", "pid-k1"), env_for("605", "master"), now=T0)
    M.ingest(pk, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
    o = first(M.orders(pk), "O-none")
    if kind == "deferred":
        r = M.close(pk, o, "master", "deferred", reason="waiting on the private test fixture release", release="after the fixture", now=T0 + 2)
    else:
        r = M.claim(pk, o, "master", "claimed in the private test fixture, section 1", now=T0 + 2)
    M.capture(pk, pl_id("보류되거나 청구된 지시를 다시 낸다.", "s-k", "pid-k2"), env_for("605", "master"), now=T0 + 40)
    M.ingest(pk, budget=5.0, now=T0 + 41, ledger_paths=[], seats=[])
    sts = sorted(x["state"] for x in M.orders(pk).values())
    check("L-T4e gemini case: the owner re-issues a %s order - a NEW open order (open_by_key indexes only state open)" % kind,
          r[0] and sts == sorted([kind, "open"]), (r, sts))
PT4f = new_pack(TMP, "pack-dept-dept-44f")
os.makedirs(M.store_dir(PT4f), exist_ok=True)
M._ensure_meta(M.store_dir(PT4f), T0 - 1)
tr4f = os.path.join(TMP, "t4f.jsonl")
jl(tr4f, [row_id("[Image #1]", T0, "s-t4f", "pid-f1")], mode="w")
M.ingest(PT4f, budget=5.0, now=T0 + 1, ledger_paths=[], seats=seat_for(tr4f, "s-t4f"))
M.close(PT4f, first(M.orders(PT4f), "O-none"), "master", "answered", evidence="answered in the private test fixture, section 1", now=T0 + 2)
M.capture(PT4f, pl_id("[Image #2]", "s-t4f", "pid-f2"), env_for("605", "master"), now=T0 + 60)
M.ingest(PT4f, budget=5.0, now=T0 + 61, ledger_paths=[], seats=[])
check("L-T4f gemini case: two different image-only prompts across doors are two orders, never a DUP",
      sorted(o["state"] for o in M.orders(PT4f).values()) == ["closed", "open"], [(o["text"], o["state"]) for o in M.orders(PT4f).values()])

PT4h = new_pack(TMP, "pack-dept-dept-44h")
tr4h = os.path.join(TMP, "t4h.jsonl")
M.capture(PT4h, payload("아이디 없이 두 문으로 들어온 지시.", "s-t4h"), env_for("605", "master"), now=T0)
jl(tr4h, [typed_row("아이디 없이 두 문으로 들어온 지시.", T0 + 0.4, "s-t4h")], mode="w")
M.ingest(PT4h, budget=5.0, now=T0 + 10, ledger_paths=[], seats=seat_for(tr4h, "s-t4h"))
o4h = list(M.orders(PT4h).values())
log4h = readjl(os.path.join(M.store_dir(PT4h), "log.jsonl"))
check("L-T4h no prompt id on the records (an older CLI): no DUP is inferred - one OPEN order keeps both receipts (received 2x)",
      len(o4h) == 1 and o4h[0]["received"] == 2 and not any(r.get("cls") == "DUP" for r in log4h), ([o["received"] for o in o4h], [r.get("cls") for r in log4h]))

# INTEG-MACHLABELS: (1) the client's auto-continuation prompt is machine text, matched as its whole fixed wording; (2) one
# paste captured twice = two real submissions - the unit keeps ONE order. Cells go through the real doors: capture = the hook, the transcript = the sweep.
def ml_one(name, text, sid="s-ml", surface="605", role="master"):
    pk = new_pack(TMP, "pack-dept-dept-45-" + name)
    M.capture(pk, payload(text, sid), env_for(surface, role), now=T0)
    M.ingest(pk, budget=5.0, now=T0 + 1, ledger_paths=[], seats=[])
    return list(M.orders(pk).values()), readjl(os.path.join(M.store_dir(pk), "log.jsonl"))


check("ML-0 the fixture is the measured client wording (148 chars, sha256 e6e0ddf961b33d79)",
      len(RESUME) == 148 and sha(RESUME).startswith("e6e0ddf961b33d79"), (len(RESUME), sha(RESUME)[:16]))
oa, la = ml_one("a", RESUME)
check("ML-a (a) the exact client text through the hook door: no order, one H row that keeps no text",
      oa == [] and [(r.get("cls"), r.get("first_line")) for r in la] == [("H", "")],
      ([o["text"][:40] for o in oa], [(r.get("cls"), r.get("rule")) for r in la]))
check("ML-a2 the exact client text with outer blank lines -> H", C("\n" + RESUME + "\n")[0] == "H", C("\n" + RESUME + "\n"))
PA3 = new_pack(TMP, "pack-dept-dept-45-a3")
for i, (surf, rl) in enumerate((("604", "worker-5"), ("605", "master"), ("601", "worker-3")) * 2):
    M.capture(PA3, payload(RESUME, "s-a3-%s" % surf), env_for(surf, rl), now=T0 + 60 * i)
M.ingest(PA3, budget=5.0, now=T0 + 400, ledger_paths=[], seats=[])
la3 = readjl(os.path.join(M.store_dir(PA3), "log.jsonl"))
check("ML-a3 the live shape (the head tool made one-item orders of it at several seats): 6 receipts at 3 seats -> 0 orders, 6 H rows",
      len(M.orders(PA3)) == 0 and [r.get("cls") for r in la3] == ["H"] * 6, (len(M.orders(PA3)), [r.get("cls") for r in la3]))
b1 = RESUME + "\n그리고 보고서 3장을 다시 써라."
ob1, lb1 = ml_one("b1", b1)
check("ML-b1 (b) the client text with the owner's own line after it is the owner's: one O order, verbatim text kept",
      len(ob1) == 1 and ob1[0]["cls"] == "O" and ob1[0]["text"] == b1, ([o["cls"] for o in ob1], [r.get("cls") for r in lb1]))
b2 = '이 줄이 왜 지시로 잡혔나: "%s" - 원인을 찾아라.' % RESUME
ob2, lb2 = ml_one("b2", b2)
check("ML-b2 (b) the client text quoted inside a longer owner line: one O order",
      len(ob2) == 1 and ob2[0]["cls"] == "O", ([o["cls"] for o in ob2], [r.get("cls") for r in lb2]))
check("ML-b3 a line that only starts like the client's prompt (the old A14 text, not a measured wording) is the owner's -> O",
      C("Your claude.ai usage limit has reset. Continue the task.")[0] == "O", C("Your claude.ai usage limit has reset. Continue the task."))
oc, lc_ = ml_one("c", "contine")
check("ML-c (c) 'contine' alone (a typo, not in BARE) -> one O order", len(oc) == 1 and oc[0]["cls"] == "O",
      ([o["cls"] for o in oc], [r.get("cls") for r in lc_]))
oc2, lc2 = ml_one("c2", "continue")
check("ML-c2 (c2, RULING) 'continue' alone stays class B: one B row logged, no order",
      oc2 == [] and [r.get("cls") for r in lc2] == ["B"], ([o["cls"] for o in oc2], [r.get("cls") for r in lc2]))
PASTE = ('\n\n<pasted_content id="0000">\n붙여 넣은 예시 지침의 첫 줄이다.\n---\n'
         '예시 1회: 시험용 문장이다.\n</pasted_content id="0000">')
PD = new_pack(TMP, "pack-dept-dept-45-d")
trd = os.path.join(TMP, "ml-d.jsonl")
M.capture(PD, pl_id(PASTE, "s-mld", "pid-170"), env_for("605", "master"), now=T0)
jl(trd, [row_id(PASTE, T0 + 0.2, "s-mld", "pid-170")], mode="w")
M.ingest(PD, budget=5.0, now=T0 + 5, ledger_paths=[], seats=seat_for(trd, "s-mld"))
od0 = list(M.orders(PD).values())
ld0 = readjl(os.path.join(M.store_dir(PD), "log.jsonl"))
check("ML-d0 (item 2) ONE submission seen through both doors (same session + prompt id) -> exactly one order, one DUP row",
      len(od0) == 1 and od0[0]["received"] == 1 and [r.get("cls") for r in ld0].count("DUP") == 1,
      ([o["received"] for o in od0], [r.get("cls") for r in ld0]))
M.capture(PD, pl_id(PASTE, "s-mld", "pid-172"), env_for("605", "master"), now=T0 + 2667)       # a later second submission
jl(trd, [row_id(PASTE, T0 + 2667.2, "s-mld", "pid-172")])
M.ingest(PD, budget=5.0, now=T0 + 2670, ledger_paths=[], seats=seat_for(trd, "s-mld"))
od = list(M.orders(PD).values())
ld = readjl(os.path.join(M.store_dir(PD), "log.jsonl"))
check("ML-d (item 2) the same paste sent again 2,667 s later: "
      "two prompt ids, both doors -> ONE order received 2x, two DUP rows",
      len(od) == 1 and od[0]["received"] == 2 and [r.get("cls") for r in ld].count("DUP") == 2,
      ([o["received"] for o in od], [r.get("cls") for r in ld]))

# ---------------------------------------------------------------------------------------------------------- L wiring (REFL F6)
# The release notes say owner orders are recorded and a new seat reads its work map: both hooks must be REGISTERED, with a
# declared timeout, and the registered command must do the work. A department lane layout is used because preflight refuses
# to register a temporary pack anywhere else.
WH = tempfile.mkdtemp(prefix="oo-wire-", dir=TMP)
whome = os.path.join(WH, "home")
wpack = os.path.join(whome, ".cys", "pack-dept-t9")
wacct = os.path.join(whome, ".cys", "claude-dept-t9")
shutil.copytree(PACK_SRC, wpack, ignore=shutil.ignore_patterns("tests", "__pycache__"))
os.makedirs(wacct)
wr(os.path.join(wacct, "settings.json"), "{}\n")
wstub = os.path.join(WH, "stub")
wr(os.path.join(wstub, "cys"), '#!/bin/sh\n[ "$1" = surface-role ] && { echo worker; exit 0; }\nexit 3\n')
os.chmod(os.path.join(wstub, "cys"), 0o755)
wenv = dict(sub_env(whome), CYS_PACK_DIR=wpack, CYS_ACCOUNT_DIR=wacct, PATH="/usr/bin:/bin:/usr/sbin:/sbin")
wp = subprocess.run([sys.executable, "-B", os.path.join(wpack, "bin", "javis_preflight.py"), "--only", "C28.self-correction",
                     "--fix"], capture_output=True, env=wenv, timeout=300, cwd=WH)
with open(os.path.join(wacct, "settings.json"), encoding="utf-8") as f:
    wset = json.load(f)
reg = {}
for ev, blocks in (wset.get("hooks") or {}).items():
    for b in blocks:
        for h in b.get("hooks") or []:
            for name in ("owner-orders.sh", "inject-work-map.sh"):
                if name in (h.get("command") or ""):
                    reg.setdefault((name, ev), []).append((h.get("command"), h.get("timeout"), b.get("matcher")))
got = sorted((n, e, len(v), v[0][1], v[0][2]) for (n, e), v in reg.items())
check("L01 preflight registers owner-orders.sh once on UserPromptSubmit, SessionStart and Stop, timeouts 10 / 15 / 15",
      wp.returncode == 0 and [g for g in got if g[0] == "owner-orders.sh"] == [
          ("owner-orders.sh", "SessionStart", 1, 15, None), ("owner-orders.sh", "Stop", 1, 15, None),
          ("owner-orders.sh", "UserPromptSubmit", 1, 10, None)], (wp.returncode, got, wp.stdout.decode("utf-8", "replace")[-200:]))
check("L02 preflight registers inject-work-map.sh once on SessionStart, timeout 10",
      [g for g in got if g[0] == "inject-work-map.sh"] == [("inject-work-map.sh", "SessionStart", 1, 10, None)], got)


def registered(name, ev, pl, extra):
    cmd = (reg.get((name, ev)) or [("exit 97", None, None)])[0][0]
    e = dict(wenv, PATH=wstub + ":" + wenv["PATH"], CYS_SURFACE_ID="601", **extra)
    p = subprocess.run(["/bin/sh", "-c", cmd], input=json.dumps(pl).encode("utf-8"), capture_output=True, env=e, timeout=60)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


WORDS = "배선 확인용 오너 지시 한 줄."
rc, out, err = registered("owner-orders.sh", "UserPromptSubmit", payload(WORDS, "s-wire"), {"CYS_ROLE": "master"})
check("L03 the registered prompt command: rc 0, nothing on stdout", rc == 0 and out == "", (rc, out[:200], err[:200]))
rc, out, err = run(["--pack", wpack, "open"], wenv)
check("L04 end to end: `open` lists the prompt the registered hook captured", rc == 0 and WORDS in out, (rc, out[:300], err[:300]))
rc, out, err = registered("inject-work-map.sh", "SessionStart", {"hook_event_name": "SessionStart", "source": "startup"}, {})
check("L05 the registered work map command: rc 0, one WORK MAP block for the seat", rc == 0 and out.startswith("WORK MAP"),
      (rc, out[:300], err[:300]))
spec = importlib.util.spec_from_file_location("preflight_under_test", os.path.join(BIN, "javis_preflight.py"))
PF = importlib.util.module_from_spec(spec)
spec.loader.exec_module(PF)
check("L06 neither hook is a boot lifeline (not in the awakening manifest, not in the expected lifelines)",
      not [x for x in ("owner-orders.sh", "inject-work-map.sh")
           if x in PF.EXPECTED_LIFELINES or x in PF.AWAKENING_SCRIPTS], PF.EXPECTED_LIFELINES)

# ---- M: 0.15.6 row 10-II - "done" asks the program whether the report names what was left (`cys refusals done`); the rule itself is Rust
def p13_close(name, answer, rc, cys=None):
    """One order closed as done with a stand-in `cys` that answers `answer` and ends with `rc`. -> (ok, msg, close event, what it was asked)"""
    pk = os.path.join(TMP, "p13-" + name)
    os.makedirs(os.path.join(pk, "round"))
    M.capture(pk, payload("정리해 주세요.", "s-p13"), {"CYS_ROLE": "master"}, now=T0)
    M.ingest(pk, budget=5.0, ledger_paths=[], status_file=None, now=T0 + 1)
    oid = first(M.orders(pk))
    wr(M.checklist_path(pk, oid), "- [x] §1 clean up, one row skipped -> worker\n")
    M.claim(pk, oid, "master", "the claim of the worker, long enough to count", now=T0 + 2)
    asked, stub = os.path.join(pk, "asked.json"), os.path.join(pk, "cys-stub")
    wr(stub, "#!/bin/sh\nprintf '%%s %%s %%s\\n' \"$1\" \"$2\" \"$CYS_PACK_DIR\" > '%s.args'\ncat > '%s'\ncat <<'EOF'\n%s\nEOF\nexit %d\n" % (asked, asked, answer, rc))
    os.chmod(stub, 0o755)
    with patch.dict(os.environ, {"CYS_BIN": cys or stub}):
        ok, msg = M.close(pk, oid, "master", "done", evidence="the close evidence, long enough to count", artifact=MODULE, now=T0 + 3)
    ev = [json.loads(x) for x in Path(M.store_dir(pk), "events.jsonl").read_text(encoding="utf-8").splitlines() if x.strip()]
    got = json.loads(Path(asked).read_text(encoding="utf-8")) if os.path.exists(asked) else None
    return ok, msg, next((e for e in ev if e.get("kind") == "close"), None), got, oid, pk


if os.name != "nt":
    ok, msg, cl, got, oid, pk = p13_close("no", json.dumps({"ok": False, "say": "보고서에는 없습니다"}, ensure_ascii=False), 1)
    check("M01 done is refused with the program's own words, and no close is written", not ok and msg == "보고서에는 없습니다" and cl is None, (ok, msg, cl))
    check("M02 the program is asked with the order, the ticked lines, the evidence, the claim and the report",
          bool(got) and got.get("oid") == oid and got.get("by") == "master" and got.get("artifact") == MODULE
          and [w for w in ("one row skipped", "the close evidence", "the claim of the worker") if not any(w in x for x in got.get("said", []))] == [], got)
    ok, msg, cl, got, oid, pk = p13_close("yes", json.dumps({"ok": True, "left": ["one row skipped"]}), 0)
    check("M03 what was left goes into the close record and is said for the final report",
          ok and (cl or {}).get("missing") == ["one row skipped"] and "one row skipped" in msg, (ok, msg, cl))
    check("M04 the closed order shows it", ((M.orders(pk)[oid].get("close") or {}).get("missing")) == ["one row skipped"], M.orders(pk)[oid].get("close"))
    ok, msg, cl, got, oid, pk = p13_close("all", json.dumps({"ok": True, "left": []}), 0)
    check("M05 nothing left: the close is as ever", ok and msg == "%s closed (done)" % oid and "missing" not in (cl or {"missing": 1})
          and "missing_check" not in cl, (ok, msg, cl))
    ok, msg, cl, got, oid, pk = p13_close("old", "error: unrecognized subcommand 'refusals'", 2)
    check("M06 an older cys without the verb: closed as ever, and the record says the check did not run",
          ok and msg == "%s closed (done)" % oid and "not run" in str((cl or {}).get("missing_check")), (ok, msg, cl))
    ok, msg, cl, got, oid, pk = p13_close("none", "", 0, cys=os.path.join(TMP, "no-such-cys"))
    check("M07 no cys at all: the same", ok and "not run" in str((cl or {}).get("missing_check")), (ok, msg, cl))
    check("M08 the closed order shows that the check did not run", "not run" in str((M.orders(pk)[oid].get("close") or {}).get("missing_check")), M.orders(pk)[oid].get("close"))
    ok, msg, cl, got, oid, pk = p13_close("blind", json.dumps({"ok": True, "left": ["one row skipped"], "not_judged": "보고서를 글로 읽을 수 없어"}, ensure_ascii=False), 0)
    check("M09 the program could not judge: closed, recorded and said", ok and "보고서를 글로" in str((cl or {}).get("missing_check"))
          and "보고서를 글로" in msg and (cl or {}).get("missing") == ["one row skipped"], (ok, msg, cl))

# ---- Q: 0.15.6 (CEO A5846) - the CEO's order line "[CEO 지시]" of a customer's house. The label alone decides nothing: the daemon's
# delivery record says who typed it. Either way the line is an OPEN row here until its origin is proven (the proof comes later).
CEO_LINE = "[CEO 지시] 주간 보고서를 금요일까지 만들어라."
CEO_DIGEST = "[큐 다이제스트 2건 · 발신 unknown]\n[1/2] [dept-3] 일정표를 보냈다\n[2/2] %s\n" % CEO_LINE
TOOL_LINE = "[CEO 지시 · 편성 완료] 전원 각성 (편성 도구가 CEO 대신 1회 보낸 지시)"
qled = os.path.join(TMP, "state", "delivery-q.jsonl")
jl(qled, [{"sha256": sha(x), "ts_epoch": T0 - 5, "surface": "605", "preview": x[:40]}
          for x in (CEO_LINE, CEO_DIGEST, TOOL_LINE, "[CEO 지시 · 긴급] 지금 멈춰라.")])
qidx = M.LedgerIndex([qled], T0 - 100, T0 + 100)
check("Q01 the CEO's order line the daemon typed -> K", C(CEO_LINE, qidx, T0, "605")[0] == "K", C(CEO_LINE, qidx, T0, "605"))
check("Q02 the same daemon line with more words in its label -> K", C("[CEO 지시 · 긴급] 지금 멈춰라.", qidx, T0, "605")[0] == "K",
      C("[CEO 지시 · 긴급] 지금 멈춰라.", qidx, T0, "605"))
check("Q03 no delivery record: the owner typed it himself, it stays HIS order -> O", C(CEO_LINE)[0] == "O" and C(CEO_LINE, idx, T0, "605")[0] == "O",
      (C(CEO_LINE), C(CEO_LINE, idx, T0, "605")))
qpaste = "<pasted_content id=\"c1\">\n%s\n</pasted_content id=\"c1\">"
check("Q04 a paste: the daemon's -> K, the owner's -> O", [C(qpaste % CEO_LINE, x, T0, "605")[0] for x in (qidx, idx)] == ["K", "O"],
      [C(qpaste % CEO_LINE, x, T0, "605") for x in (qidx, idx)])
check("Q05 the CEO's order inside a queue digest is not lost with the digest -> K", C(CEO_DIGEST, qidx, T0, "605")[0] == "K",
      C(CEO_DIGEST, qidx, T0, "605"))
check("Q06 the same digest without a delivery record is doubtful: it stays open -> O", C(CEO_DIGEST)[0] == "O", C(CEO_DIGEST))
check("Q07 control: the team tool's own line stays a logged line, typed or not", [C(TOOL_LINE, x, T0, "605")[0] for x in (qidx, None)] in (["D", "S"], ["S", "S"]),
      [C(TOOL_LINE, x, T0, "605") for x in (qidx, None)])
qmore = ["[CEO 지시: 긴급] 지금 멈춰라.", "[CEO 지시·긴급] 지금 멈춰라."]
qdig = ["[큐 다이제스트 2건 · 발신 unknown]\n[1/2] 일정표를 보냈다\n[2/2]  %s\n" % CEO_LINE,
        "[큐 다이제스트 2건 · 발신 unknown]\n[1/2] 일정표를 보냈다\n<pasted_content id=\"c2\">[2/2] %s\n</pasted_content id=\"c2\">" % CEO_LINE]
qled2 = os.path.join(TMP, "state", "delivery-q2.jsonl")
jl(qled2, [{"sha256": sha(x), "ts_epoch": T0 - 5, "surface": "605", "preview": x[:40]} for x in qmore + qdig])
qidx2 = M.LedgerIndex([qled2], T0 - 100, T0 + 100)
check("Q11 a colon or a dot right after the words is the same order line -> K typed by the daemon, O without a record",
      [C(x, i, T0, "605")[0] for x in qmore for i in (qidx2, None)] == ["K", "O"] * 2, [C(x, i, T0, "605") for x in qmore for i in (qidx2, None)])
check("Q12 an extra space or a paste tag in front of a digest part does not hide the order -> K", [C(x, qidx2, T0, "605")[0] for x in qdig] == ["K", "K"],
      [C(x, qidx2, T0, "605") for x in qdig])
check("Q13 control: a longer word is another label, as before", C("[CEO 지시사항 수령] 확인했다", None)[0] == "S", C("[CEO 지시사항 수령] 확인했다", None))
PQ = new_pack(TMP, "pack-dept-dept-q")
for i, txt in enumerate((CEO_LINE, "[CEO handdown r500] 전 부서: 기록을 남겨라.", "오너 지시 하나: 보고서를 고쳐라.")):
    M.capture(PQ, payload(txt, "s-q"), env_for("605", "master"), now=T0 + i)
M.ingest(PQ, budget=5.0, now=T0 + 60, ledger_paths=[qled], seats=[])
qo = {o["first_line"][:12]: o for o in M.orders(PQ).values()}
check("Q08 all three are open orders here", sorted((o["cls"], o["state"]) for o in qo.values()) == [("K", "open"), ("K", "open"), ("O", "open")],
      [(o["cls"], o["state"], o["first_line"]) for o in qo.values()])
qstart = M.start_text(PQ, "master", now=T0 + 120)
qmarks = {o["cls"] + str(n): ("origin not found" in next((l for l in qstart.split("\n") if o["oid"] in l), ""))
          for n, o in enumerate(sorted(qo.values(), key=lambda o: o["at"]))}
check("Q09 the start list marks both of the CEO's rows 'origin not found' and not the owner's", qmarks == {"K0": True, "K1": True, "O2": False}, (qmarks, qstart))
qrc, qout, qerr = run(["open", "--json"], dict(sub_env(HOME), CYS_PACK_DIR=PQ))
qjson = sorted((json.loads(l).get("cls"), json.loads(l).get("origin")) for l in qout.splitlines() if l.startswith("{"))
check("Q10 `open --json` carries the same mark", qjson == [("K", "not found"), ("K", "not found"), ("O", None)], (qrc, qjson, qerr[:200]))

shutil.rmtree(TMP, ignore_errors=True)
if fails:
    print("%d FAIL: %s" % (len(fails), ", ".join(fails[:20])))
    sys.exit(1)
print("OPEN-ORDERS-OK")
