#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_home.py - the owner's work folder and the machine doctor of cys-javis (S1-HOME, stage-1 items 16 + 17).

The owner's words (order O-20261122T231511Z-0c779f76): all work of Jarvis is kept in ONE folder, Desktop/cysjavis; the
install makes it; every file on the computer is surveyed and what belongs there is REPORTED; the computer is optimised for
cys-javis and no function may be lowered by it. His standing rules bound this tool: iCloud sync is never changed and no change
of it is proposed (2026-09-30); the iCloud tree is never scanned in full (2026-10-27).
The ONE READING (head ruling 2026-11-25): the owner's order of Desktop/cysjavis is his consent for THAT folder only. Inside a
cloud root the product touches just that folder (each of its spellings) and the Desktop itself (its parent): one lstat of
each, one O_NOFOLLOW open of the found folder - ONCE PER PROCESS (cached), no recursion, no file inside it opened. Nothing
else in any cloud root is stat'ed, listed, followed, walked or measured.

  path                     the work folder every reader uses (makes nothing)
  ensure [--json]          first start: make the folder if it does not exist (ONE folder, never the Desktop, never a second
                           spelling, never a rename) and record it in <state>/home.json
  survey [--include R]... [--budget S] [--json]
                           report-only census of the home folder: names, sizes, dates, the dataless flag - never a file's
                           content; cloud-managed roots and volumes are listed by name, walked only when the owner names them
  doctor [--json] [--budget S] [--deep]
                           seven read-only machine items D-1..D-7 (never FAIL: WARN at most, SKIP when not measured);
                           --deep adds the slow probes (memory footprint by top, the seat scratch size by du)
  records [--json]         screen-record files per lane: size, days held, bytes per day (read-only)
  builds --root DIR [--budget S]
                           Rust build folders under DIR with size, last use and the exact `cargo clean` line (report-only)
  actions [--json]         the numbered list of actions; apply KEY --yes [...]; undo ID
Every action is applied ONE at a time, only on the owner's explicit yes (inside a seat: the owner's approval through
`cys feed push --wait`), with its undo and the results of the same checks before and after in
<state>/home (file optimise-ledger.jsonl); when the checks are worse after, the action is undone and that is recorded.
Exit codes: 0 done, 1 an action was undone after a worse check, 2 refused, 64 usage.
"""
import contextlib
import glob
import json
import os
import shutil
import sqlite3
import stat
import subprocess
import sys
import time
import unicodedata

OWNER_NAME = "cysjavis"          # the owner's spelling (RULING-S1-HOME-01 Q3)
LEGACY_NAMES = ("CYSjavis",)     # the spelling the product used before 0.15.2
RECORD = "home.json"
SF_DATALESS = 0x40000000         # darwin sys/stat.h: the content is in the cloud, not on this disk
CLOUD = ("icloud", "onedrive", "cloud-folder")
RULE_SYNC = "owner rule 2026-09-30: the product does not change iCloud sync and proposes no change of it"
RULE_TREE = "owner rule 2026-10-27: no full scan of the iCloud tree"
GIB = float(1 << 30)
# FIX 1 H1: the roots that are ALWAYS cloud, judged by their PLACE (a lexical test), never by reading a macOS setting - an
# unreadable setting must not open them. The same names and the same test as javis_safe_io (worker-4), so integration can
# swap one for the other.
CLOUD_ROOTS = ("Desktop", "Documents", os.path.join("Library", "Mobile Documents"), os.path.join("Library", "CloudStorage"))
LINK_HOPS = 40                   # links followed by the boundary's own check before it gives up (refuses)
RECORD_CAP = 64 * 1024           # FIX 1 H2: <state>/home.json is a few hundred bytes; anything past this is not read
RECALL_DEFAULT_DAYS = 30.0       # the daemon's own age prune (cysd recall.rs: CYS_RECALL_RETAIN_DAYS, default 30)


# ── small helpers ──────────────────────────────────────────────────────────────────────────────────────────────────────
def _env(env):
    return os.environ if env is None else env


def _home(env=None):
    e = _env(env)
    return (e.get("HOME") if env is not None else None) or os.path.expanduser("~")


def state_dir(env=None):
    """`CYS_STATE_DIR` first, else ~/.cys/state - the same contract as javis_lane.state_dir."""
    e = _env(env)
    return e.get("CYS_STATE_DIR") or os.path.join(_home(env), ".cys", "state")


def _now_iso(now=None):
    return time.strftime("%Y-%m-%dT%H:%M:%S%z", time.localtime(now if now is not None else time.time()))


def _stamp():
    t = time.time()
    return time.strftime("%Y%m%dT%H%M%S", time.gmtime(t)) + "-%06d" % int((t % 1) * 1e6)


def _fold(s):
    return unicodedata.normalize("NFC", s).casefold()


def _write_atomic(path, text, mode=0o644):
    """New content goes to a fresh file beside the target, then one rename - the target is never truncated in place."""
    d = os.path.dirname(path)
    os.makedirs(d, exist_ok=True)
    tmp = os.path.join(d, ".%s.%d.%s.tmp" % (os.path.basename(path), os.getpid(), _stamp()))
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, mode)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(text)
        os.replace(tmp, path)
    except BaseException:
        with contextlib.suppress(OSError):
            os.unlink(tmp)
        raise


def _write_new_private(path, text):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        fh.write(text)


def _append_line(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    with os.fdopen(fd, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(obj, ensure_ascii=False, sort_keys=True) + "\n")


def default_runner(argv, timeout=None):
    """Runs one command and returns (rc, text). (None, "absent") when the program is not there, (None, "timeout ...")
    when it ran past its time. Output is kept, never thrown away."""
    try:
        r = subprocess.run(list(argv), capture_output=True, text=True, errors="replace", timeout=timeout)
    except FileNotFoundError:
        return (None, "absent")
    except subprocess.TimeoutExpired:
        return (None, "timeout after %s s" % timeout)
    except OSError as e:
        return (None, "error %s" % e)
    return (r.returncode, r.stdout if r.stdout.strip() else r.stdout + r.stderr)


def _cys(env):
    return _env(env).get("CYS_BIN") or "cys"


# ── FIX 1 H1: the ONE cloud boundary ───────────────────────────────────────────────────────────────────────────────────
def _fold_names():
    return sys.platform == "darwin" or os.name == "nt"     # case-insensitive volumes by default


def is_cloud_path(path, home=None):
    """True if path is at or under one of CLOUD_ROOTS of home. Purely lexical: no file system call on path. The shape of
    javis_safe_io.is_cloud_path (worker-4), so integration can swap one for the other."""
    p = os.path.normpath(os.path.abspath(os.path.expanduser(path)))
    h = os.path.normpath(os.path.abspath(home or os.path.expanduser("~")))
    fold = _fold_names()
    if fold:
        p, h = p.casefold(), h.casefold()
    for name in CLOUD_ROOTS:
        root = os.path.join(h, name.casefold() if fold else name)
        if p == root or p.startswith(root + os.sep):
            return True
    return False


def _passwd_home():
    try:
        import pwd
        return pwd.getpwuid(os.getuid()).pw_dir
    except (ImportError, KeyError, AttributeError, OSError):
        return None


def _homes(home=None, env=None):
    """The homes whose cloud roots are protected: the one asked for, $HOME of env, this process's home and the account's own
    (passwd) home - a test rig or a seat with another HOME never unprotects the owner's real Desktop."""
    out = []
    for h in (home, _env(env).get("HOME") if env is not None else None, os.path.expanduser("~"), _passwd_home()):
        if h:
            h = os.path.normpath(os.path.abspath(h))
            if h not in out:
                out.append(h)
    return out


def _under(p, root):
    p, root = os.path.normpath(p), os.path.normpath(root)
    if _fold_names():
        p, root = p.casefold(), root.casefold()
    return p == root or p.startswith(root.rstrip(os.sep) + os.sep)


def _cloud_root(path, homes):
    """The cloud root (by place) that path is at or under, else None. Lexical: no file system call."""
    p = os.path.normpath(os.path.abspath(path))
    for h in homes:
        for name in CLOUD_ROOTS:
            r = os.path.join(h, name)
            if _under(p, r):
                return r
    return None


def _split(p):
    drive, rest = os.path.splitdrive(os.path.normpath(os.path.abspath(p)))
    return drive + os.sep, [c for c in rest.split(os.sep) if c]


def cloud_boundary(path, home=None, allow=(), env=None):
    """THE boundary every entry point passes before it touches a path - the survey, builds, the doctor, the resolver's links,
    the actions' files (owner rules 2026-09-30 and 2026-10-27). None = the path may be touched; else the reason it may not.
      1. lexical, before any file system call: at or under a cloud root of a protected home (Desktop, Documents,
         Library/Mobile Documents, Library/CloudStorage) is refused - whatever a macOS setting says or fails to say;
      2. then component by component from the top, lstat only: a link's target (readlink, joined to its folder) is tested
         the same way BEFORE anything follows it; an evicted (dataless) component is refused.
    allow = cloud roots (or folders in them) the owner said yes to by name - the survey's --include; nothing else opens one."""
    homes = _homes(home, env)
    allowed = [os.path.normpath(os.path.abspath(a)) for a in allow or ()]

    def lexical(q):
        r = _cloud_root(q, homes)
        if r and not any(_under(q, a) for a in allowed):
            return "inside the cloud root %s - a cloud root by its place, never opened without the owner's yes (%s)" % (
                r, RULE_TREE)
        return None
    p = os.path.normpath(os.path.abspath(path))
    why = lexical(p)
    if why:
        return why
    cur, todo = _split(p)
    i, hops = 0, 0
    while i < len(todo):
        nxt = os.path.join(cur, todo[i])
        try:
            st = os.lstat(nxt)
        except OSError:
            return None                     # absent from here on: nothing below can be followed; the lexical test stands
        if _is_dataless(st):
            return "in the cloud, not on this disk (dataless): %s - never opened" % nxt
        if stat.S_ISLNK(st.st_mode):
            hops += 1
            if hops > LINK_HOPS:
                return "more than %d links on the way to %s - not followed" % (LINK_HOPS, p)
            try:
                tgt = os.readlink(nxt)
            except OSError as e:
                return "a link that cannot be read (%s): %s" % (e.strerror, nxt)
            newp = os.path.normpath(os.path.join(cur, tgt, *todo[i + 1:]))
            why = lexical(newp)
            if why:
                return "a link (%s -> %s) leads %s" % (nxt, tgt, why)
            cur, todo = _split(newp)
            i = 0
            continue
        cur = nxt
        i += 1
    return None


# ── B1: the work folder ────────────────────────────────────────────────────────────────────────────────────────────────
def desktop_dir(home=None, platform=None):
    """The Desktop the OS gives this user. Windows: the Known Folder (OneDrive may redirect it - not measured on Windows);
    Linux: XDG_DESKTOP_DIR from ~/.config/user-dirs.dirs; else <home>/Desktop."""
    platform = platform or sys.platform
    home = home or os.path.expanduser("~")
    if platform == "win32" and sys.platform == "win32":
        with contextlib.suppress(Exception):
            import ctypes
            from ctypes import wintypes

            class GUID(ctypes.Structure):
                _fields_ = [("a", wintypes.DWORD), ("b", wintypes.WORD), ("c", wintypes.WORD), ("d", ctypes.c_ubyte * 8)]
            desk = GUID(0xB4BFCC3A, 0xDB2C, 0x424C, (ctypes.c_ubyte * 8)(0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41))
            out = ctypes.c_wchar_p()
            if ctypes.windll.shell32.SHGetKnownFolderPath(ctypes.byref(desk), 0, None, ctypes.byref(out)) == 0:
                path = out.value
                ctypes.windll.ole32.CoTaskMemFree(out)
                if path:
                    return path
    if platform.startswith("linux"):
        with contextlib.suppress(OSError, UnicodeError):
            with open(os.path.join(home, ".config", "user-dirs.dirs"), encoding="utf-8") as fh:
                for line in fh:
                    line = line.strip()
                    if line.startswith("XDG_DESKTOP_DIR="):
                        v = line.split("=", 1)[1].strip().strip('"').replace("$HOME", home)
                        if os.path.isabs(v):
                            return v
    return os.path.join(home, "Desktop")


def _read_record(state):
    """FIX 1 H2: <state>/home.json is read on every start path (preflight import, grill, the HUD bridge, cys init-pack), so
    it is read as a REGULAR FILE ONLY: lstat first (a FIFO, socket, device, link or evicted file is refused before any
    open), opened without blocking and without following a link, checked by fstat to be the same regular file, at most
    RECORD_CAP bytes. Any failure is None - "no record" - and the start goes on."""
    p = os.path.join(state, RECORD)
    try:
        lst = os.lstat(p)
        if not stat.S_ISREG(lst.st_mode) or _is_dataless(lst) or lst.st_size > RECORD_CAP:
            return None
        flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
        fd = os.open(p, flags)
        try:
            fst = os.fstat(fd)
            if not stat.S_ISREG(fst.st_mode) or (fst.st_dev, fst.st_ino) != (lst.st_dev, lst.st_ino):
                return None
            data = b""
            while len(data) <= RECORD_CAP:
                chunk = os.read(fd, RECORD_CAP + 1 - len(data))
                if not chunk:
                    break
                data += chunk
        finally:
            os.close(fd)
        if len(data) > RECORD_CAP:
            return None
        d = json.loads(data.decode("utf-8"))
    except (OSError, ValueError, UnicodeError):
        return None
    if isinstance(d, dict) and isinstance(d.get("path"), str) and os.path.isabs(d["path"]):
        return d
    return None


# Head ruling 2026-11-25 (the ONE READING, approved): inside a cloud root the product touches only the folder the owner named
# (each spelling) and the Desktop itself (its parent - to refuse an evicted Desktop and to tell no-desktop): one lstat of
# each, a readlink of a link at the owner's place, one O_NOFOLLOW open of the found folder - each AT MOST ONCE PER PROCESS.
# Every later question in the same process is answered from these tables; nothing inside the folder is opened, listed or
# walked. A folder the product itself makes is forgotten (its cached "absent" is void).
_LSTAT = {}      # normpath -> os.stat_result or the OSError
_READLINK = {}   # normpath -> link text or the OSError
_STORED = {}     # (platform, normpath) -> the kernel's spelling (or None) from the ONE open


def _once(table, p, fn):
    k = os.path.normpath(p)
    if k not in table:
        try:
            table[k] = fn(k)
        except OSError as ex:
            table[k] = ex
    v = table[k]
    if isinstance(v, OSError):
        raise v
    return v


def _lstat_once(p):
    return _once(_LSTAT, p, os.lstat)


def _readlink_once(p):
    return _once(_READLINK, p, os.readlink)


def _forget(p):
    k = os.path.normpath(p)
    _LSTAT.pop(k, None)
    _READLINK.pop(k, None)
    for key in [x for x in _STORED if x[1] == k]:
        del _STORED[key]


def _reset_probes():
    """A fresh process (tests)."""
    _LSTAT.clear()
    _READLINK.clear()
    _STORED.clear()


def _is_dir_once(d):
    """The Desktop itself: one lstat per process; a linked Desktop is followed once to its target."""
    try:
        st = _lstat_once(d)
        if stat.S_ISLNK(st.st_mode):
            return os.path.isdir(os.path.normpath(os.path.join(os.path.dirname(d), _readlink_once(d))))
    except OSError:
        return False
    return stat.S_ISDIR(st.st_mode)


def _follow_once(p):
    """Identity of an existing path, links followed. A path this process already probed, or one inside a cloud root, is
    answered from the tables above (one lstat, one readlink); any other path by a plain stat."""
    if os.path.normpath(p) not in _LSTAT and not is_cloud_path(p):
        return os.stat(p)
    st = _lstat_once(p)
    if stat.S_ISLNK(st.st_mode):
        return os.stat(os.path.normpath(os.path.join(os.path.dirname(os.path.normpath(p)), _readlink_once(p))))
    return st


def _usable_record_path(p, desktop, homes):
    """FIX 1 H2 (gemini r1 major 4 (2)): a recorded path is used only when it can BE a work folder - not /, not a home, not
    the Desktop itself, not an existing non-folder (a regular file, a link: never followed here); inside a cloud root only
    the folder the owner named. Absent is allowed (readers do not stat it)."""
    p = os.path.normpath(p)
    if p == _split(p)[0] or any(_under(p, h) and _under(h, p) for h in homes) or (_under(p, desktop) and _under(desktop, p)):
        return False
    if _cloud_root(p, homes) and not (_under(os.path.dirname(p), desktop) and _under(desktop, os.path.dirname(p))
                                      and _fold(os.path.basename(p)) in {_fold(n) for n in (OWNER_NAME,) + LEGACY_NAMES}):
        return False
    try:
        st = _lstat_once(p)
    except OSError:
        return True
    return stat.S_ISDIR(st.st_mode) and not _is_dataless(st)


def _owner_folder(p, homes):
    """The ONE place inside a cloud root the product touches on its own: the folder the owner named (Desktop/cysjavis or the
    old spelling - his order of 2026-11-22, RULING-S1-HOME-01 Q3). lstat only - never listed, never opened here. A link
    counts only when its target, checked by cloud_boundary BEFORE anything follows it, lies outside every cloud root.
    Returns "dir", "link-ok", "link-refused" (into a cloud root, or not a folder there), "other" (a file ...) or "absent"."""
    try:
        st = _lstat_once(p)
    except OSError:
        return "absent"
    if stat.S_ISDIR(st.st_mode):
        return "dir"
    if stat.S_ISLNK(st.st_mode):
        try:
            tgt = os.path.normpath(os.path.join(os.path.dirname(p), _readlink_once(p)))
        except OSError:
            return "link-refused"
        if cloud_boundary(tgt, home=homes[0] if homes else None) is not None or _cloud_root(tgt, homes):
            return "link-refused"
        return "link-ok" if os.path.isdir(tgt) else "other"
    return "other"


def resolve(env=None, desktop=None, state=None, home=None, platform=None):
    """(path, source) - the work folder every reader uses. Makes nothing, writes nothing, opens and lists nothing:
    CYS_ROOT, else the recorded path, else the first existing of <Desktop>/cysjavis and the old spelling (one stat each),
    else <Desktop>/cysjavis."""
    e = _env(env)
    v = os.path.expanduser((e.get("CYS_ROOT") or "").strip())
    if v and os.path.isabs(v):
        return (v, "env:CYS_ROOT")
    h = home or _home(env)
    d = desktop or desktop_dir(h, platform)
    homes = _homes(h, env)
    rec = _read_record(state or state_dir(env))
    if rec and _usable_record_path(rec["path"], d, homes):
        return (rec["path"], "recorded")
    for name in (OWNER_NAME,) + LEGACY_NAMES:
        p = os.path.join(d, name)
        if _owner_folder(p, homes) in ("dir", "link-ok"):
            return (p, "found")
    return (os.path.join(d, OWNER_NAME), "default")


def work_folder(env=None):
    return resolve(env=env)[0]


_F_GETPATH_DARWIN = 50


def _fgetpath(path):
    """darwin: the path the kernel stores for an open directory (its real spelling). None when not available."""
    try:
        import fcntl
    except ImportError:
        return None
    try:   # FIX 1 H1: never through a link (O_NOFOLLOW) - the caller has refused links and evicted folders by lstat
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_DIRECTORY", 0) | getattr(os, "O_NOFOLLOW", 0) |
                     getattr(os, "O_CLOEXEC", 0))
    except (OSError, ValueError):
        return None
    try:
        buf = fcntl.fcntl(fd, _F_GETPATH_DARWIN, b"\0" * 1024)
        return os.fsdecode(buf.split(b"\0", 1)[0]) or None
    except (OSError, ValueError, OverflowError, UnicodeError):
        return None
    finally:
        with contextlib.suppress(OSError):
            os.close(fd)


def _stored_name(path, platform):
    """The last component of an existing folder as it is stored on disk (on this Mac `cysjavis` is stored as `CYSjavis`).
    Only a spelling of the SAME name is taken (case / Unicode form). FIX 1 H1: the folder's parent (the Desktop - a cloud
    root) is NEVER listed; a link is never followed (it keeps the name asked for); an evicted folder or parent is never
    opened. Where the kernel cannot give the stored spelling, the name asked for is kept - both name the same folder."""
    base = os.path.basename(path)
    got = None
    try:
        st = _lstat_once(path)
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISDIR(st.st_mode) or _is_dataless(st) or \
                _is_dataless(_lstat_once(os.path.dirname(os.path.normpath(path)))):
            return base  # a link, or an evicted folder (or parent): never opened - lane rule: no dataless open
    except OSError:
        return base
    key = (platform, os.path.normpath(path))
    if key not in _STORED:              # the ONE open of the found folder in this process (head ruling 2026-11-25)
        if platform == "darwin":
            _STORED[key] = _fgetpath(path)
        elif platform == "win32":
            _STORED[key] = os.path.realpath(path)  # not a link (refused above), so no other folder's spelling comes back
        else:
            _STORED[key] = None
    got = _STORED[key]
    if got and _fold(os.path.basename(got)) == _fold(base):
        return os.path.basename(got)
    return base


def same_folder(a, b, platform=None):
    """Identity, never text: two existing paths are the same folder when they are the same file (case, links, `.`, a
    trailing separator do not matter); an existing and an absent path differ; two absent paths compare by their normalised
    text (case folded on the platforms whose default volume ignores case)."""
    platform = platform or sys.platform
    na, nb = os.path.abspath(os.path.expanduser(a)), os.path.abspath(os.path.expanduser(b))
    ids = []
    for p in (na, nb):     # a cloud path (the owner's folder) from the per-process tables - never stat'ed twice
        try:
            s = _follow_once(p)
            ids.append((s.st_dev, s.st_ino))
        except (OSError, ValueError):
            ids.append(None)
    if ids[0] is not None and ids[1] is not None:
        return ids[0] == ids[1]
    if (ids[0] is None) != (ids[1] is None):
        return False
    fa, fb = unicodedata.normalize("NFC", na), unicodedata.normalize("NFC", nb)
    if platform in ("darwin", "win32"):
        fa, fb = fa.casefold(), fb.casefold()
    return fa == fb


def cloud_state(path, runner=None, home=None, platform=None, env=None):
    """OBSERVATION ONLY (owner rule 2026-09-30): is this folder synced by a cloud service? Reads one setting; changes none."""
    platform = platform or sys.platform
    runner = runner or default_runner
    if not path:
        return {"verdict": "not-checked", "why": "no folder"}
    home = home or _home(env)
    rel = os.path.relpath(os.path.abspath(path), home)
    first = rel.split(os.sep)[0] if not rel.startswith("..") else None
    if platform == "darwin":
        if rel.startswith(os.path.join("Library", "Mobile Documents")):
            return {"verdict": "icloud", "why": "inside iCloud Drive (Library/Mobile Documents)"}
        if rel.startswith(os.path.join("Library", "CloudStorage")):
            return {"verdict": "cloud-folder", "why": "inside a File Provider cloud folder (Library/CloudStorage)"}
        key = {"Desktop": "FXICloudDriveDesktop", "Documents": "FXICloudDriveDocuments"}.get(first or "")
        if not key:
            return {"verdict": "none", "why": "not under Desktop, Documents or a cloud folder"}
        rc, out = runner(["defaults", "read", "com.apple.finder", key], timeout=5)
        if rc == 0 and out.strip() == "1":
            return {"verdict": "icloud", "why": "Desktop & Documents are in iCloud Drive (com.apple.finder %s = 1)" % key}
        if rc == 0 and out.strip() == "0":
            return {"verdict": "none", "why": "com.apple.finder %s = 0" % key}
        if rc == 1 and "does not exist" in out:
            return {"verdict": "none", "why": "com.apple.finder %s is not set" % key}
        return {"verdict": "not-checked", "why": "defaults read gave %s: %s" % (rc, out.strip()[:80])}
    if platform == "win32":
        e = _env(env)
        for var in ("OneDrive", "OneDriveConsumer", "OneDriveCommercial"):
            root = e.get(var)
            if root and os.path.normcase(os.path.abspath(path)).startswith(os.path.normcase(os.path.abspath(root))):
                return {"verdict": "onedrive", "why": "inside %%%s%% (not measured on a Windows machine)" % var}
        return {"verdict": "none", "why": "not inside a OneDrive folder (not measured on a Windows machine)"}
    return {"verdict": "not-checked", "why": "no cloud check on %s" % platform}


def ensure(env=None, desktop=None, state=None, home=None, platform=None, runner=None, now=None):
    """First start. Makes at most ONE folder - <Desktop>/cysjavis - and only when no folder of that name exists in any
    spelling; never the Desktop itself, never a rename; records the result in <state>/home.json and returns it."""
    e = _env(env)
    platform = platform or sys.platform
    st = state or state_dir(env)
    prev = _read_record(st)
    rec = {"v": 1, "name_asked": OWNER_NAME, "time": _now_iso(now), "platform": platform}
    h = home or _home(env)
    d = desktop or desktop_dir(h, platform)
    homes = _homes(h, env)
    v = os.path.expanduser((e.get("CYS_ROOT") or "").strip())
    if v and os.path.isabs(v):
        rec.update(path=v, state="override", source="env:CYS_ROOT", created_by_product=False)
    elif not _is_dir_once(d):
        rec.update(path=None, state="no-desktop", source="none", created_by_product=False, desktop=d)
    else:
        names = (OWNER_NAME,) + LEGACY_NAMES
        kinds = {n: _owner_folder(os.path.join(d, n), homes) for n in names}
        found = [n for n in names if kinds[n] in ("dir", "link-ok")]
        if found:
            def ident(n):   # dev/ino by lstat; a checked link (link-ok) by its target - never anything else followed
                p = os.path.join(d, n)
                s = _follow_once(p) if kinds[n] == "link-ok" else _lstat_once(p)
                return (s.st_dev, s.st_ino)
            first = os.path.join(d, found[0])
            others = []
            for n in found[1:]:
                with contextlib.suppress(OSError):
                    if ident(n) != ident(found[0]):
                        others.append(n)
            path = os.path.join(d, _stored_name(first, platform))
            made_before = bool(prev and prev.get("created_by_product") and _usable_record_path(prev["path"], d, homes)
                               and same_folder(prev["path"], path, platform))
            rec.update(path=path, state="exists", source="found", created_by_product=made_before)
            if others:
                rec.update(two_spellings=True, other_spellings=others)
        else:
            target = os.path.join(d, OWNER_NAME)
            if kinds[OWNER_NAME] == "link-refused":
                rec.update(path=None, state="blocked-by-link", source="none", created_by_product=False,
                           error="%s is a link into a cloud root (or to no folder); it is not followed and left "
                                 "untouched - %s" % (target, RULE_TREE))
            elif kinds[OWNER_NAME] != "absent":
                rec.update(path=None, state="blocked-by-file", source="none", created_by_product=False,
                           error="%s exists and is not a folder; it is left untouched" % target)
            else:
                try:
                    os.mkdir(target, 0o755)
                    for n in names:     # the cached "absent" is void: the product made it (any spelling may name it now)
                        _forget(os.path.join(d, n))
                    rec.update(path=target, state="made", source="made", created_by_product=True)
                except OSError as ex:
                    rec.update(path=None, state="not-made", source="none", created_by_product=False, error=str(ex))
    rec["cloud"] = cloud_state(rec["path"], runner=runner, home=home or _home(env), platform=platform, env=env)
    _write_atomic(os.path.join(st, RECORD), json.dumps(rec, ensure_ascii=False, indent=1, sort_keys=True) + "\n")
    return rec


# ── B3: the survey ─────────────────────────────────────────────────────────────────────────────────────────────────────
KINDS = {}
for _kind, _exts in (
        ("documents", ".doc .docx .hwp .hwpx .odt .rtf .pages"),
        ("papers and books", ".pdf .epub .mobi .djvu"),
        ("slides", ".ppt .pptx .key .odp"),
        ("sheets", ".xls .xlsx .csv .tsv .numbers .ods"),
        ("images", ".png .jpg .jpeg .heic .gif .tif .tiff .webp .svg .psd .ai"),
        ("notes", ".md .txt .org")):
    for _x in _exts.split():
        KINDS[_x] = _kind
KIND_ORDER = ["documents", "papers and books", "slides", "sheets", "images", "notes", "code projects"]
SKIP_TOP = {"Library": "system and app data", "AppData": "system and app data", "Applications": "applications"}
SKIP_DIRS = {"node_modules", "__pycache__", ".venv", "venv", "site-packages", ".tox", "Pods", "DerivedData"}


def _is_dataless(st):
    return bool(getattr(st, "st_flags", 0) & SF_DATALESS)


def _row(kind, path, st, home, top, now):
    shown = "~" + path[len(home):] if path == home or path.startswith(home + os.sep) else path
    days = max(0, int((now - st.st_mtime) // 86400))
    return {"kind": kind, "path": shown, "size": None if kind == "code projects" else st.st_size,
            "mtime": st.st_mtime, "date": time.strftime("%Y-%m-%d", time.localtime(st.st_mtime)),
            "dataless": _is_dataless(st),
            "why": "%s; under %s; changed %d days ago" % (kind, top, days)}


def _walk(root, label, home, budget, work_ident, now, out, skipped, homes=(), allowed=()):
    """One root under ONE time budget. lstat only; never follows a link; never opens a file. FIX 1 H1: an evicted (dataless)
    folder is recorded and NOT listed - nothing inside it is probed; a cloud root met on the way (by its place) is not
    entered unless the owner said yes to it. Returns its status line."""
    t0 = time.monotonic()
    n = 0
    stack = [root]
    while stack:
        d = stack.pop()
        if time.monotonic() - t0 >= budget:
            return "CUT at %.0f s (partial: %d entries seen)" % (budget, n)
        try:
            it = os.scandir(d)
        except OSError as e:
            skipped.append({"name": d, "reason": "unreadable: %s" % e.strerror})
            continue
        with it:
            for ent in it:
                n += 1
                if n % 200 == 0 and time.monotonic() - t0 >= budget:
                    return "CUT at %.0f s (partial: %d entries seen)" % (budget, n)
                if ent.name.startswith("."):
                    continue
                try:
                    st = ent.stat(follow_symlinks=False)
                except OSError:
                    continue
                if stat.S_ISLNK(st.st_mode):
                    continue
                if stat.S_ISDIR(st.st_mode):
                    if _is_dataless(st):
                        skipped.append({"name": ent.path, "reason": "in the cloud, not on this disk (dataless) - not "
                                                                    "listed; nothing inside it is looked at"})
                        continue
                    if _cloud_root(ent.path, homes) and not any(_under(ent.path, a) for a in allowed):
                        skipped.append({"name": ent.path, "reason": "cloud-managed (by its place) - %s" % RULE_TREE})
                        continue
                    if ent.name in SKIP_DIRS or os.path.lexists(os.path.join(ent.path, "CACHEDIR.TAG")):
                        continue
                    if work_ident and (st.st_dev, st.st_ino) == work_ident:
                        skipped.append({"name": ent.path, "reason": "the work folder itself"})
                        continue
                    if os.path.lexists(os.path.join(ent.path, ".git")):
                        out["rows"].append(_row("code projects", ent.path, st, home, label, now))
                        continue
                    stack.append(ent.path)
                elif stat.S_ISREG(st.st_mode):
                    kind = KINDS.get(os.path.splitext(ent.name)[1].lower())
                    if kind:
                        out["rows"].append(_row(kind, ent.path, st, home, label, now))
                    else:
                        out["other_files"] += 1
                        out["other_bytes"] += st.st_size
    return "surveyed"


def survey(home, out_dir=None, include=(), budget=60.0, cloud=None, volumes_root=None, work_folder=None, now=None,
           platform=None, runner=None, env=None):
    """Report-only census (D2, D7). Roots: the entries of the home folder, each under its own time budget. Never: hidden
    folders, system and app data, the work folder, caches, links; cloud-managed roots only when named in include (owner
    rule 2026-10-27); volumes are listed by name and size and walked only when named in include."""
    platform = platform or sys.platform
    now = now if now is not None else time.time()
    home = os.path.abspath(home)
    include = list(include or ())
    # FIX 1 H1: protection is by PLACE, never by a setting: `cloud` (an observation, e.g. from cloud_state) only names the
    # service in the reason line; Desktop, Documents and the cloud folders under Library are skipped whatever it says.
    cloud = dict(cloud or {})
    homes = _homes(home, env)
    allowed = []
    for inc in include:
        q = os.path.normpath(inc if os.path.isabs(inc) else os.path.join(home, inc))
        if _cloud_root(q, homes):
            allowed.append(q)               # the owner's yes, by name, for that root (RULING-S1-HOME-02 item 3)
    if volumes_root is None and platform == "darwin":
        volumes_root = "/Volumes"
    wf = work_folder or resolve(env=env, home=home, platform=platform)[0]
    work_ident = None
    if cloud_boundary(wf, home=home, allow=allowed, env=env) is None:
        with contextlib.suppress(OSError):
            wst = os.lstat(wf)
            if stat.S_ISDIR(wst.st_mode):
                work_ident = (wst.st_dev, wst.st_ino)
    out = {"rows": [], "other_files": 0, "other_bytes": 0}
    skipped, roots, volumes = [], [], []
    for name in sorted(os.listdir(home)):
        p = os.path.join(home, name)
        if (_cloud_root(p, homes) or name.startswith("OneDrive")) and not any(_under(p, a) for a in allowed):
            skipped.append({"name": name, "reason": "cloud-managed (%s) - %s; walked only on the owner's yes: "
                            "--include %s" % (cloud.get(name) or "always, by its place - never by a setting",
                                              RULE_TREE, name)})
            continue                        # decided before any lstat of it
        try:
            st = os.lstat(p)
        except OSError:
            continue
        if name.startswith("."):
            skipped.append({"name": name, "reason": "hidden (settings and app data)"})
        elif name in SKIP_TOP:
            skipped.append({"name": name, "reason": SKIP_TOP[name]})
        elif stat.S_ISLNK(st.st_mode):
            skipped.append({"name": name, "reason": "a link (not followed)"})
        elif stat.S_ISREG(st.st_mode):
            kind = KINDS.get(os.path.splitext(name)[1].lower())
            if kind:
                out["rows"].append(_row(kind, p, st, home, "~", now))
            else:
                out["other_files"] += 1
                out["other_bytes"] += st.st_size
        elif not stat.S_ISDIR(st.st_mode):
            continue
        elif _is_dataless(st):
            skipped.append({"name": name, "reason": "in the cloud, not on this disk (dataless) - not listed"})
        elif work_ident and (st.st_dev, st.st_ino) == work_ident:
            skipped.append({"name": name, "reason": "the work folder itself"})
        elif os.path.lexists(os.path.join(p, ".git")):
            out["rows"].append(_row("code projects", p, st, home, name, now))
        else:
            before = len(out["rows"])
            t = time.monotonic()
            status = _walk(p, name, home, budget, work_ident, now, out, skipped, homes, allowed)
            roots.append({"name": name, "status": status, "rows": len(out["rows"]) - before,
                          "seconds": round(time.monotonic() - t, 2)})
    if volumes_root and os.path.isdir(volumes_root):
        for name in sorted(os.listdir(volumes_root)):
            vp = os.path.join(volumes_root, name)
            if os.path.islink(vp) or not os.path.isdir(vp):
                continue
            v = {"name": name, "path": vp, "walked": False}
            with contextlib.suppress(OSError):
                u = shutil.disk_usage(vp)
                v.update(total_bytes=u.total, used_bytes=u.used)
            if vp in include:
                why = cloud_boundary(vp, home=home, allow=allowed, env=env)
                if why:
                    skipped.append({"name": vp, "reason": "not walked: %s" % why})
                else:
                    v["walked"] = True
                    before = len(out["rows"])
                    status = _walk(vp, vp, home, budget, work_ident, now, out, skipped, homes, allowed)
                    roots.append({"name": vp, "status": status, "rows": len(out["rows"]) - before})
            volumes.append(v)
    for extra in include:
        if not os.path.isabs(extra) or any(v["path"] == extra for v in volumes) or _under(extra, home):
            continue
        why = cloud_boundary(extra, home=home, allow=allowed, env=env)   # FIX 1 H1: links tested BEFORE following
        if why:
            skipped.append({"name": extra, "reason": "not walked: %s" % why})
        elif os.path.isdir(extra):
            before = len(out["rows"])
            status = _walk(extra, extra, home, budget, work_ident, now, out, skipped, homes, allowed)
            roots.append({"name": extra, "status": status, "rows": len(out["rows"]) - before})
    rank = {k: i for i, k in enumerate(KIND_ORDER)}
    rows = sorted(out["rows"], key=lambda r: (rank.get(r["kind"], 99), -r["mtime"], r["path"]))
    for i, r in enumerate(rows, 1):
        r["n"] = i
    totals = {}
    for r in rows:
        t = totals.setdefault(r["kind"], {"rows": 0, "bytes": 0})
        t["rows"] += 1
        t["bytes"] += r["size"] or 0
    res = {"v": 1, "time": _now_iso(now), "home": home, "rows": rows, "totals": totals, "not_surveyed": skipped,
           "roots": roots, "volumes": volumes, "other_files": out["other_files"], "other_bytes": out["other_bytes"],
           "partial": any(r["status"].startswith("CUT") for r in roots), "budget_per_root": budget,
           "rules": [RULE_TREE, "names, sizes and dates only - no file is opened; nothing leaves this machine"]}
    out_dir = out_dir or os.path.join(state_dir(env), "home")
    os.makedirs(out_dir, mode=0o700, exist_ok=True)
    base = os.path.join(out_dir, "survey-" + _stamp())
    res["json_path"], res["md_path"] = base + ".json", base + ".md"
    _write_new_private(res["json_path"], json.dumps(res, ensure_ascii=False, indent=1) + "\n")
    _write_new_private(res["md_path"], _survey_md(res))
    return res


def _gib(b):
    return "%.2f GiB" % (b / GIB) if b >= GIB / 10 else "%.1f MiB" % (b / float(1 << 20))


def _survey_md(s, per_kind=100):
    out = ["# Files that may belong in the work folder (report only - nothing was moved, opened or sent)", "",
           "Measured %s over %s. Answer with numbers; moving a file is the owner's act." % (s["time"], s["home"]), ""]
    for kind in KIND_ORDER:
        rows = [r for r in s["rows"] if r["kind"] == kind]
        if not rows:
            continue
        t = s["totals"][kind]
        out.append("## %s - %d rows, %s" % (kind, t["rows"], _gib(t["bytes"])))
        for r in rows[:per_kind]:
            out.append("%d. %s - %s - %s%s - %s" % (r["n"], r["path"], "-" if r["size"] is None else _gib(r["size"]),
                                                    r["date"], " (in the cloud, not on this disk)" if r["dataless"] else "",
                                                    r["why"]))
        if len(rows) > per_kind:
            out.append("(%d more rows in the JSON file)" % (len(rows) - per_kind))
        out.append("")
    out.append("## Not surveyed")
    for x in s["not_surveyed"]:
        out.append("- %s: %s" % (x["name"], x["reason"]))
    out.append("")
    out.append("## Roots")
    for r in s["roots"]:
        out.append("- %s: %s, %d rows" % (r["name"], r["status"], r["rows"]))
    if s["volumes"]:
        out.append("")
        out.append("## Volumes (listed by name and size; walked only on the owner's yes: --include <path>)")
        for v in s["volumes"]:
            out.append("- %s: %s used of %s%s" % (v["name"], _gib(v.get("used_bytes", 0)), _gib(v.get("total_bytes", 0)),
                                                   ", walked" if v["walked"] else ""))
    out.append("")
    out.append("Other files (no listed kind): %d, %s." % (s["other_files"], _gib(s["other_bytes"])))
    return "\n".join(out) + "\n"


def survey_screen_line(s):
    kinds = ", ".join("%s %d" % (k, s["totals"][k]["rows"]) for k in KIND_ORDER if k in s["totals"])
    cloud = [x["name"] for x in s["not_surveyed"] if x["reason"].startswith("cloud-managed")]
    return ("survey: %d rows (%s); not surveyed %d%s; volumes %d; %s -> %s" % (
        len(s["rows"]), kinds or "none", len(s["not_surveyed"]),
        " (cloud-managed: %s)" % ", ".join(cloud) if cloud else "", len(s["volumes"]),
        "PARTIAL (a root ran past its budget)" if s["partial"] else "complete", s["md_path"]))


# ── B4: the doctor ─────────────────────────────────────────────────────────────────────────────────────────────────────
def _item(iid, name, status, detail, action="", values=None):
    return {"id": iid, "name": name, "status": status, "detail": detail, "action": action, "values": values or {}}


def _lane_records(home, platform):
    """Every lane's screen-record file (stat only)."""
    if platform == "win32":
        return []
    return sorted(glob.glob(os.path.join(home, ".local", "state", "cys*", "transcripts.db")))


def _du(runner, path, timeout):
    rc, out = runner(["du", "-sk", "-x", path], timeout=timeout)
    if rc in (0, 1) and out.split() and out.split()[0].isdigit():
        return int(out.split()[0]) * 1024
    return None


def _d1(c, left):
    try:
        u = shutil.disk_usage(c["home"])
    except OSError as e:
        return _item("D-1", "disk", "SKIP", "not measured: %s" % e)
    dbs = _lane_records(c["home"], c["platform"])
    sizes = []
    for p in dbs:
        with contextlib.suppress(OSError):
            sizes.append((os.stat(p).st_size, os.path.basename(os.path.dirname(p))))
    rec = sum(s for s, _ in sizes)
    parts = ["free %s of %s (%.0f %%)" % (_gib(u.free), _gib(u.total), 100.0 * u.free / u.total if u.total else 0)]
    if sizes:
        big = max(sizes)
        parts.append("screen records %s in %d lanes (largest %s %s)" % (_gib(rec), len(sizes), big[1], _gib(big[0])))
    else:
        parts.append("screen records: none found")
    vals = {"free_bytes": u.free, "total_bytes": u.total, "records_bytes": rec, "lanes": len(sizes)}
    scratch = os.path.join(c["home"], ".cys", "state")
    # A walk of the seat scratch takes tens of seconds on a loaded machine (measured 24.7 s, m/probe-times.txt):
    # only with --deep, never in the plain doctor.
    if c.get("deep") and c["platform"] != "win32":
        why = cloud_boundary(scratch, home=c["home"], env=c["env"])     # FIX 1 H1: no du of anything in a cloud root
        if why:
            parts.append("seat scratch not measured: %s" % why)
        elif os.path.isdir(scratch):
            b = _du(c["runner"], scratch, max(0.5, left - 1))
            parts.append("seat scratch ~/.cys/state %s" % (_gib(b) if b is not None else "not measured (time budget)"))
            vals["scratch_bytes"] = b
    low = u.free < 0.10 * u.total or u.free < 20 * GIB
    return _item("D-1", "disk", "WARN" if low else "OK", "; ".join(parts),
                 "free space is low: `javis_home.py records` shows the days each lane keeps (A2 caps them - the owner's "
                 "choice); `javis_home.py builds --root <folder>` lists build folders" if low else "", vals)


def _num(s):
    s = s.strip().rstrip("+-")
    mult = {"K": 1 << 10, "M": 1 << 20, "G": 1 << 30, "T": 1 << 40, "B": 1}
    try:
        if s and s[-1].upper() in mult:
            return float(s[:-1]) * mult[s[-1].upper()]
        return float(s)
    except ValueError:
        return None


def _d2(c, left):
    if c["platform"] != "darwin":
        if c["platform"].startswith("linux"):
            return _d2_linux(c)
        return _item("D-2", "memory", "SKIP", "not measured on %s" % c["platform"])
    rc, out = c["runner"](["sysctl", "-n", "vm.swapusage"], timeout=min(left, 5))
    if rc != 0:
        return _item("D-2", "memory", "SKIP", "not measured: sysctl vm.swapusage gave %s" % out.strip()[:60])
    f = {}
    toks = out.replace("=", " = ").split()
    for i, t in enumerate(toks):
        if t in ("total", "used", "free") and i + 2 < len(toks):
            f[t] = _num(toks[i + 2])
    total, used = f.get("total") or 0, f.get("used") or 0
    pct = 100.0 * used / total if total else 0.0
    rc2, lvl = c["runner"](["sysctl", "-n", "kern.memorystatus_level"], timeout=min(left, 5))
    level = int(lvl.strip()) if rc2 == 0 and lvl.strip().isdigit() else None
    holders, kind = [], "resident"
    if c.get("deep"):
        # `top` gives the memory FOOTPRINT (compressed and swapped pages included) but takes ~12 s on a loaded machine
        # (m/probe-times.txt): only with --deep.
        kind = "footprint"
        rc3, top = c["runner"](["top", "-l", "1", "-o", "mem", "-n", "3", "-stats", "pid,command,mem"],
                               timeout=max(0.5, left))
        if rc3 == 0:
            seen = False
            for line in top.splitlines():
                parts = line.split()
                if parts[:3] == ["PID", "COMMAND", "MEM"]:
                    seen = True
                    continue
                if seen and len(parts) >= 3 and parts[0].isdigit():
                    holders.append("%s %s" % (" ".join(parts[1:-1]), parts[-1]))
    else:
        rc3, ps = c["runner"](["ps", "-axo", "rss=,comm="], timeout=min(left, 5))
        if rc3 == 0:
            rows = []
            for line in ps.splitlines():
                parts = line.strip().split(None, 1)
                if len(parts) == 2 and parts[0].isdigit():
                    rows.append((int(parts[0]) * 1024, os.path.basename(parts[1].strip())))
            rows.sort(reverse=True)
            holders = ["%s %s" % (n, _gib(b)) for b, n in rows[:3]]
    detail = "swap %s of %s used (%.1f %%); memory level %s; top %s: %s" % (
        _gib(used), _gib(total), pct, "%d %%" % level if level is not None else "not measured", kind,
        ", ".join(holders[:3]) if holders else "not measured")
    warn = (total and pct > 80.0) or (level is not None and level < 20)
    return _item("D-2", "memory", "WARN" if warn else "OK", detail,
                 "H1: a restart at a quiet time empties swap - the owner's act; every seat stops for it" if warn else "",
                 {"swap_total": total, "swap_used": used, "swap_pct": round(pct, 1), "level": level, "top": holders[:3]})


def _d2_linux(c):
    try:
        with open("/proc/meminfo", encoding="utf-8") as fh:
            mi = {ln.split(":")[0]: int(ln.split()[1]) * 1024 for ln in fh if len(ln.split()) >= 2}
    except (OSError, ValueError):
        return _item("D-2", "memory", "SKIP", "not measured: /proc/meminfo unreadable")
    total, free = mi.get("SwapTotal", 0), mi.get("SwapFree", 0)
    used = total - free
    pct = 100.0 * used / total if total else 0.0
    avail = mi.get("MemAvailable")
    detail = "swap %s of %s used (%.1f %%); available memory %s" % (_gib(used), _gib(total), pct,
                                                                    _gib(avail) if avail else "not measured")
    return _item("D-2", "memory", "WARN" if total and pct > 80.0 else "OK", detail, "", {"swap_pct": round(pct, 1)})


def _parse_pmset_custom(out):
    sect, res = None, {}
    for line in out.splitlines():
        s = line.strip()
        if s.endswith("Power:"):
            sect = "battery" if s.startswith("Battery") else "ac" if s.startswith("AC") else s[:-1].lower()
            continue
        parts = s.split()
        if sect and len(parts) == 2 and parts[0] == "sleep" and parts[1].isdigit():
            res[sect] = int(parts[1])
    return res


def _parse_assertions(out):
    holders = []
    for line in out.splitlines():
        s = line.strip()
        if not s.startswith("pid ") or "(" not in s:
            continue
        name = s[s.index("(") + 1:s.index(")")] if ")" in s else "?"
        pid = s[4:s.index("(")]
        for kind in ("PreventSystemSleep", "PreventUserIdleSystemSleep"):
            if kind in s.split(":", 1)[-1].split():
                holders.append({"pid": pid, "name": name, "kind": kind})
    return holders


def _d3(c, left):
    if c["platform"] != "darwin":
        return _item("D-3", "sleep", "SKIP", "not measured on %s" % c["platform"])
    rc, out = c["runner"](["pmset", "-g", "custom"], timeout=min(left, 5))
    if rc != 0:
        return _item("D-3", "sleep", "SKIP", "not measured: pmset gave %s" % out.strip()[:60])
    sleep = _parse_pmset_custom(out)
    rc2, aout = c["runner"](["pmset", "-g", "assertions"], timeout=min(left, 5))
    holders = _parse_assertions(aout) if rc2 == 0 else []
    mine = os.path.exists(os.path.join(c["state"], "home", "power-assertion.json"))
    parts = []
    if "ac" in sleep:
        parts.append("AC: sleep %s" % ("never" if sleep["ac"] == 0 else "after %d min idle" % sleep["ac"]))
    if "battery" in sleep:
        parts.append("battery: sleep after %d min idle" % sleep["battery"])
    parts.append("held awake by: %s" % (", ".join("%s(%s) %s" % (h["name"], h["pid"], h["kind"]) for h in holders[:6])
                                         if holders else ("nobody" if rc2 == 0 else "not measured")))
    parts.append("the product's own assertion (A1): %s" % ("chosen" if mine else "off"))
    warn = sleep.get("ac", 0) > 0 and not holders and rc2 == 0
    return _item("D-3", "sleep", "WARN" if warn else "OK", "; ".join(parts),
                 "A1 (the owner's choice): the daemon holds an AC-only 'no idle sleep' assertion while it runs" if warn
                 else "", {"sleep": sleep, "holders": holders[:6], "a1": mine})


def _d4(c, left):
    path, source = resolve(env=c["env"], home=c["home"], platform=c["platform"], state=c["state"])
    homes = _homes(c["home"], c["env"])
    kind = _owner_folder(path, homes)       # lstat only - the owner's named folder; a link is checked, never just followed
    exists = kind in ("dir", "link-ok")
    rec = _read_record(c["state"])
    cl = cloud_state(path, runner=c["runner"], home=c["home"], platform=c["platform"], env=c["env"])
    root = _cloud_root(path, homes)         # FIX 1 H1: by its PLACE - a setting that cannot be read changes nothing
    parts = ["%s (%s)" % (path, source), "exists" if exists else {"link-refused": "a link into a cloud root (not "
                                                                  "followed)"}.get(kind, "does not exist yet"),
             "recorded at first start" if rec else "not recorded yet"]
    action = ""
    status = "OK"
    if not exists:
        status = "WARN"
        action = "`javis_home.py ensure` makes it (the app's first start does this)"
    if cl["verdict"] in CLOUD:
        status = "WARN"
        parts.append("synced by %s: %s - files there can be evicted to placeholders, sync can make duplicate copies, and "
                     "the work is uploaded to that account" % ({"icloud": "iCloud", "onedrive": "OneDrive"}.get(
                         cl["verdict"], "a cloud service"), cl["why"]))
        action = "observation only - %s (the same restraint for any cloud service)" % RULE_SYNC
    elif root:
        if cl["verdict"] != "none":
            status = "WARN"
        parts.append("inside %s - a cloud root by its place: the product never scans it (%s); the macOS setting: %s" % (
            root, RULE_TREE, cl["why"]))
        action = "observation only - %s (the same restraint for any cloud service)" % RULE_SYNC
    else:
        parts.append("cloud: %s (%s)" % (cl["verdict"], cl["why"]))
    return _item("D-4", "work-folder", status, "; ".join(parts), action,
                 {"path": path, "source": source, "exists": exists, "cloud": cl})


def _d5(c, left):
    if c["platform"] != "darwin":
        return _item("D-5", "index", "SKIP", "not measured on %s" % c["platform"])
    rc, out = c["runner"](["mdutil", "-s", "/"], timeout=min(left, 5))
    if rc != 0:
        return _item("D-5", "index", "SKIP", "not measured: mdutil gave %s" % out.strip()[:60])
    on = "enabled" in out.lower()
    return _item("D-5", "index", "OK",
                 "Spotlight indexing %s for /; the product's own folders (~/.cys, ~/.local/state) are hidden folders and "
                 "are not indexed" % ("on" if on else "off"),
                 "H5 (a no-index marker in build folders) is proposed and HELD: the owner's word is needed", {"on": on})


def _count_ptys():
    with contextlib.suppress(OSError):
        if os.path.isdir("/dev/pts"):
            return len([n for n in os.listdir("/dev/pts") if n.isdigit()])
        return len([n for n in os.listdir("/dev") if n.startswith("ttys") and n[4:].isdigit()])
    return None


def _d6(c, left):
    if c["platform"] == "win32":
        return _item("D-6", "limits", "SKIP", "not measured on win32")
    ptys = c["ptys"] if c["ptys"] is not None else _count_ptys()
    rc, mx = c["runner"](["sysctl", "-n", "kern.tty.ptmx_max"], timeout=min(left, 5))
    ptmx = int(mx.strip()) if rc == 0 and mx.strip().isdigit() else None
    rc2, mp = c["runner"](["sysctl", "-n", "kern.maxprocperuid"], timeout=min(left, 5))
    maxproc = int(mp.strip()) if rc2 == 0 and mp.strip().isdigit() else None
    rc3, ps = c["runner"](["ps", "-U", str(os.getuid()) if hasattr(os, "getuid") else "0", "-o", "pid="],
                          timeout=min(left, 5))
    procs = len([x for x in ps.split() if x.isdigit()]) if rc3 == 0 else None
    parts, warn, measured = [], False, False
    for label, used, cap in (("ptys", ptys, ptmx), ("processes", procs, maxproc)):
        if used is not None and cap:
            measured = True
            pct = 100.0 * used / cap
            warn = warn or pct > 80.0
            parts.append("%s %d of %d (%.0f %%)" % (label, used, cap, pct))
        else:
            parts.append("%s %s of %s (not measured)" % (label, used if used is not None else "?", cap or "?"))
    if not measured:
        return _item("D-6", "limits", "SKIP", "; ".join(parts))
    return _item("D-6", "limits", "WARN" if warn else "OK", "; ".join(parts),
                 "a limit is near: fewer seats, or the owner raises it" if warn else "",
                 {"ptys": ptys, "ptmx_max": ptmx, "procs": procs, "maxproc": maxproc})


def _d7(c, left):
    rc, out = c["runner"]([_cys(c["env"]), "status", "--json"], timeout=min(left, 8))
    if rc != 0:
        return _item("D-7", "seat-start", "SKIP", "not measured: cys status gave %s" % out.strip()[:60])
    try:
        d = json.loads(out)
    except ValueError:
        return _item("D-7", "seat-start", "SKIP", "not measured: cys status gave no JSON")
    gaps = sorted(s["awakened_at"] - s["created_at"] for s in d.get("surfaces", [])
                  if isinstance(s.get("created_at"), (int, float)) and isinstance(s.get("awakened_at"), (int, float)))
    rec = (d.get("cycle_jobs") or {}).get("recent") or []
    ok = sorted(j["secs"] for j in rec if isinstance(j.get("secs"), (int, float)) and j.get("rc") == 0)
    bad = sorted(j["secs"] for j in rec if isinstance(j.get("secs"), (int, float)) and j.get("rc") not in (0, None))
    parts = []
    parts.append("seat start (created -> awake) %s" % (
        "%.0f-%.0f s (n=%d)" % (gaps[0], gaps[-1], len(gaps)) if gaps else "not recorded"))
    parts.append("cycles %s" % ("%.0f-%.0f s when rc 0 (n=%d)" % (ok[0], ok[-1], len(ok)) if ok else "none with rc 0"))
    if bad:
        parts.append("%d failed (%s s)" % (len(bad), ", ".join("%.0f" % b for b in bad)))
    warn = bool(bad) or (gaps and gaps[-1] > 120)
    return _item("D-7", "seat-start", "WARN" if warn else "OK", "; ".join(parts),
                 "report only: the cause is measured by the restore and cycle units" if warn else "",
                 {"start_secs": gaps, "cycle_ok_secs": ok, "cycle_failed_secs": bad})


CHECKS = (("D-1", "disk", _d1), ("D-2", "memory", _d2), ("D-3", "sleep", _d3), ("D-4", "work-folder", _d4),
          ("D-5", "index", _d5), ("D-6", "limits", _d6), ("D-7", "seat-start", _d7))


def doctor(runner=None, platform=None, home=None, state=None, env=None, budget=20.0, dev_root=None, ptys=None,
           deep=False):
    """Seven read-only items under ONE time budget. Never FAIL: the doctor's exit code stays about the product's own
    health; the machine is WARN at most. A check that could not run is SKIP with the reason, never OK. --deep adds the
    slow probes (memory footprint by `top`, the seat scratch size by `du`)."""
    c = {"runner": runner or default_runner, "platform": platform or sys.platform, "home": home or _home(env),
         "env": _env(env), "dev_root": dev_root, "ptys": ptys, "deep": deep}
    c["state"] = state or state_dir(env)
    t0 = time.monotonic()
    items = []
    for iid, name, fn in CHECKS:
        left = budget - (time.monotonic() - t0)
        if left <= 0:
            items.append(_item(iid, name, "SKIP", "not measured: the doctor's time budget of %g s was spent" % budget))
            continue
        try:
            items.append(fn(c, left))
        except Exception as e:  # one broken probe must not hide the other six
            items.append(_item(iid, name, "SKIP", "not measured: %s: %s" % (type(e).__name__, e)))
    return items


# ── B5: screen records, build folders, consented actions ───────────────────────────────────────────────────────────────
CAP_FILE = "recall-cap.json"
CAP_FLOOR_GIB = 0.25


def records(home, platform=None):
    """Per lane: file size, used bytes, days held, bytes per day. Read-only open; reads the size counters and the first and
    last line's time by rowid (no table scan)."""
    out = []
    for p in _lane_records(home, platform or sys.platform):
        lane = {"lane": os.path.basename(os.path.dirname(p)), "path": p, "dir": os.path.dirname(p)}
        try:
            lane["bytes"] = os.stat(p).st_size
            con = sqlite3.connect("file:%s?mode=ro" % p, uri=True, timeout=5)
            try:
                ps = con.execute("PRAGMA page_size").fetchone()[0]
                pc = con.execute("PRAGMA page_count").fetchone()[0]
                fl = con.execute("PRAGMA freelist_count").fetchone()[0]
                first = con.execute("SELECT ts FROM lines ORDER BY id LIMIT 1").fetchone()
                last = con.execute("SELECT ts FROM lines ORDER BY id DESC LIMIT 1").fetchone()
            finally:
                con.close()
        except (OSError, sqlite3.Error) as e:
            lane["error"] = str(e)
            out.append(lane)
            continue
        lane["used_bytes"] = (pc - fl) * ps
        lane["free_bytes"] = fl * ps
        span = (last[0] - first[0]) / 86400.0 if first and last else 0.0
        lane["span_days"] = round(span, 2)
        lane["bytes_per_day"] = int(lane["used_bytes"] / span) if span > 0 else None
        cap = os.path.join(lane["dir"], CAP_FILE)
        lane["cap"] = _read_json(cap)
        out.append(lane)
    return out


def _read_json(p):
    try:
        with open(p, encoding="utf-8") as fh:
            return json.load(fh)
    except (OSError, ValueError):
        return None


def _plain_dir(p):
    """lstat only: a real folder - not a link, not evicted."""
    try:
        st = os.lstat(p)
    except OSError:
        return False
    return stat.S_ISDIR(st.st_mode) and not _is_dataless(st)


def builds(root, runner=None, budget=60.0, home=None, env=None):
    """Rust build folders at depth 1-2 under root (a folder named target that holds CACHEDIR.TAG or .rustc_info.json), with
    size (du under one budget), last use and the exact clean line. Report only: the product deletes nothing. FIX 1 H1: the
    root passes the cloud boundary first (by place, links checked before following) - a refused root gives ONE row
    {"root", "refused"}; no entry is followed through a link; nothing in a cloud root is measured or offered for cleanup."""
    runner = runner or default_runner
    why = cloud_boundary(root, home=home, env=env)
    if why:
        return [{"root": root, "refused": "not looked at: %s" % why}]
    homes = _homes(home, env)
    cands = []
    with contextlib.suppress(OSError):
        for n in sorted(os.listdir(root)):
            p = os.path.join(root, n)
            if _cloud_root(p, homes) or not _plain_dir(p):
                continue
            for t in (p, os.path.join(p, "target")):
                if os.path.basename(t) == "target" and _plain_dir(t) and (
                        os.path.lexists(os.path.join(t, "CACHEDIR.TAG")) or
                        os.path.lexists(os.path.join(t, ".rustc_info.json"))):
                    cands.append(t)
    t0 = time.monotonic()
    res = []
    for t in cands:
        left = budget - (time.monotonic() - t0)
        size = _du(runner, t, left) if left > 1 else None
        last = None
        with contextlib.suppress(OSError):
            last = max(os.lstat(os.path.join(t, n)).st_mtime for n in os.listdir(t)) if os.listdir(t) else None
        proj = os.path.dirname(t)
        res.append({"path": t, "bytes": size, "last_used": _now_iso(last) if last else None,
                    "clean": "cargo clean --manifest-path %s" % os.path.join(proj, "Cargo.toml")
                    if os.path.exists(os.path.join(proj, "Cargo.toml")) else "remove %s by hand" % t})
    return res


ACTIONS = (
    ("A1", "apply", "power assertion: the daemon holds an AC-only 'no idle system sleep' assertion while it runs (macOS "
                    "caffeinate -s); on battery nothing changes. Undo: `undo <id>`"),
    ("A2", "apply", "screen-record cap: --gib N - each lane keeps about N GiB of screen records (turned into days from "
                    "today's rate); the oldest lines go first, cut in chunks of 10,000 lines between the writer's batches "
                    "and sealed like the 30-day prune; `records` shows the days each lane would keep; --compact gives the "
                    "freed space back once (index optimize + VACUUM - the writer pauses meanwhile, lines wait and none is "
                    "lost; needs free disk of at least the file's size). Undo: `undo <id>`"),
    ("H1", "manual", "restart the Mac at a quiet time: empties swap - the owner's act; every seat stops for it (F4); run "
                     "`doctor` before and after"),
    ("H2", "manual", "build folders: `builds --root <folder>` lists them with size, last use and the exact `cargo clean` "
                     "line; the product deletes nothing"),
    ("H3", "held", "the work folder's cloud sync: HELD - %s; the owner is asked which of his orders wins" % RULE_SYNC),
    ("H5", "held", "a no-index marker in build folders: proposed, HELD - the owner's word is needed "
                   "(RULING-S1-HOME-02)"),
)


def actions_list():
    return [{"n": i, "key": k, "kind": kind, "why": why} for i, (k, kind, why) in enumerate(ACTIONS, 1)]


def _ledger_path(state):
    return os.path.join(state, "home", "optimise-ledger.jsonl")


def _ledger(state):
    rows = []
    with contextlib.suppress(OSError):
        with open(_ledger_path(state), encoding="utf-8") as fh:
            for line in fh:
                with contextlib.suppress(ValueError):
                    rows.append(json.loads(line))
    return rows


def _folded(state):
    """FIX 1 H3: one action = its first line (written BEFORE any file changes: "pending", the plan, every file's previous
    state) + later lines under the same id (the result). Folded by id in ledger order; later fields win."""
    out = {}
    for r in _ledger(state):
        if isinstance(r, dict) and r.get("id"):
            out.setdefault(r["id"], {}).update(r)
    return out


def _file_now(path):
    """("absent", None) | ("json", content) | ("other", None) - what a file of an action holds now (a small regular file
    only, compared by CONTENT: the ledger stores JSON with sorted keys, so a restored file need not be byte-identical)."""
    try:
        st = os.lstat(path)
    except OSError:
        return ("absent", None)
    if not stat.S_ISREG(st.st_mode) or st.st_size > RECORD_CAP:
        return ("other", None)
    v = _read_json(path)
    return ("json", v) if v is not None else ("other", None)


class Refused(OSError):
    """An action's file whose destination fails _dest_guard - nothing was read, written, restored or deleted there."""


def _parent_ident(path):
    """[dev, ino] of the folder a file is written into - by lstat (a link is never followed); None when it is not a real
    folder or cannot be checked."""
    try:
        st = os.lstat(os.path.dirname(os.path.normpath(path)))
    except OSError:
        return None
    return [st.st_dev, st.st_ino] if stat.S_ISDIR(st.st_mode) else None


def _dest_guard(f, c):
    """FIX 1 R2-M1 (codex-1 r2: undo followed a linked lane folder into Documents and deleted the cap there). Every writer of
    the A1 / A2 actions - apply, its restore on failure, the undo after worse checks, `undo` - passes this BEFORE it reads,
    writes, restores or deletes an action's file, under the action lock:
      1. cloud_boundary: the lexical cloud test first, then component by component from the top with lstat only (a link's
         target is tested before anything follows it) - a protected destination is refused;
      2. the folder the file is in must be a REAL folder (lstat - a link is never followed) and, where apply recorded it,
         the SAME folder (dev, ino) apply wrote into - a redirected or replaced folder is refused;
      3. the file itself, when it exists, a regular file (never a link).
    None = safe, else why not."""
    p = os.path.normpath(f["path"])
    why = cloud_boundary(p, home=c["home"], env=c["env"])
    if why:
        return why
    parent = os.path.dirname(p)
    now = _parent_ident(p)
    if now is None:
        return "its folder %s is not a real folder (a link is never followed) or cannot be checked" % parent
    if f.get("parent") is not None and now != list(f["parent"]):
        return "its folder %s is not the folder the action wrote into (replaced or redirected since)" % parent
    try:
        st = os.lstat(p)
    except FileNotFoundError:
        return None
    except OSError as e:
        return "%s cannot be checked (%s)" % (p, e.strerror)
    if not stat.S_ISREG(st.st_mode):
        return "%s is not a regular file (a link is never followed)" % p
    return None


def _checks(c, key, opts):
    """The same checks before and after an action: the product's doctor FAIL count, the daemon answers, and the action's
    own check. A seat boot and a cycle are not run here (an agent start; F4) - D-7 shows them at the next natural boot."""
    r = {}
    rc, out = c["runner"]([_cys(c["env"]), "doctor", "--json"], timeout=120)
    try:
        r["doctor_fail"] = int(json.loads(out)["summary"]["fail"]) if rc in (0, 1) else None
    except (ValueError, KeyError, TypeError):
        r["doctor_fail"] = None
    rc, out = c["runner"]([_cys(c["env"]), "status", "--json"], timeout=30)
    r["daemon"] = (rc == 0) if rc is not None else None
    if key == "A1":
        if opts.get("no_wait"):
            r["assertion"] = None
        else:
            r["assertion"] = _wait_assertion(c, opts.get("expect", False))
    elif key == "A2":
        rc, out = c["runner"]([_cys(c["env"]), "recall", "cys", "--days", "1", "--limit", "1"], timeout=60)
        r["recall_finds_recent"] = (rc == 0 and bool(out.strip())) if rc is not None else None
    return r


def _wait_assertion(c, expect, wait=40.0):
    t0 = time.monotonic()
    while True:
        rc, out = c["runner"](["pmset", "-g", "assertions"], timeout=5)
        if rc != 0:
            return None
        have = any(h["name"] == "caffeinate" and h["kind"] == "PreventSystemSleep" for h in _parse_assertions(out))
        if have == expect or not expect or time.monotonic() - t0 >= wait:
            return have
        time.sleep(2)


def _worse(before, after, key):
    why = []
    if isinstance(before.get("doctor_fail"), int) and isinstance(after.get("doctor_fail"), int) \
            and after["doctor_fail"] > before["doctor_fail"]:
        why.append("doctor FAIL %d -> %d" % (before["doctor_fail"], after["doctor_fail"]))
    if before.get("daemon") is True and after.get("daemon") is False:
        why.append("the daemon stopped answering")
    if key == "A1" and after.get("assertion") is False:
        why.append("no AC-only assertion appeared (is the daemon of this version running?)")
    if key == "A2" and before.get("recall_finds_recent") is True and after.get("recall_finds_recent") is False:
        why.append("recall no longer finds a line of the last day")
    return why


def _owner_yes(c, key, opts):
    """The owner's explicit yes: --yes in his own terminal; inside a seat (CYS_SURFACE_ID set) his approval through the
    feed as well - a seat's --yes alone is not the owner's choice."""
    if not opts.get("yes"):
        return False, "the owner's explicit yes is needed: add --yes"
    if (c["env"].get("CYS_SURFACE_ID") or "").strip():
        title = "javis_home: apply %s?" % key
        body = dict((k, v) for k, kind, v in ACTIONS)[key] + (" (--gib %s)" % opts.get("gib") if key == "A2" else "")
        rc, out = c["runner"]([_cys(c["env"]), "feed", "push", "--wait", "--title", title, "--body", body], timeout=900)
        if rc != 0:
            return False, "the owner did not approve through the feed (rc %s)" % rc
    return True, ""


@contextlib.contextmanager
def _one_at_a_time(state):
    try:
        import fcntl
    except ImportError:  # Windows: msvcrt.locking on the same file (not measured on Windows)
        fcntl = None
    p = os.path.join(state, "home", "optimise.lock")
    os.makedirs(os.path.dirname(p), exist_ok=True)
    fh = open(p, "a+")
    try:
        try:
            if fcntl is not None:
                fcntl.flock(fh, fcntl.LOCK_EX | fcntl.LOCK_NB)
            else:
                import msvcrt
                fh.seek(0)
                msvcrt.locking(fh.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            yield False
            return
        yield True
    finally:
        fh.close()


def _plan_a1(c, opts):
    """What A1 would write - nothing is written here (FIX 1 H3: the ledger records the plan BEFORE any file changes)."""
    marker = os.path.join(c["state"], "home", "power-assertion.json")
    text = json.dumps({"v": 1, "mode": "ac-only", "time": _now_iso(), "by": "owner choice (A1)"}) + "\n"
    return {"files": [{"path": marker, "previous": _read_json(marker), "text": text, "parent": _parent_ident(marker)}]}


def _plan_a2(c, opts):
    """What A2 would write per lane - nothing is written here. FIX 1 H6 (gemini r1 major 2, DATA LOSS): the kept days come
    from the cap and the lane's bytes per day, bounded by the daemon's own 30 days - NEVER by the lane's current span (a
    2-day lane under a 7-day cap keeps 7 days, i.e. everything it has, and grows into the cap)."""
    lanes = records(c["home"], c["platform"])
    want = set(opts.get("lanes") or [])
    cap = int(opts["gib"] * GIB)
    files, params = [], []
    for ln in lanes:
        if want and ln["lane"] not in want:
            continue
        bpd = ln.get("bytes_per_day")
        if not bpd:
            params.append({"lane": ln["lane"], "skipped": "no measurable rate (empty or unreadable file)"})
            continue
        p = os.path.join(ln["dir"], CAP_FILE)
        why = _dest_guard({"path": p}, c)       # FIX 1 R2-M1: cloud + link boundary, a real folder, a regular file
        if why:
            params.append({"lane": ln["lane"], "skipped": "not written: %s" % why})
            continue
        # The cap is turned into DAYS here, at the owner's choice, from the rate measured now - the daemon prunes by age
        # only. A byte target in the daemon would cascade: deleting from the full-text index leaves delete markers, so the
        # file does not shrink at once, and "still above the cap" would prune again and again.
        days = max(1.0, round(min(RECALL_DEFAULT_DAYS, cap / bpd), 1))
        text = json.dumps({"v": 1, "max_bytes": cap, "retain_days": days, "compact": bool(opts.get("compact")),
                           "time": _now_iso(), "by": "owner choice (A2)"}) + "\n"
        files.append({"path": p, "previous": _read_json(p), "text": text, "parent": _parent_ident(p)})
        params.append({"lane": ln["lane"], "bytes": ln.get("bytes"), "span_days": ln.get("span_days"),
                       "bytes_per_day": bpd, "days_kept": days})
    return {"files": files, "lanes": params}


def _undo_files(files, c):
    for f in files:                 # FIX 1 R2-M1: every file passes the guard BEFORE anything is restored or deleted
        why = _dest_guard(f, c)
        if why:
            raise Refused("%s: %s" % (f["path"], why))
    for f in files:
        why = _dest_guard(f, c)     # again just before this file is touched
        if why:
            raise Refused("%s: %s" % (f["path"], why))
        if f.get("previous") is None:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(f["path"])
        else:
            _write_atomic(f["path"], json.dumps(f["previous"]) + "\n")


def _bound_to(files):
    """FIX 1 H4: an action may be undone only while each of its files still holds what IT wrote - or, for a file it had
    not reached yet (a pending action), what was there before it. Returns the first file changed since, else None."""
    for f in files:
        kind, now = _file_now(f["path"])
        if kind == "json" and now == f.get("wrote"):
            continue
        prev = f.get("previous")
        if prev is None and kind == "absent":
            continue
        if prev is not None and kind == "json" and now == prev:
            continue
        return f["path"]
    return None


def apply_action(c, key, opts, out):
    acts = {k: (kind, why) for k, kind, why in ACTIONS}
    if key.isdigit() and 1 <= int(key) <= len(ACTIONS):
        key = ACTIONS[int(key) - 1][0]
    if key not in acts:
        out("unknown action %s - see `actions`" % key)
        return 2
    kind, why = acts[key]
    if kind == "held":
        out("%s is HELD, nothing applied: %s" % (key, why))
        return 2
    if kind == "manual":
        out("%s is the owner's own act, nothing applied by the product: %s" % (key, why))
        return 2
    if key == "A1" and c["platform"] != "darwin":
        out("A1 is built for macOS only; not measured on %s - nothing applied" % c["platform"])
        return 2
    if key == "A2":
        if opts.get("gib") is None or opts["gib"] < CAP_FLOOR_GIB:
            out("A2 needs --gib of at least %.2f - nothing applied" % CAP_FLOOR_GIB)
            return 2
        if not any(ln.get("bytes_per_day") for ln in records(c["home"], c["platform"])):
            out("A2: no screen-record file with a measurable rate found - nothing applied")
            return 2
    ok, why_not = _owner_yes(c, key, opts)
    if not ok:
        out("%s not applied: %s" % (key, why_not))
        return 2
    with _one_at_a_time(c["state"]) as mine:
        if not mine:
            out("another action is running - one at a time; nothing applied")
            return 2
        before = _checks(c, key, dict(opts, expect=False))
        plan = _plan_a1(c, opts) if key == "A1" else _plan_a2(c, opts)
        rid = _stamp() + "-" + key
        files = [{"path": f["path"], "previous": f["previous"], "wrote": json.loads(f["text"]), "parent": f.get("parent")}
                 for f in plan["files"]]
        row = {"id": rid, "action": key, "time": _now_iso(), "params": {
            k: v for k, v in opts.items() if k in ("gib", "lanes", "compact", "no_wait")}, "undo": {"files": files},
            "before": before, "result": "pending"}
        if key == "A2":
            row["params"]["lanes_kept"] = plan.get("lanes")
        # FIX 1 H3: RECORD FIRST - the action, its plan and every file's previous state are in the ledger before the first
        # file changes. A failure, or a stop of this process, part-way leaves this row; `undo <id>` completes it.
        try:
            _append_line(_ledger_path(c["state"]), row)
        except OSError as e:
            out("%s not applied: the ledger could not be written (%s) - nothing was changed" % (key, e))
            return 2
        done = []
        try:
            for f in plan["files"]:
                why = _dest_guard(f, c)     # FIX 1 R2-M1: the destination is checked just before it is written
                if why:
                    raise Refused("%s: %s" % (f["path"], why))
                _write_atomic(f["path"], f["text"])
                done.append(f)
        except Exception as e:      # a stop of the process (not an Exception) leaves the pending row for undo
            try:
                _undo_files(done, c)
                _append_line(_ledger_path(c["state"]), {"id": rid, "result": "failed-undone", "why": str(e)})
                out("%s NOT applied: %s - the %d file(s) already written were restored; ledger %s" % (
                    key, e, len(done), rid))
            except Exception as e2:
                out("%s NOT applied: %s; restoring failed too (%s) - ledger %s stays pending: `javis_home.py undo %s` "
                    "completes it" % (key, e, e2, rid, rid))
            return 2
        after = _checks(c, key, dict(opts, expect=True))
        bad = _worse(before, after, key)
        if bad:
            try:
                _undo_files(plan["files"], c)
            except Refused as e:    # FIX 1 R2-M1: a destination redirected since the write is not touched
                with contextlib.suppress(OSError):
                    _append_line(_ledger_path(c["state"]), {"id": rid, "result": "applied", "after": after,
                                                            "not_undone": str(e)})
                out("%s was applied and the checks were worse after (%s), but it was NOT undone: %s - ledger %s" % (
                    key, "; ".join(bad), e, rid))
                return 2
            try:
                _append_line(_ledger_path(c["state"]), {"id": rid, "result": "undone-after-mismatch", "why": bad,
                                                        "after": after})
            except OSError as e:
                out("(the ledger's result line could not be written: %s)" % e)
            out("%s was applied and UNDONE: the checks were worse after (%s); ledger %s" % (key, "; ".join(bad), rid))
            return 1
        try:
            _append_line(_ledger_path(c["state"]), {"id": rid, "result": "applied", "after": after})
        except OSError as e:
            out("%s applied, but the ledger's result line could not be written (%s): the action stays recorded as "
                "pending - undo with: javis_home.py undo %s" % (key, e, rid))
            return 0
        out("%s applied; ledger %s; undo with: javis_home.py undo %s" % (key, rid, rid))
        if key == "A2":
            for ln in plan.get("lanes", []):
                if ln.get("skipped"):
                    out("  %s: not capped - %s" % (ln["lane"], ln["skipped"]))
                    continue
                out("  %s: %s, %s days held, keeps %s days from now on (the daemon starts within a minute and cuts in "
                    "chunks)" % (
                    ln["lane"], _gib(ln["bytes"] or 0), ln["span_days"], ln["days_kept"]))
        return 0


def undo_action(c, rid, out):
    """FIX 1 H4: only the NEWEST action of its kind that is still in force can be undone - an older one is refused with the
    reason (undoing it would erase the owner's later choice, and undoing the later one afterwards would bring a dead one
    back). The ledger is read again UNDER the action lock, and every file must still hold what this action wrote (else it
    changed since - refused, left alone). A pending action (stopped part-way) is completed by its undo."""
    with _one_at_a_time(c["state"]) as mine:
        if not mine:
            out("another action is running - one at a time")
            return 2
        rows = _folded(c["state"])
        row = rows.get(rid)
        if not row or not isinstance(row.get("undo"), dict):
            out("no ledger row %s" % rid)
            return 2
        undone = {r.get("undo_of") for r in rows.values() if r.get("undo_of")}
        live = [r for r in rows.values() if r.get("action") == row.get("action") and isinstance(r.get("undo"), dict)
                and r.get("result") in ("applied", "pending") and r["id"] not in undone]
        if rid in undone or row.get("result") not in ("applied", "pending"):
            out("ledger row %s is not an action that is still in force (%s)" % (
                rid, "already undone" if rid in undone else row.get("result")))
            return 2
        if live and live[-1]["id"] != rid:
            out("%s is not the newest %s still in force - %s is newer; undo that one first (the owner's last choice "
                "stays live, nothing older comes back)" % (rid, row.get("action"), live[-1]["id"]))
            return 2
        for f in row["undo"]["files"]:      # FIX 1 R2-M1: BEFORE any recorded file is read, restored or deleted
            why = _dest_guard(f, c)
            if why:
                out("%s not undone: %s - %s; nothing was read, restored or deleted" % (rid, f["path"], why))
                return 2
        changed = _bound_to(row["undo"]["files"])
        if changed:
            out("%s not undone: %s changed since this action wrote it - left as it is" % (rid, changed))
            return 2
        try:
            _undo_files(row["undo"]["files"], c)
        except Refused as e:
            out("%s not undone: %s - nothing more was changed" % (rid, e))
            return 2
        _append_line(_ledger_path(c["state"]), {"id": _stamp() + "-undo", "undo_of": rid, "action": row.get("action"),
                                                "time": _now_iso(), "result": "undone"})
    out("%s undone" % rid)
    return 0


# ── command line ───────────────────────────────────────────────────────────────────────────────────────────────────────
USAGE = ("usage: javis_home.py path | ensure [--json] | survey [--include R]... [--budget S] [--json] | doctor [--json] "
         "[--budget S] | records [--json] | builds --root DIR [--budget S] | actions [--json] | apply KEY --yes "
         "[--gib N] [--lane L]... [--compact] [--no-wait] | undo ID")


def _opts(args, flags, valued, multi=()):
    o, rest, i = {}, [], 0
    while i < len(args):
        a = args[i]
        if a in flags:
            o[a.lstrip("-").replace("-", "_")] = True
        elif a in valued or a in multi:
            if i + 1 >= len(args):
                raise ValueError("%s needs a value" % a)
            k = a.lstrip("-").replace("-", "_")
            if a in multi:
                o.setdefault(k + "s", []).append(args[i + 1])
            else:
                o[k] = args[i + 1]
            i += 1
        else:
            rest.append(a)
        i += 1
    return o, rest


def main(argv=None, runner=None, env=None, platform=None, home=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    env = _env(env)
    platform = platform or sys.platform
    home = home or (env.get("HOME") if env is not os.environ else None) or os.path.expanduser("~")
    runner = runner or default_runner
    c = {"runner": runner, "env": env, "platform": platform, "home": home, "state": state_dir(env), "ptys": None}

    def out(s):
        print(s)
    if not argv:
        print(USAGE, file=sys.stderr)
        return 64
    cmd, args = argv[0], argv[1:]
    try:
        if cmd == "path":
            print(resolve(env=env, home=home, platform=platform)[0])
            return 0
        if cmd == "ensure":
            o, _ = _opts(args, ("--json",), ())
            rec = ensure(env=env, home=home, platform=platform, runner=runner)
            print(json.dumps(rec, ensure_ascii=False, sort_keys=True) if o.get("json") else
                  "work folder: %s (%s)%s" % (rec["path"], rec["state"],
                                             "; cloud: %s" % rec["cloud"]["verdict"] if rec["path"] else ""))
            return 0
        if cmd == "survey":
            o, _ = _opts(args, ("--json",), ("--budget",), ("--include",))
            s = survey(home, include=o.get("includes", []), budget=float(o.get("budget", 60)), runner=runner, env=env,
                       platform=platform)
            print(json.dumps({k: s[k] for k in ("json_path", "md_path", "totals", "partial", "not_surveyed")},
                             ensure_ascii=False) if o.get("json") else survey_screen_line(s))
            return 0
        if cmd == "doctor":
            o, _ = _opts(args, ("--json", "--deep"), ("--budget",))
            items = doctor(runner=runner, platform=platform, home=home, env=env, budget=float(o.get("budget", 20)),
                           deep=bool(o.get("deep")))
            if o.get("json"):
                print(json.dumps({"items": items}, ensure_ascii=False))
            else:
                for i in items:
                    print("[%-4s] %s %-11s %s" % (i["status"], i["id"], i["name"], i["detail"]))
                    if i["action"]:
                        print("            -> %s" % i["action"])
            return 0
        if cmd == "records":
            o, _ = _opts(args, ("--json",), ())
            lanes = records(home, platform)
            if o.get("json"):
                print(json.dumps({"lanes": lanes}, ensure_ascii=False))
            else:
                for ln in lanes:
                    print("%-22s %s, %s days, %s a day%s" % (
                        ln["lane"], _gib(ln.get("bytes") or 0), ln.get("span_days"),
                        _gib(ln["bytes_per_day"]) if ln.get("bytes_per_day") else "-",
                        "; cap %s" % _gib(ln["cap"]["max_bytes"]) if isinstance(ln.get("cap"), dict) else ""))
            return 0
        if cmd == "builds":
            o, _ = _opts(args, ("--json",), ("--root", "--budget"))
            if not o.get("root"):
                raise ValueError("builds needs --root")
            res = builds(o["root"], runner=runner, budget=float(o.get("budget", 60)), home=home, env=env)
            if o.get("json"):
                print(json.dumps({"builds": res}))
            else:
                for b in res:
                    if b.get("refused"):
                        print("%s: %s" % (b["root"], b["refused"]))
                        continue
                    print("%s  %s  last used %s  ->  %s" % (b["path"], _gib(b["bytes"]) if b["bytes"] is not None else
                                                           "size not measured", b["last_used"], b["clean"]))
            return 2 if res and res[0].get("refused") else 0
        if cmd == "actions":
            o, _ = _opts(args, ("--json",), ())
            acts = actions_list()
            if o.get("json"):
                print(json.dumps({"actions": acts}, ensure_ascii=False))
            else:
                for a in acts:
                    print("%d. %s [%s] %s" % (a["n"], a["key"], a["kind"], a["why"]))
            return 0
        if cmd == "apply":
            o, rest = _opts(args, ("--yes", "--compact", "--no-wait"), ("--gib",), ("--lane",))
            if len(rest) != 1:
                raise ValueError("apply needs one action key")
            if "gib" in o:
                o["gib"] = float(o["gib"])
            return apply_action(c, rest[0], o, out)
        if cmd == "undo":
            if len(args) != 1:
                raise ValueError("undo needs one ledger id")
            return undo_action(c, args[0], out)
    except ValueError as e:
        print("%s\n%s" % (e, USAGE), file=sys.stderr)
        return 64
    print(USAGE, file=sys.stderr)
    return 64


if __name__ == "__main__":
    sys.exit(main())
