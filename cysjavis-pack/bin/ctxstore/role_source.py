"""role_source - the role a surface HAD when its deliveries happened (CTXSTORE-COPY condition 4).

The ledger rows carry no role, and the base kit asked the roster alive at fold time, so every seat
closed before the fold came out role-unknown (audit MAJ-5). This module asks sources that recorded
(surface, time, role) when it happened, all read-only, all in the lane's own daemon state directory
(the directory of the lane key's --socket):

  1. transcripts  transcripts.db `lines` (ts, surface_id, role): every screen line the daemon recorded,
                  with the surface's role at that moment. FIX 1b M9a: when its WAL is not empty, the db, -wal
                  and -shm are CLONED (APFS clonefile - the daemon's files are only read: no lock, no write, no
                  checkpoint) into a new directory below the lane's .ctxstore-tmp, and the COPY is opened, so
                  rows still in the WAL are seen. The copy is refused - and the main file is read immutable as
                  before (rows only in the WAL unseen) - when the db or the WAL header changed while it was
                  copied, or the copy cannot be opened or read. The copy is removed after the fold's reads.
                  FIX 2 / M11: the copy folder is made and cleaned through held handles only (the store root's
                  handle -> the folder holding it -> .ctxstore-tmp -> the new folder; clonefileat into it), and the
                  names sqlite opens by path are proved to be the cloned files right after the connect and after
                  the last read - otherwise the copy is refused, or its rows are discarded.
  2. acl          acl-owner-granted.jsonl (to_surface, payload.to_role, ts) - same day first, then any
                  day of the same daemon incarnation
  3. queue        queue-state.json + queue-expired.json (surface_id, role, enqueued_at), same way
  4. saved        <out>/_role-map/<date>.json written by an earlier fold of the same date (this is how the
                  copy keeps the knowledge after the sources above rotate away)
  5. live         the roster the lane key read from the lane's own socket - ONLY for the daemon
                  incarnation that is running now (a surface number of an earlier daemon is not the same seat)
A daemon incarnation is cut by the ledger's own boot rows (origin == "boot", daemon_epoch); a surface
is keyed (surface, incarnation), so one number reused by a later daemon is a different seat.
FIX 1b M9b: when nothing lies at or before a seat's first delivery (its launch send), single_role() names the role
only when every observation of that (surface, incarnation) names the same one - see its docstring.
FIX 1 M3 (reviewer-codex BLOCK): no source wins by its rank any more. Each one is an observation WITH A TIME
(transcripts runs, acl, queue, the live roster at fold time) and decide() names a role only when the observations
cover the delivery times: the newest one at or before the first delivery, nothing else in between, and the next
one after the last delivery agrees - or the transcripts view is complete through the last delivery (no unseen WAL
rows after the view's horizon). Otherwise role-unknown with the reason: an honest unknown beats a wrong role.
"""
import json
import os
import sqlite3
import stat
import sys
import time
import urllib.parse

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)
import confined  # noqa: E402  (FIX 1 M1: the saved role map is read no-follow below the held store root)

ROLE_MAP_DIR = "_role-map"
_CLOEXEC = getattr(os, "O_CLOEXEC", 0)


def boots(rows):
    """[(ts, daemon_epoch)] from the ledger's boot rows, oldest first."""
    out = []
    for d in rows:
        if d.get("origin") == "boot" and isinstance(d.get("ts_epoch"), (int, float)):
            out.append((float(d["ts_epoch"]), d.get("daemon_epoch")))
    return sorted(out)


def incarnation(ts, bts):
    """Label of the daemon incarnation that was running at ts: 'e<daemon_epoch>' of the last boot row at
    or before ts, or 'pre' for rows older than every boot row the ledger still holds."""
    lab = "pre"
    for b, ep in bts:
        if ts >= b:
            lab = "e%.3f" % float(ep) if isinstance(ep, (int, float)) else "b%.3f" % b
    return lab


def _first_id_at_or_after(c, t, lo, hi):
    while lo < hi:
        mid = (lo + hi) // 2
        r = c.execute("SELECT ts FROM lines WHERE id >= ? ORDER BY id LIMIT 1", (mid,)).fetchone()
        if r is None or r[0] >= t:
            hi = mid
        else:
            lo = mid + 1
    return lo


MARGIN_S = 300.0   # FIX 1 M3: lines reach the db in batches, so a row still in the WAL may carry a ts a little
                   # before the newest ts the main file shows; the view is trusted only up to that ts - MARGIN_S
INF = float("inf")


def segments(day0, day1, bts):
    """[(start, end, incarnation)] - the parts of [day0, day1) cut by the ledger's boot rows."""
    cuts = [day0] + [b for b, _ in bts if day0 < b < day1] + [day1]
    return [(a, b, incarnation(a, bts)) for a, b in zip(cuts, cuts[1:])]


_AT_FDCWD = -2           # <sys/fcntl.h> on macOS: a path relative to the working directory (here: absolute)


def _at(p):
    return (p.dfd, p.name) if isinstance(p, confined.At) else (_AT_FDCWD, p)


def _clonefile(src, dst):
    """FIX 1b M9a: APFS clonefile - a copy-on-write copy of src at dst; src is only read (no lock, no write).
    FIX 2 / M11: clonefileat(2), so a confined.At destination is made through its held folder handle, never by path.
    CLONE_NOFOLLOW | CLONE_NOOWNERCOPY. Raises OSError (not macOS, another volume, ...)."""
    import ctypes
    lib = ctypes.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)
    fn = lib.clonefileat
    fn.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint32]
    fn.restype = ctypes.c_int
    (sfd, sname), (dfd, dname) = _at(src), _at(dst)
    if fn(sfd, os.fsencode(sname), dfd, os.fsencode(dname), 0x0001 | 0x0002) != 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e), src)


_CLONE = _clonefile      # tests put a wrapper here (a change while copying, a broken copy)
COPY_TRIES = 3
VIEW_PREFIX = "ctxstore-tview-"
COPY_NAME = "transcripts.db"


class NoCopy(Exception):
    pass


def _stamp(p):
    """(inode, size, mtime_ns, ctime_ns) of a plain file; None when absent. A link or anything else is refused.
    FIX 2 / S4: a confined.At name is stat-ed through its held folder."""
    try:
        st = os.stat(p.name, dir_fd=p.dfd, follow_symlinks=False) if isinstance(p, confined.At) else os.lstat(p)
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(st.st_mode):
        raise NoCopy("%s is not a plain file" % p)
    return (st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)


def _wal_header(p, n=32):
    """The first n bytes - read only. WAL: 32 (checkpoint sequence and salts change when the WAL restarts).
    -shm: SHM_HEAD (FIX 2 / M13, S11)."""
    if isinstance(p, confined.At):
        fd = os.open(p.name, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=p.dfd)
    else:
        fd = os.open(p, os.O_RDONLY | os.O_NOFOLLOW)
    try:
        return os.read(fd, n)
    finally:
        os.close(fd)


# FIX 2 / M13 (S11): the -shm's first 96 bytes are the WAL-index header (two copies of 48) - a commit changes them and
# leaves the file's stat stamp as it was; a reader changes only the read marks after them (measured 2026-11-23,
# _evidence/CTXSTORE-COPY/fix2-shm_probe.py). So the copy compares these bytes, not the read marks.
SHM_HEAD = 96


def _with(db, n):
    """db + suffix n, through the same held folder when db is a confined.At."""
    return confined.At(db.dfd, db.name + n, db + n) if isinstance(db, confined.At) else db + n


def _live(db):
    """FIX 2 / M13 (S10): (db stamp, WAL stamp, WAL first 32 bytes) of the daemon's files - stat and read only."""
    w = _with(db, "-wal")
    ws = _stamp(w)
    return _stamp(db), ws, (_wal_header(w) if ws is not None else None)


def _live_changed(b, a):
    """FIX 2 / M13 (S10): why the immutable read of the main file (stamps b taken right before the open, a after the
    last read) is not one view, or None. The main file written (a checkpoint) -> not one view. The WAL absent or empty
    at the open (the claim 'every line seen' rests on it) -> any change of it. A WAL that already held frames: the
    claim was only 'trusted up to the newest line - MARGIN_S', so frames appended to it change nothing read; a new WAL
    (inode) or a restarted one (header) is still a change."""
    if a[0] != b[0]:
        return "the main file changed"
    if b[1] is None or b[1][1] == 0:
        if (a[1], a[2]) != (b[1], b[2]):
            return "the WAL was written after it was found empty"
        return None
    if a[1] is None or a[1][0] != b[1][0] or a[1][1] < b[1][1] or a[2] != b[2]:
        return "the WAL was replaced or restarted"
    return None


class _Scratch(object):
    """FIX 2 / M11: the copy folder .ctxstore-tmp/ctxstore-tview-<random>, held: `tmp` and `dest` are confined.Root
    handles; `path` is the filesystem's own name of dest (sqlite is given that path - see View._prove)."""

    def __init__(self, tmp, dest):
        self.tmp, self.dest = tmp, dest
        self.path = dest.path

    def fd(self):
        return self.dest.fd()

    def remove(self):
        """Unlink the copy's files through the held folder, then remove the folder through .ctxstore-tmp's handle.
        Anything unexpected stays (rmdir fails on a non-empty folder)."""
        try:
            fd = self.dest.fd()
            for n in os.listdir(fd):
                if n.startswith(COPY_NAME):
                    os.unlink(n, dir_fd=fd)
            os.rmdir(self.dest.name, dir_fd=self.tmp.fd())
        finally:
            self.dest.close()
            self.tmp.close()


def _scratch(out_root):
    """A NEW directory .ctxstore-tmp/ctxstore-tview-<random> beside the store root (backfill_guard's temp rule).
    FIX 2 / M11 (codex copy-parent-change): made through handles only - the store root's held handle -> the folder that
    holds it (confined.Root.held_parent, never dirname(path) by name) -> .ctxstore-tmp -> the new folder. Returns a
    _Scratch. Raises confined.Refused / OSError."""
    own = isinstance(out_root, str)
    root = confined.Root(out_root) if own else out_root
    try:
        parent = root.held_parent()
        try:
            tmp = parent.make_dir_held(".ctxstore-tmp")
        finally:
            parent.close()
        try:
            return _Scratch(tmp, tmp.make_unique_dir_held(VIEW_PREFIX))
        except BaseException:
            tmp.close()
            raise
    finally:
        if own:
            root.close()


def _copy(src, sc):
    """FIX 1b M9a: clone db, -wal, -shm into the copy folder between two readings of the db's stamp and the WAL's
    header. The WAL is cloned first: frames appended after that are simply not in the snapshot. If the db was written
    (a checkpoint) or the WAL restarted in between, the pair is not one moment - try again, COPY_TRIES times, then
    NoCopy. The daemon's files are only stat-ed, read and cloned.
    FIX 2 / M11: sc is a held _Scratch; every clone, removal and open goes through its handle. Returns (path of the
    copy for sqlite, {suffix: handle of each cloned file, opened through the folder handle right after the copy})."""
    names = ("-wal", "-shm", "")
    fd = sc.fd()
    def db(n):                                      # FIX 2 / S4: the daemon's files through the held state folder
        return _with(src, n)
    for attempt in range(COPY_TRIES):
        b = {n: _stamp(db(n)) for n in names}
        if b[""] is None or b["-wal"] is None:
            raise NoCopy("db or WAL vanished")
        hb = _wal_header(db("-wal"))
        sb = _wal_header(db("-shm"), SHM_HEAD) if b["-shm"] is not None else None     # FIX 2 / M13 (S11)
        for n in names:
            try:
                os.unlink(COPY_NAME + n, dir_fd=fd)
            except FileNotFoundError:
                pass
            if b[n] is not None:
                _CLONE(db(n), confined.At(fd, COPY_NAME + n, os.path.join(sc.path, COPY_NAME + n)))
        a = {n: _stamp(db(n)) for n in names}       # FIX 2 / M13 (S11): the -shm re-stamped too, and its header re-read
        if (a[""] == b[""] and a["-wal"] is not None and a["-wal"][0] == b["-wal"][0]
                and a["-wal"][1] >= b["-wal"][1] and _wal_header(db("-wal")) == hb
                and a["-shm"] == b["-shm"] and (sb is None or _wal_header(db("-shm"), SHM_HEAD) == sb)):
            held = {}
            try:
                for n in names:
                    if b[n] is not None:
                        held[n] = os.open(COPY_NAME + n, os.O_RDONLY | os.O_NOFOLLOW | _CLOEXEC, dir_fd=fd)
            except BaseException:
                for h in held.values():
                    os.close(h)
                raise
            return os.path.join(sc.path, COPY_NAME), held
    raise NoCopy("the db, its WAL header or its -shm header changed while it was copied (%d attempts)" % COPY_TRIES)


class View(object):
    """FIX 1b M9a: the transcripts database as the fold reads it - the copy (WAL rows seen) or the main file
    (immutable). conn None when absent/unreadable; complete: see transcripts_obs; newest: newest line ts seen."""

    def __init__(self, state, out_root):
        """state: the lane's state folder as a held confined.Root (FIX 2 / S4), or None when it is absent."""
        self.conn, self.complete, self.newest, self.dest, self.how = None, -INF, None, None, ""
        self.held, self.copy_path, self.stamps = {}, None, None
        # UNIT 20 / case 8: True only when the lane has no transcripts database at all. A database that is present but
        # unread, unreadable or only partly visible has history this fold did not see - a role is never bridged across it.
        self.absent = False
        if state is None:
            self.db, self.how, self.absent = None, "absent: the lane's state folder", True
            return
        sfd = state.handle()
        self.db = confined.At(sfd, "transcripts.db", os.path.join(state.path, "transcripts.db"))
        try:
            st = os.stat("transcripts.db", dir_fd=sfd, follow_symlinks=False)
            present = stat.S_ISREG(st.st_mode)
        except FileNotFoundError:
            present = False
        if not present:
            self.how, self.absent = "absent: %s" % self.db, True
            return
        try:
            try:
                self.wal_b = os.stat("transcripts.db-wal", dir_fd=sfd, follow_symlinks=False).st_size
            except FileNotFoundError:
                self.wal_b = 0
            if self.wal_b:
                try:
                    self.dest = _scratch(out_root)
                    p, self.held = _copy(self.db, self.dest)
                    self.copy_path = p
                    self.conn = sqlite3.connect("file:%s?mode=ro" % urllib.parse.quote(p), uri=True)
                    self._prove("right after the connect")
                    self._ends()                         # an unreadable copy raises here
                    self.complete = self.newest - MARGIN_S if self.newest is not None else -INF
                    self.how = ("copy (db + WAL %d B + shm cloned %s); lines trusted up to %s" % (
                        self.wal_b, time.strftime("%H:%M:%S"), _hms(self.complete)))
                    return
                except Exception as e:
                    self._drop()
                    self.how = "copy refused (%s); " % (e,)
            # FIX 2 / S4: sqlite opens the main file by PATH; it must be the file in the held state folder - proved
            # right after the connect and after the last read, like the copy (View._prove / still_same)
            # FIX 2 / M13 (S10): what this read covers rests on the db and its WAL as they are right before the open -
            # stamped here and again after the last read (still_same); never on the size read before the copy attempt
            self.stamps = _live(self.db)
            wal_now = self.stamps[1][1] if self.stamps[1] is not None else 0
            self.held = {"": os.open("transcripts.db", os.O_RDONLY | os.O_NOFOLLOW | _CLOEXEC, dir_fd=sfd)}
            self.copy_path = str(self.db)
            self.conn = sqlite3.connect("file:%s?mode=ro&immutable=1" % str(self.db), uri=True)
            self._prove("right after the connect")
            self._ends()
            if self.newest is None:
                self.complete = INF if wal_now == 0 else -INF
            else:
                self.complete = INF if wal_now == 0 else self.newest - MARGIN_S
            self.how += ("immutable; " + ("WAL empty at the open - every line seen if it stays so (checked after the "
                                          "last read)" if wal_now == 0 else
                         "WAL %d B not seen - lines trusted only up to %s" % (wal_now, _hms(self.complete))))
        except Exception as e:
            self._drop()
            self.complete, self.newest, self.how = -INF, None, "unreadable: %r" % (e,)

    def _ends(self):
        # two statements: SQLite's min/max shortcut applies only to a lone min() or max() -
        # "SELECT min(id), max(id)" scans the whole table (measured ~40 s on the 27 GB dept-5 db)
        self.lo = self.conn.execute("SELECT min(id) FROM lines").fetchone()[0]
        self.hi = self.conn.execute("SELECT max(id) FROM lines").fetchone()[0]
        self.newest = (None if self.hi is None else
                       float(self.conn.execute("SELECT ts FROM lines WHERE id = ?", (self.hi,)).fetchone()[0]))

    def _prove(self, when):
        """FIX 2 / M11 (head's Q1): sqlite opens the copy BY PATH; the names it reaches must be the very files cloned
        into the held folder - (device, inode) of each name == of the handle opened through the folder right after the
        copy. Any difference -> NoCopy (the copy is not used)."""
        for n, h in self.held.items():
            st, want = os.stat(self.copy_path + n), os.fstat(h)
            if (st.st_dev, st.st_ino) != (want.st_dev, want.st_ino):
                raise NoCopy("%s: %s is not the file cloned into the held copy folder (%s)"
                             % (when, self.copy_path + n, "device/inode differ"))

    def still_same(self):
        """FIX 2 / M11: after the last read - True when there is no copy, or the copy's names still lead to the files
        cloned; False (with the reason in self.how) otherwise."""
        if self.conn is None or not self.held:
            return True
        try:
            self._prove("after the last read")
            if self.stamps is not None:              # FIX 2 / M13 (S10): the immutable read was one view of the daemon's db
                why = _live_changed(self.stamps, _live(self.db))
                if why:
                    raise NoCopy("the daemon wrote transcripts.db while it was read: %s" % why)
            return True
        except (NoCopy, OSError) as e:
            self.how = "%s discarded (%s); " % ("view" if self.stamps is not None else "copy", e)
            return False

    def _drop(self):
        if self.conn is not None:
            self.conn.close()
            self.conn = None
        for h in self.held.values():
            os.close(h)
        self.held = {}
        if self.dest is not None:
            try:
                self.dest.remove()
            except OSError:
                pass
            self.dest = None

    def close(self):
        self._drop()


def _hms(t):
    return ("every line" if t == INF else "nothing" if t == -INF else
            time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t)))


def transcripts_obs(view, day0, day1, bts):
    """FIX 1 M3: ({(surface, inc): [[role, first_ts, last_ts], ...] in time order}, note, complete_until).
    A run is a stretch of consecutive lines of one surface with one role. complete_until: the view holds every line
    up to that ts: +inf when the WAL is empty, the newest visible ts - MARGIN_S when it is not (FIX 1b M9a: the copy
    sees the WAL's committed rows, so that ts is near the present; lines still buffered in the daemon may carry an
    earlier ts), -inf when the db is absent or unreadable."""
    out = {}
    if view.conn is None:
        return out, view.how, -INF
    c, lo, hi = view.conn, view.lo, view.hi
    try:
        if lo is None:
            return out, "empty; " + view.how, view.complete
        complete = view.complete
        n = 0
        for a, b, inc in segments(day0, day1, bts):
            ia = _first_id_at_or_after(c, a, lo, hi + 1)
            ib = _first_id_at_or_after(c, b, lo, hi + 1)
            for sid, role, ts in c.execute(
                    "SELECT surface_id, role, ts FROM lines WHERE id >= ? AND id < ? ORDER BY id", (ia, ib)):
                n += 1
                if not role:                       # measured 2026-11-22: 0 of 599,937 lines had no role
                    continue
                runs = out.setdefault((str(sid), inc), [])
                if runs and runs[-1][0] == role:
                    runs[-1][2] = float(ts)
                else:
                    runs.append([role, float(ts), float(ts)])
        note = "read %d lines; newest line seen %s; %s" % (n, _hms(view.newest), view.how)
        return out, note, complete
    except Exception as e:
        return {}, "unreadable: %r" % (e,), -INF


def _state_text(state, name):
    """FIX 2 / S4: a file of the held state folder, read through its handle (no link followed); None when absent,
    a link, not a plain file or unreadable."""
    if state is None:
        return None
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | _CLOEXEC, dir_fd=state.handle())
    except OSError:
        return None
    with os.fdopen(fd, "rb") as f:
        if not stat.S_ISREG(os.fstat(f.fileno()).st_mode):
            return None
        return f.read().decode("utf-8", "replace")


def _jsonl(text):
    for ln in (text or "").splitlines():
        ln = ln.strip()
        if ln:
            try:
                yield json.loads(ln)
            except Exception:
                continue


def _state_root(state_dir):
    """FIX 2 / S4: a held Root on the state folder - the lane key's (already held), or one opened here for a path
    (tests and old callers); None when the folder is absent."""
    if not isinstance(state_dir, str):
        return state_dir, False
    try:
        return confined.Root.held(os.open(state_dir, os.O_RDONLY | os.O_DIRECTORY | _CLOEXEC)), True
    except FileNotFoundError:
        return None, False


def event_obs(state, bts):
    """[(surface, inc, ts, role, source)] from acl grants and queue files of the held state folder."""
    out = []
    for d in _jsonl(_state_text(state, "acl-owner-granted.jsonl")):
        pl = d.get("payload") or {}
        if d.get("to_surface") is not None and pl.get("to_role") and isinstance(d.get("ts"), (int, float)):
            out.append((str(d["to_surface"]), incarnation(float(d["ts"]), bts), float(d["ts"]), pl["to_role"], "acl"))
    for name in ("queue-state.json", "queue-expired.json"):
        try:
            items = json.loads(_state_text(state, name))
        except Exception:
            continue
        for d in items if isinstance(items, list) else []:
            if d.get("surface_id") is not None and d.get("role") and isinstance(d.get("enqueued_at"), (int, float)):
                t = float(d["enqueued_at"])
                out.append((str(d["surface_id"]), incarnation(t, bts), t, d["role"], "queue"))
    return out


def load_saved(out_root, date):
    """out_root: the lane key's confined.Root, or a path (then a Root is opened here). A link anywhere below the
    root, or an unreadable map, gives no saved evidence (the writer refuses the link later)."""
    own = isinstance(out_root, str)
    try:
        root = confined.Root(out_root) if own else out_root
    except confined.Refused:
        return {}
    try:
        t = root.read_text(os.path.join(root.given, ROLE_MAP_DIR, "%s.json" % date))
        d = json.loads(t) if t is not None else {}
        if d.get("rule", 0) < RULE:                # FIX 1 M3: a map from the day-level rule is not evidence
            return {}
        return {(e["surface"], e["inc"]): e for e in d.get("entries") or []
                if e.get("role") and isinstance(e.get("span"), list) and len(e["span"]) == 2}
    except Exception:
        return {}
    finally:
        if own:
            root.close()


def decide(points, a, b, complete_until, view_absent=True):
    """FIX 1 M3: the role at the deliveries [a, b] of one seat from time-stamped observations [(ts, role, source)].
    A role is named only when (1) the newest observation at or before the first delivery names it, (2) no
    observation between the first and the last delivery names another, and (3) either the next observation at or
    after the last delivery names it too, or the transcripts view is complete through the last delivery. Anything
    else is (None, reason): an honest unknown, never the nearest guess."""
    pts = sorted(points, key=lambda p: p[0])
    before = [p for p in pts if p[0] <= a]
    if not before:
        return None, "no observation at or before the first delivery"
    rb = {p[1] for p in before if p[0] == before[-1][0]}
    if len(rb) != 1:
        return None, "two roles at the same moment before the deliveries: %s" % sorted(rb)
    role = rb.pop()
    src_b = before[-1][2]
    other = sorted({p[1] for p in pts if a < p[0] < b} - {role})
    if other:
        return None, "the role changed during the deliveries (%s, then %s)" % (role, other)
    after = [p for p in pts if p[0] >= b]
    if after:
        ra = {p[1] for p in after if p[0] == after[0][0]}
        if ra != {role}:
            return None, ("%s before the deliveries, %s after them - when it changed is not known"
                          % (role, sorted(ra)))
        if not view_absent and b > complete_until:      # UNIT 20 / case 8 (codex CTX-F2-M2)
            return None, ("%s before the deliveries and after them, but the screen lines between are trusted only up to "
                          "%s and the deliveries run to %s - a role is not bridged across lines this fold did not see"
                          % (role, _hms(complete_until), _hms(b)))
        return role, "%s seen at or before the first delivery (%s) and after the last (%s)" % (role, src_b, after[0][2])
    if b <= complete_until:
        return role, "%s seen at or before the first delivery (%s); screen lines complete through the last delivery" % (
            role, src_b)
    return None, ("%s seen before the deliveries, but later screen lines are not all visible and nothing after the "
                  "deliveries confirms it" % role)


def _other_role_line(view, sid, role, t0, t1):
    """FIX 1b M9b: the first line of surface sid in [t0, t1) whose role is set and is not `role` - (ts, role) or None.
    Raises when the view cannot be read (the caller then names no role)."""
    c = view.conn
    if c is None or view.lo is None:
        raise RuntimeError("no transcripts view")
    ia = _first_id_at_or_after(c, t0, view.lo, view.hi + 1)
    ib = _first_id_at_or_after(c, t1, view.lo, view.hi + 1)
    r = c.execute("SELECT ts, role FROM lines WHERE id >= ? AND id < ? AND surface_id = ? AND role IS NOT NULL "
                  "AND role != '' AND role != ? ORDER BY id LIMIT 1", (ia, ib, int(sid), role)).fetchone()
    return (float(r[0]), r[1]) if r else None


def single_role(view, sid, pts, a, b, complete, t0, t1, view_absent=True):
    """FIX 1b M9b (ADDENDUM-2): the role of a seat's deliveries when no observation lies at or before the first one
    (its launch send comes seconds before its first screen line). A role is named only when EVERY observation of the
    (surface, incarnation) names the same single role: the day's observations `pts` (transcripts lines among them,
    acl grants, queue items, the roster) AND every line of the surface in [t0, t1) - the incarnation's boot row (FIX 2 / M13:
    required - without it no role is named) to the next boot row (or the newest line seen) - and the deliveries
    are covered after the last one (an observation at or after it, or the view complete through it). A surface does
    not hold a role before it exists, so the deliveries before its first line carry that role. Otherwise (None, why)."""
    if not any(p[2] == "transcripts" for p in pts):
        return None, "no observation at or before the first delivery, and no screen line of this daemon life"
    roles = sorted({p[1] for p in pts})
    if len(roles) != 1:
        return None, "no observation at or before the first delivery, and this daemon life shows %s" % roles
    role = roles[0]
    try:
        other = _other_role_line(view, sid, role, t0, t1)
    except Exception as e:
        return None, "no observation at or before the first delivery; the daemon life could not be read (%r)" % (e,)
    if other:
        return None, ("no observation at or before the first delivery; %s at %s in the same daemon life"
                      % (other[1], _hms(other[0])))
    if not (any(p[0] >= b for p in pts) or b <= complete):
        return None, ("%s is the only role of this daemon life so far, but nothing after the last delivery confirms it "
                      "and later lines are not all visible" % role)
    if not view_absent and b > complete:                 # UNIT 20 / case 8: the same bridge, in the first-delivery rule
        return None, ("%s is the only role this view shows for the daemon life, but its lines are trusted only up to %s "
                      "and the deliveries run to %s" % (role, _hms(complete), _hms(b)))
    first = min(p[0] for p in pts if p[2] == "transcripts")
    return role, ("%s is the only role of this daemon life (%d observations, %s to %s); deliveries before its first "
                  "screen line (%s) belong to its launch" % (role, len(pts), _hms(t0), _hms(min(t1, view.newest or t1)),
                                                             _hms(first)))


def _look_back(view, sid, before_ts, floor_ts):
    """The newest transcripts line of surface sid in [floor_ts, before_ts) - only when the day holds no observation
    before the first delivery (a seat that has been running since an earlier day). (ts, role) or None.
    FIX 1b M9a: read through the same view as the day (the copy when there is one)."""
    c = view.conn
    try:
        if c is None or view.lo is None:
            return None
        lo, hi = view.lo, view.hi
        ia = _first_id_at_or_after(c, floor_ts, lo, hi + 1)
        ib = _first_id_at_or_after(c, before_ts, lo, hi + 1)
        r = c.execute("SELECT ts, role FROM lines WHERE id >= ? AND id < ? AND surface_id = ? AND role IS NOT NULL "
                      "AND role != '' ORDER BY id DESC LIMIT 1", (ia, ib, int(sid))).fetchone()
        return (float(r[0]), r[1]) if r else None
    except Exception:
        return None


def resolve(keys, date, day0, day1, state_dir, out_root, live, current_inc, bts, spans=None, now=None):
    """keys: iterable of (surface, inc). spans: {key: (first delivery ts, last delivery ts)}; now: fold time (the
    roster's time). Returns ({key: (role|None, source, note)}, diagnostics).
    FIX 1 M3: every source is an observation with a time - transcripts runs (first and last line of each run),
    acl grants, queue items, and the live roster at `now` (current incarnation only) - and decide() names a role
    only when those observations cover the delivery times. Without spans (an old caller) a role is named only when
    every observation of the incarnation names the same role, transcripts among them, and the view is complete
    through the part of the day that incarnation ran. A saved role map (written by a FIX 1 fold) is used only when
    nothing current contradicts it."""
    now = time.time() if now is None else now
    state, own = _state_root(state_dir)             # FIX 2 / S4: one handle on the state folder for every read
    try:
        return _resolve_held(keys, date, day0, day1, state, out_root, live, current_inc, bts, spans, now)
    finally:
        if own:
            state.close()


def _resolve_held(keys, date, day0, day1, state_dir, out_root, live, current_inc, bts, spans, now):
    view = View(state_dir, out_root)                 # FIX 1b M9a: one view (the copy when the WAL is not empty)
    try:
        res, diag = _resolve(view, keys, date, day0, day1, state_dir, out_root, live, current_inc, bts, spans, now)
        if view.still_same():
            return res, diag
        how = view.how                               # FIX 2 / M11: the copy's names moved under the reader -
        view._drop()                                 # nothing read from it is used; the other sources decide alone
        view.complete, view.newest, view.how = -INF, None, how + "no transcripts used"
        return _resolve(view, keys, date, day0, day1, state_dir, out_root, live, current_inc, bts, spans, now)
    finally:
        view.close()


def _resolve(view, keys, date, day0, day1, state_dir, out_root, live, current_inc, bts, spans, now):
    tr, tr_note, complete = transcripts_obs(view, day0, day1, bts)
    ev = event_obs(state_dir, bts)
    saved = load_saved(out_root, date)
    seg_end = {inc: b for a, b, inc in segments(day0, day1, bts)}
    res, looked_back, single = {}, 0, 0
    proven = {}                                     # UNIT 20 / case 9: {key: (first, last delivery)} each role was proven for
    for k in keys:
        sid, inc = k
        pts = []
        for role, t0, t1 in tr.get(k) or []:
            pts += [(t0, role, "transcripts"), (t1, role, "transcripts")]
        pts += [(t, r, src) for (s, i, t, r, src) in ev if s == sid and i == inc]
        if inc == current_inc and sid in live:
            pts.append((now, live[sid], "live"))
        span = (spans or {}).get(k)
        if span is not None:
            a, b = span
            start = next((bt for bt, ep in bts if incarnation(bt, bts) == inc), None)
            floor = start                            # FIX 2 / M13 (S12): no 7-day stand-in for a boot row the ledger lost
            if not any(p[0] <= a for p in pts) and complete > -INF and floor is not None:
                lb = _look_back(view, sid, a, floor)
                if lb:
                    looked_back += 1
                    pts.append((lb[0], lb[1], "transcripts"))
            role, note = decide(pts, a, b, complete, view.absent)
            if role is None and not any(p[0] <= a for p in pts):            # FIX 1b M9b
                if start is None:                    # FIX 2 / M13 (S12): the window read must hold the life's start
                    note = ("no observation at or before the first delivery, and no boot row of this daemon life is "
                            "left in the ledger - no window read can show its start, so no role is named")
                else:
                    end = next((bt for bt, _ep in bts if bt > start), INF)
                    role, note = single_role(view, sid, pts, a, b, complete, floor, end, view.absent)
                    single += role is not None
        else:
            roles = {p[1] for p in pts}
            has_tr = any(p[2] == "transcripts" for p in pts)
            if len(roles) == 1 and has_tr and seg_end.get(inc, day1) <= complete:
                role, note = next(iter(roles)), "the only role observed in this daemon life that day (no delivery times given)"
            else:
                role, note = None, "no delivery times given and the observations do not name one role: %s" % sorted(roles)
        srcs = "+".join(sorted({p[2] for p in pts})) or "none"
        e = saved.get(k)
        if role is None and e is not None and {p[1] for p in pts} <= {e["role"]} and span is not None \
                and e["span"][0] <= span[0] and span[1] <= e["span"][1]:
            # UNIT 20 / case 9 (codex CTX-F2-M3): reused only for deliveries inside the span it was proven for
            res[k] = (e["role"], "saved", "role map of an earlier fold (%s, source %s), proven for the deliveries %s to %s; "
                      "nothing current contradicts it" % (e.get("folded_at"), e.get("source"), _hms(e["span"][0]), _hms(e["span"][1])))
            proven[k] = tuple(e["span"])
            continue
        if role is None and e is not None and span is not None:
            note += "; a saved role (%s) was proven for the deliveries %s to %s only - not reused for %s to %s" % (
                e["role"], _hms(e["span"][0]), _hms(e["span"][1]), _hms(span[0]), _hms(span[1]))
        if role is not None and span is not None:
            proven[k] = tuple(span)
        res[k] = (role, srcs, note)
    diag = {"transcripts": tr_note, "transcripts_newest": view.newest, "event_observations": len(ev),
            "saved_entries": len(saved), "looked_back": looked_back, "single_role_lives": single,
            "proven_spans": {"%s|%s" % k: list(v) for k, v in proven.items()}}
    return res, diag


RULE = 3   # FIX 1 M3: a role map written by the delivery-time rule (2); UNIT 20 / case 9: each entry carries the span it
           # was proven for (3) - load_saved ignores maps of an earlier rule


def role_map_doc(date, folded_at, resolved, proven=None):
    """proven: the diagnostics' "proven_spans" ({"surface|inc": [first, last]}) - an entry without one is written with no
    role reuse possible (span null): load_saved skips it."""
    proven = proven or {}
    out = []
    for (s, i), (r, src, note) in sorted(resolved.items()):
        sp = proven.get("%s|%s" % (s, i)) if r else None
        out.append({"surface": s, "inc": i, "role": r, "source": src, "note": note, "span": sp})
    return {"date": date, "rule": RULE, "folded_at": time.strftime("%Y-%m-%d %H:%M:%S %Z", time.localtime(folded_at)),
            "entries": out}
