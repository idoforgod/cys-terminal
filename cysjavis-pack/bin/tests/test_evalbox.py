#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_evalbox.py - S1-SMARTWORK item 1: javis_evalbox.py keeps the books of failed-task eval cases.

Lesson (primary): "It's literally a folder of prompts with expected and judged results. I run it against every model."
(Tobi Lutke, Acquired, 2025-09-18). The tool keeps books only - it calls no model and opens no network.

Pinned:
  E1  add / list / show / record / due round trip; the store is <HOME>/.cys/state/evalbox
  E2  a --root outside ~/.cys/state (inside a pack, under Desktop) is refused and nothing is created there
  E3  add never overwrites: an existing id is refused and the old bytes stay
  E4  TWO WRITERS: two processes record into one case at once - every row of both survives, each exactly once;
      two processes add the same id at once - exactly one wins, the case is whole
  E5  the lock is honoured: while another holder has the lock, record gives up (rc 1) and writes nothing
  E6  EMPTIED FILES: an empty task/expect/evidence file is refused; a case whose task.md was emptied after add is
      listed DAMAGED (never as a good case), due names it, record refuses it
  E7  due = cases with no record for that model id; a record for another model does not count
  E8  bad ids (path climbing) are refused; the source imports no network or process module

    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_evalbox.py
Live-untouched: every case runs with a scratch HOME (and USERPROFILE, for Windows).
"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.normpath(os.path.join(SELF, ".."))
TOOL = os.environ.get("EVALBOX_UNDER_TEST") or os.path.join(BIN, "javis_evalbox.py")
LOCK_NAME = ".evalbox.lock"


def _can_symlink():                    # Windows: os.symlink needs a right that not every account has
    d = tempfile.mkdtemp(prefix="evalbox-probe-")
    try:
        os.symlink(os.path.join(d, "t"), os.path.join(d, "l"))
        return True
    except (OSError, NotImplementedError, AttributeError):
        return False
    finally:
        shutil.rmtree(d)


CAN_SYMLINK = _can_symlink()


def _load_lock():
    spec = importlib.util.spec_from_file_location("evalbox_test_lock", os.path.join(BIN, "javis_lock.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# FIX 2: runs the tool unchanged in a child and swaps a store entry at one moment (codex r2 witnesses): the staging
# folder right after it is made / right before its second file is created; foreign entries inside the staging folder
# right before case.json is created; the lock file after evalbox's check and before the lock is held (the path opened
# a second time, or the OS lock about to be taken - whichever comes first). stderr ends with "SWAPPED <what>".
SWAP_CHILD = r'''
import json, os, runpy, sys
cfg = json.loads(sys.argv[1])
root, outside, when = cfg["root"], cfg["outside"], cfg["when"]
fired, lock_opens = [], []
real_open = os.open
case_dir_opens, task_opens = [], []


def swap(name):
    p = os.path.join(root, name)
    os.rename(p, p + "-held")
    os.symlink(outside, p)
    fired.append(name)


def staging():
    return [n for n in os.listdir(root) if n.startswith(".adding-") and not n.endswith("-held")][0]


def case_dir():
    return os.path.join(root, cfg.get("cid", "c2"))


def stand_in_under_the_id():                # FIX 3 pins: the folder add made moves aside (kept), the stand-in takes the id
    real_rename(case_dir(), outside + "-made-held")       # real_rename: the harness's move is not the tool's
    real_rename(outside, case_dir())


def open_(path, flags, mode=0o777, *, dir_fd=None):
    base = os.path.basename(path)
    if not fired and when == "lock-checked" and base == ".evalbox.lock":
        lock_opens.append(path)
        if len(lock_opens) == 2:
            swap(base)
    if not fired and when == "folder-open" and base == cfg.get("cid") and flags & os.O_DIRECTORY:
        stand_in_under_the_id()            # p1: a FILLED folder under the id before add opens the folder it made
        fired.append("folder-open")
    # FIX 4 (codex r4 SW-R4-M1): after the case was validated, the checked folder moves aside (kept) and a FILLED
    # stand-in takes the id - at codex's moment (the third open of the case folder by name: scan, case_state, then the
    # reopen) or, when the tool no longer reopens it, right before record's append / show's second read of task.md.
    if base == cfg.get("cid") and flags & os.O_DIRECTORY:
        case_dir_opens.append(path)
    if base == "task.md":
        task_opens.append(path)
    if not fired and when in ("record-reopen", "show-reopen") and (
            (base == cfg.get("cid") and flags & os.O_DIRECTORY and len(case_dir_opens) == 3)
            or (when == "record-reopen" and base == "runs.jsonl" and flags & os.O_APPEND)
            or (when == "show-reopen" and base == "task.md" and len(task_opens) == 2)):
        real_rename(case_dir(), case_dir() + "-held")
        real_rename(outside, case_dir())
        fired.append(when)
    if not fired and when == "record-append" and base == "runs.jsonl" and flags & os.O_APPEND:
        real_rename(case_dir(), case_dir() + "-held")    # p3: the checked case folder aside, a link to outside under the id
        os.symlink(outside, case_dir())
        fired.append("record-append")
    return real_open(path, flags, mode, dir_fd=dir_fd)


os.open = open_
if real_open in os.supports_dir_fd and not cfg.get("nodirfd"):
    os.supports_dir_fd.add(open_)          # the wrapper passes dir_fd through: the tool's own check stays true
if cfg.get("nodirfd"):                     # FIX 3: force the Windows branch (no folder handles) on POSIX - tests only
    os.supports_dir_fd.discard(real_open)
if when in ("final-identity", "root-before-final"):   # p2 / FIX 4 q3: right before add's identity check (fstatat of the id)
    real_stat = os.stat

    def stat_(path, *, dir_fd=None, follow_symlinks=True):
        if not fired and dir_fd is not None and not follow_symlinks and os.path.basename(str(path)) == cfg.get("cid"):
            if when == "final-identity":
                stand_in_under_the_id()
            else:                          # codex r4 SW-R4-M2: the STORE ROOT moves aside, a filled stand-in store takes its name
                real_rename(root, outside + "-store-held")
                real_rename(outside, root)
            fired.append(when)
        return real_stat(path, dir_fd=dir_fd, follow_symlinks=follow_symlinks)
    os.stat = stat_
    if real_stat in os.supports_dir_fd:
        os.supports_dir_fd.add(stat_)      # the tool's own handle check stays true
    if real_stat in os.supports_follow_symlinks:
        os.supports_follow_symlinks.add(stat_)
# FIX 5 (codex r5 SW-R5-M1): ONE ordinary rename of <root>/<id> to <id>-held while the command runs, after it wrote the
# case (cfg "ready": the file whose presence in the case folder means the write is done - case.json for add, runs.jsonl
# for record): "case-before-root" right before the tool's lstat of the store root path (codex's pause point);
# "case-after-id" right after the tool's no-follow fstatat of the id below the store handle returned.
ROOT_NAMES = (root, os.path.realpath(root))


def case_ready():
    return os.path.isfile(os.path.join(case_dir(), cfg.get("ready", "case.json")))


if when == "case-before-root":
    real_lstat = os.lstat

    def lstat_(path, *, dir_fd=None):
        if not fired and dir_fd is None and str(path) in ROOT_NAMES and case_ready():
            real_rename(case_dir(), case_dir() + "-held")
            fired.append(when)
        return real_lstat(path, dir_fd=dir_fd)
    os.lstat = lstat_
if when == "case-after-id":
    real_stat5 = os.stat

    def stat5(path, *, dir_fd=None, follow_symlinks=True):
        r = real_stat5(path, dir_fd=dir_fd, follow_symlinks=follow_symlinks)
        if (not fired and dir_fd is not None and not follow_symlinks and os.path.basename(str(path)) == cfg.get("cid")
                and case_ready()):
            real_rename(case_dir(), case_dir() + "-held")
            fired.append(when)
        return r
    os.stat = stat5
    if real_stat5 in os.supports_dir_fd:
        os.supports_dir_fd.add(stat5)      # the tool's own handle check stays true
    if real_stat5 in os.supports_follow_symlinks:
        os.supports_follow_symlinks.add(stat5)
if cfg.get("limit"):                       # a real file-size limit: writes past it store short (codex 15/16, r3)
    import resource, signal
    resource.setrlimit(resource.RLIMIT_FSIZE, (cfg["limit"], cfg["limit"]))
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
# FIX 3: every remove / rename the tool makes is recorded; codex's r3 interleavings happen right before the first one.
removes = []
real_unlink, real_rename = os.unlink, os.rename


def staging_path():
    return os.path.join(root, staging())


def unlink(path, *, dir_fd=None):
    removes.append("unlink " + os.path.basename(str(path)))
    if not fired and when == "cleanup-concurrent-rename":     # r3: identity checked, then another file under the name
        st = staging_path()
        real_rename(os.path.join(st, "task.md"), os.path.join(outside, "created-task-held.md"))
        real_rename(os.path.join(outside, "fixture-task.md"), os.path.join(st, "task.md"))
        fired.append("cleanup")
    return real_unlink(path, dir_fd=dir_fd)


def rename(src, dst, *a, **k):
    removes.append("rename " + os.path.basename(str(src)))
    if not fired and when == "publication-concurrent-rename":  # r3: folder checked, then a stand-in under the name
        real_rename(src, str(src) + "-held")
        real_rename(outside, src)
        fired.append("publication")
    return real_rename(src, dst, *a, **k)


def counted(fn, label):
    def w(*a, **k):
        removes.append(label)
        return fn(*a, **k)
    return w


os.unlink, os.rename = unlink, rename
if real_unlink in os.supports_dir_fd and not cfg.get("nodirfd"):
    os.supports_dir_fd.add(unlink)         # passes dir_fd through: the tool's own handle check stays true
os.remove, os.rmdir, os.replace = counted(os.remove, "remove"), counted(os.rmdir, "rmdir"), counted(os.replace, "replace")
if when == "lock-checked":
    import fcntl
    real_flock = fcntl.flock

    def flock(fd, op):
        if not fired:
            swap(".evalbox.lock")
        return real_flock(fd, op)
    fcntl.flock = flock
sys.argv = [cfg["tool"]] + cfg["args"]
try:
    runpy.run_path(cfg["tool"], run_name="__main__")
finally:
    sys.stdout.flush()
    sys.stderr.write("REMOVE-RENAME-CALLS %d %s\n" % (len(removes), ",".join(removes)))
    sys.stderr.write("SWAPPED %s\n" % ",".join(fired))
'''


class Box(object):
    def __init__(self):
        self.tmp = tempfile.mkdtemp(prefix="evalbox-")
        self.home = os.path.join(self.tmp, "home")
        os.makedirs(self.home)
        self.root = os.path.join(self.home, ".cys", "state", "evalbox")
        self.env = dict(os.environ)
        for k in ("EVALBOX_ROOT", "CYS_ROLE", "CYS_SURFACE_ID"):
            self.env.pop(k, None)
        self.env["HOME"] = self.home
        self.env["USERPROFILE"] = self.home

    def run(self, *args, timeout=60):
        p = subprocess.run([sys.executable, "-I", "-B", TOOL] + list(args), env=self.env,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

    def popen(self, *args):
        return subprocess.Popen([sys.executable, "-I", "-B", TOOL] + list(args), env=self.env,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def file(self, name, text):
        p = os.path.join(self.tmp, name)
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        return p

    def add(self, cid, task="summarise the incident log", expect="three causes, each with its line"):
        return self.run("add", "--id", cid, "--task-file", self.file(cid + "-task.md", task),
                        "--expect-file", self.file(cid + "-expect.md", expect),
                        "--judge", "all three causes named", "--failed-on", "model-a")

    def runs_path(self, cid):
        return os.path.join(self.root, cid, "runs.jsonl")

    def close(self):
        shutil.rmtree(self.tmp, ignore_errors=True)


class EvalboxTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(os.path.isfile(TOOL), "tool under test missing: %s" % TOOL)
        self.b = Box()

    def tearDown(self):
        self.b.close()

    def test_e1_round_trip_and_store(self):
        rc, out, err = self.b.add("c1")
        self.assertEqual(rc, 0, out + err)
        self.assertTrue(os.path.isfile(os.path.join(self.b.root, "c1", "case.json")), out)
        rc, out, _ = self.b.run("list")
        self.assertEqual(rc, 0, out)
        self.assertIn("cases 1", out)
        self.assertIn("c1", out)
        rc, out, _ = self.b.run("show", "c1")
        self.assertEqual(rc, 0, out)
        self.assertIn("summarise the incident log", out)
        self.assertIn("three causes, each with its line", out)
        self.assertIn("all three causes named", out)
        rc, out, _ = self.b.run("record", "c1", "--model", "model-b", "--verdict", "pass")
        self.assertEqual(rc, 0, out)
        rows = [json.loads(x) for x in open(self.b.runs_path("c1"), encoding="utf-8").read().splitlines()]
        self.assertEqual(len(rows), 1)
        self.assertEqual((rows[0]["model"], rows[0]["verdict"]), ("model-b", "pass"))
        self.assertRegex(rows[0]["at"], r"^\d{4}-\d{2}-\d{2}")

    def test_e2_root_outside_state_refused(self):
        for bad in (os.path.join(self.b.tmp, "pack", "round", "evalbox"),
                    os.path.join(self.b.home, "Desktop", "evalbox"),
                    os.path.join(self.b.home, ".cys", "state-other")):
            rc, out, err = self.b.run("--root", bad, "list")
            self.assertEqual(rc, 1, (bad, out, err))
            self.assertIn("REFUSED", out + err)
            self.assertFalse(os.path.exists(bad), bad)
        inside = os.path.join(self.b.home, ".cys", "state", "evalbox-team")
        rc, out, err = self.b.run("--root", inside, "add", "--id", "c2",
                                  "--task-file", self.b.file("t.md", "t"), "--expect-file", self.b.file("e.md", "e"),
                                  "--judge", "j", "--failed-on", "m")
        self.assertEqual(rc, 0, out + err)
        self.assertTrue(os.path.isfile(os.path.join(inside, "c2", "case.json")))

    def test_e3_add_never_overwrites(self):
        self.assertEqual(self.b.add("c1")[0], 0)
        before = open(os.path.join(self.b.root, "c1", "task.md"), "rb").read()
        rc, out, err = self.b.add("c1", task="a different task")
        self.assertEqual(rc, 1, out + err)
        self.assertIn("REFUSED: case exists", out + err)
        self.assertEqual(open(os.path.join(self.b.root, "c1", "task.md"), "rb").read(), before)

    def test_e4_two_writers_lose_nothing(self):
        self.assertEqual(self.b.add("c1")[0], 0)
        n = 30
        script = self.b.file("writer.py",
                             "import subprocess,sys\n"
                             "tool,tag,n=sys.argv[1],sys.argv[2],int(sys.argv[3])\n"
                             "for i in range(n):\n"
                             "    r=subprocess.run([sys.executable,'-I','-B',tool,'record','c1','--model','m-%s'%tag,"
                             "'--verdict','fail','--note','%s-%d'%(tag,i)])\n"
                             "    if r.returncode: sys.exit(r.returncode)\n")
        procs = [subprocess.Popen([sys.executable, "-I", "-B", script, TOOL, tag, str(n)], env=self.b.env,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) for tag in ("A", "B")]
        for p in procs:
            out, err = p.communicate(timeout=300)
            self.assertEqual(p.returncode, 0, (out[-400:], err[-400:]))
        lines = open(self.b.runs_path("c1"), encoding="utf-8").read().splitlines()
        notes = sorted(json.loads(x)["note"] for x in lines)
        want = sorted(["%s-%d" % (t, i) for t in ("A", "B") for i in range(n)])
        self.assertEqual(notes, want)
        # same id added by two processes at once: exactly one wins, and the winner's case is whole
        procs = [self.b.popen("add", "--id", "race", "--task-file", self.b.file("rt%d.md" % k, "task %d" % k),
                              "--expect-file", self.b.file("re%d.md" % k, "expect %d" % k),
                              "--judge", "j", "--failed-on", "m") for k in (1, 2)]
        rcs = []
        for p in procs:
            p.communicate(timeout=60)
            rcs.append(p.returncode)
        self.assertEqual(sorted(rcs), [0, 1])
        d = os.path.join(self.b.root, "race")
        task = open(os.path.join(d, "task.md"), encoding="utf-8").read()
        expect = open(os.path.join(d, "expect.md"), encoding="utf-8").read()
        self.assertEqual(task[-1], expect[-1], "task and expect come from different writers")
        self.assertEqual(sorted(os.listdir(self.b.root)), sorted([LOCK_NAME, "c1", "race"]))

    def test_e5_lock_is_honoured(self):
        self.assertEqual(self.b.add("c1")[0], 0)
        lk = _load_lock().FileLock(os.path.join(self.b.root, LOCK_NAME), owner="test")
        self.assertEqual(lk.acquire(), "acquired")
        try:
            rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass", "--lock-timeout", "0.5")
            self.assertEqual(rc, 1, out + err)
            self.assertIn("LOCKED", out + err)
            self.assertFalse(os.path.exists(self.b.runs_path("c1")))
        finally:
            lk.release()
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass", "--lock-timeout", "0.5")
        self.assertEqual(rc, 0, out + err)

    def test_e6_emptied_files_are_never_good(self):
        rc, out, err = self.b.add("c0", task="")
        self.assertEqual(rc, 1, out + err)
        self.assertFalse(os.path.exists(os.path.join(self.b.root, "c0")))
        self.assertEqual(self.b.add("c1")[0], 0)
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass",
                                  "--evidence", self.b.file("ev.txt", ""))
        self.assertEqual(rc, 1, out + err)
        self.assertFalse(os.path.exists(self.b.runs_path("c1")))
        open(os.path.join(self.b.root, "c1", "task.md"), "w").close()   # someone empties the task after add
        rc, out, _ = self.b.run("list")
        self.assertIn("DAMAGED", out)
        self.assertEqual(rc, 1, out)
        rc, out, _ = self.b.run("due", "--model", "m")
        self.assertIn("DAMAGED", out)
        self.assertIn("c1", out)
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        self.assertIn("DAMAGED", out + err)
        self.assertFalse(os.path.exists(self.b.runs_path("c1")))
        # a NON-empty change after add is caught by the sealed sha256, not only an emptied file
        self.assertEqual(self.b.add("c2")[0], 0)
        with open(os.path.join(self.b.root, "c2", "expect.md"), "a", encoding="utf-8") as f:
            f.write(" (edited later)")
        rc, out, _ = self.b.run("show", "c2")
        self.assertEqual(rc, 1, out)
        self.assertIn("DAMAGED: expect.md changed after add", out)

    def test_e7_due_per_model(self):
        for c in ("c1", "c2"):
            self.assertEqual(self.b.add(c)[0], 0)
        self.assertEqual(self.b.run("record", "c1", "--model", "new-model", "--verdict", "fail")[0], 0)
        self.assertEqual(self.b.run("record", "c2", "--model", "other", "--verdict", "pass")[0], 0)
        rc, out, _ = self.b.run("due", "--model", "new-model")
        self.assertEqual(rc, 0, out)
        self.assertIn("due for model new-model: 1 of 2", out)
        self.assertRegex(out, r"(?m)^\s+c2\s*$")
        self.assertNotRegex(out, r"(?m)^\s+c1\s*$")

    def test_e8_bad_ids_and_no_network(self):
        t, e = self.b.file("t.md", "task"), self.b.file("e.md", "expect")
        for bad in ("../x", "a/b", "", ".hidden", "x" * 80):
            rc, out, err = self.b.run("add", "--id", bad, "--task-file", t, "--expect-file", e,
                                      "--judge", "j", "--failed-on", "m")
            self.assertEqual(rc, 1, (bad, out, err))
        self.assertFalse(os.path.exists(os.path.join(self.b.home, ".cys", "state", "x")))
        src = open(TOOL, encoding="utf-8").read()
        self.assertIsNone(re.search(r"(?m)^\s*(import|from)\s+(socket|urllib|http|subprocess|ssl)\b", src))


    # ---- FIX 1: reviewer-codex r1 witnesses (round/_reviews/S1-SMARTWORK-r1-codex.json), each must now refuse ----
    def outside(self, name):
        d = os.path.join(self.b.home, "Desktop", name)
        os.makedirs(d)
        return d

    def files_below(self, d):
        return sorted(os.path.relpath(os.path.join(w, n), d) for w, _, ns in os.walk(d) for n in ns)

    @unittest.skipUnless(CAN_SYMLINK, "this account cannot create a symbolic link")
    def test_f1_default_root_link_refused(self):
        """M1 (codex 11-default-root-symlink): ~/.cys/state/evalbox is a link to a Desktop folder - add and record
        refuse and nothing is written there, exactly as for an explicit --root."""
        out_dir = self.outside("forbidden-evalbox")
        os.makedirs(os.path.dirname(self.b.root))
        os.symlink(out_dir, self.b.root)
        rc, out, err = self.b.add("c1")
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("ADDED", out)
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        self.assertEqual(self.files_below(out_dir), [])

    @unittest.skipUnless(CAN_SYMLINK, "this account cannot create a symbolic link")
    def test_f2_case_folder_link_refused(self):
        """M2 (codex 12-case-directory-symlink): a case folder that is a link to outside - record writes nothing there
        and show reads nothing from there."""
        self.assertEqual(self.b.add("c1")[0], 0)
        private = os.path.join(self.b.home, "Desktop", "private-case")
        os.makedirs(os.path.dirname(private))
        os.rename(os.path.join(self.b.root, "c1"), private)
        os.symlink(private, os.path.join(self.b.root, "c1"))
        before = self.files_below(private)
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        self.assertEqual(self.files_below(private), before)
        rc, out, err = self.b.run("show", "c1")
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("summarise the incident log", out)

    @unittest.skipUnless(CAN_SYMLINK, "this account cannot create a symbolic link")
    def test_f2_runs_file_link_refused(self):
        """M2 (codex 13-runs-symlink): runs.jsonl that is a link to an outside file - record appends nothing to it,
        show and due read nothing from it."""
        self.assertEqual(self.b.add("c1")[0], 0)
        outside = os.path.join(self.outside("records"), "private-records.jsonl")
        sentinel = '{"at": "x", "model": "SECRET-OUTSIDE", "verdict": "pass"}\n'
        with open(outside, "w", encoding="utf-8") as f:
            f.write(sentinel)
        os.symlink(outside, self.b.runs_path("c1"))
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        with open(outside, encoding="utf-8") as f:
            self.assertEqual(f.read(), sentinel)
        rc, out, err = self.b.run("show", "c1")
        self.assertNotIn("SECRET-OUTSIDE", out)
        rc, out, err = self.b.run("due", "--model", "SECRET-OUTSIDE")
        self.assertEqual(rc, 1, out + err)                   # the case is named DAMAGED, its linked rows are not counted
        self.assertIn("DAMAGED", out)

    @unittest.skipUnless(CAN_SYMLINK, "this account cannot create a symbolic link")
    def test_f3_lock_link_never_opened(self):
        """M3 (codex 14-lock-symlink): .evalbox.lock that is a link to an owner-rules file - record refuses and the linked
        file stays byte-identical. FIX 3: add takes no lock, so it never opens the link (ADDED; the link is left as is)."""
        self.assertEqual(self.b.add("c1")[0], 0)
        rules = os.path.join(self.outside("rules"), "owner-rules.txt")
        sentinel = "OWNER RULE: never rewrite this line.\n"
        with open(rules, "w", encoding="utf-8") as f:
            f.write(sentinel)
        lock = os.path.join(self.b.root, LOCK_NAME)
        if os.path.lexists(lock):
            os.remove(lock)
        os.symlink(rules, lock)
        rc, out, err = self.b.add("c2")
        self.assertEqual(rc, 0, out + err)
        rc2, out2, err2 = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc2, 1, out2 + err2)
        with open(rules, encoding="utf-8") as f:
            self.assertEqual(f.read(), sentinel)
        self.assertTrue(os.path.islink(lock))

    def test_f3_lock_hard_link_never_emptied(self):
        """M3, same class: .evalbox.lock that is a second NAME (hard link) of an owner-rules file in the store's volume -
        record refuses and the rules file stays byte-identical (FIX 3: add takes no lock and does not touch it)."""
        self.assertEqual(self.b.add("c1")[0], 0)
        rules = os.path.join(self.outside("rules2"), "owner-rules.txt")
        sentinel = "OWNER RULE: never rewrite this line.\n"
        with open(rules, "w", encoding="utf-8") as f:
            f.write(sentinel)
        lock = os.path.join(self.b.root, LOCK_NAME)
        if os.path.lexists(lock):
            os.remove(lock)
        os.link(rules, lock)
        rc, out, err = self.b.run("record", "c1", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        self.assertEqual(self.b.add("c2")[0], 0)
        with open(rules, encoding="utf-8") as f:
            self.assertEqual(f.read(), sentinel)

    def run_limited(self, limit, *args):
        """The tool in a child whose files may not grow past `limit` bytes (real RLIMIT_FSIZE, as codex's 15/16):
        a write past it stores fewer bytes than given (CPython ignores SIGXFSZ, so the call returns short / EFBIG)."""
        import resource

        def lim():
            resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limit))
        p = subprocess.run([sys.executable, "-I", "-B", TOOL] + list(args), env=self.b.env, preexec_fn=lim,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

    @unittest.skipIf(os.name != "posix", "RLIMIT_FSIZE is POSIX only")
    def test_f4_short_write_add_is_a_failure(self):
        """M4 (codex 15-short-write-add) under FIX 3: a task file stored short is a failure, never ADDED; nothing is removed -
        the incomplete folder stays at the final place, is named in the REFUSED line, and list names it INCOMPLETE."""
        t = self.b.file("big-task.md", "t" * 2064 + "\n")
        e = self.b.file("big-expect.md", "expect\n")
        rc, out, err = self.run_limited(1024, "add", "--id", "c1", "--task-file", t, "--expect-file", e,
                                        "--judge", "j", "--failed-on", "m")
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("ADDED", out)
        d = os.path.join(self.b.root, "c1")
        self.assertTrue(os.path.isdir(d), "no incomplete folder at the final place: %s" % out)
        self.assertFalse(os.path.lexists(os.path.join(d, "case.json")))
        self.assertIn(d, out, "the incomplete folder is not named")
        self.assertIn("INCOMPLETE c1", self.b.run("list")[1])

    @unittest.skipIf(os.name != "posix", "RLIMIT_FSIZE is POSIX only")
    def test_f4_short_write_record_is_a_failure(self):
        """M4 (codex 16-short-write-record): a record stored short is a failure, never RECORDED; the earlier record
        stays whole and the case stays due for the model whose record failed."""
        self.assertEqual(self.b.add("c1")[0], 0)
        self.assertEqual(self.b.run("record", "c1", "--model", "prior", "--verdict", "pass")[0], 0)
        with open(self.b.runs_path("c1"), "rb") as f:
            prior = f.read()
        rc, out, err = self.run_limited(1024, "record", "c1", "--model", "big", "--verdict", "fail", "--note", "n" * 2064)
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("RECORDED", out)
        with open(self.b.runs_path("c1"), "rb") as f:
            self.assertTrue(f.read().startswith(prior))
        rc, out, err = self.b.run("due", "--model", "big")
        self.assertIn("due for model big: 1 of 1", out)

    def test_f5_incomplete_record_does_not_count(self):
        """M5 (codex, runs.jsonl holding only {"model": "new-model"}): a record counts only with model, verdict and
        date - the case stays due for that model and list does not count the row; its bytes are kept."""
        self.assertEqual(self.b.add("c1")[0], 0)
        rows = ['{"model": "new-model"}', '{"at": "2026-11-22 10:00:00 +0900", "model": "odd-model", "verdict": "maybe"}']
        with open(self.b.runs_path("c1"), "w", encoding="utf-8") as f:
            f.write("\n".join(rows) + "\n")
        for model in ("new-model", "odd-model"):
            rc, out, err = self.b.run("due", "--model", model)
            self.assertIn("due for model %s: 1 of 1" % model, out, out + err)
        rc, out, err = self.b.run("list")
        self.assertIn("runs=0", out, out)
        with open(self.b.runs_path("c1"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "\n".join(rows) + "\n")
        # control: a complete record still counts
        self.assertEqual(self.b.run("record", "c1", "--model", "new-model", "--verdict", "pass")[0], 0)
        rc, out, err = self.b.run("due", "--model", "new-model")
        self.assertIn("due for model new-model: 0 of 1", out, out + err)

    def test_f5_record_without_date_does_not_count(self):
        """M5 pin (R1 mutant E15 survived): model and verdict but no date - not a record; the case stays due."""
        self.assertEqual(self.b.add("c1")[0], 0)
        with open(self.b.runs_path("c1"), "w", encoding="utf-8") as f:
            f.write('{"model": "dateless-model", "verdict": "pass"}\n')
        rc, out, err = self.b.run("due", "--model", "dateless-model")
        self.assertIn("due for model dateless-model: 1 of 1", out, out + err)

    # ---- FIX 2: reviewer-codex r2 witnesses (round/_reviews/S1-SMARTWORK-r2-codex.json) ----
    def swapped_argv(self, when, outside, args, extra):
        child = self.b.file("swap_child.py", SWAP_CHILD)
        cfg = dict({"tool": TOOL, "root": self.b.root, "outside": outside, "when": when, "args": list(args)}, **extra)
        return [sys.executable, "-I", "-B", child, json.dumps(cfg)]

    def run_swapped(self, when, outside, *args, **extra):
        p = subprocess.run(self.swapped_argv(when, outside, args, extra), env=self.b.env,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

    def add_args(self, cid):
        return ["add", "--id", cid, "--task-file", self.b.file(cid + "-task.md", "the task of %s\n" % cid),
                "--expect-file", self.b.file(cid + "-expect.md", "the expect of %s\n" % cid),
                "--judge", "j", "--failed-on", "m"]

    def read(self, p):
        try:
            with open(p, encoding="utf-8") as f:
                return f.read()
        except FileNotFoundError:
            return None

    @unittest.skipIf(os.name != "posix", "links and fcntl: POSIX")
    def test_g4_lock_swapped_after_the_check_is_never_written(self):
        """M3 residual (codex lock-swap-after-safe-check): after evalbox's check and before the lock is held, the lock
        path is swapped for a link to an owner-rules file - add refuses (the swap is noticed, nothing is written), the
        rules file stays byte-identical and the link is left as it is."""
        self.assertEqual(self.b.add("c1")[0], 0)
        rules = os.path.join(self.outside("rules3"), "owner-rules.txt")
        sentinel = "OWNER RULE SENTINEL: MUST SURVIVE\n"
        with open(rules, "w", encoding="utf-8") as f:
            f.write(sentinel)
        rc, out, err = self.run_swapped("lock-checked", rules, "record", "c1", "--model", "m", "--verdict", "pass")
        self.assertIn("SWAPPED .evalbox.lock", err)
        self.assertEqual(self.read(rules), sentinel, "the owner-rules file behind the swapped lock path was written")
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("RECORDED", out)                    # FIX 3: add takes no lock; record keeps it
        self.assertFalse(os.path.lexists(self.b.runs_path("c1")))
        self.assertTrue(os.path.islink(os.path.join(self.b.root, LOCK_NAME)))

    # ---- FIX 3: reviewer-codex r3 (round/_reviews/S1-SMARTWORK-r3-codex.json) + ADDENDUM-3 rules 1-5 ----
    def removes(self, err):
        m = re.search(r"REMOVE-RENAME-CALLS (\d+) ?(.*)", err)
        return (int(m.group(1)), m.group(2)) if m else (None, "no record: " + err[-300:])

    def files_with(self, text):
        return [os.path.join(w, n) for w, _, ns in os.walk(self.b.tmp) for n in ns if self.read(os.path.join(w, n)) == text]

    @unittest.skipIf(os.name != "posix", "RLIMIT_FSIZE and the swap hooks are POSIX only")
    def test_h1_failed_add_removes_nothing_r3_cleanup(self):
        """r3 cleanup case: a failed add (a write stored short); right before the tool's first removal, codex moved the created
        task.md aside and an EXISTING task file under its name - it was deleted. FIX 3: add removes and renames nothing; the
        existing file survives, and the incomplete folder stays at the final place, named."""
        self.assertEqual(self.b.add("c1")[0], 0)
        out_dir = self.outside("outside-h1")
        with open(os.path.join(out_dir, "fixture-task.md"), "w", encoding="utf-8") as f:
            f.write("EXISTING TASK: MUST SURVIVE\n")
        args = ["add", "--id", "c2", "--task-file", self.b.file("h1-task.md", "t" * 2064 + "\n"),
                "--expect-file", self.b.file("h1-expect.md", "e\n"), "--judge", "j", "--failed-on", "m"]
        rc, out, err = self.run_swapped("cleanup-concurrent-rename", out_dir, *args, limit=1024)
        self.assertEqual(len(self.files_with("EXISTING TASK: MUST SURVIVE\n")), 1, "the existing task file was deleted")
        n, what = self.removes(err)
        self.assertEqual(n, 0, "add removed or renamed: %s" % what)
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("ADDED", out)
        d = os.path.join(self.b.root, "c2")
        self.assertTrue(os.path.isdir(d) and not os.path.lexists(os.path.join(d, "case.json")), out)
        self.assertIn(d, out, "the incomplete folder is not named")

    @unittest.skipIf(os.name != "posix", "the swap hooks are exercised on POSIX")
    def test_h2_added_only_for_the_complete_case_at_the_final_place_r3_publication(self):
        """r3 publication case: right before the tool's rename into place, codex put a stand-in folder (one unrelated note)
        under the staging name - it was published with ADDED. FIX 3: no rename; ADDED only when the final place holds the
        complete case that was written."""
        self.assertEqual(self.b.add("c1")[0], 0)
        stand_in = self.outside("stand-in")
        with open(os.path.join(stand_in, "existing-note.txt"), "w", encoding="utf-8") as f:
            f.write("UNRELATED NOTE\n")
        rc, out, err = self.run_swapped("publication-concurrent-rename", stand_in, *self.add_args("c2"))
        d = os.path.join(self.b.root, "c2")
        if "ADDED" in out:
            self.assertEqual(sorted(os.listdir(d)), ["case.json", "expect.md", "task.md"],
                             "ADDED, but the final place does not hold the case")
            self.assertEqual(self.read(os.path.join(d, "task.md")), "the task of c2\n")
        n, what = self.removes(err)
        self.assertEqual(n, 0, "add removed or renamed: %s" % what)
        self.assertEqual(rc, 0, out + err)

    def plant_incomplete(self, cid="c2"):
        d = os.path.join(self.b.root, cid)
        os.makedirs(d)
        with open(os.path.join(d, "task.md"), "w", encoding="utf-8") as f:
            f.write("half\n")
        return d

    def check_incomplete_readers(self, d, run):
        """the five readers and an incomplete folder c2 (no case.json) next to a complete case c1"""
        named = os.path.realpath(d)  # the tool prints real paths; d may be another spelling (Windows 8.3 RUNNER~1)
        rc, out, err = run("list")
        self.assertIn("INCOMPLETE c2", out, out + err)
        self.assertIn(named, out)
        self.assertIn("cases 1", out)
        rc, out, err = run("due", "--model", "m")
        self.assertIn("due for model m: 1 of 1", out, out + err)
        self.assertIn("INCOMPLETE", out)
        rc, out, err = run("show", "c2")
        self.assertEqual(rc, 1, out + err)
        self.assertIn("INCOMPLETE", out)
        rc, out, err = run("record", "c2", "--model", "m", "--verdict", "pass")
        self.assertEqual(rc, 1, out + err)
        self.assertIn("INCOMPLETE", out)
        self.assertFalse(os.path.lexists(os.path.join(d, "runs.jsonl")))
        rc, out, err = run(*self.add_args("c2"))
        self.assertEqual(rc, 1, out + err)
        self.assertIn("REFUSED", out)
        self.assertIn(named, out)
        self.assertEqual(sorted(os.listdir(d)), ["task.md"])
        self.assertEqual(self.read(os.path.join(d, "task.md")), "half\n")

    def test_h3_every_reader_names_an_incomplete_folder(self):
        """ADDENDUM-3 rule 3: a folder without case.json is an incomplete case - list, due, show, record and add name it and
        none treats it as a case."""
        self.assertEqual(self.b.add("c1")[0], 0)
        self.check_incomplete_readers(self.plant_incomplete(), lambda *a: self.b.run(*a))

    @unittest.skipUnless(os.name == "posix" and CAN_SYMLINK, "the second spelling is modelled with a symbolic link (POSIX)")
    def test_h3_readers_name_the_real_folder_when_home_is_spelled_through_an_alias(self):
        """A model of the Windows runner, whose temp folder is spelled with its 8.3 short name (RUNNER~1) while the tool
        prints the long one: HOME is a second spelling of the real folder."""
        real = os.path.join(self.b.tmp, "long-profile-name")
        os.rename(self.b.home, real)
        os.symlink(real, self.b.home)
        self.assertEqual(self.b.add("c1")[0], 0)
        d = self.plant_incomplete()
        self.assertNotIn(d, os.path.realpath(d), "fixture: the spelled folder must not be part of the real one")
        self.check_incomplete_readers(d, lambda *a: self.b.run(*a))

    def run_nodirfd(self, *args):
        return self.run_swapped("none", "", *args, nodirfd=True)

    @unittest.skipIf(os.name != "posix", "the forced Windows branch is exercised on POSIX")
    def test_h5a_windows_branch_round_trip(self):
        """RULING point 3: the path branch (no folder handles), forced on POSIX: add, list, show, record, due."""
        rc, out, err = self.run_nodirfd(*self.add_args("c1"))
        self.assertEqual(rc, 0, out + err)
        self.assertIn("ADDED", out)
        self.assertIn("cases 1", self.run_nodirfd("list")[1])
        self.assertEqual(self.run_nodirfd("show", "c1")[0], 0)
        self.assertEqual(self.run_nodirfd("record", "c1", "--model", "m", "--verdict", "pass")[0], 0)
        self.assertIn("due for model m: 0 of 1", self.run_nodirfd("due", "--model", "m")[1])

    @unittest.skipIf(os.name != "posix", "the forced Windows branch is exercised on POSIX")
    def test_h5b_windows_branch_incomplete_folder(self):
        """RULING point 3: the five readers and an incomplete folder, on the forced path branch."""
        self.assertEqual(self.run_nodirfd(*self.add_args("c1"))[0], 0)
        self.check_incomplete_readers(self.plant_incomplete(), self.run_nodirfd)

    @unittest.skipIf(os.name != "posix", "the forced Windows branch is exercised on POSIX")
    def test_h5c_windows_branch_two_adds_of_one_id(self):
        """RULING point 3: two adds of one id at once on the forced path branch - exactly one ADDED, the case whole."""
        procs = [subprocess.Popen(self.swapped_argv("none", "", ["add", "--id", "race", "--task-file",
                                                                 self.b.file("wt%d.md" % k, "task %d" % k),
                                                                 "--expect-file", self.b.file("we%d.md" % k, "expect %d" % k),
                                                                 "--judge", "j", "--failed-on", "m"], {"nodirfd": True}),
                                  env=self.b.env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) for k in (1, 2)]
        outs = [p.communicate(timeout=60)[0].decode("utf-8", "replace") for p in procs]
        self.assertEqual(sorted(p.returncode for p in procs), [0, 1], outs)
        self.assertEqual(sum("ADDED" in o for o in outs), 1, outs)
        d = os.path.join(self.b.root, "race")
        self.assertEqual(self.read(os.path.join(d, "task.md"))[-1], self.read(os.path.join(d, "expect.md"))[-1])

    # ---- FIX 3 pins (mutants S06 / S09 / S14 / S15 survived at 9d9881c: no test had a moment inside add or record) ----
    def stand_in(self, name):
        d = self.outside(name)
        with open(os.path.join(d, "existing-note.txt"), "w", encoding="utf-8") as f:
            f.write("UNRELATED NOTE\n")
        return d

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_p1_filled_folder_put_under_the_id_before_the_open_is_refused(self):
        """Between add's exclusive create and its folder open, another process moves a FILLED folder under the id (the
        add's own empty folder moved aside, kept). add refuses, writes nothing into it, removes nothing; never ADDED.
        (Ruled residual, RULING point 2, is an EMPTY folder - this one is not.)"""
        s = self.stand_in("stand-in-p1")
        rc, out, err = self.run_swapped("folder-open", s, *self.add_args("c2"), cid="c2")
        self.assertIn("SWAPPED folder-open", err)
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("ADDED", out)
        self.assertEqual(sorted(os.listdir(os.path.join(self.b.root, "c2"))), ["existing-note.txt"])
        self.assertEqual(os.listdir(s + "-made-held"), [])
        self.assertEqual(self.removes(err)[0], 0, err)

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_p2_case_folder_moved_before_the_final_check_is_never_added(self):
        """ADDENDUM-3 rule 5: right before the name -> handle identity check, the written case folder is moved aside and a
        stand-in put under the id. REFUSED, never ADDED; the stand-in is untouched; the written case is where it was
        moved; nothing is removed."""
        s = self.stand_in("stand-in-p2")
        rc, out, err = self.run_swapped("final-identity", s, *self.add_args("c2"), cid="c2")
        self.assertIn("SWAPPED final-identity", err)
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("ADDED", out)
        self.assertEqual(sorted(os.listdir(os.path.join(self.b.root, "c2"))), ["existing-note.txt"])
        self.assertEqual(sorted(os.listdir(s + "-made-held")), ["case.json", "expect.md", "task.md"])
        self.assertEqual(self.removes(err)[0], 0, err)

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_p3_record_appends_through_the_folder_it_checked(self):
        """RULING point 1: right before record's append, the case folder is moved aside and a link to an outside folder
        put under the id. Nothing is written outside; the row lands in the folder record checked.
        FIX 4 (ADDENDUM-4 M42): <root>/c1 no longer leads to that folder, so no RECORDED - REFUSED (rc 1) names both places."""
        self.assertEqual(self.b.add("c1")[0], 0)
        out_dir = self.outside("outside-p3")
        rc, out, err = self.run_swapped("record-append", out_dir, "record", "c1", "--model", "m", "--verdict", "pass",
                                        cid="c1")
        self.assertIn("SWAPPED record-append", err)
        self.assertEqual(os.listdir(out_dir), [], "record wrote outside through the swapped name: " + out + err)
        self.assertEqual(rc, 1, out + err)
        self.assertNotIn("RECORDED", out, out + err)
        self.assertIn('"model": "m"', self.read(os.path.join(self.b.root, "c1-held", "runs.jsonl")) or "")


    # ---- FIX 4 (ADDENDUM-4 M40): reviewer-codex r4 rows (round/_reviews/S1-SMARTWORK-r4-codex.json, SW-R4-M1 / M2) ----
    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_q1_record_never_writes_into_a_folder_put_under_the_id_after_the_check(self):
        """SW-R4-M1 record row: after case_state validated c1, the checked folder moves aside (kept) and a real stand-in
        folder with its own runs.jsonl takes the id. The stand-in's files stay byte-identical; no RECORDED (the id no
        longer leads to the case the row went into - M42); nothing is removed or renamed by the tool."""
        self.assertEqual(self.b.add("c1")[0], 0)
        s = self.stand_in("stand-in-q1")
        with open(os.path.join(s, "runs.jsonl"), "w", encoding="utf-8") as f:
            f.write('{"model": "stand-in", "verdict": "fail", "at": "2026-01-01"}\n')
        before = {n: self.read(os.path.join(s, n)) for n in os.listdir(s)}
        rc, out, err = self.run_swapped("record-reopen", s, "record", "c1", "--model", "m", "--verdict", "pass", cid="c1")
        self.assertIn("SWAPPED record-reopen", err)
        d = os.path.join(self.b.root, "c1")
        self.assertEqual({n: self.read(os.path.join(d, n)) for n in os.listdir(d)}, before,
                         "the stand-in folder was written: " + out + err)
        self.assertNotIn("RECORDED", out, out + err)
        self.assertEqual(rc, 1, out + err)
        self.assertEqual(self.removes(err)[0], 0, err)

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_q2_show_shows_the_case_it_checked(self):
        """SW-R4-M1 show row: after case_state validated c1, a stand-in with other task / expect text takes the id. show
        prints the checked case's text and runs, never the stand-in's (or refuses)."""
        self.assertEqual(self.b.add("c1", task="ORIGINAL TASK TEXT", expect="ORIGINAL EXPECT TEXT")[0], 0)
        s = self.stand_in("stand-in-q2")
        for n, t in (("task.md", "STAND-IN TASK TEXT\n"), ("expect.md", "STAND-IN EXPECT TEXT\n"),
                     ("runs.jsonl", '{"model": "STAND-IN-MODEL", "verdict": "pass", "at": "2026-01-01"}\n')):
            with open(os.path.join(s, n), "w", encoding="utf-8") as f:
                f.write(t)
        rc, out, err = self.run_swapped("show-reopen", s, "show", "c1", cid="c1")
        self.assertIn("SWAPPED show-reopen", err)
        self.assertNotIn("STAND-IN", out, "show printed the stand-in's text as the case: " + out + err)
        if rc == 0:
            self.assertIn("ORIGINAL TASK TEXT", out)
            self.assertIn("ORIGINAL EXPECT TEXT", out)
        self.assertEqual(self.removes(err)[0], 0, err)

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_q3_added_only_when_the_store_root_still_holds_the_case(self):
        """SW-R4-M2 add row: right before add's final identity check, the STORE ROOT moves aside and a filled stand-in
        store takes its name. Never ADDED for the printed path; REFUSED names both places; the stand-in store is
        untouched; the complete case is in the moved store; nothing is removed or renamed by the tool."""
        s = self.stand_in("stand-in-store-q3")
        rc, out, err = self.run_swapped("root-before-final", s, *self.add_args("c2"), cid="c2")
        self.assertIn("SWAPPED root-before-final", err)
        self.assertNotIn("ADDED", out, out + err)
        self.assertEqual(rc, 1, out + err)
        self.assertEqual(sorted(os.listdir(self.b.root)), ["existing-note.txt"])
        held = s + "-store-held"
        self.assertEqual(sorted(os.listdir(os.path.join(held, "c2"))), ["case.json", "expect.md", "task.md"])
        self.assertIn(os.path.realpath(held), out, "REFUSED does not name where the case is: " + out)
        self.assertEqual(self.removes(err)[0], 0, err)

    # ---- FIX 5 (ADDENDUM-5 M50): reviewer-codex r5 row (round/_reviews/S1-SMARTWORK-r5-codex.json, SW-R5-M1) ----
    def assert_case_moved_not_reported(self, rc, out, err, when, cid, success, files):
        self.assertIn("SWAPPED " + when, err)
        self.assertNotIn(success, out, "success printed for a path that no longer holds the case: " + out + err)
        self.assertEqual(rc, 1, out + err)
        self.assertFalse(os.path.exists(os.path.join(self.b.root, cid)))
        held = os.path.join(self.b.root, cid + "-held")
        self.assertEqual(sorted(os.listdir(held)), files)
        self.assertIn(os.path.realpath(held), out, "REFUSED does not name where the case is: " + out)
        self.assertEqual(self.removes(err)[0], 0, err)

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_r5a_add_case_moved_before_the_root_path_check_is_never_added(self):
        """SW-R5-M1 (codex row case-move-before-last-root-check): add wrote c2 whole; right before the tool's lstat of
        the store root path, <root>/c2 is renamed ONCE to c2-held (no stand-in, root untouched). At 6a6ad80b the root
        check came last and passed: ADDED for <root>/c2, which no longer exists. Required: REFUSED naming both places."""
        rc, out, err = self.run_swapped("case-before-root", "", *self.add_args("c2"), cid="c2")
        self.assert_case_moved_not_reported(rc, out, err, "case-before-root", "c2", "ADDED",
                                            ["case.json", "expect.md", "task.md"])

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_r5b_add_case_moved_right_after_the_id_check_is_never_added(self):
        """M51: the same single rename right AFTER the no-follow check of the id below the store handle returned. The
        last observation before ADDED must be of the complete printed path, so this is REFUSED too."""
        rc, out, err = self.run_swapped("case-after-id", "", *self.add_args("c2"), cid="c2")
        self.assert_case_moved_not_reported(rc, out, err, "case-after-id", "c2", "ADDED",
                                            ["case.json", "expect.md", "task.md"])

    @unittest.skipIf(os.name != "posix", "folder handles and the swap hooks: POSIX")
    def test_r5c_record_case_moved_before_the_root_path_check_is_never_recorded(self):
        """M52: record stored its row in c1; right before the root-path lstat, <root>/c1 is renamed once to c1-held.
        No RECORDED; the row is in c1-held; REFUSED names both places."""
        self.assertEqual(self.b.add("c1")[0], 0)
        rc, out, err = self.run_swapped("case-before-root", "", "record", "c1", "--model", "m", "--verdict", "pass",
                                        cid="c1", ready="runs.jsonl")
        self.assert_case_moved_not_reported(rc, out, err, "case-before-root", "c1", "RECORDED",
                                            ["case.json", "expect.md", "runs.jsonl", "task.md"])
        self.assertIn('"model": "m"', self.read(os.path.join(self.b.root, "c1-held", "runs.jsonl")) or "")


if __name__ == "__main__":
    unittest.main(verbosity=2)
