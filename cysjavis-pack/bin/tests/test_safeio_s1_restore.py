#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_safeio_s1_restore.py - integration-0.15.2 SAFEIO specimen for unit s1-restore (POSIX).

Every major file site of the unit gets a planted specimen - a FIFO for a read, a symlink / hard link / FIFO for an
append, a link at the old predictable temp name for the card save - and one child process calls the real function on it.
Inside the child a 3 s SIGALRM watchdog is armed around that one call only, so a blocking open is cut and reported as
HUNG instead of hanging the test. A site is GREEN when the call returns or refuses within 3 s and nothing outside the
tool's folder changed.
  restore card  hook_run with a FIFO at the dir_fd probe name (SessionStart path) / check_file on a FIFO /
                save with a link at <card dir>/.<name>.restore-card.<pid>.tmp
  verifier      sha256_file / read_json_file / read_feed_records on a FIFO; log_append through a symlink, a hard link, a FIFO
  autopilot     the same CONTRACT BLOCK copy: sha256_file on a FIFO, log_append through a symlink
Controls (must pass before AND after the fix - a site that returns None for everything would fail them): a valid file
gives the same value through each changed function, the probe still says True on a clean folder, a saved card keeps the
mode the old code gave it (0o666 minus the umask), feed lines keep a raw U+2028 and CRLF endings as open() read them.
FIX1 (codex M1 / gemini 2(2), ticket S3 / S6) - RED on r1 (tip + helper 0001-0004 + the r1 unit patch), GREEN on fix1:
  linked folder  <proj>/_round, <pack>/round or <proj>/_round of a card is a link to a sibling folder: log_append (both
                 copies) and save are refused and the sibling stays empty; check_file says the card is unreadable there.
                 The project dir / CYS_PACK_DIR itself a link: refused at the stable root (FX-L7..L9 - the cells that tell
                 the stable root from the target's own folder, which the helper alone already refuses when linked)
  Windows        RULING-SAFEIO-S3 B, javis_safe_io._NT forced True (mock.patch.object): log_append (both copies) and save
                 keep the accepted tip's raw write - the same bytes - with ONE notice line per process; the verifier's
                 adjudicate, the autopilot's reset, bootstrap-verifier and tick arming run and record; with no dir_fd the
                 printer still says LATER WORK NOT CHECKED (RULING-S1-RESTORE-WINDOWS). FX-B1: on this POSIX host every
                 planted refusal stays a refusal with no notice line - never a raw retry
  modes          the accepted writers (save's open(tmp, "wb") + replace, log_append's os.open(0o644)) against the patched
                 ones under umask 077 / 022, a new file and an existing 0600 / 0644 one: a new file gets the accepted mode;
                 an existing card keeps its own mode (ticket S6 - the accepted replace reset it to 0o666 minus the umask)
Sealed: one mkdtemp root (a copy of the restore card + helper lives there, so the probe never touches the real bin),
child env built from scratch (HOME / TMPDIR / CYS_PROJECT_ROOT inside the root), no daemon, live files untouched.
Output: PASS/FAIL lines; exit 1 on any failure; SAFEIO-S1-RESTORE-OK when all pass.
"""
import argparse
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
from unittest import mock

sys.dont_write_bytecode = True
SELF = os.path.abspath(__file__)
BIN = os.path.dirname(os.path.dirname(SELF))
RESTORE = os.path.join(BIN, "javis_restore_card.py")
SAFE_IO = os.path.join(BIN, "javis_safe_io.py")
VERIFIER = os.path.join(BIN, "javis_cycle_verifier.py")
AUTOPILOT = os.path.join(BIN, "javis_cycle_autopilot.py")
WATCHDOG_S = 3.0
CHILD_LIMIT_S = 60          # backstop for the whole child (interpreter start + module import + the call)
SENTINEL = "SAFEIO-CARD-SENTINEL-41"
NO_CYS = "/nonexistent/cys-safeio-specimen"   # the FIX1 cells' cys: never a real binary, never a live daemon
CARD = ("### 1 WHOLE QUESTION\nspecimen card\n### 4 NEXT ACTION\nWAIT\n### 7 KEEP\n%s\n" % SENTINEL)


# ── child side: one cell per process ─────────────────────────────────────────────────────────────────────────────
class Hung(BaseException):
    """Raised by the watchdog. BaseException, so no `except Exception` in the code under test can swallow it."""


def _alarm(_signum, _frame):
    raise Hung()


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def guarded(fn):
    """Run fn() under the 3 s watchdog -> {hung, secs, value | raised}."""
    old = signal.signal(signal.SIGALRM, _alarm)
    t0 = time.monotonic()
    out = {"hung": False}
    signal.setitimer(signal.ITIMER_REAL, WATCHDOG_S)
    try:
        try:
            out["value"] = fn()
        except Hung:
            out["hung"] = True
        except OSError as e:
            out["raised"] = "%s: %s" % (type(e).__name__, e)
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, old)
    out["secs"] = round(time.monotonic() - t0, 3)
    return out


def rd(path):
    with open(path, "r", encoding="utf-8") as f:
        return f.read()


def wr(path, text, mode="w"):
    with open(path, mode, encoding="utf-8", newline="") as f:
        f.write(text)


def cell_hook_probe(ctx, fifo):
    mod = load("rc_under_test", ctx["restore"])
    pack = os.path.join(ctx["dir"], "pack")
    os.makedirs(os.path.join(pack, "round"))
    mod.save(os.path.join(pack, "round", "WORKER_3_TODO.md"), CARD)
    probe = os.path.join(os.path.dirname(os.path.abspath(mod.__file__)), ".restore-card-dirfd-probe-%d-absent" % os.getpid())
    if fifo:
        os.mkfifo(probe)
    inp = {"source": "startup", "session_id": "s1", "transcript_path": os.path.join(pack, "s1.jsonl")}
    r = guarded(lambda: mod.hook_run("worker-3", inp, pack=pack))
    text = r.pop("value", None) or ""
    r["card_printed"] = SENTINEL in text
    r["dirfd"] = mod._DIRFD_OK
    return r


def cell_check_file(ctx, fifo):
    mod = load("rc_under_test", ctx["restore"])
    p = os.path.join(ctx["dir"], "WORKER_3_TODO.md")
    if fifo:
        os.mkfifo(p)
        r = guarded(lambda: mod.check_file(p))
        v = r.pop("value", None)
        r["ok"], r["warn0"] = (v.get("ok"), (v.get("warn") or [""])[0]) if isinstance(v, dict) else (None, "")
        return r
    mod.save(p, CARD)
    with open(p, "r", encoding="utf-8") as f:   # the old reader, verbatim, as the expected value
        old_text = f.read(mod.READ_CAP)
    want = mod.check_text(old_text, card_path=p)
    r = guarded(lambda: mod.check_file(p))
    r["same"] = r.pop("value", None) == want
    return r


def cell_save_tmp_link(ctx):
    mod = load("rc_under_test", ctx["restore"])
    rd_dir = os.path.join(ctx["dir"], "round")
    os.makedirs(rd_dir)
    card = os.path.join(rd_dir, "WORKER_3_TODO.md")
    outside = os.path.join(ctx["dir"], "outside.txt")
    wr(outside, "OUTSIDE-ORIGINAL\n")
    os.symlink(outside, os.path.join(rd_dir, ".%s.restore-card.%d.tmp" % (os.path.basename(card), os.getpid())))
    r = guarded(lambda: mod.save(card, CARD)[0])
    r["outside_unchanged"] = rd(outside) == "OUTSIDE-ORIGINAL\n"
    r["card_is_link"] = os.path.islink(card)
    r["card_regular_with_card"] = (not os.path.islink(card) and os.path.isfile(card) and SENTINEL in rd(card))
    return r


def cell_save_mode(ctx):
    mod = load("rc_under_test", ctx["restore"])
    out = {}
    for um in (0o022, 0o077, 0o027):
        old = os.umask(um)
        try:
            p = os.path.join(ctx["dir"], "u%o" % um, "WORKER_3_TODO.md")
            os.makedirs(os.path.dirname(p))
            mod.save(p, CARD)                      # a new file
            first = stat.S_IMODE(os.stat(p).st_mode)
            mod.save(p, CARD + "again\n")          # a replace over the existing card
            second = stat.S_IMODE(os.stat(p).st_mode)
        finally:
            os.umask(old)
        out["%o" % um] = [first, second, 0o666 & ~um]
    return {"hung": False, "secs": 0, "modes": out}


def cell_ver_sha(ctx, modpath, fifo):
    mod = load("cyc_under_test", modpath)
    p = os.path.join(ctx["dir"], "SESSION_STATE.md")
    if fifo:
        os.mkfifo(p)
        r = guarded(lambda: mod.sha256_file(p))
        r["value"] = r.get("value", "UNSET")
        return r
    data = ("상태 줄 %d\r\n" * 5000) % tuple(range(5000))
    wr(p, data)
    r = guarded(lambda: mod.sha256_file(p))
    r["same"] = r.pop("value", None) == hashlib.sha256(data.encode("utf-8")).hexdigest()
    r["missing_none"] = mod.sha256_file(os.path.join(ctx["dir"], "absent.md")) is None
    return r


def cell_ver_json(ctx, fifo):
    mod = load("cyc_under_test", ctx["verifier"])
    p = os.path.join(ctx["dir"], "state.json")
    if fifo:
        os.mkfifo(p)
        r = guarded(lambda: mod.read_json_file(p))
        r["value"] = r.get("value", "UNSET")
        return r
    obj = {"lease": {"cycle_id": 7, "phase": "fired", "baseline_path": "/x/cycle-7.json"}, "note": "한글   ok"}
    wr(p, json.dumps(obj, ensure_ascii=False, indent=1).replace("\n", "\r\n"))
    r = guarded(lambda: mod.read_json_file(p))
    r["same"] = r.pop("value", None) == obj
    wr(p, "[1, 2]")
    r["array_none"] = mod.read_json_file(p) is None
    wr(p, "{broken")
    r["broken_none"] = mod.read_json_file(p) is None
    return r


def cell_ver_feed(ctx, fifo):
    mod = load("cyc_under_test", ctx["verifier"])
    p = os.path.join(ctx["dir"], "feed.jsonl")
    if fifo:
        os.mkfifo(p)
        r = guarded(lambda: mod.read_feed_records(p))
        r["value"] = r.get("value", "UNSET")
        return r
    native = {"kind": "cycle-verify", "title": "t", "created_at": 1.0}
    rows = [dict(native, request_id="a", status="pending", body="x"),
            dict(native, request_id="b", status="pending", body="line sep \u0085 \u001c end"),
            dict(native, request_id="a", status="resolved", body="x", decision="allow", resolved_at=2.0)]
    text = (json.dumps(rows[0], ensure_ascii=False) + "\r\n" + "\n" + "not json\n"
            + json.dumps(rows[1], ensure_ascii=False) + "\n" + json.dumps(rows[2], ensure_ascii=False) + "\n")
    wr(p, text)
    r = guarded(lambda: mod.read_feed_records(p))
    r["same"] = r.pop("value", None) == {"a": rows[2], "b": rows[1]}
    return r


def cell_log(ctx, modpath, kind):
    mod = load("cyc_under_test", modpath)
    # the real default path: CYCLE_LOG = <CYS_PROJECT_ROOT>/_round/cycle_autopilot_log.jsonl (run_cell makes that _round)
    log = os.path.join(os.environ["CYS_PROJECT_ROOT"], "_round", "cycle_autopilot_log.jsonl")
    if mod.CYCLE_LOG != log:
        return {"hung": False, "secs": 0, "cycle_log": mod.CYCLE_LOG}
    outside = os.path.join(ctx["dir"], "outside.jsonl")
    wr(outside, "OUTSIDE\n")
    if kind == "symlink":
        os.symlink(outside, log)
    elif kind == "hardlink":
        os.link(outside, log)
    elif kind == "fifo":
        os.mkfifo(log)
    if kind == "control":
        old = os.umask(0o022)
        try:
            mod.log_append({"phase": "one", "cycle_id": 1})
            r = guarded(lambda: mod.log_append({"phase": "two", "cycle_id": 2}))
        finally:
            os.umask(old)
        lines = rd(log).split("\n")
        r["two_lines"] = (len(lines) == 3 and lines[2] == "" and [json.loads(x)["phase"] for x in lines[:2]] == ["one", "two"])
        r["mode"] = stat.S_IMODE(os.stat(log).st_mode)
        r.pop("value", None)
        return r
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        r = guarded(lambda: mod.log_append({"phase": "specimen", "cycle_id": 9}))
    r.pop("value", None)
    r["notices"] = err.getvalue().count(NOTICE)
    r["outside_unchanged"] = rd(outside) == "OUTSIDE\n"
    return r


# ── FIX1 cells ───────────────────────────────────────────────────────────────────────────────────────────────────
def call_main(mod, argv):
    """mod.main(argv) with stdout / stderr captured; an exception that escapes main (a traceback) is reported as exc."""
    out, err = io.StringIO(), io.StringIO()
    res = {"rc": None, "exc": None}
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        try:
            res["rc"] = mod.main(argv)
        except Exception as e:  # noqa: BLE001 - the specimen reports it; main must not let one out
            res["exc"] = "%s: %s" % (type(e).__name__, e)
    res["out"], res["err"] = out.getvalue()[-600:], err.getvalue()[-600:]
    return res


def listing(d):
    return sorted(os.listdir(d)) if os.path.isdir(d) else None


def cell_log_round_link(ctx, modpath):
    """<proj>/_round is a link to a sibling folder; log_append's default path must not land in the sibling."""
    proj = os.environ["CYS_PROJECT_ROOT"]
    sib = os.path.join(ctx["dir"], "sibling-round")
    os.makedirs(sib)
    os.rmdir(os.path.join(proj, "_round"))
    os.symlink(sib, os.path.join(proj, "_round"))
    mod = load("cyc_under_test", modpath)
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        r = guarded(lambda: mod.log_append({"phase": "specimen", "cycle_id": 9}))
    r.pop("value", None)
    r["notices"] = err.getvalue().count(NOTICE)
    r["cycle_log"] = mod.CYCLE_LOG == os.path.join(proj, "_round", "cycle_autopilot_log.jsonl")
    r["sibling"] = listing(sib)
    return r


def cell_log_project_link(ctx, modpath):
    """The project dir itself is a link (CYS_PROJECT_ROOT names it): the stable root is refused, nothing lands past it.
    This is what separates the stable root from the log's own folder: owned_dir=<proj>/_round would follow <proj>."""
    proj = os.environ["CYS_PROJECT_ROOT"]
    real = os.path.join(ctx["dir"], "proj-real")
    os.rename(proj, real)
    os.symlink(real, proj)
    mod = load("cyc_under_test", modpath)
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        r = guarded(lambda: mod.log_append({"phase": "specimen", "cycle_id": 9}))
    r.pop("value", None)
    r["notices"] = err.getvalue().count(NOTICE)
    r["real_round"] = listing(os.path.join(real, "_round"))
    return r


def cell_card_pack_link(ctx):
    """CYS_PACK_DIR names a link to the real pack: save and check_file refuse at the pack dir (the stable root)."""
    mod = load("rc_under_test", ctx["restore"])
    real = os.path.join(ctx["dir"], "pack-real")
    os.makedirs(os.path.join(real, "round"))
    link = os.path.join(ctx["dir"], "packlink")
    os.symlink(real, link)
    os.environ["CYS_PACK_DIR"] = link
    card = os.path.join(link, "round", "WORKER_3_TODO.md")
    src = os.path.join(ctx["dir"], "card.txt")
    wr(src, CARD)
    before = whole_tree(real)                    # the link target, every file and folder, before the save
    r = guarded(lambda: call_main(mod, ["save", "--file", card, "--card", src]))
    after = whole_tree(real)
    r["real_round"] = listing(os.path.join(real, "round"))
    r["behind_link"] = {"added": sorted(after - before), "removed": sorted(before - after)}
    return r


def whole_tree(d):
    """Every path below d (files and folders, links not followed), relative to d."""
    out = set()
    for base, dirs, files in os.walk(d):
        for name in dirs + files:
            out.add(os.path.relpath(os.path.join(base, name), d))
    return out


def _card_layout(ctx, layout, linked):
    """(card path, the folder holding it, sibling or None). layout 'pack' = <pack>/round with CYS_PACK_DIR=<pack>;
    'proj' = <proj2>/_round with CYS_PACK_DIR elsewhere (card_file's cwd branch)."""
    d = ctx["dir"]
    if layout == "pack":
        base, sub = os.path.join(d, "pack"), "round"
        os.environ["CYS_PACK_DIR"] = base
    else:
        base, sub = os.path.join(d, "proj2"), "_round"
        os.environ["CYS_PACK_DIR"] = os.path.join(d, "otherpack")
    os.makedirs(base)
    folder = os.path.join(base, sub)
    sib = None
    if linked:
        sib = os.path.join(d, "sibling")
        os.makedirs(sib)
        os.symlink(sib, folder)
    else:
        os.makedirs(folder)
    return os.path.join(folder, "WORKER_3_TODO.md"), folder, sib


def cell_card_link(ctx, layout):
    mod = load("rc_under_test", ctx["restore"])
    card, _folder, sib = _card_layout(ctx, layout, True)
    src = os.path.join(ctx["dir"], "card.txt")
    wr(src, CARD)
    r = guarded(lambda: call_main(mod, ["save", "--file", card, "--card", src]))
    r["sibling"] = listing(sib)
    return r


def cell_check_link(ctx):
    mod = load("rc_under_test", ctx["restore"])
    card, _folder, sib = _card_layout(ctx, "pack", True)
    wr(os.path.join(sib, "WORKER_3_TODO.md"), mod.build_text("", CARD)[0])   # a valid card, written past the link
    r = guarded(lambda: mod.check_file(card))
    v = r.pop("value", None)
    r["ok"], r["warn0"] = (v.get("ok"), (v.get("warn") or [""])[0]) if isinstance(v, dict) else (None, "")
    return r


def cell_card_root_control(ctx):
    mod = load("rc_under_test", ctx["restore"])
    out = {}
    for layout in ("pack", "proj"):
        sub = os.path.join(ctx["dir"], "ctl-" + layout)
        os.makedirs(sub)
        card, folder, _sib = _card_layout(dict(ctx, dir=sub), layout, False)
        src = os.path.join(sub, "card.txt")
        wr(src, CARD)
        res = call_main(mod, ["save", "--file", card, "--card", src])
        got = mod.check_file(card)
        want = mod.check_text(rd(card), card_path=card)
        out[layout] = {"rc": res["rc"], "exc": res["exc"], "written": SENTINEL in rd(card), "check_same": got == want,
                       "folder": listing(folder)}
    return {"hung": False, "secs": 0, "layouts": out}


# INTEG-SAFEIO-HOTPATH (rebased on this unit): javis_safe_io.warn_unsupported_once prints ONE line per process for every
#   ruled pre-0.15.2 path, naming whichever site is reached first - log_append / the card ("cycle log / card") or a
#   HOTPATH site via _legacy_open ("cycle autopilot/verifier files (first: state.json)" in reset and tick). The cells
#   count that one line by the prefix the helper writes for every caller.
NOTICE = "safe-io unsupported on this platform - "


def _safe_io_of(mod):
    return sys.modules["javis_safe_io"] if "javis_safe_io" in sys.modules else None


def _nt(mod):
    """RULING-SAFEIO-S3 B, forced on this Mac: javis_safe_io reports the platform unsupported (Windows)."""
    return mock.patch.object(_safe_io_of(mod), "_NT", True)


def _phases(path):
    if not os.path.exists(path):
        return None
    return [json.loads(x).get("phase") for x in rd(path).splitlines() if x.strip()]


def accepted_log_line(mod, record):
    """The bytes the accepted tip's log_append wrote for record (its formatting is unchanged: LOG_KEYS, sort_keys)."""
    rec = dict((k, record.get(k)) for k in mod.LOG_KEYS)
    return (json.dumps(rec, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8")


def cell_log_nt(ctx, modpath):
    """Two appends through the default CYCLE_LOG on a forced-unsupported platform: the accepted tip's bytes, one notice."""
    mod = load("cyc_under_test", modpath)
    recs = [{"ts": 1.5, "cycle_id": 1, "phase": "armed", "role": "worker", "surface": "surface:9", "detail": {"k": "한글"}},
            {"ts": 2.5, "cycle_id": 1, "phase": "verify", "role": "w", "surface": None, "detail": None}]
    err = io.StringIO()
    with _nt(mod), contextlib.redirect_stderr(err):
        r = guarded(lambda: [mod.log_append(x) for x in recs])
    r.pop("value", None)
    want = b"".join(accepted_log_line(mod, x) for x in recs)
    r["bytes_equal"] = os.path.exists(mod.CYCLE_LOG) and open(mod.CYCLE_LOG, "rb").read() == want
    r["notices"] = err.getvalue().count(NOTICE)
    return r


def cell_card_save_nt(ctx):
    """Forced unsupported (javis_safe_io._NT) and no dir_fd (_DIRFD_OK False) - the Windows facts: save writes the accepted
    tip's bytes, a second save in the same process works too, one notice line, no temp left; the printer shows the new card
    with LATER WORK NOT CHECKED (RULING-S1-RESTORE-WINDOWS, kept)."""
    mod = load("rc_under_test", ctx["restore"])
    card, folder, _sib = _card_layout(ctx, "pack", False)
    mod.save(card, CARD)                                     # the card already there, saved on the POSIX path
    src = os.path.join(ctx["dir"], "card3.txt")
    wr(src, CARD.replace(SENTINEL, "NEW-CARD-3"))
    stamp = 1795600000.0
    import javis_safe_io  # the copy beside the module under test (its folder is first on sys.path)
    err = io.StringIO()
    with mock.patch.object(javis_safe_io, "_NT", True), mock.patch.object(mod, "_DIRFD_OK", False):
        new2 = CARD.replace(SENTINEL, "NEW-CARD-2")
        want = mod.build_text(rd(card), new2, now=stamp)[0].encode("utf-8")
        with contextlib.redirect_stderr(err):
            r = guarded(lambda: mod.save(card, new2, now=stamp)[0])
        r["bytes_equal"] = open(card, "rb").read() == want
        second = call_main(mod, ["save", "--file", card, "--card", src])
        r["second_rc"], r["second_exc"] = second["rc"], second["exc"]
        r["notices"] = err.getvalue().count(NOTICE) + second["err"].count(NOTICE)
        r["files"] = listing(folder)
        inp = {"source": "startup", "session_id": "s-nt", "transcript_path": os.path.join(ctx["dir"], "s-nt.jsonl")}
        text = mod.hook_run("worker-3", inp, pack=os.path.dirname(folder)) or ""
    r["hook_new_card"] = "NEW-CARD-3" in text
    r["hook_ruled_line"] = text.count(mod.LATER_WORK_NOT_CHECKED)
    return r


def cell_ver_adjudicate_nt(ctx):
    """The verifier keeps working on a forced-unsupported platform: the reply goes out and the verdict is recorded."""
    mod = load("cyc_under_test", ctx["verifier"])
    mod.CYS = NO_CYS
    # A clean journal authorizes the missing-request path. An unavailable feed holds the reply.
    wr(mod.feed_jsonl_path(), "")
    sent = []
    with _nt(mod), \
            mock.patch.object(mod, "send_reply", lambda *a, **k: sent.append(("reply",) + a) or (True, "")), \
            mock.patch.object(mod, "self_verify_resolved", lambda *a, **k: (True, "resolved")), \
            mock.patch.object(mod, "escalate", lambda *a, **k: sent.append(("escalate",) + a)):
        r = guarded(lambda: call_main(mod, ["adjudicate", "--request-id", "req-nt-1", "--apply", "--no-wait"]))
    v = r.get("value") or {}
    r["delivered"] = [x[0] for x in sent]
    r["records"] = _phases(mod.CYCLE_LOG)
    r["notices"] = v.get("err", "").count(NOTICE)
    r["gate"] = mod.EXIT_GATE
    return r


def cell_auto_reset_nt(ctx):
    mod = load("cyc_under_test", ctx["autopilot"])
    mod.CYS = NO_CYS
    os.makedirs(mod.STATE_DIR)
    lease = {"cycle_id": 77, "role": "worker", "surface": "surface:9", "phase": "armed"}
    wr(mod.STATE_JSON, json.dumps({"version": 1, "lease": lease}))
    with _nt(mod):
        r = guarded(lambda: call_main(mod, ["reset", "--role", "worker", "--reason", "specimen"]))
    v = r.get("value") or {}
    r["lease_cleared"] = json.loads(rd(mod.STATE_JSON)).get("lease") is None
    r["records"] = _phases(mod.CYCLE_LOG)
    r["notices"] = v.get("err", "").count(NOTICE)
    return r


def cell_auto_bootstrap_nt(ctx):
    mod = load("cyc_under_test", ctx["autopilot"])
    mod.CYS = NO_CYS
    calls = []

    def runner(cmd, *a, **kw):
        calls.append(list(cmd))
        return 0, "surface:77\n", ""
    err = io.StringIO()
    with _nt(mod), mock.patch.object(mod, "kill_switch", lambda: (False, "")), \
            mock.patch.object(mod, "no_send", lambda: False), mock.patch.object(mod, "run", runner), \
            mock.patch.object(mod, "fetch_status", lambda: {"surfaces": []}), \
            contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
        r = guarded(lambda: mod.cmd_bootstrap_verifier(argparse.Namespace(ensure=False, dry_run=False)))
    r["started"] = sum(1 for c in calls if "new-surface" in c)
    r["records"] = _phases(mod.CYCLE_LOG)
    r["notices"] = err.getvalue().count(NOTICE)
    return r


def cell_auto_tick_arm_nt(ctx):
    mod = load("cyc_under_test", ctx["autopilot"])
    mod.CYS = NO_CYS
    spawned = []
    row = {"surface_ref": "surface:9", "ctx_guard": {"fire_id": None}, "idle_secs": 300, "queue_depth": 0}
    ctx_ = {"row": row, "measure": {"ctx_pct": 80, "ctx_tokens": 1, "threshold": 60, "session_file": None,
                                    "updated_at": None}}
    sfr = {"files": [os.path.join(ctx["dir"], "WORKER_TODO.md")], "cwd": None, "cwd_source": None, "round_dir": None,
           "how": "specimen", "fallback": False}
    err = io.StringIO()
    patches = [_nt(mod),
               mock.patch.object(mod, "kill_switch", lambda: (False, "")),
               mock.patch.object(mod, "sweep_ledger", lambda: {}),
               mock.patch.object(mod, "fetch_status", lambda: {"surfaces": [row]}),
               mock.patch.object(mod, "read_ledger", lambda *a, **k: ([], 0)),
               mock.patch.object(mod, "_emit_observations", lambda *a: None),
               mock.patch.object(mod, "roles", lambda: ["worker"]),
               mock.patch.object(mod, "collect_ctx", lambda *a: ctx_),
               mock.patch.object(mod, "evaluate_gates", lambda *a: {"pass": True, "reason": "", "exit": 0, "gates": []}),
               mock.patch.object(mod, "resolve_save_files", lambda *a: sfr),
               mock.patch.object(mod, "mode", lambda: mod.MODE_LIVE),
               mock.patch.object(mod, "_spawn_executor", lambda cid, role: spawned.append((cid, role)) or 4242)]
    with contextlib.ExitStack() as st:
        for p in patches:
            st.enter_context(p)
        st.enter_context(contextlib.redirect_stdout(io.StringIO()))
        st.enter_context(contextlib.redirect_stderr(err))
        r = guarded(lambda: mod.cmd_tick(argparse.Namespace()))
    r["spawned"] = len(spawned)
    r["lease"] = (mod.load_state() or {}).get("lease") is not None
    r["records"] = _phases(mod.CYCLE_LOG)
    r["notices"] = err.getvalue().count(NOTICE)
    return r


def accepted_card_write(path, data):
    """The accepted tip's save write (f5927b18 javis_restore_card.save), verbatim."""
    d = os.path.dirname(os.path.abspath(path))
    tmp = os.path.join(d, ".%s.restore-card.%d.tmp" % (os.path.basename(path), os.getpid()))
    try:
        with open(tmp, "wb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)


def accepted_log_write(path, data):
    """The accepted tip's log_append write (f5927b18 CONTRACT BLOCK), the flock left out (it does not touch the mode)."""
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o644)
    try:
        os.write(fd, data)
    finally:
        os.close(fd)


def _mode(p):
    return stat.S_IMODE(os.stat(p).st_mode)


def cell_card_modes(ctx):
    mod = load("rc_under_test", ctx["restore"])
    rows = {}
    for um in (0o077, 0o022):
        for case in ("new", "0600", "0644"):
            key = "umask %03o %s" % (um, case)
            pair = {}
            for who in ("accepted", "patched"):
                folder = os.path.join(ctx["dir"], "m-%03o-%s-%s" % (um, case, who), "round")
                os.makedirs(folder)
                p = os.path.join(folder, "WORKER_3_TODO.md")
                if case != "new":
                    wr(p, "old card\n")
                    os.chmod(p, int(case, 8))
                old = os.umask(um)
                try:
                    if who == "accepted":
                        accepted_card_write(p, mod.build_text("", CARD)[0].encode("utf-8"))
                    else:
                        mod.save(p, CARD)
                finally:
                    os.umask(old)
                pair[who] = _mode(p)
            rows[key] = [pair["accepted"], pair["patched"], None if case == "new" else int(case, 8), 0o666 & ~um]
    return {"hung": False, "secs": 0, "rows": rows}


def cell_log_modes(ctx, modpath):
    mod = load("cyc_under_test", modpath)
    rnd = os.path.join(os.environ["CYS_PROJECT_ROOT"], "_round")
    rows = {}
    for um in (0o077, 0o022):
        for case in ("new", "0600", "0644"):
            key = "umask %03o %s" % (um, case)
            pair = {}
            for who in ("accepted", "patched"):
                p = os.path.join(rnd, "log-%03o-%s-%s.jsonl" % (um, case, who))
                if case != "new":
                    wr(p, "{}\n")
                    os.chmod(p, int(case, 8))
                old = os.umask(um)
                try:
                    if who == "accepted":
                        accepted_log_write(p, b'{"phase": "x"}\n')
                    else:
                        mod.log_append({"phase": "x"}, path=p)
                finally:
                    os.umask(old)
                pair[who] = _mode(p)
            rows[key] = [pair["accepted"], pair["patched"]]
    return {"hung": False, "secs": 0, "rows": rows}



# ── FIX1-CLOSE (RULING-SAFEIO-FIX1-CLOSE item 2a): a read under a pack / project / lane-state root passes owned_dir ──
OUTSIDE_TEXT = "OUTSIDE bytes the read must not return\n"
OUTSIDE_JSON = {"outside": True}


def _outside(ctx, name, text):
    """A folder outside every root (the cell dir) holding name; the cell links a folder below a root to it."""
    out = os.path.join(ctx["dir"], "outside-" + name.replace(".", "-"))
    os.makedirs(out)
    wr(os.path.join(out, name), text)
    return out


def cell_fc_sha_link(ctx, modpath):
    """Sites 1 / 3 - sha256_file of a gate file behind a linked <pack>/round (the default ~/.cys/pack); control: a real
    <pack>/round hashes as before."""
    mod = load("cyc_under_test", modpath)
    pack = mod.pack_dir()
    os.makedirs(pack)
    os.symlink(_outside(ctx, "SESSION_STATE.md", OUTSIDE_TEXT), os.path.join(pack, "round"))
    r = guarded(lambda: mod.sha256_file(os.path.join(pack, "round", "SESSION_STATE.md")))
    v = r.pop("value", "UNSET")
    r["value_none"] = v is None
    r["outside_hash"] = v == hashlib.sha256(OUTSIDE_TEXT.encode("utf-8")).hexdigest()
    real = os.path.join(pack, "real-round")
    os.makedirs(real)
    wr(os.path.join(real, "WORKER_3_TODO.md"), "todo\n")
    r["control_same"] = mod.sha256_file(os.path.join(real, "WORKER_3_TODO.md")) == hashlib.sha256(b"todo\n").hexdigest()
    return r


def cell_fc_auto_json_link(ctx):
    """Site 2 - autopilot read_json_file of a task record behind a linked <proj>/_round/tasks; control: sweep.json
    under STATE_DIR loads as before."""
    mod = load("cyc_under_test", ctx["autopilot"])
    tasks = os.path.join(mod.PROJECT, "_round", "tasks")
    os.symlink(_outside(ctx, "t-1.json", json.dumps(OUTSIDE_JSON)), tasks)
    r = guarded(lambda: mod.read_json_file(os.path.join(tasks, "t-1.json")))
    v = r.pop("value", "UNSET")
    r["value_none"] = v is None
    r["outside_obj"] = v == OUTSIDE_JSON
    os.makedirs(mod.STATE_DIR)
    wr(os.path.join(mod.STATE_DIR, "sweep.json"), json.dumps({"cursor": 3}))
    r["control_same"] = mod.read_json_file(os.path.join(mod.STATE_DIR, "sweep.json")) == {"cursor": 3}
    return r


def cell_fc_ver_json_link(ctx):
    """Site 4 - verifier read_json_file of a baseline behind a linked STATE_DIR/baselines; control: state.json loads."""
    mod = load("cyc_under_test", ctx["verifier"])
    os.makedirs(mod.STATE_DIR)
    os.symlink(_outside(ctx, "cycle-7.json", json.dumps(OUTSIDE_JSON)), mod.BASELINE_DIR)
    r = guarded(lambda: mod.read_json_file(os.path.join(mod.BASELINE_DIR, "cycle-7.json")))
    v = r.pop("value", "UNSET")
    r["value_none"] = v is None
    r["outside_obj"] = v == OUTSIDE_JSON
    wr(mod.STATE_JSON, json.dumps({"lease": None}))
    r["control_same"] = mod.read_json_file(mod.STATE_JSON) == {"lease": None}
    return r


def cell_fc_ver_feed_link(ctx):
    """Site 5 - verifier read_feed_records() (default path) when the lane state dir (the socket's folder) is a link;
    control: a real state dir reads its feed as before."""
    mod = load("cyc_under_test", ctx["verifier"])
    row = {"request_id": "x", "status": "pending", "kind": "cycle-verify", "title": "t",
           "body": "outside", "created_at": 1.0}
    lane = os.path.join(ctx["dir"], "lane-state")
    os.symlink(_outside(ctx, "feed.jsonl", json.dumps(row) + "\n"), lane)
    os.environ["CYS_SOCKET"] = os.path.join(lane, "cys.sock")
    r = guarded(lambda: mod.read_feed_records())
    v = r.pop("value", "UNSET")
    r["value_empty"] = v == {}
    r["outside_rows"] = v == {"x": row}
    real = os.path.join(ctx["dir"], "real-state")
    os.makedirs(real)
    wr(os.path.join(real, "feed.jsonl"), json.dumps(row) + "\n")
    os.environ["CYS_SOCKET"] = os.path.join(real, "cys.sock")
    r["control_same"] = mod.read_feed_records() == {"x": row}
    return r


def cell_fc_owned_root(ctx, modpath):
    """The contract-block root rule: the DEEPEST of STATE_DIR / PROJECT / pack dir (+ extra roots) that lexically holds
    the path, None outside all of them. PROJECT is set to $HOME here, the live fallback, so a first-match rule would
    answer $HOME for a pack or state file."""
    mod = load("cyc_under_test", modpath)
    home = os.path.expanduser("~")
    mod.PROJECT = home
    pack = mod.pack_dir()
    lane = os.path.join(ctx["dir"], "lane")
    rows = {
        "pack": [mod._safeio_owned_root(os.path.join(pack, "round", "SESSION_STATE.md")), pack],
        "state": [mod._safeio_owned_root(os.path.join(mod.STATE_DIR, "baselines", "cycle-1.json")), mod.STATE_DIR],
        "project": [mod._safeio_owned_root(os.path.join(home, "_round", "tasks", "t.json")), home],
        "extra": [mod._safeio_owned_root(os.path.join(lane, "feed.jsonl"), lane), lane],
        "outside": [mod._safeio_owned_root(os.path.join(ctx["dir"], "x.json")), None],
        "root itself": [mod._safeio_owned_root(pack), home],
    }
    return {"hung": False, "secs": 0, "rows": rows}


CELLS = {
    "hook_probe_fifo": lambda c: cell_hook_probe(c, True),
    "hook_probe_control": lambda c: cell_hook_probe(c, False),
    "check_file_fifo": lambda c: cell_check_file(c, True),
    "check_file_control": lambda c: cell_check_file(c, False),
    "save_tmp_link": cell_save_tmp_link,
    "save_mode_control": cell_save_mode,
    "ver_sha_fifo": lambda c: cell_ver_sha(c, c["verifier"], True),
    "ver_sha_control": lambda c: cell_ver_sha(c, c["verifier"], False),
    "ver_json_fifo": lambda c: cell_ver_json(c, True),
    "ver_json_control": lambda c: cell_ver_json(c, False),
    "ver_feed_fifo": lambda c: cell_ver_feed(c, True),
    "ver_feed_control": lambda c: cell_ver_feed(c, False),
    "ver_log_symlink": lambda c: cell_log(c, c["verifier"], "symlink"),
    "ver_log_hardlink": lambda c: cell_log(c, c["verifier"], "hardlink"),
    "ver_log_fifo": lambda c: cell_log(c, c["verifier"], "fifo"),
    "ver_log_control": lambda c: cell_log(c, c["verifier"], "control"),
    "auto_sha_fifo": lambda c: cell_ver_sha(c, c["autopilot"], True),
    "auto_sha_control": lambda c: cell_ver_sha(c, c["autopilot"], False),
    "auto_log_symlink": lambda c: cell_log(c, c["autopilot"], "symlink"),
    # FIX1
    "fx_ver_round_link": lambda c: cell_log_round_link(c, c["verifier"]),
    "fx_auto_round_link": lambda c: cell_log_round_link(c, c["autopilot"]),
    "fx_card_pack_round_link": lambda c: cell_card_link(c, "pack"),
    "fx_card_proj_round_link": lambda c: cell_card_link(c, "proj"),
    "fx_check_round_link": cell_check_link,
    "fx_ver_project_link": lambda c: cell_log_project_link(c, c["verifier"]),
    "fx_auto_project_link": lambda c: cell_log_project_link(c, c["autopilot"]),
    "fx_card_pack_link": cell_card_pack_link,
    "fx_card_root_control": cell_card_root_control,
    "fx_card_save_nt": cell_card_save_nt,
    "fx_ver_log_nt": lambda c: cell_log_nt(c, c["verifier"]),
    "fx_auto_log_nt": lambda c: cell_log_nt(c, c["autopilot"]),
    "fx_ver_adjudicate_nt": cell_ver_adjudicate_nt,
    "fx_auto_reset_nt": cell_auto_reset_nt,
    "fx_auto_bootstrap_nt": cell_auto_bootstrap_nt,
    "fx_auto_tick_arm_nt": cell_auto_tick_arm_nt,
    "fx_card_modes": cell_card_modes,
    "fx_ver_log_modes": lambda c: cell_log_modes(c, c["verifier"]),
    # FIX1-CLOSE item 2a
    "fc_auto_sha_link": lambda c: cell_fc_sha_link(c, c["autopilot"]),
    "fc_auto_json_link": cell_fc_auto_json_link,
    "fc_ver_sha_link": lambda c: cell_fc_sha_link(c, c["verifier"]),
    "fc_ver_json_link": cell_fc_ver_json_link,
    "fc_ver_feed_link": cell_fc_ver_feed_link,
    "fc_auto_owned_root": lambda c: cell_fc_owned_root(c, c["autopilot"]),
    "fc_ver_owned_root": lambda c: cell_fc_owned_root(c, c["verifier"]),
}


def child_main(name, ctx_json):
    ctx = json.loads(ctx_json)
    print("RESULT " + json.dumps(CELLS[name](ctx), sort_keys=True, default=repr))
    return 0


# ── parent side ──────────────────────────────────────────────────────────────────────────────────────────────────
fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" - " + str(detail)[:400]) if (detail and not cond) else ""))
    if not cond:
        fails.append(name)


def run_cell(root, name, ctx):
    d = os.path.join(root, "cell-" + name)
    os.makedirs(d)
    ctx = dict(ctx, dir=d)
    home = os.path.join(d, "home")
    proj = os.path.join(d, "proj")
    os.makedirs(os.path.join(proj, "_round"))
    os.makedirs(home)
    env = {"HOME": home, "PATH": "/usr/bin:/bin", "TMPDIR": d, "LANG": "en_US.UTF-8", "CYS_PROJECT_ROOT": proj,
           "CYS_AUTOPILOT_NO_SEND": "1", "CYS_SOCKET": os.path.join(d, "absent.sock")}
    try:
        p = subprocess.run([sys.executable, "-I", "-B", SELF, "--child", name, json.dumps(ctx)], cwd=d, env=env,
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                           universal_newlines=True, timeout=CHILD_LIMIT_S)
    except subprocess.TimeoutExpired:
        return {"child": "killed after %d s" % CHILD_LIMIT_S}
    for line in p.stdout.splitlines():
        if line.startswith("RESULT "):
            return json.loads(line[len("RESULT "):])
    return {"child": "rc=%d no RESULT" % p.returncode, "stderr": p.stderr[-600:]}


def fast(r):
    return r.get("hung") is False and isinstance(r.get("secs"), (int, float)) and r["secs"] < WATCHDOG_S


def main():
    if os.name == "nt" or not hasattr(os, "mkfifo"):
        print("SKIP - POSIX specimen (FIFO / symlink / hard link / SIGALRM); native Windows is not tested here")
        print("SAFEIO-S1-RESTORE-OK")
        return 0
    root = tempfile.mkdtemp(prefix="safeio-s1-restore-")
    try:
        cp = os.path.join(root, "bin-copy")      # the probe plants its FIFO next to the module: never in the real bin
        os.makedirs(cp)
        for src in (RESTORE, SAFE_IO):
            shutil.copy2(src, os.path.join(cp, os.path.basename(src)))
        same = all(hashlib.sha256(open(s, "rb").read()).digest()
                   == hashlib.sha256(open(os.path.join(cp, os.path.basename(s)), "rb").read()).digest()
                   for s in (RESTORE, SAFE_IO))
        check("S0 the restore card copy under test is byte-identical to the tree's file", same)
        ctx = {"restore": os.path.join(cp, "javis_restore_card.py"), "verifier": VERIFIER, "autopilot": AUTOPILOT}
        R = {}
        for name in sorted(CELLS):
            R[name] = run_cell(root, name, ctx)
            print("  cell %-18s %s" % (name, json.dumps(R[name], sort_keys=True)[:300]))

        r = R["hook_probe_fifo"]
        check("P1 SessionStart: a FIFO at the dir_fd probe name - hook_run returns within 3 s and prints the card",
              fast(r) and r.get("card_printed") is True, r)
        r = R["hook_probe_control"]
        check("P2 control: no FIFO - the card is printed and the probe says True on this host",
              fast(r) and r.get("card_printed") is True and r.get("dirfd") is True, r)
        r = R["check_file_fifo"]
        check("C1 check_file on a FIFO card returns within 3 s: ok False, 'card file unreadable'",
              fast(r) and r.get("ok") is False and "card file unreadable" in (r.get("warn0") or ""), r)
        r = R["check_file_control"]
        check("C2 control: a valid card gives the same check result as the old open().read(READ_CAP)",
              fast(r) and r.get("same") is True, r)
        r = R["save_tmp_link"]
        check("S1 save with a link at the old predictable temp name: the link target outside is untouched",
              fast(r) and r.get("value") == 0 and r.get("outside_unchanged") is True, r)
        check("S2 ... and the card is a regular file holding the new card (not the planted link)",
              r.get("card_is_link") is False and r.get("card_regular_with_card") is True, r)
        modes = R["save_mode_control"].get("modes") or {}
        check("S3 control: a saved card has the mode the old code gave it (0o666 minus the umask), new file and replace",
              len(modes) == 3 and all(v[0] == v[2] and v[1] == v[2] for v in modes.values()),
              dict((k, [oct(x) for x in v]) for k, v in modes.items()))
        for key, label in (("ver_sha_fifo", "V1 verifier sha256_file"), ("auto_sha_fifo", "A1 autopilot sha256_file")):
            r = R[key]
            check("%s on a FIFO returns None within 3 s" % label, fast(r) and r.get("value") is None and "raised" not in r, r)
        for key, label in (("ver_sha_control", "V2 verifier"), ("auto_sha_control", "A2 autopilot")):
            r = R[key]
            check("%s control: a regular file hashes as before; a missing file is None" % label,
                  fast(r) and r.get("same") is True and r.get("missing_none") is True, r)
        r = R["ver_json_fifo"]
        check("V3 read_json_file on a FIFO returns None within 3 s", fast(r) and r.get("value") is None and "raised" not in r, r)
        r = R["ver_json_control"]
        check("V4 control: a valid object (CRLF, U+2028) loads equal; an array and broken JSON are None",
              fast(r) and r.get("same") is True and r.get("array_none") is True and r.get("broken_none") is True, r)
        r = R["ver_feed_fifo"]
        check("V5 read_feed_records on a FIFO returns {} within 3 s", fast(r) and r.get("value") == {} and "raised" not in r, r)
        r = R["ver_feed_control"]
        check("V6 control: feed lines (CRLF, blank, junk, raw U+2028 / U+0085 / U+001C, last wins) read as open() did",
              fast(r) and r.get("same") is True, r)
        for key, label in (("ver_log_symlink", "V7 verifier log_append through a symlink"),
                           ("ver_log_hardlink", "V8 verifier log_append through a hard link"),
                           ("auto_log_symlink", "A3 autopilot log_append through a symlink")):
            r = R[key]
            check("%s: refused (OSError) and the file outside is untouched" % label,
                  fast(r) and "raised" in r and r.get("outside_unchanged") is True, r)
        r = R["ver_log_fifo"]
        check("V9 verifier log_append on a FIFO: refused (OSError) within 3 s", fast(r) and "raised" in r, r)
        r = R["ver_log_control"]
        check("V10 control: two appends give two whole JSON lines, created with 0o644 under umask 022",
              fast(r) and r.get("two_lines") is True and r.get("mode") == 0o644, r)

        # ── FIX1: linked folders (codex M1 / gemini 2(2)) ──
        for key, label in (("fx_ver_round_link", "FX-L1 verifier"), ("fx_auto_round_link", "FX-L2 autopilot")):
            r = R[key]
            check("%s log_append with <proj>/_round linked to a sibling folder: refused, the sibling stays empty" % label,
                  fast(r) and "raised" in r and r.get("sibling") == [] and r.get("cycle_log") is True, r)
        for key, label in (("fx_card_pack_round_link", "FX-L3 save with <pack>/round (CYS_PACK_DIR)"),
                           ("fx_card_proj_round_link", "FX-L4 save with <proj>/_round")):
            r = R[key]
            v = r.get("value") or {}
            check("%s linked to a sibling folder: NOT SAVED rc 1 (refused link), no traceback, the sibling stays empty"
                  % label, fast(r) and v.get("rc") == 1 and v.get("exc") is None and "NOT SAVED" in v.get("err", "")
                  and "link" in v.get("err", "") and r.get("sibling") == [], r)
        r = R["fx_check_round_link"]
        check("FX-L5 check_file of a valid card behind a linked <pack>/round: 'card file unreadable' (refused link)",
              fast(r) and r.get("ok") is False and "card file unreadable" in (r.get("warn0") or "")
              and "link" in (r.get("warn0") or ""), r)
        for key, label in (("fx_ver_project_link", "FX-L7 verifier"), ("fx_auto_project_link", "FX-L8 autopilot")):
            r = R[key]
            check("%s log_append when the project dir itself is a link: refused at the stable root, nothing written past it"
                  % label, fast(r) and "raised" in r and r.get("real_round") == [], r)
        r = R["fx_card_pack_link"]
        v = r.get("value") or {}
        check("FX-L9 save when CYS_PACK_DIR itself is a link: NOT SAVED rc 1 (refused link), nothing written past it",
              fast(r) and v.get("rc") == 1 and v.get("exc") is None and "NOT SAVED" in v.get("err", "")
              and "link" in v.get("err", "") and r.get("real_round") == [], r)
        check("FX-L9b save when CYS_PACK_DIR itself is a link: nothing appears behind the link (the link target's whole tree "
              "is the same before and after)", r.get("behind_link") == {"added": [], "removed": []}, r.get("behind_link"))
        lay = R["fx_card_root_control"].get("layouts") or {}
        check("FX-L6 control: a card in a real <pack>/round and in a real <proj>/_round is saved rc 0 and reads back",
              len(lay) == 2 and all(v.get("rc") == 0 and v.get("exc") is None and v.get("written") is True
                                    and v.get("check_same") is True for v in lay.values()), lay)

        # ── FIX1 RULING-SAFEIO-S3 B: a platform the helper calls unsupported (javis_safe_io._NT forced True) ──
        for key, label in (("fx_ver_log_nt", "FX-W1 verifier"), ("fx_auto_log_nt", "FX-W2 autopilot")):
            r = R[key]
            check("%s log_append, forced unsupported: two appends land as the accepted tip wrote them, ONE notice line"
                  % label, fast(r) and "raised" not in r and r.get("bytes_equal") is True and r.get("notices") == 1, r)
        r = R["fx_ver_adjudicate_nt"]
        v = r.get("value") or {}
        check("FX-W3 verifier adjudicate --apply, forced unsupported: the reply goes out and is recorded, one notice, no "
              "traceback", fast(r) and v.get("rc") == r.get("gate") and v.get("exc") is None
              and "reply" in (r.get("delivered") or []) and r.get("records") == ["verify"] and r.get("notices") == 1, r)
        r = R["fx_auto_reset_nt"]
        v = r.get("value") or {}
        check("FX-W4 autopilot reset, forced unsupported: rc 0, the lease cleared and the reason recorded, one notice",
              fast(r) and v.get("rc") == 0 and v.get("exc") is None and r.get("lease_cleared") is True
              and r.get("records") == ["reset"] and r.get("notices") == 1, r)
        r = R["fx_auto_bootstrap_nt"]
        check("FX-W5 autopilot bootstrap-verifier, forced unsupported: the pane is started and the attempt recorded (the "
              "back-off can count it), one notice", fast(r) and r.get("value") == 0 and r.get("started") == 1
              and r.get("records") == ["bootstrap"] and r.get("notices") == 1, r)
        r = R["fx_auto_tick_arm_nt"]
        check("FX-W6 autopilot tick (live, gates pass), forced unsupported: armed, the executor spawned, 'armed' recorded, "
              "one notice", fast(r) and r.get("value") == 0 and r.get("spawned") == 1 and r.get("lease") is True
              and r.get("records") == ["armed"] and r.get("notices") == 1, r)
        r = R["fx_card_save_nt"]
        check("FX-W7 card save, forced unsupported: rc 0 with the accepted tip's bytes, a second save rc 0, ONE notice in "
              "the process, no temp left", fast(r) and r.get("value") == 0 and r.get("bytes_equal") is True
              and r.get("second_rc") == 0 and r.get("second_exc") is None and r.get("notices") == 1
              # the per-card save lock '.<card name>.lock' stays beside the card: the one extra name allowed
              and [f for f in (r.get("files") or []) if f != ".WORKER_3_TODO.md.lock"] == ["WORKER_3_TODO.md"], r)
        check("FX-W8 ... and with no dir_fd the printer shows the new card with LATER WORK NOT CHECKED once (RULING-S1-"
              "RESTORE-WINDOWS)", r.get("hook_new_card") is True and r.get("hook_ruled_line") == 1, r)
        posix = dict((k, R[k]) for k in ("ver_log_symlink", "ver_log_hardlink", "ver_log_fifo", "auto_log_symlink",
                                         "fx_ver_round_link", "fx_auto_round_link", "fx_ver_project_link",
                                         "fx_auto_project_link"))
        cards = dict((k, (R[k].get("value") or {}).get("err", "")) for k in ("fx_card_pack_round_link",
                                                                            "fx_card_proj_round_link", "fx_card_pack_link"))
        check("FX-B1 a refusal on this POSIX host is never retried raw: every planted link / hard link / FIFO / linked "
              "folder cell above refused with NO notice line", all("raised" in r and r.get("notices") == 0
                                                                   for r in posix.values())
              and all(NOTICE not in e and "NOT SAVED" in e for e in cards.values()),
              dict((k, (r.get("raised", "")[:30], r.get("notices"))) for k, r in posix.items()))

        # ── FIX1: modes (ticket S6) - accepted writer vs patched writer ──
        rows = R["fx_card_modes"].get("rows") or {}
        new = dict((k, v) for k, v in rows.items() if k.endswith("new"))
        old = dict((k, v) for k, v in rows.items() if not k.endswith("new"))
        shown = dict((k, [oct(x) if isinstance(x, int) else x for x in v]) for k, v in rows.items())
        print("  card modes [accepted, patched, existing, 0o666 & ~umask]: %s" % json.dumps(shown, sort_keys=True))
        check("FX-M1 a new card: the patched save gives the accepted mode (0o666 minus the umask) under umask 077 and 022",
              len(new) == 2 and all(v[0] == v[1] == v[3] for v in new.values()), shown)
        check("FX-M2 an existing card keeps its own mode (0600 / 0644) under umask 077 and 022 (ticket S6: never widened)",
              len(old) == 4 and all(v[1] == v[2] for v in old.values()), shown)
        lrows = R["fx_ver_log_modes"].get("rows") or {}
        lshown = dict((k, [oct(x) for x in v]) for k, v in lrows.items())
        print("  log modes [accepted, patched]: %s" % json.dumps(lshown, sort_keys=True))
        check("FX-M3 log_append: the patched append gives the accepted os.open(0o644) mode, new and existing, 077 and 022",
              len(lrows) == 6 and all(v[0] == v[1] for v in lrows.values()), lshown)

        # ── FIX1-CLOSE item 2a: the 7-site census - reads under a pack / project / lane-state root pass owned_dir ──
        for key, label in (("fc_auto_sha_link", "FC-1 autopilot sha256_file (site 1)"),
                           ("fc_ver_sha_link", "FC-3 verifier sha256_file (site 3)")):
            r = R[key]
            check("%s of a gate file behind a linked <pack>/round: None (refused), never the outside hash; a real round "
                  "hashes as before" % label, fast(r) and r.get("value_none") is True and r.get("outside_hash") is False
                  and r.get("control_same") is True, r)
        for key, label in (("fc_auto_json_link", "FC-2 autopilot read_json_file behind a linked <proj>/_round/tasks (site 2)"),
                           ("fc_ver_json_link", "FC-4 verifier read_json_file behind a linked STATE_DIR/baselines (site 4)")):
            r = R[key]
            check("%s: None (refused), never the outside object; the control file loads as before" % label,
                  fast(r) and r.get("value_none") is True and r.get("outside_obj") is False
                  and r.get("control_same") is True, r)
        r = R["fc_ver_feed_link"]
        check("FC-5 verifier read_feed_records with the lane state dir a link (site 5): {} (refused), never the outside "
              "rows; a real state dir reads as before", fast(r) and r.get("value_empty") is True
              and r.get("outside_rows") is False and r.get("control_same") is True, r)
        for key, label in (("fc_auto_owned_root", "FC-R1 autopilot"), ("fc_ver_owned_root", "FC-R2 verifier")):
            rows = R[key].get("rows") or {}
            check("%s _safeio_owned_root: the deepest root (pack / state / project / extra), None outside, $HOME for "
                  "the pack dir itself" % label, len(rows) == 6 and all(v[0] == v[1] for v in rows.values()), R[key])
    finally:
        shutil.rmtree(root, ignore_errors=True)
    if fails:
        print("FAILED %d: %s" % (len(fails), "; ".join(fails)))
        return 1
    print("SAFEIO-S1-RESTORE-OK")
    return 0


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--child":
        sys.exit(child_main(sys.argv[2], sys.argv[3]))
    sys.exit(main())
