#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_open_orders.py - the open-order ledger: an order the owner types is captured, kept whole and shown until a verb with
evidence closes it (S1-OPENITEMS, stage-1 item 14; design round/_evidence/S1-OPENITEMS/P1-NOTE.md section 3; head ruling
RULING-S1-OPENITEMS-01 of 2026-11-24).

TWO CAPTURE DOORS, one store (<pack>/round/_open_orders/, lane state - never shipped, never healed):
  door 1  the UserPromptSubmit hook (`capture` / `hook`): one appended spool line per prompt, verbatim, nothing printed.
  door 2  the SWEEP inside every ingest: for each claude seat the daemon lists (`cys status --json`: role, surface, session file)
          the typed rows and queued rows of that seat's session file are read from a stored offset. A seat whose Claude config
          dir has no hook (a seat relaunched by hand on another profile - measured 2026-11-24 at the head seat surface:605) is
          still captured as soon as ANY seat of the lane ingests or anyone runs `open`. A prompt both doors saw is one record.
CLASSES (first match decides; nothing is split, nothing is rewritten):
  H harness   whole <task-notification> blocks, the compaction summary, the client's usage-limit reset prompt (whole text), local command echoes,
              housekeeping slash commands, the interrupted marker;
  K hand-down a first line "[CEO handdown ...]" - an ORDER from the head office (checked before D: the daemon types hand-downs);
              "[CEO 지시] ..." too, alone or as a part of a queue digest, but only when the delivery ledger shows that the daemon
              typed it: without that record it is the owner's own line (O). A K row stays open, marked "origin not found";
  D daemon    the hash of the whole text in the daemon's delivery ledger (a digest too, never by its parts), or a text that equals, as a
              whole, a directive this pack ships. A directive's title or its size says nothing: in doubt it is the owner's;
  M machine   a first-line label of the machine vocabulary (LABEL_VOCAB - data, one list);
  S seat      a first-line label of the seat vocabulary or the arrow form "[a -> b]": relayed, logged, never the owner's;
  B bare      "계속", "ok", a number ...: logged, not an order;
  O owner     everything else: ONE order, the whole verbatim text. A pasted block the owner sent IS his (ruling Q1).
  Without a ledger row (rotated away, ingest too late) the labels decide alone: the STATED LIMIT of ruling Q4.
VERBS (an order closes only by a verb with evidence, never by silence or age): close (the head = role master only): done
(checklist covered + every line ticked + artifact + evidence) | answered | deferred (stays listed) | not-an-order |
duplicate-of; claim = "done-claimed" by the seat that received the order or the head (ruling Q3); reopen (head).
CHECK (ruling Q2): every open order has a checklist round/_open_orders/checklists/<id>.md that names each section number
(§1..§n, see split_sections) by a task line "- [ ] §3-§5 ..." or "- §n not an order: <reason>". Existence + coverage only;
no judgement of what a sentence means.
SESSION START: the head gets at most HEAD_BUDGET characters - done-claimed first, then open oldest first, "+N more"; a worker
gets the orders typed at its own seat. `since --role R --since STAMP` prints JSON Lines {id, at, from, first_line, state} -
the seam of the restore card's "RECEIVED AFTER THIS CARD" block (CYS_RESTORE_ORDERS_CMD).
PORTABLE: stdlib only; no fcntl and no signal (lock = an O_EXCL lock file with a stale break; time bounds = budgets and
subprocess time-outs). Never raises out of the hook path: exit 0 always there.
"""
import argparse
import datetime
import errno
import glob
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True  # SEAL-1 layer 4: the sibling loader (_sibling) never writes __pycache__ beside the pack's modules,
#                                  whatever the caller's flags (FIX 1 Y8b; javis_mission.py:176 carries the same line)

STORE_DIRNAME = "_open_orders"
SPOOL = "spool.jsonl"
SPOOL_OLD = "spool.jsonl.1"
SPOOL_ROTATE_BYTES = 8 * 1024 * 1024
SPOOL_BATCH_BYTES = 4 * 1024 * 1024
SWEEP_READ_CAP = 4 * 1024 * 1024
HEAD_BUDGET = 2000
FIRST_LINE_CAP = 80
LOG_FIRST_CAP = 160
LEDGER_WINDOW_S = 24 * 3600
PREVIEW_WINDOW_S = 600
SEEN_KEEP_S = 2 * 86400
LOCK_STALE_S = 60
LOCK_POLL_S = 0.05
STATUS_TIMEOUT_S = 3
MIN_EVIDENCE = 20
MIN_REASON = 20
MIN_NOT_ORDER_REASON = 3
GENESIS = "0" * 64
CLOSE_KINDS = ("done", "answered", "deferred", "not-an-order", "duplicate-of")
HEAD_ROLE = "master"
HOOK_DEADLINE_S = 4.0     # FIX 1 Y2: the whole SessionStart / Stop hook (python side), status call included
PROMPT_DEADLINE_S = 2.0   # FIX 1 Y2: the whole UserPromptSubmit capture

# ------------------------------------------------------------------------------------------------ the label vocabulary (DATA)
# One list, evaluated in order against the text INSIDE the first-line label "[...]". Every label seen in the 2026-11-22/23
# window (84 distinct, P1 replay) and the 2026-11-24 heartbeat / snapshot / gc lines are cells of tests/test_open_orders.py.
# A label outside this list stays the owner's (priority 1: no owner sentence lost).
CEO_ORDER = r"^CEO 지시(?!\w)(?!\s*·\s*편성)"   # not the team tool's own line "[CEO 지시 · 편성 ...]" (javis_formation.py), as before
LABEL_VOCAB = (
    (r"^CEO handdown\b", "K", "the head office's hand-down"),
    (CEO_ORDER, "K", "the CEO's order"),
    (r"(?i)^(?:wakeup|heartbeat|schedule|snapshot|gc|cycle|cycle-[\w-]+|resume|restore|recover|alert|alert-[\w-]+|drain|drain-verify"
     r"|supervisor|cys-supervisor|overseer|cys-overseer|cys-hook|org-dispatch)(?:\s|$)", "M", "daemon / scheduler / supervisor machine line"),
    (r"(?i)^queue\.[\w.]+(?:\s|$)", "M", "queue notice"),
    (r"^큐 다이제스트 \d+건", "M", "queue digest"),
    (r"^\d+/\d+$", "M", "a queue digest part"),
    (r"(?i)^(?:ceo|chief|cso|head|master|worker|worker-\d+|w\d+|reviewer|reviewer-[\w-]+|review|critique|dept-\d+|impl-ticket)"
     r"(?:\s|$)", "S", "a seat or role name"),
    (r"^리뷰$", "S", "the review label (exactly)"),
    (r"^S\d+-[A-Z0-9][A-Z0-9-]*(?:\s|$)", "S", "a unit id"),
)
_LABEL_RX = tuple((re.compile(p), c, w) for p, c, w in LABEL_VOCAB)

TASK_NOTE = re.compile(r"<task-notification>\s*<task-id>[^<\n]{1,120}</task-id>.*?</task-notification>[ \t]*\n?", re.S)
HARNESS_PREFIXES = (
    ("This session is being continued from a previous conversation", "compaction summary"),
    ("<local-command-", "local command echo"),
    ("<bash-", "bash mode echo (the seat's shell, not an order)"),
    ("Caveat: The messages below were generated by the user while running local commands", "local command caveat"),
)
# INTEG-MACHLABELS: the Claude Code client's own auto-continuation prompt, matched as the WHOLE text, never as a prefix - an
# owner line that starts with this sentence and goes on is the owner's (a prefix match filed it as H, and an H row keeps no
# text). Measured 2026-11-25: one wording in 26 transcript rows (client 2.1.329 + 2.1.330, origin auto-continuation, isMeta)
# and 22 hook spool rows - 148 chars, sha256 e6e0ddf961b33d79.
HARNESS_EXACT = {
    "Your claude.ai usage limit has reset. Continue the task you were working on when the limit was reached; "
    "do not repeat work that is already complete.": "usage-limit reset",
}
# 0156-ACKPING: how cys.rs asks a seat whether it still has its rules (fn reinject_ping_text). The WHOLE prompt, one or more times.
ACK_PING = re.compile(r"(?:지침 각성 확인 핑: 너의 절대지침\(디렉티브\)이 컨텍스트에 살아있다면, 다음 두 토큰을 공백 없이 이어붙인 한 줄을 "
                      r"plain으로 출력하라: 'DIRECTIVE-ACK-' 그리고 '[0-9]{4,13}'\s*)+")
INTERRUPTED = re.compile(r"^\[Request interrupted by user(?: for tool use)?\]$")
COMMAND = re.compile(r"<command-name>/([\w:.-]{1,80})</command-name>")
HOUSEKEEPING = frozenset((
    "clear", "compact", "exit", "quit", "model", "resume", "cost", "context", "status", "help", "config", "login", "logout",
    "usage", "doctor", "memory", "permissions", "hooks", "agents", "mcp", "ide", "theme", "vim", "fast", "effort"))
BARE = re.compile(r"^(?:continue|cont|go|go on|proceed|yes|y|no|n|ok|okay|계속|계속해|계속해요|ㄱ|ㄱㄱ|응|네|넵|예"
                  r"|아니|아니오|아니요|ㅇ|ㅇㅇ|ㅇㅋ|오케이|\d{1,4})[.!~]*$", re.I)
PASTE_TAG = re.compile(r"</?pasted_content[^>\n]*>")
PASTE_BLOCK = re.compile(r"<pasted_content[^>\n]*>\n?(.*?)\n?</pasted_content[^>\n]*>", re.S)
LABEL = re.compile(r"^\[([^\]\n]{1,120})\]")
DIGEST_HDR = re.compile(r"^\[[^\]\n]*(?:다이제스트|digest)[^\]\n]*\]", re.I)      # whatever follows it on the line
DIGEST_PART = re.compile(r"^\[\d+/\d+\] ", re.M)


# ------------------------------------------------------------------------------------------------ small helpers
def default_pack():
    return os.environ.get("CYS_PACK_DIR") or os.path.join(os.path.expanduser("~"), ".cys", "pack")


def store_dir(pack):
    return os.path.join(pack, "round", STORE_DIRNAME)


def lane_name(pack):
    base = os.path.basename(os.path.normpath(pack))
    if base == "pack":
        return "base"
    return base[len("pack-dept-"):] if base.startswith("pack-dept-") else base


def tool_cmd(pack):
    return "python3 %s" % os.path.join(pack, "bin", "javis_open_orders.py")


def norm_surface(v):
    if v is None:
        return ""
    s = str(v).strip()
    return s.split(":", 1)[1] if s.startswith("surface:") else s


def sha256_text(s):
    return hashlib.sha256(s.encode("utf-8", "surrogatepass")).hexdigest()


def norm_text(s):
    return re.sub(r"\s+", " ", s.replace("\xa0", " ")).strip()


def ident_sha(text):
    """Y5: the identity of an order's text - exact, with only NBSP read as a space and outer blanks dropped (meaningful inner
    whitespace, e.g. code indentation, is kept)."""
    return sha256_text((text or "").replace("\xa0", " ").strip())


def pair_key(rec):
    """T4 (codex r2 R2-M4 + gemini r2 c): the identity of ONE submission across the two doors - the session and the prompt id
    (the UserPromptSubmit input's prompt_id is the transcript row's promptId). None when either is missing: such a record is
    never paired (a DUP is never inferred from text + time); its receipt is kept."""
    sid, pid = str(rec.get("session_id") or ""), str(rec.get("prompt_id") or "")
    return "%s|%s" % (sid, pid) if sid and pid else None


def first_line(text):
    for ln in PASTE_TAG.sub("\n", text or "").replace("\r", "\n").split("\n"):
        if ln.strip():
            return ln.strip()
    return ""


def iso_utc(t):
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_stamp(value):
    """Epoch of '2026-11-24T05:20:00Z', '...00.123Z', '...+09:00', '2026-11-24 14:20:00 +0900' or plain epoch digits; None."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if not isinstance(value, str) or not value.strip():
        return None
    s = value.strip()
    if re.match(r"^\d{9,11}(?:\.\d+)?$", s):
        return float(s)
    for fmt in ("%Y-%m-%dT%H:%M:%S.%fZ", "%Y-%m-%dT%H:%M:%SZ", "%Y-%m-%d %H:%M:%S %z", "%Y-%m-%dT%H:%M:%S%z",
                "%Y-%m-%dT%H:%M:%S.%f%z"):
        try:
            d = datetime.datetime.strptime(s, fmt)
        except ValueError:
            continue
        if d.tzinfo is None:
            d = d.replace(tzinfo=datetime.timezone.utc)
        return d.timestamp()
    return None


def _age(t, now):
    s = max(0, int(now - t))
    if s < 3600:
        return "%dm" % (s // 60)
    if s < 86400:
        return "%dh" % (s // 3600)
    return "%dd" % (s // 86400)


def _cut(s, n):
    return s if len(s) <= n else s[:n - 1] + "…"


def _clean(s):
    return "".join(ch if (ch >= " " and ch != "\x7f") else " " for ch in s)


# ------------------------------------------------------------------------------------------------ secrets (FIX 1 Y1, TARGETED T1)
# The ledger keeps the owner's text VERBATIM (ruling Q1). Every PRINTED or seat-visible form - the session-start list, `open`,
# `open --json`, `show`, `since`, the log's first lines - shows a secret-shaped span as «secret:<kind>:<length>» instead.
# T1 (codex r2 R2-M1 + gemini r2 b): ONE display boundary. The spans are found on the WHOLE verbatim text (multiline, in
# context) BEFORE any splitting or formatting; a view then renders its piece of the text with the spans that overlap it. A
# secret that runs across lines (a PEM block) is therefore never cut into pieces that each look harmless.
_PEM = re.compile(r"-----BEGIN [A-Z0-9 ]*(?:PRIVATE )?KEY(?: BLOCK)?-----.*?(?:-----END [A-Z0-9 ]*KEY(?: BLOCK)?-----|\Z)", re.S)
_TOKEN_PREFIXES = (
    ("github-pat", r"github_pat_[A-Za-z0-9_]{8,}"),
    ("github", r"ghp_[A-Za-z0-9]{8,}"),
    ("github-oauth", r"gho_[A-Za-z0-9]{8,}"),
    ("openai", r"sk-[A-Za-z0-9_-]{8,}"),
    ("slack", r"xox[a-z]-[A-Za-z0-9-]{8,}"),
    ("aws", r"(?:AKIA|ASIA)[A-Z0-9]{12,}"),
    ("google", r"AIza[0-9A-Za-z_-]{20,}"),
    ("gitlab", r"glpat-[A-Za-z0-9_-]{8,}"),
)
_TOKEN_RX = re.compile("|".join("(?P<%s>(?<![A-Za-z0-9_])%s)" % (k.replace("-", "_"), rx) for k, rx in _TOKEN_PREFIXES))
# Stripe-form secret keys (sk_ / rk_ + live_ / test_), masked as the WHOLE word run - also when joined to a name by "_", as in
# the planted SECRET_OWNER_PASTE_sk_live_6666 of gemini's saved case (THE BAR, FIX 1). The prefix must start the run or follow
# a "_", so an ordinary word such as desk_live_feed is not touched.
_STRIPE_RX = re.compile(r"(?<![A-Za-z0-9_-])(?:[A-Za-z0-9_-]*_)?(?:sk|rk)_(?:live|test)_[A-Za-z0-9_-]+")
# scheme://user:password@host - the whole userinfo (also a long token used as the user alone); the host stays readable.
_URL_AUTH = re.compile(r"(?<![A-Za-z0-9+.-])[A-Za-z][A-Za-z0-9+.-]{1,20}://([^\s/@\"'<>`]+)@")
# a JSON Web Token: three base64url parts joined by dots, the first one a JSON header ("eyJ").
_JWT = re.compile(r"(?<![A-Za-z0-9_-])eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*(?![A-Za-z0-9_-])")
# NAME=value / NAME: value / "NAME": "value" (a quote may close the name: JSON, dicts), an optional Bearer / Basic before the
# value. (the name may not follow "«": an earlier mark «secret:<kind>:<n>» is never read as NAME: value and masked again)
_ASSIGN = re.compile(r"(?<![A-Za-z0-9_.\-«])([A-Za-z_][A-Za-z0-9_.-]{0,80})([\"']?\s*[:=]\s*(?:(?:[Bb]earer|[Bb]asic)\s+)?)"
                     r"(\"[^\"\n]+\"|'[^'\n]+'|[^\s,;\"'`]+)")
_BEARER = re.compile(r"(?<![A-Za-z0-9_])(?:[Bb]earer|BEARER)\s+([A-Za-z0-9._~+/=-]{8,})")
_SECRET_WORDS = ("key", "token", "secret", "password", "passwd", "credential", "credentials", "auth", "authorization")
_HEX_RUN = re.compile(r"(?<![A-Za-z0-9])[0-9a-fA-F]{32,}(?![A-Za-z0-9])")
_B64_RUN = re.compile(r"(?<![A-Za-z0-9+/])[A-Za-z0-9+/]{32,}={0,2}(?![A-Za-z0-9+/=])")
# a base64url run (- and _ inside): masked only when it looks random - upper, lower and digit present and one stretch of at
# least 16 characters between separators - so kebab / snake names (TICKET-S1-..., s1-openitems_check-r2) stay readable.
_B64URL_RUN = re.compile(r"(?<![A-Za-z0-9_+/-])[A-Za-z0-9_-]{32,}={0,2}(?![A-Za-z0-9_+/=-])")
_MARK_RX = re.compile(r"«secret:[a-z0-9-]+:(?:\d+|cont)»")


def _secret_name(name):
    low = name.lower()
    parts = [x for x in re.split(r"[_.\-]", low) if x]
    if any(x in _SECRET_WORDS for x in parts):
        return True
    camel = [x.lower() for x in re.findall(r"[A-Z]?[a-z0-9]+|[A-Z]+(?![a-z])", name)]
    if any(x in _SECRET_WORDS for x in camel):
        return True
    return any(x.endswith(w) for x in parts for w in ("key", "token", "secret", "password", "passwd", "credential", "credentials")
               if x != w and x[: -len(w)] in ("api", "access", "private", "auth", "client", "secret", "session", "bearer", "refresh"))


def _mark(kind, span):
    return "«secret:%s:%d»" % (kind, len(span))


def _b64url_random(v):
    core = v.rstrip("=")
    return (("-" in core or "_" in core) and re.search(r"[A-Z]", core) and re.search(r"[a-z]", core) and re.search(r"[0-9]", core)
            and max(len(x) for x in re.split(r"[-_]", core)) >= 16)


def secret_spans(text):
    """[(start, end, kind)] of the secret-shaped spans of the WHOLE text, sorted, never overlapping (the first rule to claim a
    character keeps it). kind 'keep' = an existing «secret:...» mark: it is printed as it is, never masked again."""
    if not isinstance(text, str) or not text:
        return []
    taken = []

    def take(s, e, kind):
        if e <= s or any(s < te and ts < e for ts, te, _k in taken):
            return
        taken.append((s, e, kind))

    for m in _MARK_RX.finditer(text):
        take(m.start(), m.end(), "keep")
    for m in _PEM.finditer(text):
        take(m.start(), m.end(), "pem")
    for m in _URL_AUTH.finditer(text):
        ui = m.group(1)
        if ":" in ui or len(ui) >= 16:
            take(m.start(1), m.end(1), "url-userinfo")
    for m in _JWT.finditer(text):
        take(m.start(), m.end(), "jwt")
    for m in _TOKEN_RX.finditer(text):
        take(m.start(), m.end(), m.lastgroup.replace("_", "-"))
    for m in _STRIPE_RX.finditer(text):
        take(m.start(), m.end(), "stripe")
    for m in _ASSIGN.finditer(text):
        if not _secret_name(m.group(1)):
            continue
        val = m.group(3)
        q = 1 if val[0] in "\"'" and len(val) >= 2 and val[-1] == val[0] else 0
        take(m.start(3) + q, m.end(3) - q, "assignment")
    for m in _BEARER.finditer(text):
        v = m.group(1)
        if not re.fullmatch(r"[a-z]+", v):                       # "Bearer authentication" is a word, not a token
            take(m.start(1), m.end(1), "bearer")
    for m in _HEX_RUN.finditer(text):
        take(m.start(), m.end(), "hex")
    for m in _B64_RUN.finditer(text):
        v = m.group(0)
        if re.search(r"[0-9]", v) and re.search(r"[A-Za-z]", v):
            take(m.start(), m.end(), "base64")
    for m in _B64URL_RUN.finditer(text):
        if _b64url_random(m.group(0)):
            take(m.start(), m.end(), "base64url")
    return sorted(taken)


def _render(text, a, b, spans):
    """text[a:b] with every secret span that overlaps it replaced: a span that STARTS inside the piece -> its mark; the rest
    of a span that started in an earlier piece -> «secret:<kind>:cont». Nothing of a span is ever printed."""
    out, pos = [], a
    for s, e, kind in spans:
        if e <= pos or s >= b:
            continue
        if s > pos:
            out.append(text[pos:s])
        if kind == "keep":
            out.append(text[max(s, pos):min(e, b)])
        elif s >= a:
            out.append(_mark(kind, text[s:e]))
        else:
            out.append("«secret:%s:cont»" % kind)
        pos = min(e, b)
    out.append(text[pos:b])
    return "".join(out)


def mask_secrets(text):
    """Secret-shaped spans -> «secret:<kind>:<length>» (PEM key blocks, URL userinfo, JWTs, known token prefixes, Stripe-form
    keys as a whole word run, NAME=value / NAME: value / "NAME": "value" with KEY, TOKEN, SECRET, PASSWORD, PASSWD, CREDENTIAL,
    AUTH or AUTHORIZATION in the name, a Bearer token, a run of >= 32 hex / base64 / random base64url characters). Display only;
    the spans are found on the whole text given."""
    if not isinstance(text, str) or not text:
        return text
    return _render(text, 0, len(text), secret_spans(text))


def seat_text(text):
    """THE display boundary (T1): the whole owner text, masked in context. Every printed / seat-visible form of owner text
    is taken from here - never from a piece of the verbatim text masked on its own."""
    return mask_secrets(text or "")


def seat_first_line(text):
    """The first line as views print it: taken from the MASKED whole text, then control characters cleaned."""
    return _clean(first_line(seat_text(text)))


def seat_sections(text):
    """`show`: the sections of the VERBATIM text (the same numbers the checklist names), each rendered with the spans found
    on the whole text - a PEM block across sections prints as its mark, then «secret:pem:cont»."""
    spans, pos, out = secret_spans(text or ""), 0, []
    for n, part in split_sections(text or ""):
        out.append((n, _render(text, pos, pos + len(part), spans)))
        pos += len(part)
    return out


# ------------------------------------------------------------------------------------------------ classification
def label_class(text):
    """'K' | 'M' | 'S' | None - by the first-line label alone (the vocabulary above)."""
    return _label_rule(text)[0]


def _label_rule(text):
    m = LABEL.match(first_line(text))
    if not m:
        return None, ""
    inner = m.group(1).strip()
    for rx, cls, why in _LABEL_RX:
        if rx.search(inner):
            return cls, "label [%s] - %s" % (_cut(inner, 60), why)
    return None, ""


def _ceo_order(text):
    """True when the text is the CEO's order line "[CEO 지시] ..." or a queue digest with such a part. WHO typed it is not decided
    here: classify_ev asks the delivery ledger (CEO A5846: by source, never by the label alone)."""
    first = first_line(text)
    lines = [first]
    if DIGEST_HDR.match(first):
        parts = [ln.lstrip() for ln in PASTE_TAG.sub("\n", text).replace("\r", "\n").split("\n")]
        lines += [DIGEST_PART.sub("", ln, count=1).lstrip() for ln in parts if DIGEST_PART.match(ln)]
    return any(m and re.search(CEO_ORDER, m.group(1).strip()) for m in map(LABEL.match, lines))


def _variants(s):
    return {s, s.strip(), s.rstrip("\n"), s + "\n"}


class LedgerIndex(object):
    """The daemon's delivery-ledger rows (sha256, parent) in a time window, and `typed`: when it first typed to each seat ("" = to any). Read-only.
    Receipt and tombstone rows are not deliveries and are skipped; a damaged row costs itself, never the batch."""

    def __init__(self, paths, t_min=None, t_max=None):
        self.by_sha, self.typed, self.paths = {}, {}, list(paths or ())
        lo = t_min - LEDGER_WINDOW_S if t_min is not None else float("-inf")
        hi = t_max + PREVIEW_WINDOW_S if t_max is not None else float("inf")
        ts_rx, seat_rx = re.compile(rb'"ts_epoch":\s*([0-9.]+)'), re.compile(rb'"surface":\s*"?(?:surface:)?(\w+)')
        for p in self.paths:
            try:
                f = os.fdopen(_open_regular(p, os.O_RDONLY), "rb")      # Y2: a regular file only
            except OSError:
                continue
            name = os.path.basename(p)
            with f:
                for line in f:
                    try:
                        m, n = ts_rx.search(line), seat_rx.search(line)
                        if m and n and self.typed.get(n.group(1).decode(), hi) <= float(m.group(1)) and not lo <= float(m.group(1)) <= hi:
                            continue                                    # outside the window and not its seat's oldest: not worth a parse
                        r = json.loads(line)
                        te = parse_stamp(r.get("ts_epoch")) or parse_stamp(r.get("ts"))
                        if r.get("kind") in ("receipt", "tombstone"):
                            continue
                        for k in ("", norm_surface(r.get("surface"))):
                            self.typed[k] = min(te, self.typed.get(k, te))
                        if not lo <= te <= hi:
                            continue
                        for k in ("sha256", "parent"):
                            if isinstance(r.get(k), str):
                                self.by_sha.setdefault(r[k], []).append((te, norm_surface(r.get("surface")), name))
                    except Exception:
                        continue

    def sha_hit(self, s, ts, surface):
        surface = norm_surface(surface)
        keys = {sha256_text(v) for v in _variants(s)}
        dn = _delivery_normalize(s)                  # Y8: the daemon hashes NORMALISED text (delivery.rs normalize)
        if dn:
            keys.add(sha256_text(dn))
            # the launcher's paste goes out inside the terminal's paste codes and the ledger's hash was taken with them; the owner of
            # those forms is javis_mission too
            keys.update(map(sha256_text, getattr(_sibling("javis_mission"), "_framed_candidates", lambda n: ())(dn)))
        for key in keys:
            for te, surf, name in self.by_sha.get(key, ()):
                if ts is not None and not (ts - LEDGER_WINDOW_S <= te <= ts + PREVIEW_WINDOW_S):
                    continue
                if surface and surf and surf != surface:
                    continue
                return "%s row ts_epoch=%.3f surface=%s" % (name, te, surf or "?")
        return None


def _ledger_rule(text, idx, ts, surface):
    """(rule, evidence) when the daemon typed the WHOLE prompt (each pasted block and the text outside them), else (None, None)."""
    hit = idx.sha_hit(text, ts, surface)
    if hit:
        return "ledger-sha", hit
    blocks = PASTE_BLOCK.findall(text)
    if not blocks:
        return None, None
    outside = PASTE_BLOCK.sub("", text).strip()
    segs = [b for b in blocks if b.strip()] + ([outside] if outside else [])
    evs = []
    for seg in segs:
        hit = idx.sha_hit(seg, ts, surface)
        if hit is None:
            if seg is outside and len(segs) > 1 and BARE.match(norm_text(outside)):
                continue
            return None, None
        evs.append(hit)
    return ("ledger-sha", "; ".join(evs)) if evs else (None, None)


_SHIPPED = {}                                            # pack folder -> sha256 of each directive text it ships


def classify(text, idx=None, ts=None, surface=None):
    """-> (class, rule). class in H K D M S B O. `idx` = LedgerIndex or None (no ledger: the labels decide alone)."""
    cls, rule, _ev = classify_ev(text, idx, ts, surface)
    return cls, rule


def classify_ev(text, idx=None, ts=None, surface=None):
    """-> (class, rule, evidence)."""
    if not isinstance(text, str):
        return "H", "not a text prompt", ""
    t = TASK_NOTE.sub("", text)
    if t != text and not t.strip():
        return "H", "task-notification block(s) only", ""
    s = t.strip()
    if s in HARNESS_EXACT:
        return "H", HARNESS_EXACT[s], ""
    for prefix, why in HARNESS_PREFIXES:
        if s.startswith(prefix):
            return "H", why, ""
    if INTERRUPTED.match(s):
        return "H", "interrupted marker", ""
    if s.startswith(("<command-name>", "<command-message>")):
        m = COMMAND.search(s)
        if m and m.group(1).lower() in HOUSEKEEPING:
            return "H", "housekeeping command /%s" % m.group(1), ""
    basis = t
    if PASTE_BLOCK.search(t):                        # Y8 (gemini 3c): the owner's own words OUTSIDE a paste decide its class
        outside = PASTE_BLOCK.sub("", t).strip()
        if outside and not BARE.match(norm_text(outside)):
            basis = outside
    lc, lrule = _label_rule(basis)
    ceo = _ceo_order(basis) or _ceo_order(t)          # a digest part inside a paste is outside the basis
    if lc == "K" and not ceo:
        return "K", lrule, ""
    # 0156-ORDERTITLE (CEO A7624): a directive is known by its WHOLE text, never by title or size - equal to one this pack ships (the
    # untouched copy in .pristine, in a source tree the file itself; or the version of an update that still waits), or proven by the
    # ledger below. A directive the user edited is his text.
    home = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    if home not in _SHIPPED:
        at = glob.escape(home)
        files = glob.glob(os.path.join(at, ".pristine", "directives", "*.md")) or glob.glob(os.path.join(at, "directives", "*.md"))
        _SHIPPED[home] = set()
        for p in files + glob.glob(os.path.join(at, "directives", "*.md.new")):
            try:
                with os.fdopen(_open_regular(p, os.O_RDONLY), "rb") as f:
                    _SHIPPED[home].add(sha256_text(f.read().decode("utf-8").replace("\r\n", "\n").strip()))
            except (OSError, ValueError):
                continue                                 # unreadable: that text stays an order
    blocks = PASTE_BLOCK.findall(t)
    whole = (blocks[0] if len(blocks) == 1 and not PASTE_BLOCK.sub("", t).strip() else t).replace("\r\n", "\n").strip()
    if whole and sha256_text(whole) in _SHIPPED[home]:
        return "D", "a directive this pack ships, whole", ""
    if idx is not None:
        for cand in ((text, t) if t != text else (text,)):
            rule, ev = _ledger_rule(cand, idx, ts, surface)
            if rule:
                return ("K", "the CEO's order, typed by the daemon (%s)" % rule, ev) if ceo else ("D", rule, ev)
    if ceo:
        return "O", "labelled as the CEO's order, no delivery record: the owner's own line", ""
    # 0156-LABELBLOCK: the daemon writes a line into its ledger before it types it. One that the ledger does not prove, at a seat the daemon
    # had typed to by then, has something else in it: its label does not decide.
    doubt = idx is not None and ts is not None and idx.typed.get(norm_surface(surface), float("inf")) <= ts
    if lc in ("M", "S") and not doubt:
        return lc, lrule, ""
    if ACK_PING.fullmatch(s):
        return "M", "the program's question whether the seat has its rules, whole", ""
    if BARE.match(norm_text(s)):
        return "B", "bare acknowledgement", ""
    return "O", "owner order (whole verbatim text)", ""


# ------------------------------------------------------------------------------------------------ section numbers (reference only)
_SENT_END = re.compile(r"[.!?。](?=[ \t])|[.!?。]$")
_LIST_MARK = re.compile(r"^\s*\(?\d{1,3}[.)]$")


def split_sections(text):
    """-> [(n or None, part)]. Lossless: ''.join(parts) == text. Lines are split on their ends, then on sentence ends
    (. ! ? 。 followed by a blank or the line end). A part that is blank or only a paste tag gets no number; a bare list
    marker ("12.") stays with the sentence it opens. Code never judges what a section means."""
    if not text:
        return []
    pieces = []
    for line in text.splitlines(True):
        body = line.rstrip("\r\n")
        eol = line[len(body):]
        start, cur = 0, []
        for m in _SENT_END.finditer(body):
            end = m.end()
            seg = body[start:end]
            if _LIST_MARK.match(seg if not cur else "".join(cur) + seg) and not cur:
                cur.append(seg)
                start = end
                continue
            cur.append(seg)
            # take the following blanks with this sentence
            j = end
            while j < len(body) and body[j] in " \t":
                j += 1
            cur.append(body[end:j])
            pieces.append("".join(cur))
            cur, start = [], j
        rest = "".join(cur) + body[start:]
        if rest or not pieces or eol:
            pieces.append(rest + eol)
        else:
            pieces[-1] += eol
    out, n = [], 0
    for p in pieces:
        if not p:
            continue
        core = PASTE_TAG.sub("", p).strip()
        if core:
            n += 1
            out.append((n, p))
        else:
            out.append((None, p))
    return out


def section_count(text):
    return sum(1 for n, _p in split_sections(text) if n is not None)


# ------------------------------------------------------------------------------------------------ store primitives
class NotRegular(OSError):
    """A ledger path that is not a regular file (a FIFO, a device, a link): never opened for content - said instead (Y2)."""


def _open_regular(path, flags, mode=0o600):
    """FIX 1 Y2: open only a REGULAR file: O_NOFOLLOW (a link is refused, never followed) and O_NONBLOCK (a FIFO can never
    block the open), then fstat must show a regular file. Raises NotRegular with the reason."""
    try:
        fd = os.open(path, flags | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0), mode)
    except OSError as e:
        if e.errno == errno.ELOOP or (e.errno in (errno.EMLINK, errno.EFTYPE if hasattr(errno, "EFTYPE") else -1)) \
                or os.path.islink(path):
            raise NotRegular(e.errno, "%s is a link (not followed)" % path)
        if e.errno == errno.ENXIO:
            raise NotRegular(e.errno, "%s is a fifo or socket (not opened)" % path)
        raise
    try:
        st = os.fstat(fd)
    except OSError:
        os.close(fd)
        raise
    if not stat.S_ISREG(st.st_mode):
        os.close(fd)
        raise NotRegular(errno.EINVAL, "%s is not a regular file (%s)" % (path, "fifo" if stat.S_ISFIFO(st.st_mode) else
                                                                           "directory" if stat.S_ISDIR(st.st_mode) else "special"))
    return fd


def _read_bytes(path, offset=0, limit=None):
    """-> (bytes, size) from a REGULAR file only (Y2). FileNotFoundError when absent; NotRegular when not regular."""
    fd = _open_regular(path, os.O_RDONLY)
    try:
        size = os.fstat(fd).st_size
        if offset:
            os.lseek(fd, offset, os.SEEK_SET)
        want = max(0, size - offset) if limit is None else max(0, min(limit, size - offset))
        chunks, got = [], 0
        while got < want:
            b = os.read(fd, min(1024 * 1024, want - got))
            if not b:
                break
            chunks.append(b)
            got += len(b)
        return b"".join(chunks), size
    finally:
        os.close(fd)


def _append_line(path, obj):
    """Append one JSON line; returns the line's bytes. R-50: a torn last line (a cut writer left no newline) is closed with a
    newline first, so the new line stands on its own instead of merging into the damaged one (both were lost before); the
    torn bytes stay in the file as a damaged line, the returned bytes are only the new line."""
    data = (json.dumps(obj, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8", "surrogatepass")
    fd = _open_regular(path, os.O_RDWR | os.O_APPEND | os.O_CREAT)
    try:
        # the last byte, read on this same descriptor with lseek + read (portable: no os.pread on Windows Python);
        # O_APPEND puts the write at the end whatever the read offset is
        size = os.fstat(fd).st_size
        torn = False
        if size > 0:
            os.lseek(fd, size - 1, os.SEEK_SET)
            torn = os.read(fd, 1) != b"\n"
        view = memoryview((b"\n" if torn else b"") + data)
        while view:
            n = os.write(fd, view)
            view = view[n:]
    finally:
        os.close(fd)
    return data


def _write_atomic(path, data):
    d = os.path.dirname(path)
    fd, tmp = tempfile.mkstemp(dir=d, prefix=".tmp-", suffix=".part")
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.remove(tmp)
        except OSError:
            pass
        raise


def _read_json(path, default):
    """A JSON file of the store; `default` when absent or not JSON. A path that is not a regular file RAISES NotRegular (Y2):
    a FIFO or a link in the store is reported, never silently replaced."""
    try:
        raw, _size = _read_bytes(path)
    except FileNotFoundError:
        return default
    try:
        v = json.loads(raw.decode("utf-8", "replace"))
    except ValueError:
        return default
    return v if isinstance(v, type(default)) else default


def _read_jsonl(path, problems=None):
    """JSON lines of a store file; a line that is not JSON is skipped. U2: with a `problems` list, each skipped COMPLETE line is
    named there - a last line without its newline is a write in progress (the appender writes one line per call), not damage."""
    try:
        raw, _size = _read_bytes(path)
    except FileNotFoundError:
        return []
    out = []
    parts = raw.decode("utf-8", "replace").split("\n")
    for i, ln in enumerate(parts):
        if ln.strip():
            try:
                out.append(json.loads(ln))
            except ValueError:
                if problems is not None and i < len(parts) - 1:
                    problems.append("%s line %d is not JSON" % (os.path.basename(path), i + 1))
                continue
    return out


def store_problem(sd, subs=(), create=False):
    """FIX 1 Y2: the ledger folder and its sub-folders must be REAL directories (a link is never followed - codex M2 / gemini 1,
    the outside-write cases). -> None when safe, else the reason. `create` makes a missing folder (0700)."""
    for d in (sd,) + tuple(os.path.join(sd, s) for s in subs):
        try:
            st = os.lstat(d)
        except FileNotFoundError:
            if not create:
                continue
            try:
                os.makedirs(d, mode=0o700, exist_ok=True)
                st = os.lstat(d)
            except OSError as e:
                return "cannot create %s (%s)" % (d, e.strerror or e)
        except OSError as e:
            return "cannot read %s (%s)" % (d, e.strerror or e)
        if stat.S_ISLNK(st.st_mode):
            return "%s is a link (not followed)" % d
        if not stat.S_ISDIR(st.st_mode):
            return "%s is not a directory" % d
    return None


def _ensure_store(sd, subs=()):
    """The store folders: real directories (Y2), 0700 (Y1: the ledger holds the owner's verbatim words)."""
    why = store_problem(sd, subs, create=True)
    if why:
        raise NotRegular(errno.EINVAL, why)
    for d in (sd,) + tuple(os.path.join(sd, s) for s in subs):
        os.chmod(d, 0o700)


def _ensure_meta(sd, now):
    p = os.path.join(sd, "store.json")
    meta = _read_json(p, {})
    if isinstance(meta.get("created_at"), (int, float)):
        return meta
    meta = {"v": 1, "created_at": float(now), "note": "open-order ledger (javis_open_orders.py); lane state, never shipped"}
    try:
        fd = _open_regular(p, os.O_WRONLY | os.O_CREAT | os.O_EXCL)
    except FileExistsError:
        got = _read_json(p, {})
        return got if isinstance(got.get("created_at"), (int, float)) else meta
    with os.fdopen(fd, "wb") as f:
        f.write(json.dumps(meta, ensure_ascii=False).encode("utf-8"))
    return meta


class StoreLock(object):
    """An O_EXCL lock file. A lock older than LOCK_STALE_S (file time) is broken. No fcntl - the same on Windows."""

    def __init__(self, sd):
        self.path = os.path.join(sd, ".lock")
        self.held = False

    def acquire(self, wait):
        deadline = time.time() + max(0.0, wait)
        broke = False
        while True:
            try:
                fd = os.open(self.path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
                             | getattr(os, "O_BINARY", 0), 0o600)
            except FileExistsError:
                try:
                    age = time.time() - os.lstat(self.path).st_mtime
                except OSError:
                    age = 0
                if age > LOCK_STALE_S and not broke:
                    broke = True
                    try:
                        os.remove(self.path)
                    except OSError:
                        pass
                    continue
                if time.time() >= deadline:
                    return False
                time.sleep(LOCK_POLL_S)
                continue
            except OSError:
                return False
            with os.fdopen(fd, "wb") as f:
                f.write(json.dumps({"pid": os.getpid(), "ts": time.time()}).encode("utf-8"))
            self.held = True
            return True

    def release(self):
        if self.held:
            self.held = False
            try:
                os.remove(self.path)
            except OSError:
                pass


# ------------------------------------------------------------------------------------------------ events (sha-chained)
def _events_path(sd):
    return os.path.join(sd, "events.jsonl")


def _head_path(sd):
    return os.path.join(sd, "events.head")


def _last_line_sha(path):
    try:
        fd = _open_regular(path, os.O_RDONLY)
    except FileNotFoundError:
        return GENESIS
    try:
        size = os.fstat(fd).st_size
        back = min(size, 1024 * 1024)
        os.lseek(fd, size - back, os.SEEK_SET)
        tail = os.read(fd, back).rstrip(b"\n").split(b"\n")[-1]
    finally:
        os.close(fd)
    return hashlib.sha256(tail).hexdigest() if tail else GENESIS


def _append_event(sd, ev):
    hp = _head_path(sd)
    try:
        prev = _read_bytes(hp)[0].decode("ascii", "replace").strip()
    except FileNotFoundError:
        prev = _last_line_sha(_events_path(sd))
    if not re.match(r"^[0-9a-f]{64}$", prev or ""):
        prev = _last_line_sha(_events_path(sd))
    ev = dict(ev, prev=prev)
    data = _append_line(_events_path(sd), ev)
    _write_atomic(hp, hashlib.sha256(data.rstrip(b"\n")).hexdigest().encode("ascii"))
    return ev


def verify_chain(pack):
    sd = store_dir(pack)
    events_path = _events_path(sd)
    head_path = _head_path(sd)

    def read_optional(path, limit=None):
        try:
            return _read_bytes(path, limit=limit)[0]
        except FileNotFoundError:
            return None
        except OSError as exc:
            raise OSError("%s unavailable: %s" % (os.path.basename(path), exc)) from exc

    def events_changed(events):
        # One extra byte detects growth without reading a newly enlarged ledger in full.
        return read_optional(events_path, limit=len(events or b"") + 1) != events

    def boundary_changed(events, head):
        return events_changed(events) or read_optional(head_path) != head

    retry = "ledger boundary changed during verify; retry"
    try:
        raw_all = read_optional(events_path)
        if raw_all is None or not raw_all.strip(b"\n"):
            raw_head = read_optional(head_path)
            # The first append writes events.jsonl before publishing events.head.
            if boundary_changed(raw_all, raw_head):
                return False, retry
            if raw_head is not None:
                head = raw_head.strip()
                if not re.fullmatch(rb"[0-9a-f]{64}", head):
                    return False, "events.head unavailable: expected a SHA-256 digest"
                if head != GENESIS.encode("ascii"):
                    return False, "LOSS: events.head records history but events.jsonl has no events"
            return True, "no events" if raw_all is None else "0 events, chain intact"
        if not raw_all.endswith(b"\n"):
            raw_head = read_optional(head_path)
            if boundary_changed(raw_all, raw_head):
                return False, retry
            if raw_head is not None:
                tail = raw_all[raw_all.rfind(b"\n") + 1:]
                if raw_head.strip() == hashlib.sha256(tail).hexdigest().encode("ascii"):
                    return False, "events.jsonl damaged: final record is missing terminating LF"
            return False, ("events.jsonl unconfirmed: final record is missing terminating LF. "
                           "Please retry after the writer finishes.")

        prev = GENESIS
        n = 0
        for line in raw_all.split(b"\n"):
            if not line:
                continue
            n += 1
            try:
                ev = json.loads(line)
            except ValueError:
                return False, "event %d is not JSON" % n
            if not isinstance(ev, dict):
                return False, "event %d is not a JSON object" % n
            if ev.get("prev") != prev:
                return False, "event %d does not follow event %d (chain broken)" % (n, n - 1)
            prev = hashlib.sha256(line).hexdigest()

        raw_head = read_optional(head_path)
        if raw_head is None or raw_head.decode("ascii", "replace").strip() != prev:
            if boundary_changed(raw_all, raw_head):
                return False, retry
            return False, "the last event does not match events.head (rewritten or cut)"
        return True, "%d events, chain intact" % n
    except OSError as exc:
        return False, str(exc)


# ------------------------------------------------------------------------------------------------ state
def _load_events(sd, problems=None):
    return _read_jsonl(_events_path(sd), problems)


def orders(pack, problems=None):
    """-> {oid: {...}} every order with its current state (open | claimed | deferred | closed).
    U2: `problems` = a list -> read STRICTLY for a summary: an orders folder that exists but cannot be listed RAISES (it is
    unreadable, never 'no orders'), and damage that would make the counts low is named in the list (an event line that is not
    JSON, an order file that is not an order, an order event without its order file). An order file whose event is not written
    yet is NOT damage: ingest writes the file first, then the event. Without the list nothing changes for the other callers."""
    sd = store_dir(pack)
    od = os.path.join(sd, "orders")
    # U2 (G-R1 case 1): the event log is read BEFORE the folder is listed. Ingest writes an order file, then its event; so every
    # event read here has its file in the listing below, and a write landing between the two reads is never 'an event without
    # its order file' (measured live as 208 false 'damaged' reads of 767 when the folder was listed first). Same result for a
    # ledger at rest.
    events = _load_events(sd, problems)
    base = {}
    try:
        names = sorted(os.listdir(od))
    except FileNotFoundError:
        names = []
    except OSError:
        if problems is not None:
            raise
        names = []
    for name in names:
        if not name.endswith(".json"):
            continue
        o = _read_json(os.path.join(od, name), {})
        if o.get("oid"):
            base[o["oid"]] = o
        elif problems is not None:
            problems.append("orders/%s is not a readable order" % name)
    out = {}
    for ev in events:
        oid = ev.get("oid")
        if oid not in base:
            if problems is not None and ev.get("kind") == "order":
                problems.append("order event %s has no order file" % oid)
            continue
        k = ev.get("kind")
        if k == "order":
            o = dict(base[oid])
            o.update(state="open", rids={ev.get("rid")}, claim=None, close=None)
            out[oid] = o
            continue
        o = out.get(oid)
        if o is None:
            continue
        if k == "again":
            o["rids"].add(ev.get("rid"))
        elif k == "claim":
            o["state"] = "claimed"
            o["claim"] = {"by": ev.get("by"), "evidence": ev.get("evidence"), "ts": ev.get("ts")}
        elif k == "close":
            o["state"] = "deferred" if ev.get("close_kind") == "deferred" else "closed"
            o["close"] = {x: ev.get(x) for x in ("close_kind", "by", "evidence", "artifact", "reason", "release", "dup_of", "ts", "missing", "missing_check")}
        elif k == "reopen":
            o["state"] = "open"
            o["claim"] = None
            o["close"] = None
    for oid, o in out.items():
        o["received"] = len(o.pop("rids"))
        o["checklist"] = _checklist_counts(sd, oid)
        o["first_line"] = first_line(o.get("text", ""))
        if o.get("cls") == "K":       # CEO A5846: open here until the origin is PROVEN (its row and the sender); nothing proves it yet
            o["origin"] = "not found"
    return out


# ------------------------------------------------------------------------------------------------ door 1: capture
def capture(pack, payload, env=None, now=None):
    """Append one spool line (the verbatim prompt). Never raises; True when written."""
    try:
        prompt = payload.get("prompt") if isinstance(payload, dict) else None
        if not isinstance(prompt, str):
            return False
        env = os.environ if env is None else env
        t = time.time() if now is None else float(now)
        sd = store_dir(pack)
        _ensure_store(sd)
        _ensure_meta(sd, t)
        rec = {"v": 1, "ts": t, "door": "hook",
               "surface": norm_surface(env.get("CYS_SURFACE_ID") or env.get("AITERM_SURFACE_ID") or ""),
               "role": env.get("CYS_ROLE") or "", "session_id": str(payload.get("session_id") or ""),
               "transcript_path": str(payload.get("transcript_path") or ""), "prompt": prompt,
               "prompt_id": str(payload.get("prompt_id") or "")}                 # T4: the submission's identity
        _append_line(os.path.join(sd, SPOOL), rec)
        return True
    except Exception:
        return False


# ------------------------------------------------------------------------------------------------ door 2: the seat list + sweep
def seats_from_status(status):
    """`cys status --json` -> [{role, surface, agent, session_file, session_id}] for every surface that names a session file."""
    out = []
    for s in (status or {}).get("surfaces") or []:
        if not isinstance(s, dict):
            continue
        usage = s.get("usage") or {}
        out.append({"role": s.get("role") or "", "surface": norm_surface(s.get("surface_ref") or s.get("surface_id")),
                    "agent": s.get("agent") or "", "session_file": usage.get("session_file") or "",
                    "session_id": s.get("registered_session_id") or ""})
    return out


def _socket(pack):
    sock = os.environ.get("CYS_SOCKET")
    if sock:
        return sock, None
    if os.path.normpath(pack) == os.path.normpath(os.path.join(os.path.expanduser("~"), ".cys", "pack")):
        return None, None
    return None, "no CYS_SOCKET for lane %s - the seat list is not asked" % lane_name(pack)


def status_seats(pack, status_file=None, timeout=None):
    """-> (seats or None, reason). `timeout` clamps the daemon call to what the caller's deadline leaves (Y2)."""
    if status_file is not None:
        st = _read_json(status_file, {})
        if not st:
            return None, "status file %s unreadable" % status_file
        return seats_from_status(st), "status file"
    sock, why = _socket(pack)
    if why:
        return None, why
    cys = os.environ.get("CYS_BIN") or shutil.which("cys")
    if not cys:
        return None, "no cys binary on PATH"
    argv = [cys] + (["--socket", sock] if sock else []) + ["status", "--json"]
    try:
        limit = STATUS_TIMEOUT_S if timeout is None else max(0.1, min(STATUS_TIMEOUT_S, timeout))
        p = subprocess.run(argv, capture_output=True, timeout=limit)
    except (OSError, subprocess.SubprocessError) as e:
        return None, "cys status failed: %s" % type(e).__name__
    if p.returncode != 0:
        return None, "cys status rc %d" % p.returncode
    try:
        return seats_from_status(json.loads(p.stdout.decode("utf-8", "replace"))), "cys status"
    except ValueError:
        return None, "cys status printed no JSON"


_USER_ROW = re.compile(rb'"type":\s*"user"|queued_command')


def _sweep_file(path, off, epoch, seat):
    """-> (records, new_off, note). Reads complete lines only, at most SWEEP_READ_CAP bytes from `off`."""
    try:
        size = os.lstat(path).st_size
    except OSError:
        return [], off, "unreadable"
    if size < off:
        off = 0
    if size == off:
        return [], off, "no new bytes"
    try:
        data, size = _read_bytes(path, off, SWEEP_READ_CAP)              # Y2: a regular file only, never a FIFO
    except NotRegular:
        return [], off, "not a regular file"
    except OSError:
        return [], off, "unreadable"
    cut = data.rfind(b"\n")
    if cut < 0:
        if off + len(data) >= size:
            return [], off, "partial line"                              # the last line is still being written
        nxt = _next_line_end(path, off + len(data), size)
        if nxt is None:
            return [], off, "partial line"
        # Y3: a COMPLETE row longer than the read cap (a big tool output, an image) - skipped as a line, never a stuck cursor
        return [], nxt, "skipped oversized row: %d bytes at %s@%d" % (nxt - off, os.path.basename(path), off)
    data = data[:cut + 1]
    recs = []
    pos = off
    for raw in data.split(b"\n")[:-1]:
        line_off = pos
        pos += len(raw) + 1
        src = "%s@%d" % (os.path.basename(path), line_off)
        got = _decode_row(raw)                       # Y4: every row gets an explicit disposition
        if got is None:
            continue
        if got[0] == "bad":
            recs.append({"bad": got[1], "src": src, "door": "sweep", "surface": seat["surface"], "role": seat["role"]})
            continue
        _kind, text, door, ts, r = got
        if ts < epoch:
            continue
        recs.append({"v": 1, "ts": ts, "door": door, "surface": seat["surface"], "role": seat["role"],
                     "session_id": str(r.get("sessionId") or seat.get("session_id") or os.path.basename(path)[:-6]),
                     "row_uuid": str(r.get("uuid") or ""), "prompt": text, "src": src,
                     "prompt_id": str(r.get("promptId") or "")})                # T4: = the hook input's prompt_id
    return recs, off + len(data), "read"


def _content_text(c):
    """A user message's content -> (text, reason). text "" with reason None = a tool result (not the owner's). Y4: owner text
    blocks are kept, image blocks become [Image #n] markers, tool_result blocks are not prompts."""
    if isinstance(c, str):
        return c, None
    if isinstance(c, list):
        if any(isinstance(b, dict) and b.get("type") == "tool_result" for b in c):
            return "", None
        texts = [b["text"] for b in c if isinstance(b, dict) and b.get("type") == "text" and isinstance(b.get("text"), str)]
        images = sum(1 for b in c if isinstance(b, dict) and b.get("type") == "image")
        if not texts and not images:
            return None, "list content without a text or image block"
        text = "\n".join(texts)
        if images:
            text += ("\n" if text else "") + " ".join("[Image #%d]" % (i + 1) for i in range(images))
        return text, None
    return None, "content is %s" % type(c).__name__


def _decode_row(raw):
    """One transcript row -> None (not a prompt: assistant, meta, tool result, other types), ("bad", reason) for a row of an
    unexpected shape, or ("prompt", text, door, ts, row)."""
    s = raw.lstrip()
    if not s:
        return None
    if s[:1] != b"{":
        return ("bad", "row is not a JSON object")
    if not _USER_ROW.search(raw):
        return None
    try:
        r = json.loads(raw)
    except ValueError:
        return ("bad", "row is not JSON")
    if not isinstance(r, dict):
        return ("bad", "row is not a JSON object")
    typ = r.get("type")
    if typ == "user":
        if r.get("isMeta"):
            return None
        msg = r.get("message")
        if not isinstance(msg, dict):
            return ("bad", "user row: message is %s, not an object" % type(msg).__name__)
        text, why = _content_text(msg.get("content"))
        door = "typed"
    elif typ == "attachment" and isinstance(r.get("attachment"), dict) and r["attachment"].get("type") == "queued_command":
        text, why = _content_text(r["attachment"].get("prompt"))
        door = "queued"
    else:
        return None
    if text is None:
        return ("bad", "%s row: %s" % (door, why))
    if text == "":
        return None
    ts = parse_stamp(r.get("timestamp"))
    if ts is None:
        return ("bad", "%s row: no readable timestamp" % door)
    return ("prompt", text, door, ts, r)


# ------------------------------------------------------------------------------------------------ ingest
def _rid(rec):
    return hashlib.sha256(("%s|%s|%.6f|%s" % (rec.get("door"), rec.get("session_id"), float(rec.get("ts") or 0),
                                              sha256_text(rec["prompt"]))).encode("utf-8")).hexdigest()[:24]


def _oid(ts, rid, role="", surface=""):
    """Y6: unique per (seat, source event) - the time stamp (sortable) + a hash of role, surface and the record id."""
    return "O-%s-%s" % (datetime.datetime.fromtimestamp(ts, datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ"),
                        sha256_text("%s|%s|%s" % (role, surface, rid))[:10])


def _sibling(name):
    """A pack module beside this one, loaded by path (python -I leaves the script folder off sys.path). None when absent."""
    if name not in _SIBLINGS:
        try:
            import importlib.util
            spec = importlib.util.spec_from_file_location("oo_" + name, os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                                                                    name + ".py"))
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            _SIBLINGS[name] = mod
        except Exception:
            _SIBLINGS[name] = None
    return _SIBLINGS[name]


_SIBLINGS = {}


def _delivery_normalize(s):
    """Y8: javis_mission._normalize_delivery - THE Python mirror of delivery.rs normalize (one owner, no copy here)."""
    m = _sibling("javis_mission")
    try:
        return m._normalize_delivery(s) if m is not None else None
    except Exception:
        return None


def default_ledger_paths(pack):
    """Y8: the lane's delivery ledger (+ its .1) by javis_lane.lane_state_path - CYS_STATE_DIR and the lane key (':' too) of
    the one owner of that name."""
    sock, why = _socket(pack)
    if why:
        return []
    lane = _sibling("javis_lane")
    if lane is not None:
        try:
            cur = lane.lane_state_path("delivery", sock or "")
        except Exception:
            cur = None
    else:
        cur = None
    out = []
    if cur:
        for p in (cur + ".1", cur):
            if os.path.isfile(p) and p not in out:
                out.append(p)
    return out


def _next_line_end(path, start, size):
    """Offset just past the next newline at or after `start`; None when the file ends first (Y3)."""
    pos = start
    while pos < size:
        chunk, _sz = _read_bytes(path, pos, 1024 * 1024)
        if not chunk:
            return None
        i = chunk.find(b"\n")
        if i >= 0:
            return pos + i + 1
        pos += len(chunk)
    return None


def _read_spool(path, off, cap):
    """-> (records, end_off, note). Complete lines only; a complete line longer than `cap` is skipped as a line (Y3)."""
    try:
        data, size = _read_bytes(path, off, cap)                          # Y2: a regular file only (NotRegular raises)
    except FileNotFoundError:
        return [], off, ""
    if size <= off:
        return [], off, ""
    cut = data.rfind(b"\n")
    if cut < 0:
        if off + len(data) >= size:
            return [], off, "partial line"
        nxt = _next_line_end(path, off + len(data), size)
        if nxt is None:
            return [], off, "partial line"
        return [], nxt, "skipped oversized row: %d bytes at %s@%d" % (nxt - off, os.path.basename(path), off)
    out, pos = [], off
    for raw in data[:cut + 1].split(b"\n")[:-1]:
        line_off = pos
        pos += len(raw) + 1
        if not raw.strip():
            continue
        src = "%s@%d" % (os.path.basename(path), line_off)
        try:
            r = json.loads(raw)
        except ValueError:
            out.append({"bad": "spool row is not JSON", "src": src, "door": "hook"})
            continue
        if not isinstance(r, dict):
            out.append({"bad": "spool row is not a JSON object", "src": src, "door": "hook"})
        elif not isinstance(r.get("prompt"), str):
            out.append({"bad": "spool row: prompt is %s" % type(r.get("prompt")).__name__, "src": src, "door": "hook"})
        elif not isinstance(r.get("ts"), (int, float)) or isinstance(r.get("ts"), bool):
            out.append({"bad": "spool row: no numeric time", "src": src, "door": "hook"})
        else:
            out.append(r)
    return out, off + cut + 1, "read"


def ingest(pack, budget=2.0, now=None, ledger_paths=None, seats=None, status_file=None, sweep_note=None):
    """Classify what both doors brought since the last ingest; write verdicts, orders and events. Bounded; never raises
    out (state 'error' with a detail instead). `seats`: None = ask the daemon (or `status_file`); [] = no sweep."""
    t_wall = time.time()
    now = t_wall if now is None else float(now)
    res = {"state": "ok", "records": 0, "orders": 0, "again": 0, "dup": 0, "classes": {}, "sweep": {}}
    sd = store_dir(pack)
    try:
        _ensure_store(sd, ("orders",))
    except OSError as e:
        res.update(state="error", detail="store not writable: %s" % e)
        return res
    lock = StoreLock(sd)
    if not lock.acquire(min(1.0, max(0.0, budget) * 0.5)):
        res["state"] = "locked"
        return res
    try:
        res = _ingest_locked(pack, sd, budget, t_wall, now, ledger_paths, seats, status_file, res)
        if sweep_note and not res["sweep"].get("seats"):
            res["sweep"]["skipped"] = sweep_note
        return res
    except Exception as e:                       # the hook path never breaks a session
        res.update(state="error", detail="%s: %s" % (type(e).__name__, e))
        return res
    finally:
        lock.release()


def _ingest_locked(pack, sd, budget, t_wall, now, ledger_paths, seats, status_file, res):
    meta = _ensure_meta(sd, now)
    epoch = float(meta["created_at"])
    cpath = os.path.join(sd, "cursor.json")
    cur = _read_json(cpath, {})
    spool_off = int(cur.get("spool_off") or 0)
    old_off = cur.get("old_off")
    files = dict(cur.get("files") or {})
    seen_doc = _read_json(os.path.join(sd, "seen.json"), {})
    seen = dict(seen_doc.get("keys") or {})          # dedupe key -> [[ts, rid], ...]
    rids = dict(seen_doc.get("rids") or {})          # rid -> ts (records already handled)
    # T3 (codex r2 R2-M3): records whose STORAGE failed last time - a recovery intent written to seen.json before the cursor
    # moved - are tried again first. Only a well-formed record is ever kept here.
    recs = [r for r in (seen_doc.get("retry") or []) if isinstance(r, dict) and isinstance(r.get("prompt"), str)
            and isinstance(r.get("ts"), (int, float)) and not isinstance(r.get("ts"), bool) and "bad" not in r]
    retry_out, storage_err = [], None
    # 1 the old spool's tail (a line appended to it after the rotation)
    oldp = os.path.join(sd, SPOOL_OLD)
    skips = []

    def drain_spool(path, off):
        while True:                                   # Y3: read to the end (or the budget), past oversized rows
            got, new, note = _read_spool(path, off, SPOOL_BATCH_BYTES)
            recs.extend(got)
            if note.startswith("skipped oversized row"):
                skips.append(("hook", "", "", note))
            if new == off or time.time() - t_wall > budget:
                return new
            off = new

    if isinstance(old_off, int) and os.path.isfile(oldp):
        old_off = drain_spool(oldp, old_off)
    # 2 the spool (door 1)
    sp = os.path.join(sd, SPOOL)
    spool_off = drain_spool(sp, spool_off)
    # 3 the sweep (door 2)
    if seats is None:
        seats, why = status_seats(pack, status_file)
        if seats is None:
            res["sweep"] = {"skipped": why}
    surf_role = {}
    sid_seat = {}
    if seats is not None:
        n_seats, n_rows = 0, 0
        for seat in seats:
            if seat.get("surface"):
                surf_role[norm_surface(seat["surface"])] = seat.get("role") or ""
            if seat.get("agent") != "claude" or not seat.get("session_file"):
                continue
            if time.time() - t_wall > budget:
                res["sweep"]["deadline"] = "budget spent before %s" % seat.get("role")
                break
            n_seats += 1
            path = seat["session_file"]
            off = int(files.get(path) or 0)
            while True:                               # Y3: the sweep reads each session file to its end within the budget
                got, new, note = _sweep_file(path, off, epoch, seat)
                n_rows += len(got)
                recs.extend(got)
                if note.startswith("skipped oversized row"):
                    skips.append(("sweep", seat.get("role") or "", norm_surface(seat.get("surface")), note))
                if new == off or time.time() - t_wall > budget:
                    off = new
                    break
                off = new
            files[path] = off
            if seat.get("session_id"):
                sid_seat[seat["session_id"]] = seat
        res["sweep"].update(seats=n_seats, rows=n_rows)
    # T2 (codex r2 R2-M2): malformed records are split off FIRST - only validated prompt records feed the time window and
    # the delivery-ledger index; a BAD row has no time and is recorded once below, never a blocked ingest.
    bads = [r for r in recs if "bad" in r]
    recs = [r for r in recs if "bad" not in r]
    recs.sort(key=lambda r: float(r["ts"]))
    # classify
    idx = None
    if recs:
        paths = default_ledger_paths(pack) if ledger_paths is None else ledger_paths
        if paths:
            tss = [float(r["ts"]) for r in recs]
            idx = LedgerIndex(paths, min(tss), max(tss))
    state = orders(pack)
    # Y7 (codex M7): an order file without its order event - an interrupted write - is completed here, once; the order is
    # visible only from that event on. A temp file of an interrupted write older than an hour is removed.
    try:
        names = sorted(os.listdir(os.path.join(sd, "orders")))
    except OSError:
        names = []
    for name in names:
        full = os.path.join(sd, "orders", name)
        if name.startswith(".tmp-") and name.endswith(".part"):
            try:
                if time.time() - os.lstat(full).st_mtime > 3600:
                    os.remove(full)
            except OSError:
                pass
            continue
        oid = name[:-5] if name.endswith(".json") else None
        if not oid or oid in state:
            continue
        o = _read_json(full, {})
        if o.get("oid") != oid:
            continue
        _append_event(sd, {"kind": "order", "oid": oid, "rid": o.get("rid"), "ts": now, "cls": o.get("cls"), "reconciled": True})
        res["reconciled"] = res.get("reconciled", 0) + 1
    if res.get("reconciled"):
        state = orders(pack)
    open_by_key = {}
    for oid, o in state.items():
        if o["state"] == "open":                    # T4: a deferred / claimed / closed order takes no 'again' - a NEW order
            open_by_key[(o.get("role") or "surface:%s" % o.get("surface"), o.get("sha256_ident") or o.get("sha256_norm"))] = oid
    logp = os.path.join(sd, "log.jsonl")
    for b in bads:                                 # Y4: a row of an unexpected shape - one record, never a blocked ingest
        _append_line(logp, {"v": 1, "ts": now, "at": iso_utc(now), "door": b.get("door"), "role": b.get("role") or "",
                            "surface": norm_surface(b.get("surface")), "cls": "BAD", "rule": "row of an unexpected shape skipped",
                            "evidence": "%s at %s" % (b["bad"], b.get("src")), "first_line": ""})
        res["classes"]["BAD"] = res["classes"].get("BAD", 0) + 1
    for door, srole, ssurf, note in skips:        # Y3: one record per skipped oversized row
        _append_line(logp, {"v": 1, "ts": now, "at": iso_utc(now), "door": door, "role": srole, "surface": ssurf, "cls": "SKIP",
                            "rule": "skipped oversized row", "evidence": note, "first_line": ""})
        res["classes"]["SKIP"] = res["classes"].get("SKIP", 0) + 1
    for rec in recs:
        rid, mine, mate = None, None, None
        try:
            rid = _rid(rec)
            if rid in rids:
                continue
            ts = float(rec["ts"])
            text = rec["prompt"]
            surface = norm_surface(rec.get("surface"))
            role = surf_role.get(surface) or rec.get("role") or ""     # Y6 (gemini): the daemon's live role over a stale env
            if not role and rec.get("session_id") in sid_seat:
                role = sid_seat[rec["session_id"]].get("role") or ""
            nsha = sha256_text(norm_text(text))
            ident = ident_sha(text)                  # Y5: identity = the exact text (outer blanks / NBSP aside), no collapsing
            pkey = pair_key(rec)
            group = "hook" if rec.get("door") == "hook" else "sweep"
            rids[rid] = now
            # T4: a DUP is ONLY the same event (session + prompt id) seen through the OTHER door - one hook record pairs with
            # one transcript row, whatever became of its order. No id = no pairing: a closed order's receipt never consumes
            # a later submission; an OPEN order with the same text takes the second receipt as 'again'.
            if pkey is not None:
                entries = seen.setdefault(pkey, [])
                mate = next((x for x in entries if len(x) >= 4 and x[2] != group and not x[3]), None)
                if mate is not None:
                    mate[3] = True
                mine = [ts, rid, group, mate is not None]
                entries.append(mine)
            dup = [mate] if mate is not None else []
            row = {"v": 1, "rid": rid, "ts": ts, "at": iso_utc(ts), "door": rec.get("door"), "role": role, "surface": surface,
                   "session_id": rec.get("session_id") or "", "sha256": sha256_text(text), "chars": len(text),
                   "first_line": _cut(seat_first_line(text), LOG_FIRST_CAP)}
            if rec.get("src"):
                row["src"] = rec["src"]
            res["records"] += 1
            if dup:
                row.update(cls="DUP", rule="the same prompt from the other door (rid %s)" % dup[0][1], evidence="")
                _append_line(logp, row)
                res["dup"] += 1
                continue
            cls, rule, ev = classify_ev(text, idx, ts, surface)
            row.update(cls=cls, rule=rule, evidence=ev or (rule if cls != "O" else ""))
            if cls == "H":                     # Y1: a harness row (tool / shell echo) leaves no text in the ledger
                row["first_line"] = ""
            res["classes"][cls] = res["classes"].get(cls, 0) + 1
            if cls in ("O", "K"):
                key = (role or "surface:%s" % surface, ident)
                if key in open_by_key:
                    oid = open_by_key[key]
                    row["oid"] = oid
                    row["again"] = True
                    _append_event(sd, {"kind": "again", "oid": oid, "rid": rid, "ts": now})
                    res["again"] += 1
                else:
                    tsha = sha256_text(text)
                    base_oid = _oid(ts, rid, role, surface)
                    oid, n_try, created = base_oid, 1, None
                    while created is None:               # Y6: a taken id is VERIFIED - same record = done, other = next id
                        opath = os.path.join(sd, "orders", oid + ".json")
                        if not os.path.lexists(opath):
                            created = True
                        elif _read_json(opath, {}).get("rid") == rid:
                            created = False
                        else:
                            n_try += 1
                            oid = "%s-%d" % (base_oid, n_try)
                    row["oid"] = oid
                    if created:
                        order = {"v": 1, "oid": oid, "cls": cls, "text": text, "sha256": tsha, "sha256_norm": nsha, "sha256_ident": ident,
                                 "chars": len(text), "at": ts, "at_iso": iso_utc(ts), "door": rec.get("door"), "role": role,
                                 "surface": surface, "session_id": rec.get("session_id") or "", "rule": rule, "rid": rid,
                                 "lane": lane_name(pack)}
                        if cls == "O" and idx is not None and LABEL.match(first_line(text)):
                            # 0156-ORDERLINE: his words are the lines without which the ledger proves the rest (behind it, or up to 8 within)
                            ln = text.split("\n")
                            runs = [(i, len(ln)) for i in range(min(len(ln) - 1, 64), 0, -1)]
                            runs += [(i, i + w) for w in range(1, 9) for i in range(1, len(ln) - w if len(ln) <= 64 and len(text) < 20000 else 0)]
                            order["own_at"] = next((len("\n".join(ln[:i])) + 1 for i, j in runs
                                                    if _ledger_rule("\n".join(ln[:i] + ln[j:]), idx, ts, surface)[0]), 0)
                        _write_atomic(opath, json.dumps(order, ensure_ascii=False, sort_keys=True).encode("utf-8", "surrogatepass"))
                        _append_event(sd, {"kind": "order", "oid": oid, "rid": rid, "ts": now, "cls": cls})
                        res["orders"] += 1
                    open_by_key[key] = oid
            _append_line(logp, row)
        except OSError as e:     # T3: a STORAGE failure is not BAD data - the record is undone here and kept to retry
            if rid is not None:
                rids.pop(rid, None)
                for lst in seen.values():
                    if mine is not None and mine in lst:
                        lst.remove(mine)
            if mate is not None:
                mate[3] = False
            retry_out.append(rec)
            storage_err = e
        except Exception as e:  # noqa: BLE001 - Y4: one record that cannot be handled never blocks the others
            _append_line(logp, {"v": 1, "ts": now, "at": iso_utc(now), "door": rec.get("door"),
                                "role": rec.get("role") or "", "surface": norm_surface(rec.get("surface")), "cls": "BAD",
                                "rule": "record not handled", "evidence": "%s: %s at %s" % (type(e).__name__, e, rec.get("src")),
                                "first_line": ""})
            res["classes"]["BAD"] = res["classes"].get("BAD", 0) + 1

    # rotation: only a spool read to its end; the old file first read to its end
    try:
        size = os.path.getsize(sp)
    except OSError:
        size = 0
    old_done = (not os.path.isfile(oldp)) or (isinstance(old_off, int) and old_off >= os.path.getsize(oldp))
    if size and spool_off >= size and size > SPOOL_ROTATE_BYTES and old_done:
        os.replace(sp, oldp)
        old_off, spool_off = spool_off, 0
    # prune and save
    horizon = now - SEEN_KEEP_S
    seen = {k: [x for x in v if float(x[0]) >= horizon] for k, v in seen.items()}
    seen = {k: v for k, v in seen.items() if v}
    rids = {k: v for k, v in rids.items() if float(v) >= horizon}
    # T3: the recovery intent (retry) is in seen.json, written BEFORE the cursor - a failed write of either one leaves the
    # cursor where it was, so nothing read in this ingest is lost
    _write_atomic(os.path.join(sd, "seen.json"), json.dumps({"keys": seen, "rids": rids, "retry": retry_out},
                                                            ensure_ascii=False).encode("utf-8", "surrogatepass"))
    _write_atomic(cpath, json.dumps({"v": 1, "spool_off": spool_off, "old_off": old_off, "files": files,
                                     "at": now}, ensure_ascii=False).encode("utf-8"))
    if retry_out:
        res.update(state="error", retry=len(retry_out),
                   detail="storage failure (%s) - %d record(s) kept to retry on the next ingest"
                          % (getattr(storage_err, "strerror", None) or type(storage_err).__name__, len(retry_out)))
    return res


# ------------------------------------------------------------------------------------------------ checklists (ruling Q2)
_TASK_LINE = re.compile(r"^\s*-\s*\[( |x|X)\]\s*(.*)$")
_NOT_ORDER_LINE = re.compile(r"^\s*-\s*((?:§\s*\d+(?:\s*[-–~]\s*§?\s*\d+)?\s*[,;/]?\s*)+)\s*not an order:\s*(.*)$")
_REF_GROUP = re.compile(r"^((?:§\s*\d+(?:\s*[-–~]\s*§?\s*\d+)?\s*[,;/]?\s*)+)")
_REF = re.compile(r"§\s*(\d+)(?:\s*[-–~]\s*§?\s*(\d+))?")


def checklist_path(pack, oid):
    return os.path.join(store_dir(pack), "checklists", oid + ".md")


def _refs(group):
    out = set()
    for m in _REF.finditer(group or ""):
        a = int(m.group(1))
        b = int(m.group(2)) if m.group(2) else a
        if b < a:
            a, b = b, a
        if b - a > 10000:
            b = a
        out.update(range(a, b + 1))
    return out


def _parse_checklist(text):
    """-> (task_lines [(ticked, refs)], not_order_refs set)."""
    tasks, not_order = [], set()
    for ln in (text or "").splitlines():
        m = _TASK_LINE.match(ln)
        if m:
            g = _REF_GROUP.match(m.group(2).strip())
            tasks.append((m.group(1) in "xX", _refs(g.group(1)) if g else set()))
            continue
        m = _NOT_ORDER_LINE.match(ln)
        if m and len(m.group(2).strip()) >= MIN_NOT_ORDER_REASON:
            not_order |= _refs(m.group(1))
    return tasks, not_order


def _checklist_counts(sd, oid):
    try:
        tasks, _no = _parse_checklist(_read_bytes(os.path.join(sd, "checklists", oid + ".md"))[0].decode("utf-8", "replace"))
    except OSError:
        return None
    return (sum(1 for t, _r in tasks if t), len(tasks))


def _ranges(nums):
    nums = sorted(nums)
    out, i = [], 0
    while i < len(nums):
        j = i
        while j + 1 < len(nums) and nums[j + 1] == nums[j] + 1:
            j += 1
        out.append("§%d" % nums[i] if i == j else "§%d-§%d" % (nums[i], nums[j]))
        i = j + 1
    return ", ".join(out)


def check(pack, oids=None):
    """Ruling Q2 - existence + section coverage. -> [problem lines]; [] = every listed order is covered."""
    allo = orders(pack)
    if oids:
        todo = [(o, allo.get(o)) for o in oids]
    else:
        todo = [(oid, o) for oid, o in sorted(allo.items()) if o["state"] in ("open", "claimed")]
    probs = []
    for oid, o in todo:
        if o is None:
            probs.append("%s: no such order" % oid)
            continue
        n = section_count(o.get("text", ""))
        path = checklist_path(pack, oid)
        try:
            text = _read_bytes(path)[0].decode("utf-8", "replace")
        except NotRegular as e:
            probs.append("%s: the checklist is not readable: %s" % (oid, e))
            continue
        except OSError:
            probs.append("%s: no checklist at %s - one line per section: '- [ ] §n <work> -> <unit>' or "
                         "'- §n not an order: <reason>' (%d sections)" % (oid, path, n))
            continue
        tasks, not_order = _parse_checklist(text)
        covered = set(not_order)
        for _t, refs in tasks:
            covered |= refs
        if not tasks and not not_order:
            probs.append("%s: the checklist %s has no task line and no 'not an order' line" % (oid, path))
            continue
        missing = set(range(1, n + 1)) - covered
        beyond = {x for x in covered if x > n or x < 1}
        if missing:
            probs.append("%s: sections not covered by the checklist: %s (of %d)" % (oid, _ranges(missing), n))
        if beyond:
            probs.append("%s: the checklist names %s but the order has %d sections" % (oid, _ranges(beyond), n))
    return probs


# ------------------------------------------------------------------------------------------------ verbs
def _with_lock(pack, fn):
    sd = store_dir(pack)
    try:
        _ensure_store(sd)
    except OSError as e:
        return False, "store not writable: %s" % e
    lock = StoreLock(sd)
    if not lock.acquire(2.0):
        return False, "the ledger is busy (lock held) - try again"
    try:
        return fn(sd)
    finally:
        lock.release()


def claim(pack, oid, role, evidence, now=None):
    """Ruling Q3: the seat that received the order (or the head) marks it done-claimed with an evidence pointer."""
    t = time.time() if now is None else float(now)

    def go(sd):
        o = orders(pack).get(oid)
        if o is None:
            return False, "%s: no such order" % oid
        if role != HEAD_ROLE and role != o.get("role"):
            return False, "%s was received by %s - only that seat or the head may claim it" % (oid, o.get("role") or "an unknown seat")
        if o["state"] not in ("open", "claimed"):
            return False, "%s is %s - nothing to claim" % (oid, o["state"])
        if not isinstance(evidence, str) or len(evidence.strip()) < MIN_EVIDENCE:
            return False, "an evidence pointer of at least %d characters is needed (where the head can check the work)" % MIN_EVIDENCE
        _append_event(sd, {"kind": "claim", "oid": oid, "by": role, "evidence": evidence.strip(), "ts": t})
        return True, "%s done-claimed by %s - the head closes it" % (oid, role)
    return _with_lock(pack, go)


def _left_check(pack, o, role, evidence, artifact):
    """0.15.6 row 10-II: the program (`cys refusals done`) judges whether the report names what the record says was left.
    -> (refusal text or None, [what was left], why it did not run or None). Not run = closed as before, and the record says so."""
    try:
        said = [ln.strip() for ln in _read_bytes(checklist_path(pack, o["oid"]))[0].decode("utf-8", "replace").splitlines()
                if (_TASK_LINE.match(ln) or [" ", " "])[1] in "xX"]
        said += [evidence, (o.get("claim") or {}).get("evidence") or ""]
        cys = os.environ.get("CYS_BIN") or shutil.which("cys")
        if not cys:
            return None, [], "not run: no cys binary on PATH"
        ask = {"oid": o["oid"], "by": role, "said": said, "artifact": os.path.abspath(artifact)}
        p = subprocess.run([cys, "refusals", "done"], input=json.dumps(ask).encode("utf-8"), capture_output=True,
                           timeout=STATUS_TIMEOUT_S, env=dict(os.environ, CYS_PACK_DIR=str(pack)))
        ans = json.loads(p.stdout.decode("utf-8", "replace"))
        if p.returncode == 1 and ans["ok"] is False:
            return str(ans["say"]), [], None
        if p.returncode == 0 and ans["ok"] is True:
            return None, [str(x) for x in ans["left"]], "not judged: %s" % ans["not_judged"] if ans.get("not_judged") else None
        return None, [], "not run: cys refusals done rc %d" % p.returncode
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as e:
        return None, [], "not run: %s" % type(e).__name__


def close(pack, oid, role, kind, evidence=None, artifact=None, reason=None, release=None, dup_of=None, now=None):
    t = time.time() if now is None else float(now)

    def go(sd):
        if role != HEAD_ROLE:
            return False, "only the head (role %s) closes an order; a receiving seat claims it (claim)" % HEAD_ROLE
        allo = orders(pack)
        o = allo.get(oid)
        if o is None:
            return False, "%s: no such order" % oid
        if o["state"] == "closed":
            return False, "%s is already closed (reopen first)" % oid
        if kind not in CLOSE_KINDS:
            return False, "kind must be one of %s" % ", ".join(CLOSE_KINDS)
        ev = {"kind": "close", "oid": oid, "close_kind": kind, "by": role, "ts": t}
        if kind == "done":
            probs = check(pack, [oid])
            if probs:
                return False, "done needs a covered checklist: " + "; ".join(probs)
            try:                                       # Y9 / Y2: a regular file only (the last plain open() of the module)
                tasks, _no = _parse_checklist(_read_bytes(checklist_path(pack, oid))[0].decode("utf-8", "replace"))
            except OSError as e:
                return False, "done needs a readable checklist (%s)" % (e.strerror or e)
            if not tasks:
                return False, "done needs at least one task line in the checklist"
            open_n = sum(1 for tk, _r in tasks if not tk)
            if open_n:
                return False, "the checklist has %d unticked task line(s) - done needs every line ticked" % open_n
            if not artifact or not os.path.exists(artifact):
                return False, "done needs an artifact that exists (got %r)" % (artifact,)
            if not evidence or len(evidence.strip()) < MIN_EVIDENCE:
                return False, "done needs evidence of at least %d characters" % MIN_EVIDENCE
            ev.update(artifact=os.path.abspath(artifact), evidence=evidence.strip())
            no, left, why = _left_check(pack, o, role, evidence.strip(), artifact)
            if no:
                return False, no
            if left:
                ev["missing"] = left
            if why:
                ev["missing_check"] = why
        elif kind == "answered":
            if not evidence or len(evidence.strip()) < MIN_EVIDENCE:
                return False, "answered needs evidence of at least %d characters (where the answer is)" % MIN_EVIDENCE
            ev["evidence"] = evidence.strip()
        elif kind == "deferred":
            if not reason or len(reason.strip()) < MIN_REASON or not release or not release.strip():
                return False, "deferred needs a reason (at least %d characters) and a release condition" % MIN_REASON
            ev.update(reason=reason.strip(), release=release.strip())
        elif kind == "not-an-order":
            if not reason or len(reason.strip()) < MIN_REASON:
                return False, "not-an-order needs a reason of at least %d characters" % MIN_REASON
            ev["reason"] = reason.strip()
        elif kind == "duplicate-of":
            if not dup_of or dup_of not in allo or dup_of == oid:
                return False, "duplicate-of needs another existing order (%s not found)" % (dup_of,)
            ev["dup_of"] = dup_of
        _append_event(sd, ev)
        said = "".join("\n  - " + x for x in ev.get("missing", []))
        blind = ev.get("missing_check") or ""
        return True, "%s %s%s" % (oid, "deferred" if kind == "deferred" else "closed (%s)" % kind,
                                  ("\n최종 보고에 「하지 못한 것」으로 그대로 적으세요:" + said if said else "")
                                  + ("\n" + blind[len("not judged: "):] if blind.startswith("not judged: ") else ""))
    return _with_lock(pack, go)


def reopen(pack, oid, role, reason, now=None):
    t = time.time() if now is None else float(now)

    def go(sd):
        if role != HEAD_ROLE:
            return False, "only the head (role %s) reopens an order" % HEAD_ROLE
        o = orders(pack).get(oid)
        if o is None:
            return False, "%s: no such order" % oid
        if o["state"] not in ("closed", "deferred", "claimed"):
            return False, "%s is %s - nothing to reopen" % (oid, o["state"])
        if not reason or len(reason.strip()) < MIN_REASON:
            return False, "reopen needs a reason of at least %d characters" % MIN_REASON
        _append_event(sd, {"kind": "reopen", "oid": oid, "by": role, "reason": reason.strip(), "ts": t})
        return True, "%s reopened" % oid
    return _with_lock(pack, go)


# ------------------------------------------------------------------------------------------------ session start + since
_STATE_ORDER = {"claimed": 0, "open": 1, "deferred": 2}
_STATE_WORD = {"claimed": "CLAIMED", "open": "OPEN", "deferred": "DEFERRED"}


def _view(allo, role):
    listed = [o for o in allo.values() if o["state"] in _STATE_ORDER]
    if role != HEAD_ROLE:
        listed = [o for o in listed if o.get("role") == role]
    listed.sort(key=lambda o: (_STATE_ORDER[o["state"]], o["oid"]))
    return listed


def _disp_first(o):
    """An order's first line as every view prints it (T1): from the whole text masked in context. Behind machine text it is the first
    line of the owner's own words (own_at); where that place is not known, the first line and how many follow."""
    text = o["text"] if isinstance(o.get("text"), str) else (o.get("first_line") or "")
    line = _clean(first_line(_render(text, o.get("own_at") or 0, len(text), secret_spans(text))))
    more = sum(1 for x in PASTE_TAG.sub("\n", text).split("\n") if x.strip()) - 1
    if more < 1 or o.get("own_at") or o.get("cls") != "O" or label_class(text) not in ("M", "S"):
        return line
    return "%s (+ %d line%s)" % (_cut(line, FIRST_LINE_CAP - 16), more, "s"[:more > 1])


def _order_line(o, now, full=False):
    ck = o.get("checklist")
    ckt = "checklist %d/%d" % ck if ck else "no checklist"
    again = " x%d" % o["received"] if o.get("received", 1) > 1 else ""
    fl = _disp_first(o)
    origin = ", origin %s" % o["origin"] if o.get("origin") else ""
    return "%s %s %s %s %s%s%s | %s" % (_STATE_WORD[o["state"]], o["oid"], o.get("role") or "seat?", _age(o["at"], now), ckt,
                                        again, origin, fl if full else _cut(fl, FIRST_LINE_CAP))


def start_text(pack, role, now=None):
    """The session-start list. Head: at most HEAD_BUDGET characters. A worker: its own seat's orders, '' when none."""
    now = time.time() if now is None else float(now)
    lane = lane_name(pack)
    cmd = tool_cmd(pack)
    why = store_problem(store_dir(pack), ("orders",))
    if why:
        return "[OPEN ORDERS] lane %s: ledger not read: %s\n" % (lane, why)
    if not os.path.isdir(store_dir(pack)):
        return ("[OPEN ORDERS] lane %s: no ledger yet - nothing captured. Full list later: %s open\n" % (lane, cmd)
                if role == HEAD_ROLE else "")
    try:
        allo = orders(pack)
    except OSError as e:                         # Y2: a store file that is not a regular file - said, never opened
        return "[OPEN ORDERS] lane %s: ledger not read: %s\n" % (lane, e.strerror or e)
    listed = _view(allo, role)
    n_claimed = sum(1 for o in listed if o["state"] == "claimed")
    n_def = sum(1 for o in listed if o["state"] == "deferred")
    if role == HEAD_ROLE:
        if not listed:
            return "[OPEN ORDERS] lane %s: 0 open. Full list: %s open\n" % (lane, cmd)
        head = ("[OPEN ORDERS] lane %s: %d open, %d done-claimed (close or reopen first), %d deferred. Text: %s show <id>"
                % (lane, len(listed), n_claimed, n_def, cmd))
    else:
        if not listed:
            return ""
        head = ("[OPEN ORDERS] typed at your seat (%s): %d open, %d done-claimed. The head closes; you claim: %s claim <id> "
                "--evidence <where>" % (role, len(listed), n_claimed, cmd))
    lines = [head]
    used = len(head) + 1
    shown = 0
    # the room kept for the '+N more' line is that line's own length (it names the tool by its path, so a fixed number breaks the
    # budget once the pack path is long); len(listed) is the largest N it can carry
    reserve = len("+%d more - full list: %s open" % (len(listed), cmd)) + 1
    for o in listed:
        ln = _order_line(o, now)
        if used + len(ln) + 1 > HEAD_BUDGET - reserve:
            break
        lines.append(ln)
        used += len(ln) + 1
        shown += 1
    more = len(listed) - shown
    if more:
        lines.append("+%d more - full list: %s open" % (more, cmd))
    return "\n".join(lines) + "\n"


def since_rows(pack, role, since):
    """Orders received at/after `since` (epoch) in this role's view, oldest first: {id, at, from, first_line, state}."""
    out = []
    for o in sorted(orders(pack).values(), key=lambda x: (x["at"], x["oid"])):
        if o["at"] < since:
            continue
        if role != HEAD_ROLE and o.get("role") != role:
            continue
        who = "%s at %s" % ("CEO" if o.get("cls") == "K" else "owner", o.get("role") or "seat?")
        out.append({"id": o["oid"], "at": iso_utc(o["at"]), "from": who[:24], "first_line": _disp_first(o),
                    "state": o["state"]})
    return out



# ------------------------------------------------------------------------------------------------ U2: summary for the card and guard
# 0.15.3 U2 (owner defect ledger row 13): a restored seat and the completion guard read the SAME short summary of one role's open
# orders - a count and the few newest heads, never the whole list (a lane holds 1,100+ open items). READ ONLY: no ingest and no
# lock (the owner-orders SessionStart hook ingests at the same start; two ingests would only wait on each other).
SUMMARY_NEWEST = 5        # order heads named by a restore card or the completion guard; the rest is counted
SUMMARY_HEAD_CAP = 120    # characters of one order head in those views
_VIEW_BAD = dict.fromkeys([c for c in range(0x80, 0xa0)] + [0x2028, 0x2029, 0x85], " ")


def _view_text(s, cap):
    """One printable line: control characters (C0, DEL, C1, line/paragraph separators) become spaces, cut to `cap`."""
    return _cut(re.sub(r"\s+", " ", _clean(str(s)).translate(_VIEW_BAD)).strip(), cap)


def open_summary(pack, role, newest=SUMMARY_NEWEST):
    """-> {"state": "ok" | "absent" | "unreadable", "lane", "role", "view", "open", "claimed", "deferred", "newest": [{"id", "t",
    "at", "state", "head"}], "detail", "cmd"}. `newest` = the open and done-claimed orders, newest first (a deferred or closed
    order is not named: it was closed with a recorded kind). The head (role master) sees the lane; any other role sees the orders
    typed at its own seat (the session-start rule). Never raises: a failure is state "unreadable" with the reason."""
    res = {"state": "ok", "lane": lane_name(pack), "role": role or "", "open": 0, "claimed": 0, "deferred": 0, "newest": [],
           "detail": "", "cmd": tool_cmd(pack),
           "view": "the whole lane" if role == HEAD_ROLE else "typed at %s's seat" % (role or "this")}
    try:
        sd = store_dir(pack)
        why = store_problem(sd, ("orders",))
        if why:
            return dict(res, state="unreadable", detail=why)
        if not os.path.isdir(sd):
            return dict(res, state="absent", detail="%s absent" % sd)
        probs = []
        listed = _view(orders(pack, problems=probs), role)
    except Exception as e:  # noqa: BLE001 - said as unreadable, never as 'no open orders'
        return dict(res, state="unreadable", detail=_view_text("%s: %s" % (type(e).__name__, e), 200))
    res["damaged"] = len(probs)
    res["problems"] = [_view_text(x, 160) for x in probs[:3]]
    for o in listed:
        res[o["state"]] += 1
    live = sorted((o for o in listed if o["state"] in ("open", "claimed")), key=lambda o: (o["at"], o["oid"]), reverse=True)
    res["newest"] = [{"id": o["oid"], "t": o["at"], "at": iso_utc(o["at"]), "state": o["state"],
                      "head": _view_text(_disp_first(o), SUMMARY_HEAD_CAP)} for o in live[:max(0, int(newest))]]
    return res


def summary_lines(s, now=None, mark_after=None):
    """The summary as printed lines (restore card and completion guard). `mark_after` = an epoch: an order at/after it is marked
    '[after this card]'. Unreadable is said as unreadable - never as none."""
    now = time.time() if now is None else float(now)
    cmd = s.get("cmd") or "python3 <pack>/bin/javis_open_orders.py"
    if s.get("state") == "absent":
        return ["OPEN OWNER ORDERS: no order ledger in this pack yet (%s) - nothing captured." % s.get("detail")]
    if s.get("state") != "ok":
        return ["OPEN OWNER ORDERS: ledger NOT READABLE (%s) - open orders are NOT shown; this is not 'none'. Read: %s open"
                % (s.get("detail") or "unknown", cmd)]                     # (unchanged: one line, the path once)
    head = ("OPEN OWNER ORDERS (lane %s, %s): %d open, %d done-claimed, %d deferred."
            % (s.get("lane"), s.get("view"), s.get("open", 0), s.get("claimed", 0), s.get("deferred", 0)))
    warn = []
    if s.get("damaged"):
        warn = ["WARNING: the order ledger is damaged (%d problem(s); first: %s) - the counts may be low; run the tool's verify."
                % (s["damaged"], (s.get("problems") or ["?"])[0])]
    rows = s.get("newest") or []
    tool = "Tool: %s - open = the full list, show <id> = one order, verify = the event chain." % cmd   # the path once
    if not rows:
        return [head] + warn + ([tool] if warn else [])
    lines = [head + " Newest %d:" % len(rows)] + warn
    for r in rows:
        after = " [after this card]" if mark_after is not None and r["t"] >= mark_after else ""
        lines.append("- %s %s %s ago%s: %s" % (r["id"], _STATE_WORD.get(r["state"], r["state"]), _age(r["t"], now), after,
                                               r["head"]))
    more = s.get("open", 0) + s.get("claimed", 0) - len(rows)
    lines.append(("+%d more. " % more if more > 0 else "") + tool)
    return lines

# ------------------------------------------------------------------------------------------------ CLI
def _out(text):
    if not text:
        return
    data = text.encode("utf-8", "replace")
    try:
        sys.stdout.buffer.write(data)
        sys.stdout.flush()
    except (AttributeError, OSError, ValueError):
        pass


def _json_view(o):
    """`open --json`: every field but the verbatim text, with the seat-visible strings masked (Y1)."""
    v = {k: val for k, val in o.items() if k != "text"}
    v["first_line"] = _disp_first(o)
    for k in ("claim", "close"):
        if isinstance(v.get(k), dict):
            v[k] = {kk: (mask_secrets(vv) if isinstance(vv, str) else vv) for kk, vv in v[k].items()}
    return v


def caller_role(pack, seats=None):
    """The daemon's role for this seat (CYS_SURFACE_ID) first - env CYS_ROLE goes stale after a succession - then env.
    `seats` = a seat list already asked in this hook (Y2: the daemon is asked once)."""
    surf = norm_surface(os.environ.get("CYS_SURFACE_ID") or os.environ.get("AITERM_SURFACE_ID") or "")
    if surf:
        if seats is None:
            seats, _why = status_seats(pack)
        for s in seats or []:
            if s.get("surface") == surf and s.get("role"):
                return s["role"]
    return os.environ.get("CYS_ROLE") or ""


def _read_stdin_json():
    try:
        raw = sys.stdin.buffer.read() if hasattr(sys.stdin, "buffer") else sys.stdin.read().encode("utf-8")
        v = json.loads(raw.decode("utf-8", "replace"))
        return v if isinstance(v, dict) else {}
    except (OSError, ValueError, AttributeError):
        return {}


def _hook_work(a, pl, box):
    ev = pl.get("hook_event_name") or ""
    pack = a.pack or default_pack()
    if ev == "UserPromptSubmit":
        capture(pack, pl, os.environ)
        return
    if ev not in ("SessionStart", "Stop"):
        return
    t0 = time.monotonic()
    seats, why = status_seats(pack, timeout=HOOK_DEADLINE_S / 2)           # Y2: the daemon is asked ONCE per hook
    left = HOOK_DEADLINE_S - (time.monotonic() - t0)
    res = ingest(pack, budget=max(0.2, min(2.0, left - 0.8)), seats=seats if seats is not None else [], sweep_note=why)
    if ev == "SessionStart" and pl.get("source") != "resume":
        role = a.role or caller_role(pack, seats if seats is not None else [])
        text = start_text(pack, role)
        if res.get("state") == "error" and "ledger not read" not in text:
            text = "[OPEN ORDERS] ledger not read: %s\n" % _clean(str(res.get("detail") or "error"))[:200] + text
        box["out"] = text


def cmd_hook(a):
    """The hook entry: UserPromptSubmit -> capture (silent); SessionStart -> ingest + list (not on resume); Stop -> ingest.
    FIX 1 Y2: the work runs under ONE deadline (PROMPT_DEADLINE_S for a prompt, HOOK_DEADLINE_S otherwise); past it the hook
    exits 0 - silent for a prompt, one 'ledger not read' line at a session start."""
    pl = _read_stdin_json()
    ev = pl.get("hook_event_name") or ""
    box = {}

    def run():
        try:
            _hook_work(a, pl, box)
        except Exception as e:  # noqa: BLE001 - a hook never breaks a session
            box["err"] = "%s: %s" % (type(e).__name__, e)

    th = threading.Thread(target=run, daemon=True)
    th.start()
    th.join(PROMPT_DEADLINE_S if ev == "UserPromptSubmit" else HOOK_DEADLINE_S)
    if ev == "SessionStart" and pl.get("source") != "resume":
        if th.is_alive():
            _out("[OPEN ORDERS] ledger not read: the hook deadline (%.0f s) was reached\n" % HOOK_DEADLINE_S)
        elif box.get("out"):
            _out(box["out"])
        elif box.get("err"):
            _out("[OPEN ORDERS] ledger not read: %s\n" % _clean(box["err"])[:200])
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(prog="javis_open_orders.py", description="the open-order ledger (stage-1 item 14)")
    p.add_argument("--pack", default=None, help="the lane pack (default CYS_PACK_DIR or ~/.cys/pack)")
    sub = p.add_subparsers(dest="cmd")
    sub.add_parser("capture", help="door 1: read the UserPromptSubmit payload on stdin, append it (silent)")
    h = sub.add_parser("hook", help="the hook entry for UserPromptSubmit / SessionStart / Stop")
    h.add_argument("--role", default=None)
    g = sub.add_parser("ingest", help="classify what both doors brought (prints a JSON result)")
    g.add_argument("--status-file", default=None)
    g.add_argument("--ledger", action="append", default=None)
    s = sub.add_parser("start", help="the session-start list for a role")
    s.add_argument("--role", default=None)
    o = sub.add_parser("open", help="every listed order (ingests first)")
    o.add_argument("--role", default=None)
    o.add_argument("--all", action="store_true", help="closed orders too")
    o.add_argument("--json", action="store_true")
    w = sub.add_parser("show", help="one order verbatim with its section numbers")
    w.add_argument("oid")
    si = sub.add_parser("since", help="orders at/after a stamp as JSON Lines (the restore card's seam)")
    si.add_argument("--role", required=True)
    si.add_argument("--since", required=True)
    c = sub.add_parser("claim", help="done-claimed by the receiving seat (or the head)")
    c.add_argument("oid")
    c.add_argument("--evidence", required=True)
    cl = sub.add_parser("close", help="the head closes an order")
    cl.add_argument("oid")
    cl.add_argument("--kind", required=True, choices=CLOSE_KINDS)
    cl.add_argument("--evidence", default=None)
    cl.add_argument("--artifact", default=None)
    cl.add_argument("--reason", default=None)
    cl.add_argument("--release", default=None)
    cl.add_argument("--dup-of", default=None)
    r = sub.add_parser("reopen", help="the head reopens an order")
    r.add_argument("oid")
    r.add_argument("--reason", required=True)
    k = sub.add_parser("check", help="ruling Q2: every open order has a checklist naming each section (rc 1 when not)")
    k.add_argument("oids", nargs="*")
    sub.add_parser("verify", help="check the event chain without writing",
                   description="Check the event chain without writing. A head mismatch can persist across both "
                               "samples if an append is waiting to publish its head. Retry after the writer finishes.")
    a = p.parse_args(argv)
    pack = a.pack or default_pack()
    if a.cmd == "capture":
        capture(pack, _read_stdin_json(), os.environ)
        return 0
    if a.cmd == "hook":
        return cmd_hook(a)
    if a.cmd == "ingest":
        _out(json.dumps(ingest(pack, budget=10.0, ledger_paths=a.ledger, status_file=a.status_file), ensure_ascii=False) + "\n")
        return 0
    if a.cmd == "start":
        ingest(pack, budget=2.0)
        _out(start_text(pack, a.role or caller_role(pack)))
        return 0
    if a.cmd == "open":
        res = ingest(pack, budget=5.0)
        allo = orders(pack)
        role = a.role or HEAD_ROLE
        rows = sorted(allo.values(), key=lambda x: x["oid"]) if a.all else _view(allo, role)
        if a.json:
            _out("".join(json.dumps(_json_view(o), ensure_ascii=False) + "\n" for o in rows))
            return 0
        now = time.time()
        lines = ["[OPEN ORDERS] lane %s: %d listed (ingest: %s)" % (lane_name(pack), len(rows), res.get("state"))]
        for o in rows:
            if o["state"] in _STATE_WORD:
                lines.append(_order_line(o, now, full=True))
            else:
                lines.append("CLOSED %s %s (%s)" % (o["oid"], o.get("role") or "seat?", (o.get("close") or {}).get("close_kind")))
        _out("\n".join(lines) + "\n")
        return 0
    if a.cmd == "show":
        o = orders(pack).get(a.oid)
        if o is None:
            sys.stderr.write("%s: no such order\n" % a.oid)
            return 1
        out = ["%s %s from %s at %s, %s, received %dx" % (o["oid"], o["state"], o.get("role") or "seat?", o["at_iso"],
                                                           o.get("door"), o["received"])]
        for n, part in seat_sections(o["text"]):                 # T1: sections of the verbatim text, masked in context
            out.append(("§%-3d " % n if n is not None else "     ") + part.rstrip("\r\n"))
        _out("\n".join(out) + "\n")
        return 0
    if a.cmd == "since":
        t = parse_stamp(a.since)
        if t is None:
            sys.stderr.write("unreadable --since stamp %r\n" % a.since)
            return 2
        ingest(pack, budget=1.0)
        _out("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in since_rows(pack, a.role, t)))
        return 0
    if a.cmd in ("claim", "close", "reopen"):
        role = caller_role(pack)
        if a.cmd == "claim":
            ok, msg = claim(pack, a.oid, role, a.evidence)
        elif a.cmd == "close":
            ok, msg = close(pack, a.oid, role, a.kind, evidence=a.evidence, artifact=a.artifact, reason=a.reason,
                            release=a.release, dup_of=a.dup_of)
        else:
            ok, msg = reopen(pack, a.oid, role, a.reason)
        (sys.stdout if ok else sys.stderr).write(msg + "\n")
        return 0 if ok else 1
    if a.cmd == "check":
        probs = check(pack, a.oids or None)
        _out("".join(x + "\n" for x in probs) if probs else "every open order has a covered checklist\n")
        return 1 if probs else 0
    if a.cmd == "verify":
        ok, msg = verify_chain(pack)
        _out(msg + "\n")
        return 0 if ok else 1
    p.print_help()
    return 2


if __name__ == "__main__":
    sys.exit(main())
