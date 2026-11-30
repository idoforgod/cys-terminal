#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_context_fold.py - the work-context store of a lane: a MAP of what each seat worked on, per day (unit 20).

WHAT IT IS. The owner asked for a store of the work context of every department and every member of staff "like a
book's table of contents, a map". An entry says what a seat worked on, for which order, in what state, and WHERE THE
RECORDS ARE. It copies nothing from a record except a label of at most 40 characters and counts. It is folded by code
from records that already exist (the delivery ledger, message files, tickets, the head's dated cards, verdict files,
commits, the per-turn history of the TODO files, and the daemon's queue files for lines queued and undelivered). No seat
writes here and no model is called.

THE THREE RULES THE CODE HOLDS (each has a test):
  1. UNKNOWN IS AN ANSWER. A role comes from role_source (one consistent view or "unknown"). A seat whose role is not
     shown gets an entry under seat/_role-unknown/, never under a role.
  2. AN ENTRY NEVER STATES AN ABSENCE. It is folded from a view that is not whole (a typed message keeps 64 characters
     in the ledger and cannot be linked to a unit), so it never says "no", "none", "only", "last" or "never" about
     work. It names its SOURCE in every heading and prints the count of what it could not attribute. entry_violations()
     is run on every entry before it is written; an entry that breaks the rule is not written.
  3. NOTHING IS LOST AND NOTHING LEAVES THE STORE ROOT. Row intake is append-only; an entry is created once, with an
     exclusive create; the one place a file is replaced (a repeated fold of the same day) keeps the file it displaced
     under a name of its own. The fold removes no file. Every write goes through the lane key's held store root.

LAYOUT (below <pack>/round/CONTEXT):
  _intake/<day>.jsonl          ledger rows of that local day, reduced (time, origin, seats, hash, length, label)
  _intake/_cursor.jsonl        where the last gate run stopped in the ledger
  _role-map/<day>.json         the role of every seat that day, with the deliveries each role was proven for
  seat/<role>/<day>.md|.json   the daily entry and its sidecar (the same pointers, for code)
  seat/_role-unknown/...       seats whose role is not shown
  dept/<day>.md|.json          one line per seat entry
  _fold-log.jsonl              one line per gate run and per day folded or not folded, with the reason

USAGE
  javis_context_fold.py --ledger L --pack P --socket S --out <P>/round/CONTEXT --date YYYY-MM-DD [--json]
      fold one day now, from the ledger and the intake files (a repeated fold replaces and keeps what it displaced)
  javis_context_fold.py --ledger L --pack P --socket S --out <P>/round/CONTEXT --gate [--json]
      the interval gate (every 30 minutes): take the lock, take in the new ledger rows, close every finished day
The four lane arguments have no defaults: lane_key refuses another lane, a link on the path, a caller that is not
under the lane's daemon (exit 9, nothing written).
  javis_context_fold.py --lane-auto --gate [--json]
      the daemon's schedule row (one text for every lane): the four lane values come from the environment the lane's
      daemon gives a command job (lane_key.lane_args_from_env; stderr names where each came from), then the same checks
"""
import argparse
import errno
import fcntl
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
_CTX = os.path.join(HERE, "ctxstore")
sys.dont_write_bytecode = True  # SEAL-1 layer 4: the sibling imports below write no __pycache__, whatever the caller's env
if _CTX not in sys.path:
    sys.path.insert(0, _CTX)
if HERE not in sys.path:       # -I leaves this folder off the path; javis_safe_io (imported where used) sits in it
    sys.path.append(HERE)
import lane_key as LK       # noqa: E402
import role_source as RS    # noqa: E402
import confined as CF       # noqa: E402

LABEL_MAX = 40
HASH_CAP = 262144                 # message files are small; larger files are not candidates for a content-hash link
LINK_ROOTS = ("_evidence", "_owner_orders", "_reviews", "clear-memory")   # with the tickets-* folders (FIX 1b: + the last two)
PARTIAL_ROOT_MIN = 6              # FIX 1b: a preview ending in at least these first characters of the pack root starts a path
SUBPROCESS_TIMEOUT_S = 30.0       # FIX 2 C10: every subprocess the fold runs ends by then (CYS_CONTEXT_SUBPROCESS_TIMEOUT_S)
CARDS_CAP = 128 * 1024 * 1024     # FIX 2 C10: round/SESSION_STATE.md is read whole, up to this size
REDUCE_V = 2                      # U1: the reduction of a ledger row this code writes (2 = with C8's "pre"); an intake row
                                  # without it was taken in by an older code and is re-reduced from its raw record
PREVIEW_CUT = 64                  # the ledger keeps the first 64 characters of a message (a wrapped line or a digest part: 24)
POINTER_HASH_CAP = 16 * 1024 * 1024
UNKNOWN_DIR = "_role-unknown"
# The folder that holds the seat entries below the store root (layout 3.1). The binding of the INHERITED tests of the
# department tool sets it to "" - their assertions name <out>/<role>/<day>.md, and an assertion that a file does NOT
# exist would otherwise pass for the wrong reason. Nothing else changes for them.
SEAT_DIR = "seat"
LOCK_NAME = ".fold.lock"
LOG_NAME = "_fold-log.jsonl"
MASTER_TAGS = ("head", "master")
RX_LABEL = re.compile(r"^\[([^\]\n]{1,80})\]")
RX_CTRL = re.compile(r"\x1b\[[0-9;]*[~A-Za-z]|[\x00-\x08\x0b\x0c\x0e-\x1f]")
RX_REL = re.compile(r"(?<![A-Za-z0-9_/.~-])round/[A-Za-z0-9_./@:+-]+")
RX_ABS = re.compile(r"(?<![A-Za-z0-9_.~-])(?:/[A-Za-z0-9_.@:+-]+){2,}|~/[A-Za-z0-9_./@:+-]+")
RX_OID = re.compile(r"\bO-\d{8}T\d{6}Z-[0-9a-f]{8}\b")
RX_HEX = re.compile(r"\b[0-9a-f]{7,40}\b")
RX_CARD = re.compile(r"^- \[(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2}:\d{2})[+-]\d{4}\] \[([^\]]+)\]")
RX_TICKETFILE = re.compile(r"^(?:TICKET|ADDENDUM|RULING)-[A-Za-z0-9._-]+\.md$")
RX_DIGEST = re.compile(r"^\[큐 다이제스트 (\d+)건")     # the daemon's digest head: "[큐 다이제스트 N건 · 발신 <sender>]"
RX_PART = re.compile(r"^\[(\d+)/(\d+)\] ")              # a digest part row: "[k/N] <the part's text>"
RX_TITLE = re.compile(r"^#\s+(?:TICKET|ADDENDUM\s+\d+\s+to\s+TICKET|RULING)\s+([A-Za-z0-9][A-Za-z0-9._-]*)")

# ---- rule 2: the shapes an entry may not contain ---------------------------------------------------------------
# Checked on the entry's own words: labels (text inside [...], copied from a record) and paths are masked first.
FORBIDDEN_SHAPES = (
    ("no-work", re.compile(r"\bno (?:line|lines|evidence|work|act|acts|own|sent|message|messages)\b", re.I)),
    ("none", re.compile(r"\bnone\b", re.I)),
    ("only", re.compile(r"\bonly\b", re.I)),
    ("last", re.compile(r"\b(?:last|latest|final)\b", re.I)),
    ("nothing", re.compile(r"\bnothing\b", re.I)),
    ("never", re.compile(r"\bnever\b", re.I)),
    ("did-not", re.compile(r"\b(?:did|does|has|have|had|was|were) not\b", re.I)),
    ("not-worked", re.compile(r"\bnot (?:worked|done|sent|started|touched)\b", re.I)),
)
RX_MASK_LABEL = re.compile(r"\[[^\]\n]*\]")
RX_MASK_UNIT = re.compile(r"\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+\b")     # FIX 2 C8 (3d): a unit id (S1-FINAL-GATE) is a name
RX_MASK_PATH = re.compile(r"(?:(?<![A-Za-z0-9_.~-])(?:/[^\s|;,)]+)+|~/[^\s|;,)]+|\bround/[^\s|;,)]+)")
STATE_HEADING = "## STATE AT END OF DAY"
RX_TIME = re.compile(r"\b\d\d:\d\d:\d\d\b")
RX_GAP = re.compile(r"\bgap \d+ h \d\d min\b")


def entry_violations(text):
    """[(line number, rule, line)] - the places where an entry breaks rule 2, or a state pointer has no time or gap."""
    out, in_state = [], False
    for i, line in enumerate(text.split("\n"), 1):
        if line.startswith("## "):
            in_state = line.startswith(STATE_HEADING)
        own = RX_MASK_UNIT.sub("<unit>", RX_MASK_PATH.sub("<path>", RX_MASK_LABEL.sub("[label]", line)))
        for name, rx in FORBIDDEN_SHAPES:
            if rx.search(own):
                out.append((i, name, line))
        # FIX 2 C8 follow-up: a line that says a state is NOT SHOWN points at no state (it names where to look); every
        # real state pointer still needs its time and its gap
        if in_state and line.startswith("  - ") and "<path>" in own and not line[4:].startswith("not shown"):
            if not RX_TIME.search(own):
                out.append((i, "state-pointer-without-time", line))
            if not RX_GAP.search(own):
                out.append((i, "state-pointer-without-gap", line))
    return out


def entry_pointers(text):
    """The paths an entry points at: pack-relative (round/...) and absolute ones, as written."""
    found = []
    for line in text.split("\n"):
        own = RX_MASK_LABEL.sub("[label]", line)
        for m in RX_REL.finditer(own):
            found.append(m.group(0).rstrip(".:;,'\"`)]}"))
        for m in RX_ABS.finditer(own):
            p = m.group(0).rstrip(".:;,'\"`)]}")
            if not p.startswith("~/"):
                found.append(p)
    return list(dict.fromkeys(found))


# ---- small helpers ---------------------------------------------------------------------------------------------
def day_bounds(date):
    t0 = time.mktime(time.strptime(date + " 00:00:00", "%Y-%m-%d %H:%M:%S"))
    t1 = time.mktime(time.strptime(time.strftime("%Y-%m-%d", time.localtime(t0 + 86400 + 7200)) + " 00:00:00",
                                   "%Y-%m-%d %H:%M:%S"))
    return t0, t1


def day_of(ts):
    return time.strftime("%Y-%m-%d", time.localtime(ts))


def hm(ts):
    return time.strftime("%H:%M:%S", time.localtime(ts))


def gap(ts, t1):
    s = max(0, int(t1 - ts))
    return "gap %d h %02d min" % (s // 3600, (s % 3600) // 60)


def clean(preview):
    return RX_CTRL.sub("", preview or "").lstrip()


def label_of(preview):
    m = RX_LABEL.match(clean(preview))
    return (m.group(1) if m else "unlabelled")[:LABEL_MAX]


def todo_name(role):
    return role.upper().replace("-", "_") + "_TODO.md"


def sha_bytes(b):
    return hashlib.sha256(b).hexdigest()


class Lane(object):
    """What one fold needs to know about the lane, set once from the lane key."""

    def __init__(self, lk, aliases=()):
        self.lk = lk
        self.pack = lk.pack
        self.round = os.path.join(lk.pack, "round")
        self.root = lk.root
        self.out = lk.out
        self.home = LK._home()
        # records may name the pack by another root (a pack that was moved or restored): --pack-alias OLD maps it
        self.aliases = [a.rstrip("/") for a in aliases if a]
        self.barred = [os.path.join(self.home, d) for d in
                       ("Desktop", "Documents", os.path.join("Library", "Mobile Documents"),
                        os.path.join("Library", "CloudStorage"))]
        lh = os.path.join(self.home, ".cys", "state", "lane-history", os.path.basename(lk.pack) + ".git")
        self.lane_git = lh if os.path.isdir(lh) else None

    def norm(self, raw):
        """A path as written in a record -> an absolute path in THIS pack where it names the pack."""
        p = raw.rstrip(".:;,'\"`)]}")
        if p.startswith("~/"):
            p = os.path.join(self.home, p[2:])
        elif p.startswith("round/"):
            p = os.path.join(self.pack, p)
        return os.path.normpath(self.alias(p))

    def alias(self, p):
        for a in self.aliases:
            if p == a or p.startswith(a + "/"):
                return self.pack + p[len(a):]
        return p

    def rel(self, p):
        """How a pointer is printed: from the pack root when it is inside the pack, else as it is."""
        return p[len(self.pack) + 1:] if p.startswith(self.pack + "/") else p

    def state_of(self, p):
        """'exists' | 'missing' | 'barred' (a cloud-managed tree: not looked at, by rule)."""
        for b in self.barred:
            if p == b or p.startswith(b + os.sep):
                return "barred"
        return "exists" if os.path.lexists(p) else "missing"

    def store(self, *parts):
        return os.path.join(self.out, *parts)


# ---- writes: append-only, create-once, and the ONE replace ------------------------------------------------------
def _dirfd_of(root, path, create=True):
    comps = root._parts(path)
    return root._dir_of(comps, create, path), comps[-1]


def append_line(root, path, text):
    """Append one line to a file this fold VERIFIED (FIX 2 C3). Opened O_APPEND, no link followed, non-blocking (a FIFO
    with no reader refuses at once instead of holding the gate and its lock); written only when the OPEN handle is a
    regular file with one name (st_nlink == 1: no hard link into another store) and the same device and inode as the
    name in its held folder. Anything else is refused (CF.Refused) and nothing is written. Returns the size after."""
    import javis_safe_io
    d, name = _dirfd_of(root, path)
    try:
        try:
            fd = javis_safe_io.retry_birth(lambda: os.open(name, os.O_WRONLY | os.O_CREAT | os.O_APPEND | os.O_NOFOLLOW | os.O_NONBLOCK | CF._CLOEXEC, 0o644, dir_fd=d))
        except OSError as e:
            if e.errno in (errno.ELOOP, errno.EMLINK):
                raise CF.Refused("%s is a link - not appended to" % path)
            if e.errno in (errno.ENXIO, errno.EAGAIN, errno.EWOULDBLOCK):
                raise CF.Refused("%s is not a regular file (a FIFO or a device) - not appended to" % path)
            raise
        try:
            st = os.fstat(fd)
            if not stat.S_ISREG(st.st_mode):
                raise CF.Refused("%s is not a regular file - not appended to" % path)
            if st.st_nlink != 1:
                raise CF.Refused("%s has %d names (a hard link) - not appended to" % (path, st.st_nlink))
            ln = os.stat(name, dir_fd=d, follow_symlinks=False)
            if (ln.st_dev, ln.st_ino) != (st.st_dev, st.st_ino):
                raise CF.Refused("%s changed between its open and its check - not appended to" % path)
            os.write(fd, (text.rstrip("\n") + "\n").encode("utf-8"))
            return os.fstat(fd).st_size
        finally:
            os.close(fd)
    finally:
        os.close(d)


def create_once(root, path, text):
    """Create a record that must not exist yet (O_EXCL). Returns True, or False when a file is already there."""
    d, name = _dirfd_of(root, path)
    try:
        try:
            fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | CF._CLOEXEC, 0o644, dir_fd=d)
        except FileExistsError:
            return False
        with os.fdopen(fd, "wb") as fh:
            fh.write(text.encode("utf-8"))
        return True
    finally:
        os.close(d)


def replace_keep(root, path, text, stamp):
    """THE ONE PLACE A FILE OF THE STORE IS REPLACED (a repeated fold of the same day).
    The new text is written under a fresh hidden name and swapped in (the record is never missing). The file that was
    displaced is then given a name of its own, <name>.displaced-<stamp>[.n], with an exclusive rename - it is NEVER
    unlinked and NEVER compared: a writer that still holds it writes into a file that has a name.
    Returns (state, kept path or None): 'created' | 'same' (the bytes were already there, nothing written) | 'replaced'."""
    old = root.read_text(path)
    if old is not None and old == text:
        return "same", None
    if old is None and create_once(root, path, text):
        return "created", None
    d, name = _dirfd_of(root, path)
    tmp = ".%s.%d.%s.new" % (name, os.getpid(), os.urandom(6).hex())
    try:
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | CF._CLOEXEC, 0o644, dir_fd=d)
        with os.fdopen(fd, "wb") as fh:
            fh.write(text.encode("utf-8"))
        for _ in range(3):
            try:
                CF._renameat(d, tmp, name, CF.RENAME_SWAP)  # ours is the record; the displaced file is at tmp
                break
            except FileNotFoundError:                     # FIX 2 C9: the record was gone at the swap - ours becomes it
                try:
                    CF._renameat(d, tmp, name, CF.RENAME_EXCL)
                    return "created", None
                except FileExistsError:                   # it came back meanwhile: swap again
                    continue
        else:
            return "replaced", os.path.join(os.path.dirname(path), tmp)   # ours keeps a name of its own, never removed
        stem = "%s.displaced-%s" % (name, stamp)
        for i in range(1000):
            cand = stem if i == 0 else "%s.%d" % (stem, i)
            try:
                CF._renameat(d, tmp, cand, CF.RENAME_EXCL)
                return "replaced", os.path.join(os.path.dirname(path), cand)
            except FileExistsError:
                continue
        return "replaced", os.path.join(os.path.dirname(path), tmp)   # still a named file, never removed
    finally:
        os.close(d)


def list_names(root, path):
    """Names in a folder below the store root, read through the held handle (no link followed); [] when absent."""
    comps = root._parts(os.path.join(path, "x"))
    d = root._dir_of(comps, False, path)
    if d is None:
        return []
    try:
        return sorted(os.listdir(d))
    finally:
        os.close(d)


RESERVED = {"dept", "company", "_intake", "_role-map"}
REFUSED_TEXTS = []          # texts a writer did not write because they broke rule 2 (reported by the run that met them)


def role_dirs(lane):
    """The role folders of the seat entries: directories (checked through the held handle, no link followed) below
    SEAT_DIR, without the store's own folders - SEAT_DIR may be the store root itself (the inherited tests' binding)."""
    path = lane.store(SEAT_DIR)
    comps = lane.root._parts(os.path.join(path, "x"))
    d = lane.root._dir_of(comps, False, path)
    if d is None:
        return []
    try:
        out = []
        for n in sorted(os.listdir(d)):
            if n in RESERVED or n.startswith("."):
                continue
            if stat.S_ISDIR(os.stat(n, dir_fd=d, follow_symlinks=False).st_mode):
                out.append(n)
        return out
    finally:
        os.close(d)


def read_jsonl(root, path):
    t = root.read_text(path, errors="replace")
    rows = []
    for ln in (t or "").split("\n"):
        ln = ln.strip()
        if ln:
            try:
                rows.append(json.loads(ln))
            except ValueError:
                continue
    return rows


def dumps(o):
    return json.dumps(o, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


# ---- the ledger: rows, reduced ----------------------------------------------------------------------------------
def reduce_row(d, roots):
    """A ledger row -> what the fold keeps of it (rule: a label of at most 40 characters and counts; a path is a
    pointer). None for a row without a time and for a delivery receipt (it repeats its row)."""
    ts = d.get("ts_epoch")
    if not isinstance(ts, (int, float)) or d.get("origin") == "queue_receipt":
        return None
    r = {"t": float(ts), "o": d.get("origin") or "?"}
    if r["o"] == "boot":
        if isinstance(d.get("daemon_epoch"), (int, float)):
            r["e"] = d["daemon_epoch"]
        return r
    r["v"] = REDUCE_V
    if d.get("surface") is not None:
        r["s"] = str(d["surface"])
    if d.get("from") not in (None, "None", ""):
        r["f"] = str(d["from"])
    if d.get("sha256"):
        r["h"] = d["sha256"]
    if isinstance(d.get("chars"), int):
        r["c"] = d["chars"]
    if r["o"] == "queue_tombstone":           # an undelivered line whose receiver closed (FIX 1a): when it was queued, why
        if isinstance(d.get("enqueued_at"), (int, float)):
            r["q"] = float(d["enqueued_at"])
        if d.get("text_sha256"):
            r["x"] = d["text_sha256"]
        if d.get("reason"):
            r["why"] = str(d["reason"])[:LABEL_MAX]
        if d.get("queue_entry_id"):
            r["id"] = str(d["queue_entry_id"])[:80]
    pv = clean(d.get("preview"))
    r["l"] = label_of(pv)
    m = RX_DIGEST.match(pv)                   # FIX 1c: a queue digest (its whole or its header row) and its part rows
    if m:
        r["dg"] = int(m.group(1))
    else:
        m = RX_PART.match(pv)
        if m:
            r["pk"], r["pl"] = "%s/%s" % (m.group(1), m.group(2)), label_of(pv[m.end():])
    cut = [i for i in (pv.find(x + "/") for x in roots) if i >= 0]
    if cut:                                   # the start of a path the message names (cut at 64 chars by the ledger)
        r["u"], r["i"] = pv[min(cut):], min(cut)
    elif len(d.get("preview") or "") >= PREVIEW_CUT and isinstance(d.get("chars"), int) and d["chars"] > PREVIEW_CUT:
        # FIX 1b: the ledger cut the path INSIDE the pack root ("... | /Users/<name>/"). Only on the ledger's full cut: a
        # shorter preview is a whole short text, a digest part or a wrapped line of a long delivery (24 characters kept),
        # and such a row need not end with the path its last characters start (rig 2026-11-22 18:47:51).
        for x in roots:
            R = x + "/"
            for k in range(len(R) - 1, PARTIAL_ROOT_MIN - 1, -1):
                if pv.endswith(R[:k]) and (len(pv) == k or pv[-k - 1] in " |:([\t"):
                    if "u" not in r or k > len(r["u"]):
                        r["u"], r["i"] = R[:k], len(pv) - k
                    break
    if "u" in r and (d.get("preview") or "") == pv:
        r["pre"] = pv[:r["i"]]                # FIX 2 C8 (3c): the message's start, to PROVE the cut path by its hash
    return r


def read_ledger(lk, roots):
    """(reduced rows oldest first, per-generation info) from the handles the lane key validated."""
    gens, rows = [], []
    for path, fd in reversed(LK.bound_ledgers(lk)):         # the rotated part first
        info = {"path": path, "exists": fd is not None, "rows": 0, "receipts": 0, "bytes": None}
        if fd is not None:
            info["bytes"] = os.fstat(fd).st_size
            os.lseek(fd, 0, os.SEEK_SET)
            with os.fdopen(os.dup(fd), "rb") as fh:
                for ln in fh:
                    ln = ln.strip()
                    if not ln:
                        continue
                    try:
                        d = json.loads(ln)
                    except ValueError:
                        continue
                    if d.get("origin") == "queue_receipt":
                        info["receipts"] += 1
                        continue
                    r = reduce_row(d, roots)
                    if r is not None:
                        rows.append(r)
                        info["rows"] += 1
        gens.append(info)
    return rows, gens


def row_key(r):
    return (r["t"], r.get("o"), r.get("s"), r.get("f"), r.get("h"), r.get("l"))


# ---- the second source of sent lines: lines a seat queued that were undelivered (FIX 1a) -----------------------
QUEUE_FILES = (("queue-state.json", "queued"), ("queue-expired.json", "expired"))
TOMBSTONE_STATE = {"surface_closed": "receiver closed", "expired": "expired, then its receiver closed"}


def read_undelivered(lane, t0, t1, rows):
    """(lines queued in [t0, t1) by a seat that were undelivered when read, {sender: lines revived}, {file: read|unreadable}).
    The ledger records a line when it is DELIVERED. A line that is not is in one of three places, by its state: the
    queue (queue-state.json - a line queued late in the day is still there when the gate closes the day after midnight),
    queue-expired.json (its time ran out), or a tombstone row of the ledger (its receiver closed: the row keeps the
    text's hash, not the text). The queue files are read through the lane key's held state folder, no link followed."""
    items, revived, seen, read = [], {}, set(), {}
    for name, state in QUEUE_FILES:
        txt = RS._state_text(lane.lk.state, name)
        try:
            data = json.loads(txt) if txt is not None else None
        except ValueError:
            data = None
        read[name] = "read" if isinstance(data, list) else "unreadable"
        for d in data if isinstance(data, list) else []:
            frm, t = d.get("from"), d.get("enqueued_at")
            if not (isinstance(frm, str) and frm.startswith("surface:") and isinstance(t, (int, float)) and t0 <= t < t1):
                continue
            sid = frm[len("surface:"):]
            if d.get("revived_at") is not None:          # back in the queue: the queue or the ledger holds it now
                revived[sid] = revived.get(sid, 0) + 1
                continue
            key = d.get("id") or (sid, t)
            if key in seen:
                continue
            seen.add(key)
            text = d["text"] if isinstance(d.get("text"), str) else ""
            items.append({"t": float(t), "f": sid, "s": str(d.get("surface_id")), "l": label_of(text), "c": len(text),
                          "h": sha_bytes(text.encode("utf-8")), "state": state,
                          "src": os.path.join(lane.lk.state_dir, name), "id": d.get("id")})
    for r in rows:
        if r["o"] == "queue_tombstone" and r.get("f") and isinstance(r.get("q"), (int, float)) and t0 <= r["q"] < t1:
            key = r.get("id") or (r["f"], r["q"])
            if key in seen:
                continue
            seen.add(key)
            items.append({"t": r["q"], "f": r["f"], "s": r.get("s"), "l": None, "c": r.get("c"), "h": r.get("x"),
                          "state": TOMBSTONE_STATE.get(r.get("why"), "tombstone [%s]" % r.get("why") if r.get("why") else "tombstone"),
                          "src": "ledger tombstone row", "id": r.get("id")})
    items.sort(key=lambda x: (x["t"], x["f"], str(x["id"])))
    return items, revived, read


def open_digests(rows):
    """FIX 1c: a queue digest is opened into its parts. The ledger writes one digest delivery as the whole (with the
    sender), a header row and one row per part ("[k/N] ...", no sender), all with one time and one receiver. When all N
    parts are there, the parts are the lines - each with the digest's sender and its own label - and the whole and the
    header are not counted. A digest whose parts are not all in the ledger stays one line."""
    groups = {}
    for i, r in enumerate(rows):
        if r.get("dg") or r.get("pk"):
            groups.setdefault((r.get("s"), r["t"]), []).append(i)
    drop, repl = set(), {}
    for idx in groups.values():
        dg = [i for i in idx if rows[i].get("dg")]
        if not dg:
            continue
        n = rows[dg[0]]["dg"]
        parts = {rows[i]["pk"]: i for i in idx if rows[i].get("pk") and not rows[i].get("f")}
        if set(parts) != {"%d/%d" % (k, n) for k in range(1, n + 1)}:
            continue
        frm = next((rows[i]["f"] for i in dg if rows[i].get("f")), None)
        # FIX 2 C8 (3b): the daemon merges a digest PER SENDER and writes that sender in the header (cysd governance.rs,
        # "발신자별 병합 배달"); a part takes the whole's sender only when the header names exactly that sender
        if frm and not any(re.search(r"발신 surface:%s$" % re.escape(frm), rows[i].get("l") or "") for i in dg if rows[i].get("f") == frm):
            frm = None
        drop.update(dg)
        for k, i in parts.items():
            r = dict(rows[i], dgp=k)
            if frm:
                r["f"] = frm
            r["l"] = r["pl"] if r.get("pl") not in (None, "unlabelled") else "part %s of a queue digest" % k
            repl[i] = r
    return [repl.get(i, r) for i, r in enumerate(rows) if i not in drop]


def rows_of_day(lane, date, ledger_rows):
    """The day's rows: the intake file (rows a gate run already took in) joined with the ledger, each delivery once.
    U1: when the intake and the ledger both hold a delivery, the ledger's row - the raw record reduced by THIS code - is
    kept: it is the richer one (an intake row an older code took in lacks fields such as C8's "pre"). Never by order."""
    t0, t1 = day_bounds(date)
    by = {}
    for r in read_jsonl(lane.root, lane.store("_intake", date + ".jsonl")):
        if t0 <= r["t"] < t1:
            by.setdefault(row_key(r), r)
    for r in ledger_rows:
        if t0 <= r["t"] < t1:
            by[row_key(r)] = r
    out = list(by.values())
    out.sort(key=lambda r: r["t"])
    return out


def is_old_row(r):
    return r.get("o") != "boot" and not (isinstance(r.get("v"), int) and r["v"] >= REDUCE_V)


# ---- the records the map points at ------------------------------------------------------------------------------
class Records(object):
    """One walk of the lane's record folders for one fold: content hashes of small files, names and times of all."""

    def __init__(self, lane, since):
        self.lane = lane
        rnd = lane.round
        names = sorted(os.listdir(rnd)) if os.path.isdir(rnd) else []
        self.tdirs = [d for d in names if d.startswith("tickets-") and os.path.isdir(os.path.join(rnd, d))]
        self.roots = [os.path.join(rnd, d) for d in self.tdirs + list(LINK_ROOTS)
                      if os.path.isdir(os.path.join(rnd, d))]
        self.by_hash, self.files, self.walked, self.hashed = {}, [], 0, 0
        self._small, self._pre = [], {}           # FIX 1c: the hashed files, and their hashes behind a digest part's "[k/N] "
        self._by_len = None                       # FIX 2 C8: the walked files by path length (for the proven cut-path link)
        for root in self.roots:
            for dp, dn, fn in os.walk(root):
                dn.sort()
                for f in sorted(fn):
                    p = os.path.join(dp, f)
                    try:
                        st = os.lstat(p)
                    except OSError:
                        continue
                    if not stat.S_ISREG(st.st_mode):
                        continue
                    self.walked += 1
                    self.files.append((p, st.st_mtime))
                    if st.st_mtime >= since and 0 < st.st_size <= HASH_CAP:
                        b = read_file(p, HASH_CAP)
                        if b is None:
                            continue
                        self.hashed += 1
                        self._small.append(p)
                        for v in (b, b.rstrip(b"\n"), b.rstrip()):
                            self.by_hash.setdefault(sha_bytes(v), p)
        # tickets: unit by the ticket's own first line, else by its file name
        self.ticket_of, self.unit_files = {}, {}
        for d in self.tdirs:
            for f in sorted(os.listdir(os.path.join(rnd, d))):
                if f.startswith("TICKET-") and f.endswith(".md"):
                    p = os.path.join(rnd, d, f)
                    u = self._title_unit(p) or f[len("TICKET-"):-3]
                    self.ticket_of.setdefault(u, p)
        self.known = sorted(self.ticket_of, key=len, reverse=True)
        for d in self.tdirs:
            for f in sorted(os.listdir(os.path.join(rnd, d))):
                p = os.path.join(rnd, d, f)
                if RX_TICKETFILE.match(f):
                    u = self.unit_of_ticket(p)
                    if u:
                        self.unit_files.setdefault(u, []).append(p)

    @staticmethod
    def _title_unit(p):
        b = read_file(p, HASH_CAP * 4)
        m = RX_TITLE.match(b.decode("utf-8", "replace").split("\n", 1)[0]) if b is not None else None
        return m.group(1) if m else None

    def unit_of_ticket(self, p):
        b = os.path.basename(p)
        u = self._title_unit(p)
        if u in self.ticket_of:
            return u
        if b.startswith("TICKET-") and b[len("TICKET-"):-3] in self.ticket_of:
            return b[len("TICKET-"):-3]
        m = re.match(r"(?:ADDENDUM-\d+|RULING)-(.+)\.md$", b)
        if m:
            for k in self.known:
                if m.group(1) == k or m.group(1).startswith(k + "-"):
                    return k
        return None

    def unit_of_path(self, p):
        m = re.search(r"/round/_evidence/([^/]+)/", p)
        if m and m.group(1) in self.ticket_of:
            return m.group(1)
        m = re.search(r"/round/_reviews/([^/]+)$", p)          # FIX 1b: a verdict file is named <UNIT>-<round>-<reviewer>.json
        if m:
            for k in self.known:
                if m.group(1).startswith(k + "-"):
                    return k
        if "/round/tickets-" in p and RX_TICKETFILE.match(os.path.basename(p)):
            return self.unit_of_ticket(p)
        return None

    def link(self, r):
        """The file that holds a message's full text (by content hash; a digest part by the hash behind its "[k/N] "), or
        the file whose path the message ENDS with, PROVEN by hash (FIX 2 C8, replacing the length rule and the window of
        FIX 1b): the kept start of the message + the candidate path as written gives the row's sha256. When the ledger
        cut the path inside the pack root, each root the lane knows (pack, aliases) is tried."""
        f = self.by_hash.get(r.get("h"))
        if f:
            return f
        if r.get("dgp"):                          # FIX 1c: a digest part is hashed with its "[k/N] " in front
            return self._prefixed("[%s] " % r["dgp"]).get(r.get("h"))
        u, c, pre, h = r.get("u"), r.get("c"), r.get("pre"), r.get("h")
        if not u or not isinstance(c, int) or pre is None or not h or c - r["i"] - len(u) < 0:
            return None
        # FIX 2 C8 (3c): a cut path is linked only when PROVEN - the sha256 of the kept start of the message + the
        # candidate path as the message wrote it (under each root the lane knows) is the row's sha256. A message that
        # does not end with its path proves nothing and stays typed; no window and no length guess.
        if self._by_len is None:
            self._by_len = {}
            for p, m in self.files:
                self._by_len.setdefault(len(p), []).append(p)
        hits = set()
        for x in [self.lane.pack] + self.lane.aliases:
            if not ((x + "/").startswith(u) or u.startswith(x + "/")):
                continue
            for p in self._by_len.get(len(self.lane.pack) + (c - r["i"] - len(x)), []):
                w = x + p[len(self.lane.pack):]
                if w.startswith(u) and any(sha_bytes((pre + w + tail).encode("utf-8")) == h for tail in ("", "\n")):
                    hits.add(p)
        return next(iter(hits)) if len(hits) == 1 else None

    def _prefixed(self, prefix):
        """{hash of prefix + a hashed file's text: that file} - built once per prefix ("[1/2] ", "[2/2] ", ...)."""
        m = self._pre.get(prefix)
        if m is None:
            m = self._pre[prefix] = {}
            pb = prefix.encode("utf-8")
            for p in self._small:
                b = read_file(p, HASH_CAP)
                if b is None:
                    continue
                for v in (b, b.rstrip(b"\n"), b.rstrip()):
                    m.setdefault(sha_bytes(pb + v), p)
        return m

    def reports_of(self, unit):
        """The unit's report files: REPORT*.md directly in its evidence folder."""
        d = os.path.join(self.lane.round, "_evidence", unit)
        return [p for p, _ in self.files if os.path.dirname(p) == d and os.path.basename(p).startswith("REPORT")
                and p.endswith(".md")]

    def written_in(self, folder, t0, t1):
        pre = folder.rstrip("/") + "/"
        ts = [m for p, m in self.files if p.startswith(pre) and t0 <= m < t1]
        return len(ts), (max(ts) if ts else None)


def scan_text(lane, text):
    """Paths and order ids a text names (one hop)."""
    paths = []
    for m in list(RX_REL.finditer(text)) + list(RX_ABS.finditer(text)):
        p = lane.norm(m.group(0))
        if p not in paths:
            paths.append(p)
    return paths, list(dict.fromkeys(RX_OID.findall(text)))


def read_file(p, cap):
    """The bytes of a REGULAR file (FIX 2 C10): opened without following a link at its last component and without
    blocking (a FIFO or a device is refused on the open handle), at most `cap` bytes. None otherwise."""
    try:
        fd = os.open(p, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | CF._CLOEXEC)
    except OSError:
        return None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_size > cap:
            return None
        with os.fdopen(os.dup(fd), "rb") as fh:
            b = fh.read(cap + 1)
        return b if len(b) <= cap else None
    except OSError:
        return None
    finally:
        os.close(fd)


def read_small(p, cap=HASH_CAP * 4):
    b = read_file(p, cap)
    return b.decode("utf-8", "replace") if b is not None else ""


def git_out(args, cwd=None):
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")
    try:                                      # FIX 2 C10: under the lock nothing may run without an end
        t = max(0.1, float(os.environ.get("CYS_CONTEXT_SUBPROCESS_TIMEOUT_S", SUBPROCESS_TIMEOUT_S)))
    except ValueError:
        t = SUBPROCESS_TIMEOUT_S
    try:
        r = subprocess.run(["git", "-c", "core.fsmonitor=false"] + list(args), capture_output=True, cwd=cwd, env=env, timeout=t)
    except subprocess.TimeoutExpired:
        return 124, ""
    return r.returncode, r.stdout.decode("utf-8", "replace")


def history_commit(lane, before_ts):
    """(commit, its time as epoch) - the newest per-turn history commit before a moment, or (None, None)."""
    if not lane.lane_git:
        return None, None
    rc, out = git_out(["--git-dir", lane.lane_git, "rev-list", "-1", "--before=%d" % int(before_ts - 1), "HEAD"])
    c = out.strip()
    if rc != 0 or not c:
        return None, None
    rc, out = git_out(["--git-dir", lane.lane_git, "log", "-1", "--format=%ct", c])
    return c, (float(out.strip()) if rc == 0 and out.strip() else None)


def history_file(lane, commit, relpath):
    if not (lane.lane_git and commit):
        return None
    rc, out = git_out(["--git-dir", lane.lane_git, "show", "%s:%s" % (commit, relpath)])
    return out.split("\n") if rc == 0 else None


def history_added(lane, c_old, c_new, relpath, n_new):
    """1-based line numbers of relpath at c_new that the history shows as added since c_old."""
    if not c_new:
        return []
    if not c_old:
        return list(range(1, n_new + 1))
    rc, out = git_out(["--git-dir", lane.lane_git, "diff", "-U0", "--no-color", c_old, c_new, "--", relpath])
    res = []
    for line in out.split("\n") if rc == 0 else []:
        m = re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", line)
        if m:
            n = int(m.group(2)) if m.group(2) is not None else 1
            res += list(range(int(m.group(1)), int(m.group(1)) + n))
    return res


def day_commits(lane, repo, t0, t1):
    """(count, newest sha, newest time) of the commits made that day on the checked-out line of a repository a record
    names. A path in a cloud-managed tree is not looked at."""
    if lane.state_of(repo) != "exists" or not os.path.exists(os.path.join(repo, ".git")):
        return None
    rc, out = git_out(["log", "--since=%d" % int(t0), "--until=%d" % int(t1 - 1), "--format=%H %ct", "HEAD"], cwd=repo)
    if rc != 0:
        return None
    rows = [l.split() for l in out.split("\n") if l.strip()]
    rows = [(h, float(t)) for h, t in rows if t0 <= float(t) < t1]
    if not rows:
        return (0, None, None)
    h, t = max(rows, key=lambda x: x[1])
    return (len(rows), h, t)


# ---- the fold of one day ----------------------------------------------------------------------------------------
def seats_of(rows, bts):
    """{(surface, daemon life): [first ts, last ts]} over every row the surface received or sent."""
    spans = {}
    for r in rows:
        if r["o"] == "boot":
            continue
        inc = RS.incarnation(r["t"], bts)
        for sid in (r.get("s"), r.get("f")):
            if sid is None:
                continue
            sp = spans.setdefault((sid, inc), [r["t"], r["t"]])
            sp[0], sp[1] = min(sp[0], r["t"]), max(sp[1], r["t"])
    return spans


def fold_day(lane, date, rows, boot_rows, coverage, live, now):
    """Everything one day needs, as data: (role resolution, role diagnostics, [entry dict]).
    rows: the day's reduced rows; boot_rows: every boot row the fold holds (they cut the daemon lives)."""
    t0, t1 = day_bounds(date)
    bts = RS.boots([{"origin": "boot", "ts_epoch": r["t"], "daemon_epoch": r.get("e")} for r in boot_rows])
    rows = open_digests(rows)                 # FIX 1c: a queue digest counts as its parts
    spans = seats_of(rows, bts)
    cur_inc = "e%.3f" % float(lane.lk.epoch.get("daemon_epoch") or 0)
    scratch_was_there = os.path.lexists(os.path.join(os.path.dirname(lane.out), ".ctxstore-tmp"))
    resolved, diag = RS.resolve(sorted(spans), date, t0, t1, lane.lk.state, lane.root, live, cur_inc, bts,
                                spans={k: tuple(v) for k, v in spans.items()}, now=now)
    if not scratch_was_there:                 # the role source's copy folder beside the store: leave no trace of it
        try:
            os.rmdir(os.path.join(os.path.dirname(lane.out), ".ctxstore-tmp"))
        except OSError:
            pass
    role_of = {}
    for (sid, inc), (role, src, note) in resolved.items():
        role_of.setdefault(sid, set()).add(role)
    peer_role = {sid: (next(iter(rs)) if len(rs) == 1 and None not in rs else None) for sid, rs in role_of.items()}
    rec = Records(lane, t0 - 86400)
    und = read_undelivered(lane, t0, t1, rows)
    cards = read_cards(lane, date)
    c_start, _ = history_commit(lane, t0)
    c_end, c_end_t = history_commit(lane, t1)
    # group the seats into entries: one per role and day; a seat without a role stands alone
    groups = {}
    for k in sorted(spans):
        role, src, note = resolved[k]
        gk = ("role", role) if role else ("unknown", k)
        groups.setdefault(gk, []).append({"surface": k[0], "inc": k[1], "role_source": src, "role_note": note,
                                          "first": spans[k][0], "last": spans[k][1]})
    entries = []
    for gk in sorted(groups, key=lambda g: (g[0], str(g[1]))):
        seats = groups[gk]
        role = gk[1] if gk[0] == "role" else None
        e = build_entry(lane, date, t0, t1, role, seats, rows, peer_role, rec, cards if role == "master" else [],
                        cards, c_start, c_end, c_end_t, coverage, und)
        if e["side"]["counts"]["received"] or e["side"]["counts"]["sent"] or (role == "master" and cards):
            entries.append(e)
    return resolved, diag, entries, {"walked": rec.walked, "hashed": rec.hashed, "spans": spans}


def read_cards(lane, date):
    """[(line number, HH:MM:SS, text)] - the head's dated cards of that day in round/SESSION_STATE.md."""
    p = os.path.join(lane.round, "SESSION_STATE.md")
    cards = []
    b = read_file(p, CARDS_CAP)               # FIX 2 C10: a FIFO, a link or an oversize file gives 0 cards, never a hang
    for i, line in enumerate((b or b"").decode("utf-8", "replace").splitlines(True), 1):
        m = RX_CARD.match(line)
        if m and m.group(1) == date and m.group(3) in MASTER_TAGS:
            cards.append((i, m.group(2), line))
    return cards


def cards_naming(rec, cards, unit):
    """(cards naming the unit, how it was matched). The exact name first; else the unit's first name token when it
    is 5 characters or more and belongs to this unit alone - and the entry says which was used."""
    rx = re.compile(r"(?<![A-Za-z0-9_-])%s(?![A-Za-z0-9_])" % re.escape(unit))
    hit = [(i, t) for i, t, line in cards if rx.search(line)]
    if hit:
        return hit, unit
    tok = unit.split("-")[0]
    if tok != unit and len(tok) >= 5 and sum(1 for k in rec.known if k.split("-")[0] == tok) == 1:
        rx = re.compile(r"(?<![A-Za-z0-9_-])%s(?![A-Za-z0-9_])" % re.escape(tok))
        hit = [(i, t) for i, t, line in cards if rx.search(line)]
        if hit:
            return hit, "%s (the first token of the unit's name)" % tok
    return [], unit


def build_entry(lane, date, t0, t1, role, seats, rows, peer_role, rec, own_cards, day_cards, c_start, c_end, c_end_t, coverage,
                und=None):
    sids = [s["surface"] for s in seats]
    head_sids = [sid for sid, r in peer_role.items() if r == "master"]
    P = []                                    # pointers: (kind, absolute path)

    def ptr(kind, p):
        if (kind, p) not in P:
            P.append((kind, p))
        return lane.rel(p)

    def who(sid, origin):
        if sid is None:
            return origin or "?"
        return peer_role.get(sid) or "surface:%s" % sid

    # a message the ledger can give a sender: a queued line, a scheduled line, or a typed line that carries its sender.
    # A "send" row without a sender is text typed straight into a seat (a directive, a resume text, an unqueued line).
    considered = [r for r in rows if r["o"] in ("queue", "schedule") or (r["o"] == "send" and r.get("f"))]
    inc = [r for r in considered if r.get("s") in sids]
    out = [r for r in considered if r.get("f") in sids]
    typed_in = sum(1 for r in rows if r["o"] == "send" and not r.get("f") and r.get("s") in sids)
    unattributed = sum(1 for r in rows if r["o"] == "send" and not r.get("f") and r.get("s") not in sids)
    units, shown, lines_of = [], {}, {}
    sent_files, sent_typed, recv_files, recv_typed = [], [], [], []
    sent_unproven, recv_unproven = [], []      # U1: lines naming a path that could not be proven (not counted as typed)
    carried, evid_sent, evid_to, ticket_texts, repos_of = [], [], [], [], {}

    def add_unit(u, why):
        if u not in units:
            units.append(u)
        shown.setdefault(u, [])
        if why not in shown[u]:
            shown[u].append(why)

    for sec, rs in (("RECEIVED", inc), ("SENT", out)):
        seen = set()
        for r in rs:
            peer = who(r.get("f") if sec == "RECEIVED" else r.get("s"), r["o"])
            f = rec.link(r)
            if not f:
                if r.get("u"):                    # U1: the line names a path (its start is kept) that could not be PROVEN
                    (recv_unproven if sec == "RECEIVED" else sent_unproven).append((r["t"], peer, r["l"]))
                else:
                    (recv_typed if sec == "RECEIVED" else sent_typed).append((r["t"], peer, r["l"]))
                continue
            try:
                wt = os.lstat(f).st_mtime
            except OSError:
                continue
            # FIX 2 C5: EVERY delivery is a line of its own - a file sent twice is two events (the newest is the true
            # newest, the counts agree); only the paths inside the file are read once per file
            item = (r["t"], sec, peer, r["l"], f, wt)
            (recv_files if sec == "RECEIVED" else sent_files).append(item)
            ptr("message file", f)
            if wt < t0:
                carried.append(item)
                continue
            u = rec.unit_of_path(f)
            if u:
                add_unit(u, "a file it sent" if sec == "SENT" else "a file it received")
                lines_of.setdefault(u, []).append(item)
            if f in seen:
                continue
            seen.add(f)
            paths, _ = scan_text(lane, read_small(f))
            for q in paths:
                if os.path.isdir(q) and os.path.exists(os.path.join(q, ".git")) and u and lane.state_of(q) == "exists":
                    if sec == "SENT" and q not in repos_of.setdefault(u, []):
                        repos_of[u].append(q)
                    continue
                if not os.path.isfile(q):
                    continue
                qu = rec.unit_of_path(q)
                if "/round/tickets-" in q and RX_TICKETFILE.match(os.path.basename(q)):
                    if sec == "RECEIVED":
                        if q not in ticket_texts:
                            ticket_texts.append(q)
                        if qu:
                            add_unit(qu, "a ticket named to it")
                            lines_of.setdefault(qu, []).append(item)
                elif "/round/_evidence/" in q:
                    if sec == "SENT":
                        if q not in evid_sent:
                            evid_sent.append(q)
                        if qu and t0 <= os.lstat(q).st_mtime < t1:     # FIX 2 C7: written THAT day, never later
                            add_unit(qu, "evidence it named, written that day")
                    elif q not in evid_to:
                        evid_to.append(q)
    # FIX 1a: the lines this seat queued that day that were undelivered when the day was folded (a second source)
    und_items, und_revived, und_read = und if und else ([], {}, {})
    und_out = []
    for x in und_items:
        if x["f"] not in sids:
            continue
        f = rec.by_hash.get(x["h"]) if x.get("h") else None
        x = dict(x, peer=who(x.get("s"), None), file=f)
        und_out.append(x)
        if f:
            ptr("message file", f)
            u = rec.unit_of_path(f) if t0 <= os.lstat(f).st_mtime < t1 else None   # FIX 2 C7: [day start, day end)
            if u:
                add_unit(u, "a file it queued, undelivered")
                lines_of.setdefault(u, []).append((x["t"], "QUEUED, UNDELIVERED", x["peer"], x["l"] or "hash of the text", f, os.lstat(f).st_mtime))
    n_revived = sum(und_revived.get(s, 0) for s in sids)
    # the role's TODO in the per-turn history: lines added that day that name a ticket
    todo_rel = "round/" + todo_name(role) if role else None
    todo_end = history_file(lane, c_end, todo_rel) if role else None
    add_ln = history_added(lane, c_start, c_end, todo_rel, len(todo_end)) if todo_end is not None else []
    for ln in add_ln:
        for tn in re.findall(r"(?:TICKET|ADDENDUM|RULING)-[A-Za-z0-9._-]+\.md", todo_end[ln - 1] if ln <= len(todo_end) else ""):
            cand = [p for u in rec.unit_files for p in rec.unit_files[u] if os.path.basename(p) == tn]
            u = rec.unit_of_ticket(cand[0]) if cand else None
            if u:
                add_unit(u, "its TODO line %d added that day" % ln)
    # the head: a unit named in his own dated card that day is his own act (his cards are his record)
    card_units = {}
    if own_cards:
        for u in rec.known:
            hit, how = cards_naming(rec, own_cards, u)
            if hit:
                card_units[u] = (hit, how)
                add_unit(u, "its own card line %d" % hit[0][0])
    OWN = ("a file it sent", "evidence it named, written that day", "a file it queued, undelivered")
    own_units = [u for u in units if any(w in OWN for w in shown[u]) or u in card_units]
    named_units = [u for u in units if u not in own_units]
    typed_after = lambda t: sum(1 for x in sent_typed if x[0] > t)   # noqa: E731
    unproven_after = lambda t: sum(1 for x in sent_unproven if x[0] > t)   # noqa: E731
    unp_note = (", lines naming a path that could not be proven: %d" % len(sent_unproven)) if sent_unproven else ""

    def shown_by(u):
        todo = [re.search(r"line (\d+)", w).group(1) for w in shown[u] if w.startswith("its TODO line")]
        rest = [w for w in shown[u] if not w.startswith("its TODO line")]
        return "; ".join(rest + (["its TODO lines %s added that day" % ",".join(todo)] if todo else []))

    L = []
    L.append("# WORK MAP %s %s" % (role or "role-not-shown", date))
    ep = lane.lk.epoch or {}
    cur_inc = "e%.3f" % float(ep.get("daemon_epoch") or 0)

    def life(s):
        if s["inc"] == cur_inc:
            return "surface:%s (daemon started %s, pid %s)" % (s["surface"], time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(float(ep["daemon_epoch"]))), ep.get("pid"))
        return "surface:%s (daemon life %s)" % (s["surface"], s["inc"])
    L.append("seat: %s | role: %s | role source: %s" % (
        ", ".join(life(s) for s in seats), role or "NOT SHOWN from one view - this entry is filed under no role",
        "; ".join(sorted({("0 observations" if s["role_source"] == "none" else s["role_source"]) for s in seats}))))
    L.append("COVERED: %s | paths open from the pack root %s" % (coverage, lane.pack))
    L.append("HOW TO READ: a line below is something the fold could link to a file or a record. What is absent from this "
             "page is NOT shown to be absent from the day: of the %d lines the ledger gives this seat as sender that day, %d "
             "carry a file%s and %d are typed text (64 characters kept - they cannot be linked to a unit). The ledger also holds "
             "%d rows typed straight into other seats that day with no sender recorded: a line this seat typed that way is "
             "among them and is not counted here." % (len(out), len(out) - len(sent_typed) - len(sent_unproven),
                                                      (", %d name a path that could not be proven (its start is kept; no file's path "
                                                       "gives the line's hash)" % len(sent_unproven)) if sent_unproven else "",
                                                      len(sent_typed), unattributed)
             + (" The daemon's queue files and the ledger's tombstone rows give %d more lines this seat queued that day that "
                "were undelivered when this day was folded (SENT, UNDELIVERED below)%s." % (
                    len(und_out), "; unreadable then: " + ", ".join(k for k, v in sorted(und_read.items()) if v != "read")
                    if any(v != "read" for v in und_read.values()) else "")))
    cards_all =("round/SESSION_STATE.md lines %d-%d (%d head cards, %s..%s)" % (
        day_cards[0][0], day_cards[-1][0], len(day_cards), day_cards[0][1], day_cards[-1][1])) if day_cards else None
    if day_cards:
        ptr("head cards", os.path.join(lane.round, "SESSION_STATE.md"))

    def unit_block(u):
        tk = rec.unit_files.get(u, [])
        main_t = rec.ticket_of.get(u)
        adds = [p for p in tk if p != main_t]
        adds_day = [p for p in adds if t0 <= os.lstat(p).st_mtime < t1]
        for p in tk:
            ptr("ticket", p)
        L.append("- %s: ticket %s; addenda and rulings %d (%d written that day). Shown by: %s" % (
            u, lane.rel(main_t) if main_t else "not shown by name", len(adds), len(adds_day), shown_by(u)))
        ls = list(dict.fromkeys(lines_of.get(u, [])))
        for it in ls[:6]:
            L.append("  - %s %s %s [%s] %s" % (hm(it[0]), it[1], it[2], it[3], lane.rel(it[4])))
        if len(ls) > 6:
            L.append("  - (+%d more of its file lines, under RECEIVED / SENT below)" % (len(ls) - 6))
        hit, how = cards_naming(rec, day_cards, u)
        if hit:
            L.append("  - head cards naming %s that day (%d): round/SESSION_STATE.md lines %s" % (
                how, len(hit), ", ".join("%d (%s)" % x for x in hit[-8:])))
        elif cards_all:
            L.append("  - head cards naming %s by that exact name that day: 0 of %s - a card may speak of it in other words" % (u, cards_all))
        n, newest = rec.written_in(os.path.join(lane.round, "_evidence", u), t0, t1)
        if n:
            L.append("  - files written that day under %s/: %d, newest %s (the writer is not shown by the fold)" % (
                ptr("evidence folder", os.path.join(lane.round, "_evidence", u)), n, hm(newest)))

    L.append("")
    L.append("## UNITS WITH AN ACT OF THIS SEAT THAT DAY (source: files it sent; evidence it named that was written that day%s)" % (
        "; the head's own dated cards" if role == "master" else ""))
    for u in own_units:
        unit_block(u)
    if not own_units:
        L.append("- 0 units could be linked by those sources. Typed lines of this seat that day: %d%s, and lines it queued that "
                 "were undelivered: %d - work may be in them%s" % (
                     len(sent_typed), unp_note, len(und_out), ("; see the head's cards of the day: " + cards_all) if cards_all else ""))
    L.append("")
    L.append("## UNITS NAMED TO THIS SEAT THAT DAY, WITH NO REPORT FILE OF THE SEAT FOR THEM THAT DAY (source: tickets it "
             "received; its TODO lines added that day. Work on them is not shown either way: typed lines of this seat that day: %d%s, "
             "lines it queued that were undelivered: %d)" % (len(sent_typed), unp_note, len(und_out)))
    for u in named_units:
        unit_block(u)
    if not named_units:
        L.append("- 0 units by those sources")
    for q in ticket_texts:
        if not rec.unit_of_ticket(q):
            L.append("- ticket text received, unit not shown by its name: %s" % ptr("ticket", q))
    L.append("")
    L.append("## CARRIED (lines of this day whose file was written BEFORE the day: a re-send or a late delivery - the work is of the day the file was written)")
    for it in carried:
        L.append("- %s %s %s [%s] %s - written %s" % (hm(it[0]), it[1], it[2], it[3], lane.rel(it[4]),
                                                    time.strftime("%Y-%m-%d %H:%M", time.localtime(it[5]))))
    L.append("- carried lines found: %d" % len(carried))
    L.append("")
    L.append("## FOR WHICH ORDER (source: order ids and order files the unit's ticket, addenda and rulings name)")
    od = os.path.join(lane.round, "_owner_orders", "orders")
    orders = []
    for u in units:
        found = []
        for p in rec.unit_files.get(u, []):
            txt = read_small(p)
            paths, oids = scan_text(lane, txt)
            for o in oids:
                op = os.path.join(od, o + ".json")
                found.append((o, op, p))
            for q in paths:
                if ("/_owner_orders/" in q or "/owner-orders-" in q) and os.path.isfile(q) and not any(o in q for o in oids):
                    found.append((None, q, p))
        found = list(dict.fromkeys(found))
        for o, op, p in found[:4]:
            st = lane.state_of(op)
            orders.append({"unit": u, "order": o, "path": lane.rel(op), "named_in": lane.rel(p), "exists": st == "exists"})
            if st == "exists":
                L.append("- %s: %s%s (named in %s)" % (u, (o + " -> ") if o else "order file ", ptr("order", op), lane.rel(p)))
            else:
                L.append("- %s: %s named in %s; its order file is not at the usual place - look in %s" % (u, o, lane.rel(p), lane.rel(p)))
        if not found:
            mt = rec.ticket_of.get(u)
            why = None
            if mt:
                for i, line in enumerate(read_small(mt).split("\n"), 1):
                    if line.startswith("WHY") or line.startswith("ORDER"):
                        why = i
                        break
            L.append("- %s: not shown by id or path - look in %s%s (the ticket says it in prose)" % (
                u, lane.rel(mt) if mt else "its ticket (not shown by name)", " line %d" % why if why else ""))
    if not units:
        L.append("- not shown (0 units linked)%s" % ((" - look in the head's cards of the day: " + cards_all) if cards_all else ""))
    if role == "master":
        recs = []
        for base in (od, os.path.join(lane.round, "_evidence", "owner-orders-" + date.replace("-", ""))):
            for f in sorted(os.listdir(base)) if os.path.isdir(base) else []:
                p = os.path.join(base, f)
                m = os.lstat(p).st_mtime
                if os.path.isfile(p) and t0 <= m < t1:
                    recs.append((m, p))
        for m, p in sorted(recs)[:12]:
            L.append("- file written that day in an owner-order folder, %s: %s" % (hm(m), ptr("order", p)))
        L.append("- files written that day in the owner-order folders: %d%s" % (len(recs), " (the 12 earliest are above)" if len(recs) > 12 else ""))
    L.append("")
    L.append("%s (pointers to where the state is written, each with its time; \"gap\" = how much of the day came AFTER that time - newer records may exist)" % STATE_HEADING)
    state = []

    def st_line(u, kind, text, p, t, where=""):
        state.append({"unit": u, "kind": kind, "path": lane.rel(p), "time": hm(t), "gap_s": int(t1 - t)})
        L.append("  - %s: %s%s at %s (%s)%s" % (kind, ptr(kind, p), where, hm(t), gap(t, t1), text))

    for u in units:
        L.append("- %s:" % u)
        mine = [x for x in lines_of.get(u, []) if x[1] == "SENT"]
        if mine:
            m = max(mine, key=lambda x: x[0])
            st_line(u, "newest line WITH A FILE this seat sent for it", "; typed lines this seat sent after it: %d%s" % (
                typed_after(m[0]), (", lines naming a path that could not be proven after it: %d" % unproven_after(m[0])) if unproven_after(m[0]) else ""),
                m[4], m[0])
        hit, how = cards_naming(rec, day_cards, u)
        if hit:
            i, tt = hit[-1]
            ct = time.mktime(time.strptime(date + " " + tt, "%Y-%m-%d %H:%M:%S"))
            st_line(u, "newest head card naming it", "; cards of the day after it: %d" % sum(1 for c in day_cards if c[0] > i),
                    os.path.join(lane.round, "SESSION_STATE.md"), ct, " line %d" % i)
        rv = os.path.join(lane.round, "_reviews")
        vs = []
        for f in sorted(os.listdir(rv)) if os.path.isdir(rv) else []:
            if f.startswith(u + "-") and f.endswith(".json"):
                m = os.lstat(os.path.join(rv, f)).st_mtime
                if t0 <= m < t1:
                    vs.append((m, os.path.join(rv, f)))
        for m, p in sorted(vs)[-3:]:
            st_line(u, "verdict file of that day", "", p, m)
        if len(vs) > 3:
            L.append("  - verdict files of that day for it: %d (the 3 newest are above)" % len(vs))
        repos = list(repos_of.get(u, []))
        for rp in rec.reports_of(u):
            for q in scan_text(lane, read_small(rp))[0]:
                if q not in repos and os.path.isdir(q) and os.path.exists(os.path.join(q, ".git")):
                    repos.append(q)
        for repo in repos[:3]:
            dc = day_commits(lane, repo, t0, t1)
            if dc and dc[0]:
                st_line(u, "commits of that day (%d) in a repository the unit's report names, newest %s" % (dc[0], dc[1][:12]),
                        "; who made them is not shown", repo, dc[2])
        n, newest = rec.written_in(os.path.join(lane.round, "_evidence", u), t0, t1)
        if n:
            st_line(u, "files written that day (%d) in its evidence folder, newest" % n, "; the writer is not shown", os.path.join(lane.round, "_evidence", u), newest)
        if not any(s["unit"] == u for s in state):
            L.append("  - not shown by a file, a card, a verdict or a commit of that day - look in %s" % (
                lane.rel(rec.ticket_of[u]) if rec.ticket_of.get(u) else (cards_all or "the seat's TODO file")))
    if out:
        newest = max(out, key=lambda r: r["t"])
        L.append("- newest line the ledger gives this seat as sender: %s [%s] (%s); lines it received after that: %d" % (
            hm(newest["t"]), newest["l"], gap(newest["t"], t1), sum(1 for r in inc if r["t"] > newest["t"])))
    if und_out:
        nu = und_out[-1]
        L.append("- newest line this seat queued that day that was undelivered when folded: %s%s (%s; %s) - %s%s" % (
            hm(nu["t"]), " [%s]" % nu["l"] if nu["l"] else "", gap(nu["t"], t1), nu["state"],
            lane.rel(nu["file"]) + "; " if nu["file"] else "", "%s item %s" % (nu["src"], nu["id"])))
    if role == "master" and day_cards:
        L.append("- the head's own state is in his cards: the newest of the day are round/SESSION_STATE.md lines %s" % ", ".join(
            "%d (%s, %s)" % (i, t, gap(time.mktime(time.strptime(date + " " + t, "%Y-%m-%d %H:%M:%S")), t1)) for i, t, _ in day_cards[-3:]))
    L.append("")
    L.append("## OPEN AT END OF DAY (source: the role's TODO file as the per-turn history holds it; the box text is not copied)")
    todo = None
    if role and todo_end is not None:
        op = [i + 1 for i, line in enumerate(todo_end) if re.match(r"^\s*- \[ \]", line)]
        dn = sum(1 for line in todo_end if re.match(r"^\s*- \[[xX]\]", line))
        op_add = [ln for ln in op if ln in set(add_ln)]
        tp = os.path.join(lane.round, todo_name(role))
        todo = {"file": lane.rel(tp), "commit": c_end[:12], "commit_time": hm(c_end_t) if c_end_t else None, "open": len(op), "done": dn,
                "open_added_that_day": op_add[:40]}
        L.append("- %s as it stood at %s (%s; history commit %s): open boxes %d, done boxes %d" % (
            ptr("todo", tp), hm(c_end_t) if c_end_t else "?", gap(c_end_t, t1) if c_end_t else "gap not shown", c_end[:12], len(op), dn))
        L.append("- open boxes on lines added that day: %d%s; open boxes on older lines: %d" % (
            len(op_add), (" (lines %s%s)" % (",".join(map(str, op_add[:20])), ",..." if len(op_add) > 20 else "")) if op_add else "", len(op) - len(op_add)))
        L.append("- to read the boxes as they stood then: git --git-dir=%s show %s:%s - the file today may differ" % (lane.lane_git, c_end[:12], todo_rel))
        L.append("- what is open outside the boxes (a review asked, an answer awaited) is not shown here%s" % (
            (" - look in the head's cards of the day: " + cards_all) if cards_all else ""))
    elif role:
        # FIX 2 C6: this sentence follows the HISTORY READ (never head-card presence), and names why it is not shown
        tp = os.path.join(lane.round, todo_name(role))
        if not lane.lane_git:
            why = "this lane keeps no per-turn history (its history folder is absent)"
        elif not c_end:
            why = "the per-turn history gives no commit before the end of that day, or it could not be read"
        else:
            why = "%s is not in the history commit %s, or that commit could not be read" % (todo_name(role), c_end[:12])
        L.append("- not shown: %s - look in %s (as it is today)" % (why, ptr("todo", tp) if os.path.lexists(tp) else lane.rel(tp)))
    else:
        L.append("- not shown: the role is not shown, so a TODO file cannot be named without a guess")
    if day_cards and head_sids:
        ct = time.mktime(time.strptime(date + " " + day_cards[-1][1], "%Y-%m-%d %H:%M:%S"))
        later = {}
        for r in considered:
            if r.get("f") in head_sids and r["t"] > ct:
                later.setdefault(who(r.get("s"), r["o"]), []).append(hm(r["t"]))
        L.append("- AFTER the newest head card of the day (%s, %s) the ledger shows the head sending %d lines: %s - a card of %s cannot know them" % (
            day_cards[-1][1], gap(ct, t1), sum(len(v) for v in later.values()),
            "; ".join("to %s %d (%s)" % (k, len(v), ", ".join(v[:4]) + (", ..." if len(v) > 4 else "")) for k, v in sorted(later.items())) or "0 by receiver",
            day_cards[-1][1]))
    L.append("")
    L.append("## NAMED IN WHAT IT SENT (source: paths inside the files it sent - for the head these are files he pointed others to)")
    for e in evid_sent[:15]:
        L.append("- %s written %s" % (ptr("evidence named", e), time.strftime("%m-%d %H:%M", time.localtime(os.lstat(e).st_mtime))))
    L.append("- evidence paths named in its sent files: %d%s" % (len(evid_sent), " (15 shown)" if len(evid_sent) > 15 else ""))
    L.append("")
    L.append("## NAMED TO IT (source: paths inside the files it received - context, not this seat's work)")
    for e in evid_to[:8]:
        L.append("- %s" % ptr("evidence named to it", e))
    L.append("- evidence paths named in the files it received: %d%s" % (len(evid_to), " (8 shown)" if len(evid_to) > 8 else ""))
    for sec, files, typed, unproven in (("RECEIVED", recv_files, recv_typed, recv_unproven), ("SENT", sent_files, sent_typed, sent_unproven)):
        L.append("")
        L.append("## %s (source: the ledger rows of that day; a line with a file names it, typed lines are counted by peer and label; "
                 "a queue digest is counted as its parts)" % sec)
        for it in files[:40]:
            L.append("- %s %s [%s] %s%s" % (hm(it[0]), it[2], it[3], lane.rel(it[4]), " (CARRIED)" if it[5] < t0 else ""))
        if len(files) > 40:
            L.append("- (+%d more file lines)" % (len(files) - 40))
        agg = {}
        for t, peer, lab in typed:
            g = agg.setdefault((peer, lab), [0, t, t])
            g[0], g[1], g[2] = g[0] + 1, min(g[1], t), max(g[2], t)
        for (peer, lab), (n, a, b) in sorted(agg.items(), key=lambda kv: (-kv[1][0], kv[0]))[:24]:
            L.append("- %dx %s..%s %s [%s] typed text, 64 characters kept in the ledger" % (n, hm(a), hm(b), peer, lab))
        if len(agg) > 24:
            L.append("- (+%d more groups of typed lines)" % (len(agg) - 24))
        ua = {}
        for t, peer, lab in unproven:
            g = ua.setdefault((peer, lab), [0, t, t])
            g[0], g[1], g[2] = g[0] + 1, min(g[1], t), max(g[2], t)
        for (peer, lab), (n, a, b) in sorted(ua.items(), key=lambda kv: (-kv[1][0], kv[0]))[:12]:
            L.append("- %dx %s..%s %s [%s] names a path that could not be proven (64 characters kept in the ledger)" % (n, hm(a), hm(b), peer, lab))
        L.append("- lines with a file: %d; typed lines: %d" % (len(files), len(typed)))
        if unproven:
            L.append("- lines naming a path that could not be proven: %d" % len(unproven))
        if sec == "RECEIVED":
            L.append("- rows typed straight into this seat with no sender recorded (directive and resume text arrive this way): %d" % typed_in)
    L.append("")
    L.append("## SENT, UNDELIVERED (source: the daemon's queue files %s and %s, and the ledger's tombstone rows, as read when "
             "this day was folded: lines this seat queued that day that were undelivered then; the text is in the file, by item id)" % (
                 os.path.join(lane.lk.state_dir, QUEUE_FILES[0][0]), os.path.join(lane.lk.state_dir, QUEUE_FILES[1][0])))
    for x in und_out[:40]:
        what = lane.rel(x["file"]) if x["file"] else "%s characters" % x["c"]
        L.append("- %s -> %s%s %s; %s - %s item %s" % (hm(x["t"]), x["peer"], " [%s]" % x["l"] if x["l"] else "", what,
                                                      x["state"], x["src"], x["id"]))
    if len(und_out) > 40:
        L.append("- (+%d more lines)" % (len(und_out) - 40))
    by_state = {}
    for x in und_out:
        by_state[x["state"]] = by_state.get(x["state"], 0) + 1
    L.append("- lines: %d (%s); lines of that day revived to the queue (the queue or the ledger holds them now): %d" % (
        len(und_out), ", ".join("%s %d" % kv for kv in sorted(by_state.items())) or "by state: 0", n_revived))
    text = "\n".join(L) + "\n"
    pointers = []
    for kind, p in P:
        st = lane.state_of(p)
        e = {"kind": kind, "path": lane.rel(p), "exists": st == "exists"}
        if st == "barred":
            e["exists"], e["barred"] = None, True
        elif st == "exists":                  # FIX 2 C10: a regular file is hashed; a link is never hashed through
            b = read_file(p, POINTER_HASH_CAP)
            if b is not None:
                e["sha256"], e["bytes"] = sha_bytes(b), len(b)
        pointers.append(e)
    side = {"date": date, "role": role, "seats": [{"surface": s["surface"], "life": s["inc"], "role_source": s["role_source"],
                                                    "first": hm(s["first"]), "last": hm(s["last"])} for s in seats],
            "covered": coverage, "counts": {"received": len(inc), "sent": len(out), "sent_with_file": len(sent_files),
                                            "sent_typed": len(sent_typed), "received_with_file": len(recv_files),
                                            "received_typed": len(recv_typed), "typed_into_this_seat_without_sender": typed_in,
                                            "typed_into_other_seats_without_sender": unattributed,
                                            "sent_path_unproven": len(sent_unproven), "received_path_unproven": len(recv_unproven),
                                            "carried": len(carried), "sent_undelivered": len(und_out),
                                            "undelivered_revived": n_revived},
            "undelivered": [{"time": hm(x["t"]), "to": x["peer"], "label": x["l"], "chars": x["c"], "state": x["state"],
                             "source": x["src"], "id": x["id"], "file": lane.rel(x["file"]) if x["file"] else None} for x in und_out],
            "units": {"own_act": [{"unit": u, "shown_by": shown[u]} for u in own_units],
                      "named_to_it": [{"unit": u, "shown_by": shown[u]} for u in named_units]},
            "orders": orders, "state": state, "open": todo, "pointers": pointers}
    return {"role": role, "seats": seats, "text": text, "side": side}


def entry_paths(lane, date, e):
    if e["role"]:
        base = lane.store(SEAT_DIR, e["role"], date)
    else:
        s = e["seats"][0]
        base = lane.store(SEAT_DIR, UNKNOWN_DIR, "surface-%s.%s-%s" % (s["surface"], s["inc"], date))
    return base + ".md", base + ".json"


def write_day(lane, date, resolved, entries, diag, folded_at, replace):
    """Write the role map, the entries, their sidecars and the department index. replace=False: create only (the gate's
    close - a day is closed once); replace=True: a repeated fold of the day (replace_keep). Returns the report rows."""
    stamp = time.strftime("%Y%m%dT%H%M%S", time.localtime(folded_at))
    written, kept, refused = [], [], []

    def put(path, text):
        if path.endswith(".md") and entry_violations(text):
            refused.append({"path": path, "role": None, "violations": [{"line": i, "rule": r} for i, r, _ in entry_violations(text)[:8]]})
            return "refused"
        if replace:
            st, k = replace_keep(lane.root, path, text, stamp)
            if k:
                kept.append({"path": path, "displaced_kept_at": k})
            return st
        return "created" if create_once(lane.root, path, text) else "exists"

    index = []
    for e in entries:
        md, js = entry_paths(lane, date, e)
        bad = entry_violations(e["text"])
        if bad:
            refused.append({"path": md, "role": e["role"], "violations": [{"line": i, "rule": r} for i, r, _ in bad[:8]]})
            continue
        s_md = put(md, e["text"])
        s_js = put(js, json.dumps(e["side"], ensure_ascii=False, sort_keys=True, indent=1) + "\n")
        written.append({"path": md, "sidecar": js, "role": e["role"], "surface": ",".join(s["surface"] for s in e["seats"]),
                        "deliveries": e["side"]["counts"]["received"],
                        "bytes": len(e["text"].encode("utf-8")), "state": s_md, "sidecar_state": s_js,
                        "pointers": len(e["side"]["pointers"]),
                        "pointers_missing": [p["path"] for p in e["side"]["pointers"] if p["exists"] is False]})
        index.append({"role": e["role"], "seats": [s["surface"] for s in e["seats"]], "entry": lane.rel(md),
                      "units_own_act": [u["unit"] for u in e["side"]["units"]["own_act"]],
                      "units_named_to_it": [u["unit"] for u in e["side"]["units"]["named_to_it"]],
                      "sent": e["side"]["counts"]["sent"], "received": e["side"]["counts"]["received"]})
    if entries:
        doc = role_map_doc(date, folded_at, resolved, diag)
        put(lane.store(RS.ROLE_MAP_DIR, date + ".json"), json.dumps(doc, ensure_ascii=False, indent=1) + "\n")
        lines = ["# DEPARTMENT DAY INDEX %s (one line per seat entry; source: the seat entries of that day)" % date]
        for x in index:
            lines.append("- %s | seats %s | units with an act of the seat: %s | units named to it: %s | lines sent %d, received %d | %s" % (
                x["role"] or "role not shown", ",".join("surface:%s" % s for s in x["seats"]), ", ".join(x["units_own_act"]) or "0 linked",
                ", ".join(x["units_named_to_it"]) or "0 linked", x["sent"], x["received"], x["entry"]))
        put(lane.store("dept", date + ".md"), "\n".join(lines) + "\n")
        put(lane.store("dept", date + ".json"), json.dumps({"date": date, "entries": index}, ensure_ascii=False, sort_keys=True, indent=1) + "\n")
    return written, kept, refused


def role_map_doc(date, folded_at, resolved, diag):
    return RS.role_map_doc(date, folded_at, resolved, (diag or {}).get("proven_spans"))


# ---- the report (the keys of the earlier tool's report are kept: written[].role, roles.by_source, roles.diagnostics) --
def roles_report(resolved, diag):
    by = {}
    for role, src, note in resolved.values():
        k = src if role else "unknown(%s)" % src
        by[k] = by.get(k, 0) + 1
    return {"seats": len(resolved), "role_known": sum(1 for r, _, _ in resolved.values() if r),
            "role_unknown": sum(1 for r, _, _ in resolved.values() if not r), "by_source": by, "diagnostics": diag}


def coverage_text(date, first_ts, lost):
    """first_ts: the oldest ledger row the fold has seen (taken in or not) - the source holds the day from there."""
    t0, t1 = day_bounds(date)
    a = max(t0, first_ts) if first_ts is not None else None
    txt = "%s-24:00:00 of %s" % (hm(a) if a is not None and a > t0 else "00:00:00", date)
    if a is not None and a > t0:
        txt += "; before %s the source is gone (the oldest row the fold has seen)" % hm(a)
    for x, y in lost:
        if x < t1 and y > t0:
            txt += "; rows lost between %s and %s" % (time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(x)),
                                                      time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(y)))
    return txt


def log(lane, **kw):
    kw.setdefault("at", time.strftime("%Y-%m-%d %H:%M:%S %z"))
    append_line(lane.root, lane.store(LOG_NAME), dumps(kw))


def lost_spans(lane):
    return [(x["lost_from"], x["lost_to"]) for x in read_jsonl(lane.root, lane.store("_intake", "_cursor.jsonl")) if x.get("lost_from")]


def first_row_ts(lane, ledger_rows):
    ts = [r["t"] for r in ledger_rows[:1]]
    for x in read_jsonl(lane.root, lane.store("_intake", "_cursor.jsonl"))[:1]:
        if isinstance(x.get("first_row_ts"), (int, float)):
            ts.append(x["first_row_ts"])
    return min(ts) if ts else None


def all_boot_rows(lane, ledger_rows):
    boots = [r for r in ledger_rows if r["o"] == "boot"]
    seen = {(r["t"], r.get("e")) for r in boots}
    for r in read_jsonl(lane.root, lane.store("_intake", "_boots.jsonl")):
        if (r.get("t"), r.get("e")) not in seen and isinstance(r.get("t"), (int, float)):
            boots.append(r)
            seen.add((r["t"], r.get("e")))
    return sorted(boots, key=lambda r: r["t"])


def live_roles(lk):
    out = {}
    for s in ((lk.status or {}).get("surfaces") or []):
        if s.get("surface_id") is not None and s.get("role"):
            out[str(s["surface_id"])] = s["role"]
    return out


def do_day(lane, date, ledger_rows, replace, folded_at):
    rows = rows_of_day(lane, date, ledger_rows)
    old = [row_key(r) for r in rows if is_old_row(r)]
    upgrade = None
    if old:                                   # U1: rows an older code took in are re-reduced from their raw ledger record
        rows = rows_of_day(lane, date, ledger_rows or read_ledger(lane.lk, [lane.pack] + lane.aliases)[0])
        left = {row_key(r) for r in rows if is_old_row(r)}
        upgrade = {"old_rows": len(old), "reduced_again": sum(1 for k in old if k not in left), "left_as_taken_in": len(left),
                   "left_with_a_cut_path": sum(1 for r in rows if is_old_row(r) and r.get("u"))}
    cov = coverage_text(date, first_row_ts(lane, ledger_rows), lost_spans(lane))
    resolved, diag, entries, info = fold_day(lane, date, rows, all_boot_rows(lane, ledger_rows), cov, live_roles(lane.lk), lane.lk.status_at)
    written, kept, refused = write_day(lane, date, resolved, entries, diag, folded_at, replace)
    rep = {"date": date, "rows": len(rows), "written": written, "displaced_kept": kept, "refused": refused,
           "roles": roles_report(resolved, diag), "files_walked": info["walked"], "files_hashed": info["hashed"], "coverage": cov}
    if entries:
        rep["role_map"] = lane.store(RS.ROLE_MAP_DIR, date + ".json")
    if upgrade:
        rep["upgrade"] = upgrade
    return rep


# ---- pointer health (design 3.3 item 5 as ruled: marks in an append-only file, merged when printed) ---------------
HEALTH_DAYS = 7


def health(lane, now):
    """Re-stat every pointer of the newest HEALTH_DAYS daily sidecars. A target whose bytes changed or that is gone gets
    a mark in _health.jsonl - only when its state differs from its newest mark. Entries are never rewritten for it."""
    have = {}
    for x in read_jsonl(lane.root, lane.store("_health.jsonl")):
        have[(x.get("entry"), x.get("path"))] = x.get("state")
    days, marks = set(), 0
    for role in role_dirs(lane):
        for n in list_names(lane.root, lane.store(SEAT_DIR, role)):
            if re.match(r"^\d{4}-\d{2}-\d{2}\.json$", n) or (role == UNKNOWN_DIR and n.endswith(".json")):
                days.add(n[-15:-5])
    keep = sorted(days)[-HEALTH_DAYS:]
    for role in role_dirs(lane):
        for n in list_names(lane.root, lane.store(SEAT_DIR, role)):
            if not n.endswith(".json") or n[-15:-5] not in keep:
                continue
            sp = lane.store(SEAT_DIR, role, n)
            try:
                side = json.loads(lane.root.read_text(sp) or "{}")
            except ValueError:
                continue
            for ptr in side.get("pointers") or []:
                if not ptr.get("sha256"):
                    continue
                full = ptr["path"] if ptr["path"].startswith("/") else os.path.join(lane.pack, ptr["path"])
                if lane.state_of(full) == "barred":
                    continue
                state = "same"
                if not os.path.lexists(full):
                    state = "gone"
                else:                             # FIX 2 C10: the same bounded read as the fold's (no link, no FIFO)
                    b = read_file(full, POINTER_HASH_CAP)
                    if b is None or sha_bytes(b) != ptr["sha256"]:
                        state = "changed"
                k = (lane.rel(sp)[:-5] + ".md", ptr["path"])
                if state != have.get(k, "same"):
                    append_line(lane.root, lane.store("_health.jsonl"), dumps(
                        {"entry": k[0], "path": ptr["path"], "state": state, "since": time.strftime("%Y-%m-%d %H:%M", time.localtime(now))}))
                    have[k] = state
                    marks += 1
    return {"days_checked": len(keep), "marks": marks}


# ---- periods: written ONCE, after the period has ended (rule a: no file is rewritten while it is open) -------------
def period_keys(day):
    t = time.strptime(day, "%Y-%m-%d")
    return {"week": time.strftime("%G-W%V", t), "month": time.strftime("%Y-%m", t), "quarter": "%d-Q%d" % (t.tm_year, (t.tm_mon - 1) // 3 + 1)}


def period_ended(kind, key, today):
    """True when the period lies wholly before `today`. The keys (2026-W48, 2026-11, 2026-Q4) are zero-padded, so a
    later period's key sorts after an earlier one's within each kind."""
    return period_keys(today)[kind] > key


def fold_periods(lane, today, replace, folded_at, only_days=None):
    """For every period of every daily entry that has ENDED (before `today`) and has no file yet: the seat period of each
    role and the department period, from the daily sidecars only. replace=True (a re-fold) rewrites the periods of
    only_days with replace_keep. Returns [paths written]."""
    stamp = time.strftime("%Y%m%dT%H%M%S", time.localtime(folded_at))
    days_by_role = {}
    for role in role_dirs(lane):
        if role == UNKNOWN_DIR:
            continue
        for n in list_names(lane.root, lane.store(SEAT_DIR, role)):
            m = re.match(r"^(\d{4}-\d{2}-\d{2})\.json$", n)
            if m:
                days_by_role.setdefault(role, []).append(m.group(1))
    unknown_days = {}
    for n in list_names(lane.root, lane.store(SEAT_DIR, UNKNOWN_DIR)):
        if n.endswith(".json"):
            unknown_days[n[-15:-5]] = unknown_days.get(n[-15:-5], 0) + 1
    periods = {}
    for role, days in days_by_role.items():
        for d in days:
            for kind, key in period_keys(d).items():
                periods.setdefault((kind, key), {}).setdefault(role, []).append(d)
    written = []
    refused_texts = REFUSED_TEXTS

    def put(path, text, force):
        if path.endswith(".md") and entry_violations(text):
            refused_texts.append({"path": path, "violations": [{"line": i, "rule": r} for i, r, _ in entry_violations(text)[:8]]})
            return
        if force:
            st, k = replace_keep(lane.root, path, text, stamp)
            if st != "same":
                written.append(path)
        elif create_once(lane.root, path, text):
            written.append(path)

    for (kind, key), roles in sorted(periods.items()):
        if not period_ended(kind, key, today):
            continue
        force = bool(replace and only_days and any(period_keys(d)[kind] == key for d in only_days))
        dept_units = {}
        for role, days in sorted(roles.items()):
            days = sorted(days)
            units, orders = {}, []
            for d in days:
                side = json.loads(lane.root.read_text(lane.store(SEAT_DIR, role, d + ".json")) or "{}")
                for grp, word in (("own_act", "act"), ("named_to_it", "named")):
                    for x in (side.get("units") or {}).get(grp) or []:
                        u = units.setdefault(x["unit"], {"act": [], "named": []})
                        u[word].append(d)
                        du = dept_units.setdefault(x["unit"], {"act": {}, "named": {}})
                        du[word].setdefault(role, []).append(d)
                for o in side.get("orders") or []:
                    k2 = (o["unit"], o.get("order"), o["path"])
                    if k2 not in orders:
                        orders.append(k2)
            doc = {"period": key, "kind": kind, "role": role, "days_with_an_entry": days,
                   "entries": [lane.rel(lane.store(SEAT_DIR, role, d + ".md")) for d in days],
                   "units": {u: {"act_days": v["act"], "named_days": v["named"]} for u, v in sorted(units.items())},
                   "orders": [{"unit": a, "order": b, "path": c} for a, b, c in orders]}
            L = ["# WORK MAP PERIOD %s %s %s (source: the sidecars of this role's daily entries in that period, and those alone)" % (role, kind, key),
                 "days with an entry: %d (%s)" % (len(days), ", ".join(days)), ""]
            for u, v in sorted(units.items()):
                L.append("- %s: an act of this seat on %d days%s; named to it, with no report file of the seat, on %d days%s" % (
                    u, len(v["act"]), (" (%s .. %s)" % (v["act"][0], v["act"][-1])) if v["act"] else "",
                    len(v["named"]), (" (%s .. %s)" % (v["named"][0], v["named"][-1])) if v["named"] else ""))
            L.append("- units linked in the period: %d" % len(units))
            for a, b, c in orders[:20]:
                L.append("- order of %s: %s%s" % (a, (b + " -> ") if b else "", c))
            L.append("- entries: " + ", ".join(doc["entries"]))
            put(lane.store(SEAT_DIR, role, key + ".json"), json.dumps(doc, ensure_ascii=False, sort_keys=True, indent=1) + "\n", force)
            put(lane.store(SEAT_DIR, role, key + ".md"), "\n".join(L) + "\n", force)
        n_unknown = sum(v for d, v in unknown_days.items() if period_keys(d)[kind] == key)
        ddoc = {"period": key, "kind": kind, "units": {u: {"act": v["act"], "named": v["named"]} for u, v in sorted(dept_units.items())},
                "role_not_shown_entries": n_unknown, "roles": sorted(roles)}
        L = ["# DEPARTMENT PERIOD %s %s (source: the daily seat entries of that period; entries with no role shown are counted, not named)" % (kind, key)]
        for u, v in sorted(dept_units.items()):
            days_all = sorted({d for x in list(v["act"].values()) + list(v["named"].values()) for d in x})
            L.append("- %s: an act by %s | named to %s | days %s .. %s" % (
                u, ", ".join("%s (%d days)" % (r, len(ds)) for r, ds in sorted(v["act"].items())) or "0 roles linked",
                ", ".join(sorted(v["named"])) or "0 roles", days_all[0], days_all[-1]))
        L.append("- units linked in the period: %d; seat entries with no role shown: %d" % (len(dept_units), n_unknown))
        put(lane.store("dept", key + ".json"), json.dumps(ddoc, ensure_ascii=False, sort_keys=True, indent=1) + "\n", force)
        put(lane.store("dept", key + ".md"), "\n".join(L) + "\n", force)
    return written


def fold_company(lane, registry, today, folded_at):
    """BASE LANE ONLY: one row per department per period that ended a day ago or more, read-only from each department's
    dept/<period>.json (written once, like every period file; a department file that appears later is not in it - the
    row says when it was read).
    The departments come from a fixed registry file (a ROW NEEDED of unit 20 - never a glob of pack-dept-*)."""
    if lane.lk.lane != LK.BASE or not registry:
        return {"company": "not run", "reason": "not the base lane" if lane.lk.lane != LK.BASE else "no registry given"}
    try:
        reg = json.loads(CF.read_nofollow(registry))
    except (OSError, ValueError, CF.Refused) as e:
        return {"company": "not run", "reason": "registry unreadable: %s" % e}
    keys = set()
    for n in list_names(lane.root, lane.store("dept")):
        m = re.match(r"^(\d{4}-W\d{2}|\d{4}-\d{2}|\d{4}-Q\d)\.json$", n)
        if m:
            keys.add(m.group(1))
    written = []
    for d in reg.get("lanes") or []:
        dk = os.path.join(d["pack"], "round", "CONTEXT", "dept")
        for n in sorted(os.listdir(dk)) if os.path.isdir(dk) and not os.path.islink(dk) else []:
            m = re.match(r"^(\d{4}-W\d{2}|\d{4}-\d{2}|\d{4}-Q\d)\.json$", n)
            if m:
                keys.add(m.group(1))
    read_at = time.strftime("%Y-%m-%d %H:%M", time.localtime(folded_at))
    for key in sorted(keys):
        kind = "week" if "-W" in key else "quarter" if "-Q" in key else "month"
        if not period_ended(kind, key, day_of(folded_at - 86400)):
            continue        # a period is folded a day after it ended: every department's gate (every 30 min) has closed it
        rows = []
        for d in [{"lane": "base", "pack": lane.pack}] + list(reg.get("lanes") or []):
            p = os.path.join(d["pack"], "round", "CONTEXT", "dept", key + ".json")
            try:
                doc = json.loads(CF.read_nofollow(p))
            except FileNotFoundError:
                rows.append({"lane": d["lane"], "state": "period file not found when read at %s - look in" % read_at, "path": p})
                continue
            except (OSError, ValueError, CF.Refused) as e:
                rows.append({"lane": d["lane"], "state": "unreadable: %s" % e, "path": p})
                continue
            rows.append({"lane": d["lane"], "units": len(doc.get("units") or {}), "roles": doc.get("roles") or [],
                         "role_not_shown_entries": doc.get("role_not_shown_entries", 0), "path": p})
        L = ["# COMPANY PERIOD %s (source: each department's period file, read without any write; departments from the fixed registry)" % key]
        for r in rows:
            L.append("- %s: %s | %s" % (r["lane"], r.get("state") or "units linked %d, roles %s, entries with no role shown %d" % (
                r["units"], ", ".join(r["roles"]) or "0", r["role_not_shown_entries"]), r["path"]))
        text = "\n".join(L) + "\n"
        if entry_violations(text):
            REFUSED_TEXTS.append({"path": lane.store("company", key + ".md"), "violations": [{"line": i, "rule": r} for i, r, _ in entry_violations(text)[:8]]})
            continue
        if create_once(lane.root, lane.store("company", key + ".json"), json.dumps({"period": key, "departments": rows}, ensure_ascii=False, sort_keys=True, indent=1) + "\n"):
            written.append(key + ".json")
        create_once(lane.root, lane.store("company", key + ".md"), text)
    return {"company": "ran", "written": written}


# ---- the gate ---------------------------------------------------------------------------------------------------
def take_lock(lane):
    """flock(LOCK_EX | LOCK_NB) on <store>/.fold.lock, opened without following a link. Returns the fd, or None when
    another run holds it. The kernel drops the lock when the holder ends, however it ends."""
    import javis_safe_io
    d, name = _dirfd_of(lane.root, lane.store(LOCK_NAME))
    try:
        fd = javis_safe_io.retry_birth(lambda: os.open(name, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | CF._CLOEXEC, 0o644, dir_fd=d))
    except OSError as e:
        raise CF.Refused("%s cannot be opened as a lock file (%s)" % (lane.store(LOCK_NAME), e.strerror))
    finally:
        os.close(d)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return fd
    except OSError as e:
        os.close(fd)
        if e.errno in (errno.EWOULDBLOCK, errno.EAGAIN):
            return None
        raise


def generation_id(fd):
    """A ledger generation is known by its first row (the file is renamed when it rotates; its first row stays)."""
    os.lseek(fd, 0, os.SEEK_SET)
    head = os.read(fd, 4096).split(b"\n", 1)[0]
    return sha_bytes(head)[:16] if head else None


def intake(lane, now):
    """Take in the ledger rows after the cursor (append-only). Returns a dict for the log.
    The cursor names a generation (the hash of its first row), a byte offset and the hash of the row before it. When
    neither generation the ledger still has is the cursor's, rows were lost: that is written, never skipped."""
    roots = [lane.pack] + lane.aliases
    cur = read_jsonl(lane.root, lane.store("_intake", "_cursor.jsonl"))
    cur = cur[-1] if cur else None
    gens = []
    for path, fd in reversed(LK.bound_ledgers(lane.lk)):          # the rotated part first
        if fd is not None:
            gens.append((path, fd, generation_id(fd), os.fstat(fd).st_size))
    took, receipts, days, lost, first_ts, last, before_start = 0, 0, {}, None, None, None, 0
    start_at = None
    if cur:
        idx = [i for i, g in enumerate(gens) if g[2] == cur.get("gen")]
        if idx:
            start_at = (idx[0], int(cur.get("offset") or 0))
        else:
            lost = True
    for gi, (path, fd, gid, size) in enumerate(gens):
        off = 0
        if start_at:
            if gi < start_at[0]:
                continue
            if gi == start_at[0]:
                off = start_at[1]
        os.lseek(fd, off, os.SEEK_SET)
        with os.fdopen(os.dup(fd), "rb") as fh:
            pos = off
            for ln in fh:
                if not ln.endswith(b"\n"):
                    break                                   # a row still being written: next run
                pos += len(ln)
                try:
                    d = json.loads(ln)
                except ValueError:
                    continue
                if d.get("origin") == "queue_receipt":
                    receipts += 1
                    continue
                r = reduce_row(d, roots)
                if r is None:
                    continue
                if r["o"] == "boot":                        # boot rows cut the daemon lives: kept from any day
                    append_line(lane.root, lane.store("_intake", "_boots.jsonl"), dumps(r))
                if first_ts is None:
                    first_ts = r["t"]                       # the oldest row this store has seen in the ledger
                if cur is None and day_of(r["t"]) < day_of(now):
                    before_start += 1                       # the store begins today: earlier days are not taken in
                    last = (gid, pos, r["t"])
                    continue
                if lost is True:
                    lost = (float(cur.get("last_ts") or 0), r["t"])
                day = day_of(r["t"])
                append_line(lane.root, lane.store("_intake", day + ".jsonl"), dumps(r))
                days[day] = days.get(day, 0) + 1
                took += 1
                last = (gid, pos, r["t"])
    if lost is True:
        lost = (float(cur.get("last_ts") or 0), now)
    if gens and (took or lost or cur is None):
        gid, pos, lts = last if last else (gens[-1][2], gens[-1][3], (cur or {}).get("last_ts"))
        c = {"gen": gid, "offset": pos, "last_ts": lts, "at": now}
        if cur is None:
            c["first_row_ts"] = first_ts if first_ts is not None else now
            c["store_began"] = now
        elif cur and cur.get("first_row_ts") is not None:
            c["first_row_ts"] = cur["first_row_ts"]
        if lost:
            c["lost_from"], c["lost_to"] = lost
        append_line(lane.root, lane.store("_intake", "_cursor.jsonl"), dumps(c))
    return {"rows": took, "receipts": receipts, "days": days, "lost": list(lost) if lost else None,
            "rows_of_days_before_the_store_began": before_start}


def closed_days(lane):
    return {x["day"] for x in read_jsonl(lane.root, lane.store(LOG_NAME)) if x.get("event") in ("closed", "not-folded") and x.get("day")}


def gate(lane, now, registry=None):
    fd = take_lock(lane)
    if fd is None:
        log(lane, event="skip", reason="lock held", pid=os.getpid())
        return {"gate": "skipped", "reason": "lock held"}
    try:
        got = intake(lane, now)
        log(lane, event="intake", pid=os.getpid(), **got)
        if got["lost"]:
            log(lane, event="rows-lost", lost_from=got["lost"][0], lost_to=got["lost"][1],
                text="rows lost between %s and %s" % tuple(time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(x)) for x in got["lost"]))
        today = day_of(now)
        done = closed_days(lane)
        d, name = _dirfd_of(lane.root, lane.store("_intake", "x"))
        try:
            have = sorted(n[:-len(".jsonl")] for n in os.listdir(d) if re.match(r"^\d{4}-\d{2}-\d{2}\.jsonl$", n))
        finally:
            os.close(d)
        closed = []
        if have:
            t = day_bounds(have[0])[0]
            while day_of(t) < today:
                if day_of(t) not in have and day_of(t) not in done:
                    log(lane, event="not-folded", day=day_of(t), reason="0 rows were taken in for that day (the gate was down that day, or the lane was silent)")
                t = day_bounds(day_of(t))[1]
        for day in have:
            if day >= today or day in done:
                continue
            rep = do_day(lane, day, [], False, now)
            log(lane, event="closed", day=day, entries=len(rep["written"]), role_known=rep["roles"]["role_known"],
                role_unknown=rep["roles"]["role_unknown"], refused=len(rep["refused"]), coverage=rep["coverage"],
                not_on_its_night=(now - day_bounds(day)[1]) > 86400, **({"upgrade": rep["upgrade"]} if rep.get("upgrade") else {}))
            closed.append(rep)
        periods = fold_periods(lane, today, False, now)
        if periods:
            log(lane, event="periods", written=[lane.rel(p) for p in periods])
        hl = health(lane, now)
        log(lane, event="health", **hl)
        comp = fold_company(lane, registry, today, now)
        if comp.get("company") == "ran":
            log(lane, event="company", **comp)
        if REFUSED_TEXTS:
            log(lane, event="refused-texts", texts=[{"path": lane.rel(x["path"]), "violations": x["violations"]} for x in REFUSED_TEXTS])
        return {"gate": "ran", "intake": got, "closed": closed, "periods": len(periods), "health": hl, "company": comp,
                "refused_texts": [lane.rel(x["path"]) for x in REFUSED_TEXTS]}
    finally:
        os.close(fd)                              # closing the descriptor drops the lock


def main():
    # FIX 1 (codex r1 WC1): no option abbreviation - under --lane-auto "--pack X" was read as --pack-alias X (rc 0, a wrong
    # received-file record). Every caller passes full option names (measured over the tests; the row passes two).
    pre = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
    pre.add_argument("--lane-auto", action="store_true")
    auto = pre.parse_known_args()[0].lane_auto
    ap = argparse.ArgumentParser(allow_abbrev=False)
    ap.add_argument("--date")
    ap.add_argument("--lane-auto", action="store_true",
                    help="the daemon's schedule row: the four lane values from the daemon's environment "
                         "(lane_key.lane_args_from_env), then the same lane checks; takes none of the four")
    if not auto:
        LK.add_lane_args(ap)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--gate", action="store_true", help="the interval gate: lock, take in new rows, close finished days")
    ap.add_argument("--pack-alias", action="append", default=[], help="another root the lane's records name the pack by")
    ap.add_argument("--now", type=float, default=None, help="the gate's clock (replays and tests)")
    ap.add_argument("--company-registry", default=None, help="base lane: the fixed list of department lanes (a ROW NEEDED)")
    a = ap.parse_args()
    if auto:
        got, note = LK.lane_args_from_env()
        a.ledger, a.pack, a.socket, a.out = got.ledger, got.pack, got.socket, got.out
        sys.stderr.write(note + "\n")
    lk = LK.resolve_or_exit(a, sys.stderr)
    if lk is None:
        return LK.REFUSED_RC
    lane = Lane(lk, a.pack_alias)
    now = a.now if a.now is not None else time.time()
    try:
        if a.gate:
            rep = gate(lane, now, a.company_registry)
        else:
            date = a.date or day_of(now)
            fd = take_lock(lane)                  # FIX 2 C9: an explicit day fold takes the gate's lock too
            if fd is None:
                log(lane, event="skip", mode="date", day=date, reason="lock held", pid=os.getpid())
                rep = {"date": date, "skipped": "lock held"}
            else:
                try:
                    ledger_rows, gens = read_ledger(lk, [lane.pack] + lane.aliases)
                    rep = do_day(lane, date, ledger_rows, True, now)
                    rep["sources"] = gens
                    rep["periods_refolded"] = [lane.rel(p) for p in fold_periods(lane, day_of(now), True, now, [date])]
                    log(lane, event="folded", day=date, entries=len(rep["written"]), role_known=rep["roles"]["role_known"],
                        role_unknown=rep["roles"]["role_unknown"], refused=len(rep["refused"]), displaced_kept=len(rep["displaced_kept"]),
                        **({"upgrade": rep["upgrade"]} if rep.get("upgrade") else {}))
                finally:
                    os.close(fd)
    except CF.Refused as e:
        return LK.refused(e, sys.stderr)
    except LK.LaneRefused as e:
        return LK.refused(e, sys.stderr)
    if a.json:
        print(json.dumps(rep, ensure_ascii=False, indent=2))
    else:
        if a.gate:
            print("gate %s%s" % (rep["gate"], (": " + rep.get("reason", "")) if rep.get("reason") else ""))
        elif rep.get("skipped"):
            print("%s: skipped - %s" % (rep["date"], rep["skipped"]))
        else:
            print("%s: %d entries written, %d refused; roles shown %d, not shown %d" % (
                rep["date"], len(rep["written"]), len(rep["refused"]), rep["roles"]["role_known"], rep["roles"]["role_unknown"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
