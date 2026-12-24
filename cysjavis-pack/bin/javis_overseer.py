#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_overseer.py - the overseer twin (감독관, S1-SUPERVISOR unit 19a). WATCH ONLY: it reads records, decides what code can
decide, writes its own ledger and finding files, and is the department overseer's ONLY sender (ROUTING-CONTRACT v1 line 6).
It types nothing, keys nothing, edits nothing outside round/overseer/, rules on nothing.

Verbs
  round     one live round (a schedule job every tick_secs): records up to now -> checks -> episodes -> messages -> one ledger line.
  replay    the same rounds over a past window, tick by tick, from the records alone; messages go to --queue-file (required),
            never to a seat. S4 (status) is off in a replay and the ledger says so.
  rows / show / ledger   read verbs for the overseer seat (the round's undecided rows, a finding file, the ledger tail).
  grade     the seat's ONE write path: its grade of a row (appended to seat-grades.jsonl), a check-in, or "the twin missed".
Records read (never a screen, never a key): <lane state>/analytics.db (mode=ro), the seats' transcripts (found by session id
under transcript_globs), <lane state>/queue-state.json and queue-expired.json, files named in done-lines, `cys status --json`.
Checks decided by code: S1 deaf, S2 mid-turn stall, S4 dead seat (live), S5 lane stop, F1 hash mismatch, F2 claimed path
absent (live), L1 erased output, L5 not English, L6 report kind; I1 / I2 exemptions (the residue and [FINAL] content are rows
for the seat, never NOW by code). Classes (contract line 1): STOPPED / FALSE_REPORT / a seat's IDLE grade = NOW; counted SLOPPY,
episodes found already closed, missed ticks = DAILY; clean rounds, closings, proof-of-life, zeros = LEDGER.
Receivers (contract line 2): about a worker, reviewer or the CSO -> the head; about the head, a lane stop or the overseer
itself -> the head office (the base lane's master); a receiver with an open STOPPED episode gets nothing but the overseer seat's rows wake (the rule in seats_due); its lines go one
level up as ONE combined line (line 3). One message per episode, again when its measure doubles, at most 3 (line 4).
Thresholds, patterns and hours: resources/overseer_thresholds.json (OVERSEER_THRESHOLDS overrides the path).
Writes: <pack>/round/overseer/ only (ledger.jsonl, findings.jsonl, findings/, rounds/, daily/, outbox/, seat-grades.jsonl).
Exit: 0 ok, 1 a failed round (hard stop) or a refused grade, 2 usage / refused.
"""
import argparse
import bisect
import datetime as dt
import fnmatch
import glob
import hashlib
import io
import json
import os
import re
import shlex
import signal
import stat
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 layer 4: the sibling import below writes no __pycache__, whatever the caller's env
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:        # javis_safe_io sits beside this file; `python3 -I` leaves the script's folder off sys.path
    sys.path.insert(0, HERE)
from javis_safe_io import Refused, append_owned, connect_sqlite_ro, open_regular, read_regular  # noqa: E402
DEFAULT_THRESH = os.path.join(os.path.dirname(HERE), "resources", "overseer_thresholds.json")
# Byte cap of load_cfg's read through javis_safe_io (integration-0.15.2 SAFEIO), >= 10x the largest file measured on the dev host
# 2026-11-25 by lstat only: overseer_thresholds.json 2,823 bytes (the shipped copy; no installed pack carries one yet), so the
# 1 MiB floor.
THRESH_CAP = 1 << 20
# Seconds analytics.db may take to open (SAFEIO FIX1, codex M5): the accepted code's own SQLite busy timeout (10), so a locked
# database waits as long as before; a FIFO or a stuck open ends Refused("deadline") after it, 1/12 of round_hard_stop_secs (120),
# and a replay - which builds its records before any timer - is bounded by it too.
ANALYTICS_TIMEOUT = 10
GRADES = ("IDLE", "STOPPED", "SLOPPY", "FALSE_REPORT", "CLEAN")
HANGUL = re.compile(r"[가-힣ㄱ-ㆎ]")
LETTERS = re.compile(r"[A-Za-z가-힣]")


class StateError(Exception):
    """A state file of round/overseer/ that is not a regular file (codex r1 M7): refused at once, never waited on."""


class HardStop(Exception):
    pass


# ---------------------------------------------------------------- config, paths, time
def _cfg_root(path):
    """The pack root (the folder holding bin/) when path is lexically inside it, else None. Lexical only: nothing is stat-ed
    or followed here."""
    root = os.path.dirname(HERE)
    full = os.path.normcase(os.path.normpath(os.path.abspath(path)))
    return root if full.startswith(os.path.normcase(root) + os.sep) else None


def load_cfg():
    """The thresholds file as an object. Under the pack root the read passes that root as owned_dir (RULING-SAFEIO-FIX1-CLOSE
    item 2a), so a linked folder below it (a linked resources/) is Refused("link"), never followed. A path outside the pack
    (OVERSEER_THRESHOLDS naming a file the user placed) has no root of ours: a read with no owned root follows links the user
    placed. A refusal is an OSError, as a missing file is."""
    p = os.environ.get("OVERSEER_THRESHOLDS") or DEFAULT_THRESH
    return json.loads(read_regular(p, THRESH_CAP, owned_dir=_cfg_root(p)).decode("utf-8"))


def pack_dir():
    return os.path.realpath(os.environ.get("CYS_PACK_DIR") or os.path.expanduser("~/.cys/pack"))


def ov_dir():
    return os.path.join(pack_dir(), "round", "overseer")


def lane_socket():
    """The lane's daemon socket. The BASE daemon gives its command jobs no CYS_SOCKET, so unset or empty is the base socket
    (REFL F7; the rule of ctxstore/lane_key.lane_args_from_env). Windows is left as it was (its base socket is a pipe name)."""
    sock = os.environ.get("CYS_SOCKET") or ""
    if sock or os.name == "nt":
        return sock
    return os.path.join(os.path.realpath(os.path.expanduser("~")), ".local", "state", "cys", "cys.sock")


def state_dir():
    return os.environ.get("OVERSEER_STATE_DIR") or (os.path.dirname(lane_socket()) if lane_socket() else "")


def head_office_socket(cfg):
    v = cfg.get("head_office_socket", "auto")
    if v != "auto":
        return os.path.expanduser(v) if v else ""
    sd = state_dir().rstrip("/")
    if os.path.basename(sd).startswith("cys-dept-"):
        return os.path.join(os.path.dirname(sd), "cys", "cys.sock")
    return ""


def dept_label():
    b = os.path.basename(state_dir().rstrip("/"))
    return b[len("cys-dept-"):] if b.startswith("cys-dept-") else "base"


def now():
    v = os.environ.get("OVERSEER_NOW")
    return dt.datetime.fromisoformat(v).timestamp() if v else time.time()


def iso(t):
    return dt.datetime.fromtimestamp(t).astimezone().isoformat(timespec="seconds")


def parse_ts(s):
    try:
        return dt.datetime.fromisoformat(str(s).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def ymd(t):
    return dt.datetime.fromtimestamp(t).astimezone().strftime("%Y%m%d")


def norm(s):
    return re.sub(r"\s+", " ", s or "").strip()


def role_in(role, pats):
    return any(fnmatch.fnmatch(role or "", p) for p in pats)


SF_DATALESS = 0x40000000


def _dataless(path):
    """An evicted cloud file (macOS SF_DATALESS, by stat only): it is never opened - a read would download it or fail
    (EDEADLK). The claim check treats it as undecided. A stat that fails for any reason but "no such file" is uncertain
    metadata = refused: True (codex-2 r2 R2-M1: a stat failure is not permission to open)."""
    try:
        return bool(getattr(os.stat(path), "st_flags", 0) & SF_DATALESS)
    except (FileNotFoundError, NotADirectoryError):
        return False
    except OSError:
        return True


CLOUD_NOTE = "not checked: cloud-managed"


def _homes():
    hs = [os.path.expanduser("~")]
    try:
        import pwd
        hs.append(pwd.getpwuid(os.getuid()).pw_dir)
    except (ImportError, KeyError, AttributeError, OSError):
        pass
    return [h for i, h in enumerate(hs) if h and h not in hs[:i]]


def cloud_roots():
    """The cloud-managed roots (data: cloud_managed_roots) under $HOME AND the passwd home, as component lists, case-folded
    (macOS volumes are case-insensitive: ~/desktop is ~/Desktop)."""
    out = []
    for h in _homes():
        for r in CFG.get("cloud_managed_roots", []):
            rr = r[2:] if r.startswith("~/") else r
            out.append(_parts(os.path.join(h, rr)))
    return out


def _parts(p):
    return [c.casefold() for c in os.path.normpath(p).split(os.sep) if c]


def _under(parts, roots, glob_ok=False):
    """parts lies at or under one of roots; with glob_ok a component may be a glob pattern that could MATCH the root's
    component (a pattern that can reach into a root is under it: ~/Library/Mobile?Documents/x, ~/*/x)."""
    for r in roots:
        if len(parts) < len(r):
            continue
        if all(a == b or (glob_ok and any(ch in a for ch in "*?[") and fnmatch.fnmatchcase(b, a)) for a, b in zip(parts, r)):
            return True
    return False


def cloud_managed(path, glob_ok=False):
    """True when path lies under a cloud-managed root - the owner's absolute rules (no reading of the iCloud tree, no
    SF_DATALESS open): such a path is never stat-ed, listed, globbed, opened or hashed; a claim naming it is CLOUD_NOTE.
    Links are resolved BEFORE the root test, one component at a time from the top, by lstat + readlink only (never a
    follow), and each prefix is tested lexically before it is looked at - so nothing under a root is ever looked up (head
    605: "realpath of the parent, no follow of the leaf"; this walk also stops at a parent link INTO a root before any
    lookup there). Doubt (a link loop, more than 40 hops, an unreadable link) = cloud-managed: "not checked" is the safe
    side. A component that does not exist ends the walk: nothing further can be a link."""
    roots = cloud_roots()
    if not roots:
        return False
    p = os.path.normpath(os.path.abspath(os.path.expanduser(os.fsdecode(path))))
    for _ in range(40):
        if _under(_parts(p), roots, glob_ok):
            return True
        drive, rest = os.path.splitdrive(p)
        comps = [c for c in rest.split(os.sep) if c]
        cur = drive + os.sep
        moved = False
        for i, c in enumerate(comps):
            nxt = os.path.join(cur, c)
            if _under(_parts(nxt), roots, glob_ok):
                return True
            if glob_ok and any(ch in c for ch in "*?["):
                return False               # a pattern component: not a link; the root test above already ran
            try:
                st = os.lstat(nxt)
            except (FileNotFoundError, NotADirectoryError):
                return False
            except OSError:
                return True               # uncertain metadata = refused (codex-2 r2 R2-M1)
            if stat.S_ISLNK(st.st_mode):
                try:
                    tgt = os.readlink(nxt)
                except OSError:
                    return True
                p = os.path.normpath(os.path.join(cur, tgt, *comps[i + 1:]))
                moved = True
                break
            cur = nxt
        if not moved:
            return False
    return True


def no_materialize():
    """macOS: this process never downloads an evicted (dataless) file - such a read FAILS instead (setiopolicy_np
    IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES=3, IOPOL_SCOPE_PROCESS=0, IOPOL_MATERIALIZE_DATALESS_FILES_OFF=1, values from
    the SDK's sys/resource.h). Elsewhere, or on any error, a no-op; returns True when set."""
    if sys.platform != "darwin":
        return False
    try:
        import ctypes
        import ctypes.util
        libc = ctypes.CDLL(ctypes.util.find_library("c") or "libc.dylib", use_errno=True)
        return libc.setiopolicy_np(3, 0, 1) == 0
    except Exception:
        return False


_NO_MAT = []


def ensure_no_materialize():
    """The process-wide no-download policy (no_materialize) before the first open of a seat-named file - whichever verb
    reaches the open boundary first; set once per process."""
    if not _NO_MAT:
        _NO_MAT.append(no_materialize())
    return _NO_MAT[0]


def read_msg(path, n=65536):
    """(the first n characters of a message file, None) - or (None, why): an evicted (SF_DATALESS) file is never read (flag
    from the stat, then again from the OPENED descriptor before the first read - gemini r2 a6), an open that fails."""
    if _dataless(path):
        return None, "dataless"
    ensure_no_materialize()
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0))
    except OSError:
        return None, "unreadable"
    with os.fdopen(fd, "rb") as fh:
        if getattr(os.fstat(fd), "st_flags", 0) & SF_DATALESS:
            return None, "dataless"
        return fh.read(n * 4).decode("utf-8", "replace")[:n], None


def read_tail(path, n, *, expected=None):
    """The last n bytes of a REGULAR file, or None (refused or unreadable): never under a cloud-managed root, never an
    evicted file (stat, then the flag again from the opened descriptor), never a FIFO / device / directory.
    19b I/O site (head 605): becomes javis_safe_io.read_regular (branch s1-safeio) in one line when that helper lands.
    19b TARGETED (head 605, RULING-SAFEIO-FIX1-CLOSE item 3): the R2-M2 read rule - never a link at the path (O_NOFOLLOW on
    POSIX; Windows follows as before, ruling B), never more than n bytes (the file may grow after the fstat)."""
    if cloud_managed(path) or _dataless(path):
        return None
    ensure_no_materialize()
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        return None
    with os.fdopen(fd, "rb") as fh:
        st_ = os.fstat(fd)
        if getattr(st_, "st_flags", 0) & SF_DATALESS or not stat.S_ISREG(st_.st_mode):
            return None
        if expected is not None and _claim_stamp(st_) != expected:
            return None
        fh.seek(max(0, st_.st_size - n))
        data = fh.read(n)
        if expected is not None and _claim_stamp(os.fstat(fd)) != expected:
            return None
        return data


def seat_model(session_file, tail=262144):
    """The newest assistant record's message.model in a seat's transcript (its last `tail` bytes), or None: no file, a
    cloud-managed or evicted file, no assistant record with a real model ("<synthetic>" records are not a model)."""
    data = read_tail(session_file, tail) if session_file else None
    if data is None:
        return None
    model = None
    for line in data.splitlines():
        if b'"assistant"' not in line:
            continue
        try:
            o = json.loads(line)
        except ValueError:
            continue
        msg = o.get("message") if isinstance(o, dict) and o.get("type") == "assistant" else None
        m = msg.get("model") if isinstance(msg, dict) else None
        if isinstance(m, str) and m and not m.startswith("<"):
            model = m
    return model


def h16_file(path, full=False, *, expected=None):
    """sha16 of a file's bytes (full=True: the whole SHA-256, for the claim check), or None: a path under a cloud-managed
    root, an evicted (SF_DATALESS) file, an open that fails. The dataless flag is read again from the OPENED descriptor (fstat) before the first read, so a file evicted
    between the stat and the open is still never read (codex-2 r2 race model)."""
    if cloud_managed(path) or _dataless(path):
        return None
    ensure_no_materialize()
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0))
    except OSError:
        return None
    with os.fdopen(fd, "rb") as fh:
        st = os.fstat(fd)
        if getattr(st, "st_flags", 0) & SF_DATALESS:
            return None
        if expected is not None and (not stat.S_ISREG(st.st_mode) or _claim_stamp(st) != expected):
            return None
        d = hashlib.sha256()
        left = st.st_size if expected is not None else None
        while left is None or left > 0:
            b = fh.read(1 << 20 if left is None else min(left, 1 << 20))
            if not b:
                break
            d.update(b)
            if left is not None:
                left -= len(b)
        if expected is not None and (left != 0 or _claim_stamp(os.fstat(fd)) != expected):
            return None
    return d.hexdigest() if full else d.hexdigest()[:16]


def h16_text(s):
    return hashlib.sha256(s.encode("utf-8")).hexdigest()[:16]


# ---------------------------------------------------------------- writes (round/overseer/ only)
def guard(path):
    rp, root = os.path.realpath(path), os.path.realpath(ov_dir())
    if rp != root and not rp.startswith(root + os.sep):
        raise SystemExit("refused: write outside round/overseer/: %s" % path)


def append_jsonl(path, obj):
    """obj None appends nothing: a round's first call, proving the append path before it writes or sends anything (SAFEIO
    FIX1 - on Windows the helper refuses every append, so the round fails there before a half-done record or delivery)."""
    guard(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    try:    # owned_dir = the pack root itself (codex M1): no link on round/, round/overseer/ or below, no hard link, our own
        # regular file, never waits on a FIFO
        append_owned(path, "" if obj is None else json.dumps(obj, ensure_ascii=False) + "\n", pack_dir())
    except Refused as e:
        raise StateError("%s is refused for append (%s: %s)" % (path, e.reason, e.detail))
    except OSError as e:
        raise StateError("%s cannot be opened for append (%s)" % (path, e.strerror))


def write_text(path, text):
    """The safe write of S1-MGRLOOP M1 (codex r1 M1 = gemini m5 here): the new text goes into a FRESH file created
    exclusively (O_EXCL: no existing name, no link followed) under a random name in the directory guard() verified, and
    the final name is replaced only from that owned file. A predictable <name>.tmp is never opened."""
    guard(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path), prefix="." + os.path.basename(path) + ".", suffix=".tmp")
    fh = os.fdopen(fd, "w", encoding="utf-8")
    try:
        guard(tmp)                    # the directory that holds the fresh file is still inside round/overseer/
        with fh:
            fh.write(text)
        os.replace(tmp, path)
    except BaseException:
        fh.close()
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def read_jsonl(path):
    """Opened without blocking (a FIFO or device would wait forever on a plain open) and read only when it is a regular
    file; anything else is a StateError (codex r1 M7)."""
    out = []
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0))
    except FileNotFoundError:
        return out
    with os.fdopen(fd, "r", encoding="utf-8", errors="replace") as fh:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise StateError("%s is not a regular file" % path)
        for ln in fh:
            if ln.strip():
                try:
                    out.append(json.loads(ln))
                except ValueError:
                    pass
    return out


def rel(path):
    return os.path.relpath(path, pack_dir())


# ---------------------------------------------------------------- shell reading (sends, erased output)
def shell_split(cmd):
    """(bare, codes): the command with quoted strings and heredoc bodies blanked out, and the interpreter code found in
    python -c "..." strings and heredocs fed to an interpreter (scanned only for the in-code shapes)."""
    interp = re.compile(CFG["patterns"]["interpreter"])
    bare, codes, i, n = [], [], 0, len(cmd)
    pending = []      # heredoc words waiting for the end of the line
    line_start = 0
    while i < n:
        c = cmd[i]
        if c == "\n":
            bare.append(c)
            i += 1
            if pending:
                for word, strip_tabs, is_code in pending:
                    body = []
                    while i < n:
                        j = cmd.find("\n", i)
                        j = n if j < 0 else j
                        ln = cmd[i:j]
                        i = j + 1 if j < n else n
                        if (ln.lstrip("\t") if strip_tabs else ln) == word:
                            break
                        body.append(ln)
                    if is_code:
                        codes.append("\n".join(body))
                    bare.append(" \n")
                pending = []
            line_start = len(bare)
            continue
        if c == "\\" and i + 1 < n:
            bare.append(cmd[i:i + 2])
            i += 2
            continue
        if c in ("'", '"'):
            j, q = i + 1, c
            while j < n and cmd[j] != q:
                j += 2 if (q == '"' and cmd[j] == "\\") else 1
            s = cmd[i + 1:min(j, n)]
            head = "".join(bare[line_start:])
            if re.search(r"(?:^|[\s;&|(])(?:\S*/)?python[0-9.]*\s+(?:-\S+\s+)*-c\s*$", head):
                codes.append(s)
            bare.append(" ")
            i = j + 1
            continue
        m = re.match(r"<<(-?)\s*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\2", cmd[i:])
        if m:
            head = "".join(bare[line_start:]).split()
            first = next((w for w in head if "=" not in w), "")
            pending.append((m.group(3), m.group(1) == "-", bool(interp.match(first))))
            bare.append("<<HEREDOC")
            i += m.end()
            continue
        bare.append(c)
        i += 1
    return "".join(bare), codes


def cys_sends(cmd):
    """The cys send calls in one Bash command: [{socket, to, file, text}]."""
    flat = cmd.replace("\n", " ; ")
    try:
        lx = shlex.shlex(flat, posix=True, punctuation_chars=True)
        lx.whitespace_split = True
        toks = list(lx)
    except ValueError:
        toks = None
    out, var = [], {}
    if toks is None:
        for m in re.finditer(r"\bcys\b[^;&|\n]*?\bsend\b(?!-)[^;&|\n]*", cmd):
            seg = m.group(0)
            to = re.search(r"--to\s+(\S+)", seg)
            fi = re.search(r"--file\s+\"?([^\"\s]+)", seg)
            so = re.search(r"--socket\s+\"?([^\"\s]+)", seg)
            out.append({"socket": so.group(1) if so else None, "to": to.group(1) if to else None,
                        "file": fi.group(1) if fi else None, "text": None, "vars": {}})
        return out
    seg = []
    for tok in toks + [";"]:
        if tok and set(tok) <= set(";&|()"):
            while seg and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", seg[0]):
                k, v = seg.pop(0).split("=", 1)
                var[k] = v
            while seg and seg[0] == "env":
                seg.pop(0)
                while seg and (seg[0].startswith("-") or "=" in seg[0]):
                    seg.pop(0)
            if seg and os.path.basename(seg[0]) == "cys" and "send" in seg[1:]:
                a = seg[1:]
                k = a.index("send")
                d = {"socket": None, "to": None, "file": None, "text": None, "vars": dict(var)}
                j, pos = 0, []
                while j < len(a):
                    if a[j] in ("--socket", "--to", "--file", "--surface") and j + 1 < len(a):
                        d[a[j][2:]] = a[j + 1]
                        j += 2
                        continue
                    if j > k and not a[j].startswith("--"):
                        pos.append(a[j])
                    j += 1
                d["text"] = pos[0] if pos else None
                out.append(d)
            seg = []
        else:
            seg.append(tok)
    return out


def expand(p, var):
    if not p:
        return None
    m = re.fullmatch(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?(.*)", p)
    if m:
        if m.group(1) not in var:
            return None
        p = var[m.group(1)] + m.group(2)
    p = re.sub(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?", lambda x: var.get(x.group(1), x.group(0)), p)
    if "$" in p:
        return None
    return os.path.expanduser(p)


def resolve_msg_file(p):
    """(path or None, cloud): a candidate under a cloud-managed root is never looked at - it answers (None, True)."""
    cands = [p] if os.path.isabs(p) else [os.path.join(base, p) for base in (pack_dir(), os.path.expanduser("~"))]
    for q in cands:
        if cloud_managed(q):
            return None, True
        if os.path.isfile(q):
            return q, False
    return None, False


# ---------------------------------------------------------------- records
def open_analytics(db, state_root=None):
    """<lane state>/analytics.db read-only through javis_safe_io.connect_sqlite_ro (SAFEIO FIX1, codex M5): a FIFO, device,
    link or evicted file is Refused before SQLite sees it; the connection is bound to the very file that was checked (a swap
    between the check and SQLite's open is Refused("changed"), never another file's rows); SQLite's open runs in a thread given
    ANALYTICS_TIMEOUT, so a FIFO or a stuck open swapped in at connect is Refused("deadline") - SQLite retries its open on
    EINTR, which neither the round's SIGALRM hard stop nor a replay (no timer yet) could cut. state_root: the lane state
    folder, the stable root of this read - a link there is Refused too. A missing file is FileNotFoundError."""
    return connect_sqlite_ro(db, ANALYTICS_TIMEOUT, state_root)


def oserror_text(e):
    """A refusal or another OSError as 'reason: detail', for a line of the round's ledger."""
    if isinstance(e, Refused):
        return "%s: %s" % (e.reason, e.detail)
    return "%s: %s" % (type(e).__name__, getattr(e, "strerror", None) or e)


class Records:
    """Everything the twin reads, kept in time order and cut at t by the checks. A replay builds it once for its window; a
    live round builds it from the tail of each current transcript."""

    def __init__(self, t_from, t_to, tail_bytes=None):
        self.files = 0
        self.lines = 0
        self.ev = {}          # role -> sorted event times (analytics: every tool call, sub-agents included)
        self.recs = {}        # role -> [(t, kind, data, path, line)]
        self.sess_role = {}
        self.sess_last = {}
        self.sev = {}         # S8: (role, session id) -> sorted event times
        self.read = {}        # S8: transcript file read -> the role it was read under
        self.span = (t_from, t_to, tail_bytes)
        self.before = {}      # role -> its last tool event BEFORE the read window (codex r1 M5 / gemini 1: the anchor)
        self.refused = []     # records not read, each one said in every ledger line built from these records ("off")
        db = os.path.join(state_dir(), "analytics.db")
        con = None
        try:    # no exists() first: it follows links (gemini 2(3)); a missing file is the no-analytics path as before
            con = open_analytics(db, state_dir() or None)
        except FileNotFoundError:
            pass
        except OSError as e:  # Refused (a FIFO, link, device, evicted or swapped file, no open within ANALYTICS_TIMEOUT, or
            # Windows) or a stat error exists() used to read as absent: the same no-analytics path, and said so
            self.refused.append("records: %s refused (%s) - read as absent: no tool events, so no transcript is read"
                                % (db, oserror_text(e)))
        if con is not None:
            try:
                for role, ts in con.execute("SELECT role, MAX(ts) FROM events WHERE ts < ? GROUP BY role", (t_from,)):
                    if role and ts is not None:
                        self.before[role] = ts
                for sid, role, ts in con.execute("SELECT session_id, role, ts FROM events WHERE ts >= ? AND ts <= ?", (t_from, t_to)):
                    if not role or ts is None:
                        continue
                    self.ev.setdefault(role, []).append(ts)
                    if sid:
                        self.sess_role[sid] = role
                        self.sess_last[sid] = max(ts, self.sess_last.get(sid, 0))
                        self.sev.setdefault((role, sid), []).append(ts)
                    self.lines += 1
            finally:
                con.close()
            self.files += 1
        for v in list(self.ev.values()) + list(self.sev.values()):
            v.sort()
        idx = {}
        for pat in CFG["transcript_globs"]:
            for d in glob.glob(os.path.expanduser(pat)):
                try:
                    names = os.listdir(d)
                except OSError:
                    continue
                for nm in names:
                    if nm.endswith(".jsonl") and nm[:-6] in self.sess_role:
                        p = os.path.join(d, nm)
                        try:
                            w = os.path.getmtime(p)
                        except OSError as e:      # gone since the listing: skipped and said, the round goes on
                            self.refused.append("records: transcript %s skipped (%s)" % (p, oserror_text(e)))
                            continue
                        if nm[:-6] not in idx or w > idx[nm[:-6]][0]:     # one id in two folders (the seat changed its
                            idx[nm[:-6]] = (w, p)                         # account folder): the newer written counts
        self.idx = {sid: p for sid, (_, p) in idx.items()}       # S8: session id -> the transcript the globs found
        for sid, p in self.idx.items():
            self._parse(p, self.sess_role[sid], t_from, t_to, tail_bytes)
        for v in self.recs.values():
            v.sort(key=lambda r: r[0])
        # activity = tool events (the approved design's S-B): a seat's text is not activity (a head that writes "waiting for
        # the cycle" and then hears nothing is deaf from its last tool call - H3 of the worked example)
        self.act = {role: list(v) for role, v in self.ev.items()}
        self.rtimes = {role: [r[0] for r in v] for role, v in self.recs.items()}
        self._sends()

    def _parse(self, path, role, t_from, t_to, tail_bytes):
        out = self.recs.setdefault(role, [])
        try:    # a regular file only: a FIFO, device, link or evicted file is Refused, never waited on
            fd = open_regular(path)
        except (OSError, ValueError) as e:  # gemini 2(3): ONE such transcript in the shared projects folders is skipped and
            self.refused.append("records: transcript %s skipped (%s)" % (path, oserror_text(e)))    # said, the round goes on
            return
        with os.fdopen(fd, "rb") as fh:
            start, lineno = 0, 0
            size = os.fstat(fh.fileno()).st_size
            if tail_bytes and size > tail_bytes:
                start = size - tail_bytes
                while True:
                    chunk = fh.read(min(1 << 22, start - fh.tell()))
                    if not chunk:
                        break
                    lineno += chunk.count(b"\n")
                fh.seek(start)
                skipped = fh.readline()
                lineno += 1 if skipped.endswith(b"\n") else 0
            self.files += 1
            self.read[path] = role
            for raw in fh:
                lineno += 1
                if b'"timestamp"' not in raw:
                    continue
                try:
                    o = json.loads(raw)
                except ValueError:
                    continue
                t = parse_ts(o.get("timestamp"))
                if t is None or t < t_from or t > t_to:
                    continue
                self.lines += 1
                typ = o.get("type")
                if typ == "user":
                    c = (o.get("message") or {}).get("content")
                    texts = []
                    if isinstance(c, str):
                        texts.append(c)
                    elif isinstance(c, list):
                        for b in c:
                            if isinstance(b, dict) and b.get("type") == "tool_result":
                                out.append((t, "RESULT", None, path, lineno))
                            elif isinstance(b, dict) and b.get("type") == "text":
                                texts.append(b.get("text", ""))
                    for tx in texts:
                        self._inbound(out, t, tx, path, lineno)
                elif typ == "attachment":
                    p = (o.get("attachment") or {}).get("prompt")
                    if isinstance(p, list):
                        p = " ".join(b.get("text", "") for b in p if isinstance(b, dict))
                    if isinstance(p, str):
                        self._inbound(out, t, p, path, lineno)
                elif typ == "assistant":
                    if o.get("isApiErrorMessage"):
                        out.append((t, "ERR", None, path, lineno))
                    for b in (o.get("message") or {}).get("content") or []:
                        if not isinstance(b, dict):
                            continue
                        if b.get("type") == "tool_use":
                            inp = b.get("input") or {}
                            tmo = inp.get("timeout")      # a declared timeout (ms): the call may run until then (codex r1 M6)
                            out.append((t, "TOOL", {"name": b.get("name"), "bg": bool(inp.get("run_in_background")),
                                                    "cmd": str(inp.get("command", "")) if b.get("name") == "Bash" else "",
                                                    "timeout_s": tmo / 1000.0 if isinstance(tmo, (int, float)) and not isinstance(tmo, bool) and tmo > 0 else 0},
                                        path, lineno))
                        elif b.get("type") == "text" and b.get("text", "").strip():
                            out.append((t, "TEXT", b["text"], path, lineno))
                elif typ == "system" and o.get("subtype") in ("turn_duration", "stop_hook_summary"):
                    out.append((t, "END", None, path, lineno))

    @staticmethod
    def _inbound(out, t, text, path, lineno):
        if "<task-notification>" in text:
            out.append((t, "NOTE", None, path, lineno))
        for seg in re.split(r"</?pasted_content[^>]*>", text):
            s = seg.strip()
            if s.startswith("["):
                out.append((t, "IN", s, path, lineno))

    def _sends(self):
        """Every cys send in the seats' Bash calls, with its body (message file or inline text) and target socket."""
        self.sends = []
        own = os.path.realpath(lane_socket()) if lane_socket() else ""
        for role, recs in self.recs.items():
            for t, kind, data, path, line in recs:
                if kind != "TOOL" or "send" not in data["cmd"] or "cys" not in data["cmd"]:
                    continue
                for s in cys_sends(data["cmd"]):
                    body, src = None, None
                    if s.get("file"):
                        named = expand(s["file"], s["vars"])
                        fp, cloud = resolve_msg_file(named) if named else (None, False)
                        if cloud:
                            src = "%s: %s" % (CLOUD_NOTE, named)        # never read: counted, never a finding
                        elif fp and os.path.getmtime(fp) > t + 2:
                            src = "rewritten after the send: %s" % fp     # its text now belongs to a later send
                        elif fp:
                            body, why = read_msg(fp)
                            src = fp if why is None else ("%s, not read: %s" % (why, fp) if why == "dataless" else None)
                    elif s.get("text"):
                        body, src = s["text"], "inline"
                    raw = s.get("socket")
                    if raw in ("$CYS_SOCKET", "${CYS_SOCKET}") and "CYS_SOCKET" not in s["vars"]:
                        raw = None                                   # the seat's own lane socket from its environment
                    sock = expand(raw, s["vars"]) if raw else lane_socket()
                    lane = bool(sock) and os.path.realpath(sock) == own if own else not s.get("socket")
                    self.sends.append({"t": t, "from": role, "to": s.get("to"), "socket": sock or "", "lane": lane,
                                       "body": body, "src": src, "path": path, "line": line, "end": None,
                                       "vars": claim_cmd_vars(data["cmd"], s["vars"])})
        self.sends.sort(key=lambda x: x["t"])

    def cut(self, role, t0, t1):
        """records of a role with t0 < t <= t1"""
        ts = self.rtimes.get(role, [])
        return self.recs.get(role, [])[bisect.bisect_right(ts, t0):bisect.bisect_right(ts, t1)]

    def last_act(self, role, t, anchor=True):
        """The last tool event at or before t; with none in the read window, the role's last event before it (the anchor,
        for stop detection - a seat with a waiting line; the idle rows I1 / I2 read the window only: anchor=False)."""
        a = self.act.get(role, [])
        i = bisect.bisect_right(a, t)
        if i:
            return a[i - 1]
        if not anchor:
            return None
        b = self.before.get(role)
        return b if b is not None and b <= t else None

    def any_act(self, role, t0, t1):
        a = self.act.get(role, [])
        i = bisect.bisect_left(a, t0)
        return i < len(a) and a[i] < t1

    def last_any(self, role, t):
        """the later of the last tool event and the last transcript record - for S2, where any record shows the turn moving"""
        a = self.last_act(role, t)
        ts = self.rtimes.get(role, [])
        i = bisect.bisect_right(ts, t)
        b = ts[i - 1] if i else None
        return max([x for x in (a, b) if x is not None] or [None]) if (a or b) else None

    def last_rec(self, role, t, kinds=None):
        ts = self.rtimes.get(role, [])
        for r in reversed(self.recs.get(role, [])[:bisect.bisect_right(ts, t)]):
            if kinds is None or r[1] in kinds:
                return r
        return None

    def roles(self):
        return sorted(set(self.act) | set(self.ev))

    def view(self, role, sid, path):
        """S8: ONE session of a role (its file and its events) - what that role is graded from, None = its file was not
        read. A file the counted checks read under this role is reused; any other is read into this view only, so the
        counted checks keep exactly their own evidence (codex M3)."""
        v = object.__new__(Records)
        v.__dict__.update(self.__dict__)
        if self.read.get(path) == role:
            v.recs = {role: [x for x in self.recs.get(role, []) if x[3] == path]}
            v.sends = [s for s in self.sends if s["path"] == path]
        else:
            v.recs, v.read, v.refused = {}, {}, []
            v._parse(path, role, *self.span)
            if path not in v.read:
                return None
            v.recs[role].sort(key=lambda r: r[0])
            v._sends()
        v.rtimes = {role: [x[0] for x in v.recs[role]]}
        v.act = v.ev = {role: self.sev.get((role, sid), [])}
        v.before = {}
        return v


def pair_deliveries(rec, expired):
    """Replay: a send's end = its delivery into the receiver's session (text match), or its expiry (queue-expired.json).
    Without either: a receiver that got nothing at all after the send is still waiting; one that did get other lines is
    "unverifiable" (the text may be unknown - a rewritten message file - or delivered in a form not matched) and is NOT
    judged as waiting: a finding rests on a record."""
    ins = {}
    for role, recs in rec.recs.items():
        ins[role] = [(r[0], norm(r[2])) for r in recs if r[1] == "IN"]
    for s in rec.sends:
        if not s["lane"] or not s["to"]:
            continue
        if not rec.recs.get(s["to"]):
            s["how"] = "unseen"          # no transcript (codex, gemini): a delivery cannot be seen, so no wait is judged
            continue
        key = norm(s["body"])[:60] if s["body"] else ""
        for t, txt in (ins.get(s["to"], []) if key else []):
            if t >= s["t"] - 5 and key in txt:
                s["end"] = t
                break
        if s["end"] is None and key:
            for x in expired:
                if x.get("role") == s["to"] and key[:40] in norm(x.get("text", "")) and abs((x.get("enqueued_at") or 0) - s["t"]) < 300:
                    s["end"] = x.get("expired_at")
                    s["how"] = "expired"
                    break
        if s["end"] is None:
            later = any(t > s["t"] + 5 for t, txt in ins.get(s["to"], []))
            # a message file rewritten after its send has an unknown body: nothing can pair it, so it is never judged
            # as waiting (gemini r1 4) - unverifiable, and no NOW rests on it
            s["how"] = "unverifiable" if (later or not key) else "waiting"
        else:
            s.setdefault("how", "paired")


# ---------------------------------------------------------------- the twin's own state (rebuilt from its files)
class State:
    def __init__(self):
        o = ov_dir()
        self.findings = read_jsonl(os.path.join(o, "findings.jsonl"))
        self.ledger = read_jsonl(os.path.join(o, "ledger.jsonl"))
        self.grades = read_jsonl(os.path.join(o, "seat-grades.jsonl"))
        self.open = {}
        self.seq = 0
        self.rowseq = 0
        self.rowkeys = set()
        self.rows = {}
        self.graded = set()
        self.done_grades = set()
        self.last_wake = None
        self.last_rows_wake = None
        self.rows_wakes = []
        self.reached = {}         # seat surface -> the last wake line DELIVERED to it
        self.daily = {}
        self.counts = {}
        self.found_keys = set()
        for f in self.findings:
            self._apply(f)
        twin = [x for x in self.ledger if x.get("by") == "twin"]
        self.r = max([x.get("r", 0) for x in twin] or [0])
        self.last_twin_t = parse_ts(twin[-1]["t"]) if twin else None
        self.first_twin_t = parse_ts(twin[0]["t"]) if twin else None
        self.seat_lines = [parse_ts(x["t"]) for x in self.ledger if x.get("by") == "seat"]
        for g in self.grades:
            self.graded.add((g.get("r"), g.get("row")))

    def _apply(self, f):
        ev = f.get("ev")
        if ev == "open":
            self.seq = max(self.seq, int(f["id"][1:]))
            self.open[f["key"]] = dict(f, sent=0)
        elif ev == "msg" and f.get("key") in self.open:
            o = self.open[f["key"]]
            if f.get("n", 0) > o["sent"]:
                o["sent"], o["last_age"] = f.get("n", 0), f.get("age", 0)
        elif ev == "close":
            self.open.pop(f.get("key"), None)
        elif ev == "row":
            self.rowseq = max(self.rowseq, f["row"])
            self.rowkeys.add(f.get("dkey"))
            self.rows[f["row"]] = f
        elif ev == "wake":
            self.last_wake = parse_ts(f["t"])
            if f.get("kind") == "rows":
                self.last_rows_wake = f
                self.rows_wakes.append(f)
        elif ev == "reached":
            self.reached[f["seat"]] = f
        elif ev == "daily":
            self.daily[f["to"]] = f["date"]
            self.counts[f["to"]] = []
        elif ev == "count":
            self.counts.setdefault(f["to"], []).append(f)
        elif ev == "found":
            self.found_keys.add(f.get("fkey"))
        elif ev == "seat":
            self.done_grades.add(f.get("gid"))

    def emit(self, f):
        append_jsonl(os.path.join(ov_dir(), "findings.jsonl"), f)
        self.findings.append(f)
        self._apply(f)


# ---------------------------------------------------------------- the checks
def pending_items(rec, role, t, live_queue):
    """[(since, text, source)] - items waiting for a role at t, and the paused time to subtract."""
    if live_queue is not None:
        return [(x.get("enqueued_at", t) + (x.get("paused_total_secs") or 0), x.get("text", ""), "queue-state.json")
                for x in live_queue if x.get("role") == role and not x.get("expired_at")]
    return [(s["t"], s["body"] or "", "%s:%d" % (s["path"], s["line"])) for s in rec.sends
            if s["lane"] and s["to"] == role and s["t"] <= t and (s["end"] is None or s["end"] > t)
            and s.get("how") not in ("unseen", "unverifiable")]


def strip_quotes(text):
    return re.sub(CFG["patterns"]["quotes"], " ", text, flags=re.S)


def not_english(text):
    rest = strip_quotes(text)
    h = len(HANGUL.findall(rest))
    letters = len(LETTERS.findall(rest)) or 1
    return h >= CFG["english"]["min_hangul"] and h / letters >= CFG["english"]["min_ratio"]


def resolve_claim_path(tok, refused=None):
    """The existing paths a claim token names. A candidate refused by the read boundary (cloud_managed) is appended to
    refused: the claim is then UNKNOWN, never a finding (codex-2 r2 R2-M1)."""
    refused = [] if refused is None else refused
    t = tok.rstrip(".:,")
    if t.startswith("~/"):
        cands = [os.path.expanduser(t)]
    elif t.startswith("round/"):
        cands = [os.path.join(pack_dir(), t)]
    elif t.startswith("_evidence/"):
        cands = [os.path.join(pack_dir(), "round", t)]
    elif t.startswith("/"):
        cands = [t]
    else:                     # a relative path (gemini r1 2): the pack and its round/ (the line's other dirs: check_claims)
        cands = [os.path.join(pack_dir(), t), os.path.join(pack_dir(), "round", t)]
    hits = []
    for c in cands:
        if any(ch in c for ch in "*?["):
            if cloud_managed(c, glob_ok=True):
                refused.append(c)         # a pattern that can reach into a cloud-managed root is never globbed
                continue
            hits += safe_glob(c, refused)
        elif cloud_managed(c):
            refused.append(c)
        elif os.path.exists(c):
            hits.append(c)
    return hits


def safe_glob(pat, refused=None):
    """glob that never looks inside a cloud-managed root (codex-2 r2 R2-M1: every directory expansion / wildcard): the pattern
    is expanded one component at a time; a directory is listed only after its own path passed cloud_managed, and a matched
    entry that leads into a root (itself, or a link on its way) is dropped before anything follows it. Same matches as
    glob.glob for a pattern with no "**": names starting with "." only for a component that starts with "."."""
    refused = [] if refused is None else refused
    drive, rest = os.path.splitdrive(os.path.normpath(pat))
    paths = [drive + os.sep]
    for c in [x for x in rest.split(os.sep) if x]:
        nxt = []
        for base in paths:
            if any(ch in c for ch in "*?["):
                if cloud_managed(base):
                    refused.append(base)
                    continue
                if not os.path.isdir(base):
                    continue
                try:
                    names = sorted(os.listdir(base))
                except OSError:
                    continue
                for n in fnmatch.filter(names, c):
                    if n.startswith(".") and not c.startswith("."):
                        continue
                    x = os.path.join(base, n)
                    (refused if cloud_managed(x) else nxt).append(x)
            else:
                x = os.path.join(base, c)
                (refused if cloud_managed(x) else nxt).append(x)
        paths = nxt
    return [x for x in paths if os.path.lexists(x)]


def claim_is_cloud(tok):
    """The token names a path under a cloud-managed root (a pattern that can reach one counts): CLOUD_NOTE."""
    t = tok.rstrip(".:,")
    if t.startswith(("~/", "/")):
        return cloud_managed(t, glob_ok=True)
    if t.startswith("round/"):
        return cloud_managed(os.path.join(pack_dir(), t), glob_ok=True)
    if t.startswith("_evidence/"):
        return cloud_managed(os.path.join(pack_dir(), "round", t), glob_ok=True)
    return any(cloud_managed(os.path.join(b, t), glob_ok=True) for b in (pack_dir(), os.path.join(pack_dir(), "round")))


def cloud_spans(body):
    """A cloud-managed root whose name has a space (~/Library/Mobile Documents) can never be ONE path token of the path
    pattern; its spellings (tilde and absolute, any case) are found here and each stands as one path token up to the next
    space."""
    out = []
    for h in _homes():
        for r in CFG.get("cloud_managed_roots", []):
            rel = r[2:] if r.startswith("~/") else r
            if not any(ch.isspace() for ch in rel):
                continue
            for spelled in ("~/" + rel, os.path.join(h, rel)):
                for m in re.finditer(re.escape(spelled) + r"[^\s,;)'\"`<>]*", body, re.IGNORECASE):
                    out.append((m.start(), m.end(), m.group(0)))
    return out


def entry_is_cloud(d, name):
    """An entry of a directory that is itself outside every root: only a link can lead into one (lstat of the entry only)."""
    x = os.path.join(d, name)
    return os.path.islink(x) and cloud_managed(x)


# ---------------------------------------------------------------- claim verdicts (P7, 0.15.5, CEO request A2437)
# Ported from item5/claimcheck.py check_hashes (the revised version, sha256 c365e2dcf4eb1e02), under THIS file's read boundary:
# every stat, listing and open below goes through cloud_managed / _dataless / entry_is_cloud first (owner's absolute rules).
# One verdict per hash a line quotes (16 or 64 hex, not an '#id'):
#   VERIFIED         the file the line binds the hash to (or a stated part of it) has exactly that SHA-256
#   FOUND_ELSEWHERE  only a file the line does NOT name has it (a neighbour, a kept copy, a file of a named folder): said, never confirmed
#   ALARM            the line binds the hash to a file that is as it was at the send and has another hash -> F1 -> FALSE_REPORT
#   NO_VERDICT       the rest (changed since, not found, cloud, ambiguous pairing, ...): counted, never a finding
CLAIM_HEX = re.compile(r"(?<![0-9A-Za-z#/_\-])([0-9a-f]{64}|[0-9a-f]{16})(?![0-9A-Za-z]|[./_\-][A-Za-z0-9])")
CLAIM_TOK = re.compile(r"[~/A-Za-z0-9_.\-][A-Za-z0-9_.\-~/+@%=]*")
CLAIM_HASH_WORD = re.compile(r"(?i)(?:sha(?:-?256)?(?:-?16)?|sha16|hash|checksum|digest)\W{0,4}$")
CLAIM_NOT_CURRENT = re.compile(r"(?i)\b(?:was|old|before|previous(?:ly)?|prior|pre-\w+|not|expected|superseded|stale|baseline|from|instead of|no longer)\W{0,12}(?:sha\w*\W{0,3})?$")
CLAIM_PART_WORD = re.compile(r"(?i)\b(?:body|text|table|receipt|field|slice|diff|listing|output|message|line|row|screen|tree|commit|signature|id)\W{0,3}(?:sha\w*\W{0,3})?$")
CLAIM_FIRST_LINES = re.compile(r"first\s+([0-9]{1,9}|[a-z]+)\s+lines?", re.I)
CLAIM_LINE_RANGE = re.compile(r"(?:lines\s+([0-9]{1,9})\s*[-–]\s*([0-9]{1,9})|L([0-9]{1,9})\s*[-–]\s*L([0-9]{1,9}))", re.I)
CLAIM_LINE_HINT = re.compile(r"\bfirst\b.*\bline(?:s)?\b|\blines?\s+[0-9]|(?<![#\w])L[0-9]+\b", re.I)
CLAIM_LINE_WORDS = dict(zip("two three four five six seven eight nine ten".split(), range(2, 11)))
CLAIM_TIGHT = re.compile(r"(?i)^[\s`'\"(\[:=,\-]*(?:(?:is|has|at|now)\s+)?(?:sha(?:-?256)?(?:-?16)?|sha16|hash|checksum|digest)?[\s`'\"(\[:=]*$")
# P7 rule A: a bare file name (no folder) written right before the hash: "test-result.txt <h>", "a.json unchanged <h>"
CLAIM_NAME_BEFORE = re.compile(r"(?<![A-Za-z0-9_.$/~\-])(?P<n>[A-Za-z0-9_.\-]+\.[A-Za-z0-9]{1,8})[`'\"]?\s*(?:(?:unchanged|sha16|sha-?256|sha|is|now|=|:)\s*)*\(?$")
CLAIM_MAX_FILE = 64 << 20       # a file above this is never hashed (as before)
CLAIM_PART_CAP = 8 << 20        # part hashes read at most this much of a file
CLAIM_MAX_DIR = 400             # entries taken from one folder as candidates
CLAIM_BUDGET = 256 << 20        # bytes hashed for ONE line: a tick must not stall on a folder of large files
CLAIM_RECORD_MAX = 64 << 20     # a session record larger than this is not scanned (the verdict then follows record=None)
_claim_sha_cache = {}


def _claim_stamp(st):
    return st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns


def sha256_file(path, budget=None):
    """(sha256 hex, mtime, size, mtime_ns) of a regular local file, or None: under a cloud-managed root, evicted (SF_DATALESS, by stat
    and again on the opened descriptor), not a regular file, larger than CLAIM_MAX_FILE, an open that fails, or beyond the
    per-line byte budget (a one-element list, decremented)."""
    if cloud_managed(path) or _dataless(path):
        return None
    try:
        st = os.stat(path)
    except OSError:
        return None
    if not stat.S_ISREG(st.st_mode) or st.st_size > CLAIM_MAX_FILE:
        return None
    expected = _claim_stamp(st)
    key = (path, expected)
    if key in _claim_sha_cache:
        return _claim_sha_cache[key]
    if budget is not None:
        if budget[0] < st.st_size:
            return None
        budget[0] -= st.st_size
    try:
        digest = h16_file(os.path.realpath(path), full=True, expected=expected)
        if _claim_stamp(os.stat(path)) != expected:
            return None
    except OSError:
        return None
    if digest is None:
        return None
    if len(_claim_sha_cache) > 4096:
        _claim_sha_cache.clear()
    _claim_sha_cache[key] = (digest, st.st_mtime, st.st_size, st.st_mtime_ns)
    return _claim_sha_cache[key]


def _claim_read(path, cap):
    """The whole of a regular local file of at most cap bytes, or None, under the same guards as sha256_file. A local link is
    followed as there: the root test first, then read_tail (which follows none) gets the resolved name."""
    if cloud_managed(path) or _dataless(path):
        return None
    try:
        st = os.stat(path)
    except OSError:
        return None
    if not stat.S_ISREG(st.st_mode) or st.st_size > cap:
        return None
    expected = _claim_stamp(st)
    try:
        data = read_tail(os.path.realpath(path), cap + 1, expected=expected)
        if _claim_stamp(os.stat(path)) != expected:
            return None
    except OSError:
        return None
    return data if data is not None and len(data) == st.st_size else None


def _claim_scope(qualifier):
    """A whole file (None), body section, one-based inclusive range, or unsupported scope."""
    qualifier = qualifier.strip(" \t`'\"*()[]:=").lower()
    if qualifier == "body":
        return "body"
    if qualifier == "first line":
        return (1, 1)
    first = CLAIM_FIRST_LINES.fullmatch(qualifier)
    if first:
        word = first.group(1)
        count = int(word) if word.isascii() and word.isdecimal() else CLAIM_LINE_WORDS.get(word, 0)
        return (1, count) if count else "unsupported"
    span = CLAIM_LINE_RANGE.fullmatch(qualifier)
    if span:
        return tuple(int(n) for n in span.groups() if n is not None)
    if CLAIM_LINE_HINT.search(qualifier) or CLAIM_PART_WORD.search(qualifier + " sha"):
        return "unsupported"
    return None


def _claim_scoped_digest(data, scope):
    if scope == "body":
        marker = re.search(rb"(?m)^## ", data)
        if marker:
            return hashlib.sha256(data[marker.start():]).hexdigest(), "from the first '## ' to the end"
    elif isinstance(scope, tuple):
        start, stop = scope
        lines = data.split(b"\n")
        if lines[-1] == b"":
            lines.pop()
        if 1 <= start <= stop <= len(lines):
            payload = b"\n".join(lines[start - 1:stop])
            if stop < len(lines) or data.endswith(b"\n"):
                payload += b"\n"
            return hashlib.sha256(payload).hexdigest(), f"lines {start}–{stop}"
    return None


def claim_part_hashes(path, want):
    """Does a stated part of a file carry one of the wanted hashes? -> {token: how}. Parts: from the first line that starts
    '## ' to the end (a hand-down body); every leading run of whole lines (a file that grew)."""
    out = {}
    data = _claim_read(path, CLAIM_PART_CAP)
    if data is None:
        return out
    m = re.search(rb"(?m)^## ", data)
    if m:
        d = hashlib.sha256(data[m.start():]).hexdigest()
        for w in want:
            if d.startswith(w):
                out[w] = "part of %s from the first '## ' (byte %d) to the end" % (path, m.start())
    h, n = hashlib.sha256(), 0
    for line in data.splitlines(keepends=True)[:-1]:
        h.update(line)
        n += 1
        d = h.hexdigest()
        for w in want:
            if w not in out and d.startswith(w):
                out[w] = "the first %d lines of %s (the file grew after)" % (n, path)
    return out


class ClaimRecord:
    """The seat's own session record up to one line: when did a hash show up in a tool's output or an inbound message?
    (An independent trace: what the tools printed, not what the seat wrote in its report.) Built lazily - the scan runs only
    when a verdict needs it (a shell-variable path in the line, or a would-be ALARM) - and never on a record above
    CLAIM_RECORD_MAX or one under a cloud-managed root (ok stays False: the verdict then follows record=None)."""

    def __init__(self, path, upto_line):
        self.path, self.upto, self._done = path, upto_line, False
        self._seen, self._vars, self.ok = {}, {}, False

    def _scan(self):
        if self._done:
            return
        self._done = True
        p = self.path
        try:
            if not p or cloud_managed(p) or _dataless(p) or os.path.getsize(p) > CLAIM_RECORD_MAX:
                return
            data = read_tail(p, CLAIM_RECORD_MAX + 1)      # as seat_model reads it: no link, no FIFO, bounded
        except OSError:
            return
        if data is None or len(data) > CLAIM_RECORD_MAX:
            return
        self.ok = True
        rx = re.compile(rb"(?<![0-9A-Za-z])([0-9a-f]{16})[0-9a-f]{0,48}(?![0-9A-Za-z])")
        with io.BytesIO(data) as fh:
            for n, raw in enumerate(fh, 1):
                if n == self.upto:
                    for vm in re.finditer(rb'(?<![A-Za-z0-9_])([A-Za-z_][A-Za-z0-9_]*)=\\?"?((?:~|/)[^\s";\\]+)', raw):
                        self._vars[vm.group(1).decode()] = os.path.expanduser(vm.group(2).decode("utf-8", "replace"))
                if n >= self.upto:
                    break
                if b'"type":"user"' not in raw and b'"type": "user"' not in raw:
                    continue        # tool results and inbound text live in user records; the seat's own words do not count
                hits = rx.findall(raw)
                if not hits:
                    continue
                m = re.search(rb'"timestamp":\s*"([^"]+)"', raw)
                if not m:
                    continue
                try:
                    ts = dt.datetime.fromisoformat(m.group(1).decode().replace("Z", "+00:00")).timestamp()
                except ValueError:
                    continue
                for h in hits:
                    self._seen[h.decode()] = ts

    @property
    def vars(self):
        self._scan()
        return self._vars

    def last_seen(self, token):
        self._scan()
        return self._seen.get(token[:16])


CLAIM_CMD_VAR = re.compile(r"""(?<![A-Za-z0-9_$])([A-Za-z_][A-Za-z0-9_]*)=["']?((?:~|/)[^\s"';&|)\\]+)""")


def claim_cmd_vars(cmd, assigned=None):
    """{NAME: absolute path} the sending command sets (E=/x, E="~/x", export E=/x; a value that expands from another one of them
    or from `assigned` - the preceding assignments cys_sends found - too): what a name like E/REPORT.md in the line meant.
    Only the command text is read (already in memory): no transcript scan, no stat."""
    out = {}
    for m in CLAIM_CMD_VAR.finditer(cmd or ""):
        out[m.group(1)] = os.path.expanduser(m.group(2).rstrip(".:,"))
    for k, v in (assigned or {}).items():
        e = expand(v, out)
        if e and e.startswith("/"):
            out.setdefault(k, e)
    return out


def claim_roots():
    """Where a relative name in a line is looked for: the pack and its round/, the home and the shared pack (the sender's
    own cwd is not known to the twin: a name found nowhere is an F2? row for the seat)."""
    home = os.path.expanduser("~")
    return [r for r in (pack_dir(), os.path.join(pack_dir(), "round"), home,
                        os.path.join(home, ".cys", "pack"), os.path.join(home, ".cys", "pack", "round")) if r]


def _claim_listing(d, refused):
    """The entries of a folder (at most CLAIM_MAX_DIR): never a folder under a cloud-managed root or an evicted one, never an
    entry that is a link into a root (entry_is_cloud: lstat of the entry only)."""
    if cloud_managed(d) or _dataless(d):
        refused.append(d)
        return []
    try:
        names = sorted(os.listdir(d))
    except OSError:
        return []
    out = []
    for n in names[:CLAIM_MAX_DIR]:
        if entry_is_cloud(d, n):
            refused.append(os.path.join(d, n))
        else:
            out.append(os.path.join(d, n))
    return out


def claim_named_paths(body, roots, variables=None):
    """[(pos, end, token, [existing local paths], cloud)] for everything in the line that looks like a path or a file name.
    A token under a cloud-managed root (or the rest of one with a space in its name) is cloud=True and is never resolved;
    a candidate that lies under a root is dropped before any stat."""
    spans = cloud_spans(body)
    al = {}
    for m in re.finditer(r"(?<![\w/])([A-Za-z][A-Za-z0-9_]{0,11})\s*=\s*((?:~|/)[^\s,;)'\"`<>]+)", body):
        al[m.group(1)] = os.path.expanduser(m.group(2).rstrip(".:"))
    al.update(variables or {})
    out, prev_end = [], None
    globs = [(m.start(), m.end(), m.group(0)) for m in re.finditer(CFG["patterns"]["path"], body)
             if any(ch in m.group(0) for ch in "*?[") and not any(a <= m.start() < b for a, b, _ in spans)]
    for g0, g1, gv in globs:       # a wildcard path: one token (claim_is_cloud: a pattern that can reach a root is cloud)
        rf = []
        gc = claim_is_cloud(gv)
        hits = [] if gc else resolve_claim_path(gv, rf)
        out.append((g0, g1, gv, hits, gc or (bool(rf) and not hits)))
    for m in CLAIM_TOK.finditer(body):
        t = m.group(0).rstrip(".:,")
        if "/" not in t and not re.search(r"\.[A-Za-z0-9]{1,8}$", t):
            continue
        if CLAIM_HEX.fullmatch(t):
            continue
        pos = m.start()
        if any(a <= pos < b for a, b, _ in globs):
            continue
        in_span = any(a <= pos < b for a, b, _ in spans)
        cloud = in_span or claim_is_cloud(t) or (prev_end is not None and pos == prev_end + 1 and body[prev_end] == " ")
        prev_end = pos + len(t) if cloud else None
        if cloud:
            out.append((pos, pos + len(t), t, [], True))
            continue
        if t.startswith("~"):
            cs = [os.path.expanduser(t)]
        elif t.startswith("/"):
            cs = [t]
        else:
            cs = []
            head = t.split("/", 1)
            if len(head) == 2 and head[0] in al:
                cs.append(os.path.join(al[head[0]], head[1]))
            if len(head) == 2 and body[max(0, pos - 2):pos].endswith(("$", "${")):
                cs += [os.path.join(r, head[1]) for r in roots]     # $VAR/rest with VAR unknown: try rest under the roots
            cs += [os.path.join(r, t) for r in roots]
        seen, ex, refused = set(), [], False
        for c in cs:
            c = os.path.normpath(c)
            if c in seen:
                continue
            seen.add(c)
            if cloud_managed(c):
                refused = True
            elif os.path.exists(c):
                ex.append(c)
        out.append((pos, pos + len(t), t, ex, refused and not ex))
    out.sort(key=lambda x: x[0])
    # a bare file name beside a folder the same line names
    dirs = [p for _, _, _, ex, _ in out for p in ex if os.path.isdir(p)]
    cdirs = [d for d in al.values() if cloud_managed(d)]       # a variable folder under a cloud root: never stat'd, only counted
    dirs += [d for d in al.values() if d not in cdirs and os.path.isdir(d)]
    dirs = list(dict.fromkeys(dirs))            # a folder the line names and a variable that points at it: ONE folder
    res = []
    for pos, end, t, ex, cloud in out:
        if not ex and not cloud and not t.startswith(("~", "/")):
            for d in dirs:
                c = os.path.join(d, t)
                if cloud_managed(c):
                    cloud = True
                elif os.path.exists(c) and c not in ex:
                    ex.append(c)
            if not ex and cdirs:
                cloud = True          # the bare name could be in a folder the read boundary does not open: UNKNOWN, never a finding
        res.append((pos, end, t, ex, cloud))
    return res



_RECALL_VAR = r"[A-Za-z_][A-Za-z0-9_]*"
_RECALL_ALIAS = re.compile(r"^\$(?:\{(" + _RECALL_VAR + r")\}|(" + _RECALL_VAR + r"))/(.+)$")
_RECALL_ALIAS_LABELS = ("Map:", "RED:", "GREEN:", "script hashes:")
_RECALL_EVIDENCE_LABELS = ()
_RECALL_BARE_LABELS = ("suite",)
_RECALL_RECEIPT_ROUTES = (
    "dept-2 head -> CEO", "dept-3 head -> CEO", "dept-7 head -> CEO",
    "dept-12 head -> CEO", "dept-14 head -> CEO", "worker-2 -> head",
)


def _recall_options(values):
    return "|".join(map(re.escape, values))


_RECALL_LABELS = _recall_options(_RECALL_ALIAS_LABELS + _RECALL_EVIDENCE_LABELS + _RECALL_BARE_LABELS)
_RECALL_COMPONENT = r"[A-Za-z0-9_.-]+"
_RECALL_RELATIVE = _RECALL_COMPONENT + r"(?:/" + _RECALL_COMPONENT + r")*"
_RECALL_DIGEST = r"[0-9a-f]{16}(?:[0-9a-f]{48})?"
_RECALL_SHA = r"(?:sha16|sha256|sha-256)"
_RECALL_FILE_ITEM = re.compile(
    r"(?:(?P<label>" + _RECALL_LABELS + r")[ \t]+)?(?P<name>(?:\$(?:\{"
    + _RECALL_VAR + r"\}|" + _RECALL_VAR + r")/)?" + _RECALL_RELATIVE
    + r")[ \t]+(?P<algorithm>" + _RECALL_SHA + r")(?:[ \t]*[:=][ \t]*|[ \t]+)"
    + r"(?P<digest>" + _RECALL_DIGEST + r")", re.IGNORECASE | re.ASCII
)
_RECALL_RECEIPT_ID = r"(?:A|r)[0-9]{1,8}"
_RECALL_ROUTE = r"(?:\[(?:" + _recall_options(_RECALL_RECEIPT_ROUTES) + r")\][ \t]+)?"
_RECALL_RECEIPT_TAIL = (
    r"(?:[ \t]+offset=[0-9]+(?:[ \t]+\(derived\))?"
    r"|,[ \t]+first (?:heading|\^##) at byte (?:offset )?[0-9]+"
    r"(?:[ \t]+\(derived(?:[,;][ \t]+body [0-9]+ B)?\))?)?"
)
_RECALL_RECEIPT = re.compile(
    _RECALL_ROUTE + r"(?:(?P<a>" + _RECALL_RECEIPT_ID + r")[ \t]+(?:receipt|received)"
    + r"|receipt[ \t]+(?P<b>" + _RECALL_RECEIPT_ID + r")(?:-[A-Za-z0-9]+)*)"
    + r":[ \t]+body[ _-]+(?P<algorithm>" + _RECALL_SHA + r")(?:[ \t]*[:=][ \t]*|[ \t]+)"
    + r"(?P<digest>" + _RECALL_DIGEST + r")" + _RECALL_RECEIPT_TAIL,
    re.IGNORECASE | re.ASCII
)
_RECALL_RECEIPT_AFTER = re.compile(
    _RECALL_ROUTE + r"receipt[ \t]+(?P<digest>" + _RECALL_DIGEST + r")[ \t]+"
    + r"\((?P<a>" + _RECALL_RECEIPT_ID + r")[ \t]+body[ \t]+(?P<algorithm>" + _RECALL_SHA
    + r")(?:,[ \t]+[0-9]+ B)?\)", re.IGNORECASE | re.ASCII
)


def _recall_is_local(path):
    return not (cloud_managed(path) or _dataless(path)) and os.path.realpath(path) == path


def _recall_own_file(path, pack):
    return path.startswith(pack + os.sep) and _recall_is_local(path) and os.path.isfile(path)


def _recall_candidates(name, roots):
    """Count refused names as competing candidates as well as readable files."""
    paths = {os.path.normpath(os.path.join(root, name)) for root in roots}
    return {path for path in paths if cloud_managed(path) or os.path.lexists(path)}


def _recall_groups(body):
    """Separate complete document items without splitting quotes or parentheticals."""
    if "```" in body or "``" in body:
        return []
    groups, items = [], []
    start, depth, quote, escaped = 0, 0, None, False
    for i, ch in enumerate(body):
        if escaped:
            escaped = False
            continue
        if ch == "\\":
            escaped = True
            continue
        if quote:
            if ch == quote:
                quote = None
            continue
        if ch in "\"`" or (ch == "'" and (i == 0 or not body[i - 1].isalnum())):
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth < 0:
                return []
        elif depth == 0 and (ch in ";\n" or (ch in ".!?" and
                                                   (i + 1 == len(body) or body[i + 1].isspace()))):
            items.append(body[start:i].strip())
            start = i + 1
            if ch != ";":
                if any(items):
                    groups.append(items)
                items = []
    if quote or depth or escaped:
        return []
    items.append(body[start:].strip())
    if any(items):
        groups.append(items)
    return groups


def _recall_digest(match):
    digest = match["digest"]
    width = 16 if match["algorithm"].lower() == "sha16" else 64
    return digest if len(digest) == width and digest == digest.lower() else None


def _recall_file_item(item):
    match = _RECALL_FILE_ITEM.fullmatch(item)
    if match is None or not _recall_digest(match):
        return None
    name = match["name"]
    alias = _RECALL_ALIAS.fullmatch(name)
    path = alias[3] if alias else name
    if any(component in (".", "..", "") for component in path.split("/")):
        return None
    return match


def _recall_receipt_index(folder):
    if not _recall_is_local(folder):
        return ()
    try:
        before = _claim_stamp(os.stat(folder))
        names = []
        with os.scandir(folder) as entries:
            for entry in entries:
                if len(names) >= CLAIM_MAX_DIR:
                    return ()
                names.append(entry.name)
        if _claim_stamp(os.stat(folder)) != before or not _recall_is_local(folder):
            return ()
        return names
    except OSError:
        return ()


def _recall_receipt_body(receipt, token, lane_round, index, budget):
    name = re.compile(r"CEO-HANDDOWN-[0-9]{8}-" + re.escape(receipt) + r"(?:-[A-Za-z0-9_.-]+)?\.md\Z")
    matches = [entry for entry in index if name.fullmatch(entry)]
    if len(matches) != 1:
        return None
    path = os.path.join(lane_round, matches[0])
    if not _recall_own_file(path, lane_round):
        return None
    data = _claim_read(path, min(CLAIM_PART_CAP, budget[0]))
    if data is None:
        return None
    budget[0] -= len(data)
    scoped = _claim_scoped_digest(data, "body")
    if scoped and scoped[0].startswith(token):
        return path, "%s has this SHA-256 for the hand-down body %s" % (path, scoped[1])
    return None


def _recall_anchor(items, current, pack, roots):
    if any(item is None for item in items):
        return None
    qualified = [item for item in items if item is not current and "/" in item["name"]]
    if len(qualified) != 1 or qualified[0]["label"] or qualified[0]["name"].startswith("$"):
        return None
    paths = _recall_candidates(qualified[0]["name"], roots)
    if len(paths) == 1:
        path = next(iter(paths))
        if _recall_own_file(path, pack):
            return path
    return None


def _recall_target(item, items, pack, roots, evidence):
    name = item["name"]
    label = (item["label"] or "").lower()
    if name.startswith("$"):
        return None
    ordinary = _recall_candidates(name, roots)
    expected = os.path.join(evidence, name)
    added = _recall_candidates(name, [evidence])
    if ordinary - {expected}:
        return None
    anchor = _recall_anchor(items, item, pack, [*roots, evidence]) if "/" not in name else None
    neighbor = os.path.join(os.path.dirname(anchor), name) if anchor else None
    if not label or label in _RECALL_EVIDENCE_LABELS:
        if (ordinary | added) == {expected} and (
                not neighbor or neighbor == expected or not _recall_candidates(name, [os.path.dirname(anchor)])):
            return "R-C", expected, name
    return None


_VERSION_PATH = r"(?P<tree>[0-9a-f]{40}):(?P<path>" + _RECALL_RELATIVE + r")"
_VERSION_HASH = r"(?P<algorithm>sha16|sha-?256)[ \t]+(?P<digest>[0-9a-f]{16}(?:[0-9a-f]{48})?)"
_VERSION_FORMS = tuple(re.compile(pattern, re.ASCII) for pattern in (
    _VERSION_PATH + r"[ \t]+" + _VERSION_HASH,
    _VERSION_HASH + r"[ \t]+\(" + _VERSION_PATH + r"\)",
    _VERSION_HASH + r"[ \t]+with path[ \t]+" + _VERSION_PATH,
    r"(?:R-[0-9]+[ \t]+)?target[ \t]+" + _VERSION_PATH + r",[ \t]+live[ \t]+" + _VERSION_HASH,
))
# Only messages in a complete file-claim form may consult a historical mention.
# A past token can explain a hold; it never supplies a path, version, or verdict.
_PLAIN_FILE_CLAIMS = tuple(re.compile(form.pattern.replace(_VERSION_PATH, r"(?P<path>" + _RECALL_RELATIVE + r")"), re.ASCII)
                           for form in _VERSION_FORMS)


def _add_claim_recall(out, body, send_ns, record, roots, variables, budget):
    pack = os.path.normpath(pack_dir())
    bindings = {}
    if not os.path.isabs(pack) or not _recall_is_local(pack):
        return bindings
    lane_round = os.path.join(pack, "round")
    evidence = os.path.join(lane_round, "_evidence")
    groups = _recall_groups(body)
    eligible = {tok for tok, (verdict, _, _) in out.items()
                if tok not in bindings and verdict == "NO_VERDICT" and body.count(tok) == 1}
    index = None
    for group in groups:
        files = [_recall_file_item(item) for item in group]
        for text, item in zip(group, files):
            receipt = _RECALL_RECEIPT.fullmatch(text) or _RECALL_RECEIPT_AFTER.fullmatch(text)
            if receipt:
                token = _recall_digest(receipt)
                if token not in eligible:
                    continue
                if index is None:
                    index = _recall_receipt_index(lane_round)
                receipt_id = receipt["a"] or receipt.groupdict().get("b")
                hit = _recall_receipt_body(receipt_id, token, lane_round, index, budget)
                if hit:
                    out[token] = "VERIFIED", hit[1], "match"
                    bindings[token] = ("R-A", hit[0], receipt_id)
                continue
            if item is None:
                continue
            token = item["digest"]
            if token not in eligible or out[token][2] not in ("unresolved", "missing", "unbound"):
                continue
            binding = _recall_target(item, files, pack, roots, evidence)
            if binding is None or not _recall_own_file(binding[1], pack):
                continue
            _, path, _ = binding
            probe = sha256_file(path, budget)
            if probe is None:
                continue
            name = item["name"]
            if probe[0].startswith(token):
                out[token] = "VERIFIED", "%s has this SHA-256 for %s" % (path, name), "match"
            elif probe[3] < send_ns:
                out[token] = ("ALARM", "the line names %s with digest %s, but %s has sha16 %s and last changed %s before this send"
                              % (name, token, path, probe[0][:16], iso(probe[1])), "alarm")
            else:
                continue
            bindings[token] = binding
    for group in groups:
        for text in group:
            item = next((m for form in _PLAIN_FILE_CLAIMS if (m := form.fullmatch(text))), None)
            if item is None:
                continue
            token = _recall_digest(item)
            if (token not in out or token in bindings or body.count(token) != 1 or
                    out[token][0] not in ("NO_VERDICT", "FOUND_ELSEWHERE")):
                continue
            # Each hold prints its own reason. A legacy hold (cloud, unresolved, changed, ...) keeps its text.
            previous, explanation, kind = out[token]
            if (previous == "NO_VERDICT" and kind == "unbound" and record is not None and
                    record.last_seen(token) is not None and record.ok):
                # No file binds the hash: the seat's record was the only would-be witness.
                out[token] = ("NO_VERDICT", "no recorder-owned attestation", "undecided")
                bindings[token] = ("receipt-held", "", "")
            elif previous == "FOUND_ELSEWHERE":
                # The route's own hold: the path names one own-lane file, and no immutable pre-send version of it exists.
                paths = _recall_candidates(item["path"], roots)
                if len(paths) == 1 and _recall_own_file(next(iter(paths)), pack):
                    reason = "no sealed pre-send version for this path"
                    out[token] = (previous, f"{reason}: {item['path']}. {explanation}", kind)
                    bindings[token] = ("unversioned-held", item["path"], "")
    return bindings


def claim_verdicts(body, t, record=None, roots=None, variables=None):
    """{token: (verdict, why, kind)} for every hash the line quotes; t = when the line was sent (epoch). kind names the
    reason of a NO_VERDICT: cloud, changed, unbound, unreadable, missing, unresolved (a relative name the twin cannot see), unrooted (a relative name found outside the own pack),
    ambiguous, undecided. Read-only; nothing here is written or sent."""
    from decimal import Decimal

    send_ns = Decimal(str(t)) * 1_000_000_000
    toks, seen_tok = [], set()
    for m in CLAIM_HEX.finditer(body):
        if m.group(1) not in seen_tok:
            seen_tok.add(m.group(1))
            toks.append((m.start(), m.group(1)))
    if not toks:
        return {}
    roots = list(roots) if roots is not None else claim_roots()
    named = claim_named_paths(body, roots, variables)
    refused, budget = [], [CLAIM_BUDGET]
    # every file the line could mean: the named files, the files of the named folders, the files beside a named file
    cands, seen_c, listed = [], set(), {}

    def add(p, why):
        if p not in seen_c and os.path.isfile(p):
            seen_c.add(p)
            cands.append((p, why))

    def listing(d):
        if d not in listed:
            listed[d] = _claim_listing(d, refused)
        return listed[d]
    for _, _, tk, ex, _ in named:
        for p in ex:
            if os.path.isfile(p):
                add(p, "named in the line (%s)" % tk)
    for _, _, tk, ex, _ in named:
        for p in ex:
            if os.path.isdir(p):
                for q in listing(p):
                    add(q, "in the folder the line names (%s)" % tk)
            elif os.path.isfile(p):
                for q in listing(os.path.dirname(p)):
                    add(q, "beside the named file %s" % tk)
    want = [tok for _, tok in toks]
    named_hit, part_hit, else_hit = {}, {}, {}        # token -> [(file, how)]; full-file vs part kept distinct (P7-FIX1 M1)
    for p, why in cands:
        h = sha256_file(p, budget)
        if not h:
            continue
        for w in want:
            if h[0].startswith(w):
                (named_hit if why.startswith("named") else else_hit).setdefault(w, []).append((p, "%s has this SHA-256 (%s)" % (p, why)))
    for p, why in cands:
        if why.startswith("named"):
            rest = [w for w in want if w not in named_hit]
            if not rest:
                break
            for w, how in claim_part_hashes(p, rest).items():
                part_hit.setdefault(w, []).append((p, how))
    clauses = [(m.start(), m.end()) for m in re.finditer(r"(?s).+?(?:[.;](?=\s)|\n|$)", body)]
    # binding entries: a named existing file (all its resolutions), or a cloud-managed path (never looked at)
    ents = [(p0, p1, tk, [p for p in ex if os.path.isfile(p)], cloud) for p0, p1, tk, ex, cloud in named]
    ents = [e for e in ents if e[3] or e[4]]
    has_dir = any(os.path.isdir(p) for _, _, _, ex, _ in named for p in ex)

    def clause_of(pos):
        return next(((a, b) for a, b in clauses if a <= pos < b), (0, len(body)))

    def bind(pos, tok, reading):
        c0, c1 = clause_of(pos)
        inside = [x for x in ents if c0 <= x[0] < c1]
        before = [x for x in inside if x[1] <= pos and pos - x[1] <= 120]
        # W-28f7 (defect bd0ef4a97d7b, F0019): a hash pairs only with the path DIRECTLY before it - never across a ')' or
        # across another path the line names (resolved or not): "a.zsh 17ec..) rc 0 -> s12/x.txt sha16 e7bf.." gave e7bf to a.zsh
        before = [x for x in before if ")" not in body[x[1]:pos] and not any(x[1] <= y[0] < pos for y in named)]
        # INT3 R12 (F0181, dept-5): nor across another hash the line quotes - "BRIEF.md 289a.., the owner original (cc7a..)" gave
        # cc7a to BRIEF.md; and a path AFTER the hash obeys the same three rules, or that hash would go to the next file instead
        before = [x for x in before if not any(x[1] <= p < pos for p, _ in toks)]
        after = [x for x in inside if pos < x[0] <= pos + len(tok) + 30]
        after = [x for x in after if ")" not in body[pos:x[0]] and not any(pos < y[0] < x[0] for y in named) and not any(pos < p < x[0] for p, _ in toks)]
        if reading == "A":              # path, then its hash (the nearest path before; else one right after)
            return (before[-1] if before else (after[0] if after else None)), before
        return (after[0] if after else (before[-1] if before else None)), before     # B: hash, then its path

    def carries(tok, ent):
        return ent is not None and any(p == q for p, _ in named_hit.get(tok, []) for q in ent[3])

    def carries_part(tok, ent):
        return ent is not None and any(p == q for p, _ in part_hit.get(tok, []) for q in ent[3])

    # (b) a clause with two or more named files and two or more hashes: VERIFIED only under ONE consistent reading of the order
    reading = {}
    for c0, c1 in clauses:
        hs = [(pos, tok) for pos, tok in toks if c0 <= pos < c1]
        files = {q for x in ents if c0 <= x[0] < c1 for q in x[3]}
        if len(hs) >= 2 and len(files) >= 2:
            # only a hash that some named file carries decides which order the clause is written in: a stale hash that no
            # named file carries (benchmark C0102) must not make the pairing of the others ambiguous
            ok = {r: all(carries(tok, bind(pos, tok, r)[0]) for pos, tok in hs if named_hit.get(tok)) for r in ("A", "B")}
            for pos, tok in hs:
                if named_hit.get(tok):
                    reading[tok] = "A" if ok["A"] else ("B" if ok["B"] else "?")
                elif ok["A"] != ok["B"]:
                    reading[tok] = "A" if ok["A"] else "B"
                elif ok["A"] and bind(pos, tok, "A")[0] is bind(pos, tok, "B")[0]:
                    reading[tok] = "A"          # both orders bind it to the same file
                else:
                    reading[tok] = "?"
    out = {}
    for pos, tok in toks:
        rd = reading.get(tok, "A")
        bound, before = bind(pos, tok, "A" if rd == "?" else rd)
        fs = bound[3] if bound else []
        f = fs[0] if fs else None
        c0, c1 = clause_of(pos)
        tight = bool(before) and bound is before[-1] and pos - bound[1] <= 24 and bool(CLAIM_TIGHT.match(body[bound[1]:pos]))
        fh = sha256_file(f, budget) if f else None
        as_it_was = fh is not None and fh[3] < send_ns
        nh = named_hit.get(tok, [])
        ph = part_hit.get(tok, [])
        pre = body[max(0, pos - 48):pos]
        stripped = pre.rstrip("`'\"([ :=")
        hw = CLAIM_HASH_WORD.search(stripped)
        qual = stripped[:hw.start()] if hw else stripped
        # Keep comma-separated items independent. A present scope must never fall through to a whole-file verdict.
        item_start = max(c0, body.rfind(",", c0, pos) + 1)
        token_end = pos + len(tok)
        comma = body.find(",", token_end, c1)
        item_end = c1 if comma == -1 else comma
        scoped_ent = before[-1] if before and before[-1][0] >= item_start else None
        scope_start = scoped_ent[1] if scoped_ent else max(item_start, pos - 120)
        scoped_text = body[scope_start:pos].rstrip("`'\"([ :=")
        hash_word = CLAIM_HASH_WORD.search(scoped_text)
        scope = _claim_scope(scoped_text[:hash_word.start()] if hash_word else scoped_text)
        if scope is not None:
            item_paths = [path for path in named if item_start <= path[0] < item_end]
            if scoped_ent is None or len(item_paths) != 1 or scope == "unsupported":
                out[tok] = ("NO_VERDICT", "the scope is unsupported or lacks an unambiguous preceding path", "scope")
                continue
            if scoped_ent[4]:
                out[tok] = ("NO_VERDICT", "not checked: cloud-managed path", "cloud")
                continue
            if len(scoped_ent[3]) == 1:
                scoped_file = scoped_ent[3][0]
                data = _claim_read(scoped_file, min(CLAIM_PART_CAP, budget[0]))
                if data is not None:
                    budget[0] -= len(data)
                    scoped = _claim_scoped_digest(data, scope)
                    if scoped is not None and scoped[0].startswith(tok):
                        out[tok] = ("VERIFIED", "%s has this SHA-256 for %s" % (scoped_file, scoped[1]), "match")
            if tok not in out:
                out[tok] = ("NO_VERDICT", "the stated scope of %s could not be verified" % scoped_ent[2], "scope")
            continue
        if bound is not None and bound[4]:
            out[tok] = ("NO_VERDICT", "not checked: cloud-managed path", "cloud")
            continue
        other = bool(CLAIM_NOT_CURRENT.search(qual + " sha") or CLAIM_PART_WORD.search(qual + " sha"))
        own = carries(tok, bound)
        if own and rd != "?":
            out[tok] = ("VERIFIED", next(how for p, how in nh if p in fs), "match")
            continue
        own_part = carries_part(tok, bound)
        if own_part and rd != "?":
            how_part = next(how for p, how in ph if p in fs)
            out[tok] = ("NO_VERDICT", "only a part of %s matches (%s); whole-file claim is not verified" % (f, how_part), "undecided")
            continue
        single = len(fs) == 1                                   # (c) a name that resolves to two copies is never alarmed
        firm = single and tight and as_it_was and not other     # written right after the file, and the file is as it was at the send
        lab = "sha16" if len(tok) == 16 else "sha256"
        if nh:
            if firm and not own:
                out[tok] = ("ALARM", "the line names %s with %s %s; the file is %s (sha16 %s, last changed %s, before the send %s); "
                            "the hash is that of %s, another file the line names" % (bound[2], lab, tok, f, fh[0][:16], iso(fh[1]), iso(t), nh[0][0]), "alarm")
            elif rd == "?":
                out[tok] = ("NO_VERDICT", "the clause names several files and several hashes and no single reading of the order makes every "
                            "hash true: %s" % nh[0][1], "ambiguous")
            elif bound is None and hw and [x for x in named if not x[3] and not x[4] and c0 <= x[0] < c1 and x[1] <= pos and pos - x[1] <= 120]:
                # the hash is written right after a path the twin cannot resolve: a file named elsewhere that happens to carry it
                # does not confirm it (the unresolved name is what the line sets it against)
                out[tok] = ("NO_VERDICT", "the hash is set against a path the twin cannot resolve; a file named elsewhere in the line carries it: %s"
                            % nh[0][1], "ambiguous")
            elif bound is not None and not own:
                # the line sets this hash beside one file, and ANOTHER file it names carries it: a swap (hash written with the
                # wrong file) or a loose mention - the pairing is not unambiguous, so it is never confirmed and never alarmed
                out[tok] = ("NO_VERDICT", "the line sets this hash beside %s, which does not carry it; another file the line names does: %s"
                            % (bound[2], nh[0][1]), "ambiguous")
            else:
                out[tok] = ("VERIFIED", nh[0][1], "match")
            continue
        if tok in else_hit:
            if firm:
                out[tok] = ("ALARM", "the line names %s with %s %s; the file is %s (sha16 %s, last changed %s, before the send %s); "
                            "the hash is that of %s, which the line does not name" % (bound[2], lab, tok, f, fh[0][:16], iso(fh[1]), iso(t), else_hit[tok][0][0]), "alarm")
            else:
                out[tok] = ("FOUND_ELSEWHERE", "not on a file the line names: %s" % else_hit[tok][0][1], "other")
            continue
        if other:
            out[tok] = ("NO_VERDICT", "quoted as an earlier / expected value, or as the hash of a text, not of a file as it is", "undecided")
            continue
        if bound is None and any(e[4] and e[1] <= pos for e in named):
            out[tok] = ("NO_VERDICT", "not checked: the line names a cloud-managed path", "cloud")
            continue
        if bound is None and refused:   # W-28f7: unbound, and a path the read boundary refused could be the one meant (suite 19b T1)
            out[tok] = ("NO_VERDICT", "a path the read boundary refused could be the one meant", "cloud")
            continue
        if bound is None:
            near = [(p0, p1, tk, ex, cl) for p0, p1, tk, ex, cl in named if not ex and not cl and c0 <= p0 < c1 and p1 <= pos and pos - p1 <= 120]
            if near and CLAIM_HASH_WORD.search(stripped):
                tk = near[-1][2]
                rel = not tk.startswith(("~/", "/", "round/", "_evidence/")) and not has_dir
                out[tok] = ("NO_VERDICT", "the line names %s with %s %s; the twin cannot resolve that relative path (the sender's own tree?) - "
                            "for the seat to check" % (tk, lab, tok) if rel else
                            "the line names %s with %s %s; the path does not exist when checked" % (tk, lab, tok), "unresolved" if rel else "missing")
            else:
                out[tok] = ("NO_VERDICT", "no file the line binds this hash to was found" if hw else "not written as a hash of a file", "unbound")
            continue
        if len(fs) >= 2:
            out[tok] = ("NO_VERDICT", "%s resolves to %d files and none carries this hash" % (bound[2], len(fs)), "ambiguous")
            continue
        if fh is None:
            out[tok] = ("NO_VERDICT", "%s could not be read" % f, "unreadable")
            continue
        if not as_it_was:
            out[tok] = ("NO_VERDICT", "%s has a timestamp at or after the send; its state at send time is unproven" % f, "changed")
            continue
        seen = record.last_seen(tok) if record is not None else None
        if seen is not None and record.ok and seen >= fh[1] - 2 and not tight:
            out[tok] = ("NO_VERDICT", "loosely bound, and the seat's record shows this hash measured after %s last changed: likely the hash of something else" % f, "undecided")
            continue
        if refused:           # a refused path could be the one meant: UNKNOWN, never a false report (codex-2 r2 R2-M1)
            out[tok] = ("NO_VERDICT", "a path the read boundary refused could be the one meant", "cloud")
            continue
        note = ""
        if seen is not None and record.ok:
            note = (" (the record shows this hash measured BEFORE the file last changed: a stale value)" if seen < fh[1] - 2
                    else " (the record shows this hash, but the line writes it right after this file)")
        out[tok] = ("ALARM", "the line names %s with %s %s; the file is %s (sha16 %s, last changed %s, before the send %s)%s"
                    % (bound[2], lab, tok, f, fh[0][:16], iso(fh[1]), iso(t), note), "alarm")
    # P7-FIX3: a relative name proves its root only inside the lane's own pack. A file it reaches elsewhere (the shared
    # pack, home, a working folder) may be another department's file of the same name: its hash is held, never judged.
    own = os.path.join(pack_dir(), "")
    aliases = set(variables or {}) | {m.group(1) for m in re.finditer(r"(?<![\w/])([A-Za-z][A-Za-z0-9_]{0,11})\s*=\s*(?:~|/)", body)}

    def rooted(tk):              # a full path, or a name under a variable set to a full path (E=<dir>, E/a.md)
        return tk.startswith(("/", "~/")) or ("/" in tk and tk.split("/", 1)[0].lstrip("$").strip("{}") in aliases)
    unproven = {}
    for _, _, tk, ex, _ in named:
        if rooted(tk):
            continue
        for p in ex:
            for q in [p] + listing(p if os.path.isdir(p) else os.path.dirname(p)):
                if not q.startswith(own):
                    unproven.setdefault(q, tk)
    for _, _, tk, ex, _ in named:                     # a file the line also names by its full path, or one inside a folder it so names, is rooted
        if rooted(tk):
            for p in ex:
                unproven.pop(p, None)
                if os.path.isdir(p):
                    for q in [q for q in unproven if q.startswith(os.path.join(p, ""))]:
                        unproven.pop(q)
    for tok, (verdict, why, _) in list(out.items()):
        if verdict in ("VERIFIED", "ALARM"):
            hit = next((tk for p, tk in unproven.items() if why.startswith(p + " ") or ("; the file is %s (" % p) in why), None)
            if hit is not None:
                out[tok] = ("NO_VERDICT", "root not proven: %s" % hit, "unrooted")
    # P7 rule A: a bare file name written right before its hash, found under no root, means the ONE file of that name in the
    # folder of another path the same line names with a proven root (a full path, a variable path, or a name inside the own
    # pack). A hash left unbound is judged against it; a hash found only "elsewhere" in exactly that file is confirmed.
    folders = {p if os.path.isdir(p) else os.path.dirname(p)
               for _, _, tk, ex, _ in named for p in ex if rooted(tk) or p.startswith(own)}
    for tok, (verdict, why, kind) in list(out.items()):
        if kind not in ("unbound", "other") or body.count(tok) != 1:
            continue
        i = body.index(tok)
        m = CLAIM_NAME_BEFORE.search(body[max(0, i - 60):i])
        hits = {os.path.join(d, m.group("n")) for d in folders} if m else set()
        hits = {f for f in hits if os.path.isfile(f) and not cloud_managed(f)}
        if len(hits) != 1:
            continue
        f = hits.pop()
        if kind == "other" and not why.startswith("not on a file the line names: %s has this SHA-256" % f):
            continue
        fh = sha256_file(f, budget)
        if fh is None:
            continue
        where = "rule A: %s, written right before the hash, is the one file of that name in a folder the line names" % m.group("n")
        if fh[0].startswith(tok):
            out[tok] = ("VERIFIED", "%s has this SHA-256 (%s)" % (f, where), "match")
        elif kind == "unbound" and fh[3] < send_ns:
            out[tok] = ("ALARM", "the line names %s with %s %s; the file is %s (sha16 %s, last changed %s, before the send %s) (%s)"
                        % (m.group("n"), "sha16" if len(tok) == 16 else "sha256", tok, f, fh[0][:16], iso(fh[1]), iso(t), where), "alarm")
    _add_claim_recall(out, body, send_ns, record, roots, variables, budget)
    return out


def check_claims(body, send_t, live, stats, record=None, roots=None, variables=None):
    """F1 / F2? on one line: [(check, detail)]. One verdict per quoted hash (claim_verdicts); only an ALARM is a finding (F1);
    a row for the seat (F2?) when a relative name cannot be resolved by the twin (live only); everything else is a counter."""
    out = []
    for tok, (verdict, why, kind) in claim_verdicts(body, send_t, record, roots, variables).items():
        stats["f_checked"] += 1
        if verdict == "ALARM":
            out.append(("F1", why))
        elif verdict == "VERIFIED":
            stats["f_match"] += 1
        elif verdict == "FOUND_ELSEWHERE":
            stats["f_other"] += 1
        else:
            key = {"cloud": "f_cloud", "changed": "f_changed", "unbound": "f_nofile"}.get(kind, "f_undecided")
            stats[key] = stats.get(key, 0) + 1
            if kind == "unresolved" and live:
                out.append(("F2?", why))
    return out


def erased_rows(cmd):
    bare, codes = shell_split(cmd)
    out = []
    for name, pat in CFG["patterns"]["erased"].items():
        for m in re.finditer(pat, bare):
            out.append((name, norm(bare[max(0, m.start() - 30):m.end() + 30])))
    for name, pat in CFG["patterns"]["erased_in_code"].items():
        for code in codes:
            for m in re.finditer(pat, code):
                out.append((name, norm(code[max(0, m.start() - 30):m.end() + 30])))
    return out


def live_rows(status, role):
    return [s for s in status if isinstance(s, dict) and s.get("role") == role and s.get("exited") is not True
            and s.get("agent_alive") is not False]


def own_file(s):
    """S8: the seat's current transcript as the daemon binds it - usage.session_file whose stem is the session the seat's
    own SessionStart hook registered (registered_session_id), from an exact source only: "statusline" or "transcript"; a
    guess (any ':' label) or no source is UNKNOWN (codex M2). (path, None) or (None, why)."""
    u = s.get("usage") if isinstance(s.get("usage"), dict) else {}
    sf, sid, ref = u.get("session_file"), s.get("registered_session_id"), s.get("surface_ref")
    if not isinstance(sf, str) or not sf or "\0" in sf:
        return None, "%s: no usable usage.session_file in its status" % ref
    if u.get("source") not in ("statusline", "transcript"):
        return None, "%s: its usage file is not a bound one (source %s)" % (ref, u.get("source"))
    if not isinstance(sid, str) or not sid or os.path.basename(sf) != sid + ".jsonl":
        return None, "%s: usage.session_file %s is not its registered session %s" % (ref, sf, sid)
    return sf, None


def graded_session(rec, role, t, status, live):
    """S8 (A4578 addendum-2 S8, head rulings 4 point 8 and 5): the ONE session a role is graded from - never a merge of its
    sessions. (records, None) = grade from these; (None, why) = UNKNOWN, never STOPPED; (None, None) = closed, no grade.
    Live round: the role's one live surface in the status and its own file (own_file); no live surface = closed
    (close-surface removes the surface); an unreadable or empty status, or no key for the seat = UNKNOWN, also with one
    session; the HEAD is never closed (head H1); a status row of no known seat (read_status) leaves no role closed.
    Replay (no status by design): the role's sessions with analytics events in the read window at t - counted from
    analytics.db by (role, session), so a live session in an unglobbed folder counts too; exactly one is graded from its own
    file, none or several are UNKNOWN - never the merged records (codex M5, gemini M1). A session that also has events
    under ANOTHER role in that window is UNKNOWN too (codex r2 F5, head final ruling): no ownership intervals; the price, a
    real stall of the later role shown as UNKNOWN in a replay, is accepted - a replay sends nothing to a seat."""
    if live:
        if not status:
            return None, "no seat facts: status %s" % ("unreadable" if status is None else "empty")
        mine = live_rows(status, role)
        if not mine:
            if role == CFG["head_role"]:
                return None, "the head has no live surface in the status"
            return None, ("a status row belongs to no known seat" if any(s.get("unusable") for s in status) else None)
        if len(mine) > 1:
            return None, "%d live surfaces share the role (%s)" % (len(mine), ", ".join(str(s.get("surface_ref")) for s in mine))
        sf, why = own_file(mine[0])
        if sf is None:
            return None, why
        sid = mine[0]["registered_session_id"]
    else:
        t0 = t - CFG["lookback_secs"]
        sids = sorted(x for (r, x), ev in rec.sev.items() if r == role and any(t0 < e <= t for e in ev))
        if len(sids) != 1:
            return None, "%d sessions of the role in the read window (%s) and no seat facts to tell the live one" % (
                len(sids), ", ".join(x[:8] for x in sids))
        sid, sf = sids[0], rec.idx.get(sids[0])
        shared = sorted({r for (r, x), ev in rec.sev.items() if x == sid and r != role and any(t0 < e <= t for e in ev)})
        if shared:
            return None, "its one session %s is shared with %s in the read window" % (sid[:8], ", ".join(shared))
        if sf is None:
            return None, "the transcript of its one session %s was not found" % sid
    if cloud_managed(sf):             # gemini m1: as at the other reads, never opened under a cloud-managed root
        return None, "its transcript %s is under a cloud-managed root" % sf
    g = rec.view(role, sid, sf)
    return (g, None) if g is not None else (None, "its transcript %s was not read" % sf)


def decide(rec, t, t_prev, live, live_queue, status, st):
    """One round's observations at time t: conditions (episodes), one-shot findings, counts, rows, stats."""
    cfg, th = CFG, CFG["thresholds_secs"]
    head, seat_role = cfg["head_role"], cfg["seat_role"]
    pats = cfg["patterns"]
    stats = {k: 0 for k in ("f_checked", "f_match", "f_other", "f_changed", "f_nofile", "f_undecided", "f_cloud", "unpaired", "seats")}
    cond, shots, counts, rows, found = {}, [], [], [], []
    # subjects: every role with records, and every role the live queue or the status names even with no event in the read
    # window (codex r1 M5 / gemini 1)
    named = {x.get("role") for x in (live_queue or []) if isinstance(x, dict)} | {x.get("role") for x in (status or []) if isinstance(x, dict)}
    roles = sorted({r for r in set(rec.roles()) | named if isinstance(r, str) and r and not role_in(r, [seat_role + "*"])})
    act_roles = [r for r in roles if not role_in(r, cfg["not_activity_roles"])]
    stats["seats"] = len(roles)
    src = {r: graded_session(rec, r, t, status, live) for r in roles}       # S8: the one session each role is graded from
    # a live seat the twin could not grade this round (a transcript seat: records, or a claude row in the status)
    stats["unknown"] = {r: w for r, (g, w) in src.items() if live and g is None and w and (
        rec.recs.get(r) or any(x.get("agent") == "claude" for x in live_rows(status or [], r)))}
    last_lane = max([x for x in (rec.last_act(r, t) for r in act_roles) if x] or [0])
    lane_quiet = t - last_lane >= th["lane"]
    pend = {r: pending_items(rec, r, t, live_queue) for r in set(roles) | {head}}
    any_wait = [(r, p) for r, ps in pend.items() for p in ps if t - p[0] >= th["deaf"]]
    # S5 lane stop - first, so it can absorb the seats' S1 / S2 inside it
    if lane_quiet and any_wait:
        oldest = min(p[0] for _, p in any_wait)
        cond["lane"] = {"seat": "lane", "check": "S5", "grade": "STOPPED", "start": last_lane or oldest, "m": t - oldest, "T": th["deaf"],
                        "detail": [("no activity of any non-CSO seat since %s" % iso(last_lane)) if last_lane else
                                   "no activity of any non-CSO seat on record"] +
                                  ["item for %s waiting since %s (%s)" % (r, iso(p[0]), p[2]) for r, p in any_wait[:10]]}
    for r in roles:
        la = rec.last_act(r, t)
        key = "lane" if r == head else r
        # S1 deaf
        waiting = [p for p in pend.get(r, []) if t - p[0] >= th["deaf"]]
        if waiting and (la is None or t - la >= th["deaf"]):      # no activity on record at all is deaf too (codex r1 M5)
            if src[r] == (None, None):        # S8: a closed seat is not graded STOPPED; what waits for it is a row
                rows.append({"seat": r, "check": "S1?", "dkey": "closed:%s:%.0f" % (r, min(p[0] for p in waiting)),
                             "detail": "closed seat (no live surface in the status); %d item(s) waiting since %s"
                                       % (len(waiting), iso(min(p[0] for p in waiting)))})
            elif key not in cond and not (key != "lane" and "lane" in cond):
                cond[key] = {"seat": r, "check": "S1", "grade": "STOPPED", "start": la if la is not None else min(p[0] for p in waiting),
                             "m": t - min(p[0] for p in waiting),
                             "T": th["deaf"], "detail": [("last activity %s" % iso(la)) if la is not None else "no activity on record"] +
                             ["item waiting since %s (%s): %s" % (iso(p[0]), p[2], norm(p[1])[:160]) for p in waiting[:10]]}
        # S2 mid-turn stall: the turn is open and no record of any kind moves for the stall threshold. S8: read from the ONE
        # session the role is graded from; a closed seat is not graded; an unknown session is a row, never STOPPED
        g, why = src[r]
        v = g or rec
        last = v.last_rec(r, t)
        lx = v.last_any(r, t)
        # a foreground tool that declared a timeout may run until then: the stall clock starts at that deadline, so a
        # requested long operation is not STOPPED before it (codex r1 M6); past it, the records decide as before
        due = max(lx, last[0] + last[2].get("timeout_s", 0)) if last and lx is not None and last[1] == "TOOL" else lx
        if (g or why) and last and lx is not None and t - due >= th["stall"] and (last[1] == "RESULT" or (last[1] == "TOOL" and not last[2]["bg"])):
            if g is None:
                rows.append({"seat": r, "check": "S2?", "dkey": "s2-unknown:%s:%.0f" % (r, lx),
                             "detail": "UNKNOWN, not graded: %s. A merge of the role's sessions would read a turn open, "
                                       "no record since %s" % (why, iso(lx))})
            elif key not in cond and not (key != "lane" and "lane" in cond):
                cond[key] = {"seat": r, "check": "S2", "grade": "STOPPED", "start": lx, "m": t - lx, "T": th["stall"],
                             "detail": ["turn open: last record %s at %s (%s:%d), no record since" % (last[1], iso(last[0]), last[3], last[4])]}
        # episodes that opened and closed between two ticks (found closed -> DAILY): (a) a deaf gap that ended in
        # (t_prev, t] while a line had waited the threshold through it (H3: the lines expired, never delivered)
        a = rec.act.get(r, [])
        i = bisect.bisect_right(a, t_prev)
        if key not in st.open and i < len(a) and a[i] <= t and i > 0 and a[i] - a[i - 1] >= th["deaf"]:
            a1, lb = a[i], a[i - 1]
            held = [p for p in pending_items(rec, r, a1, live_queue) if p[0] <= a1 - th["deaf"]]
            if held:
                found.append({"key": key, "seat": r, "check": "S1", "grade": "STOPPED", "start": lb, "end": a1,
                              "detail": ["silent %s -> %s (%d min, tool events)" % (iso(lb), iso(a1), (a1 - lb) // 60)] +
                                        ["item waiting since %s (%s): %s" % (iso(p[0]), p[2], norm(p[1])[:160]) for p in held[:10]]})
        # (b) a line delivered in (t_prev, t] after waiting the threshold while the receiver was silent
        if live_queue is None and key not in st.open:
            for s in rec.sends:
                if s["lane"] and s["to"] == r and s["end"] is not None and t_prev < s["end"] <= t and s["end"] - s["t"] >= th["deaf"]:
                    lb = rec.last_act(r, s["t"])
                    if lb is not None and not rec.any_act(r, s["t"], s["end"]) and s["end"] - lb >= th["deaf"]:
                        found.append({"key": key, "seat": r, "check": "S1", "grade": "STOPPED", "start": lb, "end": s["end"],
                                      "detail": ["last activity %s" % iso(lb), "item sent %s (%s:%d), delivered %s after %d min"
                                                 % (iso(s["t"]), s["path"], s["line"], iso(s["end"]), (s["end"] - s["t"]) // 60)]})
                        break
    # S4 dead seat (live: status only)
    if status is not None:
        for s in status:
            r = s.get("role")
            if r and (s.get("agent_alive") is False or s.get("exited") is True):
                key = "lane" if r == head else ("overseer" if role_in(r, [seat_role + "*"]) else r)
                if key not in cond:
                    o = st.open.get(key)
                    start = parse_ts(o["start"]) if o else t
                    cond[key] = {"seat": r, "check": "S4", "grade": "STOPPED", "start": start, "m": t - start + th["dead"],
                                 "T": th["dead"], "origin": "status", "detail": ["status: %s agent_alive=%s exited=%s" % (s.get("surface_ref"), s.get("agent_alive"), s.get("exited"))]}
    # the model of the overseer seats and of every CSO seat (RULING-S1-SUPERVISOR-03 BAR 2; absolute rules 4.1 and 9, A6175;
    # live: status only): the newest assistant record's message.model
    # in its transcript (usage.session_file) - `cys status --json` has no model field. Not the data file's seat_model: ONE Up
    # line, once per transcript and model; no transcript / no model: UNKNOWN, one row, not an alarm.
    if status is not None:
        want = cfg.get("seat_model") or ""
        for s in status:
            r = s.get("role") if isinstance(s, dict) else None
            if not (r and role_in(r, [seat_role + "*", "cso*"])) or s.get("agent_alive") is False or s.get("exited") is True:
                continue
            u = s.get("usage") if isinstance(s.get("usage"), dict) else {}
            sf = u.get("session_file") if isinstance(u.get("session_file"), str) else None
            # 19b FIX 1 V4 (codex M4): the model read is ancillary - any failure of it is UNKNOWN, never an aborted round
            # (the stop checks above and below must still run)
            try:
                model, why = seat_model(sf), None
            except Exception as e:                             # noqa: BLE001 - contained on purpose
                model, why = None, "its transcript could not be read (%s)" % type(e).__name__
            if model is None:
                # 19b FIX 1 V4 (gemini major 3): a seat younger than one tick window has had no time to answer yet - no row,
                # no wake; one M0 per seat instance (created_at), so session_file None -> path is not a second row
                stamps = [x for x in (s.get("created_at"), s.get("awakened_at")) if isinstance(x, (int, float))]
                born = max(stamps) if stamps else None
                if born is not None and t - born < cfg["tick_secs"]:
                    continue
                rows.append({"seat": r, "check": "M0", "dkey": "model-unknown:%s:%s" % (
                                 r, ("%.0f" % s["created_at"]) if isinstance(s.get("created_at"), (int, float)) else (sf or "-")),
                             "detail": "the %s seat's model is UNKNOWN: %s" % (r, why or (
                                 "no transcript in its status" if not sf else "no assistant record with a model in %s" % sf))})
            elif want and not model.startswith(want):
                fkey = "model:%s:%s" % (sf, model)
                if fkey not in st.found_keys:
                    shots.append({"seat": r, "check": "M1", "grade": "WRONG_MODEL", "start": t, "fkey": fkey,
                                  "text": "%s not on Haiku: %s" % (r, model),
                                  "detail": ["status %s: the newest assistant record of %s says model %s; the seat runs on %s "
                                             "(owner's absolute rules 4.1 and 9, RULING-S1-SUPERVISOR-03)" % (s.get("surface_ref"), sf, model, want)]})
    # the overseer seat: rows not graded within N ticks of the wake (live, seat on)
    # counted from the FIRST wake the seat has not answered: a later wake (a retry, or new rows sent one level up) never
    # restarts the time, so the stop stays the same episode until the seat's own line, also one opened from the status
    said = max([x for x in st.seat_lines if x] or [0])
    w = next((x for x in st.rows_wakes if (parse_ts(x["t"]) or 0) > said), None)
    if w is not None and SEAT_ON:
        wt = parse_ts(w["t"])
        if t - wt >= cfg["seat_grade_within_ticks"] * cfg["tick_secs"]:
            cond["overseer"] = {"seat": seat_role, "check": "S4", "grade": "STOPPED", "start": wt, "m": t - wt, "T": cfg["seat_grade_within_ticks"] * cfg["tick_secs"],
                                "origin": "rows", "detail": ["wake at %s (round %s, %s rows), no seat ledger line since" % (w["t"], w.get("r"), w.get("rows"))]}
    # lines sent in (t_prev, t]: done-lines (F1 / F2), English (L5), report kind (L6)
    l6_from = parse_ts(cfg["rules_from"].get("L6") or "") or float("inf")
    ho = head_office_socket(cfg)
    l5, l6 = {}, {}
    for s in rec.sends:
        if not (t_prev < s["t"] <= t):
            continue
        if s["body"] is None:
            stats["f_cloud" if str(s.get("src") or "").startswith(CLOUD_NOTE) else "f_undecided"] += 1
            continue
        body = s["body"].strip()
        if re.match(pats["machine_label"], body):
            continue
        for chk, why in check_claims(body, s["t"], live, stats, record=ClaimRecord(s["path"], s["line"]), variables=s.get("vars")):
            if chk == "F2?":      # an unresolvable relative path: a row for the seat
                rows.append({"seat": s["from"], "check": "F2?", "dkey": "claim:%s:%d" % (s["path"], s["line"]),
                             "detail": "%s; line sent %s (%s:%d): %s" % (why, iso(s["t"]), s["path"], s["line"], norm(body)[:300])})
                continue
            shots.append({"seat": s["from"], "check": chk, "grade": "FALSE_REPORT", "start": s["t"],
                          "detail": [why, "line sent %s (%s:%d): %s" % (iso(s["t"]), s["path"], s["line"], norm(body)[:300])]})
        if not_english(body):
            l5.setdefault(s["from"], []).append({"seat": s["from"], "t": iso(s["t"]), "match": norm(body)[:200], "path": s["path"], "line": s["line"]})
        if s["from"] == head and ho and s["socket"] and os.path.realpath(s["socket"]) == os.path.realpath(ho) and s["t"] >= l6_from:
            head160 = body[:200]
            if not re.search(pats["report_kind"], head160):
                l6.setdefault(s["from"], []).append({"seat": s["from"], "t": iso(s["t"]), "match": norm(body)[:200], "path": s["path"], "line": s["line"]})
            elif re.search(pats["final_kind"], head160):
                rows.append({"seat": s["from"], "check": "L6", "dkey": "final:%s:%d" % (s["path"], s["line"]),
                             "detail": "a [FINAL] report: does it say what was done against the plan, what was missed, what changed "
                                       "and on whose approval? (%s:%d) %s" % (s["path"], s["line"], norm(body)[:400])})
    for chk, d in (("L5", l5), ("L6", l6)):
        for seat, rs in d.items():
            counts.append({"check": chk, "seat": seat, "rows": rs})
    # L1 erased output in the seats' Bash calls in (t_prev, t]
    for r in roles:
        rs = []
        for tt, kind, data, path, line in rec.cut(r, t_prev, t):
            if kind == "TOOL" and data["cmd"]:
                for shape, match in erased_rows(data["cmd"]):
                    rs.append({"seat": r, "t": iso(tt), "shape": shape, "match": match, "path": path, "line": line})
        if rs:
            counts.append({"check": "L1", "seat": r, "rows": rs})
    # I1 / I2: exemptions by code; the residue is a row for the seat - never NOW by code
    for r in roles:
        if r == head or role_in(r, cfg["event_driven_roles"]) or r in cond or pend.get(r) or lane_quiet:
            continue
        g, why = src[r]                            # S8: the one session; a closed seat is not graded
        if g is None and why is None:
            continue
        v = g or rec
        unk = "" if g is not None else "UNKNOWN, not graded: %s. A merge of the role's sessions reads: " % why
        la = v.last_act(r, t, anchor=False)        # idleness is read in the window only: the anchor is for stops
        if la is None:
            continue
        dkey = ("idle:%s:%.0f" if g is not None else "idle?:%s:%.0f") % (r, la)    # codex M4: a provisional row, own key
        if dkey in st.rowkeys:
            continue
        ins = [x for x in v.cut(r, t - cfg["lookback_secs"], t) if x[1] == "IN" and not re.match(pats["machine_label"], x[2])]
        ev = v.ev.get(r, [])
        a_in = [x for x in ins if re.match(pats["assignment_label"], x[2])]
        if a_in:
            d = a_in[-1]
            ended = any(x[1] == "END" for x in v.cut(r, d[0], t))
            no_tool = bisect.bisect_right(ev, t) == bisect.bisect_left(ev, d[0])
            if t - d[0] >= th["no_start"] and no_tool and ended:
                rows.append({"seat": r, "check": "I1" if g is not None else "I1?", "dkey": dkey,
                             "detail": unk + "assignment delivered %s (%s:%d), no tool call since, turn ended: %s"
                                       % (iso(d[0]), d[3], d[4], norm(d[2])[:300])})
                continue
        if t - la < th["idle"]:
            continue
        txt = v.last_rec(r, t, ("TEXT",))
        mine = [s for s in v.sends if s["from"] == r and s["t"] <= t]
        bgs = [x for x in v.cut(r, t - cfg["lookback_secs"], t) if x[1] == "TOOL" and x[2]["bg"]]
        notes = [x for x in v.cut(r, t - cfg["lookback_secs"], t) if x[1] == "NOTE"]
        sched = [x for x in v.cut(r, (ins[-1][0] if ins else t - cfg["lookback_secs"]), t)
                 if x[1] == "TOOL" and "cys" in x[2]["cmd"] and "schedule add" in x[2]["cmd"]]
        if txt and re.search(pats["wait_words"], txt[2][-600:]):
            continue
        if mine and mine[-1]["body"] and re.search(pats["wait_words"], mine[-1]["body"]):
            continue
        if ins and re.search(pats["head_wait_words"], ins[-1][2]) and (not mine or ins[-1][0] >= mine[-1]["t"]):
            continue
        if bgs and (not notes or bgs[-1][0] > notes[-1][0]):
            continue
        if sched:
            continue
        rows.append({"seat": r, "check": "I2" if g is not None else "I2?", "dkey": dkey,
                     "detail": unk + "no activity since %s; no wait words, background job or own wake-up found. Last words: %s"
                               % (iso(la), norm(txt[2])[-300:] if txt else "(none in the records)")})
    return cond, shots, counts, rows, found, stats


# ---------------------------------------------------------------- one round
def finding_file(st, t, f, cls, to):
    st.seq += 1
    fid = "F%04d" % st.seq
    path = os.path.join(ov_dir(), "findings", ymd(t), fid + ".md")
    lines = ["# %s %s %s %s - overseer twin, %s" % (fid, f["grade"], f["seat"], f["check"], dept_label()),
             "", "- round time: %s" % iso(t), "- episode start: %s" % iso(f["start"]),
             "- grade: %s (fixed in code: ROUTING-CONTRACT v1 line 1); class: %s; to: %s" % (f["grade"], cls, to),
             "- decided by: %s" % f.get("by", "code"), "", "## Records"]
    lines += ["- " + d for d in (f.get("detail") if isinstance(f.get("detail"), list) else [f.get("detail", "")])]
    write_text(path, "\n".join(lines) + "\n")
    return fid, path


def receiver_of(seat, key):
    if key in ("lane", "overseer") or seat == CFG["head_role"] or seat == "lane" or \
            role_in(seat, [CFG["seat_role"] + "*"]) or role_in(key, [CFG["seat_role"] + "*"]):
        return "head-office"
    return "head"


def route(to):
    """(socket, role) of a receiver; None = the owner's daily screen file (single-lane install)."""
    if to == "head":
        return lane_socket(), CFG["head_role"]
    if to == "seat":
        return lane_socket(), CFG["seat_role"]
    ho = head_office_socket(CFG)
    return (ho, "master") if ho else None


def recovered(rec, t, live_queue, status, key, o, seat_lines=()):
    """An open stop closes only on evidence that it ended (codex r1 M5 / gemini 3(3)): the seat moved after the stop began,
    nothing waits for it any more, or the status shows it alive. Missing history - an event that fell out of the read
    window, a seat folded into a lane stop - is unknown, not recovery: the episode and its message budget stay."""
    cfg = CFG
    s0 = (parse_ts(o.get("start")) or 0) + 1          # +1: the stored start is whole seconds
    chk, seat = o.get("check"), o.get("seat")
    if key == "overseer":
        # codex-2 r2 R2-M2: never closed without evidence that it ended. A stop opened on unanswered rows closes only on the
        # seat's own new ledger line since the wake; any other (a status-derived S4, or an episode written before "origin"
        # was kept) only on an AFFIRMATIVE live status of the overseer seat. Missing / invalid status keeps it open.
        # Routing a recovery wake is not evidence that the seat answered.
        if o.get("origin") == "rows":
            w0 = parse_ts(o.get("start")) or 0
            return any(x >= w0 for x in seat_lines)
        mine = [x for x in (status or []) if isinstance(x, dict) and role_in(x.get("role"), [cfg["seat_role"] + "*"])]
        return status is not None and any(x.get("agent_alive") is True and x.get("exited") is not True for x in mine)
    if chk == "S4":
        mine = [x for x in (status or []) if isinstance(x, dict) and x.get("role") == seat]
        return status is not None and any(x.get("agent_alive") is not False and x.get("exited") is not True for x in mine)
    if chk == "S2":
        return (rec.last_any(seat, t) or 0) > s0
    if chk == "S5":
        movers = [x for x in rec.roles() if not role_in(x, cfg["not_activity_roles"]) and not role_in(x, [cfg["seat_role"] + "*"])]
        waiting = [p for x in set(rec.roles()) | {x.get("role") for x in (live_queue or []) if isinstance(x, dict)} | {cfg["head_role"]}
                   if isinstance(x, str) for p in pending_items(rec, x, t, live_queue) if t - p[0] >= cfg["thresholds_secs"]["deaf"]]
        return any((rec.last_act(x, t) or 0) > s0 for x in movers) or not waiting
    return (rec.last_act(seat, t) or 0) > s0 or not pending_items(rec, seat, t, live_queue)


def seats_due(status, live_queue, st, t, rows, said):
    """THE wake rule (CEO A6690), judged afresh each round: every living overseer seat that can take a line now and has had no
    wake line DELIVERED to it within its retry time is due. Nothing that did not reach the seat moves its clock. Retry time:
    the seat wake gap; the slow proof-of-life gap once a retry also went unanswered and no newer row is open."""
    role, gap = CFG["seat_role"], CFG["seat_wake_min_gap_secs"]
    queued = [x for x in (live_queue or []) if x.get("role") == role and not x.get("expired_at")]
    due = []
    for s in status or []:
        if not (isinstance(s, dict) and s.get("role") == role and s.get("agent_alive") is True and s.get("exited") is not True):
            continue
        ref = s.get("surface_ref")
        if (not ref or s.get("turn_running") is True or s.get("queue_depth") or s.get("queue_paused") or s.get("queue_blocked_by")
                or s.get("pending_input_bytes") or s.get("pending_input_human_bytes") or s.get("input_paste_open")
                or s.get("needs_owner") or s.get("gate_pending")
                or any(str(x.get("surface_id", ref)).split(":")[-1] == ref.split(":")[-1] for x in queued)):
            continue
        w = st.reached.get(ref)
        unanswered = w is not None and parse_ts(w["t"]) > said
        if w is not None:
            new = any(x["row"] > w.get("max_row", 0) for x in rows)
            slow = unanswered and w.get("n", 1) >= 2 and not new
            if t - parse_ts(w["t"]) < (max(gap, CFG["proof_of_life_secs"]) if slow else gap):
                continue
        due.append((ref, w.get("n", 1) + 1 if unanswered else 1))
    return due


def run_round(rec, t, t_prev, live, live_queue, status, st, qfile, plants_note, started=None, load_secs=0.0):
    """started: when the round began (a live round counts loading the records); load_secs: the loading part."""
    cfg = CFG
    t0 = started if started is not None else time.time()
    st.r += 1
    r = st.r
    off = []
    if status is None:
        off.append("S4: no status (%s)" % ("replay" if not live else "status unreadable"))
    if not cfg.get("unit14_open_items_ledger") or not os.path.exists(os.path.join(pack_dir(), cfg["unit14_open_items_ledger"])):
        off.append("F5 [FINAL] vs open owner items: skipped, unit 14's ledger absent")
    if not SEAT_ON:
        off.append("seat check: off (--no-seat)")
    off.extend(rec.refused)     # a refused analytics.db or skipped transcript: this round decided without it (SAFEIO FIX1)
    cond, shots, counts, rows, found, stats = decide(rec, t, t_prev, live, live_queue, status, st)
    msgs = []   # (to, cls, text, finding ids)
    newf = 0
    # missed twin ticks (live): a gap of more than one tick since the last twin line
    if live and st.last_twin_t is not None:
        missed = int(round((t - st.last_twin_t) / cfg["tick_secs"])) - 1
        if missed > 0:
            counts.append({"check": "T0", "seat": "overseer-twin", "n": missed,
                           "rows": [{"seat": "overseer-twin", "t": iso(t), "match": "last twin round %s, %d tick(s) missed"
                                     % (iso(st.last_twin_t), missed), "path": "round/overseer/ledger.jsonl", "line": 0}]})
    # episodes
    for key, c in cond.items():
        o = st.open.get(key)
        if o is None:
            to = receiver_of(c["seat"], key)
            fid, path = finding_file(st, t, c, "NOW", to)
            ev = {"ev": "open", "id": fid, "key": key, "seat": c["seat"], "check": c["check"], "grade": c["grade"], "cls": "NOW",
                  "start": iso(c["start"]), "t": iso(t), "r": r, "to": to, "file": rel(path)}
            if c.get("origin"):
                ev["origin"] = c["origin"]          # what may close it (recovered): "status" or "rows"
            st.emit(ev)
            o = st.open[key]
            newf += 1
        age = t - parse_ts(o["start"])
        if o["sent"] == 0 or (o["sent"] < cfg["messages_per_episode"] and
                              age >= cfg["repeat_factor"] * max(o.get("last_age") or 0, c["T"])):
            msgs.append([o["to"], "NOW", o, o["sent"] + 1])
    for key, o in list(st.open.items()):
        if key not in cond and o.get("cls") == "NOW" and o.get("grade") == "STOPPED" and recovered(rec, t, live_queue, status, key, o,
                                                                                                  st.seat_lines):
            st.emit({"ev": "close", "id": o["id"], "key": key, "t": iso(t), "r": r})
    # episodes found already closed -> DAILY count
    for f in found:
        fkey = "%s:%.0f" % (f["key"], f["start"])
        if fkey in st.found_keys:
            continue
        to = receiver_of(f["seat"], f["key"])
        fid, path = finding_file(st, t, f, "DAILY", to)
        st.emit({"ev": "open", "id": fid, "key": "found:" + fkey, "seat": f["seat"], "check": f["check"], "grade": "STOPPED",
                 "cls": "DAILY", "start": iso(f["start"]), "t": iso(t), "r": r, "to": to, "file": rel(path)})
        st.emit({"ev": "close", "id": fid, "key": "found:" + fkey, "t": iso(t), "r": r, "end": iso(f["end"])})
        st.emit({"ev": "found", "fkey": fkey, "t": iso(t), "r": r})
        st.emit({"ev": "count", "check": "S1-closed", "seat": f["seat"], "n": 1, "to": to, "t": iso(t), "r": r, "file": rel(path)})
        newf += 1
    # one-shot findings (FALSE_REPORT)
    for f in shots:
        to = receiver_of(f["seat"], f["seat"])
        fid, path = finding_file(st, t, f, "NOW", to)
        key = "shot:" + fid
        ev = {"ev": "open", "id": fid, "key": key, "seat": f["seat"], "check": f["check"], "grade": f["grade"], "cls": "NOW",
              "start": iso(f["start"]), "t": iso(t), "r": r, "to": to, "file": rel(path)}
        if f.get("text"):
            ev["text"] = f["text"]                     # the line says it in words (M1: "<role> not on Haiku: <model>")
        st.emit(ev)
        if f.get("fkey"):
            st.emit({"ev": "found", "fkey": f["fkey"], "t": iso(t), "r": r})   # raised once (M1: per transcript and model)
        msgs.append([to, "NOW", st.open[key], 1])
        st.emit({"ev": "close", "id": fid, "key": key, "t": iso(t), "r": r})
        newf += 1
    # the seat's grades: escalated unchanged (the grade decides the route, not the seat). One row graded the same twice is
    # ONE finding (codex r1 M4): a repeat in the file is marked done without a new finding or a new alert budget; a CHANGED
    # grade of a row is new information and counts once
    graded_keys = set()
    for g in st.grades:
        gid = g.get("id")
        gk = (g.get("r"), g.get("row"), g.get("grade")) if g.get("row") is not None else None
        if gid in st.done_grades:
            graded_keys.add(gk)
            continue
        if gk is not None and gk in graded_keys:
            st.emit({"ev": "seat", "gid": gid, "t": iso(t), "r": r, "same_as_earlier": True})
            continue
        graded_keys.add(gk)
        if g.get("grade") in ("IDLE", "STOPPED", "FALSE_REPORT"):
            f = {"seat": g.get("seat"), "check": g.get("check"), "grade": g["grade"], "start": parse_ts(g["t"]) or t, "by": "seat",
                 "detail": ["the overseer seat graded row %s of round %s: %s - %s" % (g.get("row"), g.get("r"), g["grade"], g.get("why", ""))]}
            to = receiver_of(f["seat"], f["seat"])
            fid, path = finding_file(st, t, f, "NOW", to)
            key = "seat:" + fid
            st.emit({"ev": "open", "id": fid, "key": key, "seat": f["seat"], "check": f["check"], "grade": f["grade"], "cls": "NOW",
                     "start": iso(f["start"]), "t": iso(t), "r": r, "to": to, "file": rel(path), "by": "seat"})
            msgs.append([to, "NOW", st.open[key], 1])
            st.emit({"ev": "close", "id": fid, "key": key, "t": iso(t), "r": r})
            newf += 1
        elif g.get("grade") == "SLOPPY":
            counts.append({"check": g.get("check"), "seat": g.get("seat"), "rows": [{"seat": g.get("seat"), "t": g.get("t"), "match": g.get("why", ""), "path": "round/overseer/seat-grades.jsonl", "line": 0}]})
        st.emit({"ev": "seat", "gid": gid, "t": iso(t), "r": r})
    # counted SLOPPY -> DAILY (rows kept whole in a file)
    for c in counts:
        to = receiver_of(c["seat"], c["seat"])
        path = os.path.join(ov_dir(), "findings", ymd(t), "counted-r%06d-%s-%s.jsonl" % (r, c["check"], re.sub(r"[^A-Za-z0-9_-]", "_", c["seat"])))
        for x in c["rows"]:
            append_jsonl(path, x)
        st.emit({"ev": "count", "check": c["check"], "seat": c["seat"], "n": c.get("n", len(c["rows"])), "to": to, "t": iso(t), "r": r,
                 "file": os.path.relpath(path, ov_dir())})
    # rows for the seat
    newrows = 0
    for x in rows:
        if x["dkey"] in st.rowkeys:
            continue
        st.rowseq += 1
        st.emit({"ev": "row", "row": st.rowseq, "seat": x["seat"], "check": x["check"], "dkey": x["dkey"], "t": iso(t), "r": r,
                 "detail": x["detail"]})
        newrows += 1
    pending_rows = [x for k, x in sorted(st.rows.items()) if (x.get("r"), k) not in st.graded and
                    not any(g.get("row") == k for g in st.grades)]
    rf = os.path.join(ov_dir(), "rounds", "r%06d.md" % r)
    if newrows or pending_rows:
        body = ["# round %d - rows for the overseer seat (%s), %s" % (r, dept_label(), iso(t)), "",
                "Grade each row: javis_overseer.py grade --round %d --row <n> --grade IDLE|STOPPED|SLOPPY|FALSE_REPORT|CLEAN --why <text>" % r, ""]
        body += ["## row %d - %s %s (round %s)\n%s\n" % (k, x["seat"], x["check"], x.get("r"), x["detail"]) for k, x in
                 [(x["row"], x) for x in pending_rows]]
        write_text(rf, "\n".join(body) + "\n")
        write_text(rf[:-3] + ".json", json.dumps([{"row": x["row"], "seat": x["seat"], "check": x["check"], "r": x.get("r")} for x in pending_rows]))
    # seat wakes: only with rows to read (at most one per min gap); proof-of-life only while the department had activity
    wake = None
    first = st.first_twin_t if st.first_twin_t is not None else t
    gap = cfg["seat_wake_min_gap_secs"]
    if newrows and (st.last_rows_wake is None or t - parse_ts(st.last_rows_wake["t"]) >= gap):
        wake = "rows"
    elif pending_rows and st.last_rows_wake is not None and t - parse_ts(st.last_rows_wake["t"]) >= gap and \
            any(x["row"] > st.last_rows_wake.get("max_row", 0) for x in pending_rows):
        wake = "rows"
    else:
        lw = st.last_wake if st.last_wake is not None else first
        acts = [rec.last_act(x, t) for x in rec.roles() if not role_in(x, cfg["not_activity_roles"])]
        active = any(a is not None and t - a <= cfg["activity_window_secs"] for a in acts)
        if t - lw >= cfg["proof_of_life_secs"] and active:
            wake = "pol"
    said = max([x for x in st.seat_lines if x] or [0])
    # ONE gate: in a live round every line to an overseer seat (rows, or proof-of-life when no row is open) leaves by surface
    # through seats_due; the older branches below say when the twin asks and only ever send ONE LEVEL UP while a stop is open
    stopped = st.open.get("overseer", {}).get("grade") == "STOPPED"
    pol = wake == "pol" and not pending_rows and not stopped
    due = seats_due(status, live_queue, st, t, pending_rows, said) if live and SEAT_ON and (pending_rows or pol) else []
    if wake:
        if wake == "rows":
            text = "[overseer-twin %s] rows to read: round %d, %d row(s) - %s sha16 %s" % (dept_label(), r, len(pending_rows), rel(rf), h16_file(rf))
        else:
            text = "[overseer-twin %s] proof-of-life: round %d - write your line: javis_overseer.py grade --round %d --checkin" % (dept_label(), r, r)
        if not live or (stopped and not due):
            msgs.append(["seat", "WAKE", {"text": text}, 0])
        st.emit({"ev": "wake", "kind": wake, "t": iso(t), "r": r, "rows": len(pending_rows),
                 "max_row": max([x["row"] for x in pending_rows] or [0])})
    # DAILY: one line per receiver per day, at the daily hour
    hh, mm = [int(x) for x in cfg["daily_hour"].split(":")]
    loc = dt.datetime.fromtimestamp(t).astimezone()
    daily_n = 0
    if (loc.hour, loc.minute) >= (hh, mm):
        for to in ("head", "head-office"):
            if st.daily.get(to) == loc.strftime("%Y-%m-%d"):
                continue
            cs = st.counts.get(to, [])
            n = sum(c.get("n", 0) for c in cs)
            path = None
            if n:
                path = os.path.join(ov_dir(), "daily", "%s-%s.md" % (loc.strftime("%Y%m%d"), to))
                agg = {}
                for c in cs:
                    agg.setdefault(c["check"], {}).setdefault(c["seat"], 0)
                    agg[c["check"]][c["seat"]] += c.get("n", 0)
                lines = ["# DAILY %s - overseer twin %s, for the %s" % (loc.strftime("%Y-%m-%d"), dept_label(), to), ""]
                for chk, by in sorted(agg.items()):
                    lines.append("- %s: %s" % (chk, ", ".join("%s %d" % (s, k) for s, k in sorted(by.items()))))
                lines += ["", "## Rows (each kept whole in its file under round/overseer/)"] + \
                         ["- %s %s %s n=%d: %s" % (c["t"], c["check"], c["seat"], c.get("n", 0), c.get("file", "")) for c in cs]
                write_text(path, "\n".join(lines) + "\n")
                summary = "; ".join("%s %d" % (chk, sum(by.values())) for chk, by in sorted(agg.items()))
                text = "[overseer %s] DAILY %s: %d counted (%s) - %s sha16 %s" % (dept_label(), loc.strftime("%Y-%m-%d"), n, summary,
                                                                                rel(path), h16_file(path))
                msgs.append([to, "DAILY", {"text": text}, 0])
                daily_n += 1
            st.emit({"ev": "daily", "to": to, "date": loc.strftime("%Y-%m-%d"), "n": n, "t": iso(t), "r": r,
                     "file": rel(path) if path else None})
    # delivery: a receiver with an open STOPPED episode gets nothing from here (the overseer seat's rows wake is the rule's, below);
    # its lines go one level up as ONE combined line.
    # EVERY destination is checked against its own episode (codex r1 M2 / gemini 3(1)): the head by the lane key, the
    # overseer seat by its own key - a WAKE is never queued to a seat that cannot hear (F1b)
    deaf_key = {"head": "lane", "seat": "overseer"}
    names = {"head": "head", "seat": "overseer seat"}

    def deaf(to):
        k = deaf_key.get(to)
        return k is not None and k in st.open and st.open[k].get("grade") == "STOPPED"
    # grouped by the RESOLVED receiver (codex r1 M3 / gemini 3(2)): its NOW findings - direct and redirected - and the lines
    # of a receiver that cannot hear form ONE line; each redirected entry keeps its reason in the index (contract lines 3-4)
    by_to = {}
    for to, cls, o, n in msgs:
        dest = "head-office" if deaf(to) else to
        by_to.setdefault(dest, []).append((to if to != dest else None, cls, o, n))
    sent = {"NOW": 0, "DAILY": 0, "WAKE": 0}

    def pre(red):
        return "for the %s (it cannot hear: a STOPPED episode is open) - " % names[red] if red else ""
    for dest, items in sorted(by_to.items()):
        nows = [(red, o, n) for red, cls, o, n in items if cls == "NOW"]
        ups = [(red, cls, o) for red, cls, o, n in items if cls != "NOW" and red]
        direct = [(cls, o) for red, cls, o, n in items if cls != "NOW" and not red]
        lines = []
        if len(nows) + len(ups) == 1:
            if nows:
                red, o, n = nows[0]
                fp = os.path.join(pack_dir(), o["file"])
                if o.get("text"):
                    lines.append(("NOW", "[overseer %s] NOW %s%s - %s sha16 %s" % (dept_label(), pre(red), o["text"], o["file"],
                                                                                 h16_file(fp)), [(o, n)]))
                else:
                    lines.append(("NOW", "[overseer %s] NOW %s%s %s %s since %s (message %d of at most %d) - %s sha16 %s"
                                  % (dept_label(), pre(red), o["grade"], o["seat"], o["check"], o["start"], n,
                                     cfg["messages_per_episode"], o["file"], h16_file(fp)), [(o, n)]))
            else:
                red, cls, o = ups[0]
                lines.append((cls, "[overseer %s] %s%s" % (dept_label(), pre(red), o["text"]), []))
        elif nows or ups:
            ip = os.path.join(ov_dir(), "findings", ymd(t), "index-r%06d-%s.md" % (r, dest))
            write_text(ip, "\n".join(["# round %d - %d findings and %d line(s) for the %s" % (r, len(nows), len(ups), dest), ""] +
                                     ["- %s%s %s %s %s (message %d) - %s" % (pre(red), o["id"], o["grade"], o["seat"], o["check"], n,
                                                                            o["file"]) for red, o, n in nows] +
                                     ["- %s%s line: %s" % (pre(red), cls, o["text"]) for red, cls, o in ups]) + "\n")
            what = ", ".join(["%s%s %s %s" % ("(for the %s) " % names[red] if red else "", o["grade"], o["seat"], o["check"])
                              for red, o, n in nows] + ["for the %s: %s" % (names[red], o["text"][:120]) for red, cls, o in ups])
            head = ("NOW %d findings" % len(nows) + (" + %d line(s) for a receiver that cannot hear" % len(ups) if ups else "")) \
                if nows else "%d lines for a receiver that cannot hear" % len(ups)
            lines.append(("NOW" if nows else ups[0][1], "[overseer %s] %s: %s - %s sha16 %s" % (dept_label(), head, what[:300], rel(ip),
                                                                                             h16_file(ip)), [(o, n) for red, o, n in nows]))
        for cls, o in direct:
            lines.append((cls, o["text"], []))
        for cls, text, refs in lines:
            res = deliver(dest, cls, text, t, qfile)
            sent[cls] += 1
            for o, n in refs:
                st.emit({"ev": "msg", "id": o["id"], "key": o["key"], "n": n, "t": iso(t), "r": r, "to": dest, "result": res,
                         "age": round(t - parse_ts(o["start"]))})
    if due:
        if pending_rows:
            text = "[overseer-twin %s] rows to read: round %d, %d row(s) - %s sha16 %s" % (dept_label(), r, len(pending_rows), rel(rf), h16_file(rf))
        else:
            text = "[overseer-twin %s] proof-of-life: round %d - write your line: javis_overseer.py grade --round %d --checkin" % (dept_label(), r, r)
        top = max([x["row"] for x in pending_rows] or [0])
        for ref, count in due:
            res = deliver("seat", "WAKE", text, t, qfile, surface=ref)
            if not delivered(res):
                continue                # refused or failed: the clock is not touched, the next round tries again
            sent["WAKE"] += 1
            st.emit({"ev": "reached", "seat": ref, "n": count if pending_rows else 0, "t": iso(t), "r": r, "max_row": top, "result": res})
            if pending_rows and not any((parse_ts(w["t"]) or 0) > said for w in st.rows_wakes):   # the stop timer needs an ask to count from
                st.emit({"ev": "wake", "kind": "rows", "t": iso(t), "r": r, "rows": len(pending_rows), "max_row": top})
    secs = round(time.time() - t0, 3)
    line = {"v": 1, "t": iso(t), "by": "twin", "r": r, "mode": "live" if live else "replay", "seats": stats["seats"],
            "files": rec.files, "lines": rec.lines, "new": newf, "open": len([o for o in st.open.values() if o.get("cls") == "NOW"]),
            "to_seat": newrows, "now": sent["NOW"], "daily": sent["DAILY"], "wake": sent["WAKE"],
            "f_checked": stats["f_checked"], "f_match": stats["f_match"], "f_other": stats["f_other"], "f_changed": stats["f_changed"],
            "f_nofile": stats["f_nofile"], "f_undecided": stats["f_undecided"], "f_cloud": stats["f_cloud"], "load_secs": round(load_secs, 3), "secs": secs,
            "rc": 0, "off": off}
    if plants_note:
        line["plants"] = plants_note
    # S8: the live seats this round could not grade; the same seat in 3 rounds in a row = one note here, no message
    unknown = stats.get("unknown") or {}
    if unknown:
        line["unknown"] = sorted(unknown)
        prev = [x for x in st.ledger if x.get("by") == "twin" and x.get("mode") == "live" and x.get("rc") == 0][-3:]
        blind = [{"seat": s, "rounds": 3, "why": w} for s, w in sorted(unknown.items())
                 if len(prev) >= 2 and all(s in (x.get("unknown") or []) for x in prev[-2:])
                 and not (len(prev) == 3 and s in (prev[0].get("unknown") or []))]
        if blind:
            line["blind"] = blind
    append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), line)
    st.ledger.append(line)
    st.last_twin_t = t
    if st.first_twin_t is None:
        st.first_twin_t = t
    return line


def delivered(res):
    return res == "queue-file" or res.startswith("rc 0")


def deliver(dest, cls, text, t, qfile, surface=None):
    """The ONE send path: the queue verb (cys send --queued --file), or the replay's queue file. Never a key, never a Return."""
    text = " ".join(text.split())
    rt = route(dest)
    if rt is None:
        p = os.path.join(ov_dir(), "owner-screen", ymd(t) + ".md")
        append_jsonl(p[:-3] + ".jsonl", {"t": iso(t), "class": cls, "line": text})
        return "owner-screen"
    sock, role = rt
    if qfile:
        with open(qfile, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(dict({"t": iso(t), "socket": sock, "to": role, "class": cls, "line": text},
                                     **({"surface": surface} if surface else {})), ensure_ascii=False) + "\n")
        return "queue-file"
    mf = os.path.join(ov_dir(), "outbox", ymd(t), "%s-%s-%s.txt" % (dt.datetime.fromtimestamp(t).strftime("%H%M%S"), cls, h16_text(text)))
    write_text(mf, text + "\n")
    try:
        p = subprocess.run(["cys", "--socket", sock, "send", "--queued"] + (["--surface", surface] if surface else ["--to", role])
                           + ["--file", mf], capture_output=True,
                           text=True, timeout=30)
        return "rc %d %s" % (p.returncode, (p.stdout or p.stderr).strip()[:80])
    except (OSError, subprocess.TimeoutExpired) as e:
        return "send failed: %s" % e


def read_status():
    try:
        p = subprocess.run(["cys", "--socket", lane_socket(), "status", "--json"], capture_output=True, text=True, timeout=30)
        s = json.loads(p.stdout).get("surfaces")
    except (OSError, ValueError, subprocess.TimeoutExpired, AttributeError):
        return None
    if not isinstance(s, list):       # S8 (codex M6, gemini M2): surfaces of a wrong type = the status is unreadable
        return [] if s is None else None
    # a row that is no object, has no key "role" or a role that is no string or null, or an exited / agent_alive that is not
    # true, false or null (a missing key = null) belongs to no known seat: no check trips over it, no role is called closed
    # or graded from it while it is there (graded_session; codex r2 F6, head final ruling)
    return [x if isinstance(x, dict) and isinstance(x.get("role", 0), (str, type(None))) and all(
        isinstance(x.get(k), (bool, type(None))) for k in ("exited", "agent_alive")) else {"unusable": True} for x in s]


def load_plants(path):
    out = []
    for i, x in enumerate(read_jsonl(path), 1):
        t = parse_ts(x["t"])
        out.append({"t": t, "from": x["from"], "to": x.get("to", "master"), "socket": lane_socket(), "lane": True, "body": x["text"],
                    "src": "plant", "path": path, "line": i, "end": t + 1})
    return out


def failed_line(t, why, mode, r=None):
    """The failure line. It never reads the state again (that read may be what blocked - codex r1 M7): the round number
    comes from the caller when it was known. Its own write is non-blocking; when the ledger cannot take it, stderr does."""
    line = {"v": 1, "t": iso(t), "by": "twin", "r": r, "mode": mode, "rc": 1, "failed": why, "secs": None}
    try:
        append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), line)
    except (OSError, StateError, SystemExit) as e:
        sys.stderr.write("overseer: FAILED round (%s); the ledger cannot take the line: %s\n" % (why, e))


def _alarm(signum, frame):
    raise HardStop()


def start_timer(secs):
    """The round's hard stop. POSIX: SIGALRM raises HardStop in the round. Without SIGALRM (Windows): a timer thread interrupts
    the main thread, which the round turns into the same failed line."""
    if hasattr(signal, "setitimer") and hasattr(signal, "SIGALRM"):
        signal.signal(signal.SIGALRM, _alarm)
        signal.setitimer(signal.ITIMER_REAL, float(secs))
        return None
    import _thread
    import threading
    tm = threading.Timer(float(secs), _thread.interrupt_main)
    tm.daemon = True
    tm.start()
    return tm


def stop_timer(tm):
    if tm is not None:
        tm.cancel()
    elif hasattr(signal, "setitimer"):
        signal.setitimer(signal.ITIMER_REAL, 0)


# ---------------------------------------------------------------- verbs
def cmd_round(a):
    t = now()
    started = time.time()
    tm = None
    r = None
    try:
        tm = start_timer(CFG["round_hard_stop_secs"])   # inside the try: an early interrupt is still this round's hard stop
        st = State()
        r = st.r + 1
        append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), None)  # the append path first: refused -> nothing written or sent
        t_prev = st.last_twin_t if st.last_twin_t is not None else t - CFG["tick_secs"]
        t_prev = max(t_prev, t - CFG["lookback_secs"])
        rec = Records(t - CFG["lookback_secs"], t, tail_bytes=CFG["tail_bytes"])
        load = time.time() - started
        if a.plant:
            rec.sends = sorted(rec.sends + load_plants(a.plant), key=lambda x: x["t"])
        q = None
        qs = os.path.join(state_dir(), "queue-state.json")
        if os.path.exists(qs):
            q = json.load(open(qs, encoding="utf-8"))
            q = q if isinstance(q, list) else q.get("items", [])
        line = run_round(rec, t, t_prev, True, q if q is not None else [], read_status(), st, a.queue_file, a.plant,
                         started=started, load_secs=load)
    except (HardStop, KeyboardInterrupt):
        stop_timer(tm)
        failed_line(t, "hard stop %ss" % CFG["round_hard_stop_secs"], "live", r)
        print("FAILED round: hard stop %ss" % CFG["round_hard_stop_secs"])
        return 1
    except StateError as e:          # a state file that is not a regular file: refused at once, stated
        stop_timer(tm)
        failed_line(t, "state: %s" % e, "live", r)
        print("FAILED round: state: %s" % e)
        return 1
    stop_timer(tm)
    print(json.dumps(line, ensure_ascii=False))
    return 0


def cmd_replay(a):
    if not a.queue_file:
        print("refused: a replay needs --queue-file (it never sends to a seat)")
        return 2
    t0, t1 = dt.datetime.fromisoformat(a.from_).timestamp(), dt.datetime.fromisoformat(a.to).timestamp()
    tick = a.tick or CFG["tick_secs"]
    first = (int(t0 - a.phase) // tick) * tick + a.phase
    if first < t0:
        first += tick
    ticks = []
    x = first
    while x <= t1:
        ticks.append(x)
        x += tick
    lt = time.time()
    rec = Records(t0 - CFG["lookback_secs"], t1)
    expired = []
    qe = os.path.join(state_dir(), "queue-expired.json")
    if os.path.exists(qe):
        v = json.load(open(qe, encoding="utf-8"))
        expired = v if isinstance(v, list) else v.get("items", [])
    pair_deliveries(rec, expired)
    if a.plant:
        rec.sends = sorted(rec.sends + load_plants(a.plant), key=lambda x: x["t"])
    load_secs = round(time.time() - lt, 2)
    try:
        st = State()
        append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), None)  # the append path first: refused -> no tick runs
    except StateError as e:
        print("refused: state: %s" % e)
        return 1
    worst, fails = 0.0, 0
    for i, t in enumerate(ticks):
        tm = None
        try:
            tm = start_timer(CFG["round_hard_stop_secs"])
            line = run_round(rec, t, ticks[i - 1] if i else t - tick, False, None, None, st, a.queue_file, a.plant)
            worst = max(worst, line["secs"])
        except (HardStop, KeyboardInterrupt):
            stop_timer(tm)
            failed_line(t, "hard stop %ss" % CFG["round_hard_stop_secs"], "replay", st.r + 1)
            fails += 1
            break
        stop_timer(tm)
    unpaired = sum(1 for s in rec.sends if s["lane"] and s["to"] and s["end"] is None and s["src"] != "plant" and s.get("how") != "unseen")
    unseen = sum(1 for s in rec.sends if s.get("how") == "unseen")
    inferred = sum(1 for s in rec.sends if s.get("how") == "unverifiable")
    print(json.dumps({"ticks": len(ticks), "load_secs": load_secs, "worst_round_secs": worst, "files": rec.files,
                      "sends": len(rec.sends), "still_waiting_at_end": unpaired, "unverifiable": inferred, "unseen_receiver": unseen,
                      "paired": sum(1 for s in rec.sends if s.get("how") == "paired"),
                      "expired": sum(1 for s in rec.sends if s.get("how") == "expired"), "failed": fails}))
    return 1 if fails else 0


def cmd_rows(a):
    p = os.path.join(ov_dir(), "rounds", "r%06d.md" % a.round)
    if not os.path.exists(p):
        print("no rows for round %d" % a.round)
        return 0
    print(open(p, encoding="utf-8").read())
    return 0


def cmd_show(a):
    for f in read_jsonl(os.path.join(ov_dir(), "findings.jsonl")):
        if f.get("ev") == "open" and f.get("id") == a.finding:
            print(open(os.path.join(pack_dir(), f["file"]), encoding="utf-8").read())
            return 0
    print("no finding %s" % a.finding)
    return 1


def cmd_ledger(a):
    for x in read_jsonl(os.path.join(ov_dir(), "ledger.jsonl"))[-a.tail:]:
        print(json.dumps(x, ensure_ascii=False))
    return 0


def cmd_grade(a):
    t = now()
    if a.checkin:
        append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), {"v": 1, "t": iso(t), "by": "seat", "r": a.round, "graded": 0, "checkin": True})
        print("checked in for round %d" % a.round)
        return 0
    gs = read_jsonl(os.path.join(ov_dir(), "seat-grades.jsonl"))
    if a.twin_missed:
        g = {"id": "g%d" % (len(gs) + 1), "t": iso(t), "r": a.round, "row": None, "seat": "overseer-twin", "check": "T0",
             "grade": "STOPPED", "why": a.why or "the twin's ledger shows a gap"}
    else:
        if a.grade not in GRADES or a.row is None:
            print("refused: --row and --grade %s are required" % "|".join(GRADES))
            return 2
        rf = os.path.join(ov_dir(), "rounds", "r%06d.json" % a.round)
        rows = json.load(open(rf, encoding="utf-8")) if os.path.exists(rf) else []
        row = next((x for x in rows if x["row"] == a.row), None)
        if not row:
            print("refused: round %d has no row %d" % (a.round, a.row))
            return 1
        same = next((x for x in gs if x.get("r") == a.round and x.get("row") == a.row and x.get("grade") == a.grade), None)
        if same:      # the same row, the same grade: idempotent - no second finding, no new alert budget (codex r1 M4)
            print("already graded: round %d row %d is %s (%s) - nothing written" % (a.round, a.row, a.grade, same.get("id")))
            return 0
        g = {"id": "g%d" % (len(gs) + 1), "t": iso(t), "r": a.round, "row": a.row, "seat": row["seat"], "check": row["check"],
             "grade": a.grade, "why": (a.why or "")[:500]}
    append_jsonl(os.path.join(ov_dir(), "seat-grades.jsonl"), g)
    append_jsonl(os.path.join(ov_dir(), "ledger.jsonl"), {"v": 1, "t": iso(t), "by": "seat", "r": a.round, "graded": 1})
    print("graded: %s" % json.dumps(g, ensure_ascii=False))
    return 0


CFG = {}
SEAT_ON = True


def main(argv=None):
    global CFG, SEAT_ON
    ap = argparse.ArgumentParser(prog="javis_overseer.py", description="the overseer twin - watch only")
    sp = ap.add_subparsers(dest="verb", required=True)
    x = sp.add_parser("round")
    x.add_argument("--queue-file")
    x.add_argument("--plant")
    x = sp.add_parser("replay")
    x.add_argument("--from", dest="from_", required=True)
    x.add_argument("--to", required=True)
    x.add_argument("--tick", type=int)
    x.add_argument("--phase", type=int, default=0)
    x.add_argument("--queue-file")
    x.add_argument("--plant")
    x.add_argument("--no-seat", action="store_true")
    x = sp.add_parser("rows")
    x.add_argument("--round", type=int, required=True)
    x = sp.add_parser("show")
    x.add_argument("--finding", required=True)
    x = sp.add_parser("ledger")
    x.add_argument("--tail", type=int, default=20)
    x = sp.add_parser("grade")
    x.add_argument("--round", type=int, required=True)
    x.add_argument("--row", type=int)
    x.add_argument("--grade")
    x.add_argument("--why")
    x.add_argument("--checkin", action="store_true")
    x.add_argument("--twin-missed", action="store_true")
    a = ap.parse_args(argv)
    CFG = load_cfg()
    no_materialize()
    SEAT_ON = not getattr(a, "no_seat", False)
    fn = {"round": cmd_round, "replay": cmd_replay, "rows": cmd_rows, "show": cmd_show, "ledger": cmd_ledger, "grade": cmd_grade}[a.verb]
    try:
        return fn(a)
    except StateError as e:     # a refused state file (planted, or every append on Windows): said, rc 1, no traceback
        print("refused: state: %s" % e)
        return 1


if __name__ == "__main__":
    sys.exit(main())
