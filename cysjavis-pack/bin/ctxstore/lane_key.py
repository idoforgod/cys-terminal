"""lane_key - the lane key of the work-context store (unit 20; taken from the dept-5 copy CTXSTORE-COPY at eb951360).

UNIT 20 CHANGE: the BASE lane is a lane of its own. A base caller (pack ~/.cys/pack, socket ~/.local/state/cys/cys.sock,
ledger delivery-base.jsonl, epoch lane_class "base") is accepted; any mix of base and a department is refused by check 5.
The ledger name comes from the product's own rule (javis_lane.lane_key), not from a second copy of it.

Every entry point takes FOUR explicit arguments - --ledger, --pack, --socket, --out - with no default
and no environment fallback, and calls resolve() before it reads or writes anything. resolve() returns
a LaneKey or raises LaneRefused; the entry point then exits REFUSED_RC and has written nothing.
ONE exception, the daemon's schedule row (item 20 wiring): javis_context_fold.py --lane-auto takes the four values from
lane_args_from_env() below and then calls the same resolve() - the derivation proves nothing, checks 1-8 do.

What is checked, in this order (cheap, local checks first; the one network call - a status query to
the lane's own daemon - is made only after every name agrees and the caller is proven to be that lane):
  1. pack   realpath == ~/.cys/pack-dept-<lane>, or ~/.cys/pack (lane "base")
  2. socket realpath == ~/.local/state/cys-dept-<lane>/cys.sock, or ~/.local/state/cys/cys.sock (base); a socket
  3. ledger realpath == ~/.cys/state/delivery-<javis_lane.lane_key(socket)>.jsonl (the daemon's own naming rule:
            delivery-base.jsonl for the base socket)
  4. epoch  <ledger stem>.epoch.json exists, lane_class == "dept:<lane>" or "base", socket == the socket
            FIX 1 M2: the ledger, its rotated part <ledger>.1 (when present) and the epoch file are each opened
            no-follow and must be a regular file with exactly one name; the lane key keeps those handles and the
            epoch it read, and the fold reads THEM (bound_ledgers) - a name swapped after the check is refused
  5. the lane named by 1, 2, 3 and 4 is the same lane
  6. out    the output root (C3): under the lane's pack, or under ~/.cys/state with a path component
            equal to <lane> or ending in "-<lane>"; never under ~/Desktop, ~/Documents or an iCloud root.
            FIX 1: judged on the filesystem's own spelling of the place (a held handle, confined.Root), with
            lane names compared case-blind; every later write goes through that handle (confined.py)
  7. caller the nearest cysd process among the caller's ancestors is the daemon named in the epoch
            file (pid) - a run started from another lane's seat is refused (a socket is an address,
            not an identity: the caller is proven by process ancestry, not by an environment variable)
  8. daemon `cys --socket <socket> status --json` answers with daemon.started_at == epoch daemon_epoch
            (the daemon behind that address is the one that writes that ledger)
"""
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import time
import types

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)
import confined  # noqa: E402  (FIX 1 M1: the store root as one held handle)
_BIN = os.path.dirname(_HERE)
if _BIN not in sys.path:
    sys.path.append(_BIN)
import javis_lane  # noqa: E402  (unit 20: the product's single owner of the ledger naming rule)

REFUSED_RC = 9
BASE = "base"
LANE_RE = re.compile(r"^dept-\d+$")
# FIX 1 M1: case-blind - this volume is case-insensitive, so DEPT-12 names the folder dept-12 (another lane)
OTHER_LANE_COMPONENT_RE = re.compile(r"(?:^|-)(dept-\d+)$", re.I)


class LaneRefused(Exception):
    def __init__(self, check, reason):
        super().__init__("%s: %s" % (check, reason))
        self.check = check
        self.reason = reason


class LaneKey(object):
    def __init__(self, **kw):
        self.__dict__.update(kw)

    def as_dict(self):
        return {k: v for k, v in self.__dict__.items() if k not in ("epoch", "root", "ledger_fds", "state")}


def add_lane_args(ap):
    """The four lane arguments. required=True and no default: a missing one is an argparse error
    (exit 2) before anything is read or written."""
    ap.add_argument("--ledger", required=True, help="the lane's delivery ledger (.jsonl; .jsonl.1 is read beside it)")
    ap.add_argument("--pack", required=True, help="the lane's pack directory (~/.cys/pack-dept-<lane>)")
    ap.add_argument("--socket", required=True, help="the lane's daemon socket (~/.local/state/cys-dept-<lane>/cys.sock)")
    ap.add_argument("--out", required=True, help="the store root (live: <pack>/round/CONTEXT)")


def lane_args_from_env(environ=None):
    """--lane-auto (TICKET-S1-WIRING-CONTEXT): the four lane values from the environment the lane's daemon gives a command
    job (schedule.rs fire_command runs `sh -c` without clearing the env). MEASURED 2026-11-26 on the live daemons: a
    department daemon carries CYS_SOCKET and CYS_PACK_DIR; the base daemon carries neither and listens on the base socket.
      socket = CYS_SOCKET, or the base socket of check 2 when unset or empty (javis_lane: CYS_SOCKET '' = base)
      pack   = CYS_PACK_DIR, or ~/.cys/pack when unset or empty (the default every builtin row's command uses)
      ledger = the one name check 3 accepts for that socket;  out = <pack>/round/CONTEXT
    Nothing here is trusted: resolve() checks the four unchanged - a missing or half-set environment names two lanes
    (agree) or a lane whose daemon is not the caller's (caller). Returns (namespace, one line saying where each came from)."""
    env = os.environ if environ is None else environ
    home = _home()
    sock_env, pack_env = env.get("CYS_SOCKET") or "", env.get("CYS_PACK_DIR") or ""
    sock = sock_env or os.path.join(home, ".local", "state", "cys", "cys.sock")
    pack = pack_env or os.path.join(home, ".cys", "pack")
    ledger = os.path.join(home, ".cys", "state", "delivery-%s.jsonl" % socket_key(sock))
    out = os.path.join(pack, "round", "CONTEXT")
    note = "lane-auto: %s, %s -> --socket %s --pack %s --ledger %s --out %s" % (
        "CYS_SOCKET=" + sock_env if sock_env else "CYS_SOCKET unset (the base socket)",
        "CYS_PACK_DIR=" + pack_env if pack_env else "CYS_PACK_DIR unset (the base pack)", sock, pack, ledger, out)
    return types.SimpleNamespace(ledger=ledger, pack=pack, socket=sock, out=out), note


def _home():
    return os.path.realpath(os.path.expanduser("~"))


def _under(path, root):
    return path == root or path.startswith(root.rstrip(os.sep) + os.sep)


def socket_key(socket_path):
    """The key cysd names a lane's ledger after: 'base' for the base socket, else the sanitized socket path.
    Unit 20: delegated to javis_lane.lane_key (the product's one owner of this rule - a copy drifts silently)."""
    return javis_lane.lane_key(socket_path)


def lane_of_pack(pack):
    home = _home()
    if pack == os.path.join(home, ".cys", "pack"):
        if not os.path.isdir(pack):
            raise LaneRefused("pack", "%s: no base pack there" % pack)
        return BASE
    parent, name = os.path.dirname(pack), os.path.basename(pack)
    if parent != os.path.join(home, ".cys") or not name.startswith("pack-dept-"):
        raise LaneRefused("pack", "%s is not ~/.cys/pack-dept-<lane>" % pack)
    lane = name[len("pack-dept-"):]
    if not LANE_RE.match(lane) or not os.path.isdir(pack):
        raise LaneRefused("pack", "%s: no department lane pack there" % pack)
    return lane


def lane_of_socket(sock):
    home = _home()
    parent = os.path.dirname(sock)
    if os.path.basename(sock) != "cys.sock" or os.path.dirname(parent) != os.path.join(home, ".local", "state"):
        raise LaneRefused("socket", "%s is not ~/.local/state/cys-dept-<lane>/cys.sock or ~/.local/state/cys/cys.sock" % sock)
    d = os.path.basename(parent)
    if d != "cys" and (not d.startswith("cys-dept-") or not LANE_RE.match(d[len("cys-dept-"):])):
        raise LaneRefused("socket", "%s is not a base or department daemon socket" % sock)
    try:
        if not stat.S_ISSOCK(os.stat(sock).st_mode):
            raise LaneRefused("socket", "%s exists but is not a socket" % sock)
    except OSError as e:
        raise LaneRefused("socket", "%s: %s" % (sock, e))
    return BASE if d == "cys" else d[len("cys-dept-"):]


def lane_of_ledger(ledger, sock_given):
    home = _home()
    if os.path.dirname(ledger) != os.path.join(home, ".cys", "state"):
        raise LaneRefused("ledger", "%s is not in ~/.cys/state" % ledger)
    name = os.path.basename(ledger)
    want = "delivery-%s.jsonl" % socket_key(sock_given)     # a base ledger with a department socket fails here (MAJ-4)
    if name != want:
        raise LaneRefused("ledger", "%s does not belong to socket %s (expected %s)" % (name, sock_given, want))
    # FIX 2 / M12 (codex ledger-parent-change): the ledger's folder is opened ONCE and the ledger, its epoch and later
    # its rotated part are opened through that handle; the ledger handle checked here is the handle resolve keeps.
    try:
        pfd = os.open(os.path.dirname(ledger), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | getattr(os, "O_CLOEXEC", 0))
    except OSError as e:
        raise LaneRefused("ledger", "%s: its folder is a link or cannot be opened (%s)" % (ledger, e.strerror))
    lfd = None
    try:
        lfd = _bind(confined.At(pfd, name, ledger), "ledger", True)     # FIX 1 M2: exists, no link, one name
        epoch_path = ledger[:-len(".jsonl")] + ".epoch.json"
        fd = _bind(confined.At(pfd, os.path.basename(epoch_path), epoch_path), "epoch", True)   # checked = used
        try:
            with os.fdopen(fd, encoding="utf-8") as f:
                epoch = json.load(f)
        except Exception as e:
            raise LaneRefused("epoch", "%s unreadable: %r" % (epoch_path, e))
        lc = str(epoch.get("lane_class") or "")
        if lc != BASE and (not lc.startswith("dept:") or not LANE_RE.match(lc[len("dept:"):])):
            raise LaneRefused("epoch", "%s lane_class=%r is not the base lane or a department lane" % (epoch_path, lc))
        if os.path.realpath(str(epoch.get("socket") or "")) != os.path.realpath(sock_given):
            raise LaneRefused("epoch", "%s names socket %r, not %s" % (epoch_path, epoch.get("socket"), sock_given))
        return (BASE if lc == BASE else lc[len("dept:"):]), epoch_path, epoch, pfd, lfd
    except BaseException:
        if lfd is not None:
            os.close(lfd)
        os.close(pfd)
        raise


def _bind(path, check, required):
    """FIX 1 M2: open a source no-follow; it must be a regular file with exactly one name (a link, or a second name
    of another lane's file, is refused). Returns the open fd, or None when absent and not required.
    FIX 2 / M12: a confined.At path is opened through its held folder handle (openat), never by the folder's path."""
    try:
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | getattr(os, "O_CLOEXEC", 0)
        if isinstance(path, confined.At):
            fd = os.open(path.name, flags, dir_fd=path.dfd)
        else:
            fd = os.open(path, flags)
    except FileNotFoundError:
        if required:
            raise LaneRefused(check, "%s does not exist" % path)
        return None
    except OSError as e:
        raise LaneRefused(check, "%s is a link or cannot be opened (%s)" % (path, e.strerror))
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode) or st.st_nlink != 1:
        os.close(fd)
        raise LaneRefused(check, "%s is not a plain file with one name (type %o, names %d)"
                          % (path, stat.S_IFMT(st.st_mode), st.st_nlink))
    return fd


def bound_ledgers(key):
    """FIX 1 M2: [(path, fd or None)] - the ledger handles the lane key validated. Before they are read, each name
    must still lead to its handle (and an absent rotated part must still be absent); otherwise LaneRefused."""
    for path, fd in key.ledger_fds:
        try:
            st = os.stat(path, follow_symlinks=False)
        except FileNotFoundError:
            st = None
        if fd is None:
            if st is not None:
                raise LaneRefused("ledger", "%s appeared after the lane check (a rotation mid-run?) - not read" % path)
            continue
        f = os.fstat(fd)
        if st is None or (st.st_dev, st.st_ino) != (f.st_dev, f.st_ino):
            raise LaneRefused("ledger", "%s no longer names the file the lane check validated - not read" % path)
    return list(key.ledger_fds)


def check_out(out, lane, pack):
    """C3 + the out half of C2. Returns None or raises. FIX 1 M1: out, pack and home are compared in the
    filesystem's own spelling (confined.canonical), and lane names case-blind."""
    try:
        out, pack, home = confined.canonical(out), confined.canonical(pack), confined.canonical(_home())
    except confined.Refused as e:
        raise LaneRefused("out", str(e))
    for deny in ("Desktop", "Documents", os.path.join("Library", "Mobile Documents"),
                 os.path.join("Library", "CloudStorage")):
        if _under(out, os.path.join(home, deny)):
            raise LaneRefused("out", "%s is under ~/%s (iCloud-managed or the shared derived path) - refused" % (out, deny))
    if _under(out, pack):
        if out == pack:
            raise LaneRefused("out", "the store root may not be the pack root itself")
        return
    state = os.path.join(home, ".cys", "state")
    if _under(out, state) and out != state:
        comps = [c.lower() for c in os.path.relpath(out, state).split(os.sep)]
        others = [m.group(1) for m in (OTHER_LANE_COMPONENT_RE.search(c) for c in comps) if m and m.group(1) != lane]
        if others:
            raise LaneRefused("out", "%s names another lane (%s)" % (out, ", ".join(others)))
        if any(c == lane or c.endswith("-" + lane) for c in comps):
            return
        raise LaneRefused("out", "%s is under ~/.cys/state but no path component names lane %s" % (out, lane))
    raise LaneRefused("out", "%s is neither under the lane pack %s nor under ~/.cys/state" % (out, pack))


def ancestor_cysd(pid=None):
    """Nearest ancestor whose executable name is cysd -> its pid, or None. Uses /bin/ps (kernel parent links)."""
    pid = os.getpid() if pid is None else pid
    for _ in range(64):
        try:                                  # UNIT 20 FIX 2 C10: a ps that does not answer gives no daemon (refused)
            r = subprocess.run(["/bin/ps", "-o", "ppid=,comm=", "-p", str(pid)], capture_output=True, text=True, timeout=10)
        except subprocess.TimeoutExpired:
            return None
        if r.returncode != 0 or not r.stdout.strip():
            return None
        ppid, comm = r.stdout.strip().split(None, 1)
        if os.path.basename(comm.strip()) == "cysd" and pid != os.getpid():
            return pid
        pid = int(ppid)
        if pid <= 1:
            return None
    return None


def daemon_started_at(sock):
    cys = shutil.which("cys") or "/usr/local/bin/cys"
    if not os.path.exists(cys):
        raise LaneRefused("daemon", "cys CLI not found - cannot prove the daemon behind %s" % sock)
    r = subprocess.run([cys, "--socket", sock, "status", "--json"], capture_output=True, text=True, timeout=30)
    if r.returncode != 0:
        raise LaneRefused("daemon", "status query to %s failed rc=%d" % (sock, r.returncode))
    d = json.loads(r.stdout)
    return d, (d.get("daemon") or {}).get("started_at")


def resolve(a, caller_pid=None):
    """a: argparse namespace with ledger, pack, socket, out. Returns LaneKey or raises LaneRefused."""
    if os.name != "posix":
        raise LaneRefused("platform", "lane proof needs a POSIX socket path and /bin/ps - not available here")
    pack = os.path.realpath(a.pack)
    sock = os.path.realpath(a.socket)
    ledger = os.path.realpath(a.ledger)
    out = os.path.realpath(a.out)
    lane_p = lane_of_pack(pack)
    lane_s = lane_of_socket(sock)
    # FIX 2 / S4: the folder of the socket just checked is opened ONCE here; every role source in it is read through
    # this handle (a folder a daemon restart puts under the same name later is not where the roles come from).
    try:
        state = confined.Root.held(os.open(os.path.dirname(sock), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
                                           | getattr(os, "O_CLOEXEC", 0)))
    except OSError as e:
        raise LaneRefused("socket", "%s: its folder is a link or cannot be opened (%s)" % (sock, e.strerror))
    try:
        lane_l, epoch_path, epoch, pfd, lfd = lane_of_ledger(ledger, sock)
    except BaseException:
        state.close()
        raise
    try:
        return _resolve_rest(a, caller_pid, pack, sock, ledger, out, lane_p, lane_s, lane_l, epoch_path, epoch, pfd, lfd,
                             state)
    except BaseException:
        os.close(lfd)
        state.close()
        raise
    finally:
        os.close(pfd)


def _resolve_rest(a, caller_pid, pack, sock, ledger, out, lane_p, lane_s, lane_l, epoch_path, epoch, pfd, lfd, state):
    lanes = {"pack": lane_p, "socket": lane_s, "ledger+epoch": lane_l}
    if len(set(lanes.values())) != 1:
        raise LaneRefused("agree", "the arguments name different lanes: %s" % lanes)
    lane = lane_p
    try:
        root = confined.Root(out)                   # FIX 1 M1: hold the place, then judge where it really is
    except confined.Refused as e:
        raise LaneRefused("out", str(e))
    try:
        check_out(root.path, lane, pack)
    except LaneRefused:
        root.close()
        raise
    anc = ancestor_cysd(caller_pid)
    if anc is None:
        raise LaneRefused("caller", "no cysd among the caller's ancestors - the calling lane cannot be proven")
    if epoch.get("pid") != anc:
        raise LaneRefused("caller", "caller runs under cysd pid %s, but %s's daemon is pid %s (another lane)"
                          % (anc, lane, epoch.get("pid")))
    status, started = daemon_started_at(sock)
    status_at = time.time()                       # FIX 2 / M13 (S12): the roster's own read time
    if started is None or abs(float(started) - float(epoch.get("daemon_epoch") or -1)) > 1e-3:
        raise LaneRefused("daemon", "daemon at %s started_at=%r != ledger epoch daemon_epoch=%r"
                          % (sock, started, epoch.get("daemon_epoch")))
    # FIX 2 / M12: the handle lane_of_ledger checked is kept (no second open by path); the rotated part is opened
    # through the same held folder handle.
    fds = [(ledger, lfd), (ledger + ".1", _bind(confined.At(pfd, os.path.basename(ledger) + ".1", ledger + ".1"),
                                                "ledger", False))]
    return LaneKey(lane=lane, pack=pack, socket=sock, ledger=ledger, ledgers=[ledger, ledger + ".1"], ledger_fds=fds,
                   epoch_path=epoch_path, epoch=epoch, state_dir=os.path.dirname(sock), state=state, out=out,
                   out_fs=root.path, root=root, caller_cysd=anc, status=status, status_at=status_at)


def resolve_or_exit(a, stderr):
    """Entry-point helper: LaneKey, or print one REFUSED line and return None (caller exits REFUSED_RC)."""
    try:
        k = resolve(a)
        k.root.check()                              # FIX 1 M1: the root may not be swapped after the check
        return k
    except confined.Refused as e:
        refused(e, stderr, "out")
        return None
    except LaneRefused as e:
        stderr.write("LANE-REFUSED check=%s: %s (exit %d, nothing written)\n" % (e.check, e.reason, REFUSED_RC))
        return None


def refused(e, stderr, check="write"):
    """FIX 1 M1/M2: one line for a refusal met after the lane check (confinement or a source changed); the caller
    returns REFUSED_RC. Files written before it are inside the validated root only (writes go through confined.Root)."""
    if isinstance(e, LaneRefused):
        check, e = e.check, e.reason
    stderr.write("LANE-REFUSED check=%s: %s (exit %d; earlier writes of this run, if any, stayed inside the store root)\n"
                 % (check, e, REFUSED_RC))
    return REFUSED_RC

