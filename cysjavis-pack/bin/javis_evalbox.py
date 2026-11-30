#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_evalbox.py - your own eval folder: the tasks an AI failed at, re-run on every new model.

Primary source (Tobi Lutke, Acquired, 2025-09-18): "It's literally a folder of prompts with expected and judged
results. I run it against every model." / "If AI is bad at the thing that you asked it to do, now you have an eval
for the next AI that's coming out."

This tool KEEPS THE BOOKS ONLY. It calls no model and opens no network. A case = a task an AI failed at, the
expected result and how to judge it. A record = model id, verdict, date. "due" = the cases with no record for a
given model id - what to run when a new model arrives.

Store: local only, <home>/.cys/state/evalbox (case texts can hold private work: never inside a pack, never under
Desktop or an iCloud folder, nothing leaves the machine). --root may name another folder, but only inside
<home>/.cys/state/. One folder per case: <root>/<id>/case.json task.md expect.md runs.jsonl.


Nothing is lost, rewritten, removed or renamed (S1 FIX 3):
  * add makes the case folder AT ITS FINAL PLACE (one exclusive create; an existing id is refused) and writes
    task.md, expect.md and LAST case.json into it; a failed add removes nothing and names the folder it leaves - an
    INCOMPLETE case (no case.json) that every command names and none treats as a case;
  * record appends one line under <root>/.evalbox.lock (flock / msvcrt on one descriptor, never written); a lock not
    had within --lock-timeout seconds writes nothing (LOCKED, exit 1); no file is ever rewritten;
  * POSIX: each folder is opened once without following a link and every name below it is reached through that
    handle, never by path again; Windows (no folder handles) walks each path again right before using it;
  * (S1 FIX 4) each command validates a case folder ONCE and reads / appends through that same handle; ADDED and
    RECORDED are printed only when the printed place (store root path -> the store handle used, id -> the case handle
    used) still holds the case - otherwise REFUSED names both places; (S1 FIX 5) the root path is checked first and
    the LAST observation before the success line is the complete printed path itself (no-follow, case handle);
  * an empty task, expect or evidence file is refused; case.json seals the sha256 of task.md and expect.md, so a
    case whose text was emptied or changed later is DAMAGED - listed as such, named by due, refused by record.

Commands
  add    --id ID --task-file F --expect-file F --judge TEXT --failed-on MODEL
  list
  show   ID
  record ID --model M --verdict pass|fail [--evidence F] [--note TEXT] [--lock-timeout S]
  due    --model M
Exit: 0 ok, 1 refused / not found / incomplete / damaged / locked, 2 usage.
"""
import argparse
import hashlib
import json
import os
import re
import stat
import sys
import time

sys.dont_write_bytecode = True  # SEAL-1 layer 4: the sibling import below writes no __pycache__, whatever the caller's env
if os.path.dirname(os.path.abspath(__file__)) not in sys.path:        # -I leaves this folder off the path;
    sys.path.append(os.path.dirname(os.path.abspath(__file__)))       # javis_safe_io sits beside this file

try:
    import fcntl                                # POSIX: the writers' lock is flock
except ImportError:                             # Windows: msvcrt.locking
    fcntl = None
    import msvcrt

ID_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
LOCK_NAME = ".evalbox.lock"
CASE_FILES = ("task.md", "expect.md")
_NOFOLLOW = getattr(os, "O_NOFOLLOW", 0)       # absent on Windows: there the lstat walk below is the guard
_REPARSE = 0x400                               # FILE_ATTRIBUTE_REPARSE_POINT (Windows junctions and links)
# S1 FIX 3: folder handles (openat / mkdirat / fstatat); absent on Windows, which takes the path branch of Folder
_DIRFD = hasattr(os, "O_DIRECTORY") and {os.open, os.stat, os.mkdir} <= os.supports_dir_fd


def state_dir():
    return os.path.realpath(os.path.join(os.path.expanduser("~"), ".cys", "state"))


def resolve_root(arg):
    """(root, None) or (None, reason). The root must lie inside <home>/.cys/state/.
    S1 FIX 1 M1: the default root and an explicit --root are resolved by ONE rule (realpath, then the containment
    check) - a ~/.cys/state/evalbox that is a link to outside is refused like an explicit outside --root."""
    base = state_dir()
    root = os.path.realpath(os.path.abspath(os.path.expanduser(arg)) if arg else os.path.join(base, "evalbox"))
    inside = os.path.normcase(root).startswith(os.path.normcase(base) + os.sep)
    if not inside:
        return None, "the store must be inside %s (case texts stay local): %s" % (base, root)
    return root, None


class Unsafe(Exception):
    pass


def _is_link(st):
    return stat.S_ISLNK(st.st_mode) or bool(getattr(st, "st_file_attributes", 0) & _REPARSE)


def confined(path, want=None):
    """S1 FIX 1 M2: refuse (Unsafe) unless `path` lies inside <home>/.cys/state and no component that exists from there
    down is a link or reparse point; non-final components must be folders, and the final one, when it exists, a
    folder (want='dir') or a plain file (want='file'). S1 FIX 3: only the Windows branch of Folder uses it (POSIX
    reaches every name through a folder handle). Returns path."""
    base = state_dir()
    rel = os.path.relpath(path, base)
    if rel == os.curdir or rel.startswith(os.pardir) or os.path.isabs(rel):
        raise Unsafe("%s is not inside %s" % (path, base))
    parts = rel.split(os.sep)
    cur = base
    for i, c in enumerate(parts):
        cur = os.path.join(cur, c)
        try:
            st = os.lstat(cur)
        except FileNotFoundError:
            return path
        if _is_link(st):
            raise Unsafe("%s is a link - nothing is read or written through it" % cur)
        last = i == len(parts) - 1
        if (not last or want == "dir") and not stat.S_ISDIR(st.st_mode):
            raise Unsafe("%s is not a folder" % cur)
        if last and want == "file" and not stat.S_ISREG(st.st_mode):
            raise Unsafe("%s is not a plain file" % cur)
    return path


def now():
    return time.strftime("%Y-%m-%d %H:%M:%S %z")


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def write_all(fd, data):
    """S1 FIX 1 M4: write every byte or raise - os.write may store fewer bytes than given (a full disk, a file-size
    limit); a short write is a failure, never success."""
    view, off = memoryview(data), 0
    while off < len(data):
        n = os.write(fd, view[off:])
        if n <= 0:
            raise OSError("stored %d of %d bytes" % (off, len(data)))
        off += n


def read_back(fd, offset, n):
    os.lseek(fd, offset, os.SEEK_SET)
    out = b""
    while len(out) < n:
        b = os.read(fd, n - len(out))
        if not b:
            break
        out += b
    return out


class Folder(object):
    """S1 FIX 3: a folder of the store, reached ONCE. POSIX: a handle - the store root is opened component by component
    from <home>/.cys/state with O_DIRECTORY|O_NOFOLLOW, and every name below is reached through a handle (openat /
    mkdirat / fstatat), never again by path; the handle closes with the object. Windows (no folder handles): the
    path, walked by confined() right before each use."""

    def __init__(self, path, fd=None):
        self.path, self.fd = path, fd

    def __del__(self):
        if self.fd is not None:
            os.close(self.fd)

    @classmethod
    def store(cls, root, create=False):
        """The store root (None when absent and not `create`). Raises Unsafe / OSError."""
        if not _DIRFD:
            if create:
                os.makedirs(confined(root, "dir"), exist_ok=True)
            return cls(root) if os.path.isdir(confined(root, "dir")) else None
        base = state_dir()
        rel = os.path.relpath(root, base)
        if rel == os.curdir or rel.startswith(os.pardir) or os.path.isabs(rel):
            raise Unsafe("%s is not inside %s" % (root, base))
        if create:
            os.makedirs(base, exist_ok=True)            # <home>/.cys/state itself (realpath'd): the trust anchor
        try:
            f = cls(base, os.open(base, os.O_RDONLY | os.O_DIRECTORY))
            for c in rel.split(os.sep):
                if create:
                    try:
                        f.mkdir(c)
                    except FileExistsError:
                        pass
                f = f.sub(c)
        except FileNotFoundError:
            if create:
                raise
            return None
        return f

    def open(self, name, flags):
        """A file below it; a link is never followed."""
        flags |= _NOFOLLOW | getattr(os, "O_BINARY", 0)
        if self.fd is None:
            return os.open(confined(os.path.join(self.path, name)), flags, 0o600)
        once = lambda: os.open(name, flags, 0o600, dir_fd=self.fd)
        if not flags & os.O_CREAT:
            return once()
        import javis_safe_io                               # imported where used (see the sys.path line at the top)
        return javis_safe_io.retry_birth(once)             # BIRTHRACE: another process creating it must not fail us

    def sub(self, name):
        """A folder below it, reached the same way (FileNotFoundError when absent)."""
        p = os.path.join(self.path, name)
        if self.fd is not None:
            return Folder(p, os.open(name, os.O_RDONLY | os.O_DIRECTORY | _NOFOLLOW, dir_fd=self.fd))
        if not os.path.isdir(confined(p, "dir")):
            raise FileNotFoundError(p)
        return Folder(p)

    def lstat(self, name):
        """The entry itself (a link is not followed); None when absent."""
        try:
            if self.fd is None:
                return os.lstat(os.path.join(self.path, name))
            return os.stat(name, dir_fd=self.fd, follow_symlinks=False)
        except FileNotFoundError:
            return None

    def mkdir(self, name):
        if self.fd is None:
            return os.mkdir(confined(os.path.join(self.path, name)), 0o700)
        os.mkdir(name, 0o700, dir_fd=self.fd)

    def names(self):
        return os.listdir(self.path if self.fd is None else self.fd)

    def read(self, name):
        fd = self.open(name, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0))     # a fifo never blocks the reader
        with os.fdopen(fd, "rb") as f:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                raise Unsafe("%s is not a plain file" % os.path.join(self.path, name))
            return f.read()

    def same(self, name, other):
        """`name` (not followed) still leads to the folder `other` holds. Windows: no identity to compare - True."""
        if self.fd is None:
            return True
        here, mine = self.lstat(name), os.fstat(other.fd)
        return here is not None and (here.st_dev, here.st_ino) == (mine.st_dev, mine.st_ino)

    def at_its_path(self):
        """S1 FIX 4 (SW-R4-M2): its own path (the last component not followed) still leads to this handle. Windows: True."""
        if self.fd is None:
            return True
        try:
            here = os.lstat(self.path)
        except OSError:
            return False
        mine = os.fstat(self.fd)
        return (here.st_dev, here.st_ino) == (mine.st_dev, mine.st_ino)

    def is_at(self, path):
        """S1 FIX 5 (SW-R5-M1): `path` - a complete path, its last component not followed - leads to this handle now.
        Windows: True (no identity to compare)."""
        if self.fd is None:
            return True
        try:
            there = os.lstat(path)
        except OSError:
            return False
        mine = os.fstat(self.fd)
        return (there.st_dev, there.st_ino) == (mine.st_dev, mine.st_ino)

    def where(self):
        """Where the filesystem says this handle is now (macOS F_GETPATH, Linux /proc); the remembered path otherwise."""
        if self.fd is not None:
            if fcntl is not None and hasattr(fcntl, "F_GETPATH"):
                try:
                    return os.fsdecode(fcntl.fcntl(self.fd, fcntl.F_GETPATH, bytes(1024)).split(b"\0", 1)[0])
                except OSError:
                    pass
            link = "/proc/self/fd/%d" % self.fd
            if os.path.islink(link):
                return os.readlink(link)
        return self.path + " (moved; its new place is not known)" if self.fd is not None else self.path


def published(st, cid, cf, printed=None):
    """S1 FIX 4 (SW-R4-M2): None when <store path>/<id> still leads to the case folder this command used - the store
    path to the store handle used, and the id below it to the case handle used; else the reason, naming both places.
    S1 FIX 5 (SW-R5-M1): the store root path is checked FIRST; the LAST observation before the success line is the
    COMPLETE printed path (`printed`, default <store path>/<id>), last component not followed, against the case handle."""
    printed = printed or os.path.join(st.path, cid)
    if not st.at_its_path():                       # first: the outermost name
        return ("%s no longer holds the case: the store root %s no longer leads to the store folder this command used "
                "(that folder is now at %s); the case is at %s" % (printed, st.path, st.where(), cf.where()))
    if not st.same(cid, cf):
        return "%s no longer leads to the case folder this command used; the case is at %s" % (printed, cf.where())
    if not cf.is_at(printed):                      # FIX 5: LAST - the complete path the success line names
        return "%s no longer leads to the case folder this command used; the case is at %s" % (printed, cf.where())
    return None


def store_or_none(root):
    try:
        return Folder.store(root)
    except (Unsafe, OSError):
        return None                             # a linked or unreadable store holds no case


def write_new(folder, name, data):
    """Create `name` in `folder` (O_EXCL, no link followed), write all of data, flush, read it back through the same
    descriptor: raises unless the stored bytes equal the given bytes (M4)."""
    fd = folder.open(name, os.O_RDWR | os.O_CREAT | os.O_EXCL)
    try:
        write_all(fd, data)
        os.fsync(fd)
        if os.fstat(fd).st_size != len(data) or read_back(fd, 0, len(data) + 1) != data:
            raise OSError("%s: the stored bytes differ from the given bytes" % name)
    finally:
        os.close(fd)


def good_id(cid):
    return bool(ID_RE.fullmatch(cid or ""))


def input_text(label, path):
    """(bytes, None) for a readable, non-empty UTF-8 file, else (None, reason)."""
    try:
        with open(path, "rb") as f:
            data = f.read()
        data.decode("utf-8")
    except (OSError, UnicodeDecodeError) as e:
        return None, "%s file unreadable or not UTF-8: %s (%s)" % (label, path, type(e).__name__)
    if not data.strip():
        return None, "%s file is empty: %s" % (label, path)
    return data, None


def scan(st):
    """(cases, incomplete): ids whose folder holds a plain case.json, and ids whose folder holds none - INCOMPLETE (an
    add that failed or is running): named by every command, never a case. A linked or file id is neither."""
    cases, incomplete = [], []
    for n in sorted(st.names()) if st is not None else []:
        try:
            c = st.sub(n).lstat("case.json") if good_id(n) else False
        except (Unsafe, OSError):
            continue
        if c is None:
            incomplete.append(n)
        elif c and stat.S_ISREG(c.st_mode):
            cases.append(n)
    return cases, incomplete


def case_state(st, cid):
    """(case_dict, None, folder) when the case is whole, else (case_dict_or_None, reason, folder_or_None) - DAMAGED.
    S1 FIX 4 (SW-R4-M1): `folder` is the case Folder this check opened ONCE; every later read or append of this
    operation goes through it - the id is never opened by name again after the check."""
    d = None
    try:
        d = st.sub(cid)
        case = json.loads(d.read("case.json").decode("utf-8"))
    except Unsafe as e:
        return None, str(e), d
    except (OSError, ValueError) as e:
        return None, "case.json unreadable (%s)" % type(e).__name__, d
    if not isinstance(case, dict):
        return None, "case.json is not an object", d
    for name in CASE_FILES:
        try:
            data = d.read(name)
        except Unsafe as e:
            return case, str(e), d
        except OSError as e:
            return case, "%s unreadable (%s)" % (name, type(e).__name__), d
        if not data.strip():
            return case, "%s is empty" % name, d
        if case.get(name.split(".")[0] + "_sha256") != sha256_bytes(data):
            return case, "%s changed after add (sha256 differs from case.json)" % name, d
    r = d.lstat("runs.jsonl")
    if r is not None and not stat.S_ISREG(r.st_mode):
        return case, "runs.jsonl is a link or not a plain file - nothing is read or written through it", d
    return case, None, d


def runs(d):
    """Rows of runs.jsonl of the case Folder `d` (the one case_state checked; None -> no rows); an unparsable line
    becomes {'_unparsed': True} (shown, never dropped). A linked record file is not read (case_state names it
    DAMAGED)."""
    if d is None:
        return []
    try:
        r = d.lstat("runs.jsonl")
        text = d.read("runs.jsonl").decode("utf-8", "replace") if r is not None and stat.S_ISREG(r.st_mode) else ""
    except (Unsafe, OSError):
        return []
    out = []
    for line in text.splitlines():
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except ValueError:
            row = None
        out.append(row if isinstance(row, dict) else {"_unparsed": True})
    return out


def found(st, root, cid):
    """None when `cid` is a case, else the line to print: INCOMPLETE (named) or NOT FOUND."""
    ids, incomplete = scan(st) if good_id(cid) else ([], [])
    if cid in incomplete:
        return incomplete_line(root, cid)
    return None if cid in ids else "NOT FOUND (or not a valid id): %s" % cid


def incomplete_line(root, cid):
    return "INCOMPLETE %s - no case.json (an add failed or is running); not a case: %s" % (cid, os.path.join(root, cid))


def complete(r):
    """S1 FIX 1 M5: a record counts only when it has a model, a verdict (pass or fail) and a date. Any other row
    (unparsable, sparse, wrong verdict) is kept on disk, shown by show, counted as invalid by list, and never
    makes a case evaluated for a model."""
    return (isinstance(r, dict) and not r.get("_unparsed") and isinstance(r.get("model"), str) and r["model"].strip() != ""
            and r.get("verdict") in ("pass", "fail") and isinstance(r.get("at"), str) and r["at"].strip() != "")


class Locked(Exception):
    pass



def _lock_file_ok(fd, st):
    """S1 FIX 2 M3: the locked descriptor is a plain file with one name, and the store's lock name still leads to it."""
    f = os.fstat(fd)
    if not stat.S_ISREG(f.st_mode) or f.st_nlink != 1:
        raise Unsafe("%s is not a plain file with one name (names %d) - the lock is not taken" % (LOCK_NAME, f.st_nlink))
    lst = st.lstat(LOCK_NAME)
    if lst is None or _is_link(lst) or (lst.st_dev, lst.st_ino) != (f.st_dev, f.st_ino):
        raise Unsafe("%s changed while the lock was taken - the lock is not taken" % LOCK_NAME)


class StoreLock(object):
    """S1 FIX 2 M3: the writers' lock on ONE descriptor, opened through the store's handle (FIX 3) - read-only, no link
    followed, never written - locked (flock / msvcrt; the OS ends it with the process), then checked (mutual
    exclusion). Nothing opens it twice. Not javis_lock.FileLock: it re-opens its path following links and empties it."""

    def __init__(self, st):
        self.st, self.fd = st, None

    def acquire(self, timeout):
        """True when held; False when another writer held it for `timeout` seconds; raises Unsafe / OSError."""
        deadline = time.time() + max(0.0, timeout)
        while True:
            fd = self.st.open(LOCK_NAME, os.O_RDONLY | os.O_CREAT)
            try:
                if fcntl is not None:
                    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                else:
                    msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
            except OSError:
                os.close(fd)                                # another writer holds it
                if time.time() >= deadline:
                    return False
                time.sleep(0.05)
                continue
            self.fd = fd
            try:
                _lock_file_ok(fd, self.st)
            except BaseException:
                self.release()
                raise
            return True

    def release(self):
        fd, self.fd = self.fd, None
        if fd is None:
            return
        if fcntl is None:
            try:
                os.lseek(fd, 0, os.SEEK_SET)
                msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
            except OSError:
                pass
        os.close(fd)                                        # flock ends with the descriptor


def locked(st, timeout):
    lk = StoreLock(st)
    try:
        held = lk.acquire(timeout)
    except (Unsafe, OSError) as e:
        raise Locked("REFUSED: %s - nothing written" % e)
    if not held:
        raise Locked("LOCKED: another writer holds %s (waited %.1f s) - nothing written"
                     % (os.path.join(st.path, LOCK_NAME), max(0.0, timeout)))
    return lk


def cmd_add(a, root):
    """S1 FIX 3 (ADDENDUM-3 rules 1-5): ONE exclusive create at the final place, every file through its handle,
    case.json last, ADDED only after the read-back AND the name -> handle identity; nothing is removed or renamed; no
    lock (nothing shared is written). Ruled residual (RULING-S1-SMARTWORK-FIX3-DESIGN point 2): another process can
    move an EMPTY folder under the id between mkdirat and openat - nothing is removed, nothing is renamed, and ADDED
    is true of what sits at the final place."""
    if not good_id(a.id):
        print("REFUSED: id must fully match %s" % ID_RE.pattern)
        return 1
    task, why = input_text("task", a.task_file)
    if why is None:
        expect, why = input_text("expect", a.expect_file)
    if why is not None:
        print("REFUSED: " + why)
        return 1
    if not a.judge.strip() or not a.failed_on.strip():
        print("REFUSED: --judge and --failed-on must not be empty")
        return 1
    case = {"id": a.id, "added": now(), "failed_on": a.failed_on, "judge": a.judge,
            "task_sha256": sha256_bytes(task), "expect_sha256": sha256_bytes(expect)}
    files = (("task.md", task), ("expect.md", expect),
             ("case.json", (json.dumps(case, ensure_ascii=False, indent=1) + "\n").encode("utf-8")))   # case.json LAST
    d = os.path.join(root, a.id)
    try:
        st = Folder.store(root, create=True)
        try:
            st.mkdir(a.id)
        except FileExistsError:
            print("REFUSED: case exists (complete or incomplete) - nothing is overwritten: %s" % d)
            return 1
    except (OSError, Unsafe) as e:
        print("REFUSED: %s - nothing written" % e)
        return 1
    try:
        cf = st.sub(a.id)
        if cf.names():
            raise Unsafe("%s is not the empty folder this add made" % d)
        for name, data in files:
            write_new(cf, name, data)
        for f in (cf, st):
            if f.fd is not None:
                os.fsync(f.fd)
        for name, data in files:
            if cf.read(name) != data:
                raise OSError("%s does not read back as written" % name)
    except (OSError, Unsafe) as e:
        print("REFUSED: could not complete the case (%s) - the INCOMPLETE folder is left at %s (not a case; nothing "
              "was removed)" % (e, d))
        return 1
    why = published(st, a.id, cf, d)               # S1 FIX 4/5: ADDED only where the printed path d holds it
    if why is not None:
        print("REFUSED: the case was written whole, but %s - no success is reported; nothing was removed" % why)
        return 1
    print("ADDED %s (failed on %s) -> %s" % (a.id, a.failed_on, d))
    return 0


def cmd_list(a, root):
    st = store_or_none(root)
    ids, incomplete = scan(st)
    print("evalbox %s | cases %d" % (root, len(ids)))
    damaged = 0
    for cid in ids:
        case, why, cf = case_state(st, cid)
        allr = runs(cf)
        rs = [r for r in allr if complete(r)]
        bad = len(allr) - len(rs)
        last = rs[-1] if rs else None
        state = "ok" if why is None else "DAMAGED (%s)" % why
        if why is not None:
            damaged += 1
        print("  %-28s failed_on=%-18s runs=%d last=%s %s%s" % (
            cid, (case or {}).get("failed_on", "?"), len(rs),
            ("%s %s %s" % (last.get("model"), last.get("verdict"), str(last.get("at"))[:10])) if last else "-",
            state, (" invalid_rows=%d (kept, not counted)" % bad) if bad else ""))
    for cid in incomplete:
        print("  " + incomplete_line(root, cid))
    return 1 if damaged else 0


def cmd_show(a, root):
    st = store_or_none(root)
    miss = found(st, root, a.id)
    if miss:
        print(miss)
        return 1
    case, why, cf = case_state(st, a.id)
    print(json.dumps(case, ensure_ascii=False, indent=1) if case is not None else "case.json unreadable")
    for name in CASE_FILES:
        print("----- %s" % name)
        try:
            if cf is None:
                raise Unsafe("no case folder")
            print(cf.read(name).decode("utf-8", "replace").rstrip())     # S1 FIX 4: the folder case_state checked
        except (OSError, Unsafe) as e:
            print("(unreadable: %s)" % type(e).__name__)
    rs = runs(cf)
    print("----- runs %d" % len(rs))
    for r in rs:
        print(json.dumps(r, ensure_ascii=False))
    if why is not None:
        print("DAMAGED: %s" % why)
        return 1
    return 0


def cmd_record(a, root):
    st = store_or_none(root)
    miss = found(st, root, a.id)
    if miss:
        print(miss + (" - no verdict is recorded" if miss.startswith("INCOMPLETE") else ""))
        return 1
    if not a.model.strip():
        print("REFUSED: --model must not be empty")
        return 1
    row = {"at": now(), "model": a.model, "verdict": a.verdict, "note": a.note or ""}
    if a.evidence:
        data, why = input_text("evidence", a.evidence)
        if why is not None:
            print("REFUSED: a verdict is not sealed on an empty or unreadable evidence file - " + why)
            return 1
        row["evidence"] = os.path.abspath(a.evidence)
        row["evidence_sha256"] = sha256_bytes(data)
    try:
        lk = locked(st, a.lock_timeout)
    except Locked as e:
        print(str(e))
        return 1
    try:
        _, why, cf = case_state(st, a.id)
        if why is not None:
            print("REFUSED: case %s is DAMAGED (%s) - no verdict is recorded on it" % (a.id, why))
            return 1
        line = (json.dumps(row, ensure_ascii=False) + "\n").encode("utf-8")
        try:
            fd = cf.open("runs.jsonl", os.O_RDWR | os.O_APPEND | os.O_CREAT)    # S1 FIX 4: the folder just checked
        except (Unsafe, OSError) as e:
            print("REFUSED: %s - no verdict is recorded" % e)
            return 1
        try:
            size = os.fstat(fd).st_size
            if size:
                os.lseek(fd, size - 1, os.SEEK_SET)
                if os.read(fd, 1) != b"\n":
                    line = b"\n" + line   # a torn last line stays its own line
            try:
                write_all(fd, line)                # M4: all bytes, then read back what was stored
                os.fsync(fd)
                ok = read_back(fd, size, len(line) + 1) == line
                why = "the stored row differs from the given row"
            except OSError as e:
                ok, why = False, str(e)
            if not ok:
                print("FAILED: the verdict was not stored whole (%s) - the earlier rows are untouched; a partial row, if "
                      "any, stays as an unreadable line (shown by show, never counted)" % why)
                return 1
        finally:
            os.close(fd)
        why = published(st, a.id, cf)              # S1 FIX 4 (M42): RECORDED only where <root>/<id> holds that case
        if why is not None:
            print("REFUSED: the verdict was stored in the case folder this command checked, but %s - no success is "
                  "reported; nothing was removed" % why)
            return 1
    finally:
        lk.release()
    print("RECORDED %s %s %s" % (a.id, a.model, a.verdict))
    return 0


def cmd_due(a, root):
    st = store_or_none(root)
    ids, incomplete = scan(st)
    due, damaged = [], []
    for cid in ids:
        _, why, cf = case_state(st, cid)
        if why is not None:
            damaged.append((cid, why))
        elif not any(complete(r) and r["model"] == a.model for r in runs(cf)):
            due.append(cid)
    print("due for model %s: %d of %d" % (a.model, len(due), len(ids)))
    for cid in due:
        print("  " + cid)
    for cid in incomplete:
        print("  " + incomplete_line(root, cid))
    if damaged:
        print("DAMAGED, not runnable until fixed or re-added: %d" % len(damaged))
        for cid, why in damaged:
            print("  %s (%s)" % (cid, why))
        return 1
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(prog="javis_evalbox.py", description=__doc__.split("\n")[0])
    ap.add_argument("--root", help="store folder, inside <home>/.cys/state/ (default <home>/.cys/state/evalbox)")
    sub = ap.add_subparsers(dest="cmd")
    p = sub.add_parser("add")
    p.add_argument("--id", required=True)
    p.add_argument("--task-file", required=True)
    p.add_argument("--expect-file", required=True)
    p.add_argument("--judge", required=True, help="how to judge the result")
    p.add_argument("--failed-on", required=True, help="model id the task failed on")
    sub.add_parser("list")
    p = sub.add_parser("show")
    p.add_argument("id")
    p = sub.add_parser("record")
    p.add_argument("id")
    p.add_argument("--model", required=True)
    p.add_argument("--verdict", required=True, choices=["pass", "fail"])
    p.add_argument("--evidence")
    p.add_argument("--note")
    p.add_argument("--lock-timeout", type=float, default=10.0)
    p = sub.add_parser("due")
    p.add_argument("--model", required=True)
    a = ap.parse_args(argv)
    if not a.cmd:
        ap.print_help()
        return 2
    root, why = resolve_root(a.root)
    if why is not None:
        print("REFUSED: " + why)
        return 1
    return {"add": cmd_add, "list": cmd_list, "show": cmd_show, "record": cmd_record, "due": cmd_due}[a.cmd](a, root)


if __name__ == "__main__":
    sys.exit(main())
