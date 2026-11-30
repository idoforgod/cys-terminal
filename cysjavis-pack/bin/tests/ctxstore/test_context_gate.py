#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_context_gate.py - the gate of the work-context store, and the writes of unit 20 (pass line 2 items 2-7, 10).

On a fake lane home (fix1_fixture.Lane: a real socket, ledger, epoch file and pack under a short temp folder):
  - item 5: two CONCURRENT gate runs (two processes): one works, one skips, both logged;
  - item 6: a fresh store takes in no row of an earlier day, and the session-start printer says "no entries yet";
  - item 3 (small): 30-minute steps over a growing, rotating ledger give the same sidecars as one late fold, byte for
    byte; a cursor whose generation is gone writes "rows lost between" in the log and in the entry's COVERED line;
  - boot rows are kept by the intake, so a daemon life is still cut after its boot row rotates out of the ledger;
  - item 2: a run for another lane is refused (rc 9) and writes nothing;
  - item 7: every write of a run is below the store root; the role source's scratch folder beside it is gone after;
  - item 10 (case 10, RULING-S1-CONTEXT-03 point 3): no compare-then-unlink and no rename-over in unit 20 (census), and
    a writer holding the displaced entry at the one replace site keeps its late write in a NAMED file;
  - item 4: the printer's block is at most 2,048 B (4,096 head) and prints nothing when the role is not shown.
Run: python3 -I -B run_inherited.py test_context_gate   (the binding gives the short temp folder; SEAT_DIR stays "seat")
"""
import ast
import fcntl
import json
import os
import select
import subprocess
import sys
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402
import javis_context_fold as FOLD  # noqa: E402

DRIVER = os.path.join(HERE, "ctx_driver.py")
GIVEN = os.path.join(BIN, "javis_context_given.py")
D0, DATE = F.D0, F.DATE
DAY2 = time.strftime("%Y-%m-%d", time.localtime(D0 + 86400 + 3600))


def desc(f, path):
    d = {"home": f.h, "pid": 4242, "daemon_epoch": F.EP, "ledger": f.ledger, "pack": f.pack, "socket": f.socket,
         "out": f.out, "live": f.live, "seat_dir": "seat"}
    with open(path, "w") as fh:
        json.dump(d, fh)
    return path


def run(f, args, hold=None, wait=True):
    cmd = [sys.executable, "-I", "-B", DRIVER, desc(f, os.path.join(f.h, "lane.json"))]
    if hold:
        cmd += ["--hold-secs", str(hold)]
    cmd += ["--"] + args
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    if not wait:
        return subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
    p = subprocess.run(cmd, capture_output=True, text=True, env=env)
    return p.returncode, p.stdout, p.stderr


HELD_LINE = b"ctx_driver: holding the gate lock"


def wait_held(p, guard_s=60.0):
    """Order proof that a --hold-secs run HOLDS the gate lock: ctx_driver writes HELD_LINE to stderr from inside gate(),
    after take_lock (ctx_driver.held), so the next run starts the moment the line is read - no sleep. guard_s only bounds a
    driver that dies or hangs before its line; the order itself rests on the line (R-14, test_check_wallclock_premise)."""
    fd, got = p.stderr.fileno(), b""
    end = time.monotonic() + guard_s
    while HELD_LINE not in got:
        r, _w, _x = select.select([fd], [], [], max(0.0, end - time.monotonic()))
        if not r:
            break
        chunk = os.read(fd, 4096)
        if not chunk:
            break
        got += chunk
    return got


def lock_is_held(path):
    """True when another process holds the flock on path (a non-blocking try fails); a try that succeeds is released at once."""
    fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
        fcntl.flock(fd, fcntl.LOCK_UN)
        return False
    finally:
        os.close(fd)


def rows(f, items, path=None, mode="w"):
    with open(path or f.ledger, mode) as fh:
        for r in items:
            fh.write(json.dumps(r) + "\n")


def q(t, s, label="X", frm=None):
    r = {"surface": str(s), "ts_epoch": t, "origin": "queue", "preview": "[%s] fixture" % label, "sha256": "%064x" % int(t)}
    if frm:
        r["from"] = str(frm)
    return r


def give_roles(f, roles=((7, "worker"),)):
    """Observations that name the roles of the fake lane: a queue item before the deliveries and the roster after."""
    f.live = [{"surface_id": s, "role": r} for s, r in roles]
    with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
        json.dump([{"surface_id": s, "role": r, "enqueued_at": D0 + 1} for s, r in roles], fh)


def boot(t, ep):
    return {"origin": "boot", "ts_epoch": t, "daemon_epoch": ep}


def flog(f):
    p = os.path.join(f.out, FOLD.LOG_NAME)
    return [json.loads(x) for x in open(p)] if os.path.exists(p) else []


def tree(root, skip=()):
    out = {}
    for d, dn, fn in os.walk(root):
        dn[:] = [x for x in dn if os.path.join(d, x) not in skip]
        for n in fn + dn:
            p = os.path.join(d, n)
            st = os.lstat(p)
            out[os.path.relpath(p, root)] = (st.st_ino, st.st_size, st.st_mtime_ns)
    return out


class Gate(unittest.TestCase):
    def setUp(self):
        self.f = F.Lane("g")
        self.addCleanup(self.f.close)

    def test_item5_two_concurrent_gate_runs_one_works_one_skips_both_logged(self):
        rows(self.f, [boot(F.EP, F.EP), q(D0 + 100, 7)])
        first = run(self.f, ["--gate", "--json", "--now", str(D0 + 3600)], hold=3, wait=False)
        held = wait_held(first)                   # the first run has taken the lock when it says so (no sleep)
        self.assertIn(HELD_LINE, held, "the first run never said it holds the gate lock")  # wallclock: guard wait_held's 60 s only bounds a driver that dies before its line; the order is the line itself
        rc2, out2, err2 = run(self.f, ["--gate", "--json", "--now", str(D0 + 3600)])
        out1, err1 = first.communicate(timeout=60)
        err1 = held + err1
        self.assertEqual((first.returncode, rc2), (0, 0), (err1, err2))
        self.assertEqual(json.loads(out1)["gate"], "ran")
        self.assertEqual(json.loads(out2), {"gate": "skipped", "reason": "lock held"})
        ev = [x["event"] for x in flog(self.f)]
        self.assertEqual(ev.count("skip"), 1, ev)
        self.assertEqual(ev.count("intake"), 1, ev)
        pids = {x["pid"] for x in flog(self.f) if x["event"] in ("skip", "intake")}
        self.assertEqual(len(pids), 2, "both runs logged, each under its own process")

    def test_item6_fresh_store_takes_in_no_earlier_day_and_says_no_entries_yet(self):
        rows(self.f, [boot(F.EP, F.EP), q(D0 + 100, 7)])            # a row of DATE; the store begins the next day
        rc, out, err = run(self.f, ["--gate", "--json", "--now", str(D0 + 86400 + 1800)])
        self.assertEqual(rc, 0, err)
        rep = json.loads(out)
        self.assertEqual(rep["closed"], [])
        self.assertEqual(rep["intake"]["rows"], 0)
        self.assertGreater(rep["intake"]["rows_of_days_before_the_store_began"], 0)
        p = subprocess.run([sys.executable, "-I", "-B", GIVEN, "--pack", self.f.pack, "--role", "worker"], capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertTrue(p.stdout.startswith("WORK MAP: no entries yet"), p.stdout)
        self.assertEqual([], [n for n in os.listdir(self.f.out) if n == FOLD.SEAT_DIR])

    def test_boot_rows_kept_after_they_rotate_out_of_the_ledger(self):
        rows(self.f, [boot(D0 + 50, D0 + 50), q(D0 + 60, 7)])
        rc, out, err = run(self.f, ["--gate", "--json", "--now", str(D0 + 70)])
        self.assertEqual(rc, 0, err)
        rows(self.f, [q(D0 + 200, 7)])            # a new generation: the boot row is gone from the ledger
        kept = [json.loads(x) for x in open(os.path.join(self.f.out, "_intake", "_boots.jsonl"))]
        self.assertEqual([(k["t"], k["e"]) for k in kept], [(D0 + 50, D0 + 50)])

    def test_lost_cursor_writes_rows_lost_between(self):
        give_roles(self.f)
        rows(self.f, [boot(F.EP, F.EP), q(D0 + 100, 7, "A")])
        rc, out, err = run(self.f, ["--gate", "--json", "--now", str(D0 + 200)])
        self.assertEqual(rc, 0, err)
        rows(self.f, [q(D0 + 7000, 7, "B")])      # two rotations later: the cursor's generation is in neither file
        rc, out, err = run(self.f, ["--gate", "--json", "--now", str(D0 + 7200)])
        self.assertEqual(rc, 0, err)
        lost = [x for x in flog(self.f) if x["event"] == "rows-lost"]
        self.assertEqual(len(lost), 1, flog(self.f))
        self.assertIn("rows lost between", lost[0]["text"])
        rc, out, err = run(self.f, ["--gate", "--json", "--now", str(D0 + 86400 + 1800)])
        self.assertEqual(rc, 0, err)
        entry = open(os.path.join(self.f.out, "seat", "worker", DATE + ".md")).read()
        self.assertIn("rows lost between", entry.split("\n")[2])

    def test_item2_a_run_for_another_lane_is_refused_and_writes_nothing(self):
        g = F.Lane("other")
        self.addCleanup(g.close)
        rows(self.f, [boot(F.EP, F.EP), q(D0 + 100, 7)])
        d = json.load(open(desc(self.f, os.path.join(g.h, "x.json"))))
        before = tree(self.f.h)
        d["socket"] = g.socket                    # the other fake lane's daemon socket (another home: not this lane's)
        p = os.path.join(g.h, "lane.json")
        json.dump(d, open(p, "w"))
        r = subprocess.run([sys.executable, "-I", "-B", DRIVER, p, "--", "--gate", "--json", "--now", str(D0 + 3600)],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 9, r.stderr)
        self.assertIn("LANE-REFUSED", r.stderr)
        self.assertEqual(before, tree(self.f.h))

    def test_item7_writes_only_below_the_store_root(self):
        give_roles(self.f)
        rows(self.f, [boot(F.EP, F.EP), q(D0 + 100, 7)])
        before = tree(self.f.h, skip=(self.f.out,))
        for now in (D0 + 3600, D0 + 86400 + 1800):
            rc, out, err = run(self.f, ["--gate", "--json", "--now", str(now)])
            self.assertEqual(rc, 0, err)
        rc, out, err = run(self.f, ["--date", DATE, "--json"])
        self.assertEqual(rc, 0, err)
        after = tree(self.f.h, skip=(self.f.out,))
        self.assertEqual(sorted(set(after) ^ set(before)), ["lane.json"])   # the test's own description file
        self.assertTrue(os.path.isfile(os.path.join(self.f.out, "seat", "worker", DATE + ".md")))


class Replay(unittest.TestCase):
    """Item 3, small: the same rows taken in every 30 minutes (with a rotation) or at once give the same sidecars."""

    def ledger_until(self, f, t, all_rows, rotate_at):
        """The ledger as it stood at t: rows up to t; the rows before rotate_at in <ledger>.1 once t passed rotate_at."""
        cur = [r for r in all_rows if r["ts_epoch"] <= t]
        if t >= rotate_at:
            rows(f, [r for r in cur if r["ts_epoch"] < rotate_at], f.ledger + ".1")
            rows(f, [r for r in cur if r["ts_epoch"] >= rotate_at])
        else:
            rows(f, cur)

    def store(self, f):
        out = {}
        for d, dn, fn in os.walk(os.path.join(f.out, "seat")):
            for n in fn:
                if n.endswith(".json") and ".displaced-" not in n:
                    out[os.path.relpath(os.path.join(d, n), f.out)] = open(os.path.join(d, n), "rb").read()
        return out

    def test_item3_thirty_minute_steps_equal_one_fold_byte_for_byte(self):
        all_rows = [boot(F.EP, F.EP)] + [q(D0 + 600 * i, 7 if i % 2 else 8, "L%d" % i) for i in range(1, 280)]
        rotate_at = D0 + 86400 * 0.6
        start, end = D0 + 300, D0 + 2 * 86400 + 1800
        a, b = F.Lane("ra"), F.Lane("rb")
        self.addCleanup(a.close)
        self.addCleanup(b.close)
        for f in (a, b):
            f.live = [{"surface_id": 7, "role": "worker"}, {"surface_id": 8, "role": "worker-2"}]
            with open(os.path.join(f.state, "queue-state.json"), "w") as fh:
                json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 1}, {"surface_id": 8, "role": "worker-2", "enqueued_at": D0 + 1},
                           {"surface_id": 7, "role": "worker", "enqueued_at": D0 + 3 * 86400}, {"surface_id": 8, "role": "worker-2", "enqueued_at": D0 + 3 * 86400}], fh)
        t, steps = start, 0
        while t <= end:
            self.ledger_until(a, t, all_rows, rotate_at)
            rc, out, err = run(a, ["--gate", "--json", "--now", str(t)])
            self.assertEqual(rc, 0, err)
            t += 1800
            steps += 1
        for t in (start, end):
            self.ledger_until(b, t, all_rows, rotate_at)
            rc, out, err = run(b, ["--gate", "--json", "--now", str(t)])
            self.assertEqual(rc, 0, err)
        sa, sb = self.store(a), self.store(b)
        self.assertGreater(steps, 90)
        self.assertEqual(sorted(sa), sorted(sb))
        self.assertGreaterEqual(len(sa), 4)
        for k in sa:
            self.assertEqual(sa[k], sb[k].replace(b.h.encode(), a.h.encode()), k)


class Case10(unittest.TestCase):
    """RULING-S1-CONTEXT-03 point 3: 0 compare-then-unlink and 0 rename-over on any path a seat or another fold can hold
    open (census), and the held-descriptor case RUN at the one replace site."""

    FILES = [os.path.join(BIN, "javis_context_fold.py"), os.path.join(BIN, "javis_context_given.py"),
             os.path.join(BIN, "ctxstore", "lane_key.py"), os.path.join(BIN, "ctxstore", "role_source.py")]

    def calls(self):
        out = []
        for p in self.FILES:
            t = ast.parse(open(p, encoding="utf-8").read())
            parents = {c: n for n in ast.walk(t) for c in ast.iter_child_nodes(n)}
            for n in ast.walk(t):
                if isinstance(n, ast.Call):
                    f = n.func
                    name = f.attr if isinstance(f, ast.Attribute) else (f.id if isinstance(f, ast.Name) else "")
                    fn, x = "<module>", n
                    while x in parents:
                        x = parents[x]
                        if isinstance(x, ast.FunctionDef):
                            fn = x.name
                            break
                    out.append((os.path.basename(p), n.lineno, name, fn, ast.unparse(n)))
        return out

    def test_census(self):
        c = self.calls()
        self.assertEqual([x for x in c if x[2] in ("swap_text", "write_text")], [], "confined's compare-then-unlink and rename-over writers")
        unlinks = sorted({(x[0], x[3]) for x in c if x[2] in ("unlink", "remove", "rmdir", "rmtree")})
        # every removal in unit 20 is inside role_source's own private copy folder (the transcripts snapshot), plus the
        # empty scratch parent the fold made itself - never a store file and never a seat's file
        self.assertEqual(unlinks, [("javis_context_fold.py", "fold_day"), ("role_source.py", "_copy"), ("role_source.py", "_drop"),
                                   ("role_source.py", "remove")], unlinks)
        renames = [x for x in c if "rename" in x[2]]
        self.assertTrue(renames)
        for x in renames:
            self.assertIn(x[4].split(",")[-1].strip(" )"), ("CF.RENAME_SWAP", "CF.RENAME_EXCL"), x)

    def test_held_descriptor_at_the_replace_site_keeps_the_late_write_in_a_named_file(self):
        f = F.Lane("c10")
        self.addCleanup(f.close)
        give_roles(f)
        rows(f, [boot(F.EP, F.EP), q(D0 + 100, 7)])
        rc, out, err = run(f, ["--date", DATE, "--json"])
        self.assertEqual(rc, 0, err)
        rec = os.path.join(f.out, "seat", "worker", DATE + ".md")
        held = os.open(rec, os.O_RDWR)            # a writer that opened the entry before the re-fold
        self.addCleanup(os.close, held)
        ino = os.fstat(held).st_ino
        rows(f, [q(D0 + 900, 7, "SECOND")], mode="a")
        rc, out, err = run(f, ["--date", DATE, "--json"])
        self.assertEqual(rc, 0, err)
        rep = json.loads(out)
        kept = [k for k in rep["displaced_kept"] if k["path"] == rec]
        self.assertEqual(len(kept), 1, rep["displaced_kept"])
        late = b"\nLATE-WRITE-THROUGH-THE-HELD-DESCRIPTOR\n"
        os.lseek(held, 0, os.SEEK_END)
        os.write(held, late)
        os.fsync(held)
        st = os.fstat(held)
        self.assertEqual(st.st_nlink, 1, "the displaced file still has a name")
        self.assertEqual(os.stat(kept[0]["displaced_kept_at"]).st_ino, ino)
        self.assertIn(late, open(kept[0]["displaced_kept_at"], "rb").read())
        self.assertIn("[SECOND]", open(rec).read())


class Company(unittest.TestCase):
    """Design 3.8: the base lane folds the company period, read-only, from the departments of a fixed registry."""

    def test_base_lane_company_period_from_the_registry(self):
        import shutil
        import socket
        import tempfile
        h = os.path.realpath(tempfile.mkdtemp(prefix="cb-", dir="/tmp"))
        self.addCleanup(shutil.rmtree, h, True)
        st = os.path.join(h, ".local", "state", "cys")
        os.makedirs(st)
        sp = os.path.join(st, "cys.sock")
        so = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        so.bind(sp)
        self.addCleanup(so.close)
        pack = os.path.join(h, ".cys", "pack")
        os.makedirs(os.path.join(pack, "round"))
        sd = os.path.join(h, ".cys", "state")
        os.makedirs(sd)
        led = os.path.join(sd, "delivery-base.jsonl")
        with open(led[:-len(".jsonl")] + ".epoch.json", "w") as fh:
            json.dump({"lane_class": "base", "socket": sp, "pid": 4242, "daemon_epoch": F.EP}, fh)
        with open(os.path.join(st, "queue-state.json"), "w") as fh:
            json.dump([{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 1}], fh)
        dept = os.path.join(h, "dept-5-pack")         # a department's store with a week file; another without
        os.makedirs(os.path.join(dept, "round", "CONTEXT", "dept"))
        wk = time.strftime("%G-W%V", time.localtime(D0 + 3600))
        with open(os.path.join(dept, "round", "CONTEXT", "dept", wk + ".json"), "w") as fh:
            json.dump({"units": {"U1": {}, "U2": {}}, "roles": ["worker"], "role_not_shown_entries": 1}, fh)
        reg = os.path.join(h, "registry.json")
        with open(reg, "w") as fh:
            json.dump({"lanes": [{"lane": "dept-5", "pack": dept}, {"lane": "dept-9", "pack": os.path.join(h, "no-such-pack")}]}, fh)
        rows(types_ns(ledger=led), [boot(F.EP, F.EP), q(D0 + 100, 7)])
        d = {"home": h, "pid": 4242, "daemon_epoch": F.EP, "ledger": led, "pack": pack, "socket": sp,
             "out": os.path.join(pack, "round", "CONTEXT"), "live": [{"surface_id": 7, "role": "worker"}], "seat_dir": "seat"}
        dp = os.path.join(h, "lane.json")
        json.dump(d, open(dp, "w"))
        for now in (D0 + 1800, D0 + 8 * 86400):
            r = subprocess.run([sys.executable, "-I", "-B", DRIVER, dp, "--", "--gate", "--json", "--now", str(now),
                                "--company-registry", reg], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
        rep = json.loads(r.stdout)
        self.assertEqual(rep["company"]["company"], "ran", rep["company"])
        self.assertEqual(rep["refused_texts"], [])
        text = open(os.path.join(pack, "round", "CONTEXT", "company", wk + ".md")).read()
        self.assertIn("- dept-5: units linked 2, roles worker, entries with no role shown 1", text)
        self.assertIn("- dept-9: period file not found when read at", text)
        self.assertNotIn("not found", text.split("- base:")[1].split("\n")[0], "the base row: its own week file exists")
        self.assertIn("- base: units linked", text)


def types_ns(**kw):
    import types
    return types.SimpleNamespace(**kw)


class Given(unittest.TestCase):
    def test_item4_budget_and_role_not_shown(self):
        f = F.Lane("gv")
        self.addCleanup(f.close)
        give_roles(f)
        rows(f, [boot(F.EP, F.EP)] + [q(D0 + 100 + i, 7, "L%d" % i) for i in range(200)])
        rc, out, err = run(f, ["--date", DATE, "--json"])
        self.assertEqual(rc, 0, err)
        for role, cap in (("worker", 2048), ("master", 4096)):
            p = subprocess.run([sys.executable, "-I", "-B", GIVEN, "--pack", f.pack, "--role", role], capture_output=True)
            self.assertEqual(p.returncode, 0, p.stderr)
            self.assertLessEqual(len(p.stdout), cap)
        p = subprocess.run([sys.executable, "-I", "-B", GIVEN, "--pack", f.pack, "--role", "worker", "--budget", "300"], capture_output=True, text=True)
        self.assertLessEqual(len(p.stdout.encode()), 300 + 200, "over budget: the two head lines stay")
        self.assertIn("round/CONTEXT/seat/worker/%s.md" % DATE, p.stdout)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "JAVIS_", "AITERM_"))}
        env["HOME"] = f.h
        p = subprocess.run([sys.executable, "-I", "-B", GIVEN, "--pack", f.pack], capture_output=True, env=env)
        self.assertEqual((p.returncode, p.stdout), (0, b""), p.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
