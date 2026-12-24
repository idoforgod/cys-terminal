#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_restore_card.py - RESTORE CARD v1: template, save, machine check, SessionStart printer.

Why (S1-RESTORE, owner order O-20261122T231511Z-0c779f76 block 1): a restored seat kept gate counts and ruling numbers but not
"what the work as a whole was answering". Measured on 14 clears of dept-5 (round/_evidence/S1-RESTORE/P1-NOTE.md): the [CYCLE]
prompt never asked for the whole question, nothing checked it, the [RESUME] pointer was a path list at the end of a long paste,
and relaunch / auto-compaction restores got no card at all. The head's ruling (ADDENDUM-1, 2026-11-23) approved this contract:

  nine sections in this order, the whole question FIRST; at most 3,500 characters; the TOP block of the seat's own card file,
  REPLACED at each save (the previous card moves to a bounded history at the end of the same file); English; "none" never omitted.
  Card file: master -> <pack>/round/SESSION_STATE.md; every other role -> <pack>/round/<ROLE>_TODO.md (cys todo-path naming).

Commands (stdlib only; safe under python3 -I -B):
  template [--role R] [--file F]   print the nine headers with one-line hints and the save command
  save --file F [--card PATH]      write the card (from PATH or stdin) as the top block; ALWAYS writes when the file is readable;
                                   prints the machine check as WARN lines; rc 0 = written, 1 = existing file unreadable or the
                                   write refused by javis_safe_io - e.g. a linked folder (not touched), 2 = usage.
                                   Only a card block with its own end line is replaced or moved to the history: after a
                                   damaged or missing end line the text stays where it is, as ordinary text (a WARN line)
  check --file F [--cycle-start EPOCH] [--orders-json PATH]
                                   machine check only; rc 0 = no warning, 3 = warnings. NOT wired into any cycle step.
  hook [--role R] [--orders-file F | --orders-cmd CMD] [--now T]
                                   SessionStart printer: reads the hook JSON on stdin, prints the card for source startup / clear /
                                   compact as its own hook output (under 10,000 characters); resume prints nothing. ALWAYS exit 0.

What the printer adds before the card (ADDENDUM-2, 2026-11-24 - measured: a relaunch or an automatic compaction has no save step,
so the card on disk can be older than the work; code knows two facts no card writer has to remember):
  CARD SAVED <stamp> - <age> before this session start.
  THE SEAT WORKED <n> AFTER THIS CARD ...      when the seat's own earlier session has a conversation record at least
                                               WORKED_AFTER_MIN_S after the stamp. The hook keeps the last SESSIONS_KEEP session
                                               files of the seat in <pack>/round/_restore_card/<ROLE>.session.json (written at every
                                               SessionStart, resume included) and reads only the end of those files.
  RECEIVED AFTER THIS CARD - not in the card below   the orders an optional ledger source holds after the card's stamp, id + first
                                               line verbatim, oldest first, at most ORDERS_MAX. Source: --orders-file / --orders-cmd,
                                               else env CYS_RESTORE_ORDERS_FILE / CYS_RESTORE_ORDERS_CMD. A file is JSON Lines; a
                                               command is run as CMD --role R --since <stamp> (ORDERS_TIMEOUT_S) and prints JSON Lines:
                                               {"id": str, "at": "<UTC stamp>" | epoch, "text" | "first_line": str, "from": str}.
                                               No source: "order ledger not installed - orders after <stamp> are not shown" (the
                                               ledger is unit 14's). The card is never cut to make room for this block.
  OPEN OWNER ORDERS (lane L, view): N open ...  U2 (0.15.3, owner defect ledger row 13): with NO explicit source (no flag, no env -
                                               nothing a user must set) the printer reads the pack's own ledger beside it
                                               (bin/javis_open_orders.py open_summary, read only): the counts of the seat's view
                                               and the SUMMARY_NEWEST newest open or done-claimed order heads, an order at/after
                                               the card marked [after this card]; an unreadable ledger is said as NOT READABLE,
                                               never as none. "not installed" stays only for a pack without that module.

The machine check is WARN only (ruling 5.4): it never stops or slows a clear. What it can decide: the block exists at the top, the
nine headers are present in order, no section is empty or still the template hint, the size cap, the stamp is newer than the
cycle start, section 1 and section 4 name a path that exists (section 4 may instead say WAIT), section 6 holds at most 3 + 3
lines, and - only when an open-order list is given (unit 14's ledger) - section 3 names every open order id. What it cannot
decide: whether the whole question is the RIGHT one, or whether decisions and facts are true (measured: two wrong-whole-question
control cards pass every structural item).
"""
import argparse
import datetime
import io
import json
import math
import os
import re
import shlex
import stat
import subprocess
import sys
import threading
import time

sys.dont_write_bytecode = True
# SAFEIO (integration-0.15.2): check_file and save import the sibling javis_safe_io where they use it - not here, so the
#   SessionStart hook path (which never calls the helper) gains no import that could fail before main's guard.
if os.path.dirname(os.path.abspath(__file__)) not in sys.path:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

HEADERS = (
    "1 WHOLE QUESTION",
    "2 WORK AS A WHOLE",
    "3 ORDERS AND OPEN ITEMS",
    "4 NEXT ACTION",
    "5 WAITING",
    "6 DECISIONS AND RULED OUT",
    "7 MUST REMEMBER",
    "8 PROHIBITIONS",
    "9 MORE",
)
HINT_SEEN = "only what your transcript shows; an expected event you have not seen is not an item"
HINTS = (
    "(the question the work as a whole answers; who ordered it; the path or id of the verbatim order; the END CONDITION)",
    "(mission -> unit -> step x of y; name ALL stages of the mission, not only the current one)",
    "(every OPEN order by id with its count of open items; the 5 items in work now; the command that prints the full list)",
    "(exactly one action with its assignment source: who, when, file - or WAIT for <who / what>; " + HINT_SEEN + ")",
    "(who this seat waits on; who waits on this seat; " + HINT_SEEN + ")",
    "(at most 3 lines '- DECIDED: ...' and 3 lines '- RULED OUT: ...', one line each, only what would be reversed if "
    "forgotten; '- FILE: <path of your decisions file>')",
    "(facts that cause a wrong step if forgotten: paths, branch + commit, numbers and runs in flight, what NOT to redo)",
    "(scope limits and standing stops that bind THIS work)",
    "(paths to the fuller memory: TODO, packet, evidence, ticket)",
)
CARD_CAP = 3500          # characters of the card body (ruling 5.1)
HOOK_CAP = 9000          # characters the printer may emit; the hook output stays under 10,000 (ruling 5.2)
HISTORY_KEEP = 3         # previous cards kept at the end of the same file
# HISTORY ARCHIVE: a history block past HISTORY_KEEP is never just dropped - save first appends it verbatim to
#   <card dir>/_restore-card-archive/<card name>.<stamp>.<pid>.<rand>.dropped.md (a new file per drop, nothing rewritten);
#   if that write fails, nothing is dropped this time and the check says so. A save holds a per-card lock from read to replace.
ARCHIVE_DIR = "_restore-card-archive"
SAVE_LOCK_WAIT_S = 15.0  # HISTORY ARCHIVE: the longest wait for another save of the same card
READ_CAP = 4 * 1024 * 1024
# SAFEIO (integration-0.15.2): bytes check_file may read before the READ_CAP characters are taken. Card files are the seats'
#   SESSION_STATE.md / <ROLE>_TODO.md; largest measured on the dev host 2026-11-25: 4,522,211 B
#   (~/.cys/pack-dept-dept-5/round/SESSION_STATE.md, 287 files) -> cap >= 10x.
CHECK_READ_CAP = 64 * 1024 * 1024
DECIDED_MAX = 3
RULED_OUT_MAX = 3
TITLE = "## RESTORE CARD v1 (top block; replaced at each save)"
BEGIN_FMT = "<!-- restore-card v1 begin saved=%s -->"
END_LINE = "<!-- restore-card v1 end -->"
PREV_FMT = "<!-- restore-card v1 previous saved=%s -->"
PREV_END = "<!-- restore-card v1 previous end -->"
BEGIN_RE = re.compile(r"^<!-- restore-card v1 begin saved=(\S+) -->$")
PREV_RE = re.compile(r"^<!-- restore-card v1 previous saved=(\S+) -->$")
HEADER_RE = re.compile(r"^###[ \t]+([1-9])[ \t]+(.+?)[ \t]*$")
# REFL-CARD F1: a line that is wholly one restore-card comment, complete or cut short - the four markers and a damaged one
MARK_LIKE_RE = re.compile(r"^<!--\s*restore[- ]?card\b(?:(?!-->).)*(?:-->)?$", re.I)
DECL_RE = re.compile(r"^<!-- javis:todo ")
PATH_RE = re.compile(r"(?:~|[A-Za-z]:)?[\w.~-]*(?:[/\\][\w.~+@-]+)+")
STAMP_FMT = "%Y-%m-%dT%H:%M:%SZ"
SAVE_CMD = 'python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_restore_card.py" save --file %s <<\'CARD\''
PRINT_SOURCES = ("startup", "clear", "compact")
WORKED_AFTER_MIN_S = 300  # a session that ends less than one cycle window after the save is the cycle's own tail, not later work
TAIL_BYTES = 1024 * 1024  # bytes read from the END of an earlier session file to find its newest conversation record
SESSIONS_KEEP = 4         # session files of the seat remembered by the hook
POINTER_DIR = "_restore_card"
ORDERS_MAX = 12           # orders listed in the "received after this card" block; the rest is counted
ORDER_LINE_CAP = 240      # characters of an order's first line printed
ORDERS_TIMEOUT_S = 3      # a ledger command slower than this is cut and said
ORDERS_ENV_CMD = "CYS_RESTORE_ORDERS_CMD"
ORDERS_ENV_FILE = "CYS_RESTORE_ORDERS_FILE"
NO_LEDGER_FMT = "order ledger not installed - orders after %s are not shown"
LEDGER_MODULE = "javis_open_orders.py"   # U2: the pack's own ledger, read when no explicit source is given
HOOK_NOTE = ("This is the top block of your own card file, printed whole by the SessionStart hook. Section 3 is your open "
             "work list and section 4 your next action with its assignment source; your directive's start gate still "
             "decides what you may start.")
ORDERS_SKIPPED = "order-id set inclusion: skipped - no open-order ledger given (unit 14)"
HOOK_DEADLINE_S = 6.0     # FIX 1 R1 (codex M1, fatal F4): ONE total deadline for every read of a SessionStart - card, session
                          # record, transcripts, ledger file or command - well under the harness start time-out; on the
                          # deadline the card still prints with a line naming the source that was not read
NOT_READ_FMT = "NOT READ - %s %s: %s."
EPOCH_MIN, EPOCH_MAX = 0.0, 32503680000.0   # FIX 1 R2 (codex M6): an order time outside 1970 .. 3000 UTC, or not finite, is a bad row
BAD_ROWS_FMT = "WARNING - %d order row(s) could not be shown (bad time or format) - read the ledger: %s"
ORDER_ID_MAX = 200        # FIX 1 R7 (codex M5): ids are printed WHOLE; a longer id is not a usable id - counted as a bad row
ORDERS_MIN_ROOM = 1500    # FIX 1 R7 (gemini m2): characters always kept for the after-card block, even when the card is oversize
RECORD_LOCK_WAIT_S = 2.0  # FIX 1 R5 (codex M3): the longest wait for the session-record lock, and never past the hook deadline
_HOOK_STATE = threading.local()   # the running hook's deadline, per thread (record_session keeps its call signature)

try:
    import fcntl as _fcntl
except ImportError:          # Windows: msvcrt byte lock below
    _fcntl = None
try:
    import msvcrt as _msvcrt
except ImportError:
    _msvcrt = None


# ── paths ────────────────────────────────────────────────────────────────────────────────────────────────────────
def pack_dir():
    return os.environ.get("CYS_PACK_DIR", "").strip() or os.path.join(os.path.expanduser("~"), ".cys", "pack")


def card_name(role):
    """master keeps its card in SESSION_STATE.md; every other role in its own TODO (cys todo-path naming)."""
    if role == "master":
        return "SESSION_STATE.md"
    return "%s_TODO.md" % role.upper().replace("-", "_")


def card_file(role, pack=None, cwd=None):
    """<pack>/round/<name> if it exists, else <cwd>/_round/<name> if that exists, else the pack path."""
    name = card_name(role)
    first = os.path.join(pack or pack_dir(), "round", name)
    if os.path.isfile(first):
        return first
    if cwd:
        alt = os.path.join(cwd, "_round", name)
        if os.path.isfile(alt):
            return alt
    return first


def card_root(path, pack=None):
    """SAFEIO FIX1 (codex M1): the stable root a card is written and read under - javis_safe_io opens it no-follow and walks
    every folder below it no-follow, so a linked round / _round is refused. The pack dir when the card is inside it; else the
    folder holding the card's round / _round folder (a project, card_file's cwd branch). None for any other path (a card
    named by hand outside both layouts): no stable root is known for it."""
    full = os.path.normpath(os.path.abspath(path))
    root = os.path.normpath(os.path.abspath(pack or pack_dir()))
    if full.startswith(root.rstrip(os.sep) + os.sep):
        return root
    folder = os.path.dirname(full)
    if os.path.basename(folder) in ("round", "_round"):
        return os.path.dirname(folder)
    return None


def env_role():
    for key in ("CYS_ROLE", "JAVIS_ROLE", "AITERM_ROLE"):
        val = os.environ.get(key, "").strip()
        if val:
            return val.splitlines()[0].strip()
    return ""


# ── template ─────────────────────────────────────────────────────────────────────────────────────────────────────
def template_body():
    """The nine headers with their hints - the text of round/RESTORE_CARD_TEMPLATE.md (a test pins the parity)."""
    out = []
    for head, hint in zip(HEADERS, HINTS):
        out.append("### %s" % head)
        out.append(hint)
    return "\n".join(out) + "\n"


def _shell_arg(path, windows=None):
    """REFL-CARD F9: the card file as ONE bash word for the printed save line. A leading ~ keeps meaning the home folder (the
    shell expanded it in the bare form). Windows: a drive path is written with / (native Python and Git Bash take it; a bare
    backslash is an escape to the shell); a \\\\server path keeps its backslashes, quoted (MSYS rewrites a leading //).
    A path that needs no quoting is printed bare."""
    if windows is None:
        windows = os.name == "nt"
    if path.startswith("~"):
        path = os.path.expanduser(path)
    if windows and not path.startswith("\\\\"):
        path = path.replace("\\", "/")
    return shlex.quote(path)


def render_template(path=None, windows=None):
    target = path or "<your card file>"
    return ("RESTORE CARD v1 - fill every section (write 'none' if a section is empty), English, at most %d characters, "
            "keep the nine headers in this order. Your card file: %s\n\n%s\nSAVE (replaces the top card; the previous one "
            "moves to the history at the end of the same file):\n%s\n<the nine sections>\nCARD\n"
            % (CARD_CAP, target, template_body(), SAVE_CMD % (_shell_arg(path, windows) if path else target)))


# ── parse ────────────────────────────────────────────────────────────────────────────────────────────────────────
def _stamp_now(now=None):
    t = time.time() if now is None else now
    return datetime.datetime.fromtimestamp(math.floor(t), datetime.timezone.utc).strftime(STAMP_FMT)


def _stamp_epoch(stamp):
    try:
        return datetime.datetime.strptime(stamp, STAMP_FMT).replace(tzinfo=datetime.timezone.utc).timestamp()
    except (TypeError, ValueError):
        return None


def _is_preamble(line, seen_title):
    s = line.strip()
    if not s or DECL_RE.match(s):
        return True
    return (not seen_title) and s.startswith("# ")


def _block_end(body, i, end, closed_only):
    """The index of the line that ends the block opened at body[i]: the first `end` line, else len(body). closed_only
    (REFL-CARD F1, the writer): None unless that `end` line is there and no other card marker, whole or damaged, stands
    before it - a damaged or missing end line must never make the following text part of a block that is replaced, moved or
    dropped. Not seen: a DELETED end line with the same end line quoted alone further down, before any other marker."""
    j = i + 1
    while j < len(body) and body[j].strip() != end:
        if closed_only and MARK_LIKE_RE.match(body[j].strip()):
            return None
        j += 1
    return None if closed_only and j == len(body) else j


def split_file(text, closed_only=False):
    """-> (preamble_lines, active_block_lines or None, at_top, rest_lines, history_blocks[list of line lists]).
    closed_only=False (the readers): a block with no end line runs to the end of the file, so check and the printer still
    see a damaged card. closed_only=True (build_text): only a complete block is one; any other marker line stays in rest."""
    lines = text.split("\n")
    active, at_top, rest, history = None, False, [], []
    pre_end = 0
    seen_title = False
    while pre_end < len(lines) and _is_preamble(lines[pre_end], seen_title):
        if lines[pre_end].strip().startswith("# "):
            seen_title = True
        pre_end += 1
    preamble = lines[:pre_end]
    i = pre_end
    body = lines[pre_end:]
    i = 0
    while i < len(body):
        line = body[i]
        if active is None and BEGIN_RE.match(line.strip()):
            j = _block_end(body, i, END_LINE, closed_only)
            if j is not None:
                active = body[i:j + 1]
                at_top = (i == 0)
                i = j + 1
                continue
        if PREV_RE.match(line.strip()):
            j = _block_end(body, i, PREV_END, closed_only)
            if j is not None:
                history.append(body[i:j + 1])
                i = j + 1
                continue
        rest.append(line)
        i += 1
    return preamble, active, at_top, rest, history


def parse_block(block_lines):
    """-> dict(stamp, body, sections{n: text}, headers[(n, name)])."""
    stamp = None
    m = BEGIN_RE.match(block_lines[0].strip()) if block_lines else None
    if m:
        stamp = m.group(1)
    inner = block_lines[1:]
    if inner and inner[-1].strip() == END_LINE:
        inner = inner[:-1]
    if inner and inner[0].strip() == TITLE:
        inner = inner[1:]
    headers, sections, cur = [], {}, None
    for line in inner:
        h = HEADER_RE.match(line)
        if h:
            cur = int(h.group(1))
            headers.append((cur, h.group(2).strip().upper()))
            sections.setdefault(cur, [])
            continue
        if cur is not None:
            sections[cur].append(line)
    return {"stamp": stamp, "body": "\n".join(inner).strip("\n"),
            "headers": headers, "sections": {k: "\n".join(v).strip() for k, v in sections.items()}}


# ── check ────────────────────────────────────────────────────────────────────────────────────────────────────────
def _paths_in(text):
    out = []
    for m in PATH_RE.finditer(text or ""):
        tok = m.group(0).rstrip(".,;:)]}'\"`")
        if len(tok) > 2:
            out.append(tok)
    return out


def _existing_path(text, base_dirs):
    for tok in _paths_in(text):
        cand = os.path.expanduser(tok)
        if os.path.isabs(cand) or re.match(r"^[A-Za-z]:[\\/]", cand):
            if os.path.exists(cand):
                return cand
            continue
        for base in base_dirs:
            if base and os.path.exists(os.path.join(base, cand)):
                return os.path.join(base, cand)
    return None


def _base_dirs(card_path):
    out = []
    if card_path:
        d = os.path.dirname(os.path.abspath(card_path))
        for _ in range(3):
            out.append(d)
            d = os.path.dirname(d)
    out.append(pack_dir())
    return out


def check_text(text, card_path=None, cycle_start=None, open_order_ids=None):
    """Machine check of a card file's text. WARN only: the result is a report, never a verdict on the clear.

    -> {"ok": bool, "warn": [str], "skipped": [str], "chars": int|None, "stamp": str|None}
    """
    warn, skipped = [], []
    _pre, active, at_top, _rest, _hist = split_file(text or "")
    if active is None:
        return {"ok": False, "warn": ["no restore card block in the file"], "skipped": [], "chars": None, "stamp": None}
    if not at_top:
        warn.append("the card is not the top block of the file")
    if not active or active[-1].strip() != END_LINE:
        warn.append("the card block has no end marker")
    card = parse_block(active)
    want = [(i + 1, h.split(" ", 1)[1]) for i, h in enumerate(HEADERS)]
    if card["headers"] != want:
        got = ["%d %s" % hn for hn in card["headers"]]
        missing = [h for (n, name), h in zip(want, HEADERS) if (n, name) not in card["headers"]]
        if missing:
            warn.append("missing header(s): %s" % "; ".join(missing))
        if not missing or len(got) != len(set(got)):
            warn.append("headers not in the contract order: %s" % "; ".join(got))
    for i, head in enumerate(HEADERS, start=1):
        body = card["sections"].get(i)
        if body is None:
            continue
        if not body.strip():
            warn.append("section %s is empty (write 'none')" % head)
        elif body.strip() == HINTS[i - 1]:
            warn.append("section %s still holds the template hint" % head)
    chars = len(card["body"])
    if chars > CARD_CAP:
        warn.append("card is %d characters (cap %d)" % (chars, CARD_CAP))
    if cycle_start is None:
        skipped.append("stamp vs cycle start: skipped - no cycle start given")
    else:
        ep = _stamp_epoch(card["stamp"])
        if ep is None:
            warn.append("card stamp missing or unreadable")
        elif ep < math.floor(float(cycle_start)):
            warn.append("card stamp %s is older than the cycle start" % card["stamp"])
    bases = _base_dirs(card_path)
    s1 = card["sections"].get(1, "")
    if s1.strip() and _existing_path(s1, bases) is None:
        warn.append("section 1 WHOLE QUESTION names no path that exists (verbatim order or ticket)")
    s4 = card["sections"].get(4, "")
    if s4.strip() and not s4.lstrip().upper().startswith("WAIT") and _existing_path(s4, bases) is None:
        warn.append("section 4 NEXT ACTION names no assignment source path that exists (or start it with WAIT)")
    s6 = card["sections"].get(6, "")
    decided = len(re.findall(r"(?im)^[ \t]*[-*][ \t]*DECIDED\b", s6))
    ruled = len(re.findall(r"(?im)^[ \t]*[-*][ \t]*RULED OUT\b", s6))
    if decided > DECIDED_MAX or ruled > RULED_OUT_MAX:
        warn.append("section 6 holds %d DECIDED and %d RULED OUT lines (cap %d + %d)"
                    % (decided, ruled, DECIDED_MAX, RULED_OUT_MAX))
    if open_order_ids is None:
        skipped.append(ORDERS_SKIPPED)
    else:
        s3 = card["sections"].get(3, "")
        missing_ids = [oid for oid in open_order_ids if oid and oid not in s3]
        if missing_ids:
            warn.append("section 3 misses open order id(s): %s" % ", ".join(missing_ids))
    return {"ok": not warn, "warn": warn, "skipped": skipped, "chars": chars, "stamp": card["stamp"]}


def check_file(path, cycle_start=None, open_order_ids=None):
    import javis_safe_io  # SAFEIO: imported where used (see the sys.path line at the top)
    try:
        # SAFEIO: a regular file only, at most CHECK_READ_CAP bytes (a refusal is an OSError -> "card file unreadable", as
        #   before); the text wrapper decodes and reads READ_CAP characters exactly as open(path, "r", encoding="utf-8") did.
        #   FIX1: read under card_root, so a card behind a linked round / _round is unreadable here as save refuses to write it.
        raw = javis_safe_io.read_regular(path, CHECK_READ_CAP, owned_dir=card_root(path))
        with io.TextIOWrapper(io.BytesIO(raw), encoding="utf-8") as f:
            text = f.read(READ_CAP)
    except (OSError, UnicodeDecodeError) as e:
        return {"ok": False, "warn": ["card file unreadable: %s" % e], "skipped": [], "chars": None, "stamp": None}
    return check_text(text, card_path=path, cycle_start=cycle_start, open_order_ids=open_order_ids)


# ── save ─────────────────────────────────────────────────────────────────────────────────────────────────────────
def _normalize_card(card_text):
    keep = []
    for line in (card_text or "").replace("\r\n", "\n").split("\n"):
        s = line.strip()
        if MARK_LIKE_RE.match(s) or s == TITLE:  # the writer never puts into a card what it reads as a marker
            continue
        keep.append(line.rstrip())
    while keep and not keep[0].strip():
        keep.pop(0)
    while keep and not keep[-1].strip():
        keep.pop()
    return "\n".join(keep)


def build_text(old_text, card_text, now=None):
    """Pure: (new file text, stamp) - see build_parts."""
    new, stamp, _dropped = build_parts(old_text, card_text, now=now)
    return new, stamp


def build_parts(old_text, card_text, now=None, keep=HISTORY_KEEP):
    """Pure: (new file text, stamp, dropped history blocks as line lists). Preamble (TODO declaration, title) stays first; the new card follows; the rest of the file is
    kept in order; the previous card becomes the newest history block at the end; at most HISTORY_KEEP history blocks.
    Only a complete block (its own end line) is replaced or moved to the history; a damaged one stays as ordinary text."""
    stamp = _stamp_now(now)
    preamble, active, _at_top, rest, history = split_file(old_text or "", closed_only=True)
    block = [BEGIN_FMT % stamp, TITLE] + _normalize_card(card_text).split("\n") + [END_LINE]
    if active is not None:
        prev = parse_block(active)
        history.insert(0, [PREV_FMT % (prev["stamp"] or "unknown")] + prev["body"].split("\n") + [PREV_END])
    dropped = history[keep:] if keep is not None else []
    history = history[:keep] if keep is not None else history
    while rest and not rest[-1].strip():
        rest.pop()
    while rest and not rest[0].strip():
        rest.pop(0)
    out = list(preamble)
    while out and not out[-1].strip():
        out.pop()
    if out:
        out.append("")
    out += block
    if rest:
        out += [""] + rest
    for h in history:
        out += [""] + h
    return "\n".join(out) + "\n", stamp, dropped


def archive_dir(path):
    return os.path.join(os.path.dirname(os.path.abspath(path)), ARCHIVE_DIR)


def _archive_dropped(path, dropped, stamp):
    """Write the dropped history blocks verbatim to a NEW file of their own:
    <card dir>/_restore-card-archive/<card name>.<stamp>.<pid>.<random>.dropped.md (no existing file is read or rewritten).
    -> (archive path, None) on success, else (None, one line why)."""
    import javis_safe_io  # SAFEIO: imported where used
    import secrets as _secrets
    adir = archive_dir(path)
    apath = os.path.join(adir, "%s.%s.%d.%s.dropped.md" % (os.path.basename(path), re.sub(r"[^0-9A-Za-z]", "", stamp),
                                                         os.getpid(), _secrets.token_hex(4)))
    add = ["## dropped from %s by the save of %s (%d block(s), verbatim)" % (os.path.abspath(path), stamp, len(dropped))]
    for h in dropped:
        add += [""] + list(h)
    data = ("\n".join(add) + "\n").encode("utf-8")
    try:
        os.makedirs(adir, exist_ok=True)
        if os.path.lexists(apath):
            return None, "archive name already taken: %s" % apath
        try:
            javis_safe_io.write_atomic(apath, data, card_root(path) or adir, mode=0o666)
            back = javis_safe_io.read_regular(apath, len(data) + 1, owned_dir=card_root(path) or adir)
        except javis_safe_io.Refused as e:
            if not javis_safe_io.is_platform_unsupported(e):
                return None, "archive not written: %s" % e
            javis_safe_io.warn_unsupported_once("cycle log / card")
            _legacy_card_write(apath, data)
            with open(apath, "rb") as f:
                back = f.read()
        if back != data:
            return None, "archive read-back differs: %s" % apath
    except OSError as e:
        return None, "archive not written: %s: %s" % (type(e).__name__, e)
    return apath, None


def _legacy_card_write(path, data):
    """RULING-SAFEIO-S3 B: the accepted tip's (f5927b18) card write, verbatim - <card dir>/.<name>.restore-card.<pid>.tmp,
    fsync, os.replace. Called ONLY by save when javis_safe_io reports the platform unsupported (Windows); no link guard here."""
    d = os.path.dirname(os.path.abspath(path))
    tmp = os.path.join(d, ".%s.restore-card.%d.tmp" % (os.path.basename(path), os.getpid()))
    try:
        with open(tmp, "wb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)


def _link_on_card_path(path):
    """SAFEIO: the first folder from the card's stable root (card_root) down to the card's own folder that is a link or
    reparse point -> (that folder, the refusal), else (None, None). With no stable root (a card named by hand outside both
    layouts) only the card's own folder is checked. A folder that does not exist yet is not a link, nor is anything below it.
    Lexical and read-only: it runs before the save creates anything."""
    import javis_safe_io  # SAFEIO: imported where used (see the sys.path line at the top)
    d = os.path.dirname(os.path.normpath(os.path.abspath(path)))
    root = card_root(path)
    chain = [d]
    if root is not None:
        chain, cur = [root], root
        rel = os.path.relpath(d, root)
        for part in ([] if rel == os.curdir else rel.split(os.sep)):
            cur = os.path.join(cur, part)
            chain.append(cur)
    for p in chain:
        try:
            st = os.lstat(p)
        except FileNotFoundError:
            break
        except OSError as e:
            return p, "%s cannot be checked for a link: %s" % (p, e)
        try:
            javis_safe_io.check_not_link(st, p)
        except javis_safe_io.Refused as e:
            return p, str(e)
    return None, None


def save(path, card_text, now=None):
    """Write the card as the top block. -> (rc, info dict). rc 1 = existing file unreadable, a link on the card's path, or the
    write refused by javis_safe_io (left untouched in every case)."""
    # HISTORY ARCHIVE: one save of a card at a time, from the first read to the last replace (two overlapping saves lost a card body)
    #   The lock is '.<card name>.lock' beside the card (the same O_NOFOLLOW lock the session record uses), so a broken archive
    #   folder never stops a save.
    #   SAFEIO: before ANYTHING is created (folder, lock, card), every folder from the stable root down to the card's folder
    #   is checked: a link or reparse point there refuses the save at once - no lock file and no folder is ever made past a
    #   link, and no save runs unlocked. Then the card's folder is made (a new card in a new folder - gemini r2 major).
    bad, why = _link_on_card_path(path)
    if bad is not None:
        return 1, {"error": "not written, the file is not touched, nothing created: %s" % why}
    d = os.path.dirname(os.path.abspath(path))
    try:
        os.makedirs(d, exist_ok=True)
    except OSError as e:
        return 1, {"error": "card folder cannot be made, not touched: %s: %s" % (type(e).__name__, e)}
    lfd = _lock_record(path, SAVE_LOCK_WAIT_S)
    if lfd is None:
        return 1, {"error": "card lock '.%s.lock' not taken within %.0f s (another save running, or the lock cannot be opened)"
                            " - not touched, save again" % (os.path.basename(path), SAVE_LOCK_WAIT_S)}
    try:
        return _save_locked(path, card_text, now)
    finally:
        _unlock_record(lfd)


def _save_locked(path, card_text, now):
    old = ""
    if os.path.exists(path):
        try:
            with open(path, "rb") as f:
                raw = f.read()
            old = raw.decode("utf-8")
        except (OSError, UnicodeDecodeError) as e:
            return 1, {"error": "existing file unreadable, not touched: %s" % e}
    new, stamp, dropped = build_parts(old, card_text, now=now)
    archived, kept_all = None, None
    if dropped:  # archive before the card file loses them; a failed archive keeps every block this time
        archived, why = _archive_dropped(path, dropped, stamp)
        if why:
            kept_all = why
            new, stamp, dropped = build_parts(old, card_text, now=now, keep=None)
    d = os.path.dirname(os.path.abspath(path))
    os.makedirs(d, exist_ok=True)
    # SAFEIO (integration-0.15.2): temp + fsync + replace through javis_safe_io.write_atomic - its temp is random and opened
    #   O_EXCL | O_NOFOLLOW, so a link or hard link planted at the old predictable temp name is never written through.
    #   FIX1: written under card_root (codex M1 - never the card's own folder when a stable root is known; a card named by
    #   hand outside both layouts has none, and its own folder is then the root, itself opened no-follow). Mode 0o666 = the
    #   old open(tmp, "wb"): a new card gets it minus the umask; an existing card keeps its own mode (ticket S6: never
    #   widened). A refusal (a linked folder, a link or FIFO in the way) comes before any byte is written: rc 1 NOT SAVED,
    #   the file not touched, no traceback - never a raw retry. RULING-SAFEIO-S3 B: ONLY a platform the helper calls
    #   unsupported (Windows: no dir_fd) keeps the accepted tip's write (_legacy_card_write), said once per process.
    import javis_safe_io  # SAFEIO: imported where used (see the sys.path line at the top)
    data = new.encode("utf-8")
    try:
        javis_safe_io.write_atomic(path, data, card_root(path) or d, mode=0o666)
    except javis_safe_io.Refused as e:
        if not javis_safe_io.is_platform_unsupported(e):
            return 1, {"error": "not written, the file is not touched: %s" % e}
        javis_safe_io.warn_unsupported_once("cycle log / card")
        _legacy_card_write(path, data)
    res = check_text(new, card_path=path, cycle_start=None)
    new_lines = new.split("\n")
    loose = [ln.strip() for k, ln in enumerate(new_lines) for rx, end in ((BEGIN_RE, END_LINE), (PREV_RE, PREV_END))
             if rx.match(ln.strip()) and _block_end(new_lines, k, end, True) is None]
    if loose:  # REFL-CARD F1: said, never repaired by the tool
        res["ok"] = False
        res["warn"].append("%d card marker line(s) stand without its end line (damaged or missing) - the text there is kept "
                           "as ordinary text, nothing was moved or dropped; repair or delete it by hand: %s"
                           % (len(loose), loose[0][:80]))
    if kept_all:
        res["ok"] = False             # the CLI then prints the warning (the save itself succeeded: exit 0)
        res["warn"].append("history past %d blocks kept in the file - %s" % (HISTORY_KEEP, kept_all))
    info = {"path": path, "stamp": stamp, "old_bytes": len(old.encode("utf-8")),
            "new_bytes": len(new.encode("utf-8")), "check": res}
    if archived:
        info["archived"] = archived
    return 0, info


# ── SessionStart printer ─────────────────────────────────────────────────────────────────────────────────────────
def _dur(seconds):
    s = int(max(0, seconds))
    if s < 90:
        return "%d s" % s
    m = s // 60
    if m < 90:
        return "%d min" % m
    if m < 48 * 60:
        return "%d h %02d min" % (m // 60, m % 60)
    return "%d d %02d h" % (m // 1440, (m // 60) % 24)


def _iso_epoch(value):
    """Epoch of a UTC time string with or without a fraction ('2026-11-21T23:56:40.824Z'); None when unreadable."""
    if not isinstance(value, str):
        return None
    for fmt in ("%Y-%m-%dT%H:%M:%S.%fZ", STAMP_FMT):
        try:
            return datetime.datetime.strptime(value, fmt).replace(tzinfo=datetime.timezone.utc).timestamp()
        except ValueError:
            continue
    return None


def _clean(text):
    return "".join(ch if (ch >= " " and ch != "\x7f") else " " for ch in text)


class NotRead(Exception):
    """A source the hook did not read: not a regular file, a link to one, or the deadline. The message says which."""


class Deadline(object):
    """ONE total deadline for a SessionStart (HOOK_DEADLINE_S, read when the hook starts)."""

    def __init__(self, seconds=None):
        self.end = time.monotonic() + (HOOK_DEADLINE_S if seconds is None else seconds)

    def left(self):
        return self.end - time.monotonic()


def _kind(mode):
    for test, name in ((stat.S_ISFIFO, "fifo"), (stat.S_ISCHR, "character device"), (stat.S_ISBLK, "block device"),
                       (stat.S_ISSOCK, "socket"), (stat.S_ISDIR, "directory"), (stat.S_ISLNK, "link")):
        if test(mode):
            return name
    return "not a regular file"


def _read_file(path, max_bytes, tail=False, dir_fd=None):
    """-> (bytes, size). Opens `path` only when it is - or links to - a REGULAR file: lstat first, then O_NONBLOCK (a FIFO
    swapped in can never block the open) and O_NOFOLLOW when the name is not a link, then fstat must show the same regular
    file. Reads at most max_bytes: the start of the file, or its end when `tail`. Raises NotRead / OSError.
    TARGETED V2: with `dir_fd` (a validated record-dir handle) the base name is opened relative to it and a link is refused."""
    if dir_fd is not None:
        name = os.path.basename(path)
        st = os.stat(name, dir_fd=dir_fd, follow_symlinks=False)
        if not stat.S_ISREG(st.st_mode):
            raise NotRead("not a regular file (%s)" % _kind(st.st_mode))
        flags = (os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOCTTY", 0) | getattr(os, "O_NOFOLLOW", 0)
                 | getattr(os, "O_BINARY", 0))
        return _read_fd(os.open(name, flags, dir_fd=dir_fd), st, max_bytes, tail)
    st = os.lstat(path)
    link = stat.S_ISLNK(st.st_mode)
    if link:
        st = os.stat(path)
        if not stat.S_ISREG(st.st_mode):
            raise NotRead("link to a non-regular file (%s)" % _kind(st.st_mode))
    elif not stat.S_ISREG(st.st_mode):
        raise NotRead("not a regular file (%s)" % _kind(st.st_mode))
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOCTTY", 0) | getattr(os, "O_BINARY", 0)
    if not link:
        flags |= getattr(os, "O_NOFOLLOW", 0)
    return _read_fd(os.open(path, flags), st, max_bytes, tail)


def _read_fd(fd, st, max_bytes, tail):
    try:
        fst = os.fstat(fd)
        if not stat.S_ISREG(fst.st_mode) or (fst.st_dev, fst.st_ino) != (st.st_dev, st.st_ino):
            raise NotRead("changed while it was opened (%s)" % _kind(fst.st_mode))
        size = fst.st_size
        if tail and size > max_bytes:
            os.lseek(fd, size - max_bytes, os.SEEK_SET)
        want = min(size, max_bytes) if size else max_bytes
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


def _bounded(deadline, fn, *args):
    """Run fn(*args) and give up when the deadline is reached (a read that stalls - a network or evicted file - cannot hold
    the session start). Raises NotRead on the deadline; re-raises fn's own exception."""
    left = deadline.left() if deadline is not None else None
    if left is not None and left <= 0:
        raise NotRead("deadline reached before reading")
    box = {}

    def run():
        try:
            box["v"] = fn(*args)
        except BaseException as e:  # noqa: BLE001 - handed back to the caller
            box["e"] = e

    th = threading.Thread(target=run, daemon=True)
    th.start()
    th.join(left)
    if th.is_alive():
        raise NotRead("deadline reached while reading (%.1f s total)" % HOOK_DEADLINE_S)
    if "e" in box:
        raise box["e"]
    return box["v"]


def pointer_path(role, pack=None):
    stem = re.sub(r"[^A-Z0-9_]", "_", role.upper().replace("-", "_")) or "SEAT"
    return os.path.join(pack or pack_dir(), "round", POINTER_DIR, "%s.session.json" % stem)


def read_sessions(path, deadline=None, notes=None, dir_fd=None):
    """The seat's remembered session files, newest first. [] when there is no record or it is unreadable (a non-regular file
    or the deadline is named in `notes`). `dir_fd`: the record dir's validated handle (the locked reread, V2)."""
    try:
        raw, _size = _bounded(deadline, _read_file, path, READ_CAP, False, dir_fd)
        data = json.loads(raw.decode("utf-8", "replace"))
    except NotRead as e:
        if notes is not None:
            notes.append(NOT_READ_FMT % ("session record", path, e))
        return []
    except (OSError, ValueError):
        return []
    rows = data.get("sessions") if isinstance(data, dict) else None
    if not isinstance(rows, list):
        return []
    return [r for r in rows if isinstance(r, dict) and isinstance(r.get("transcript_path"), str) and r["transcript_path"]]


def record_dir_problem(path, create=False):
    """FIX 1 R4 (codex M2): the record dir of `path` must be a REAL directory directly under <pack>/round - never a link
    (it is not followed) and never a plain file. -> None when safe, else the reason. `create` makes the last component
    only (os.mkdir, never makedirs: <pack>/round itself is not ours to create)."""
    d = os.path.dirname(path)
    try:
        st = os.lstat(d)
    except FileNotFoundError:
        if not create:
            return None
        try:
            os.mkdir(d, 0o755)
        except FileExistsError:
            pass
        except OSError as e:
            return "cannot create it (%s)" % _clean(e.strerror or str(e))
        try:
            st = os.lstat(d)
        except OSError as e:
            return "unreadable (%s)" % _clean(e.strerror or str(e))
    except OSError as e:
        return "unreadable (%s)" % _clean(e.strerror or str(e))
    if stat.S_ISLNK(st.st_mode):
        return "it is a link (not followed)"
    if not stat.S_ISDIR(st.st_mode):
        return "it is not a directory (%s)" % _kind(st.st_mode)
    return None


_DIRFD_OK = None
# RULING-S1-RESTORE-WINDOWS: where the platform cannot record seat sessions safely (no directory-relative calls), the "seat worked
# after this card" check would be silently absent and a fresh seat would read absence as "no later work". This line is printed in
# its place, and the hook says it once when it refuses to record.
LATER_WORK_NOT_CHECKED = ("LATER WORK NOT CHECKED - this platform does not record seat sessions safely; open the seat's newest "
                          "session file before trusting this card.")


def _dirfd_capable():
    """TARGETED V2 (codex r2 M2): can this host do directory-relative open / stat / replace / unlink? stat / replace / unlink
    are tested by CALLING each one on a name that does not exist in this module's own folder (FileNotFoundError = supported),
    never read from os.supports_dir_fd - on this Python os.replace takes src_dir_fd / dst_dir_fd and is still not listed
    there. open is the exception (SAFEIO, integration-0.15.2): opening the probe name blocked the SessionStart hook when a
    FIFO sat there, so open is read from os.supports_dir_fd, whose os.open entry is the HAVE_OPENAT test os.open itself
    applies to dir_fd (the same table javis_safe_io trusts). Cached."""
    global _DIRFD_OK
    if _DIRFD_OK is not None:
        return _DIRFD_OK
    ok = False
    if hasattr(os, "O_DIRECTORY"):
        try:
            dfd = os.open(os.path.dirname(os.path.abspath(__file__)), os.O_RDONLY | os.O_DIRECTORY)
        except OSError:
            dfd = None
        if dfd is not None:
            probe = ".restore-card-dirfd-probe-%d-absent" % os.getpid()
            calls = (lambda: os.stat(probe, dir_fd=dfd, follow_symlinks=False),
                     lambda: os.replace(probe, probe + "2", src_dir_fd=dfd, dst_dir_fd=dfd),
                     lambda: os.unlink(probe, dir_fd=dfd))
            try:
                ok = os.open in os.supports_dir_fd   # SAFEIO: never open the probe name (see the docstring)
                for call in calls:
                    try:
                        call()
                        ok = False                   # the probe name exists - not a clean test; say no
                    except FileNotFoundError:
                        pass
                    except (NotImplementedError, TypeError, ValueError, OSError):
                        ok = False
            finally:
                os.close(dfd)
    _DIRFD_OK = ok
    return ok


def _open_record_dir(path):
    """One no-follow handle on the record's directory, validated: lstat says a real directory and fstat of the handle is
    the same (st_dev, st_ino). -> (dir, fd, identity). Raises NotRead when the host has no directory-relative calls or the
    directory is not what lstat saw."""
    if not _dirfd_capable():
        raise NotRead("no directory-relative file calls on this host - the record is never written by path")
    d = os.path.dirname(path)
    st = os.lstat(d)
    if not stat.S_ISDIR(st.st_mode):
        raise NotRead("record dir is not a directory (%s)" % _kind(st.st_mode))
    dfd = os.open(d, os.O_RDONLY | os.O_DIRECTORY | getattr(os, "O_NOFOLLOW", 0))
    fst = os.fstat(dfd)
    if not stat.S_ISDIR(fst.st_mode) or (fst.st_dev, fst.st_ino) != (st.st_dev, st.st_ino):
        os.close(dfd)
        raise NotRead("record dir changed while it was opened")
    return d, dfd, (st.st_dev, st.st_ino)


def _dir_handle(path):
    """The handle record_session holds in THIS thread for path's directory, or None."""
    h = getattr(_HOOK_STATE, "dirh", None)
    return h if h is not None and h[0] == os.path.dirname(path) else None


def _same_dir(h):
    """Is the record dir's NAME still the directory the handle was validated on (not a link, same st_dev / st_ino)?"""
    try:
        st = os.lstat(h[0])
    except OSError:
        return False
    return stat.S_ISDIR(st.st_mode) and (st.st_dev, st.st_ino) == h[2]


def _write_record(path, data):
    """Write `data` as path's base name THROUGH the directory handle record_session validated (V2): a temp file opened
    O_EXCL | O_NOFOLLOW relative to the handle, then replace relative to it. No handle, or the directory's name no longer
    being that directory (a link or another directory swapped in) = refused with OSError - there is no path-based branch."""
    h = _dir_handle(path)
    if h is None:
        raise OSError("no validated record-dir handle - not written by path")
    if not _same_dir(h):
        raise OSError("record dir changed (identity) - not written")
    dfd, base = h[1], os.path.basename(path)
    tmp = ".%s.%d.tmp" % (base, os.getpid())
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    fd = os.open(tmp, flags, 0o644, dir_fd=dfd)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        if not _same_dir(h):
            raise OSError("record dir changed (identity) - not written")
        os.replace(tmp, base, src_dir_fd=dfd, dst_dir_fd=dfd)
    except BaseException:
        try:
            os.unlink(tmp, dir_fd=dfd)
        except OSError:
            pass
        raise


def _lock_record(path, wait):
    """FIX 1 R5: an exclusive lock on '.<record>.lock' beside the record, opened O_NOFOLLOW (a link there is refused).
    Waits at most `wait` seconds. -> fd (locked) or None (busy, refused or no lock facility worked)."""
    lp = os.path.join(os.path.dirname(path), ".%s.lock" % os.path.basename(path))
    h = _dir_handle(path)                        # V2: relative to the held record-dir handle when there is one
    try:
        lflags = os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
        if h is None:
            fd = os.open(lp, lflags, 0o644)
        else:
            import javis_safe_io  # SAFEIO: imported where used (see the sys.path line at the top)
            fd = javis_safe_io.retry_birth(lambda: os.open(os.path.basename(lp), lflags, 0o644, dir_fd=h[1]))
    except OSError:
        return None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise OSError("lock is not a regular file")
        end = time.monotonic() + max(0.0, wait)
        while True:
            try:
                if _fcntl is not None:
                    _fcntl.flock(fd, _fcntl.LOCK_EX | _fcntl.LOCK_NB)
                elif _msvcrt is not None:
                    _msvcrt.locking(fd, _msvcrt.LK_NBLCK, 1)
                return fd
            except OSError:
                if time.monotonic() >= end:
                    raise
                time.sleep(0.02)
    except OSError:
        os.close(fd)
        return None


def _unlock_record(fd):
    try:
        if _fcntl is not None:
            _fcntl.flock(fd, _fcntl.LOCK_UN)
        elif _msvcrt is not None:
            os.lseek(fd, 0, os.SEEK_SET)
            _msvcrt.locking(fd, _msvcrt.LK_UNLCK, 1)
    except OSError:
        pass
    finally:
        os.close(fd)


def record_session(path, sessions, session_id, transcript_path, now=None):
    """Put the starting session first, bounded. Returns False instead of raising: a hook never breaks a session start.
    Writes only into a real record dir under <pack>/round (R4). R5: the read / merge / replace runs under an exclusive
    lock taken within the hook deadline and RE-READS the record under it, so two starts never erase each other; a busy
    lock past the deadline = this start is not recorded (the card was already printed).
    TARGETED V1 (codex r2 M1): no step starts without a remaining budget (the lock wait, the locked reread - now bounded by
    the same deadline - and the write); the reason a start is not recorded is kept for hook_run (_HOOK_STATE.why)."""
    _HOOK_STATE.why = None
    if not isinstance(transcript_path, str) or not transcript_path:
        return False
    deadline = getattr(_HOOK_STATE, "deadline", None)

    def no(why):
        _HOOK_STATE.why = why
        return False

    def spent():
        return deadline is not None and deadline.left() <= 0
    if spent():
        return no("deadline")
    prob = record_dir_problem(path, create=True)
    if prob:
        return no("record dir %s" % prob)
    if spent():
        return no("deadline")
    try:
        h = _open_record_dir(path)               # V2: ONE validated no-follow handle through lock, reread and replace
    except (NotRead, OSError) as e:
        return no("record dir handle: %s" % _clean(str(e))[:100])
    _HOOK_STATE.dirh = h
    try:
        return _record_locked(path, sessions, session_id, transcript_path, now, deadline, h, no, spent)
    finally:
        _HOOK_STATE.dirh = None
        os.close(h[1])


def _record_locked(path, sessions, session_id, transcript_path, now, deadline, h, no, spent):
    wait = RECORD_LOCK_WAIT_S if deadline is None else min(RECORD_LOCK_WAIT_S, max(0.0, deadline.left()))
    fd = _lock_record(path, wait)
    if fd is None:
        sys.stderr.write("[restore-card] session record busy or refused - this start is not recorded\n")
        return no("deadline" if spent() else "record busy or refused")
    try:
        if spent():
            return no("deadline")
        if not _same_dir(h):
            return no("record dir changed (identity)")
        current = read_sessions(path, deadline, None, h[1])
        if spent():                              # a reread cut by the deadline is never written over (it would drop rows)
            return no("deadline")
        keep = [{"session_id": session_id, "transcript_path": transcript_path,
                 "seen": int(time.time() if now is None else now)}]
        keep += [s for s in current if s.get("transcript_path") != transcript_path]
        have = {(s.get("session_id"), s.get("transcript_path")) for s in keep}
        keep += [s for s in (sessions or []) if isinstance(s, dict) and s.get("transcript_path")
                 and s["transcript_path"] != transcript_path and (s.get("session_id"), s["transcript_path"]) not in have]
        if spent():
            return no("deadline")
        _write_record(path, json.dumps({"sessions": keep[:SESSIONS_KEEP]}, ensure_ascii=False).encode("utf-8"))
        return True
    except OSError as e:
        return no("not written (%s)" % _clean(e.strerror or str(e))[:80])
    finally:
        _unlock_record(fd)


def _record_step(deadline, path, sessions, session_id, transcript_path, now):
    """Runs in _bounded's worker thread: the deadline is set in THIS thread (record_session reads it there). -> (ok, why)."""
    _HOOK_STATE.deadline = deadline
    ok = record_session(path, sessions, session_id, transcript_path, now)
    return ok, getattr(_HOOK_STATE, "why", None)


def record_bounded(path, sessions, session_id, transcript_path, now, deadline):
    """TARGETED V1: the whole recording - dir check, lock wait, locked reread, write - is ONE bounded step under the hook's
    deadline; a step still running when the deadline is reached is abandoned (its thread dies with the process; the record
    is replaced atomically or not at all). -> None (recorded, or nothing to record) or the reason it was not recorded."""
    if not isinstance(transcript_path, str) or not transcript_path:
        return None
    if deadline is not None and deadline.left() <= 0:
        return "deadline"
    try:
        ok, why = _bounded(deadline, _record_step, deadline, path, sessions, session_id, transcript_path, now)
    except NotRead:
        return "deadline"
    except Exception as e:  # noqa: BLE001 - a hook never breaks a session start
        return "error (%s)" % _clean(str(e))[:80]
    return None if ok else (why or "not recorded")


def newest_record(transcript_path, deadline=None, notes=None, info=None):
    """Epoch of the newest conversation record (user / assistant; a compaction summary row carries an unrelated time and is
    skipped) in the last TAIL_BYTES of a session file. None when the file is unreadable or holds none; a file that is not
    regular, or the deadline, is named in `notes`. `info` (a dict) gets "partial": True when the file is longer than what
    was read (R6: then None means 'not found in the part read', never 'none')."""
    try:
        raw, size = _bounded(deadline, _read_file, transcript_path, TAIL_BYTES, True)
        if info is not None:
            info["partial"] = size > TAIL_BYTES
    except NotRead as e:
        if notes is not None:
            notes.append(NOT_READ_FMT % ("session file", transcript_path, e))
        return None
    except (OSError, TypeError, ValueError):
        return None
    lines = raw.split(b"\n")
    if size > TAIL_BYTES:
        lines = lines[1:]
    best = None
    for line in lines:
        if b'"timestamp"' not in line:
            continue
        try:
            row = json.loads(line.decode("utf-8", "replace"))
        except ValueError:
            continue
        if not isinstance(row, dict) or row.get("type") not in ("user", "assistant") or row.get("isCompactSummary"):
            continue
        ep = _iso_epoch(row.get("timestamp"))
        if ep is not None and (best is None or ep > best):
            best = ep
    return best


def session_line(source, card_epoch, sessions, cur_path, deadline=None, notes=None):
    """One line: do the seat's own session files hold a conversation record after the card? On compact the session that
    is starting IS the earlier one; on startup / clear the starting file is new and is not counted."""
    paths = [cur_path] if (source == "compact" and cur_path) else []
    paths += [s["transcript_path"] for s in sessions if s.get("transcript_path") != cur_path]
    newest = None
    incomplete = []
    for p in paths[:SESSIONS_KEEP]:
        info = {}
        ep = newest_record(p, deadline, notes, info)
        if ep is None and info.get("partial"):
            incomplete.append(p)
        if ep is not None and (newest is None or ep > newest):
            newest = ep
    inc = ["INCOMPLETE - session file %s not fully read (no record in its last %d KiB) - cannot tell whether the seat "
           "worked after this card from it." % (_clean(p), TAIL_BYTES // 1024) for p in incomplete]
    if newest is not None and newest - card_epoch >= WORKED_AFTER_MIN_S:
        gap = newest - card_epoch
        return "\n".join(["THE SEAT WORKED %s AFTER THIS CARD (newest session record %s) - that work is NOT in the card "
                          "below." % (_dur(gap), _stamp_now(newest))] + inc)
    if inc:                                       # R6 (gemini m1): a partial file can hide later work - no 'ends before' claim
        return "\n".join(inc)
    if newest is None:
        return "Earlier session record not found - cannot tell whether the seat worked after this card."
    gap = newest - card_epoch
    return "Session records end %s %s the save (%s)." % (_dur(abs(gap)), "after" if gap >= 0 else "before",
                                                         _stamp_now(newest))


def split_cmd(cmd, nt=None):
    """FIX 1 R8 (gemini m3, codex C1): the ledger command as argv. POSIX: shlex rules. Windows (nt): shlex with posix=False
    keeps backslashes and spaces inside quotes but also keeps the quote characters - one matching pair of outer quotes is
    removed from each token, so a quoted 'C:\\Program Files\\...\\python.exe' reaches CreateProcess as a path. The Windows
    run itself is integration's (not measured here)."""
    nt = (os.name == "nt") if nt is None else nt
    if not nt:
        return shlex.split(cmd, posix=True)
    out = []
    for tok in shlex.split(cmd, posix=False):
        if len(tok) >= 2 and tok[0] == tok[-1] and tok[0] in "\"'":
            tok = tok[1:-1]
        out.append(tok)
    return out


def read_orders(role, stamp, cmd=None, path=None, deadline=None):
    """Read the optional ledger source. -> {"state": "absent" | "ok" | "error", "rows": [dict], "bad": int, "detail": str,
    "source": str}. Never raises. A command gets at most ORDERS_TIMEOUT_S and never more than the hook deadline leaves."""
    res = {"state": "absent", "rows": [], "bad": 0, "detail": "", "source": ""}
    if cmd:
        res["source"] = cmd
        limit = float(ORDERS_TIMEOUT_S)
        if deadline is not None:
            limit = min(limit, deadline.left())
            if limit <= 0.05:
                return dict(res, state="error", detail="NOT READ - the hook deadline was reached before the ledger command")
        try:
            argv = split_cmd(cmd) + ["--role", role, "--since", stamp or ""]
            p = subprocess.run(argv, input="", capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=limit)
        except subprocess.TimeoutExpired:
            return dict(res, state="error", detail="time-out %d s" % math.ceil(limit))
        except (OSError, ValueError) as e:
            return dict(res, state="error", detail=_clean(str(e))[:120])
        if p.returncode != 0:
            err = (p.stderr or "").strip().splitlines()
            return dict(res, state="error",
                        detail="rc %d%s" % (p.returncode, (": " + _clean(err[0])[:120]) if err else ""))
        text = p.stdout or ""
    elif path:
        res["source"] = path
        try:
            raw, size = _bounded(deadline, _read_file, path, READ_CAP + 1, True)
        except NotRead as e:
            return dict(res, state="error", detail=_clean("NOT READ - %s: %s" % (e, path))[:300])
        except OSError as e:
            return dict(res, state="error", detail=_clean(e.strerror or str(e))[:120])
        if size > READ_CAP:                        # R6 (codex M4): the newest rows are at the end - read the end, say the rest
            # raw = the byte before the window + the last READ_CAP bytes: the window's first line is whole only when that
            # byte ends a line
            whole_first = raw[:1] == b"\n"
            raw = raw[1:]
            if not whole_first:
                raw = raw.split(b"\n", 1)[1] if b"\n" in raw else b""
            res["incomplete"] = "the last %d of %d bytes were read" % (READ_CAP, size)
        text = raw.decode("utf-8", "replace")
    else:
        return res
    for line in text.split("\n"):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except ValueError:
            res["bad"] += 1
            continue
        if not isinstance(row, dict) or not isinstance(row.get("id"), str) or not row["id"].strip():
            res["bad"] += 1
            continue
        res["rows"].append(row)
    res["state"] = "ok"
    return res


class BadTime(ValueError):
    """An order time that is a number but not a finite time in range (codex M6: 1e999 became infinity)."""


def _order_epoch(value):
    """None = no time given (shown as 'time unknown'); a number must be finite and in EPOCH_MIN .. EPOCH_MAX, else BadTime."""
    if isinstance(value, bool):
        raise BadTime("a boolean is not a time")
    if isinstance(value, (int, float)):
        try:
            v = float(value)
        except OverflowError:
            raise BadTime("time out of range")
        if not math.isfinite(v) or not (EPOCH_MIN <= v < EPOCH_MAX):
            raise BadTime("time out of range")
        return v
    return _iso_epoch(value)


def _order_first_line(row):
    text = row.get("first_line")
    if not isinstance(text, str) or not text.strip():
        text = row.get("text") if isinstance(row.get("text"), str) else ""
    for line in text.replace("\r", "\n").split("\n"):
        if line.strip():
            return _clean(line.strip())
    return ""


_LEDGER = {}


def _ledger_mod():
    """U2: the ledger module beside this file, loaded by path once (python -I leaves the script folder off sys.path).
    None when the pack has no such module - then the old 'not installed' line is printed."""
    if "mod" not in _LEDGER:
        path = os.path.join(os.path.dirname(os.path.abspath(__file__)), LEDGER_MODULE)
        mod = None
        if os.path.isfile(path):
            import importlib.util
            spec = importlib.util.spec_from_file_location("restore_card_open_orders", path)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
        _LEDGER["mod"] = mod
    return _LEDGER["mod"]


def ledger_lines(role, pack, deadline, card_epoch, now):
    """U2: the seat's open owner orders from the pack's own ledger, or None when the pack has no ledger module. Bounded by the
    hook deadline; a read that fails or stalls is said in one line, never as 'no open orders'."""
    try:
        def summary():
            mod = _ledger_mod()
            if mod is None:
                return None, None
            return mod, mod.open_summary(pack or pack_dir(), role)
        mod, s = _bounded(deadline, summary)
    except NotRead as e:
        return ["OPEN OWNER ORDERS: NOT READ - the order ledger: %s - open orders are not shown." % e]
    except Exception as e:  # noqa: BLE001 - the card prints whatever happens to the ledger
        return ["OPEN OWNER ORDERS: ledger NOT READABLE (%s) - open orders are not shown." % _clean(str(e))[:160]]
    if mod is None:
        return None
    return mod.summary_lines(s, now=now, mark_after=card_epoch)


def orders_lines(res, stamp, card_epoch, room):
    """The 'received after this card' block as lines. Orders older than the card are not listed; the list shrinks to fit
    `room` characters (the card is never cut for it) and says how many it left out."""
    since = stamp or "an unreadable stamp"
    if res.get("state") == "absent":
        return ["RECEIVED AFTER THIS CARD: %s." % (NO_LEDGER_FMT % since)]
    if res.get("state") == "error":
        return ["RECEIVED AFTER THIS CARD: order ledger not readable (%s) - orders after %s are not shown."
                % (res.get("detail"), since)]
    if not isinstance(res.get("rows"), list):
        return ["RECEIVED AFTER THIS CARD: order ledger result unreadable - orders after %s are not shown." % since]
    source = _clean(str(res.get("source") or ""))[:200]
    rows, bad_rows = [], 0
    for row in res["rows"]:
        try:                                   # R2: one row that cannot be rendered never takes the block or the card
            ep = _order_epoch(row.get("at"))
            if ep is not None and card_epoch is not None and ep < card_epoch:
                continue
            first = _order_first_line(row)
            if len(first) > ORDER_LINE_CAP:
                first = "%s [first %d of %d characters]" % (first[:ORDER_LINE_CAP], ORDER_LINE_CAP, len(first))
            who = row.get("from") if isinstance(row.get("from"), str) and row["from"].strip() else "order"
            oid = _clean(row["id"].strip())
            if len(oid) > ORDER_ID_MAX:
                raise ValueError("id longer than %d characters" % ORDER_ID_MAX)
            line = "- %s %s %s: %s" % (oid, _stamp_now(ep) if ep is not None else "(time unknown)",
                                       _clean(who.strip())[:24], first)
        except Exception:  # noqa: BLE001 - counted and said in one WARNING line
            bad_rows += 1
            continue
        rows.append((ep, row, line))
    rows.sort(key=lambda r: (r[0] is None, r[0] or 0))
    bad = ("; %d unreadable ledger line(s) skipped" % res.get("bad", 0)) if res.get("bad") else ""
    warn = [BAD_ROWS_FMT % (bad_rows, source)] if bad_rows else []
    partial = res.get("incomplete")
    if partial:                                    # R6: never 'none' or a complete count from a partial read
        warn = ["INCOMPLETE - order ledger %s not fully read (%s) - an order in the unread part is not shown."
                % (source, partial)] + warn
    if not rows:
        if bad_rows or partial:
            return ["RECEIVED AFTER THIS CARD: INCOMPLETE - no order after %s in what could be read%s." % (since, bad)] + warn
        return ["RECEIVED AFTER THIS CARD: none - the order ledger lists no order after %s%s." % (since, bad)]
    head = ("RECEIVED AFTER THIS CARD - not in the card below (%d%s; id, time, first line verbatim; oldest first%s):"
            % (len(rows), " in the part read" if partial else "", bad))
    shown = [line for _ep, _row, line in rows[:ORDERS_MAX]]

    def tail_line(budget):
        """'(+N more: <id>, <id> - full list: <source>)' - the omitted ids WHOLE, as many as fit (R7), the rest counted."""
        rest = [_clean(r[1]["id"].strip()) for r in rows[len(shown):]]
        if not rest:
            return []
        end = " - full list: %s)" % source
        base = "(+%d more: " % len(rest)
        named, used = [], len(base) + len(end)
        for oid in rest:
            if used + len(oid) + 2 > budget:
                break
            named.append(oid)
            used += len(oid) + 2
        unnamed = len(rest) - len(named)
        text = base + ", ".join(named)
        if unnamed:
            text += "%s%d more not named here" % (", " if named else "", unnamed)
        return [text + end]

    def block():
        used = sum(len(x) + 1 for x in [head] + shown + warn)
        return [head] + shown + tail_line(max(0, room - used)) + warn

    while shown and sum(len(x) + 1 for x in block()) > room:
        shown.pop()
    lines = block()
    if not shown and sum(len(x) + 1 for x in lines) > room:   # not even the counting lines fit (a long folder name stands in them)
        lines = ["RECEIVED AFTER THIS CARD: %s%d more, not in the card below - no room to list them."
                 % ("INCOMPLETE - " if warn or bad else "", len(rows))]
    return lines


def hook_text(role, source, pack=None, cwd=None, now=None, sessions=None, cur_path=None, orders=None, deadline=None,
              notes=None, can_record=None):
    """The text the SessionStart hook prints. '' for resume / unknown role. `orders` is a callable(stamp) -> read_orders()
    result, or None for 'no ledger source'. Every read is bounded by `deadline` (one per hook start); a source that was not
    read is named, and the card is printed whatever happens to the other sources."""
    if source not in PRINT_SOURCES or not role:
        return ""
    deadline = deadline if deadline is not None else Deadline()
    notes = notes if notes is not None else []
    path = card_file(role, pack, cwd)
    try:
        raw, _size = _bounded(deadline, _read_file, path, READ_CAP)
        text = raw.decode("utf-8", "replace")
    except NotRead as e:
        return "[RESTORE CARD] role=%s source=%s: %s\n" % (role, source, NOT_READ_FMT % ("card file", path, e))
    except FileNotFoundError:
        return "[RESTORE CARD] role=%s source=%s: no card file at %s - nothing saved yet.\n" % (role, source, path)
    except OSError as e:
        return "[RESTORE CARD] role=%s source=%s: %s\n" % (role, source, NOT_READ_FMT % ("card file", path, _clean(str(e))[:120]))
    _pre, active, at_top, _rest, _hist = split_file(text)
    if active is None:
        return ("[RESTORE CARD] role=%s source=%s: %s holds no restore card block - read that file.\n"
                % (role, source, path))
    if callable(sessions):                       # TARGETED V1: the session record is read only once the card is in hand
        try:
            sessions = _bounded(deadline, sessions)
        except NotRead as e:
            notes.append(NOT_READ_FMT % ("session record", "(seat record)", e))
            sessions = []
        except Exception:  # noqa: BLE001 - the card is printed whatever happens to the record
            sessions = []
    card = parse_block(active)
    ep = _stamp_epoch(card["stamp"])
    t = time.time() if now is None else now
    lines = ["[RESTORE CARD] role=%s source=%s file=%s%s"
             % (role, source, path, "" if at_top else " (block not at the top of the file)")]
    if ep is None:
        lines.append("CARD SAVED: stamp missing or unreadable - age unknown.")
    elif t >= ep:
        lines.append("CARD SAVED %s - %s before this session start." % (card["stamp"], _dur(t - ep)))
    else:
        lines.append("CARD SAVED %s - %s AFTER this session start (check the clock)." % (card["stamp"], _dur(ep - t)))
    if can_record is None:
        can_record = _dirfd_capable()
    if not can_record:                           # RULING-S1-RESTORE-WINDOWS: said in place of the check, never silent
        lines.append(LATER_WORK_NOT_CHECKED)
    elif ep is not None:
        try:
            lines.append(session_line(source, ep, sessions or [], cur_path, deadline, notes))
        except Exception:  # noqa: BLE001 - the card is printed whatever happens to this line
            lines.append("Earlier session record not found - cannot tell whether the seat worked after this card.")
    lines += notes
    stamp = card["stamp"] if ep is not None else None
    try:
        res = orders(stamp) if callable(orders) else read_orders(role, stamp, deadline=deadline)
    except Exception as e:  # noqa: BLE001 - same rule
        res = {"state": "error", "rows": [], "bad": 0, "detail": _clean(str(e))[:120], "source": ""}
    body = card["body"]
    fixed = sum(len(x) + 1 for x in lines) + len(HOOK_NOTE) + 2
    # R7 (gemini m2): the room is computed from the body length the printer will REALLY print. A card that fits is never cut
    # for the block (15a-2 rule: fewer orders instead); a card too long to print whole is cut anyway, so the block keeps
    # ORDERS_MIN_ROOM instead of being emptied by the uncut length. A card fits when it leaves room for the block in its
    # shortest form; the lengths are those of the real lines, for the folder's name stands in them.
    room = HOOK_CAP - fixed - 1 - len(body)
    own = None
    if res.get("state") == "absent":             # U2: no explicit source -> the pack's own ledger, nothing for a user to set
        own = ledger_lines(role, pack, deadline, ep, t)
    try:
        if room < sum(len(x) + 1 for x in orders_lines(res, stamp, ep, 0)):
            room = ORDERS_MIN_ROOM
        lines += own if own is not None else orders_lines(res, stamp, ep, room)
    except Exception as e:  # noqa: BLE001 - R2: the card and the age line print whatever the ledger holds
        lines.append("RECEIVED AFTER THIS CARD: the order block could not be built (%s) - orders after %s are not shown."
                     % (_clean(str(e))[:120], stamp or "an unreadable stamp"))
    head = "\n".join(lines + [HOOK_NOTE]) + "\n\n"
    if len(head) + len(body) + 1 > HOOK_CAP:
        cut = "\n[... card cut at %d of %d characters - read the rest in %s]"
        room = max(HOOK_CAP - len(head) - 1 - len(cut % (HOOK_CAP, len(body), path)), 0)
        body = body[:room] + cut % (room, len(body), path)
    return head + body + "\n"


def hook_run(role, inp, pack=None, now=None, orders_cmd=None, orders_file=None, deadline=None, emit=None):
    """One SessionStart: print for startup / clear / compact, and remember the starting session for every source.
    TARGETED V1 (codex r2 M1, fatal F4 - the second stall of this unit, fixed by ORDER, not path by path): the card file is
    read first, the card text is built and handed to `emit` (main writes AND flushes it) before anything is recorded;
    recording is optional work after the card under the SAME deadline (record_bounded). A start that is not recorded says so
    after the card ("session not recorded: <why>"); resume prints nothing, so there it goes to stderr."""
    if not role:
        return ""
    deadline = deadline if deadline is not None else Deadline()
    _HOOK_STATE.deadline = deadline
    notes = []
    ppath = pointer_path(role, pack)
    box = {"sessions": [], "unsafe": None}
    can_record = _dirfd_capable()                # asked once, at the start, with the whole budget left

    def sessions():
        unsafe = record_dir_problem(ppath)
        if unsafe:                               # R4: never read or write the record through a link out of <pack>/round
            box["unsafe"] = unsafe
            notes.append("NOT RECORDED - the session record dir %s: %s; this start is not remembered."
                         % (os.path.dirname(ppath), unsafe))
            return []
        box["sessions"] = read_sessions(ppath, deadline, notes)
        return box["sessions"]
    cur = inp.get("transcript_path")
    text = hook_text(role, inp["source"], pack=pack, cwd=inp.get("cwd"), now=now, sessions=sessions, cur_path=cur,
                     orders=lambda stamp: read_orders(role, stamp, orders_cmd, orders_file, deadline),
                     deadline=deadline, notes=notes, can_record=can_record)
    if emit is not None:
        emit(text)
    if not can_record:                           # RULING-S1-RESTORE-WINDOWS: nothing is recorded; said exactly once per start
        if LATER_WORK_NOT_CHECKED in text:
            return text
        tail = "[RESTORE CARD] %s\n" % LATER_WORK_NOT_CHECKED
        if not text:
            sys.stderr.write(tail)
            return text
        if emit is not None:
            emit(tail)
        return text + tail
    why = None if box["unsafe"] else record_bounded(ppath, box["sessions"], inp.get("session_id"), cur, now, deadline)
    if not why:
        return text
    tail = "[RESTORE CARD] session not recorded: %s\n" % why
    if not text:
        sys.stderr.write(tail)
        return text
    if emit is not None:
        emit(tail)
    return text + tail


def _read_hook_input(stream):
    try:
        data = json.loads(stream.read(1024 * 1024) or "{}")
        if not isinstance(data, dict):
            raise ValueError("not an object")
    except Exception:  # noqa: BLE001 - malformed hook input restores as startup without a cwd (inject-context.sh rule)
        return {"source": "startup"}
    out = {"source": data.get("source") if isinstance(data.get("source"), str) else "startup"}
    for key in ("cwd", "session_id", "transcript_path"):
        if isinstance(data.get(key), str) and data.get(key):
            out[key] = data[key]
    return out


def _parse_now(value):
    """--now for replays and tests: an epoch number or a UTC stamp. None = the real clock."""
    if value is None:
        return None
    try:
        return float(value)
    except ValueError:
        return _iso_epoch(value)


# ── CLI ──────────────────────────────────────────────────────────────────────────────────────────────────────────
def _print_check(res, out):
    if res["ok"]:
        out.write("CHECK: OK (%s characters)\n" % res["chars"])
    else:
        out.write("CHECK: WARN %d (never blocks the clear; fix and save again only if time allows)\n" % len(res["warn"]))
        for w in res["warn"]:
            out.write("WARN: %s\n" % w)
    for s in res["skipped"]:
        out.write("SKIP: %s\n" % s)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="javis_restore_card.py", description="RESTORE CARD v1 tool")
    sub = ap.add_subparsers(dest="cmd")
    t = sub.add_parser("template")
    t.add_argument("--role")
    t.add_argument("--file")
    s = sub.add_parser("save")
    s.add_argument("--file", required=True)
    s.add_argument("--card")
    c = sub.add_parser("check")
    c.add_argument("--file", required=True)
    c.add_argument("--cycle-start", type=float)
    c.add_argument("--orders-json")
    h = sub.add_parser("hook")
    h.add_argument("--role")
    h.add_argument("--now")
    h.add_argument("--orders-cmd")
    h.add_argument("--orders-file")
    args = ap.parse_args(argv)
    out = sys.stdout
    if args.cmd == "template":
        role = args.role if args.role is not None else env_role()
        path = args.file or (card_file(role) if role else None)
        out.write(render_template(path))
        return 0
    if args.cmd == "save":
        if args.card:
            with open(args.card, "r", encoding="utf-8") as f:
                card = f.read()
        else:
            card = sys.stdin.read()
        rc, info = save(args.file, card)
        if rc:
            sys.stderr.write("NOT SAVED: %s\n" % info["error"])
            return rc
        out.write("SAVED %s saved=%s (%d -> %d bytes; previous card, if any, kept as history at the end)\n"
                  % (info["path"], info["stamp"], info["old_bytes"], info["new_bytes"]))
        _print_check(info["check"], out)
        return 0
    if args.cmd == "check":
        ids = None
        if args.orders_json:
            with open(args.orders_json, "r", encoding="utf-8") as f:
                ids = [str(x) for x in json.load(f)]
        res = check_file(args.file, cycle_start=args.cycle_start, open_order_ids=ids)
        _print_check(res, out)
        return 0 if res["ok"] else 3
    if args.cmd == "hook":
        try:
            role = args.role if args.role is not None else env_role()
            deadline = Deadline()
            try:
                inp = _bounded(deadline, _read_hook_input, sys.stdin)
            except NotRead:
                inp = {"source": "startup"}
            def emit(text):
                if text:
                    out.write(text)
                    out.flush()
            hook_run(role.strip(), inp, now=_parse_now(args.now),
                     orders_cmd=args.orders_cmd or os.environ.get(ORDERS_ENV_CMD, "").strip() or None,
                     orders_file=args.orders_file or os.environ.get(ORDERS_ENV_FILE, "").strip() or None,
                     deadline=deadline, emit=emit)
        except Exception as e:  # noqa: BLE001 - a hook never breaks a session start
            sys.stderr.write("[restore-card] hook degraded: %s\n" % e)
        return 0
    ap.print_help()
    return 2


if __name__ == "__main__":
    sys.exit(main())
