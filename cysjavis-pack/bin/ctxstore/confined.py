"""confined - FIX 1 M1: every write into the store, and every read of a record that is about to be rewritten, goes
through ONE directory handle opened on the store root the lane key validated - never through a path name.

  - each component below the root is opened O_NOFOLLOW|O_DIRECTORY: a link (to anywhere) or a non-directory is refused
  - a component '', '.', '..' or one holding '/' or NUL is refused: a role name taken from the sources cannot climb out
  - when a write starts, the root's name must still lead to the handle that was validated (a swapped root is refused);
    a write already under way lands in the validated directory itself, never at a new name
  - a temporary file gets a random name and is created O_CREAT|O_EXCL|O_NOFOLLOW: a name planted in advance
    (a link, a file) is never opened, so nothing is written through it
  - a record file that is a link or not a regular file is neither read nor replaced: refused
  - path: the place as the FILESYSTEM names it (F_GETPATH on the open handle), so on a case-insensitive volume a second
    spelling of another lane's folder is checked under the filesystem's own spelling, not the caller's
POSIX only (the lane key already refuses other platforms).
"""
import ctypes
import errno
import fcntl
import os
import secrets
import stat

_CLOEXEC = getattr(os, "O_CLOEXEC", 0)
_DIR = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | _CLOEXEC


class Refused(Exception):
    pass


RENAME_SWAP = 0x00000002      # <stdio.h> renameatx_np flags (macOS)
RENAME_EXCL = 0x00000004


def _renameat(dfd, a, b, flags):
    """renameatx_np(dfd, a, dfd, b, flags) - two names in one held folder; OSError (FileExistsError,
    FileNotFoundError, ...) on failure, Refused when the call does not exist here."""
    try:
        f = ctypes.CDLL(None, use_errno=True).renameatx_np
    except (OSError, AttributeError):
        raise Refused("renameatx_np is not available here - a record cannot be swapped safely")
    f.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
    f.restype = ctypes.c_int
    if f(dfd, os.fsencode(a), dfd, os.fsencode(b), flags) != 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e), a)


def fd_path(fd):
    """The path the filesystem gives an open handle (macOS F_GETPATH; /proc on Linux)."""
    if hasattr(fcntl, "F_GETPATH"):
        buf = fcntl.fcntl(fd, fcntl.F_GETPATH, bytes(1024))
        return os.fsdecode(buf.split(b"\0", 1)[0])
    p = "/proc/self/fd/%d" % fd
    if os.path.islink(p):
        return os.readlink(p)
    raise Refused("cannot name an open directory on this platform (no F_GETPATH, no /proc)")


class At(str):
    """FIX 2: a file name inside a HELD folder. Its string value is the full path (for messages, and what a test
    wrapper sees and compares); the real steps use .dfd and .name only, so the folder is never reached by its path."""

    def __new__(cls, dfd, name, path):
        v = str.__new__(cls, path)
        v.dfd, v.name = dfd, name
        return v


def _ident(st):
    return (st.st_dev, st.st_ino)


def _plain(c, whole):
    if c in ("", ".", "..") or "/" in c or "\0" in c:
        raise Refused("%s: component %r is not a plain name - refused" % (whole, c))


def _open_existing(path):
    """(fd of the nearest existing directory at or above realpath(path), missing components below it)."""
    anc, missing = os.path.realpath(path), []
    while True:
        try:
            return os.open(anc, _DIR), anc, missing
        except FileNotFoundError:
            anc, tail = os.path.split(anc)
            if not tail:
                raise Refused("%s: no existing directory above it" % path)
            missing.insert(0, tail)
        except OSError as e:
            raise Refused("%s: %s is a link or not a directory (%s) - refused" % (path, anc, e.strerror))


def canonical(path):
    """The filesystem's own spelling of path (links resolved; the part that does not exist yet kept as given)."""
    fd, _anc, missing = _open_existing(path)
    try:
        for c in missing:
            _plain(c, path)
        real = fd_path(fd)
    finally:
        os.close(fd)
    return os.path.join(real, *missing) if missing else real


class Root(object):
    """The validated store root. Holds a handle on the nearest existing directory; creates nothing until a write."""

    def __init__(self, path):
        self._anchor, anc, missing = _open_existing(path)
        try:
            for c in missing:
                _plain(c, path)
            self._anchor_path = fd_path(self._anchor)
            self._anchor_id = _ident(os.fstat(self._anchor))
        except BaseException:
            os.close(self._anchor)
            raise
        self._missing = missing
        self.given = os.path.realpath(path)
        self.path = os.path.join(self._anchor_path, *missing) if missing else self._anchor_path
        self._fd = None

    @classmethod
    def held(cls, fd):
        """FIX 2 / S7: a Root on a directory handle that is already open (it takes the handle over). Its path is the
        filesystem's own name for the handle; nothing is reopened by a name given by a caller."""
        r = cls.__new__(cls)
        try:
            r._anchor = fd
            r._anchor_path = fd_path(fd)
            r._anchor_id = _ident(os.fstat(fd))
        except BaseException:
            os.close(fd)
            raise
        r._missing = []
        r.given = r.path = r._anchor_path
        r._fd = None
        return r

    def close(self):
        for fd in (self._fd, self._anchor):
            if fd is not None:
                os.close(fd)
        self._fd = self._anchor = None

    def fd(self):
        """The root's own directory handle (the root is created first when it does not exist yet)."""
        return self._root()

    def handle(self):
        """FIX 2 / S4: the held handle itself, WITHOUT the by-name check of _root() - for a folder that is only READ
        through its handle (a later folder under the same name is not looked at)."""
        if self._fd is not None:
            return self._fd
        return self._anchor if not self._missing else self._root()

    def held_parent(self):
        """FIX 2 / S1: the directory that holds the store root, as a held Root reached FROM the validated handle -
        '..' of the root's own handle, or the components between the anchor and the root (created when absent) -
        never by the parent's path name: a parent renamed or replaced by a link after the lane check is not followed."""
        if self._fd is not None or not self._missing:
            base = self._fd if self._fd is not None else self._anchor
            try:
                fd = os.open("..", _DIR, dir_fd=base)
            except OSError as e:
                raise Refused("%s: the folder holding the store root cannot be opened (%s) - refused"
                              % (self.path, e.strerror))
        else:
            fd = os.dup(self._anchor)
            for c in self._missing[:-1]:
                fd = self._step(fd, c, True, self.path)
        return Root.held(fd)

    # -- the handle ------------------------------------------------------------------------------------------
    def check(self):
        """Refuse if the root's name no longer leads to the handle that was validated. Reads only."""
        if self._fd is not None:
            name, want = self.path, _ident(os.fstat(self._fd))
        else:
            name, want = self._anchor_path, self._anchor_id
        try:
            st = os.stat(name, follow_symlinks=False)
        except OSError as e:
            raise Refused("store root %s is gone after the lane check (%s) - refused" % (name, e.strerror))
        if not stat.S_ISDIR(st.st_mode) or _ident(st) != want:
            raise Refused("store root %s was replaced after the lane check - refused" % name)

    def _root(self):
        self.check()
        if self._fd is None:
            cur = os.dup(self._anchor)
            for c in self._missing:
                cur = self._step(cur, c, True, self.path)
            self._fd = cur
            self.check()
        return self._fd

    def _step(self, cur, c, create, whole):
        """Open component c below handle cur (closing cur). None when absent and not create."""
        try:
            _plain(c, whole)
            try:
                return os.open(c, _DIR, dir_fd=cur)
            except FileNotFoundError:
                if not create:
                    return None
            try:
                os.mkdir(c, 0o777, dir_fd=cur)
            except FileExistsError:
                pass
            return os.open(c, _DIR, dir_fd=cur)
        except OSError as e:
            raise Refused("%s: %r below the store root is a link or not a directory (%s) - refused"
                          % (whole, c, e.strerror))
        finally:
            os.close(cur)

    def _parts(self, path):
        for base in (self.given, self.path):
            b = base.rstrip(os.sep) + os.sep
            if path.startswith(b):
                comps = path[len(b):].split(os.sep)
                for c in comps:
                    _plain(c, path)
                return comps
        raise Refused("%s is outside the store root %s - refused" % (path, self.path))

    def _dir_of(self, comps, create, whole):
        cur = os.dup(self._root())
        for c in comps[:-1]:
            cur = self._step(cur, c, create, whole)
            if cur is None:
                return None
        return cur

    # -- reads and writes ------------------------------------------------------------------------------------
    def read_text(self, path, errors="strict"):
        """Text of a record below the root, or None if it does not exist. A link or non-regular file: Refused."""
        comps = self._parts(path)
        d = self._dir_of(comps, False, path)
        if d is None:
            return None
        try:
            try:
                fd = os.open(comps[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | _CLOEXEC, dir_fd=d)
            except FileNotFoundError:
                return None
            except OSError as e:
                raise Refused("%s is a link or cannot be opened (%s) - refused" % (path, e.strerror))
            with os.fdopen(fd, "rb") as fh:
                if not stat.S_ISREG(os.fstat(fh.fileno()).st_mode):
                    raise Refused("%s is not a regular file - refused" % path)
                return fh.read().decode("utf-8", errors)
        finally:
            os.close(d)

    def write_text(self, path, text):
        """Replace (or create) a record below the root: exclusive random temp in the same directory, then rename."""
        comps = self._parts(path)
        d = self._dir_of(comps, True, path)
        name = comps[-1]
        try:
            try:
                st = os.stat(name, dir_fd=d, follow_symlinks=False)
                if not stat.S_ISREG(st.st_mode):
                    raise Refused("%s exists and is a link or not a regular file - not replaced" % path)
            except FileNotFoundError:
                pass
            tmp = ".%s.%d.%s.tmp" % (name, os.getpid(), secrets.token_hex(6))
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | _CLOEXEC, 0o666, dir_fd=d)
            try:
                with os.fdopen(fd, "wb") as fh:
                    fh.write(text.encode("utf-8"))
                os.rename(tmp, name, src_dir_fd=d, dst_dir_fd=d)
            except BaseException:
                try:
                    os.unlink(tmp, dir_fd=d)
                except OSError:
                    pass
                raise
        finally:
            os.close(d)
        return path

    def swap_text(self, path, text, expect, stamp):
        """FIX 2 / S9: replace a record that was READ as `expect` (None: it was absent) without losing a write made
        after that read. Our text goes in by an atomic swap (RENAME_SWAP; RENAME_EXCL when it was absent), so the record
        is never missing. The file swapped out is compared with what was read: the same bytes -> it is unlinked (ours is
        the record); different (someone - a seat - wrote in between) -> swapped back, so THEIR version is the record
        again, and ours is kept under <name>.fold-not-applied-<stamp>[.n] (never unlinked: a writer may hold it).
        Returns None when ours is the record, else the path where ours was kept. Remaining window, stated: a write
        through a handle opened before the swap that lands after the comparison goes into the unlinked file."""
        comps = self._parts(path)
        d = self._dir_of(comps, True, path)
        name = comps[-1]
        try:
            try:
                st = os.stat(name, dir_fd=d, follow_symlinks=False)
                if not stat.S_ISREG(st.st_mode):
                    raise Refused("%s exists and is a link or not a regular file - not replaced" % path)
            except FileNotFoundError:
                pass
            tmp = ".%s.%d.%s.tmp" % (name, os.getpid(), secrets.token_hex(6))
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | _CLOEXEC, 0o666, dir_fd=d)
            try:
                with os.fdopen(fd, "wb") as fh:
                    fh.write(text.encode("utf-8"))
            except BaseException:
                os.unlink(tmp, dir_fd=d)            # still only our new bytes under a fresh hidden name
                raise
            if expect is None:
                try:
                    _renameat(d, tmp, name, RENAME_EXCL)
                    return None
                except FileExistsError:                 # made after our read: not ours to replace
                    return self._keep(d, tmp, name, stamp, path)
            try:
                _renameat(d, tmp, name, RENAME_SWAP)
            except FileNotFoundError:                   # removed after our read: ours becomes the record
                try:
                    _renameat(d, tmp, name, RENAME_EXCL)
                    return None
                except FileExistsError:
                    return self._keep(d, tmp, name, stamp, path)
            try:
                rfd = os.open(tmp, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | _CLOEXEC, dir_fd=d)
                with os.fdopen(rfd, "rb") as fh:
                    prev = fh.read()
            except OSError:
                prev = None
            if prev == expect.encode("utf-8"):
                os.unlink(tmp, dir_fd=d)                # exactly what was read and merged: nothing is lost
                return None
            _renameat(d, tmp, name, RENAME_SWAP)        # theirs is the record again; ours is at tmp
            return self._keep(d, tmp, name, stamp, path)
        finally:
            os.close(d)

    def _keep(self, d, tmp, name, stamp, path):
        stem = "%s.fold-not-applied-%s" % (name, stamp)
        for i in range(100):
            cand = stem if i == 0 else "%s.%d" % (stem, i)
            try:
                _renameat(d, tmp, cand, RENAME_EXCL)
                return os.path.join(os.path.dirname(path), cand)
            except FileExistsError:
                continue
        return os.path.join(os.path.dirname(path), tmp)

    def make_dir_held(self, name):
        """FIX 2 / S7: a directory directly below the root (created if absent; a link there is refused), returned as a
        held Root on the handle that made it - the caller never reaches it by name."""
        return Root.held(self._step(os.dup(self._root()), name, True, os.path.join(self.path, name)))

    def make_dir(self, name):
        """A directory directly below the root (created if absent; a link there is refused). Its filesystem path."""
        r = self.make_dir_held(name)
        try:
            return r.path
        finally:
            r.close()

    def make_unique_dir_held(self, prefix):
        """FIX 2 / S7: a NEW directory below the root, exclusive (never an existing one), returned as a held Root."""
        root = self._root()
        for _ in range(16):
            name = prefix + secrets.token_hex(6)
            try:
                os.mkdir(name, 0o700, dir_fd=root)
            except FileExistsError:
                continue
            fd = self._step(os.dup(root), name, False, os.path.join(self.path, name))
            if fd is None:
                raise Refused("%s vanished right after it was created - refused" % os.path.join(self.path, name))
            r = Root.held(fd)
            r.name = name
            return r
        raise Refused("could not create a unique directory below %s" % self.path)

    def make_unique_dir(self, prefix):
        """A NEW directory below the root, exclusive (never an existing one). Its filesystem path."""
        r = self.make_unique_dir_held(prefix)
        try:
            return r.path
        finally:
            r.close()


def read_nofollow(path, errors="replace"):
    """Read a file whose LAST component must not be a link (callers that walk by name, e.g. derived folds)."""
    return read_nofollow_bytes(path).decode("utf-8", errors)


def read_nofollow_bytes(path):
    """FIX 2 / S13: read_nofollow's bytes - one open, one read; the caller decides and counts from these."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | _CLOEXEC)
    except OSError as e:
        if e.errno == errno.ENOENT:
            raise
        raise Refused("%s is a link or cannot be opened (%s) - refused" % (path, e.strerror))
    with os.fdopen(fd, "rb") as fh:
        if not stat.S_ISREG(os.fstat(fh.fileno()).st_mode):
            raise Refused("%s is not a regular file - refused" % path)
        return fh.read()
