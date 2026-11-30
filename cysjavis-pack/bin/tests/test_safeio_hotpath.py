#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_safeio_hotpath.py - integration-0.15.2 INTEG-SAFEIO-HOTPATH specimen (POSIX).

The 14 hot-path file sites of javis_cycle_autopilot.py / javis_cycle_verifier.py that the safe-io census (fix1 section 5)
found reached from the tick, the resident watcher, the completion-guard hook and every module import. Each cell plants a
FIFO, a symlink, a hard link or a linked folder at the file a site opens, then ONE child process imports the module and
calls the real function. Inside the child a 3 s SIGALRM watchdog is armed around the import and the call, so a blocking
open is cut and reported as HUNG instead of hanging the test.
A cell is GREEN when the call returned in under 2 s, the planted file outside the lane root (the victim) is
byte-identical, and the site gave its "missing" value (reads) or wrote a regular file at its real name (writes).
  reads        1/2 _resolve_project_root (both modules)  3 read_ledger  4 ctx_threshold  5/6 _knob_file (utf-8, utf-16)
               7 node_round_dir  8 load_state  13 _count_nonce
  temp writes  9 save_state  10 sweep_ledger  12 write_baseline - planted at the OLD fixed name <file>.tmp
  appends      11 _spawn_executor (exec_log) - planted at the log name; 14 _touch_heartbeat (verifier) - at the file
Controls (same value before AND after the fix - a site that refused everything would fail them): a valid file at each
read site gives the same value; a plain write lands with mode 0o666 minus the umask (077 here) as open("w") gave it; the
exec log still receives the executor's output; _count_nonce counts the same over CRLF and invalid UTF-8 bytes.
Reads accept a hard link by design (javis_safe_io.read_regular checks no link count): those cells are "equal" cells.
Windows (RULING-SAFEIO-S3 B): javis_safe_io._NT forced True - the reads still answer through the helper; every write
site keeps its accepted-tip method and the process prints the one "safe-io unsupported on this platform" line once.
Run: python3 -I -B tests/test_safeio_hotpath.py [-v]   |   --table : one JSON line per cell (report evidence)
"""
import concurrent.futures
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

BIN = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAST_S = 2.0      # the ticket's bound: a planted FIFO must return within 2 s
WATCHDOG_S = 3    # child SIGALRM: cuts a blocked open and reports HUNG
PARENT_S = 30     # backstop only

CHILD = r'''
import json, os, signal, sys, time
spec = json.loads(sys.argv[1])
sys.path.insert(0, spec["bin"])
class Hung(Exception):
    pass
def _alarm(_s, _f):
    raise Hung()
signal.signal(signal.SIGALRM, _alarm)
out = {"cell": spec["cell"]}
t0 = time.monotonic()
signal.alarm(%d)
try:
    if spec.get("nt"):
        import javis_safe_io
        javis_safe_io._NT = True
    mod = __import__(spec["mod"])
    call = spec["call"]
    if call == "project":
        v = mod.PROJECT
    elif call == "read_ledger":
        r, bad = mod.read_ledger()
        v = [len(r), bad]
    elif call == "ctx_threshold":
        v = mod.ctx_threshold("worker-2", packdir=spec["pack"])
    elif call == "mode":
        v = mod.mode()
    elif call == "node_round_dir":
        v = list(mod.node_round_dir("/nonexistent-hotpath", cys_root=spec["root"]))
    elif call == "load_state":
        v = mod.load_state()
    elif call == "save_state":
        mod.save_state({"hotpath": 1})
        v = "saved"
    elif call == "sweep_ledger":
        v = mod.sweep_ledger()
    elif call == "spawn":
        class FakeP(object):
            pid = 4242
        def fake_popen(argv, **kw):
            so = kw.get("stdout")
            if isinstance(so, int) and so >= 0:
                os.write(so, b"EXEC-OUT\n")
            elif hasattr(so, "write"):
                so.write(b"EXEC-OUT\n"); so.flush()
            out["stdout_kind"] = "devnull" if so == mod.subprocess.DEVNULL else type(so).__name__
            return FakeP()
        mod.subprocess.Popen = fake_popen
        v = mod._spawn_executor(5, "worker")
    elif call == "write_baseline":
        v = mod.write_baseline(9, "worker", "surface:1", [], 1.0)["path"]
    elif call == "count_nonce":
        v = mod._count_nonce(spec["session"], 3)
    elif call == "heartbeat":
        mod._touch_heartbeat()
        mod._touch_heartbeat()
        v = "touched"
    elif call == "writes":
        class FakeP(object):
            pid = 4242
        def fake_popen(argv, **kw):
            so = kw.get("stdout")
            if hasattr(so, "write"):
                so.write(b"EXEC-OUT\n"); so.flush()
            elif isinstance(so, int) and so >= 0:
                os.write(so, b"EXEC-OUT\n")
            return FakeP()
        mod.subprocess.Popen = fake_popen
        mod.save_state({"hotpath": 1})
        mod.sweep_ledger()
        mod.write_baseline(9, "worker", "surface:1", [], 1.0)
        v = mod._spawn_executor(5, "worker")
    elif call == "tick":
        # FIX1: a WHOLE tick (main(["tick"])), after codex-2's r1 fixture (hotpath-check-r1/probe_flows.py): no daemon,
        #   no executor, no feed - fetch_status / resolve_save_files / kill_switch / sweep / Popen are stubbed.
        import contextlib, io, pathlib
        P = pathlib.Path
        now = time.time()
        P(mod.STATE_DIR).mkdir(parents=True, exist_ok=True)
        P(mod.HEARTBEAT).write_text("fixture heartbeat\n")
        session = P(os.environ["HOME"]) / "session.jsonl"
        session.write_text("fixture\n")
        spawned = []
        def fake_popen(argv, **kw):
            spawned.append(argv)
            return type("FixtureProcess", (), {"pid": os.getpid()})()
        mod.subprocess.Popen = fake_popen
        mod.kill_switch = lambda: (False, "")
        mod.count_cycle_agent = lambda *a, **k: 0
        mod.sweep_ledger = lambda: {}
        row = {"role": "master", "surface_id": 901, "surface_ref": "surface:901", "idle_secs": 9999, "queue_depth": 0,
               "status": {"state": "idle"}, "ctx_guard": {"phase": "awaiting", "fire_id": "fixture-master-fire"},
               "usage": {"source": "statusline", "ctx_pct": 95, "ctx_tokens": 190000, "session_file": str(session),
                         "updated_at": now}}
        mod.fetch_status = lambda: {"surfaces": [row]}
        sfr = {"files": [str(session)], "cwd": mod.PROJECT, "cwd_source": "fixture",
               "round_dir": str(P(mod.PROJECT) / "_round"), "how": "fixture", "fallback": False}
        mod.resolve_save_files = lambda *a, **k: sfr
        case = spec["case"]
        lease = {"version": 1, "lease": {"cycle_id": 17, "role": "worker", "surface": "surface:902",
                                         "phase": "prenotified", "pid": os.getpid(), "started_at": now, "updated_at": now}}
        other = P(os.environ["HOME"]) / "old-state.json"
        if case in ("lease-link", "lease-clean"):
            if case == "lease-link":
                other.write_text(json.dumps(lease))
                P(mod.STATE_JSON).symlink_to(other)
            else:
                P(mod.STATE_JSON).write_text(json.dumps(lease))
            P(mod.CYCLE_LOG).write_text(json.dumps({"ts": now, "cycle_id": 17, "role": "worker", "phase": "armed"}) + "\n")
        elif case == "recheck-link":
            # the first read finds no state; before the locked recheck state.json becomes a link to a live lease
            other.write_text(json.dumps(lease))
            def rsf(*a, **k):
                if not os.path.lexists(mod.STATE_JSON):
                    P(mod.STATE_JSON).symlink_to(other)
                return sfr
            mod.resolve_save_files = rsf
        elif case == "ledger-fifo":
            os.mkfifo(mod.CYCLE_LOG)
        elif case == "exec-fifo":
            os.mkfifo(os.path.join(mod.STATE_DIR, "exec_log"))
        so, se = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(so), contextlib.redirect_stderr(se):
            v = mod.main(["tick"])
        out["tick_stdout"] = so.getvalue()
        out["tick_stderr_lines"] = len(se.getvalue().splitlines())
        out["tick_stderr"] = se.getvalue()[-400:]
        out["spawned"] = len(spawned)
        out["state_is_link"] = os.path.islink(mod.STATE_JSON)
        try:
            out["state_after"] = json.loads(P(mod.STATE_JSON).read_text())
        except Exception:
            out["state_after"] = None
        out["other_after"] = other.read_text() if other.exists() else None
        out["lease_json"] = json.dumps(lease)
        if case != "ledger-fifo":
            out["ledger"] = [json.loads(l) for l in P(mod.CYCLE_LOG).read_text().splitlines() if l.strip()]
    else:
        raise SystemExit("unknown call " + call)
    signal.alarm(0)
    out.update(status="returned", value=v)
except Hung:
    out.update(status="HUNG")
except BaseException as e:
    signal.alarm(0)
    out.update(status="raised", error="%%s: %%s" %% (type(e).__name__, e))
out["elapsed"] = round(time.monotonic() - t0, 3)
print("HOTPATH-RESULT " + json.dumps(out, sort_keys=True, default=str))
''' % WATCHDOG_S


def _w(path, data, mode="w"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, mode) as f:
        f.write(data)


class Rig(object):
    """A fresh tree: home (HOME), proj (CYS_PROJECT_ROOT, has _round), pack (CYS_PACK_DIR), cwd (no _round above it),
    outside (victims and attacker folders - never inside a lane root)."""

    def __init__(self):
        self.root = tempfile.mkdtemp(prefix="hotpath-")
        self.home = os.path.join(self.root, "home")
        self.proj = os.path.join(self.root, "proj")
        self.pack = os.path.join(self.root, "pack")
        self.cwd = os.path.join(self.root, "cwd")
        self.out = os.path.join(self.root, "outside")
        for d in (self.home, os.path.join(self.proj, "_round"), self.pack, self.cwd, self.out):
            os.makedirs(d)
        self.state = os.path.join(self.home, ".local", "state", "cys", "cycle_autopilot")
        self.victim = os.path.join(self.out, "victim.txt")
        _w(self.victim, "VICTIM-ORIGINAL\n")
        self.evil = os.path.join(self.out, "evilproj")
        os.makedirs(os.path.join(self.evil, "_round"))

    def victim_bytes(self):
        with open(self.victim, "rb") as f:
            return f.read()

    def env(self, project_root=True):
        e = {"PATH": "/usr/bin:/bin", "HOME": self.home, "CYS_PACK_DIR": self.pack, "LANG": "en_US.UTF-8",
             "TMPDIR": os.path.join(self.root, "tmp")}
        os.makedirs(e["TMPDIR"], exist_ok=True)
        if project_root:
            e["CYS_PROJECT_ROOT"] = self.proj
        return e

    def plant(self, path, kind, target=None):
        """kind: fifo | symlink (-> target) | hardlink (-> target) | file (content = target)."""
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if kind == "fifo":
            os.mkfifo(path)
        elif kind == "symlink":
            os.symlink(target, path)
        elif kind == "hardlink":
            os.link(target, path)
        elif kind == "file":
            _w(path, target, "wb" if isinstance(target, bytes) else "w")
        else:
            raise ValueError(kind)

    def link_folder(self, folder, content_files):
        """Replace <folder> by a link to a sibling folder outside the root holding content_files {name: text}."""
        side = os.path.join(self.out, "linked-" + os.path.basename(folder))
        os.makedirs(side, exist_ok=True)
        for n, t in content_files.items():
            _w(os.path.join(side, n), t, "wb" if isinstance(t, bytes) else "w")
        if os.path.isdir(folder) and not os.path.islink(folder):
            shutil.rmtree(folder)
        os.makedirs(os.path.dirname(folder), exist_ok=True)
        os.symlink(side, folder)
        return side


def run_child(rig, mod, call, cell, env=None, cwd=None, umask=None, **extra):
    spec = {"bin": BIN, "mod": mod, "call": call, "cell": cell}
    spec.update(extra)
    pre = None
    if umask is not None:
        def pre():
            os.umask(umask)
    p = subprocess.run([sys.executable, "-I", "-B", "-c", CHILD, json.dumps(spec)],
                       env=env or rig.env(), cwd=cwd or rig.cwd, stdin=subprocess.DEVNULL,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=PARENT_S, preexec_fn=pre)
    res = {"cell": cell, "status": "no-result", "rc": p.returncode}
    for line in p.stdout.decode("utf-8", "replace").splitlines():
        if line.startswith("HOTPATH-RESULT "):
            res = json.loads(line[len("HOTPATH-RESULT "):])
            res["rc"] = p.returncode
    err = p.stderr.decode("utf-8", "replace")
    res["safeio_lines"] = sum(1 for ln in err.splitlines() if "safe-io" in ln)
    res["unsupported_lines"] = sum(1 for ln in err.splitlines() if "safe-io unsupported on this platform" in ln)
    res["stderr_tail"] = err.strip().splitlines()[-1][:200] if err.strip() else ""
    return res


def mode_of(path):
    return oct(os.lstat(path).st_mode & 0o777)


def is_regular(path):
    import stat as _st
    try:
        return _st.S_ISREG(os.lstat(path).st_mode)
    except OSError:
        return False


def _read(path):
    with open(path, "rb") as f:
        return f.read()


# ── cells: each returns (result dict, verdict bool, why) ───────────────────────────────────────────────────────────

def _fast(res):
    return res.get("status") == "returned" and res.get("elapsed", 99) < FAST_S


def _read_cell(cell, mod, call, setup, missing, project_root=True, **extra):
    """A planted read: GREEN = returned fast with the site's missing value; the victim untouched."""
    rig = Rig()
    try:
        kw = setup(rig) or {}
        kw.update(extra)
        res = run_child(rig, mod, call, cell, env=rig.env(project_root), **kw)
        ok = _fast(res) and res.get("value") == missing(rig) and rig.victim_bytes() == b"VICTIM-ORIGINAL\n"
        return res, ok, "want %r" % (missing(rig),)
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


def _equal_cell(cell, mod, call, setup, expect, project_root=True, umask=None, **extra):
    """A control: the value a valid (or hard-linked) file gives - the same before and after the fix."""
    rig = Rig()
    try:
        kw = setup(rig) or {}
        kw.update(extra)
        res = run_child(rig, mod, call, cell, env=rig.env(project_root), umask=umask, **kw)
        want = expect(rig, res)
        ok = _fast(res) and want is True
        return res, ok, "equal-cell"
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


def _write_cell(cell, mod, call, planted_at, kind, check):
    """A planted write: GREEN = returned fast, victim byte-identical, the site's real file is a regular file (check)."""
    rig = Rig()
    try:
        p = planted_at(rig)
        if kind == "fifo":
            rig.plant(p, "fifo")
        else:
            rig.plant(p, kind, rig.victim)
        res = run_child(rig, mod, call, cell)
        ok = _fast(res) and rig.victim_bytes() == b"VICTIM-ORIGINAL\n" and check(rig, res)
        res["victim_changed"] = rig.victim_bytes() != b"VICTIM-ORIGINAL\n"
        return res, ok, "victim untouched + real file regular"
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


def _linked_root_cell(cell, mod, call, status):
    """STATE_DIR replaced by a link to a sibling folder: GREEN = the expected status (a refusal raised as "refused (link)",
    or returned), in under 2 s, and no file written through the link."""
    rig = Rig()
    try:
        side = rig.link_folder(rig.state, {})
        res = run_child(rig, mod, call, cell)
        files = [os.path.join(dp, f) for dp, _d, fs in os.walk(side) for f in fs]
        res["outside_files"] = len(files)
        ok = (res.get("status") == status and res.get("elapsed", 99) < FAST_S and not files
              and (status != "raised" or "refused (link)" in (res.get("error") or "")))
        return res, ok, "status %s, no file through the link" % status
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


AP, VF = "javis_cycle_autopilot", "javis_cycle_verifier"


def _ptr(rig):
    return rig.evil + "\n"


def cells_site_1_2(mod, site):
    ap = lambda r: os.path.join(r.home, "_round", "ACTIVE_PROJECT")  # noqa: E731
    home = lambda r: r.home  # noqa: E731
    out = []
    out.append(("S%d-fifo" % site, lambda: _read_cell("S%d-fifo" % site, mod, "project",
                                                     lambda r: r.plant(ap(r), "fifo"), home, project_root=False)))
    out.append(("S%d-symlink" % site, lambda: _read_cell(
        "S%d-symlink" % site, mod, "project",
        lambda r: (r.plant(os.path.join(r.out, "ptr"), "file", _ptr(r)),
                   r.plant(ap(r), "symlink", os.path.join(r.out, "ptr")))[-1], home, project_root=False)))
    out.append(("S%d-linked-folder" % site, lambda: _read_cell(
        "S%d-linked-folder" % site, mod, "project",
        lambda r: r.link_folder(os.path.join(r.home, "_round"), {"ACTIVE_PROJECT": _ptr(r)}) and None,
        home, project_root=False)))
    out.append(("S%d-hardlink-equal" % site, lambda: _equal_cell(
        "S%d-hardlink-equal" % site, mod, "project",
        lambda r: (r.plant(os.path.join(r.out, "ptr"), "file", _ptr(r)),
                   r.plant(ap(r), "hardlink", os.path.join(r.out, "ptr")))[-1],
        lambda r, res: res.get("value") == r.evil, project_root=False)))
    # the read bound: a pointer over POINTER_READ_CAP (64 KiB) reads as absent; the old readline() took its first line
    out.append(("S%d-over-cap" % site, lambda: _read_cell(
        "S%d-over-cap" % site, mod, "project",
        lambda r: r.plant(ap(r), "file", _ptr(r) + "x" * (70 * 1024)), home, project_root=False)))
    out.append(("S%d-valid-equal" % site, lambda: _equal_cell(
        "S%d-valid-equal" % site, mod, "project",
        lambda r: r.plant(ap(r), "file", _ptr(r)), lambda r, res: res.get("value") == r.evil, project_root=False)))
    return out


def _log(r):
    return os.path.join(r.proj, "_round", "cycle_autopilot_log.jsonl")


LOG1 = '{"ts": 1.0, "phase": "skip", "cycle_id": null}\n'


def cells_site_3():
    side_log = lambda r: (r.plant(os.path.join(r.out, "log"), "file", LOG1), os.path.join(r.out, "log"))[-1]  # noqa: E731
    return [
        ("S3-fifo", lambda: _read_cell("S3-fifo", AP, "read_ledger", lambda r: r.plant(_log(r), "fifo"),
                                       lambda r: [0, -1])),
        ("S3-symlink", lambda: _read_cell("S3-symlink", AP, "read_ledger",
                                          lambda r: r.plant(_log(r), "symlink", side_log(r)), lambda r: [0, -1])),
        ("S3-linked-folder", lambda: _read_cell(
            "S3-linked-folder", AP, "read_ledger",
            lambda r: r.link_folder(os.path.join(r.proj, "_round"), {"cycle_autopilot_log.jsonl": LOG1}) and None,
            lambda r: [0, -1])),
        ("S3-valid-equal", lambda: _equal_cell("S3-valid-equal", AP, "read_ledger",
                                               lambda r: r.plant(_log(r), "file", LOG1 + LOG1),
                                               lambda r, res: res.get("value") == [2, 0])),
    ]


OVR75 = '{"params": {"context_clear_pct": 75}}'


def cells_site_4():
    ov = lambda r: os.path.join(r.pack, "overrides", "worker.json")  # noqa: E731
    return [
        ("S4-fifo", lambda: _read_cell("S4-fifo", AP, "ctx_threshold", lambda r: (r.plant(ov(r), "fifo"),
                                                                                  {"pack": r.pack})[-1],
                                       lambda r: 60)),
        ("S4-symlink", lambda: _read_cell(
            "S4-symlink", AP, "ctx_threshold",
            lambda r: (r.plant(os.path.join(r.out, "o.json"), "file", OVR75),
                       r.plant(ov(r), "symlink", os.path.join(r.out, "o.json")), {"pack": r.pack})[-1],
            lambda r: 60)),
        ("S4-linked-folder", lambda: _read_cell(
            "S4-linked-folder", AP, "ctx_threshold",
            lambda r: (r.link_folder(os.path.join(r.pack, "overrides"), {"worker.json": OVR75}), {"pack": r.pack})[-1],
            lambda r: 60)),
        ("S4-valid-equal", lambda: _equal_cell("S4-valid-equal", AP, "ctx_threshold",
                                               lambda r: (r.plant(ov(r), "file", OVR75), {"pack": r.pack})[-1],
                                               lambda r, res: res.get("value") == 75)),
    ]


def cells_site_5_6():
    km = lambda r: os.path.join(r.state, "mode")  # noqa: E731
    u16 = "live\n".encode("utf-16")
    return [
        ("S5-fifo", lambda: _read_cell("S5-fifo", AP, "mode", lambda r: r.plant(km(r), "fifo"), lambda r: "shadow")),
        ("S5-symlink", lambda: _read_cell(
            "S5-symlink", AP, "mode",
            lambda r: (r.plant(os.path.join(r.out, "m"), "file", "live\n"),
                       r.plant(km(r), "symlink", os.path.join(r.out, "m")))[-1], lambda r: "shadow")),
        ("S5-valid-equal", lambda: _equal_cell("S5-valid-equal", AP, "mode", lambda r: r.plant(km(r), "file", "live\n"),
                                               lambda r, res: res.get("value") == "live")),
        # site 6 = the utf-16 retry open: reached only when the utf-8-sig decode fails, so the plant is a link to UTF-16
        ("S6-symlink-utf16", lambda: _read_cell(
            "S6-symlink-utf16", AP, "mode",
            lambda r: (r.plant(os.path.join(r.out, "m16"), "file", u16),
                       r.plant(km(r), "symlink", os.path.join(r.out, "m16")))[-1], lambda r: "shadow")),
        ("S6-valid-utf16-equal", lambda: _equal_cell("S6-valid-utf16-equal", AP, "mode",
                                                     lambda r: r.plant(km(r), "file", u16),
                                                     lambda r, res: res.get("value") == "live")),
    ]


def cells_site_7():
    ap = lambda r: os.path.join(r.out, "croot", "_round", "ACTIVE_PROJECT")  # noqa: E731
    croot = lambda r: os.path.join(r.out, "croot")  # noqa: E731
    # the CYS_ROOT here is the rig's own 'croot' (a lane root); its victims live beside it in 'outside'
    none = lambda r: [None, "none"]  # noqa: E731
    return [
        ("S7-fifo", lambda: _read_cell("S7-fifo", AP, "node_round_dir",
                                       lambda r: (r.plant(ap(r), "fifo"), {"root": croot(r)})[-1], none)),
        ("S7-symlink", lambda: _read_cell(
            "S7-symlink", AP, "node_round_dir",
            lambda r: (r.plant(os.path.join(r.out, "ptr"), "file", _ptr(r)),
                       r.plant(ap(r), "symlink", os.path.join(r.out, "ptr")), {"root": croot(r)})[-1], none)),
        ("S7-linked-folder", lambda: _read_cell(
            "S7-linked-folder", AP, "node_round_dir",
            lambda r: (os.makedirs(croot(r)), r.link_folder(os.path.join(croot(r), "_round"), {"ACTIVE_PROJECT": _ptr(r)}),
                       {"root": croot(r)})[-1], none)),
        ("S7-valid-equal", lambda: _equal_cell(
            "S7-valid-equal", AP, "node_round_dir",
            lambda r: (r.plant(ap(r), "file", _ptr(r)), {"root": croot(r)})[-1],
            lambda r, res: res.get("value") == [os.path.join(r.evil, "_round"), "active-project"])),
    ]


ST7 = '{"lease": {"cycle_id": 7}}'


def _unreadable_cell(cell, setup):
    """FIX1 M1: a refused state.json is NOT absence - load_state raises StateUnreadable, fast, the victim untouched."""
    rig = Rig()
    try:
        setup(rig)
        res = run_child(rig, AP, "load_state", cell)
        ok = (res.get("status") == "raised" and "StateUnreadable" in (res.get("error") or "")
              and res.get("elapsed", 99) < FAST_S and rig.victim_bytes() == b"VICTIM-ORIGINAL\n")
        return res, ok, "StateUnreadable, not {'version': 1}"
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


def cells_site_8():
    sj = lambda r: os.path.join(r.state, "state.json")  # noqa: E731
    return [
        ("S8-fifo", lambda: _unreadable_cell("S8-fifo", lambda r: r.plant(sj(r), "fifo"))),
        ("S8-symlink", lambda: _unreadable_cell(
            "S8-symlink", lambda r: (r.plant(os.path.join(r.out, "s.json"), "file", ST7),
                                     r.plant(sj(r), "symlink", os.path.join(r.out, "s.json"))))),
        ("S8-missing-equal", lambda: _equal_cell("S8-missing-equal", AP, "load_state", lambda r: None,
                                                 lambda r, res: res.get("value") == {"version": 1})),
        ("S8-valid-equal", lambda: _equal_cell("S8-valid-equal", AP, "load_state", lambda r: r.plant(sj(r), "file", ST7),
                                               lambda r, res: res.get("value") == {"lease": {"cycle_id": 7}})),
    ]


def cells_site_13():
    sess = lambda r: os.path.join(r.home, ".claude-x", "projects", "-slug", "s.jsonl")  # noqa: E731
    hit = '{"text": "(nonce=cycle-3)"}\n'
    zero = lambda r: 0  # noqa: E731
    mixed = b'a(nonce=cycle-3)\r\nb\xff\xfe(nonce=cycle-3)(nonce=cycle-3)\rc\n\xc3(nonce=cycle-3)\n'
    return [
        ("S13-fifo", lambda: _read_cell("S13-fifo", AP, "count_nonce",
                                        lambda r: (r.plant(sess(r), "fifo"), {"session": sess(r)})[-1], zero)),
        ("S13-symlink", lambda: _read_cell(
            "S13-symlink", AP, "count_nonce",
            lambda r: (r.plant(os.path.join(r.out, "t.jsonl"), "file", hit),
                       r.plant(sess(r), "symlink", os.path.join(r.out, "t.jsonl")), {"session": sess(r)})[-1], zero)),
        ("S13-linked-folder", lambda: _read_cell(
            "S13-linked-folder", AP, "count_nonce",
            lambda r: (r.link_folder(os.path.join(r.home, ".claude-x", "projects"), {}),
                       r.plant(os.path.join(r.out, "linked-projects", "-slug", "s.jsonl"), "file", hit),
                       {"session": sess(r)})[-1], zero)),
        # a path not shaped <profile>/projects/<slug>/<id>.jsonl gets no root, but the leaf is still checked
        ("S13-other-shape-symlink", lambda: _read_cell(
            "S13-other-shape-symlink", AP, "count_nonce",
            lambda r: (r.plant(os.path.join(r.out, "t.jsonl"), "file", hit),
                       r.plant(os.path.join(r.home, "plain", "s.jsonl"), "symlink", os.path.join(r.out, "t.jsonl")),
                       {"session": os.path.join(r.home, "plain", "s.jsonl")})[-1], zero)),
        ("S13-valid-equal", lambda: _equal_cell(
            "S13-valid-equal", AP, "count_nonce",
            lambda r: (r.plant(sess(r), "file", mixed), {"session": sess(r)})[-1],
            lambda r, res: res.get("value") == 4)),
        ("S13-other-shape-valid-equal", lambda: _equal_cell(
            "S13-other-shape-valid-equal", AP, "count_nonce",
            lambda r: (r.plant(os.path.join(r.out, "o.jsonl"), "file", hit),
                       {"session": os.path.join(r.out, "o.jsonl")})[-1],
            lambda r, res: res.get("value") == 1)),
        # the profile itself a link (a dotfile-managed ~/.claude): the trusted root, resolved once - still counted
        ("S13-linked-profile-equal", lambda: _equal_cell(
            "S13-linked-profile-equal", AP, "count_nonce",
            lambda r: (r.plant(os.path.join(r.out, "realprof", "projects", "-slug", "s.jsonl"), "file", hit),
                       os.symlink(os.path.join(r.out, "realprof"), os.path.join(r.home, ".claude-x")),
                       {"session": sess(r)})[-1],
            lambda r, res: res.get("value") == 1)),
    ]


def _tmp_writes(site, call, real, tmpname, check):
    out = []
    for kind in ("fifo", "symlink", "hardlink"):
        cell = "S%d-%s" % (site, kind)
        out.append((cell, (lambda c=cell, k=kind: _write_cell(
            c, AP, call, lambda r: os.path.join(r.state, *tmpname), k, check))))
    return out


def _json_at(path, key, val):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f).get(key) == val
    except (OSError, ValueError):
        return False


def cells_writes():
    out = []
    out += _tmp_writes(9, "save_state", "state.json", ("state.json.tmp",),
                       lambda r, res: is_regular(os.path.join(r.state, "state.json"))
                       and _json_at(os.path.join(r.state, "state.json"), "hotpath", 1))
    out += _tmp_writes(10, "sweep_ledger", "sweep.json", ("sweep.json.tmp",),
                       lambda r, res: _json_at(os.path.join(r.state, "sweep.json"), "seeded", True))
    out += _tmp_writes(12, "write_baseline", "cycle-9.json", ("baselines", "cycle-9.json.tmp"),
                       lambda r, res: _json_at(os.path.join(r.state, "baselines", "cycle-9.json"), "cycle_id", 9))
    for kind in ("fifo", "symlink", "hardlink"):
        cell = "S11-%s" % kind
        out.append((cell, (lambda c=cell, k=kind: _write_cell(
            c, AP, "spawn", lambda r: os.path.join(r.state, "exec_log", "execute-5.log"), k,
            lambda r, res: res.get("value") == 4242))))
    for kind in ("fifo", "symlink", "hardlink"):
        cell = "S14-%s" % kind
        out.append((cell, (lambda c=cell, k=kind: _write_cell(
            c, VF, "heartbeat", lambda r: os.path.join(r.state, "verifier.heartbeat"), k,
            lambda r, res: is_regular(os.path.join(r.state, "verifier.heartbeat"))
            and _read(os.path.join(r.state, "verifier.heartbeat")).strip().isdigit()))))
    # the state root itself a link: the only refusal a write site meets (a planted leaf is replaced, never followed).
    #   save_state / write_baseline raise as their old open() error did (the tick does not act on an unrecorded lease);
    #   the sweep, the exec log and the heartbeat note it and go on. Nothing is written through the link.
    for site, call, mod, status in ((9, "save_state", AP, "raised"), (10, "sweep_ledger", AP, "returned"),
                                    (11, "spawn", AP, "returned"), (12, "write_baseline", AP, "raised"),
                                    (14, "heartbeat", VF, "returned")):
        cell = "S%d-linked-root" % site
        out.append((cell, (lambda c=cell, cl=call, m=mod, s=status: _linked_root_cell(c, m, cl, s))))
    # controls: a plain write under umask 077 keeps open("w")'s 0o666 minus the umask; the exec log gets the output
    for site, call, rel, mod in ((9, "save_state", ("state.json",), AP), (10, "sweep_ledger", ("sweep.json",), AP),
                                 (12, "write_baseline", ("baselines", "cycle-9.json"), AP),
                                 (14, "heartbeat", ("verifier.heartbeat",), VF)):
        cell = "S%d-mode077-equal" % site
        out.append((cell, (lambda c=cell, cl=call, rl=rel, m=mod: _equal_cell(
            c, m, cl, lambda r: None,
            lambda r, res, rl=rl: is_regular(os.path.join(r.state, *rl))
            and mode_of(os.path.join(r.state, *rl)) == "0o600", umask=0o077))))
    out.append(("S11-log-equal", lambda: _equal_cell(
        "S11-log-equal", AP, "spawn", lambda r: None,
        lambda r, res: res.get("value") == 4242
        and _read(os.path.join(r.state, "exec_log", "execute-5.log")) == b"EXEC-OUT\n"
        and mode_of(os.path.join(r.state, "exec_log", "execute-5.log")) == "0o600", umask=0o077)))
    return out


def cells_windows():
    """RULING-SAFEIO-S3 B (ticket ADDENDUM): javis_safe_io._NT forced True, so the helper reports every write
    "unsupported". Each site keeps the accepted-tip method (the autopilot and verifier keep running on Windows - no clear =
    owner fatal risk 2) and the process prints the one notice line once. The POSIX cells above are the other half: a
    refusal on a supported platform is never retried raw (removing the platform check turns them red)."""
    def writes_ok(r, res):
        st = os.path.join(r.state, "state.json")
        return (res.get("value") == 4242 and _json_at(st, "hotpath", 1)
                and _json_at(os.path.join(r.state, "sweep.json"), "seeded", True)
                and _json_at(os.path.join(r.state, "baselines", "cycle-9.json"), "cycle_id", 9)
                and _read(os.path.join(r.state, "exec_log", "execute-5.log")) == b"EXEC-OUT\n"
                and res.get("unsupported_lines") == 1)
    return [
        ("W-reads", lambda: _equal_cell("W-reads", AP, "ctx_threshold",
                                        lambda r: (r.plant(os.path.join(r.pack, "overrides", "worker.json"), "file",
                                                           OVR75), {"pack": r.pack})[-1],
                                        lambda r, res: res.get("value") == 75, nt=True)),
        ("W-autopilot-writes", lambda: _equal_cell("W-autopilot-writes", AP, "writes", lambda r: None, writes_ok,
                                                   nt=True)),
        ("W-heartbeat", lambda: _equal_cell("W-heartbeat", VF, "heartbeat", lambda r: None,
                                            lambda r, res: res.get("value") == "touched"
                                            and is_regular(os.path.join(r.state, "verifier.heartbeat"))
                                            and res.get("unsupported_lines") == 1, nt=True)),
    ]


def _tick_result(res):
    """The tick's own JSON result line (its last stdout line), or {}."""
    for line in reversed((res.get("tick_stdout") or "").splitlines()):
        try:
            return json.loads(line)
        except ValueError:
            continue
    return {}


def _tick_cell(cell, case, check):
    rig = Rig()
    try:
        env = rig.env()
        env.update(CYS_SOCKET=os.path.join(rig.root, "absent.sock"), CYS_AUTOPILOT_MODE="live",
                   CYS_AUTOPILOT_ROLES="master,worker", CYS_AUTOPILOT_NO_SEND="1")
        res = run_child(rig, AP, "tick", cell, env=env, case=case)
        res["tick_result"] = _tick_result(res)
        ok = res.get("status") == "returned" and res.get("elapsed", 99) < FAST_S and check(res)
        return res, ok, "whole tick: %s" % case
    finally:
        shutil.rmtree(rig.root, ignore_errors=True)


def cells_fix1_whole_tick():
    """HOTPATH FIX1 (codex-2 r1 M1-M3): a whole tick, never a leaf call. Red on dc2df767, green on the fix."""
    def lease_kept(r):
        return r.get("spawned") == 0 and r.get("state_is_link") is True and r.get("other_after") == r.get("lease_json")
    return [
        # M1: state.json refused (a link to a live lease) is NOT absence: a stated fail-closed result, no arm, no spawn
        ("T-M1-lease-link", lambda: _tick_cell("T-M1-lease-link", "lease-link", lambda r: lease_kept(r)
                                               and r["tick_result"].get("gate") == "state-unreadable"
                                               and r.get("value") == 0)),
        # M1 at the locked recheck: the link appears after the first read
        ("T-M1-recheck-link", lambda: _tick_cell("T-M1-recheck-link", "recheck-link", lambda r: lease_kept(r)
                                                 and r["tick_result"].get("gate") == "state-unreadable")),
        ("T-M1-lease-clean-equal", lambda: _tick_cell("T-M1-lease-clean-equal", "lease-clean",
                                                      lambda r: r.get("spawned") == 0
                                                      and r["tick_result"].get("result") == "in-flight")),
        # M2: a FIFO ledger reads -1; the blocked record is not appended to it; one stderr line; rc 0, blocked result
        ("T-M2-ledger-fifo", lambda: _tick_cell("T-M2-ledger-fifo", "ledger-fifo",
                                                lambda r: r.get("value") == 0 and r.get("spawned") == 0
                                                and r["tick_result"].get("result") == "blocked"
                                                and r["tick_result"].get("gate_exit") == 5
                                                and r.get("tick_stderr_lines") == 1)),
        # M3: a FIFO at the exec_log folder name: the executor still starts (log -> /dev/null), the lease gets its pid
        ("T-M3-exec-fifo", lambda: _tick_cell("T-M3-exec-fifo", "exec-fifo",
                                              lambda r: r.get("value") == 0 and r.get("spawned") == 1
                                              and ((r.get("state_after") or {}).get("lease") or {}).get("pid")
                                              and any(x.get("phase") == "armed" and x.get("role") == "master"
                                                      for x in r.get("ledger") or []))),
    ]


def all_cells():
    return (cells_site_1_2(AP, 1) + cells_site_1_2(VF, 2) + cells_site_3() + cells_site_4() + cells_site_5_6()
            + cells_site_7() + cells_site_8() + cells_site_13() + cells_writes() + cells_windows()
            + cells_fix1_whole_tick())


def run_cells(cells):
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        futs = [(name, ex.submit(fn)) for name, fn in cells]
        return [(name,) + f.result() for name, f in futs]


class HotPathSites(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if os.name == "nt" or not hasattr(os, "mkfifo"):
            raise unittest.SkipTest("POSIX specimen (FIFO, symlink, hard link)")
        cls.results = {name: (res, ok, why) for name, res, ok, why in run_cells(all_cells())}

    def _check(self, prefix):
        names = [n for n in self.results if n.split("-")[0] == prefix]
        self.assertTrue(names, "no cells for %s" % prefix)
        bad = ["%s %s (%s)" % (n, json.dumps(self.results[n][0], sort_keys=True, default=str), self.results[n][2])
               for n in sorted(names) if not self.results[n][1]]
        self.assertEqual(bad, [])

    def test_site_01_autopilot_project_root(self):
        self._check("S1")

    def test_site_02_verifier_project_root(self):
        self._check("S2")

    def test_site_03_read_ledger(self):
        self._check("S3")

    def test_site_04_ctx_threshold(self):
        self._check("S4")

    def test_site_05_knob_utf8(self):
        self._check("S5")

    def test_site_06_knob_utf16(self):
        self._check("S6")

    def test_site_07_node_round_dir(self):
        self._check("S7")

    def test_site_08_load_state(self):
        self._check("S8")

    def test_site_09_save_state(self):
        self._check("S9")

    def test_site_10_sweep_ledger(self):
        self._check("S10")

    def test_site_11_spawn_executor_log(self):
        self._check("S11")

    def test_site_12_write_baseline(self):
        self._check("S12")

    def test_site_13_count_nonce(self):
        self._check("S13")

    def test_site_14_verifier_heartbeat(self):
        self._check("S14")

    def test_windows_refusals_land_in_the_fail_safe_path(self):
        self._check("W")

    def test_fix1_whole_tick(self):
        self._check("T")


if __name__ == "__main__":
    if "--table" in sys.argv:
        for name, res, ok, why in sorted(run_cells(all_cells())):
            print(json.dumps({"cell": name, "green": ok, "status": res.get("status"), "elapsed": res.get("elapsed"),
                              "value": res.get("value"), "victim_changed": res.get("victim_changed"),
                              "safeio_lines": res.get("safeio_lines"), "error": res.get("error"),
                              "why": why}, sort_keys=True, default=str))
        sys.exit(0)
    unittest.main()
