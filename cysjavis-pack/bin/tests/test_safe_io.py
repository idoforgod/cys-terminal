#!/usr/bin/env python3
"""test_safe_io.py - behavioural tests for javis_safe_io: every guard must really refuse.

Run (from the repo root):  python3 -I -B cysjavis-pack/bin/tests/test_safe_io.py -v
Every test runs under a 2 s SIGALRM watchdog, so a call that blocks on a FIFO fails instead of hanging.
Stdlib only; temp dirs come from tempfile; no network.
"""
import contextlib
import errno
import multiprocessing
import os
import secrets
import shutil
import signal
import stat
import sys
import tempfile
import time
import types
import unittest
from unittest import mock

BIN = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, BIN)
import javis_safe_io as sio  # noqa: E402

POSIX = os.name == "posix"
CASE_FOLDS = sys.platform == "darwin" or os.name == "nt"
UID = os.getuid() if hasattr(os, "getuid") else 0


def _can_symlink():
    d = tempfile.mkdtemp(prefix="safeio-probe-")
    try:
        os.symlink(os.path.join(d, "t"), os.path.join(d, "l"))
        return True
    except (OSError, NotImplementedError, AttributeError):
        return False
    finally:
        shutil.rmtree(d)


CAN_SYMLINK = _can_symlink()
DATALESS = 0x40000000
REPARSE = 0x400


class FakeStat(object):
    """A stat-like object for the pure decision functions."""

    def __init__(self, **kw):
        base = dict(st_mode=stat.S_IFREG | 0o644, st_dev=1, st_ino=2, st_nlink=1, st_uid=UID,
                    st_flags=0, st_file_attributes=0, st_size=0)
        base.update(kw)
        self.__dict__.update(base)


class Timeout(AssertionError):
    pass


def _alarm(signum, frame):
    raise Timeout("watchdog: the call ran for more than 2 s (blocked?)")


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="safeio-")
        self.owned = os.path.join(self.tmp, "owned")
        self.outside = os.path.join(self.tmp, "outside")
        os.mkdir(self.owned)
        os.mkdir(self.outside)
        self.cwd = os.getcwd()
        if hasattr(signal, "setitimer"):
            self._old_alarm = signal.signal(signal.SIGALRM, _alarm)
            signal.setitimer(signal.ITIMER_REAL, 2.0)

    def tearDown(self):
        if hasattr(signal, "setitimer"):
            signal.setitimer(signal.ITIMER_REAL, 0)
            signal.signal(signal.SIGALRM, self._old_alarm)
        os.chdir(self.cwd)
        shutil.rmtree(self.tmp)

    def o(self, *parts):
        return os.path.join(self.owned, *parts)

    def x(self, *parts):
        return os.path.join(self.outside, *parts)

    def put(self, path, data=b"OLD"):
        with open(path, "wb") as f:
            f.write(data)
        return path

    def get(self, path):
        with open(path, "rb") as f:
            return f.read()

    def sparse(self, path, size):
        with open(path, "wb") as f:
            f.truncate(size)
        return path

    def refused(self, reason, fn, *args, **kw):
        with self.assertRaises(sio.Refused) as cm:
            fn(*args, **kw)
        self.assertEqual(cm.exception.reason, reason, str(cm.exception))
        return cm.exception


class RefusedShape(Base):
    def test_refused_is_oserror_with_reason_and_path(self):
        self.assertTrue(issubclass(sio.Refused, OSError))
        e = sio.Refused("link", "/p/q", "why")
        self.assertEqual((e.reason, e.path), ("link", "/p/q"))
        self.assertEqual(str(e), "refused (link): /p/q: why")
        try:
            raise e
        except OSError as caught:  # call sites that catch OSError keep working
            self.assertIs(caught, e)

    def test_reasons_are_the_fixed_tokens(self):
        self.assertEqual(set(sio.REASONS), set("link not-regular changed too-big deadline outside not-owned "
                                               "hard-link dataless no-identity unsupported cloud".split()))
        self.assertRaises(ValueError, sio.Refused, "bogus", "/p")


@unittest.skipUnless(POSIX, "POSIX file types")
class ReadRegular(Base):
    def test_regular_file_is_read(self):
        self.assertEqual(sio.read_regular(self.put(self.o("f"), b"hello"), 100), b"hello")

    def test_fifo_refused_fast(self):
        os.mkfifo(self.o("fifo"))
        self.refused("not-regular", sio.read_regular, self.o("fifo"), 100)

    def test_dev_zero_refused(self):
        self.refused("not-regular", sio.read_regular, "/dev/zero", 4096)

    def test_symlink_refused(self):
        os.symlink(self.put(self.x("t")), self.o("l"))
        self.refused("link", sio.read_regular, self.o("l"), 100)

    def test_link_swapped_in_after_lstat_is_not_followed(self):
        os.symlink("/dev/zero", self.o("l"))  # lstat (faked) saw a regular file; the open finds a link
        with mock.patch.object(os, "lstat", lambda *a, **kw: FakeStat()):
            self.refused("link", sio.read_regular, self.o("l"), 4096)

    def test_sparse_cap_plus_one_too_big_and_read_stops(self):
        cap = 3 * sio.CHUNK + 5
        p = self.sparse(self.o("big"), cap + 1)
        real, seen = os.read, [0]

        def counting(fd, n):
            block = real(fd, n)
            seen[0] += len(block)
            return block
        with mock.patch.object(os, "read", counting):
            self.refused("too-big", sio.read_regular, p, cap)
        self.assertLessEqual(seen[0], cap + 1)

    def test_huge_sparse_not_read_whole(self):
        p = self.sparse(self.o("huge"), 256 * 1024 * 1024)
        real, seen = os.read, [0]

        def counting(fd, n):
            block = real(fd, n)
            seen[0] += len(block)
            return block
        with mock.patch.object(os, "read", counting):
            self.refused("too-big", sio.read_regular, p, sio.CHUNK)
        self.assertLessEqual(seen[0], sio.CHUNK + 1)

    def test_exactly_cap_ok(self):
        cap = 2 * sio.CHUNK + 3
        self.assertEqual(len(sio.read_regular(self.sparse(self.o("f"), cap), cap)), cap)

    def test_deadline_already_past(self):
        self.refused("deadline", sio.read_regular, self.put(self.o("f")), 100, deadline=time.monotonic() - 1)

    def test_deadline_between_chunks(self):
        p = self.sparse(self.o("f"), 3 * sio.CHUNK)
        real_read, did_read = os.read, [False]

        def reading(fd, n):
            did_read[0] = True
            return real_read(fd, n)

        def clock():  # time passes only once the first chunk has been read
            return 100.0 if did_read[0] else 0.0
        with mock.patch.object(os, "read", reading), mock.patch.object(time, "monotonic", clock):
            self.refused("deadline", sio.read_regular, p, 10 * sio.CHUNK, deadline=50.0)
        self.assertTrue(did_read[0])

    def test_dataless_never_opened(self):
        p = self.put(self.o("f"))
        opened = []
        real_open = os.open

        def recording_open(*a, **kw):
            opened.append(a[0])
            return real_open(*a, **kw)
        with mock.patch.object(os, "lstat", lambda *a, **kw: FakeStat(st_flags=DATALESS)), \
                mock.patch.object(os, "open", recording_open):
            self.refused("dataless", sio.read_regular, p, 100)
        self.assertEqual(opened, [])


@unittest.skipUnless(POSIX, "POSIX file types")
class AppendOwned(Base):
    def test_appends_exact_bytes_and_str(self):
        self.assertEqual(sio.append_owned(self.o("f"), "hé", self.owned), 3)
        self.assertEqual(sio.append_owned(self.o("f"), b"!", self.owned), 1)
        self.assertEqual(self.get(self.o("f")), "hé!".encode("utf-8"))

    def test_nested_dirs_ok_and_linked_owned_dir_refused(self):
        os.makedirs(self.o("a", "b"))
        sio.append_owned(self.o("a", "b", "f"), b"x", self.owned)
        self.assertEqual(self.get(self.o("a", "b", "f")), b"x")
        # FIX1 S1: owned_dir is opened O_NOFOLLOW - a link standing in for it is refused, not trusted
        alias = os.path.join(self.tmp, "alias")
        os.symlink(self.owned, alias)
        self.refused("link", sio.append_owned, os.path.join(alias, "a", "b", "f"), b"y", alias)
        self.assertEqual(self.get(self.o("a", "b", "f")), b"x")

    def test_fifo_without_reader_refused_fast(self):
        os.mkfifo(self.o("fifo"))
        self.refused("not-regular", sio.append_owned, self.o("fifo"), b"DATA", self.owned)

    def test_fifo_with_reader_refused_nothing_written(self):
        os.mkfifo(self.o("fifo"))
        rfd = os.open(self.o("fifo"), os.O_RDONLY | os.O_NONBLOCK)
        try:
            self.refused("not-regular", sio.append_owned, self.o("fifo"), b"DATA", self.owned)
            try:
                got = os.read(rfd, 100)
            except OSError as e:
                self.assertEqual(e.errno, errno.EAGAIN)
                got = b""
            self.assertEqual(got, b"")
        finally:
            os.close(rfd)

    def test_symlink_to_dev_zero_refused(self):
        os.symlink("/dev/zero", self.o("z"))
        self.refused("link", sio.append_owned, self.o("z"), b"DATA", self.owned)

    def test_symlink_refused_outside_target_unchanged(self):
        os.symlink(self.put(self.x("t")), self.o("l"))
        self.refused("link", sio.append_owned, self.o("l"), b"DATA", self.owned)
        self.assertEqual(self.get(self.x("t")), b"OLD")

    def test_hard_link_refused_target_unchanged(self):
        os.link(self.put(self.x("t")), self.o("h"))
        self.refused("hard-link", sio.append_owned, self.o("h"), b"DATA", self.owned)
        self.assertEqual(self.get(self.x("t")), b"OLD")

    def test_parent_symlink_refused_nothing_outside(self):
        os.symlink(self.outside, self.o("sub"))
        self.refused("link", sio.append_owned, self.o("sub", "new"), b"DATA", self.owned)
        self.assertEqual(os.listdir(self.outside), [])

    def test_outside_dotdot_absolute_and_sibling_prefix(self):
        sibling = self.owned + "-sib"
        os.mkdir(sibling)
        for p in (os.path.join(self.owned, "..", "escape"), self.x("abs"), os.path.join(sibling, "f"),
                  self.owned):
            self.refused("outside", sio.append_owned, p, b"DATA", self.owned)
        self.assertEqual(sorted(os.listdir(self.tmp)), ["outside", "owned", "owned-sib"])
        self.assertEqual(os.listdir(self.outside) + os.listdir(sibling), [])

    def test_not_owned_refused_before_writing(self):
        p = self.put(self.o("f"))
        real_fstat = os.fstat

        def foreign(fd):
            st = real_fstat(fd)
            return FakeStat(st_mode=st.st_mode, st_dev=st.st_dev, st_ino=st.st_ino, st_nlink=st.st_nlink,
                            st_uid=st.st_uid + 1)
        with mock.patch.object(os, "fstat", foreign):
            self.refused("not-owned", sio.append_owned, p, b"DATA", self.owned)
        self.assertEqual(self.get(p), b"OLD")

    def test_unsupported_platform_refuses(self):
        with mock.patch.object(sio, "_NT", False), mock.patch.object(sio, "_POSIX_OK", False):
            self.refused("unsupported", sio.append_owned, self.o("f"), b"x", self.owned)
            self.refused("unsupported", sio.write_atomic, self.o("f"), b"x", self.owned)
            self.refused("unsupported", sio.read_regular, self.put(self.x("t")), 100)
        self.assertEqual(os.listdir(self.owned), [])


@unittest.skipUnless(POSIX, "POSIX file types")
class WriteAtomic(Base):
    def test_writes_exact_and_leaves_no_temp(self):
        sio.write_atomic(self.o("f"), "hé", self.owned)
        sio.write_atomic(self.o("f"), b"second", self.owned)
        self.assertEqual(self.get(self.o("f")), b"second")
        self.assertEqual(os.listdir(self.owned), ["f"])

    def test_symlink_replaced_by_regular_file_outside_unchanged(self):
        os.symlink(self.put(self.x("t")), self.o("l"))
        sio.write_atomic(self.o("l"), b"NEW", self.owned)
        self.assertFalse(os.path.islink(self.o("l")))
        self.assertTrue(stat.S_ISREG(os.lstat(self.o("l")).st_mode))
        self.assertEqual(self.get(self.o("l")), b"NEW")
        self.assertEqual(self.get(self.x("t")), b"OLD")

    def test_hard_link_name_replaced_other_link_keeps_old(self):
        os.link(self.put(self.x("t")), self.o("h"))
        sio.write_atomic(self.o("h"), b"NEW", self.owned)
        self.assertEqual(self.get(self.o("h")), b"NEW")
        self.assertEqual(self.get(self.x("t")), b"OLD")

    def test_parent_symlink_refused_nothing_outside(self):
        os.symlink(self.outside, self.o("sub"))
        self.refused("link", sio.write_atomic, self.o("sub", "new"), b"DATA", self.owned)
        self.assertEqual(os.listdir(self.outside), [])

    def test_outside_refused_nothing_created(self):
        self.refused("outside", sio.write_atomic, os.path.join(self.owned, "..", "escape"), b"D", self.owned)
        self.refused("outside", sio.write_atomic, self.x("abs"), b"D", self.owned)
        self.assertEqual(sorted(os.listdir(self.tmp)), ["outside", "owned"])
        self.assertEqual(os.listdir(self.outside), [])

    def test_final_name_is_directory_refused_no_temp(self):
        os.mkdir(self.o("d"))
        self.refused("not-regular", sio.write_atomic, self.o("d"), b"D", self.owned)
        self.assertEqual(os.listdir(self.owned), ["d"])

    def test_no_temp_left_after_failure(self):
        self.put(self.o("f"))
        with mock.patch.object(os, "replace", mock.Mock(side_effect=OSError(errno.EIO, "injected"))):
            self.assertRaises(OSError, sio.write_atomic, self.o("f"), b"NEW", self.owned)
        self.assertEqual(os.listdir(self.owned), ["f"])
        self.assertEqual(self.get(self.o("f")), b"OLD")

    def test_mode_never_widened(self):
        # FIX1 S6: a new file gets mode filtered by the caller's umask; an existing file keeps its own mode
        old = os.umask(0o077)
        try:
            sio.write_atomic(self.o("a"), b"x", self.owned, mode=0o644)   # codex M6: the taskgraph plan stays 0600
            sio.write_atomic(self.o("b"), b"x", self.owned, mode=0o600)
        finally:
            os.umask(old)
        self.assertEqual(stat.S_IMODE(os.stat(self.o("a")).st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(self.o("b")).st_mode), 0o600)
        old = os.umask(0o022)
        try:
            sio.write_atomic(self.o("c"), b"x", self.owned, mode=0o644)
            os.chmod(self.o("a"), 0o600)
            sio.write_atomic(self.o("a"), b"y", self.owned, mode=0o644)   # existing private file stays private
            os.chmod(self.o("b"), 0o640)
            sio.write_atomic(self.o("b"), b"y", self.owned, mode=0o600)   # existing file keeps its own mode
        finally:
            os.umask(old)
        self.assertEqual(stat.S_IMODE(os.stat(self.o("c")).st_mode), 0o644)
        self.assertEqual(stat.S_IMODE(os.stat(self.o("a")).st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(self.o("b")).st_mode), 0o640)
        self.assertEqual((self.get(self.o("a")), self.get(self.o("b"))), (b"y", b"y"))

    def test_temp_is_never_wider_than_the_final_mode_while_data_is_written(self):
        os.chmod(self.put(self.o("f")), 0o600)
        seen, real_write = [], os.write
        def writing(fd, b):
            seen.append(stat.S_IMODE(os.fstat(fd).st_mode))
            return real_write(fd, b)
        old = os.umask(0o022)
        try:
            with mock.patch.object(os, "write", writing):
                sio.write_atomic(self.o("f"), b"SECRET", self.owned, mode=0o644)
        finally:
            os.umask(old)
        self.assertTrue(seen and all(m == 0o600 for m in seen), seen)

    def test_planted_temp_name_never_written_through(self):
        victim = self.put(self.x("v"), b"OLDOLD")
        before = os.stat(victim)
        os.link(victim, self.o(".f." + "0" * 16 + ".tmp"))
        with mock.patch.object(secrets, "token_hex", lambda n=None: "0" * 16):
            self.assertRaises(OSError, sio.write_atomic, self.o("f"), b"NEW", self.owned)
        self.assertEqual(self.get(victim), b"OLDOLD")
        self.assertEqual(stat.S_IMODE(os.stat(victim).st_mode), stat.S_IMODE(before.st_mode))
        self.assertFalse(os.path.lexists(self.o("f")))


class PureChecks(Base):
    """Decisions on fake stat objects: dataless, not-owned and the Windows rules test on any OS."""

    def test_dataless_refused(self):
        self.refused("dataless", sio.check_lstat, FakeStat(st_flags=DATALESS), "/p")

    def test_lstat_link_and_not_regular(self):
        self.refused("link", sio.check_lstat, FakeStat(st_mode=stat.S_IFLNK | 0o777), "/p")
        self.refused("not-regular", sio.check_lstat, FakeStat(st_mode=stat.S_IFCHR | 0o666), "/p")
        sio.check_lstat(FakeStat(), "/p")

    def test_not_owned_refused(self):
        self.refused("not-owned", sio.check_write_fstat, FakeStat(st_uid=UID + 1), "/p", UID)
        sio.check_write_fstat(FakeStat(), "/p", UID)

    def test_hard_link_and_not_regular_on_write(self):
        self.refused("hard-link", sio.check_write_fstat, FakeStat(st_nlink=2), "/p", UID)
        self.refused("not-regular", sio.check_write_fstat, FakeStat(st_mode=stat.S_IFIFO | 0o644), "/p", UID)

    def test_windows_reparse_point_is_link(self):
        reg = stat.S_IFREG | 0o644
        self.refused("link", sio.check_not_link, FakeStat(st_mode=reg, st_file_attributes=REPARSE), "/p")
        self.refused("link", sio.check_lstat, FakeStat(st_mode=reg, st_file_attributes=REPARSE), "/p")
        self.refused("link", sio.check_dir_component,
                     FakeStat(st_mode=stat.S_IFDIR | 0o755, st_file_attributes=REPARSE), "/p")
        self.refused("not-regular", sio.check_dir_component, FakeStat(), "/p")
        sio.check_dir_component(FakeStat(st_mode=stat.S_IFDIR | 0o755), "/p")

    def test_windows_no_identity_and_changed(self):
        self.refused("no-identity", sio.check_same_file, FakeStat(st_ino=0), FakeStat(st_ino=0), "/p")
        self.refused("changed", sio.check_same_file, FakeStat(st_ino=5), FakeStat(st_ino=6), "/p")
        self.refused("changed", sio.check_same_file, FakeStat(), FakeStat(st_mode=stat.S_IFIFO | 0o644), "/p")
        sio.check_same_file(FakeStat(), FakeStat(), "/p")

    def test_windows_has_no_uid_check(self):
        sio.check_write_fstat(FakeStat(st_uid=UID + 1), "/p", None)


@unittest.skipUnless(POSIX, "runs the Windows code path on a POSIX file system")
class WindowsFlowOnPosix(Base):
    """Force the Windows branch (no O_NOFOLLOW, no dir_fd): links must still be refused, by lstat."""

    def setUp(self):
        Base.setUp(self)
        patcher = mock.patch.object(sio, "_NT", True)
        patcher.start()
        self.addCleanup(patcher.stop)

    # FIX1 S3: Windows has no dir_fd, so a create (or an append) by pathname after a component check can land in a
    # folder swapped in between (codex M3). With no handle-bound path we can test, every Windows write is refused.
    def test_append_and_write_refused_nothing_created(self):
        self.refused("unsupported", sio.append_owned, self.o("f"), b"ab", self.owned)
        self.refused("unsupported", sio.write_atomic, self.o("f"), b"NEW", self.owned)
        self.assertEqual(os.listdir(self.owned), [])
        self.put(self.o("e"), b"OLD")
        self.refused("unsupported", sio.append_owned, self.o("e"), b"ab", self.owned)
        self.refused("unsupported", sio.write_atomic, self.o("e"), b"NEW", self.owned)
        self.assertEqual(self.get(self.o("e")), b"OLD")

    def test_codex_parent_swap_model_writes_nothing_outside(self):
        # codex M3 saved case (helper-probes.json:103): the checked parent is swapped for a link right before open
        os.mkdir(self.o("sub"))
        real_open = os.open

        def swap_then_open(name, *a, **kw):
            if not os.path.islink(self.o("sub")):
                os.rmdir(self.o("sub"))
                os.symlink(self.outside, self.o("sub"))
            return real_open(name, *a, **kw)
        with mock.patch.object(os, "open", swap_then_open):
            self.assertRaises(OSError, sio.append_owned, self.o("sub", "new"), b"DATA", self.owned)
            self.assertRaises(OSError, sio.write_atomic, self.o("sub", "new2"), b"DATA", self.owned)
        self.assertEqual(os.listdir(self.outside), [])

    def test_reads_still_work_and_refuse_links(self):
        self.assertEqual(sio.read_regular(self.put(self.o("f"), b"abcd"), 10), b"abcd")
        os.symlink(self.put(self.x("t")), self.o("l"))
        self.refused("link", sio.read_regular, self.o("l"), 100)
        os.mkdir(self.o("d"))
        self.assertEqual(sio.read_regular(self.put(self.o("d", "g"), b"in"), 10, owned_dir=self.owned), b"in")
        os.symlink(self.outside, self.o("sub"))
        self.refused("link", sio.read_regular, self.o("sub", "t"), 100, owned_dir=self.owned)

    def test_sqlite_refused(self):
        self.refused("unsupported", sio.connect_sqlite_ro, self.put(self.o("a.db"), b""), 1.0)


@unittest.skipUnless(POSIX, "POSIX path syntax in the table")
class CloudPath(Base):
    H = "/Users/x"

    def test_table(self):
        h = self.H
        rows = [
            (h + "/Desktop", True), (h + "/Desktop/", True), (h + "/Desktop/a.txt", True),
            (h + "/Documents/x/y", True), (h + "/Library/Mobile Documents/com~apple~CloudDocs/a", True),
            (h + "/Library/CloudStorage/GoogleDrive-x/a", True), (h + "/x/../Desktop/a", True),
            (h + "/DesktopX/a", False), (h + "/Desktop2", False), (h + "/Documents-old/a", False),
            (h + "/Library/Caches/a", False), (h + "/Library", False), (h, False),
            (h + "/Desktop/../dev/a", False), ("/Desktop/a", False), ("/private/tmp/a", False),
            (h + "/desktop/a", CASE_FOLDS), (h + "/DOCUMENTS", CASE_FOLDS),
            (h + "/library/mobile documents/a", CASE_FOLDS), (h + "/Library/cloudstorage/x", CASE_FOLDS),
            ("/users/X/Desktop/a", CASE_FOLDS),
        ]
        for path, want in rows:
            self.assertEqual(sio.is_cloud_path(path, home=h), want, path)

    def test_tilde_uses_home_env(self):
        with mock.patch.dict(os.environ, {"HOME": self.H}):
            self.assertTrue(sio.is_cloud_path("~/x/../Desktop/a"))
            self.assertTrue(sio.is_cloud_path("~/Desktop"))
            self.assertFalse(sio.is_cloud_path("~/DesktopX/a"))
            self.assertFalse(sio.is_cloud_path("~/dev/a"))

    def test_relative_path_against_fake_cwd(self):
        os.chdir(self.tmp)
        fake_home = os.getcwd()
        self.assertTrue(sio.is_cloud_path("Desktop/a", home=fake_home))
        self.assertTrue(sio.is_cloud_path("./x/../Documents", home=fake_home))
        self.assertFalse(sio.is_cloud_path("Desktopish/a", home=fake_home))
        self.assertFalse(sio.is_cloud_path("owned/a", home=fake_home))

    def test_purely_lexical(self):
        def boom(*a, **kw):
            raise AssertionError("is_cloud_path touched the file system")
        with mock.patch.object(os, "stat", boom), mock.patch.object(os, "lstat", boom), \
                mock.patch.object(os, "listdir", boom), mock.patch.object(os.path, "realpath", boom):
            self.assertTrue(sio.is_cloud_path(self.H + "/Desktop/a", home=self.H))
            self.assertFalse(sio.is_cloud_path(self.H + "/dev/a", home=self.H))



class OpenRegular(Base):
    """open_regular: read_regular's checks, the fd handed to a caller that reads a bounded tail itself."""
    def test_regular_file_fd_reads_and_seeks(self):
        fd = sio.open_regular(self.put(self.o("f"), b"0123456789"))
        try:
            os.lseek(fd, -3, os.SEEK_END)
            self.assertEqual(os.read(fd, 10), b"789")
        finally:
            os.close(fd)

    @unittest.skipUnless(hasattr(os, "mkfifo"), "needs a FIFO (os.mkfifo: POSIX)")
    def test_fifo_refused_fast(self):
        os.mkfifo(self.o("fifo"))
        self.refused("not-regular", sio.open_regular, self.o("fifo"))

    @unittest.skipUnless(POSIX, "/dev/zero is a POSIX device; a link on Windows: WindowsNative")
    def test_dev_zero_and_symlink_refused(self):
        self.refused("not-regular", sio.open_regular, "/dev/zero")
        os.symlink(self.put(self.x("t")), self.o("l"))
        self.refused("link", sio.open_regular, self.o("l"))

    def test_deadline_already_past(self):
        self.refused("deadline", sio.open_regular, self.put(self.o("f")), time.monotonic() - 1)

    def test_no_fd_leaked_on_refusal_after_open(self):
        # the open succeeds (a real regular file), then the identity check refuses: the fd must be closed
        f = self.put(self.o("f"))
        counted = os.path.isdir("/dev/fd")
        before = len(os.listdir("/dev/fd")) if counted else None
        with mock.patch.object(os, "lstat", lambda *a, **kw: FakeStat()):  # st_dev 1 / st_ino 2: not f
            self.refused("changed", sio.open_regular, f)
        if not counted:
            self.skipTest("refusal asserted above; counting open fds needs /dev/fd (POSIX)")
        self.assertEqual(len(os.listdir("/dev/fd")), before)


@unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
class AppendFsync(Base):
    def test_fsync_true_flushes_false_does_not(self):
        calls = []
        real = os.fsync
        with mock.patch.object(os, "fsync", lambda fd: (calls.append(fd), real(fd))):
            sio.append_owned(self.o("f"), b"a", self.owned)
            self.assertEqual(calls, [])
            sio.append_owned(self.o("f"), b"b", self.owned, fsync=True)
            self.assertEqual(len(calls), 1)
        self.assertEqual(self.get(self.o("f")), b"ab")


class Fix1OwnedRoot(Base):
    """FIX1 S1 (codex M1, gemini 1-2/1-4): owned_dir is opened O_NOFOLLOW and its identity checked; reads may take
    an owned_dir too and then walk every component with held directory fds."""

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_owned_dir_link_refused_nothing_outside(self):
        alias = os.path.join(self.tmp, "alias")
        os.symlink(self.outside, alias)
        self.refused("link", sio.append_owned, os.path.join(alias, "f"), b"x", alias)
        self.refused("link", sio.write_atomic, os.path.join(alias, "f"), b"x", alias)
        self.assertEqual(os.listdir(self.outside), [])

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_owned_dir_replaced_between_lstat_and_open_refused(self):
        real_lstat, other = os.lstat, os.lstat(self.outside)

        def lst(p, *a, **kw):
            st = real_lstat(p, *a, **kw)
            if p == self.owned:  # lstat saw one directory, the open finds another
                return FakeStat(st_mode=st.st_mode, st_dev=other.st_dev, st_ino=other.st_ino)
            return st
        with mock.patch.object(os, "lstat", lst):
            self.refused("changed", sio.append_owned, self.o("f"), b"x", self.owned)
            self.refused("changed", sio.write_atomic, self.o("f"), b"x", self.owned)
        self.assertEqual(os.listdir(self.owned), [])

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_graph_ledger_fixture_descendant_link_refused_from_the_true_root(self):
        # codex M1 saved case (resume-probes.json:3): <pack>/round/graphs is a link to a sibling folder
        pack = self.o("pack")
        os.makedirs(os.path.join(pack, "round"))
        os.symlink(self.outside, os.path.join(pack, "round", "graphs"))
        ledger = os.path.join(pack, "round", "graphs", "graph-ledger.jsonl")
        self.refused("link", sio.append_owned, ledger, b"row\n", pack)
        # the old caller passed the link itself as owned_dir: that is now refused too
        self.refused("link", sio.append_owned, ledger, b"row\n", os.path.dirname(ledger))
        self.assertEqual(os.listdir(self.outside), [])

    def test_parent_component_not_a_directory_refused_not_regular(self):
        self.put(self.o("file"))
        self.refused("not-regular", sio.read_regular, self.o("file", "x"), 10, owned_dir=self.owned)
        if not POSIX:
            self.skipTest("read asserted above; Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
        self.refused("not-regular", sio.append_owned, self.o("file", "x"), b"d", self.owned)
        self.refused("not-regular", sio.write_atomic, self.o("file", "x"), b"d", self.owned)

    @unittest.skipUnless(CAN_SYMLINK, "this account cannot create a symbolic link")
    def test_read_with_owned_dir_parent_link_refused(self):
        # codex M1 'read-parent-link' and gemini 1-2: the sibling's bytes are never read
        self.put(self.x("t"), b"SIBLING")
        os.symlink(self.outside, self.o("sub"))
        self.refused("link", sio.read_regular, self.o("sub", "t"), 100, owned_dir=self.owned)
        self.refused("link", sio.open_regular, self.o("sub", "t"), owned_dir=self.owned)
        os.symlink(self.x("t"), self.o("leaf"))
        self.refused("link", sio.read_regular, self.o("leaf"), 100, owned_dir=self.owned)

    @unittest.skipUnless(POSIX, "only the POSIX walk holds folder handles; the Windows lstat walk is not bound to them (documented limit)")
    def test_read_with_owned_dir_folder_swapped_after_a_check_is_not_followed(self):
        # a component check by lstat (the old walk) sees a folder that is a link by the time of the open; the dir-fd
        # walk opens each folder O_NOFOLLOW instead, so no earlier look can be outrun
        self.put(self.x("t"), b"SIBLING")
        os.symlink(self.outside, self.o("sub"))
        real_lstat, d = os.lstat, os.lstat(self.owned)

        def lst(p, *a, **kw):
            return d if p == self.o("sub") else real_lstat(p, *a, **kw)
        with mock.patch.object(os, "lstat", lst):
            self.refused("link", sio.read_regular, self.o("sub", "t"), 100, owned_dir=self.owned)

    def test_read_with_owned_dir_regular_ok_fifo_and_outside_refused(self):
        os.makedirs(self.o("a"))
        self.assertEqual(sio.read_regular(self.put(self.o("a", "f"), b"IN"), 10, owned_dir=self.owned), b"IN")
        self.refused("outside", sio.read_regular, self.put(self.x("t")), 10, owned_dir=self.owned)
        if not hasattr(os, "mkfifo"):
            self.skipTest("regular and outside reads asserted above; the FIFO half needs os.mkfifo (POSIX)")
        os.mkfifo(self.o("a", "fifo"))
        self.refused("not-regular", sio.read_regular, self.o("a", "fifo"), 10, owned_dir=self.owned)

    @unittest.skipUnless(POSIX, "patches the dir_fd stat of the POSIX walk")
    def test_read_with_owned_dir_dataless_never_opened(self):
        p = self.put(self.o("f"))
        real_stat, opened = os.stat, []

        def statting(name, *a, **kw):
            st = real_stat(name, *a, **kw)
            if name == "f" and kw.get("dir_fd") is not None:
                return FakeStat(st_mode=st.st_mode, st_dev=st.st_dev, st_ino=st.st_ino, st_flags=DATALESS)
            return st
        real_open = os.open
        with mock.patch.object(os, "stat", statting), \
                mock.patch.object(os, "open", lambda n, *a, **kw: (opened.append(n), real_open(n, *a, **kw))[1]):
            self.refused("dataless", sio.read_regular, p, 10, owned_dir=self.owned)
        self.assertNotIn("f", opened)


class Fix1Deadline(Base):
    """FIX1 S2 (codex M2, gemini 1-5): the deadline is checked after the open and after the last read, so a call that
    ran past it is Refused, never a success; files we did not create are opened O_NONBLOCK."""

    def test_eof_after_deadline_refused(self):
        # codex saved case: the clock went to 20 with deadline 10 during the read that hit EOF; the old code returned
        # success (the check at the loop top runs before that read, never after it)
        p = self.put(self.o("f"), b"abc")
        real_read, n = os.read, [0]

        def reading(fd, k):
            n[0] += 1
            return real_read(fd, k)
        with mock.patch.object(os, "read", reading), \
                mock.patch.object(time, "monotonic", lambda: 20.0 if n[0] >= 2 else 0.0):
            self.refused("deadline", sio.read_regular, p, 100, deadline=10.0)
        self.assertEqual(n[0], 2)

    def test_stalled_read_ends_refused_not_success(self):
        # codex saved case: deadline +0.03 s, the read held past it, then EOF: refused (it cannot be cut short)
        p = self.put(self.o("f"), b"")
        real_read, clock, done = os.read, [0.0], []

        def stuck(fd, k):  # a read that only returns once time is past the deadline (fake clock: no real wait)
            clock[0] = 10.14
            data = real_read(fd, k)
            done.append(True)  # it ran to its end: a stuck call is not cut short (documented)
            return data
        with mock.patch.object(os, "read", stuck), mock.patch.object(time, "monotonic", lambda: clock[0]):
            self.refused("deadline", sio.read_regular, p, 100, deadline=10.03)
        self.assertEqual(done, [True])

    def test_open_regular_refuses_when_the_open_ends_past_the_deadline_no_fd_leak(self):
        p = self.put(self.o("f"))
        real_open, opened = os.open, [False]

        def opening(*a, **kw):
            opened[0] = True
            return real_open(*a, **kw)
        counted = os.path.isdir("/dev/fd")
        before = len(os.listdir("/dev/fd")) if counted else None
        with mock.patch.object(os, "open", opening), \
                mock.patch.object(time, "monotonic", lambda: 20.0 if opened[0] else 0.0):
            self.refused("deadline", sio.open_regular, p, 10.0)
        if not counted:
            self.skipTest("refusal asserted above; counting open fds needs /dev/fd (POSIX)")
        self.assertEqual(len(os.listdir("/dev/fd")), before)

    @unittest.skipUnless(POSIX, "O_NONBLOCK and an append: POSIX")
    def test_files_we_did_not_create_are_opened_nonblocking(self):
        p = self.put(self.o("f"))
        seen, real_open = [], os.open

        def rec(name, flags, *a, **kw):
            seen.append((name, flags))
            return real_open(name, flags, *a, **kw)
        with mock.patch.object(os, "open", rec):
            sio.read_regular(p, 10)
            sio.read_regular(p, 10, owned_dir=self.owned)
            os.close(sio.open_regular(p, owned_dir=self.owned))
            sio.append_owned(p, b"x", self.owned)
        files = [(nm, fl) for nm, fl in seen if not fl & os.O_DIRECTORY]
        self.assertEqual(len(files), 4, seen)
        self.assertTrue(all(fl & os.O_NONBLOCK for nm, fl in files), files)

    def test_eagain_is_retried_until_the_deadline(self):
        p = self.put(self.o("f"), b"abc")
        real_read, n = os.read, [0]

        def flaky(fd, k):
            n[0] += 1
            if n[0] == 1:
                raise BlockingIOError(errno.EAGAIN, "try again")
            return real_read(fd, k)
        with mock.patch.object(os, "read", flaky):
            self.assertEqual(sio.read_regular(p, 10, deadline=time.monotonic() + 1.0), b"abc")
        with mock.patch.object(os, "read", lambda fd, k: (_ for _ in ()).throw(BlockingIOError(errno.EAGAIN, "x"))):
            self.refused("deadline", sio.read_regular, p, 10, deadline=time.monotonic() + 0.05)


class Fix1Cloud(Base):
    """FIX1 S4 (codex M4, gemini 1-1): the lexical test sees every spelling; resolve_local never lstats inside a
    cloud root, because each link destination is classified before it is entered."""
    H = "/Users/x"

    @unittest.skipUnless(POSIX, "// and /// are POSIX spellings; Windows ones: test_windows_spellings_pure")
    def test_odd_spellings_are_cloud(self):
        for p in ("//Users/x/Desktop/a", "///Users/x/Desktop/a", "/Users//x/Desktop/a",
                  "/Users/x/./Desktop//a/", "//Users/x/Documents", "/Users/x/x/../../x/Desktop"):
            self.assertTrue(sio.is_cloud_path(p, home=self.H), p)
        self.assertTrue(sio.is_cloud_path("/Users/x/Desktop/a", home="//Users/x/"))
        self.assertFalse(sio.is_cloud_path("//Users/x/dev/a", home=self.H))

    def test_tilde_uses_the_home_argument(self):
        with mock.patch.dict(os.environ, {"HOME": "/tmp/otherhome"}):
            self.assertTrue(sio.is_cloud_path("~/Desktop/a", home=self.H))
            self.assertTrue(sio.is_cloud_path("~/x/../Documents", home=self.H))
            self.assertFalse(sio.is_cloud_path("~/dev", home=self.H))

    @unittest.skipUnless(POSIX, "account home is POSIX pwd")
    def test_account_home_counts_when_HOME_is_a_rig(self):
        import pwd
        real = pwd.getpwuid(os.getuid()).pw_dir
        with mock.patch.dict(os.environ, {"HOME": self.tmp}):
            self.assertTrue(sio.is_cloud_path(os.path.join(real, "Desktop", "x")))
            self.assertTrue(sio.is_cloud_path(os.path.join(real, "Documents"), home=self.H))

    def test_windows_spellings_pure(self):
        import ntpath
        h = r"C:\home\x"
        for p in (r"\\?\C:\home\x\Desktop\a", r"\\.\C:\home\x\Documents", "//?/C:/home/x/Desktop/a",
                  "C:/home/x/Desktop", r"c:\HOME\X\library\cloudstorage\x"):
            self.assertTrue(sio._cloud_lexical(p, [h], ntpath, True), p)
        self.assertFalse(sio._cloud_lexical(r"\\?\C:\home\x\dev", [h], ntpath, True))
        self.assertFalse(sio._cloud_lexical(r"\\server\share\home\x\Desktop", [h], ntpath, True))

    @unittest.skipUnless(POSIX, "uses a // POSIX spelling")
    def test_purely_lexical_still(self):
        def boom(*a, **kw):
            raise AssertionError("is_cloud_path touched the file system")
        with mock.patch.object(os, "stat", boom), mock.patch.object(os, "lstat", boom), \
                mock.patch.object(os.path, "realpath", boom):
            self.assertTrue(sio.is_cloud_path("//Users/x/Desktop/a", home=self.H))

    def _home(self):
        home = os.path.join(os.path.realpath(self.tmp), "home")
        desk = os.path.join(home, "Desktop")
        os.makedirs(os.path.join(desk, "CYSjavis", "cso"))
        return home, desk

    def _lstats(self, fn, *a, **kw):
        calls, real = [], os.lstat

        def rec(p, *x, **y):
            calls.append(p)
            return real(p, *x, **y)
        with mock.patch.object(os, "lstat", rec):
            try:
                return fn(*a, **kw), calls
            except sio.Refused as e:
                return e, calls

    @unittest.skipUnless(POSIX, "Windows resolves with realpath and ignores follow_leaf (documented)")
    def test_resolve_local_equals_realpath_outside_cloud(self):
        home, _ = self._home()
        os.makedirs(self.o("real", "d"))
        os.symlink(self.o("real"), self.o("ln"))
        os.symlink("d", self.o("real", "rel"))
        for p in (self.o("ln", "d", "f"), self.o("ln", "rel", "..", "d"), self.o("missing", "x"), self.o("ln")):
            self.assertEqual(sio.resolve_local(p, home=home), os.path.realpath(p), p)
        self.assertEqual(sio.resolve_local(self.o("ln"), home=home, follow_leaf=False),
                         os.path.join(os.path.realpath(self.owned), "ln"))

    @unittest.skipUnless(POSIX, "Windows tests a path lexically only, a link is not followed by hand (documented)")
    def test_link_into_cloud_refused_without_entering_it(self):
        # codex M4 saved case: a local alias into Desktop made realpath walk inside it
        home, desk = self._home()
        os.symlink(desk, self.o("todesk"))
        e, calls = self._lstats(sio.resolve_local, self.o("todesk", "CYSjavis", "cso", "x"), home=home)
        self.assertIsInstance(e, sio.Refused)
        self.assertEqual(e.reason, "cloud")
        self.assertEqual([c for c in calls if c == desk or c.startswith(desk + os.sep)], [])

    @unittest.skipUnless(POSIX, "POSIX path spelling")
    def test_double_slash_into_cloud_refused_with_no_file_system_call(self):
        home, desk = self._home()
        e, calls = self._lstats(sio.resolve_local, "/" + os.path.join(desk, "CYSjavis", "cso", "x"), home=home)
        self.assertEqual((getattr(e, "reason", None), calls), ("cloud", []))

    @unittest.skipUnless(POSIX, "the link walk is POSIX; Windows uses realpath")
    def test_link_loop_refused(self):
        home, _ = self._home()
        os.symlink(self.o("b"), self.o("a"))
        os.symlink(self.o("a"), self.o("b"))
        self.refused("link", sio.resolve_local, self.o("a", "x"), home=home)


@unittest.skipUnless(POSIX, "sqlite binding needs a POSIX fd table")
class Fix1Sqlite(Base):
    """FIX1 S5 (codex M5): SQLite reads the very file that was checked, in WAL mode too, and a FIFO or a stuck open
    ends as Refused within the timeout instead of holding the caller."""

    def _db(self, path, wal_row=True):
        import sqlite3
        w = sqlite3.connect(path)
        w.execute("pragma journal_mode=wal")
        w.execute("pragma wal_autocheckpoint=0")
        w.execute("create table t(x)")
        w.commit()
        w.execute("pragma wal_checkpoint(truncate)")
        if wal_row:
            w.execute("insert into t values ('%s')" % os.path.basename(path))
            w.commit()
        return w

    def test_reads_wal_rows_of_the_checked_file(self):
        w = self._db(self.o("a.db"))
        con = sio.connect_sqlite_ro(self.o("a.db"), 1.0, owned_dir=self.owned)
        try:
            self.assertEqual(con.execute("select x from t").fetchall(), [("a.db",)])
        finally:
            con.close()
            w.close()

    def test_swap_to_a_link_before_sqlite_opens_refused(self):
        # codex saved case (resume-probes.json:37): the checked DB becomes a link to a sibling right before connect
        import sqlite3
        wa, wb = self._db(self.o("a.db")), self._db(self.x("b.db"))
        real_connect = sqlite3.connect

        def swap(*a, **kw):
            os.rename(self.o("a.db"), self.o("a.db.moved"))
            os.symlink(self.x("b.db"), self.o("a.db"))
            return real_connect(*a, **kw)
        with mock.patch.object(sqlite3, "connect", swap):
            self.refused("changed", sio.connect_sqlite_ro, self.o("a.db"), 1.0)
        wa.close()
        wb.close()

    def test_fifo_at_connect_returns_refused_within_the_timeout(self):
        # codex saved case (sqlite-swap-fifo.json): the target became a FIFO at connect; the old adapter never returned
        import sqlite3
        self.put(self.o("a.db"), b"")
        real_connect = sqlite3.connect

        def swap(*a, **kw):
            os.unlink(self.o("a.db"))
            os.mkfifo(self.o("a.db"))
            return real_connect(*a, **kw)
        with mock.patch.object(sqlite3, "connect", swap):
            self.refused("deadline", sio.connect_sqlite_ro, self.o("a.db"), 0.3)
        fd = os.open(self.o("a.db"), os.O_WRONLY | os.O_NONBLOCK)  # release the thread left in open()
        os.close(fd)

    def test_fifo_and_link_refused_before_any_connect(self):
        import sqlite3
        os.mkfifo(self.o("f.db"))
        os.symlink(self.x("b.db"), self.o("l.db"))
        with mock.patch.object(sqlite3, "connect", lambda *a, **kw: self.fail("connect reached")):
            self.refused("not-regular", sio.connect_sqlite_ro, self.o("f.db"), 1.0)
            self.refused("link", sio.connect_sqlite_ro, self.o("l.db"), 1.0)


class Fix1AppendChecks(Base):
    """FIX1 gemini 1-3: an existing target is lstat-checked BEFORE it is opened (dataless, FIFO with a reader,
    link), and the opened file must be that one."""

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_dataless_existing_target_never_opened(self):
        p = self.put(self.o("f"))
        real_stat, opened = os.stat, []

        def statting(name, *a, **kw):
            st = real_stat(name, *a, **kw)
            if name == "f" and kw.get("dir_fd") is not None:
                return FakeStat(st_mode=st.st_mode, st_dev=st.st_dev, st_ino=st.st_ino, st_flags=DATALESS)
            return st
        real_open = os.open
        with mock.patch.object(os, "stat", statting), \
                mock.patch.object(os, "open", lambda n, *a, **kw: (opened.append(n), real_open(n, *a, **kw))[1]):
            self.refused("dataless", sio.append_owned, p, b"x", self.owned)
        self.assertNotIn("f", opened)
        self.assertEqual(self.get(p), b"OLD")

    def test_dataless_on_fstat_refused(self):
        self.refused("dataless", sio.check_write_fstat, FakeStat(st_flags=DATALESS), "/p", UID)

    @unittest.skipUnless(POSIX, "FIFO and O_NONBLOCK: POSIX")
    def test_fifo_with_reader_is_never_opened_for_write(self):
        os.mkfifo(self.o("fifo"))
        rfd = os.open(self.o("fifo"), os.O_RDONLY | os.O_NONBLOCK)
        opened, real_open = [], os.open
        try:
            with mock.patch.object(os, "open", lambda n, *a, **kw: (opened.append(n), real_open(n, *a, **kw))[1]):
                self.refused("not-regular", sio.append_owned, self.o("fifo"), b"DATA", self.owned)
        finally:
            os.close(rfd)
        self.assertNotIn("fifo", opened)

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_target_replaced_between_lstat_and_open_refused(self):
        p = self.put(self.o("f"))
        real_stat, other = os.stat, os.stat(self.put(self.o("g")))

        def statting(name, *a, **kw):
            st = real_stat(name, *a, **kw)
            if name == "f" and kw.get("dir_fd") is not None:
                return FakeStat(st_mode=st.st_mode, st_dev=other.st_dev, st_ino=other.st_ino)
            return st
        with mock.patch.object(os, "stat", statting):
            self.refused("changed", sio.append_owned, p, b"x", self.owned)
        self.assertEqual(self.get(p), b"OLD")


class Fix1SharedNames(Base):
    """RULING-SAFEIO-S7 / S3-B: open_append folded in (HOTPATH's log fd), and ONE platform check + ONE notice line."""

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_open_append_appends_and_refuses_like_append_owned(self):
        self.put(self.o("log"), b"A")
        fd = sio.open_append(self.o("log"), self.owned)
        try:
            os.write(fd, b"B")
        finally:
            os.close(fd)
        self.assertEqual(self.get(self.o("log")), b"AB")
        os.link(self.put(self.x("t")), self.o("h"))
        self.refused("hard-link", sio.open_append, self.o("h"), self.owned)
        os.symlink(self.x("t"), self.o("l"))
        self.refused("link", sio.open_append, self.o("l"), self.owned)
        os.mkfifo(self.o("fifo"))
        self.refused("not-regular", sio.open_append, self.o("fifo"), self.owned)
        self.assertEqual(self.get(self.x("t")), b"OLD")

    @unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
    def test_open_append_closes_its_fd_on_refusal(self):
        before = len(os.listdir("/dev/fd"))
        os.link(self.put(self.x("t")), self.o("h"))
        with mock.patch.object(sio, "_lstat_at", lambda name, pfd: None):  # the post-open nlink check refuses
            self.refused("hard-link", sio.open_append, self.o("h"), self.owned)
        self.assertEqual(len(os.listdir("/dev/fd")), before)

    def test_open_append_windows_refused(self):
        with mock.patch.object(sio, "_NT", True):
            self.refused("unsupported", sio.open_append, self.o("log"), self.owned)
        self.assertFalse(os.path.lexists(self.o("log")))

    def test_is_platform_unsupported_only_for_the_platform(self):
        self.assertTrue(sio.is_platform_unsupported(sio.Refused("unsupported", "/p")))
        for r in ("link", "not-regular", "hard-link", "dataless", "changed", "outside", "deadline", "cloud"):
            self.assertFalse(sio.is_platform_unsupported(sio.Refused(r, "/p")), r)
        self.assertFalse(sio.is_platform_unsupported(OSError(errno.ENOSYS, "x")))
        with mock.patch.object(sio, "_NT", True):
            try:
                sio.append_owned(self.o("f"), b"x", self.owned)
            except OSError as e:
                self.assertTrue(sio.is_platform_unsupported(e))
        if not POSIX:
            self.skipTest("the checks above ran; 'a refused file is never unsupported' needs a POSIX host")
        os.symlink(self.outside, self.o("sub"))
        try:
            sio.append_owned(self.o("sub", "f"), b"x", self.owned)
        except OSError as e:
            self.assertFalse(sio.is_platform_unsupported(e))  # a refused file on POSIX is never 'unsupported'

    def test_warn_unsupported_once(self):
        import io
        out = io.StringIO()
        with mock.patch.object(sio, "_UNSUPPORTED_SAID", []):
            self.assertTrue(sio.warn_unsupported_once("cycle log", out))
            self.assertFalse(sio.warn_unsupported_once("restore card", out))
        self.assertEqual(out.getvalue(), "safe-io unsupported on this platform - cycle log written with the pre-0.15.2 "
                                         "method\n")



@unittest.skipUnless(os.name == "nt", "the designed Windows answers, asserted on Windows itself")
class WindowsNative(Base):
    """WINMAP-FIX: what the skipped POSIX cells leave unmeasured - writes refused and nothing created, reads working,
    a link refused."""

    def test_every_write_is_refused_and_nothing_is_created(self):
        for fn, args in ((sio.append_owned, (b"x", self.owned)), (sio.write_atomic, (b"x", self.owned)),
                         (sio.open_append, (self.owned,))):
            self.refused("unsupported", fn, self.o("f"), *args)
        self.assertEqual(os.listdir(self.owned), [])

    def test_a_regular_file_reads_and_a_link_is_refused(self):
        self.put(self.x("t"), b"OUTSIDE")
        self.assertEqual(sio.read_regular(self.put(self.o("f"), b"IN"), 10, owned_dir=self.owned), b"IN")
        if not CAN_SYMLINK:
            self.skipTest("the read ran; this account cannot create a symbolic link")
        os.symlink(self.x("t"), self.o("leaf"))
        os.symlink(self.outside, self.o("sub"))
        self.refused("link", sio.read_regular, self.o("leaf"), 100)
        self.refused("link", sio.read_regular, self.o("sub", "t"), 100, owned_dir=self.owned)


class Fix1ClosePostRead(Base):
    """POST-READ fix. codex r2 R2-M2: read_regular_supervised gives an automatic caller its answer within its budget
    while a read is held (proved by order: the held read is only released after the answer came back - a blocking
    implementation is cut by Base's 2 s alarm), at most ONE stuck worker per process, no raw retry. gemini r2 C-3:
    write_atomic's temp name stays within a 255-byte name limit."""

    def setUp(self):
        Base.setUp(self)
        self.addCleanup(self._release_workers)
        self.release = None

    def _release_workers(self):
        if self.release is not None:
            self.release.set()
        for t in list(getattr(sio, "_SUPERVISED", [])):
            t.join(3)

    def _held(self):
        import threading
        real, entered, self.release = os.read, threading.Event(), threading.Event()
        release = self.release

        def held(fd, n):
            entered.set()
            release.wait(10)
            return real(fd, n)
        return held, entered

    @unittest.skipUnless(POSIX, "the held read is injected on POSIX")
    def test_held_read_is_answered_refused_before_release(self):
        p = self.put(self.o("f"), b"abc")
        held, entered = self._held()
        with mock.patch.object(os, "read", held):
            err = self.refused("deadline", sio.read_regular_supervised, p, 100, time.monotonic() + 0.03,
                               owned_dir=self.owned)
            still_held = not self.release.is_set()
        self.assertTrue(entered.is_set(), "the worker never reached the read")
        self.assertTrue(still_held)
        self.assertIn("budget", str(err))

    @unittest.skipUnless(POSIX, "the held read is injected on POSIX")
    def test_a_second_call_while_one_is_stuck_is_refused_at_once_with_no_new_thread(self):
        import threading
        p = self.put(self.o("f"), b"abc")
        held, entered = self._held()
        with mock.patch.object(os, "read", held):
            n0 = threading.active_count()
            self.refused("deadline", sio.read_regular_supervised, p, 100, time.monotonic() + 0.03)
            n1 = threading.active_count()
            # a 5 s budget: a second worker would hold this call until Base's 2 s alarm - returning proves "at once"
            err = self.refused("deadline", sio.read_regular_supervised, p, 100, time.monotonic() + 5.0)
            n2 = threading.active_count()
            for _ in range(20):
                self.refused("deadline", sio.read_regular_supervised, p, 100, time.monotonic() + 5.0)
            n3 = threading.active_count()
        self.assertEqual((n1 - n0, n2 - n1, n3 - n1), (1, 0, 0))
        self.assertIn("still stuck", str(err))

    def test_results_and_refusals_pass_through_and_the_slot_is_reused(self):
        p = self.put(self.o("f"), b"abc")
        self.assertEqual(sio.read_regular_supervised(p, 100, time.monotonic() + 2.0, owned_dir=self.owned), b"abc")
        self.assertEqual(sio.read_regular_supervised(p, 100, time.monotonic() + 2.0), b"abc")  # the finished worker frees it
        self.refused("too-big", sio.read_regular_supervised, p, 2, time.monotonic() + 2.0)
        with self.assertRaises(ValueError):
            sio.read_regular_supervised(p, 100, None)
        if POSIX:
            os.symlink(self.outside, self.o("lnk"))
            self.put(self.x("f"), b"OUTSIDE")
            self.refused("link", sio.read_regular_supervised, self.o("lnk", "f"), 100, time.monotonic() + 2.0,
                         owned_dir=self.owned)

    @unittest.skipUnless(POSIX, "write_atomic writes on POSIX only")
    def test_write_atomic_temp_name_fits_a_255_byte_name_limit(self):
        for name in ("n" * 240, "한" * 80):   # 240 bytes each: valid names whose old temp name was 262 bytes
            target = self.o(name)
            sio.write_atomic(target, b"x", self.owned)
            self.assertEqual(self.get(target), b"x")
            sio.write_atomic(target, b"y", self.owned)
            self.assertEqual(self.get(target), b"y")
        self.assertEqual(sorted(os.listdir(self.owned)), sorted(["n" * 240, "한" * 80]))


def _birth_writer(barrier, results, owned, files, tag):
    """One of BirthRace's real writers: one row into each not-yet-existing file, all writers let go at once."""
    bad = []
    for i in range(files):
        barrier.wait(30)
        try:
            sio.append_owned(os.path.join(owned, "l%d" % i), "row-%d-%d\n" % (tag, i), owned)
        except OSError as e:
            bad.append("file %d writer %d: %s" % (i, tag, e))
    results.put(bad)


@unittest.skipUnless(POSIX, "Windows refuses safe-io appends and writes by design; WindowsNative asserts that")
class BirthRace(Base):
    """SAFEIO-BIRTHRACE: when processes create ONE new name below a folder handle at the same moment, macOS fails a
    loser's O_CREAT open with ENOENT although the name is there. No append and no lock may be dropped because of it."""

    @contextlib.contextmanager
    def lost_birth(self, name, winner=None):
        """The first O_CREAT open of `name` below a folder handle fails as a lost birth does: `winner()` first puts at
        the name what the other process left there, then ENOENT. Yields the list of such opens."""
        real, opens = os.open, []

        def fake(path, flags, mode=0o777, *, dir_fd=None):
            if path == name and dir_fd is not None and flags & os.O_CREAT:
                opens.append(flags)
                if len(opens) == 1:
                    if winner is not None:
                        winner()
                    raise FileNotFoundError(errno.ENOENT, os.strerror(errno.ENOENT), path)
            return real(path, flags, mode, dir_fd=dir_fd)
        with mock.patch.object(os, "supports_dir_fd", os.supports_dir_fd | {fake}), mock.patch.object(os, "open", fake):
            yield opens

    @unittest.skipUnless(hasattr(os, "fork"), "needs fork")
    def test_processes_creating_one_new_file_lose_nothing(self):
        # real processes: where the kernel has the race (macOS) about half the first appends failed without the retry;
        # where it does not, this passes either way - the injected cells below are the ones that fail everywhere
        if hasattr(signal, "setitimer"):
            signal.setitimer(signal.ITIMER_REAL, 0)  # bounded by the waits below instead of the 2 s watchdog
        writers, files = 4, 60
        ctx = multiprocessing.get_context("fork")
        barrier, results = ctx.Barrier(writers), ctx.Queue()
        procs = [ctx.Process(target=_birth_writer, args=(barrier, results, self.owned, files, tag))
                 for tag in range(writers)]
        for p in procs:
            p.daemon = True
            p.start()
        bad = [line for _ in procs for line in results.get(timeout=60)]
        for p in procs:
            p.join(60)
            self.assertEqual(p.exitcode, 0)
        self.assertEqual(bad, [], "%d appends failed" % len(bad))
        for i in range(files):
            self.assertEqual(sorted(self.get(self.o("l%d" % i)).splitlines(True)),
                             sorted(b"row-%d-%d\n" % (tag, i) for tag in range(writers)))

    def test_a_lost_birth_append_is_not_lost(self):
        with self.lost_birth("f", lambda: self.put(self.o("f"), b"W\n")) as opens:
            sio.append_owned(self.o("f"), b"L\n", self.owned)
        self.assertEqual(self.get(self.o("f")), b"W\nL\n")
        self.assertEqual(len(opens), 2)

    def test_the_retried_open_runs_the_same_checks(self):
        victim = self.put(self.x("victim"))
        # a second name of another file: refused by the check AFTER the open (st_nlink)
        with self.lost_birth("hard", lambda: os.link(victim, self.o("hard"))) as opens:
            self.refused("hard-link", sio.append_owned, self.o("hard"), b"DATA", self.owned)
        self.assertEqual(len(opens), 2)
        # a link: refused again, nothing is followed
        with self.lost_birth("soft", lambda: os.symlink(victim, self.o("soft"))):
            self.refused("link", sio.append_owned, self.o("soft"), b"DATA", self.owned)
        # a FIFO: refused by the look BEFORE the open, so the retried attempt never opens it
        with self.lost_birth("pipe", lambda: os.mkfifo(self.o("pipe"))) as opens:
            self.refused("not-regular", sio.append_owned, self.o("pipe"), b"DATA", self.owned)
        self.assertEqual(len(opens), 1)
        self.assertEqual(self.get(victim), b"OLD")

    def test_the_retry_is_bounded_and_a_missing_folder_still_fails(self):
        os.mkdir(self.o("gone"))
        real, opens = os.open, []

        def fake(path, flags, mode=0o777, *, dir_fd=None):
            if path == "f" and flags & os.O_CREAT:
                if not opens:
                    os.rmdir(self.o("gone"))  # removed for good after the walk: every real open now fails
                opens.append(1)
            return real(path, flags, mode, dir_fd=dir_fd)
        # no waiting between tries (a measured duration would depend on the machine's load)
        with mock.patch.object(os, "open", fake), \
                mock.patch.object(time, "sleep", side_effect=AssertionError("the retry must not wait")):
            with self.assertRaises(FileNotFoundError) as cm:
                sio.append_owned(self.o("gone", "f"), b"x", self.owned)
            self.assertEqual((cm.exception.errno, len(opens)), (errno.ENOENT, sio.BIRTH_TRIES))
            # never there at all: the walk says so at once, no file open is tried
            self.assertRaises(FileNotFoundError, sio.append_owned, self.o("never", "f"), b"x", self.owned)
            self.assertEqual(len(opens), sio.BIRTH_TRIES)
        self.assertLessEqual(sio.BIRTH_TRIES, 16)

    def test_only_a_missing_name_is_tried_again(self):
        real, opens = os.open, []

        def fake(path, flags, mode=0o777, *, dir_fd=None):
            if path == "f" and flags & os.O_CREAT:
                opens.append(1)
                raise PermissionError(errno.EACCES, os.strerror(errno.EACCES), path)
            return real(path, flags, mode, dir_fd=dir_fd)
        with mock.patch.object(os, "open", fake):
            self.assertRaises(PermissionError, sio.append_owned, self.o("f"), b"x", self.owned)
        self.assertEqual(len(opens), 1)

    def test_evalbox_lock_after_a_lost_birth(self):
        import javis_evalbox as evalbox
        store = evalbox.Folder(self.owned, os.open(self.owned, os.O_RDONLY | os.O_DIRECTORY))
        lock = evalbox.StoreLock(store)
        with self.lost_birth(evalbox.LOCK_NAME, lambda: self.put(self.o(evalbox.LOCK_NAME), b"")) as opens:
            self.assertTrue(lock.acquire(0.0))
        lock.release()
        self.assertEqual(len(opens), 2)
        self.assertRaises(FileNotFoundError, store.read, "absent")  # a read of an absent file is answered as before

    def test_fold_lock_and_fold_line_after_a_lost_birth(self):
        import javis_context_fold as fold
        root = fold.CF.Root(self.owned)
        self.addCleanup(root.close)
        lane = types.SimpleNamespace(root=root, store=lambda *parts: os.path.join(root.path, *parts))
        with self.lost_birth(fold.LOCK_NAME, lambda: self.put(self.o(fold.LOCK_NAME), b"")) as opens:
            fd = fold.take_lock(lane)
        self.assertIsNotNone(fd)
        os.close(fd)
        self.assertEqual(len(opens), 2)
        with self.lost_birth("log", lambda: self.put(self.o("log"), b"W\n")):
            fold.append_line(root, lane.store("log"), "L")
        self.assertEqual(self.get(self.o("log")), b"W\nL\n")

    def test_session_record_lock_after_a_lost_birth(self):
        import javis_restore_card as card
        path = self.o("rec.json")
        handle = card._open_record_dir(path)
        self.addCleanup(os.close, handle[1])
        card._HOOK_STATE.dirh = handle
        self.addCleanup(setattr, card._HOOK_STATE, "dirh", None)
        with self.lost_birth(".rec.json.lock", lambda: self.put(self.o(".rec.json.lock"), b"")) as opens:
            fd = card._lock_record(path, 0.0)
        self.assertIsNotNone(fd, "the record lock was dropped")
        card._unlock_record(fd)
        self.assertEqual(len(opens), 2)


if __name__ == "__main__":
    unittest.main()
