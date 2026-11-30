#!/usr/bin/env python3
"""javis_safe_io - the one checked way to read and write a file another process could have planted.

Every guard refuses by raising Refused (an OSError); none falls back to a weaker open.
  read_regular(path, cap, deadline=None, owned_dir=None) -> bytes  a regular file only, at most cap bytes
  read_regular_supervised(path, cap, deadline, owned_dir=None) -> bytes  the same, answered by deadline (automatic callers)
  open_regular(path, deadline=None, owned_dir=None)      -> fd     the same checks; the caller reads with its own bound
  append_owned(path, data, owned_dir, mode=0o644, fsync=False) -> int  append inside owned_dir, no link / hard link
  open_append(path, owned_dir, mode=0o644)        -> fd     append_owned's checks; the fd goes to a child (a log)
  write_atomic(path, data, owned_dir, mode=0o644) -> None   temp + fsync + replace inside owned_dir
  retry_birth(open_once) -> its result            a create-or-open below a folder handle, again while it says ENOENT
  is_platform_unsupported(err) -> bool  / warn_unsupported_once(what)  the one platform check + its one notice line
  connect_sqlite_ro(path, timeout, owned_dir=None) -> sqlite3.Connection  read-only, bound to the checked file
  is_cloud_path(path, home=None)                  -> bool   lexical test for iCloud / cloud-sync roots
  resolve_local(path, home=None, follow_leaf=True) -> str   realpath that never lstats inside a cloud root

owned_dir is the caller's trusted root (a pack, a project): it is opened O_NOFOLLOW|O_DIRECTORY and must be the
directory its lstat saw (st_dev, st_ino); every component below it is opened by dir_fd with O_NOFOLLOW, so no
component is followed. Pass the stable root, never the target's own dirname - that would trust an unchecked folder.
Without owned_dir a read checks the leaf only (no link, regular, the opened file is the one inspected): a read with no
owned root follows links the user placed in the folders above it, so every read under a pack, project or lane-state
root passes owned_dir.

deadline (an absolute time.monotonic() value) is checked before each step, after the open and after the last read,
so a call that ran past it ends Refused("deadline"), never as a success. Files we did not create are opened
O_NONBLOCK, so a FIFO or device never holds an open. A single local system call that blocks (lstat, open or read on
a stuck file system) CANNOT be interrupted: it returns late and is then refused. An automatic caller with a budget
(a hook) calls read_regular_supervised instead: the read runs in a worker thread and the caller gets
Refused("deadline") within its budget; at most one such stuck worker per process. connect_sqlite_ro likewise runs
SQLite's open in a thread and gives up at the timeout, leaving that thread behind.

Windows has no dir_fd: a create or an append by pathname after a component check could land in a folder swapped in
between, and no handle-bound path is tested here - so append_owned, write_atomic and connect_sqlite_ro refuse
("unsupported") on Windows. Reads lstat every component (with owned_dir) and the leaf, and check that the opened file
is the one inspected; the component walk itself is not bound to handles. Stdlib only, Python 3.6 syntax.
"""
import contextlib
import errno
import os
import posixpath
import secrets
import stat
import sys
import threading
import time

REASONS = ("link", "not-regular", "changed", "too-big", "deadline", "outside",
           "not-owned", "hard-link", "dataless", "no-identity", "unsupported", "cloud")
SF_DATALESS = 0x40000000              # macOS st_flags: the content was evicted to the cloud
FILE_ATTRIBUTE_REPARSE_POINT = 0x400  # Windows: symlink, junction or cloud placeholder
CHUNK = 1 << 20
CLOUD_ROOTS = ("Desktop", "Documents", "Library/Mobile Documents", "Library/CloudStorage")
MAX_LINKS = 40

_NT = os.name == "nt"
# os.replace uses rename's renameat() but is missing from supports_dir_fd, so rename stands for both.
_POSIX_OK = (not _NT
             and all(hasattr(os, n) for n in ("O_NOFOLLOW", "O_DIRECTORY", "O_NONBLOCK", "O_CLOEXEC"))
             and all(f in os.supports_dir_fd for f in (os.open, os.stat, os.unlink, os.rename)))
_NT_FLAGS = getattr(os, "O_BINARY", 0) | getattr(os, "O_NOINHERIT", 0)
_NT_WRITE = "Windows: no handle-bound create or append below a checked folder (no dir_fd), so it is refused"


class Refused(OSError):
    """A guard refused path. It is an OSError on purpose: call sites that catch OSError keep working."""

    def __init__(self, reason, path, detail=""):
        if reason not in REASONS:
            raise ValueError("unknown refusal reason %r" % (reason,))
        OSError.__init__(self, "refused (%s): %s: %s" % (reason, path, detail))
        self.reason, self.path, self.detail = reason, path, detail


# ---- pure decisions on stat-like objects: no I/O, so every platform's rules test anywhere ----

def check_not_link(st, path):
    """A symlink, or on Windows any reparse point (symlink, junction, cloud placeholder)."""
    if stat.S_ISLNK(st.st_mode) or getattr(st, "st_file_attributes", 0) & FILE_ATTRIBUTE_REPARSE_POINT:
        raise Refused("link", path, "is a link or reparse point")


def check_lstat(st, path):
    """lstat() of a file about to be opened: never open an evicted file, a link or a non-regular file."""
    if getattr(st, "st_flags", 0) & SF_DATALESS:
        raise Refused("dataless", path, "content is in the cloud; opening it would download it")
    check_not_link(st, path)
    if not stat.S_ISREG(st.st_mode):
        raise Refused("not-regular", path, "mode 0o%o" % st.st_mode)


def check_dir_component(st, path):
    """lstat() of a directory component below owned_dir (the Windows walk)."""
    check_not_link(st, path)
    if not stat.S_ISDIR(st.st_mode):
        raise Refused("not-regular", path, "a parent component is not a directory")


def check_same_file(lst, fst, path):
    """fstat() of the opened fd must be the very regular file that lstat() saw."""
    if not lst.st_ino or not fst.st_ino:
        raise Refused("no-identity", path, "the platform reports no file id")
    if not stat.S_ISREG(fst.st_mode) or (lst.st_dev, lst.st_ino) != (fst.st_dev, fst.st_ino):
        raise Refused("changed", path, "replaced between lstat and open")


def check_write_fstat(st, path, uid):
    """fstat() of an opened write target, before any byte is written. uid None = not checkable."""
    if getattr(st, "st_flags", 0) & SF_DATALESS:
        raise Refused("dataless", path, "content is in the cloud; writing would download it")
    if not stat.S_ISREG(st.st_mode):
        raise Refused("not-regular", path, "mode 0o%o" % st.st_mode)
    if st.st_nlink != 1:
        raise Refused("hard-link", path, "%d names share this file" % st.st_nlink)
    if uid is not None and st.st_uid != uid:
        raise Refused("not-owned", path, "owner uid %d, we are %d" % (st.st_uid, uid))


def _check_deadline(deadline, path):
    if deadline is not None and time.monotonic() >= deadline:
        raise Refused("deadline", path, "deadline passed")


def _require_platform(path):
    if not _NT and not _POSIX_OK:
        raise Refused("unsupported", path, "this platform cannot open without following links")


def _as_bytes(data):
    return data.encode("utf-8") if isinstance(data, str) else bytes(memoryview(data))


def _open(name, flags, mode, dir_fd, shown):
    """os.open, with the errnos that mean a guard said no turned into Refused."""
    try:
        return os.open(name, flags, mode, dir_fd=dir_fd)
    except OSError as e:
        if e.errno == errno.ELOOP:
            raise Refused("link", shown, "is a symbolic link")
        if e.errno in (errno.ENXIO, errno.EISDIR):  # ENXIO: a FIFO that has no reader
            raise Refused("not-regular", shown, os.strerror(e.errno))
        raise


BIRTH_TRIES = 16  # attempts in all of one create-or-open below a folder handle (retry_birth)


def retry_birth(open_once):
    """open_once() - ONE complete attempt: the caller's looks before the open AND its O_CREAT open below a folder handle
    - called again while it raises FileNotFoundError, BIRTH_TRIES times in all; the last error is the one raised.
    Why (measured, macOS 27.2): when processes create one new name below a dir_fd at the same moment, a loser's open
    fails ENOENT although the name is there (about half of two writers' first opens; path opens and O_EXCL opens are not
    affected), and its second try found it every time. With another process removing the name thousands of times a second
    the worst was 6 tries in 1.2 million opens. No sleep: 16 failing opens take well under a millisecond, and a folder
    that is really gone still ends in the same ENOENT. Every other error is raised at once."""
    for _ in range(BIRTH_TRIES - 1):
        try:
            return open_once()
        except FileNotFoundError:
            pass
    return open_once()


def _write_all(fd, data):
    view, done = memoryview(data), 0
    while done < len(view):
        n = os.write(fd, view[done:])
        if n <= 0:
            raise OSError(errno.EIO, "write returned %d" % n)
        done += n
    return done


def _lstat_at(name, dir_fd):
    """lstat of name in dir_fd, or None when there is no such entry."""
    try:
        return os.stat(name, dir_fd=dir_fd, follow_symlinks=False)
    except FileNotFoundError:
        return None


def _owned_parts(path, owned_dir):
    """(root, components below it) when path is lexically inside owned_dir, else Refused("outside")."""
    root = os.path.normpath(os.path.abspath(owned_dir))
    full = os.path.normpath(os.path.abspath(path))
    prefix = root if root.endswith(os.sep) else root + os.sep
    if len(full) <= len(prefix) or not os.path.normcase(full).startswith(os.path.normcase(prefix)):
        raise Refused("outside", path, "not inside %s" % root)
    return root, full[len(prefix):].split(os.sep)


def _open_dir(name, dir_fd, where):
    """A directory fd of name, never through a link: ELOOP, or ENOTDIR on a link (macOS), is Refused("link");
    ENOTDIR on anything else (a file, a FIFO) is Refused("not-regular")."""
    try:
        return os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=dir_fd)
    except OSError as e:
        if e.errno == errno.ELOOP:
            raise Refused("link", where, "a folder on the path is a link")
        if e.errno == errno.ENOTDIR:
            st = os.stat(name, dir_fd=dir_fd, follow_symlinks=False)
            if stat.S_ISLNK(st.st_mode):
                raise Refused("link", where, "a folder on the path is a link")
            raise Refused("not-regular", where, "a parent component is not a directory")
        raise


def _posix_parent(path, owned_dir):
    """(fd of the folder holding path's leaf, leaf name): owned_dir opened O_NOFOLLOW and identity-checked against
    its lstat, then each component below it opened by dir_fd with O_NOFOLLOW."""
    root, parts = _owned_parts(path, owned_dir)
    lst = os.lstat(root)
    check_not_link(lst, root)
    if not stat.S_ISDIR(lst.st_mode):
        raise Refused("not-regular", root, "owned_dir is not a directory")
    dfd = _open_dir(root, None, root)
    try:
        fst = os.fstat(dfd)
        if (lst.st_dev, lst.st_ino) != (fst.st_dev, fst.st_ino):
            raise Refused("changed", root, "owned_dir was replaced between lstat and open")
        where = root
        for part in parts[:-1]:
            where = os.path.join(where, part)
            nfd = _open_dir(part, dfd, where)
            os.close(dfd)
            dfd = nfd
        return dfd, parts[-1]
    except BaseException:
        os.close(dfd)
        raise


def _nt_target(path, owned_dir):
    """Windows has no dir_fd: lstat every component below owned_dir and refuse links/reparse points (reads only)."""
    root, parts = _owned_parts(path, owned_dir)
    where = root
    for part in parts[:-1]:
        where = os.path.join(where, part)
        check_dir_component(os.lstat(where), where)
    return os.path.join(where, parts[-1])


def open_regular(path, deadline=None, owned_dir=None):
    """A read-only fd of the regular file at path, after read_regular's checks (no link, no FIFO/device,
    not dataless, the opened file is the one inspected; with owned_dir also no linked folder below it). For callers
    that seek or read a bounded tail themselves; the fd is O_NONBLOCK (a regular file reads normally); the caller
    closes it."""
    _require_platform(path)
    _check_deadline(deadline, path)
    flags = os.O_RDONLY | (_NT_FLAGS if _NT else os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC)
    if owned_dir is not None and not _NT:
        pfd, name = _posix_parent(path, owned_dir)
        try:
            lst = _lstat_at(name, pfd)
            if lst is None:
                raise FileNotFoundError(errno.ENOENT, os.strerror(errno.ENOENT), path)
            check_lstat(lst, path)
            _check_deadline(deadline, path)
            fd = _open(name, flags, 0, pfd, path)
        finally:
            os.close(pfd)
    else:
        target = _nt_target(path, owned_dir) if owned_dir is not None else path
        lst = os.lstat(target)
        check_lstat(lst, path)
        _check_deadline(deadline, path)
        fd = _open(target, flags, 0, None, path)
    try:
        check_same_file(lst, os.fstat(fd), path)
        _check_deadline(deadline, path)  # an open that ran past the deadline is refused, not handed out
    except BaseException:
        os.close(fd)
        raise
    return fd


def read_regular(path, cap, deadline=None, owned_dir=None):
    """Bytes of the regular file at path, at most cap. deadline is an absolute time.monotonic() value or None.
    Without owned_dir only the leaf is checked: a read with no owned root follows links the user placed."""
    if cap < 0:
        raise ValueError("cap must be >= 0")
    fd = open_regular(path, deadline, owned_dir)
    try:
        chunks, got = [], 0
        while True:
            _check_deadline(deadline, path)
            try:
                block = os.read(fd, min(CHUNK, cap + 1 - got))  # st_size can lie: read at most cap + 1
            except BlockingIOError:  # O_NONBLOCK: not for a regular file in practice; wait out to the deadline
                if deadline is None:
                    raise
                time.sleep(0.001)
                continue
            if not block:
                _check_deadline(deadline, path)  # the last read ran past the deadline: refused, not a success
                return b"".join(chunks)
            chunks.append(block)
            got += len(block)
            if got > cap:
                raise Refused("too-big", path, "more than %d bytes" % cap)
    finally:
        os.close(fd)



_SUPERVISED = []                    # the worker of the last supervised read; at most one is ever running
_SUPERVISED_LOCK = threading.Lock()


def read_regular_supervised(path, cap, deadline, owned_dir=None):
    """read_regular for an AUTOMATIC caller with a time budget (a hook): the read runs in a worker thread joined until
    deadline, so the caller has its answer in budget even when lstat, open or read is stuck on a regular file (a call
    this module cannot interrupt) - Refused("deadline"); the stuck worker is left behind (a daemon thread). At most ONE
    such worker per process: while it is still stuck, a call is Refused("deadline") at once and starts no thread, so
    repeated stuck reads never pile up threads. No retry of any kind; every other result or refusal is read_regular's."""
    if deadline is None:
        raise ValueError("read_regular_supervised needs a deadline (use read_regular)")
    box = {}

    def run():
        try:
            box["data"] = read_regular(path, cap, deadline, owned_dir)
        except BaseException as e:  # handed to the caller's thread below
            box["err"] = e
    with _SUPERVISED_LOCK:
        if _SUPERVISED and _SUPERVISED[0].is_alive():
            raise Refused("deadline", path, "an earlier supervised read in this process is still stuck; no second worker")
        t = threading.Thread(target=run, name="safeio-read-supervised")
        t.daemon = True
        _SUPERVISED[:] = [t]
        t.start()
    t.join(max(0.0, deadline - time.monotonic()))
    if t.is_alive():
        raise Refused("deadline", path, "the read did not finish within the caller's budget (a stuck file system); its "
                                        "worker is left behind")
    if "err" in box:
        raise box["err"]
    return box["data"]


def open_append(path, owned_dir, mode=0o644):
    """An O_WRONLY|O_APPEND fd of path inside owned_dir after the append checks (no link, no FIFO/device, not dataless,
    one name only, our uid, every folder below owned_dir walked no-follow) - for a caller that hands the fd to a child
    process as its log. A new file is created with mode filtered by the umask. The caller closes the fd. Windows:
    refused ("unsupported")."""
    _require_platform(path)
    if _NT:
        raise Refused("unsupported", path, _NT_WRITE)
    pfd, name = _posix_parent(path, owned_dir)
    try:
        def look_and_open():
            lst = _lstat_at(name, pfd)
            if lst is not None:
                check_lstat(lst, path)  # dataless, a link, a FIFO or device: refused before it is ever opened
            return lst, _open(name, os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC,
                              mode, pfd, path)
        lst, fd = retry_birth(look_and_open)  # BIRTHRACE: another process creating path must not fail this append
        try:
            fst = os.fstat(fd)
            if lst is not None:
                check_same_file(lst, fst, path)
            check_write_fstat(fst, path, os.getuid())  # refuse before a byte is written or the fd handed out
        except BaseException:
            os.close(fd)
            raise
        return fd
    finally:
        os.close(pfd)


def append_owned(path, data, owned_dir, mode=0o644, fsync=False):
    """Append exactly data (bytes, or str as utf-8) to path inside owned_dir; returns bytes written. The checks are
    open_append's. fsync=True flushes the file to disk before returning."""
    data = _as_bytes(data)
    fd = open_append(path, owned_dir, mode)
    try:
        n = _write_all(fd, data)
        if fsync:
            os.fsync(fd)
        return n
    finally:
        os.close(fd)


def is_platform_unsupported(err):
    """The ONE check for 'this platform cannot do it safely' (Windows writes, a POSIX without dir_fd): True only for
    Refused("unsupported") - never for a refused FILE (a link, FIFO, hard link, linked folder) on a supported
    platform. A caller with a ruled raw fallback for an unsupported platform branches on this and nothing else."""
    return isinstance(err, Refused) and err.reason == "unsupported"


_UNSUPPORTED_SAID = []


def warn_unsupported_once(what, stream=None):
    """One stderr line per process the first time a caller takes its ruled pre-0.15.2 method because the platform is
    unsupported; later calls say nothing. Returns True when it printed."""
    if _UNSUPPORTED_SAID:
        return False
    _UNSUPPORTED_SAID.append(what)
    (stream or sys.stderr).write("safe-io unsupported on this platform - %s written with the pre-0.15.2 method\n" % what)
    return True



def _tmp_name(name):
    """write_atomic's temp name: "." + name + "." + 16 hex + ".tmp", the name part cut at a character boundary to at
    most 200 bytes so the whole stays within a 255-byte name limit (gemini r2 C-3); the random part keeps it unique."""
    stem = name
    while len(os.fsencode(stem)) > 200:
        stem = stem[:-1]
    return "." + stem + "." + secrets.token_hex(8) + ".tmp"


def write_atomic(path, data, owned_dir, mode=0o644):
    """Replace path inside owned_dir with exactly data. A link at path is replaced, not followed. Permissions never
    widen: an existing regular file keeps its own mode; a new file gets mode filtered by the caller's umask. The
    temp file holds that final mode before the first byte is written."""
    data = _as_bytes(data)
    _require_platform(path)
    if _NT:
        raise Refused("unsupported", path, _NT_WRITE)
    pfd, name = _posix_parent(path, owned_dir)
    tmp, created = _tmp_name(name), False
    try:
        cur = _lstat_at(name, pfd)
        if cur is not None and stat.S_ISDIR(cur.st_mode):
            raise Refused("not-regular", path, "is a directory")
        keep = stat.S_IMODE(cur.st_mode) & 0o777 if cur is not None and stat.S_ISREG(cur.st_mode) else None
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, mode & 0o777,
                     dir_fd=pfd)
        created = True
        try:
            # the kernel filtered mode by the umask at create: that, or the existing file's own mode, is final
            os.fchmod(fd, keep if keep is not None else stat.S_IMODE(os.fstat(fd).st_mode) & 0o777)
            _write_all(fd, data)
            os.fsync(fd)
        finally:
            os.close(fd)
        os.replace(tmp, name, src_dir_fd=pfd, dst_dir_fd=pfd)
        created = False
        os.fsync(pfd)
    except BaseException:
        if created:
            with contextlib.suppress(OSError):  # the error that brought us here is the one to raise
                os.unlink(tmp, dir_fd=pfd)
        raise
    finally:
        os.close(pfd)


def _open_fds():
    """{fd number: (st_dev, st_ino, st_mode)} of the process's open fds, or None where there is no fd table to list.
    The listing's own fd is closed by the time it returns, so only fds that still fstat are kept: otherwise its
    number would sit in a 'before' set and hide the next open that reuses it."""
    for d in ("/dev/fd", "/proc/self/fd"):
        try:
            names = os.listdir(d)
        except OSError:
            continue
        out = {}
        for n in names:
            if n.isdigit():
                try:
                    s = os.fstat(int(n))
                except OSError:
                    continue
                out[int(n)] = (s.st_dev, s.st_ino, s.st_mode)
        return out
    return None


def connect_sqlite_ro(path, timeout, owned_dir=None):
    """A read-only sqlite3 connection to the regular file at path (WAL included), bound to the file that was checked:
    the file is checked and held open first; SQLite then opens it by name in a thread joined for at most timeout
    seconds (a FIFO or a stuck open is Refused("deadline") and the thread is left behind); the connection is handed
    out only when one of the fds SQLite opened is that very file (st_dev, st_ino) - else Refused("changed"). The
    connection may be used from any thread (check_same_thread=False). POSIX only."""
    import sqlite3
    import threading
    try:
        from urllib.parse import quote
    except ImportError:  # pragma: no cover - Python 2 is not supported anyway
        raise Refused("unsupported", path, "no urllib.parse")
    _require_platform(path)
    if _NT:
        raise Refused("unsupported", path, "Windows: no fd table to bind SQLite's open to the checked file")
    deadline = time.monotonic() + timeout
    fd = open_regular(path, deadline, owned_dir)
    try:
        st = os.fstat(fd)
        ident = (st.st_dev, st.st_ino)
        before = _open_fds()
        if before is None:
            raise Refused("unsupported", path, "no fd table to bind SQLite's open to the checked file")
        uri = "file:%s?mode=ro" % quote(os.path.abspath(path), safe="/")
        box = {}

        def run():
            try:
                con = sqlite3.connect(uri, uri=True, timeout=timeout, check_same_thread=False)
                try:
                    con.execute("select count(*) from sqlite_master").fetchone()  # opens -wal / -shm too
                except BaseException:
                    con.close()
                    raise
                box["con"] = con
            except BaseException as e:  # handed to the caller's thread below
                box["err"] = e
        t = threading.Thread(target=run, name="safeio-sqlite-ro")
        t.daemon = True
        t.start()
        t.join(max(0.0, deadline - time.monotonic()))
        if t.is_alive():
            raise Refused("deadline", path, "SQLite did not open it within %.3g s (a FIFO or a stuck file system); "
                                            "its thread is left behind" % timeout)
        if "err" in box:
            raise box["err"]
        con = box["con"]
        try:
            after = _open_fds() or {}
            opened = set(v[:2] for n, v in after.items()
                         if stat.S_ISREG(v[2]) and before.get(n) != v)  # a new fd, or a reused number
            if ident not in opened:
                raise Refused("changed", path, "SQLite opened another file than the one checked")
        except BaseException:
            con.close()
            raise
        return con
    finally:
        os.close(fd)


# ---- cloud roots: a lexical test first, and a resolution that never lstats inside a cloud root ----

def _account_homes(home):
    """The home to test against: home, else $HOME; plus the account's own home (a rig HOME does not hide it)."""
    homes = [home if home else os.path.expanduser("~")]
    try:
        import pwd
        homes.append(pwd.getpwuid(os.getuid()).pw_dir)
    except (ImportError, KeyError, AttributeError):
        pass
    return homes


def _lex(path, home, mod):
    """Absolute, normalized spelling: ~ against home, Windows / and \\\\?\\ \\\\.\\ prefixes folded, POSIX leading // collapsed."""
    if mod is posixpath:
        if path == "~" or path.startswith("~/"):
            path = home + path[1:]
        else:
            path = mod.expanduser(path)
        p = mod.normpath(mod.abspath(path))
        return "/" + p.lstrip("/") if p.startswith("//") else p
    p = path.replace("/", "\\")
    if p == "~" or p.startswith("~\\"):
        p = home.replace("/", "\\") + p[1:]
    if p[:8].upper() == "\\\\?\\UNC\\":
        p = "\\\\" + p[8:]
    elif p[:4] in ("\\\\?\\", "\\\\.\\"):
        p = p[4:]
    return mod.normpath(mod.abspath(mod.expanduser(p)))


def _cloud_lexical(path, homes, mod, fold):
    """Pure: is path at or under a cloud root of any of homes, under path module mod (posixpath or ntpath)."""
    for h in homes:
        if not h:
            continue
        hp = _lex(h, h, mod)
        p = _lex(path, h, mod)
        if fold:
            p, hp = p.casefold(), hp.casefold()
        for name in CLOUD_ROOTS:
            root = mod.join(hp, *name.split("/"))
            if fold:
                root = root.casefold()
            if p == root or p.startswith(root.rstrip(mod.sep) + mod.sep):
                return True
    return False


def is_cloud_path(path, home=None):
    """True if path is at or under one of CLOUD_ROOTS of home (else $HOME) or of the account's own home. Purely
    lexical: no file system call on path. Every spelling is folded first (leading //, ~, ., .., case on macOS and
    Windows, \\\\?\\ prefixes on Windows)."""
    fold = sys.platform == "darwin" or os.name == "nt"  # case-insensitive volumes by default
    return _cloud_lexical(path, _account_homes(home), os.path, fold)


def resolve_local(path, home=None, follow_leaf=True, max_links=MAX_LINKS):
    """os.path.realpath(path) that never lstats at or below a cloud root: the path is tested lexically first, then
    resolved one component at a time with lstat, and every link destination is tested lexically before it is entered.
    Refused("cloud") when the path or a link destination is under a cloud root, Refused("link") after max_links links.
    Like realpath, a missing or unreadable component is kept as spelled. follow_leaf=False leaves a link at the last
    component unresolved. On Windows: the lexical test, then os.path.realpath (a junction is not followed by hand)."""
    homes = _account_homes(home)
    fold = sys.platform == "darwin" or os.name == "nt"

    def cloud(p):
        return _cloud_lexical(p, homes, os.path, fold)
    if cloud(path):
        raise Refused("cloud", path, "under a cloud root")
    if _NT:
        return os.path.realpath(path)
    rest = [c for c in _lex(path, homes[0], posixpath).split("/") if c]
    out, links = "/", 0
    while rest:
        name = rest.pop(0)
        if name == ".":
            continue
        if name == "..":
            out = posixpath.dirname(out)
            continue
        cand = posixpath.join(out, name)
        if cloud(cand):
            raise Refused("cloud", path, "%s is under a cloud root" % cand)
        if not rest and not follow_leaf:
            out = cand
            break
        try:
            st = os.lstat(cand)
        except OSError:  # missing or unreadable: kept as spelled, as realpath does
            out = cand
            continue
        if not stat.S_ISLNK(st.st_mode):
            out = cand
            continue
        links += 1
        if links > max_links:
            raise Refused("link", path, "more than %d links" % max_links)
        target = os.readlink(cand)
        if target.startswith("/"):
            out = "/"
        # the destination's components are walked like the rest: each prefix is tested before its lstat, so a
        # link into a cloud root is refused at the root's own name, never lstat-ed
        rest = [c for c in target.split("/") if c] + rest
    return out
