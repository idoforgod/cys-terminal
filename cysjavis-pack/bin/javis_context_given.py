#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_context_given.py - what a seat is GIVEN at session start from the work-context store (unit 20, design 3.4).

A separate session-start hook output (hooks/inject-work-map.sh), so it never pushes the restore card out of a preview.
  - line 1 says it is a map of WHAT WAS, as of when, and that newer records may exist (the restore card says what is now);
  - then the seat's own newest daily entry, condensed from its sidecar: the units, their orders, the state pointers
    with time and gap, the open boxes - and the health marks of its pointers (merged here, design 3.3 item 5 as ruled);
  - at most 2,048 bytes (4,096 for the head, who also gets the newest department day index); over budget, lines are
    dropped from the end and the entry's path stays;
  - the seat's role from the daemon (javis_role, authoritative answers only). Role not shown -> NOTHING is printed;
  - a store with no entry yet prints one line that says so (D7). It reads the store only; it writes nothing.
The block is checked with the same rule as the entries (javis_context_fold.entry_violations); a block that breaks it
is replaced by the line with the entry's path.
Usage: javis_context_given.py [--pack P] [--role R] [--budget N]
"""
import argparse
import errno
import json
import os
import re
import stat
import sys
import time

sys.dont_write_bytecode = True   # SEAL-1 layer 4: no bytecode cache before the first sibling import (javis_role in role_now)
HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
FOLD = None     # FIX 2 C11: imported in main(), never at module top - the fold imports fcntl (absent on Windows)
POSIX_NEEDS = ("O_NOFOLLOW", "O_DIRECTORY", "O_NONBLOCK")

BUDGET, BUDGET_HEAD = 2048, 4096
# FIX 2 C2: ONE deadline for the whole injector (from its start), and byte caps; what was not read in time is named
T0 = time.monotonic()
DEADLINE_S = 2.5
CAP_BYTES = 16 * 1024 * 1024
NOT_READ = []
RX_DAY = re.compile(r"^(\d{4}-\d{2}-\d{2})\.json$")
RX_PERIOD = re.compile(r"^(\d{4}-W\d{2}|\d{4}-\d{2}|\d{4}-Q\d)\.md$")


class Refused(Exception):
    """A store path that is a link (or not a folder) at some component: nothing below it is read (FIX 2 C1)."""


def open_dir(parent, name, where):
    """A folder under the HELD parent folder, opened without following a link (FIX 2 C1: the handle of the folder before
    carries the path, so no component of a store path can be a link to another lane's store). None when it is absent."""
    try:
        return os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent)
    except FileNotFoundError:
        return None
    except OSError as e:
        if e.errno in (errno.ELOOP, errno.ENOTDIR, errno.EMLINK):
            raise Refused("%s is a link or not a folder" % where)
        raise


class Store(object):
    """The lane's own store, reached from the pack root one folder at a time: round -> CONTEXT -> ... (FIX 2 C1)."""

    def __init__(self, pack):
        self.fds = []
        self.pack = os.open(pack, os.O_RDONLY | os.O_DIRECTORY)
        self.fds.append(self.pack)
        rnd = self.dir(self.pack, "round", "round")
        self.root = self.dir(rnd, "CONTEXT", "round/CONTEXT") if rnd is not None else None

    def dir(self, parent, name, where):
        fd = open_dir(parent, name, where) if parent is not None else None
        if fd is not None:
            self.fds.append(fd)
        return fd

    def sub(self, *names):
        """The held folder round/CONTEXT/<names...>, or None when a part of it is absent."""
        fd, where = self.root, "round/CONTEXT"
        for n in names:
            where += "/" + n
            fd = self.dir(fd, n, where)
            if fd is None:
                return None
        return fd

    def close(self):
        for fd in self.fds:
            os.close(fd)


def deadline_s():
    try:
        return max(0.0, float(os.environ.get("CYS_CONTEXT_DEADLINE_S", DEADLINE_S)))
    except ValueError:
        return DEADLINE_S


def time_left():
    return deadline_s() - (time.monotonic() - T0)


def note(where, why):
    if (where, why) not in NOT_READ:
        NOT_READ.append((where, why))


def read_text(dfd, name, where=None, cap=CAP_BYTES):
    """A REGULAR file under a held folder (FIX 2 C2): opened non-blocking without following a link, its type checked on
    the open handle, at most `cap` bytes, read only while the injector's deadline lasts. None (and a note of what was not
    read and why) otherwise; None without a note when the file is absent."""
    where = where or name
    if dfd is None:
        return None
    if time_left() <= 0:
        note(where, "the injector's deadline passed")
        return None
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=dfd)
    except FileNotFoundError:
        return None
    except OSError as e:
        note(where, "a link" if e.errno in (errno.ELOOP, errno.EMLINK) else (e.strerror or "unreadable"))
        return None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            note(where, "not a regular file")
            return None
        if st.st_size > cap:
            note(where, "over %d bytes" % cap)
            return None
        chunks, n = [], 0
        while True:
            if time_left() <= 0:
                note(where, "the injector's deadline passed")
                return None
            b = os.read(fd, 1 << 20)
            if not b:
                break
            n += len(b)
            if n > cap:
                note(where, "over %d bytes" % cap)
                return None
            chunks.append(b)
        return b"".join(chunks).decode("utf-8", "replace")
    except OSError as e:
        note(where, e.strerror or "unreadable")
        return None
    finally:
        os.close(fd)


def read_json(dfd, name, where=None):
    try:
        t = read_text(dfd, name, where)
        return json.loads(t) if t is not None else None
    except ValueError:
        return None


def listdir(dfd, where="a folder of the store"):
    if dfd is None:
        return []
    if time_left() <= 0:
        note(where, "the injector's deadline passed")
        return []
    try:
        return sorted(os.listdir(dfd))
    except OSError:
        return []


def not_read_line():
    return ("not read (this block holds what was read in time): " +
            "; ".join("%s - %s" % w for w in NOT_READ[:6])) if NOT_READ else None


def role_now(given):
    if given:
        return given
    try:
        import javis_role
        role, src = javis_role.resolve_role_detail()
    except Exception:
        return None
    return role if role and javis_role.is_authoritative(src) else None


def _ints(d, keys):
    """The whole numbers d holds under keys, or None when d is not an object or one of them is not a whole number."""
    if not isinstance(d, dict):
        return None
    v = [d.get(k) for k in keys]
    return v if all(isinstance(x, int) and not isinstance(x, bool) for x in v) else None


def _objs(x, need, where, what):
    """The items of the list x that are objects holding a string under every key of need; the others are counted as
    unreadable in a note (FIX 2 C4: a corrupt item is skipped and said, never turned into a value)."""
    items = x if isinstance(x, list) else []
    ok = [d for d in items if isinstance(d, dict) and all(isinstance(d.get(k), str) for k in need)]
    if len(ok) != len(items) or (x is not None and not isinstance(x, list)):
        note(where, "%s: %d of %d items unreadable" % (what, len(items) - len(ok) if isinstance(x, list) else 1, len(items) if isinstance(x, list) else 1))
    return ok


def health_marks(st):
    """{pointer path: newest mark} from _health.jsonl (append-only; the newest line per path wins). A line that is not
    an object with a path is counted as unreadable (FIX 2 C4), never a reason to lose the block."""
    out, bad = {}, 0
    for ln in (read_text(st.root, "_health.jsonl", "round/CONTEXT/_health.jsonl") or "").split("\n"):
        if not ln.strip():
            continue
        try:
            d = json.loads(ln)
        except ValueError:
            d = None
        if isinstance(d, dict) and isinstance(d.get("path"), str):
            out[d["path"]] = d
        else:
            bad += 1
    if bad:
        note("round/CONTEXT/_health.jsonl", "%d lines unreadable" % bad)
    return out


def block(pack, role, budget):
    """The block for the seat, read from the lane's OWN store only (FIX 2 C1): a link at any folder of a store path
    gives one line that says what was not read, never a block from the folder the link points to. A failure while the
    block is put together gives one line too (FIX 2 C4) - never a vanished block."""
    try:
        st = Store(pack)
    except Refused as e:
        return "WORK MAP: not read - %s of this pack (%s); a store reached through a link is never read as this seat's.\n" % (e, pack)
    try:
        return _block(st, pack, role, budget)
    except Refused as e:
        return "WORK MAP: not read - %s of this pack (%s); a store reached through a link is never read as this seat's.\n" % (e, pack)
    except Exception as e:                  # noqa: BLE001 - the last net: say it, and where the entry is
        return "WORK MAP: not read - the store files of %s could not be put together (%s); look in round/CONTEXT/%s/%s/ of %s.\n" % (
            role, type(e).__name__, FOLD.SEAT_DIR, role, pack)
    finally:
        st.close()


def _block(st, pack, role, budget):
    store = os.path.join(pack, "round", "CONTEXT")
    rel = lambda p: p[len(pack) + 1:] if p.startswith(pack + "/") else p   # noqa: E731
    sd = os.path.join(store, FOLD.SEAT_DIR, role)
    sfd = st.sub(FOLD.SEAT_DIR, role) if st.root is not None else None
    days = [m.group(1) for m in (RX_DAY.match(n) for n in listdir(sfd, rel(sd))) if m]
    if not days and NOT_READ:               # the seat's folder itself was not read in time: say so, claim nothing
        return "WORK MAP: %s\n" % not_read_line()
    if not days:
        began, cur = None, "round/CONTEXT/_intake/_cursor.jsonl"
        t = read_text(st.sub("_intake") if st.root is not None else None, "_cursor.jsonl", cur)
        if t is not None:
            try:
                d = json.loads(t.split("\n")[0])
            except ValueError:
                d = None
            if isinstance(d, dict) and isinstance(d.get("store_began"), (int, float)) and not isinstance(d.get("store_began"), bool):
                began = d["store_began"]
            else:
                note(cur, "its first line is unreadable")
        tail = (" (%s)" % not_read_line()) if NOT_READ else ""
        if began:
            return ("WORK MAP: no entries yet for %s - the store began %s; the first entry appears after the first night it closes%s.\n" %
                    (role, time.strftime("%Y-%m-%d %H:%M", time.localtime(began)), tail))
        return "WORK MAP: no entries yet - the store starts when its gate first runs; the first entry appears after the first night%s.\n" % tail
    day = days[-1]
    md = os.path.join(sd, day + ".md")
    sj = rel(os.path.join(sd, day + ".json"))
    raw = read_text(sfd, day + ".json", sj)
    side = None
    if raw is not None:
        try:
            side = json.loads(raw)
        except ValueError:
            note(sj, "not JSON")
        if side is not None and not isinstance(side, dict):
            note(sj, "not a JSON object")
            side = None
    try:
        folded = time.strftime("%Y-%m-%d %H:%M", time.localtime(os.stat(day + ".md", dir_fd=sfd, follow_symlinks=False).st_mtime))
    except OSError:
        folded = "time not shown"
    periods = []
    for n in listdir(sfd):
        m = RX_PERIOD.match(n)
        if m:
            periods.append(m.group(1))
    per = {}
    for p in periods:                       # the newest file of each kind
        k = "week" if "-W" in p else "quarter" if "-Q" in p else "month"
        per[k] = p
    L = ["WORK MAP - what WAS, not what is now (the restore card says what is now). Map of %s, folded %s; newer records may exist." % (day, folded),
         "own entry: %s | department day index: %s%s" % (
             rel(md), rel(os.path.join(store, "dept", day + ".md")),
             (" | periods: " + ", ".join(rel(os.path.join(sd, per[k] + ".md")) for k in ("week", "month", "quarter") if k in per)) if per else "")]
    head = list(L)
    if side is not None:
        cov = side.get("covered") if isinstance(side.get("covered"), str) else "?"
        c = _ints(side.get("counts"), ("sent", "sent_with_file", "sent_typed", "received"))
        if c is not None:
            unp = side["counts"].get("sent_path_unproven")   # U1: a line naming a path that could not be proven
            L.append("covered: %s | lines sent %d (with a file %d, typed %d%s), received %d" % (
                cov, c[0], c[1], c[2], (", naming a path that could not be proven %d" % unp)
                if isinstance(unp, int) and not isinstance(unp, bool) and unp > 0 else "", c[3]))
        else:
            note(sj, "its counts are not whole numbers")
            L.append("covered: %s | the line counts are not shown here (the sidecar's counts are unreadable) - open the entry" % cov)
        u = side.get("units") if isinstance(side.get("units"), dict) else {}
        own = [x["unit"] for x in _objs(u.get("own_act"), ("unit",), sj, "units with an act")]
        named = [x["unit"] for x in _objs(u.get("named_to_it"), ("unit",), sj, "units named to it")]
        L.append("units with an act of this seat that day (files it sent, evidence it named%s): %s" % (
            ", the head's cards" if role == "master" else "", ", ".join(own) if own else "0 linked - typed lines may hold work"))
        if named:
            L.append("units named to it, with no report file of the seat for them that day: %s" % ", ".join(named))
        for o in _objs(side.get("orders"), ("unit", "path", "named_in"), sj, "orders"):
            L.append("order of %s: %s%s (named in %s)" % (o["unit"], (o["order"] + " -> ") if isinstance(o.get("order"), str) else "",
                                                       o["path"], o["named_in"]))
        by_unit = {}
        for x in _objs(side.get("state"), ("unit", "kind", "path", "time"), sj, "state pointers"):
            if isinstance(x.get("gap_s"), int) and not isinstance(x.get("gap_s"), bool):
                by_unit.setdefault(x["unit"], []).append(x)
            else:
                note(sj, "a state pointer without its gap")
        for unit in own + named:
            ss = sorted(by_unit.get(unit, []), key=lambda x: x["gap_s"])    # the pointers nearest the end of the day first
            for x in ss[:2]:
                g = x["gap_s"]
                L.append("state of %s: %s %s at %s (gap %d h %02d min)" % (unit, x["kind"], x["path"], x["time"], g // 3600, (g % 3600) // 60))
        op = side.get("open")
        if op is not None:
            n = _ints(op, ("open",))
            if n is not None and isinstance(op.get("file"), str) and isinstance(op.get("commit"), str):
                add = op.get("open_added_that_day")
                L.append("open boxes at the end of that day: %d in %s (history commit %s; %d on lines added that day)" % (
                    n[0], op["file"], op["commit"], len(add) if isinstance(add, list) else 0))
            else:
                note(sj, "its open-boxes record is unreadable")
        marks = health_marks(st)
        hm_ = [(p["path"], marks[p["path"]]) for p in _objs(side.get("pointers"), ("path",), sj, "pointers") if p["path"] in marks]
        if hm_:
            L.append("HEALTH: %d pointers of this entry changed or gone since the fold: %s" % (
                len(hm_), "; ".join("%s %s %s" % (p, m.get("state"), m.get("since")) for p, m in hm_[:4])))
        if role == "master":
            dj = "round/CONTEXT/dept/%s.json" % day
            idx = read_json(st.sub("dept"), day + ".json", dj)
            for e in _objs(idx.get("entries") if isinstance(idx, dict) else None, (), dj, "department entries"):
                ua = [x for x in (e.get("units_own_act") or []) if isinstance(x, str)] if isinstance(e.get("units_own_act"), list) else []
                un = [x for x in (e.get("units_named_to_it") or []) if isinstance(x, str)] if isinstance(e.get("units_named_to_it"), list) else []
                L.append("dept %s: act %s | named %s | %s" % (e.get("role") if isinstance(e.get("role"), str) else "role not shown",
                                                             ", ".join(ua) or "0 linked", ", ".join(un) or "0 linked", e.get("entry")))
    elif raw is None and not any(w == sj for w, _ in NOT_READ):
        note(sj, "absent")
    if NOT_READ:                            # FIX 2 C2: what was not read in time is named, and kept with the head lines
        L.insert(len(head), not_read_line())
        head.append(L[len(head)])
    text = "\n".join(L) + "\n"
    while len(text.encode("utf-8")) > budget and len(L) > len(head):
        L.pop()
        text = "\n".join(L + ["(more in the entry: %s)" % rel(md)]) + "\n"
    if len(text.encode("utf-8")) > budget or FOLD.entry_violations(text):
        text = "\n".join(head) + "\n"
    return text


def missing_features():
    """The POSIX features the injector reads the store with (FIX 2 C11) that this platform lacks."""
    miss = [n for n in POSIX_NEEDS if not hasattr(os, n)]
    if os.open not in os.supports_dir_fd:
        miss.append("dir_fd for os.open")
    if os.stat not in os.supports_dir_fd:
        miss.append("dir_fd for os.stat")
    if os.listdir not in os.supports_fd:
        miss.append("a folder handle for os.listdir")
    return miss


def main():
    global FOLD
    ap = argparse.ArgumentParser()
    ap.add_argument("--pack", default=os.environ.get("CYS_PACK_DIR") or os.path.join(os.path.expanduser("~"), ".cys", "pack"))
    ap.add_argument("--role", default=None, help="for tests; a session start asks the daemon")
    ap.add_argument("--budget", type=int, default=None)
    a = ap.parse_args()
    role = role_now(a.role)
    if not role:
        return 0                            # role not shown: nothing is given (D3, priority 1 over 3)
    miss = missing_features()               # FIX 2 C11: a missing feature is one line, never an import crash
    if not miss:
        try:
            import javis_context_fold
            FOLD = javis_context_fold
        except ImportError as e:
            miss.append("the module %s" % (getattr(e, "name", None) or e))
    if miss:
        sys.stdout.write("WORK MAP: not available on this platform - %s is missing; the store is not read here.\n" % ", ".join(miss))
        return 0
    budget = a.budget or (BUDGET_HEAD if role == "master" else BUDGET)
    sys.stdout.write(block(os.path.realpath(a.pack), role, budget))
    return 0


if __name__ == "__main__":
    sys.exit(main())
