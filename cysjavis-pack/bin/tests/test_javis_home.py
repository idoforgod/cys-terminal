#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_javis_home.py - S1-HOME phase 2 (stage-1 items 16 + 17): the owner's work folder and the machine doctor.

Contract (P1-NOTE.md 1e49f6eda4deb3b6 section 4, RULING-S1-HOME-01 and -02, M0-P2.md):
 - ONE resolver: CYS_ROOT, else the recorded path (state/home.json), else <Desktop>/cysjavis or an existing folder that is
   the same folder; readers never make a folder. `ensure` (first start) makes at most ONE folder, never the Desktop itself,
   never a second spelling, never a rename. The case table tests/fixtures/home_folder_cases.json is shared with the Rust tests.
 - Folders are compared by identity, never by text (javis_org.py department cwd check).
 - The survey reads names, sizes, dates and the dataless flag only (lstat), never opens a file, skips cloud-managed roots
   unless the owner names one (owner rule 2026-10-27), lists volumes by name and size only, writes one 0600 file pair.
 - The doctor is read-only, never FAIL (WARN at most), measures under one time budget and says "not measured" when cut.
 - Actions are applied ONE at a time, only on the owner's explicit yes (in a seat: the owner's approval through the feed),
   with an undo and before/after results in a ledger; a mismatch after the action undoes it. H3 and H5 are HELD (owner rule
   2026-09-30, RULING-S1-HOME-02); H1 and H2 are shown, never executed.
No real machine state is read or changed: every command goes through an injected runner, every path is a temporary folder.

    python3 cysjavis-pack/bin/tests/test_javis_home.py
"""
import contextlib
import io
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(TESTS_DIR)
sys.path.insert(0, BIN)

import javis_home as jh  # noqa: E402

CASES = json.load(open(os.path.join(TESTS_DIR, "fixtures", "home_folder_cases.json"), encoding="utf-8"))


def volume_is_case_insensitive(path):
    probe = os.path.join(path, "CaseProbe")
    os.mkdir(probe)
    try:
        return os.path.isdir(os.path.join(path, "caseprobe"))
    finally:
        os.rmdir(probe)


class FakeRunner:
    """Answers commands by their argv; records every call. A missing answer = the program is absent."""

    def __init__(self, answers=None):
        self.answers = dict(answers or {})
        self.calls = []

    def __call__(self, argv, timeout=None):
        self.calls.append(list(argv))
        key = tuple(argv)
        if key in self.answers:
            return self.answers[key]
        for k, v in self.answers.items():
            if isinstance(k, str) and argv and argv[0] == k:
                return v
        return (None, "absent")


class TmpHome(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="jh-")
        self.home = os.path.join(self.tmp, "home")
        self.desk = os.path.join(self.home, "Desktop")
        self.state = os.path.join(self.tmp, "state")
        os.makedirs(self.home)
        os.makedirs(self.state)
        self.env = {"HOME": self.home, "CYS_STATE_DIR": self.state}

    def tearDown(self):
        for root, dirs, files in os.walk(self.tmp):
            for n in dirs + files:
                p = os.path.join(root, n)
                if not os.path.islink(p):
                    os.chmod(p, 0o700)
        shutil.rmtree(self.tmp)

    def sub(self, s):
        return None if s is None else s.replace("<D>", self.desk).replace("<H>", self.home).replace("<T>", self.tmp)


# ── B1: the resolver, against the shared case table ─────────────────────────────────────────────────────────────────────
class CaseTable(TmpHome):
    def build(self, case):
        if case["desktop"]:
            os.makedirs(self.desk)
        for d in case["extra_dirs"]:
            os.makedirs(os.path.join(self.tmp, d))
        for d in case["dirs"]:
            os.makedirs(os.path.join(self.desk, d))
        for f in case["files"]:
            with open(os.path.join(self.desk, f), "w", encoding="utf-8") as fh:
                fh.write("x")
        for name, target in case["links"].items():
            os.symlink(self.sub(target), os.path.join(self.desk, name))
        rec = case["recorded"]
        if rec is not None:
            with open(os.path.join(self.state, "home.json"), "w", encoding="utf-8") as fh:
                fh.write(rec if isinstance(rec, str) else json.dumps({"v": 1, "path": self.sub(rec["path"])}))
        env = dict(self.env)
        env.update({k: self.sub(v) for k, v in case["env"].items()})
        return env

    def applies(self, case):
        if case["fs"] == "any":
            return True
        ci = volume_is_case_insensitive(self.tmp)
        return (case["fs"] == "ci") == ci

    def test_every_case(self):
        ran = 0
        for case in CASES["cases"]:
            with self.subTest(case=case["id"]):
                self.tearDown()
                self.setUp()
                if not self.applies(case):
                    continue
                env = self.build(case)
                path, source = jh.resolve(env=env, desktop=self.desk, state=self.state)
                self.assertEqual(path, self.sub(case["resolve"]["path"]), case["why"])
                self.assertEqual(source, case["resolve"]["source"], case["why"])
                self.assertEqual(os.path.exists(os.path.join(self.state, "home.json")), case["recorded"] is not None,
                                 "resolve writes nothing")
                rec = jh.ensure(env=env, desktop=self.desk, state=self.state, runner=FakeRunner())
                want = case["ensure"]
                self.assertEqual(rec["path"], self.sub(want["path"]), case["why"])
                self.assertEqual(rec["state"], want["state"], case["why"])
                self.assertEqual(rec["created_by_product"], want["created"], case["why"])
                if want.get("two_spellings"):
                    self.assertTrue(rec.get("two_spellings"))
                if want["after"] is None:
                    self.assertFalse(os.path.exists(self.desk), "the Desktop is never made")
                else:
                    self.assertEqual(sorted(os.listdir(self.desk)), sorted(want["after"]))
                with open(os.path.join(self.state, "home.json"), encoding="utf-8") as fh:
                    saved = json.load(fh)
                self.assertEqual(saved["path"], rec["path"])
                self.assertEqual(saved["name_asked"], "cysjavis")
                ran += 1
        self.assertGreaterEqual(ran, 11)

    def test_case_table_shape(self):
        self.assertEqual(CASES["owner_name"], jh.OWNER_NAME)
        self.assertEqual(tuple(CASES["legacy_names"]), jh.LEGACY_NAMES)
        ids = [c["id"] for c in CASES["cases"]]
        self.assertEqual(len(ids), len(set(ids)))


class EnsureDetails(TmpHome):
    def test_second_ensure_keeps_created_by_product(self):
        os.makedirs(self.desk)
        first = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=FakeRunner())
        self.assertTrue(first["created_by_product"])
        second = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=FakeRunner())
        self.assertEqual(second["state"], "exists")
        self.assertTrue(second["created_by_product"], "the record remembers the product made it")

    def test_record_is_replaced_atomically_and_resolve_reads_it(self):
        os.makedirs(self.desk)
        rec = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=FakeRunner())
        leftovers = [n for n in os.listdir(self.state) if n != "home.json"]
        self.assertEqual(leftovers, [], "no temporary file left")
        self.assertEqual(jh.resolve(env=self.env, desktop=self.desk, state=self.state), (rec["path"], "recorded"))

    def test_resolve_does_not_open_or_list_the_desktop(self):
        os.makedirs(os.path.join(self.desk, "cysjavis"))
        os.chmod(self.desk, 0o311)          # search allowed, listing refused: resolve must still answer
        path, source = jh.resolve(env=self.env, desktop=self.desk, state=self.state)
        self.assertEqual((path, source), (os.path.join(self.desk, "cysjavis"), "found"))

    def test_an_evicted_folder_is_never_opened_for_its_spelling(self):
        os.makedirs(os.path.join(self.desk, "CYSjavis"))
        opened, listed = [], []
        real_open, real_dl, real_list = jh._fgetpath, jh._is_dataless, os.listdir
        jh._fgetpath = lambda p: opened.append(p)
        jh._is_dataless = lambda st: True
        os.listdir = lambda p=".": listed.append(p) or real_list(p)
        try:
            name = jh._stored_name(os.path.join(self.desk, "cysjavis"), "darwin")
        finally:
            jh._fgetpath, jh._is_dataless, os.listdir = real_open, real_dl, real_list
        self.assertEqual(name, "cysjavis", "the name asked for is kept")
        self.assertEqual(opened, [], "no open of an evicted folder")
        self.assertEqual(listed, [], "no listing of an evicted folder's parent either")

    def test_desktop_refuses_mkdir(self):
        os.makedirs(self.desk)
        os.chmod(self.desk, 0o555)
        rec = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=FakeRunner())
        self.assertEqual(rec["state"], "not-made")
        self.assertIsNone(rec["path"])
        self.assertIn("error", rec)

    def test_record_carries_cloud_observation(self):
        os.makedirs(self.desk)
        runner = FakeRunner()
        rec = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=runner)
        self.assertIn(rec["cloud"]["verdict"], ("none", "not-checked", "icloud", "onedrive", "cloud-folder"))


class SameFolder(TmpHome):
    def test_identity_not_text(self):
        a = os.path.join(self.tmp, "Work")
        os.makedirs(a)
        self.assertTrue(jh.same_folder(a, a + os.sep))
        self.assertTrue(jh.same_folder(a, os.path.join(self.tmp, ".", "Work")))
        link = os.path.join(self.tmp, "w-link")
        os.symlink(a, link)
        self.assertTrue(jh.same_folder(a, link))
        if volume_is_case_insensitive(self.tmp):
            self.assertTrue(jh.same_folder(a, os.path.join(self.tmp, "work")))
        b = os.path.join(self.tmp, "Other")
        os.makedirs(b)
        self.assertFalse(jh.same_folder(a, b))

    def test_absent_paths_compare_by_normalised_text(self):
        x = os.path.join(self.tmp, "nope", "A")
        self.assertTrue(jh.same_folder(x, x))
        self.assertFalse(jh.same_folder(x, os.path.join(self.tmp, "nope", "B")))
        self.assertFalse(jh.same_folder(x, os.path.join(self.tmp, "A")))

    def test_one_absent_one_present_is_different(self):
        a = os.path.join(self.tmp, "Here")
        os.makedirs(a)
        self.assertFalse(jh.same_folder(a, os.path.join(self.tmp, "Gone")))


# ── B3: the survey ──────────────────────────────────────────────────────────────────────────────────────────────────────
class Survey(TmpHome):
    def put(self, rel, data=b"x", mtime=None):
        p = os.path.join(self.home, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as fh:
            fh.write(data)
        if mtime is not None:
            os.utime(p, (mtime, mtime))
        return p

    def run_survey(self, **kw):
        out = os.path.join(self.state, "home")
        kw.setdefault("cloud", {})
        kw.setdefault("volumes_root", os.path.join(self.tmp, "Volumes"))
        kw.setdefault("work_folder", os.path.join(self.desk, "cysjavis"))
        return jh.survey(self.home, out_dir=out, **kw)

    def test_kinds_rows_and_skips(self):
        self.put("Papers/a.pdf", b"x" * 300)
        self.put("Papers/b.docx", b"x" * 20)
        self.put("Talks/t.pptx")
        self.put("Sheets/s.xlsx")
        self.put("Pics/p.heic")
        self.put("Notes/n.md")
        self.put("Proj/.git/HEAD")
        self.put("Proj/src/main.rs")
        self.put("Proj/node_modules/m/index.js")
        self.put("Other/x.bin")
        self.put(".hidden/secret.pdf")
        self.put("Library/Caches/c.pdf")
        self.put("Desktop/cysjavis/already.pdf")
        cache = os.path.join(self.home, "Build", "target")
        os.makedirs(cache)
        with open(os.path.join(cache, "CACHEDIR.TAG"), "w", encoding="utf-8") as fh:
            fh.write("Signature: 8a477f597d28d172789f06886806bc55")
        self.put("Build/target/out.pdf")
        s = self.run_survey()
        rows = s["rows"]
        paths = sorted(r["path"] for r in rows)
        self.assertEqual(paths, sorted(["~/Papers/a.pdf", "~/Papers/b.docx", "~/Talks/t.pptx", "~/Sheets/s.xlsx",
                                        "~/Pics/p.heic", "~/Notes/n.md", "~/Proj"]))
        kinds = {r["path"]: r["kind"] for r in rows}
        self.assertEqual(kinds["~/Papers/a.pdf"], "papers and books")
        self.assertEqual(kinds["~/Papers/b.docx"], "documents")
        self.assertEqual(kinds["~/Talks/t.pptx"], "slides")
        self.assertEqual(kinds["~/Sheets/s.xlsx"], "sheets")
        self.assertEqual(kinds["~/Pics/p.heic"], "images")
        self.assertEqual(kinds["~/Notes/n.md"], "notes")
        self.assertEqual(kinds["~/Proj"], "code projects")
        self.assertEqual(sorted(r["n"] for r in rows), list(range(1, len(rows) + 1)))
        a = [r for r in rows if r["path"] == "~/Papers/a.pdf"][0]
        self.assertEqual(a["size"], 300)
        self.assertIn("why", a)
        self.assertEqual(s["other_files"], 1)
        skipped = {x["name"]: x["reason"] for x in s["not_surveyed"]}
        self.assertIn(".hidden", skipped)
        self.assertIn("Library", skipped)

    def test_never_opens_a_file(self):
        p = self.put("Papers/locked.pdf", b"x" * 10)
        os.chmod(p, 0)
        s = self.run_survey()
        self.assertEqual([r["path"] for r in s["rows"]], ["~/Papers/locked.pdf"])

    def test_cloud_roots_skipped_by_default_and_walked_on_yes(self):
        self.put("Desktop/old.pdf")
        self.put("Documents/thesis.docx")
        s = self.run_survey(cloud={"Desktop": "icloud", "Documents": "icloud"})
        self.assertEqual(s["rows"], [])
        skipped = {x["name"]: x["reason"] for x in s["not_surveyed"]}
        self.assertIn("cloud-managed", skipped["Desktop"])
        self.assertIn("2026-10-27", skipped["Documents"])
        s2 = self.run_survey(cloud={"Desktop": "icloud", "Documents": "icloud"}, include=["Documents"])
        self.assertEqual([r["path"] for r in s2["rows"]], ["~/Documents/thesis.docx"])
        self.assertNotIn("Documents", {x["name"] for x in s2["not_surveyed"]})

    def test_volumes_by_name_and_size_only(self):
        vol = os.path.join(self.tmp, "Volumes", "Ext")
        os.makedirs(vol)
        with open(os.path.join(vol, "big.pdf"), "w", encoding="utf-8") as fh:
            fh.write("x")
        s = self.run_survey()
        self.assertEqual([v["name"] for v in s["volumes"]], ["Ext"])
        self.assertFalse(s["volumes"][0]["walked"])
        self.assertIn("total_bytes", s["volumes"][0])
        self.assertEqual(s["rows"], [])
        s2 = self.run_survey(include=[vol])
        self.assertTrue([v for v in s2["volumes"] if v["name"] == "Ext"][0]["walked"])
        self.assertEqual([r["path"] for r in s2["rows"]], [os.path.join(vol, "big.pdf")])

    def test_budget_cut_is_said_not_guessed(self):
        for i in range(400):
            self.put("Many/f%03d.pdf" % i)
        s = self.run_survey(budget=0.0)
        cut = [r for r in s["roots"] if r["name"] == "Many"][0]
        self.assertTrue(cut["status"].startswith("CUT"), cut)
        self.assertTrue(s["partial"])

    def test_dataless_is_flagged_not_opened(self):
        p = self.put("Papers/evicted.pdf")
        real = jh._is_dataless
        try:
            jh._is_dataless = lambda st, path=p: getattr(st, "st_ino", None) == os.lstat(path).st_ino
            s = self.run_survey()
        finally:
            jh._is_dataless = real
        self.assertTrue(s["rows"][0]["dataless"])

    def test_output_files_are_private_and_screen_is_short(self):
        self.put("Papers/a.pdf")
        s = self.run_survey()
        for key in ("json_path", "md_path"):
            mode = stat.S_IMODE(os.stat(s[key]).st_mode)
            self.assertEqual(mode, 0o600, key)
        with open(s["json_path"], encoding="utf-8") as fh:
            self.assertEqual(json.load(fh)["rows"][0]["path"], "~/Papers/a.pdf")
        line = jh.survey_screen_line(s)
        self.assertNotIn("\n", line)
        self.assertIn(s["md_path"], line)
        self.assertLess(len(line), 400)

    def test_symlinks_are_not_followed(self):
        target = os.path.join(self.tmp, "outside")
        os.makedirs(target)
        with open(os.path.join(target, "x.pdf"), "w", encoding="utf-8") as fh:
            fh.write("x")
        os.symlink(target, os.path.join(self.home, "Linked"))
        s = self.run_survey()
        self.assertEqual(s["rows"], [])
        self.assertIn("link", {x["name"]: x["reason"] for x in s["not_surveyed"]}["Linked"])

    def test_a_work_folder_at_the_top_of_home_is_not_surveyed(self):
        self.put("Work/a.pdf")
        self.put("Other/b.pdf")
        s = self.run_survey(work_folder=os.path.join(self.home, "Work"))
        self.assertEqual([r["path"] for r in s["rows"]], ["~/Other/b.pdf"])
        self.assertEqual({x["name"]: x["reason"] for x in s["not_surveyed"]}["Work"], "the work folder itself")

    def test_a_code_project_deeper_down_is_one_row(self):
        self.put("Code/proj2/.git/HEAD")
        self.put("Code/proj2/notes.md")
        self.put("Code/loose.md")
        s = self.run_survey()
        self.assertEqual(sorted(r["path"] for r in s["rows"]), ["~/Code/loose.md", "~/Code/proj2"])

    def test_budget_is_checked_before_each_folder_not_only_every_200_entries(self):
        self.put("Few/a.pdf")
        s = self.run_survey(budget=0.0)
        self.assertTrue([r for r in s["roots"] if r["name"] == "Few"][0]["status"].startswith("CUT"))
        self.assertEqual(s["rows"], [], "a cut root gives no rows it did not reach")


# ── B4: the doctor ──────────────────────────────────────────────────────────────────────────────────────────────────────
SWAP_FULL = "total = 67584.00M  used = 66705.25M  free = 878.75M  (encrypted)"
SWAP_LOW = "total = 2048.00M  used = 100.00M  free = 1948.00M  (encrypted)"
PMSET_CUSTOM = """Battery Power:
 sleep                1
 displaysleep         2
AC Power:
 sleep                0
 displaysleep         10
"""
PMSET_CUSTOM_AC_SLEEPS = """AC Power:
 sleep                30
 displaysleep         10
"""
ASSERTIONS_NONE = """Assertion status system-wide:
   PreventUserIdleSystemSleep     0
   PreventSystemSleep             0
Listed by owning process:
"""
ASSERTIONS_CAF = """Assertion status system-wide:
   PreventUserIdleSystemSleep     1
Listed by owning process:
   pid 4242(caffeinate): [0x0001] 00:01:00 PreventSystemSleep named: "caffeinate command-line tool"
   pid 77(claude): [0x0002] 00:02:00 PreventUserIdleSystemSleep named: "x"
"""
TOP_MEM = """PID    COMMAND          MEM
383    fseventsd        112G
900    claude           2048M
1      launchd          30M
"""


class Doctor(TmpHome):
    def darwin_runner(self, swap=SWAP_LOW, custom=PMSET_CUSTOM, assertions=ASSERTIONS_NONE, status=None):
        st = status if status is not None else {"surfaces": [], "cycle_jobs": {"recent": []}}
        return FakeRunner({
            ("sysctl", "-n", "vm.swapusage"): (0, swap),
            ("sysctl", "-n", "kern.memorystatus_level"): (0, "54"),
            ("pmset", "-g", "custom"): (0, custom),
            ("pmset", "-g", "assertions"): (0, assertions),
            "top": (0, TOP_MEM),
            ("mdutil", "-s", "/"): (0, "/:\n\tIndexing enabled. \n"),
            ("sysctl", "-n", "kern.tty.ptmx_max"): (0, "511"),
            ("sysctl", "-n", "kern.maxprocperuid"): (0, "10666"),
            ("cys", "status", "--json"): (0, json.dumps(st)),
            ("ps", "-axo", "rss=,comm="): (0, " 900 /usr/sbin/launchd\n117440512 /usr/sbin/fseventsd\n"
                                                 "2097152 /Users/x/.local/bin/claude\n"),
            "ps": (0, "  PID\n" + "\n".join(str(i) for i in range(1, 101)) + "\n"),
            "defaults": (1, "does not exist"),
        })

    def items(self, runner, **kw):
        kw.setdefault("platform", "darwin")
        kw.setdefault("home", self.home)
        kw.setdefault("state", self.state)
        kw.setdefault("env", self.env)
        kw.setdefault("dev_root", os.path.join(self.tmp, "dev"))
        kw.setdefault("ptys", 101)
        return {i["id"]: i for i in jh.doctor(runner=runner, **kw)}

    def test_seven_items_never_fail(self):
        its = self.items(self.darwin_runner(swap=SWAP_FULL))
        self.assertEqual(sorted(its), ["D-1", "D-2", "D-3", "D-4", "D-5", "D-6", "D-7"])
        for i in its.values():
            self.assertIn(i["status"], ("OK", "WARN", "SKIP"), i)
            for k in ("name", "detail", "action"):
                self.assertIsInstance(i[k], str)

    def test_memory_swap_full_warns_and_names_top_holders(self):
        i = self.items(self.darwin_runner(swap=SWAP_FULL))["D-2"]
        self.assertEqual(i["status"], "WARN")
        self.assertIn("fseventsd", i["detail"])
        self.assertIn("98.7", i["detail"])
        self.assertIn("resident", i["detail"])
        ok = self.items(self.darwin_runner(swap=SWAP_LOW))["D-2"]
        self.assertEqual(ok["status"], "OK")

    def test_slow_probes_only_with_deep(self):
        r = self.darwin_runner(swap=SWAP_FULL)
        self.items(r)
        self.assertFalse([c for c in r.calls if c[0] in ("top", "du")], "the plain doctor runs neither top nor du")
        os.makedirs(os.path.join(self.home, ".cys", "state"))
        r2 = self.darwin_runner(swap=SWAP_FULL)
        r2.answers["du"] = (0, "2048\t%s\n" % os.path.join(self.home, ".cys", "state"))
        its = self.items(r2, deep=True)
        self.assertIn("footprint", its["D-2"]["detail"])
        self.assertIn("fseventsd 112G", its["D-2"]["detail"])
        self.assertIn("seat scratch", its["D-1"]["detail"])
        self.assertTrue([c for c in r2.calls if c[0] == "top"])

    def test_sleep_reads_settings_and_holders(self):
        i = self.items(self.darwin_runner(assertions=ASSERTIONS_CAF))["D-3"]
        self.assertIn("caffeinate", i["detail"])
        self.assertIn("battery", i["detail"].lower())
        w = self.items(self.darwin_runner(custom=PMSET_CUSTOM_AC_SLEEPS, assertions=ASSERTIONS_NONE))["D-3"]
        self.assertEqual(w["status"], "WARN")
        self.assertIn("30", w["detail"])

    def test_sleep_never_on_ac_is_ok_and_sleep_with_a_holder_is_ok(self):
        self.assertEqual(self.items(self.darwin_runner(custom=PMSET_CUSTOM, assertions=ASSERTIONS_NONE))["D-3"]["status"],
                         "OK")
        self.assertEqual(self.items(self.darwin_runner(custom=PMSET_CUSTOM_AC_SLEEPS,
                                                       assertions=ASSERTIONS_CAF))["D-3"]["status"], "OK")

    def test_work_folder_cloud_is_observed_and_no_choice_is_offered(self):
        os.makedirs(os.path.join(self.desk, "cysjavis"))
        r = self.darwin_runner()
        r.answers[("defaults", "read", "com.apple.finder", "FXICloudDriveDesktop")] = (0, "1\n")
        i = self.items(r)["D-4"]
        self.assertEqual(i["status"], "WARN")
        self.assertIn("iCloud", i["detail"])
        self.assertIn("2026-09-30", i["action"])
        for word in ("keep downloaded", ".nosync", "move the folder", "turn off"):
            self.assertNotIn(word, (i["detail"] + i["action"]).lower(), "no iCloud proposal (owner rule 09-30)")

    def test_disk_measures_records_by_stat(self):
        lane = os.path.join(self.home, ".local", "state", "cys-dept-x")
        os.makedirs(lane)
        with open(os.path.join(lane, "transcripts.db"), "wb") as fh:
            fh.write(b"x" * 4096)
        i = self.items(self.darwin_runner())["D-1"]
        self.assertIn("free", i["detail"])
        self.assertIn("screen records", i["detail"])
        self.assertEqual(i["values"]["records_bytes"], 4096)

    def test_limits_and_seat_start(self):
        now = time.time()
        st = {"surfaces": [{"role": "worker", "created_at": now - 100, "awakened_at": now - 60}],
              "cycle_jobs": {"recent": [{"secs": 40, "rc": 0}, {"secs": 301, "rc": 1}]}}
        its = self.items(self.darwin_runner(status=st), ptys=450)
        self.assertEqual(its["D-6"]["status"], "WARN")
        self.assertIn("450", its["D-6"]["detail"])
        self.assertIn("40", its["D-7"]["detail"])
        self.assertIn("301", its["D-7"]["detail"])

    def test_missing_tools_are_skip_not_ok(self):
        its = self.items(FakeRunner())
        for k in ("D-2", "D-3", "D-5", "D-7"):
            self.assertEqual(its[k]["status"], "SKIP", k)

    def test_windows_is_not_measured_and_says_so(self):
        its = self.items(FakeRunner(), platform="win32")
        for k in ("D-2", "D-3", "D-5"):
            self.assertEqual(its[k]["status"], "SKIP")
            self.assertIn("not measured", its[k]["detail"])

    def test_budget_spent_is_skip(self):
        its = self.items(self.darwin_runner(), budget=0.0)
        skipped = [k for k, v in its.items() if v["status"] == "SKIP" and "budget" in v["detail"]]
        self.assertGreaterEqual(len(skipped), 5)

    def test_doctor_json_cli_shape(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = jh.main(["doctor", "--json", "--budget", "0"], runner=FakeRunner(), env=self.env)
        self.assertEqual(rc, 0)
        d = json.loads(buf.getvalue())
        self.assertEqual(len(d["items"]), 7)


# ── B5: consented actions ───────────────────────────────────────────────────────────────────────────────────────────────
class ActionsBase(TmpHome):
    """The rig of the action tests (one lane with a real screen-record file, a fake runner) - no test of its own."""

    def setUp(self):
        super().setUp()
        self.lane = os.path.join(self.home, ".local", "state", "cys-dept-x")
        os.makedirs(self.lane)
        import sqlite3
        c = sqlite3.connect(os.path.join(self.lane, "transcripts.db"))
        c.execute("CREATE TABLE lines(id INTEGER PRIMARY KEY, ts REAL NOT NULL, surface_id INTEGER NOT NULL, role TEXT, "
                  "title TEXT, line TEXT NOT NULL)")
        now = time.time()
        for i in range(50):
            c.execute("INSERT INTO lines(ts, surface_id, line) VALUES (?, 1, ?)", (now - (50 - i) * 86400 / 5, "l%d" % i))
        c.commit()
        c.close()
        self.runner = FakeRunner({("cys", "doctor", "--json"): (0, json.dumps({"summary": {"fail": 0}, "items": []})),
                                  ("cys", "status", "--json"): (0, json.dumps({"surfaces": []})),
                                  ("pmset", "-g", "assertions"): (0, ASSERTIONS_NONE)})

    def ledger(self):
        p = os.path.join(self.state, "home", "optimise-ledger.jsonl")
        if not os.path.exists(p):
            return []
        with open(p, encoding="utf-8") as fh:
            return [json.loads(x) for x in fh if x.strip()]

    def call(self, argv, env=None):
        buf = io.StringIO()
        e = dict(self.env)
        e.update(env or {})
        with contextlib.redirect_stdout(buf):
            rc = jh.main(argv, runner=self.runner, env=e, platform="darwin", home=self.home)
        return rc, buf.getvalue()


class Actions(ActionsBase):
    def test_list_names_held_and_manual_actions(self):
        rc, out = self.call(["actions", "--json"])
        self.assertEqual(rc, 0)
        acts = {a["key"]: a for a in json.loads(out)["actions"]}
        self.assertEqual(acts["H3"]["kind"], "held")
        self.assertIn("2026-09-30", acts["H3"]["why"])
        self.assertEqual(acts["H5"]["kind"], "held")
        self.assertIn("owner's word", acts["H5"]["why"])
        self.assertEqual(acts["H1"]["kind"], "manual")
        self.assertEqual(acts["H2"]["kind"], "manual")
        self.assertEqual(acts["A1"]["kind"], "apply")
        self.assertEqual(acts["A2"]["kind"], "apply")
        self.assertEqual(sorted(a["n"] for a in acts.values()), list(range(1, len(acts) + 1)))

    def test_apply_needs_yes(self):
        rc, out = self.call(["apply", "A2", "--gib", "1"])
        self.assertEqual(rc, 2)
        self.assertEqual(self.ledger(), [])
        self.assertFalse(os.path.exists(os.path.join(self.lane, "recall-cap.json")))

    def test_held_and_manual_are_never_applied(self):
        for key in ("H3", "H5", "H1", "H2"):
            rc, out = self.call(["apply", key, "--yes"])
            self.assertEqual(rc, 2, key)
        self.assertEqual(self.ledger(), [])

    def test_in_a_seat_the_owner_approves_through_the_feed(self):
        self.runner.answers["cys"] = (2, "denied")
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"], env={"CYS_SURFACE_ID": "7"})
        self.assertEqual(rc, 2)
        self.assertTrue(any(c[:3] == ["cys", "feed", "push"] for c in self.runner.calls))
        self.assertFalse(os.path.exists(os.path.join(self.lane, "recall-cap.json")))
        self.runner.answers["cys"] = (0, "allowed")
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"], env={"CYS_SURFACE_ID": "7"})
        self.assertEqual(rc, 0, out)
        self.assertTrue(os.path.exists(os.path.join(self.lane, "recall-cap.json")))

    def test_a2_writes_cap_with_horizon_and_undo_removes_it(self):
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual(rc, 0, out)
        with open(os.path.join(self.lane, "recall-cap.json"), encoding="utf-8") as fh:
            cap = json.load(fh)
        self.assertEqual(cap["max_bytes"], 1 << 30)
        # the daemon prunes by AGE: the cap is turned into days at apply time. This lane's 10 days fit under 1 GiB many
        # times over, so the cap keeps the daemon's own 30 days (FIX 1 H6: never clamped to the lane's current span - the
        # old expectation here, <= 10 days, was that data-loss clamp written into a test).
        self.assertEqual(cap["retain_days"], 30.0)
        rows = {}
        for r in self.ledger():                     # FIX 1 H3: recorded first (pending), completed under the same id
            rows.setdefault(r["id"], {}).update(r)
        self.assertEqual(len(rows), 1)
        row = list(rows.values())[0]
        self.assertEqual(row["action"], "A2")
        self.assertEqual(row["result"], "applied")
        self.assertIn("before", row)
        self.assertIn("after", row)
        self.assertIn("days_kept", json.dumps(row["params"]))
        rc, out = self.call(["undo", row["id"]])
        self.assertEqual(rc, 0, out)
        self.assertFalse(os.path.exists(os.path.join(self.lane, "recall-cap.json")))
        self.assertEqual(self.ledger()[-1]["result"], "undone")

    def test_a2_days_follow_the_measured_rate(self):
        lane = {"lane": "cys-dept-x", "dir": self.lane, "path": os.path.join(self.lane, "transcripts.db"),
                "bytes": 30 << 30, "used_bytes": 30 << 30, "span_days": 30.0, "bytes_per_day": 1 << 30}
        real = jh.records
        jh.records = lambda home, platform=None: [dict(lane)]
        try:
            rc, out = self.call(["apply", "A2", "--gib", "2", "--yes"])
            self.assertEqual(rc, 0, out)
            with open(os.path.join(self.lane, "recall-cap.json"), encoding="utf-8") as fh:
                self.assertEqual(json.load(fh)["retain_days"], 2.0, "2 GiB at 1 GiB a day = 2 days")
            rc, out = self.call(["undo", self.ledger()[-1]["id"]])
            self.assertEqual(rc, 0, out)
            rc, out = self.call(["apply", "A2", "--gib", "0.25", "--yes"])
            self.assertEqual(rc, 0, out)
            with open(os.path.join(self.lane, "recall-cap.json"), encoding="utf-8") as fh:
                self.assertEqual(json.load(fh)["retain_days"], 1.0, "never below one day")
        finally:
            jh.records = real

    def test_a2_refuses_a_cap_below_the_floor(self):
        rc, out = self.call(["apply", "A2", "--gib", "0.01", "--yes"])
        self.assertEqual(rc, 2)

    def test_mismatch_after_undoes(self):
        seq = iter([(0, json.dumps({"summary": {"fail": 0}})), (0, json.dumps({"summary": {"fail": 1}}))])
        self.runner.answers[("cys", "doctor", "--json")] = None
        real = self.runner.__call__

        def runner(argv, timeout=None):
            if list(argv) == ["cys", "doctor", "--json"]:
                self.runner.calls.append(list(argv))
                return next(seq)
            return real(argv, timeout)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = jh.main(["apply", "A2", "--gib", "1", "--yes"], runner=runner, env=self.env, platform="darwin",
                         home=self.home)
        self.assertEqual(rc, 1)
        self.assertFalse(os.path.exists(os.path.join(self.lane, "recall-cap.json")))
        self.assertEqual(self.ledger()[-1]["result"], "undone-after-mismatch")

    def test_a1_writes_the_marker_the_daemon_reads_and_undo_removes_it(self):
        rc, out = self.call(["apply", "A1", "--yes", "--no-wait"])
        self.assertEqual(rc, 0, out)
        marker = os.path.join(self.state, "home", "power-assertion.json")
        self.assertTrue(os.path.exists(marker))
        self.assertEqual(json.load(open(marker, encoding="utf-8"))["mode"], "ac-only")
        rid = self.ledger()[-1]["id"]
        rc, out = self.call(["undo", rid])
        self.assertEqual(rc, 0)
        self.assertFalse(os.path.exists(marker))

    def test_a1_not_on_other_platforms(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = jh.main(["apply", "A1", "--yes"], runner=self.runner, env=self.env, platform="win32", home=self.home)
        self.assertEqual(rc, 2)
        self.assertIn("not measured", buf.getvalue())

    def test_one_at_a_time(self):
        lock = os.path.join(self.state, "home", "optimise.lock")
        os.makedirs(os.path.dirname(lock), exist_ok=True)
        import fcntl
        fh = open(lock, "a+")
        fcntl.flock(fh, fcntl.LOCK_EX | fcntl.LOCK_NB)
        try:
            rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        finally:
            fh.close()
        self.assertEqual(rc, 2)
        self.assertIn("another action", out)

    def test_one_at_a_time_without_fcntl(self):
        # Windows has no fcntl: the lock is msvcrt.locking on the same file; a held lock is a refusal, never a crash.
        from unittest import mock
        calls = []

        class FakeMsvcrt:
            LK_NBLCK = 2

            @staticmethod
            def locking(fd, mode, n):
                calls.append((mode, n))
                raise OSError(13, "held")
        with mock.patch.dict(sys.modules, {"fcntl": None, "msvcrt": FakeMsvcrt}):
            rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual((rc, calls), (2, [(2, 1)]), out)
        self.assertIn("another action", out)

    def test_builds_lists_rust_build_folders_and_deletes_nothing(self):
        root = os.path.join(self.tmp, "dev")
        t = os.path.join(root, "proj", "target")
        os.makedirs(os.path.join(t, "debug"))
        with open(os.path.join(t, "CACHEDIR.TAG"), "w", encoding="utf-8") as fh:
            fh.write("Signature: 8a477f597d28d172789f06886806bc55")
        with open(os.path.join(root, "proj", "Cargo.toml"), "w", encoding="utf-8") as fh:
            fh.write("[package]\n")
        os.makedirs(os.path.join(root, "other", "target"))           # no tag, no rustc info: not a build folder
        runner = FakeRunner({"du": (0, "4096\t%s\n" % t)})
        res = jh.builds(root, runner=runner, budget=10)
        self.assertEqual([b["path"] for b in res], [t])
        self.assertEqual(res[0]["bytes"], 4096 * 1024)
        self.assertEqual(res[0]["clean"], "cargo clean --manifest-path %s" % os.path.join(root, "proj", "Cargo.toml"))
        self.assertTrue(os.path.isdir(os.path.join(t, "debug")), "report only: nothing deleted")
        self.assertFalse([c for c in runner.calls if c[0] not in ("du",)], "no command but du")

    def test_horizon_table(self):
        rc, out = self.call(["records", "--json"])
        self.assertEqual(rc, 0)
        lanes = json.loads(out)["lanes"]
        self.assertEqual(len(lanes), 1)
        self.assertGreater(lanes[0]["span_days"], 9)
        self.assertIn("bytes_per_day", lanes[0])


# ── Sites that used to hard-code ~/Desktop/CYSjavis ─────────────────────────────────────────────────────────────────────
class Sites(TmpHome):
    def test_grill_gate_root_uses_the_resolver(self):
        import grill_gate
        rec = os.path.join(self.tmp, "rec")
        os.makedirs(rec)
        with open(os.path.join(self.state, "home.json"), "w", encoding="utf-8") as fh:
            json.dump({"v": 1, "path": rec}, fh)
        old = dict(os.environ)
        try:
            os.environ.pop("CYS_ROOT", None)
            os.environ["CYS_STATE_DIR"] = self.state
            self.assertEqual(grill_gate._cys_root(), rec)
            os.environ["CYS_ROOT"] = "/x/y"
            self.assertEqual(grill_gate._cys_root(), "/x/y")
        finally:
            os.environ.clear()
            os.environ.update(old)

    # A string literal that SETS the old default: "Desktop/CYSjavis...", "~/Desktop/CYSjavis...", f"Desktop/CYSjavis...",
    # or the join form "Desktop", "CYSjavis". Prose that mentions the old spelling (docstrings, measurements) is not a setter.
    OLD_DEFAULT = re.compile(r'''(?:\bf)?["'](?:~/)?Desktop/CYSjavis|["']Desktop["'],\s*["']CYSjavis["']''')
    OLD_LINES_AT_0151 = (  # the five setters at 67ff59c2 - positive controls for the pattern
        'return os.path.join(os.path.expanduser("~"), "Desktop", "CYSjavis")',
        'JAVIS_ROOT = os.environ.get("JAVIS_ROOT") or os.path.expanduser("~/Desktop/CYSjavis")',
        'SERENA_PROJECT = os.environ.get("CYS_SERENA_PROJECT") or os.path.expanduser("~/Desktop/CYSjavis")',
        'cands.append(os.path.join(home, "Desktop/CYSjavis/cys-harness-creator"))',
        'if disp and not cwd.replace("\\\\", "/").endswith(f"Desktop/CYSjavis/{disp}"):',
    )

    def test_no_site_hard_codes_the_old_default(self):
        for line in self.OLD_LINES_AT_0151:
            self.assertTrue(self.OLD_DEFAULT.search(line), "control: the pattern must catch " + line)
        self.assertFalse(self.OLD_DEFAULT.search("`/Users/x/Desktop/cysjavis` -> `/Users/x/Desktop/CYSjavis`"))
        hits = []
        for name in ("grill_gate.py", "javis_hud_bridge.py", "javis_preflight.py", "javis_org.py"):
            with open(os.path.join(BIN, name), encoding="utf-8") as fh:
                for i, line in enumerate(fh, 1):
                    if self.OLD_DEFAULT.search(line.split("#", 1)[0]):
                        hits.append("%s:%d" % (name, i))
        self.assertEqual(hits, [])

    def test_org_cwd_check_is_by_identity(self):
        import javis_org
        wf = os.path.join(self.desk, "CYSjavis")
        os.makedirs(wf)
        ok = javis_org.cwd_in_work_folder(os.path.join(self.desk, "CYSjavis", "dept-a"), "dept-a", work_folder=wf)
        self.assertTrue(ok)
        if volume_is_case_insensitive(self.tmp):
            self.assertTrue(javis_org.cwd_in_work_folder(os.path.join(self.desk, "cysjavis", "dept-a"), "dept-a",
                                                         work_folder=wf))
        self.assertFalse(javis_org.cwd_in_work_folder(os.path.join(self.tmp, "elsewhere", "dept-a"), "dept-a",
                                                      work_folder=wf))
        self.assertFalse(javis_org.cwd_in_work_folder(os.path.join(wf, "dept-b"), "dept-a", work_folder=wf))

    # The boot-critical census's two break modes (RULINGS AN2), with the bodies the census tests write: (i) the file cannot
    # run (a syntax error - NOT an ImportError); (ii) a failing answer (prints a line, exits 1 - SystemExit is not an
    # Exception). Every site keeps its output and its exit and falls back to its old rule; none dies at import
    # (preflight resolves SERENA_PROJECT at import time).
    BREAK_MODES = (("(i)", "def (:\n"),
                   ("(ii)", "import sys\nsys.stdout.write('t5a: failing answer\\n')\nsys.exit(1)\n"),
                   # FIX 1 (gemini r1 major 4 (3)): a resolver that answers with something that is not a path / not a
                   # verdict, and one that writes to stderr - the sites validate the answer and hold both streams
                   ("(iii)", "def work_folder(env=None):\n    return None\n"
                             "def same_folder(a, b, platform=None):\n    return None\n"),
                   ("(iv)", "import sys\nsys.stderr.write('t5a: noise on stderr\\n')\n"
                            "def work_folder(env=None):\n    return 'relative/path'\n"))

    def test_a_broken_resolver_never_breaks_a_site(self):
        default = os.path.join(self.home, "Desktop", "cysjavis")
        for mode, body in self.BREAK_MODES:
            b = os.path.join(self.tmp, "bin" + mode.strip("()"))
            os.makedirs(b)
            for n in os.listdir(BIN):
                if n.endswith(".py"):
                    shutil.copy2(os.path.join(BIN, n), os.path.join(b, n))
            with open(os.path.join(b, "javis_home.py"), "w", encoding="utf-8") as fh:
                fh.write(body)
            code = ("import json, os, sys; sys.path.insert(0, %r); import grill_gate, javis_hud_bridge, "
                    "javis_preflight, javis_org; print(json.dumps([grill_gate._cys_root(), javis_hud_bridge.JAVIS_ROOT, "
                    "javis_preflight.SERENA_PROJECT, javis_preflight._same_folder('/a', '/a'), "
                    "javis_org.cwd_in_work_folder(os.path.join(%r, 'dept-a'), 'dept-a')]))" % (b, default))
            env = {k: v for k, v in os.environ.items()
                   if k not in ("CYS_ROOT", "JAVIS_ROOT", "CYS_SERENA_PROJECT", "CYS_STATE_DIR", "PYTHONPATH")}
            env["HOME"] = self.home
            r = subprocess.run([sys.executable, "-B", "-c", code], capture_output=True, text=True, env=env,
                               cwd=self.tmp, timeout=120)
            self.assertEqual(r.returncode, 0, "%s %s" % (mode, r.stderr[-800:]))
            self.assertNotIn("t5a", r.stdout, mode)
            self.assertNotIn("t5a", r.stderr, mode)
            self.assertEqual(json.loads(r.stdout.strip().splitlines()[-1]), [default, default, default, True, True],
                             mode)


# ── FIX 1 (round/tickets-20261124/TICKET-S1-HOME-FIX1.md: codex-2 r1 REVISE 0/5/1 + gemini r1 REVISE 0/4/1) ──────────────
class Fix1Cloud(TmpHome):
    """H1: Desktop, Documents, Library/Mobile Documents and Library/CloudStorage are ALWAYS cloud - a lexical test, never a
    macOS setting; every entry point passes ONE boundary; a link is tested before anything follows it; nothing in a cloud
    root is listed, walked, measured or offered for cleanup without the owner's per-root yes on the survey."""

    def put(self, rel, data=b"x"):
        p = os.path.join(self.home, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as fh:
            fh.write(data)
        return p

    def tagged_target(self, proj):
        t = os.path.join(proj, "target")
        os.makedirs(os.path.join(t, "debug"))
        with open(os.path.join(t, "CACHEDIR.TAG"), "w", encoding="utf-8") as fh:
            fh.write("Signature: 8a477f597d28d172789f06886806bc55")
        with open(os.path.join(proj, "Cargo.toml"), "w", encoding="utf-8") as fh:
            fh.write("[package]\n")
        return t

    def survey(self, **kw):
        kw.setdefault("volumes_root", os.path.join(self.tmp, "Volumes"))
        kw.setdefault("work_folder", os.path.join(self.desk, "cysjavis"))
        return jh.survey(self.home, out_dir=os.path.join(self.state, "home"), **kw)

    def test_is_cloud_path_is_lexical_and_has_the_safe_io_shape(self):
        for rel in ("Desktop", "Desktop/x", "Documents/a/b", "Library/Mobile Documents", "Library/Mobile Documents/c",
                    "Library/CloudStorage/GoogleDrive-x/y"):
            self.assertTrue(jh.is_cloud_path(os.path.join(self.home, rel), home=self.home), rel)
        for rel in ("dev", "Library", "Library/Caches", "Desktopper", "Documents2"):
            self.assertFalse(jh.is_cloud_path(os.path.join(self.home, rel), home=self.home), rel)
        self.assertTrue(jh.is_cloud_path(os.path.join(self.home, "Documents", "never", "made"), home=self.home),
                        "no file system call: a path that does not exist is judged the same")

    def test_survey_never_walks_or_stats_desktop_or_documents_when_the_setting_cannot_be_read(self):
        self.put("Desktop/owner-private.pdf")
        self.put("Documents/owner-private.pdf")
        self.put("Papers/a.pdf")
        seen = []
        real = os.lstat

        def spy(p, *a, **k):
            seen.append(os.fspath(p))
            return real(p, *a, **k)
        os.lstat = spy
        try:
            s = self.survey(runner=FakeRunner({"defaults": (None, "timeout after 5 s")}))
        finally:
            os.lstat = real
        self.assertEqual([r["path"] for r in s["rows"]], ["~/Papers/a.pdf"])
        skipped = {x["name"]: x["reason"] for x in s["not_surveyed"]}
        self.assertIn("cloud", skipped["Desktop"])
        self.assertIn("cloud", skipped["Documents"])
        self.assertEqual([p for p in seen if jh.is_cloud_path(p, home=self.home)], [], "no lstat of or in a cloud root")

    def test_survey_include_through_a_link_into_a_cloud_root_is_refused(self):
        self.put("Desktop/owner-private.pdf")
        link = os.path.join(self.tmp, "outside-link")
        os.symlink(self.desk, link)
        s = self.survey(cloud={}, include=[link])
        self.assertEqual(s["rows"], [])
        self.assertTrue([x for x in s["not_surveyed"] if x["name"] == link and "cloud" in x["reason"]], s["not_surveyed"])

    def test_the_owners_yes_opens_that_root_only(self):
        self.put("Desktop/old.pdf")
        self.put("Documents/thesis.docx")
        s = self.survey(cloud={}, include=["Documents"])
        self.assertEqual([r["path"] for r in s["rows"]], ["~/Documents/thesis.docx"])

    def test_a_dataless_folder_is_not_listed_and_nothing_inside_is_probed(self):
        d = os.path.join(self.home, "Papers", "evicted")
        self.put("Papers/evicted/in.pdf")
        self.put("Papers/a.pdf")
        ino = os.lstat(d).st_ino
        scanned, probed = [], []
        real_dl, real_sd, real_lx = jh._is_dataless, os.scandir, os.path.lexists
        jh._is_dataless = lambda st: getattr(st, "st_ino", None) == ino
        os.scandir = lambda p=".": scanned.append(os.fspath(p)) or real_sd(p)
        os.path.lexists = lambda p: probed.append(os.fspath(p)) or real_lx(p)
        try:
            s = self.survey(cloud={})
        finally:
            jh._is_dataless, os.scandir, os.path.lexists = real_dl, real_sd, real_lx
        self.assertNotIn(d, scanned, "an evicted folder is never listed")
        self.assertEqual([p for p in probed if p.startswith(d + os.sep)], [], "nothing inside it is probed")
        self.assertEqual([r["path"] for r in s["rows"]], ["~/Papers/a.pdf"])
        self.assertTrue([x for x in s["not_surveyed"] if x["name"] == d and "dataless" in x["reason"]], s["not_surveyed"])

    def test_builds_never_follows_a_link_into_a_cloud_root(self):
        cloudproj = os.path.join(self.home, "Library", "Mobile Documents", "proj")
        self.tagged_target(cloudproj)
        root = os.path.join(self.home, "dev")
        os.makedirs(root)
        os.symlink(cloudproj, os.path.join(root, "linked"))
        runner = FakeRunner({"du": (0, "4\tx\n")})
        res = jh.builds(root, runner=runner, budget=10, home=self.home)
        self.assertEqual([b for b in res if b.get("path")], [])
        self.assertEqual(runner.calls, [], "no du of anything in a cloud root")
        self.assertNotIn("cargo clean", json.dumps(res), "no cleanup suggestion for a cloud path")

    def test_builds_refuses_a_root_in_a_cloud_root_directly_or_through_links(self):
        inside = os.path.join(self.home, "Documents", "dev")
        self.tagged_target(os.path.join(inside, "p"))
        os.symlink(inside, os.path.join(self.tmp, "devlink"))
        os.symlink(os.path.join(self.home, "Documents"), os.path.join(self.tmp, "docs"))
        runner = FakeRunner({"du": (0, "4\tx\n")})
        for root in (inside, os.path.join(self.tmp, "devlink"), os.path.join(self.tmp, "docs", "dev")):
            res = jh.builds(root, runner=runner, budget=10, home=self.home)
            self.assertEqual(len(res), 1, root)
            self.assertIn("cloud", res[0].get("refused", ""), root)
        self.assertEqual(runner.calls, [])

    def test_ensure_never_follows_or_opens_a_link_into_a_cloud_root(self):
        work = os.path.join(self.home, "Library", "Mobile Documents", "work")
        os.makedirs(work)
        os.makedirs(self.desk)
        os.symlink(work, os.path.join(self.desk, "cysjavis"))
        opened, listed = [], []
        real_open, real_list = os.open, os.listdir
        os.open = lambda p, *a, **k: opened.append(os.fspath(p)) or real_open(p, *a, **k)
        os.listdir = lambda p=".": listed.append(os.fspath(p)) or real_list(p)
        try:
            rec = jh.ensure(env=self.env, desktop=self.desk, state=self.state, runner=FakeRunner(), platform="darwin")
        finally:
            os.open, os.listdir = real_open, real_list
        self.assertEqual((rec["state"], rec["path"]), ("blocked-by-link", None))
        self.assertEqual([p for p in opened if p.startswith(work) or p.startswith(self.desk)], [])
        self.assertEqual([p for p in listed if jh.is_cloud_path(p, home=self.home)], [], "the Desktop is never listed")

    def test_the_stored_spelling_never_lists_the_desktop(self):
        os.makedirs(os.path.join(self.desk, "CYSjavis"))
        listed = []
        real_list, real_fg = os.listdir, jh._fgetpath
        os.listdir = lambda p=".": listed.append(os.fspath(p)) or real_list(p)
        jh._fgetpath = lambda p: None                     # F_GETPATH unavailable
        try:
            name = jh._stored_name(os.path.join(self.desk, "cysjavis"), "darwin")
        finally:
            os.listdir, jh._fgetpath = real_list, real_fg
        self.assertEqual(listed, [])
        self.assertIn(name, ("cysjavis", "CYSjavis"))

    def test_doctor_names_the_cloud_root_by_place_when_the_setting_cannot_be_read(self):
        os.makedirs(os.path.join(self.desk, "cysjavis"))
        its = {i["id"]: i for i in jh.doctor(runner=FakeRunner({"defaults": (None, "timeout after 5 s")}), platform="darwin",
                                              home=self.home, state=self.state, env=self.env, budget=10)}
        self.assertEqual(its["D-4"]["status"], "WARN", its["D-4"])
        self.assertIn("cloud", its["D-4"]["detail"])


class Fix1StartPath(TmpHome):
    """H2: <state>/home.json is read as a regular file only - no blocking open, no link followed, a byte cap; any failure
    is 'no record' and the start goes on. The same at the real start sites (preflight import, grill's root, the HUD bridge)."""

    def setUp(self):
        super().setUp()
        os.makedirs(os.path.join(self.desk, "cysjavis"))
        self.rec = os.path.join(self.state, "home.json")

    def resolve_within(self, seconds=5.0):
        res = {}
        th = threading.Thread(target=lambda: res.update(r=jh.resolve(env=self.env, desktop=self.desk, state=self.state)),
                              daemon=True)
        th.start()
        th.join(seconds)
        if th.is_alive():                                  # release the blocked reader so the test process can go on
            with contextlib.suppress(OSError):
                os.close(os.open(self.rec, os.O_WRONLY | os.O_NONBLOCK))
            th.join(2)
            self.fail("resolve blocked on %s" % self.rec)
        return res["r"]

    def test_a_fifo_is_no_record(self):
        os.mkfifo(self.rec)
        self.assertEqual(self.resolve_within(), (os.path.join(self.desk, "cysjavis"), "found"))

    def test_a_link_is_no_record(self):
        os.makedirs(os.path.join(self.tmp, "x"))
        other = os.path.join(self.tmp, "other.json")
        with open(other, "w", encoding="utf-8") as fh:
            json.dump({"v": 1, "path": os.path.join(self.tmp, "x")}, fh)
        os.symlink(other, self.rec)
        self.assertEqual(self.resolve_within()[1], "found")

    def test_a_huge_file_is_no_record(self):
        os.makedirs(os.path.join(self.tmp, "x"))
        with open(self.rec, "w", encoding="utf-8") as fh:
            json.dump({"v": 1, "path": os.path.join(self.tmp, "x"), "pad": "x" * (2 << 20)}, fh)
        self.assertEqual(self.resolve_within()[1], "found")

    def test_the_real_start_sites_go_on_with_a_fifo_record(self):
        os.mkfifo(self.rec)
        env = {k: v for k, v in os.environ.items()
               if k not in ("CYS_ROOT", "JAVIS_ROOT", "CYS_SERENA_PROJECT", "PYTHONPATH")}
        env.update(HOME=self.home, CYS_STATE_DIR=self.state)
        for code in ("import javis_preflight", "import grill_gate; grill_gate._cys_root()", "import javis_hud_bridge"):
            p = subprocess.Popen([sys.executable, "-B", "-c", "import sys; sys.path.insert(0, %r); %s" % (BIN, code)],
                                 env=env, cwd=self.tmp, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            try:
                _out, err = p.communicate(timeout=20)
            except subprocess.TimeoutExpired:
                p.kill()
                p.communicate()
                self.fail("%s blocked on a FIFO record" % code)
            self.assertEqual(p.returncode, 0, "%s: %s" % (code, err[-600:]))


class Fix1Actions(ActionsBase):
    """H3 record first; H4 only the newest choice is undone; H6 the kept days come from the cap and the rate against the
    daemon's 30-day default, never from a lane's current span."""

    def folded(self):
        rows = {}
        for r in self.ledger():
            rows.setdefault(r["id"], {}).update(r)
        return rows

    def fixed_lanes(self, *specs):
        lanes = []
        for name, span, bpd in specs:
            d = os.path.join(self.home, ".local", "state", name)
            os.makedirs(d, exist_ok=True)
            lanes.append({"lane": name, "dir": d, "path": os.path.join(d, "transcripts.db"), "bytes": int(span * bpd),
                          "used_bytes": int(span * bpd), "span_days": span, "bytes_per_day": bpd})
        real = jh.records
        jh.records = lambda home, platform=None: [dict(x) for x in lanes]
        self.addCleanup(setattr, jh, "records", real)
        return [x["dir"] for x in lanes]

    def cap(self, d):
        p = os.path.join(d, "recall-cap.json")
        return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else None

    def test_h6_a_young_lane_is_never_cut_at_its_current_span(self):
        (d,) = self.fixed_lanes(("cys-young", 2.0, 1 << 30))
        rc, out = self.call(["apply", "A2", "--gib", "7", "--yes"])
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.cap(d)["retain_days"], 7.0, "7 GiB at 1 GiB a day = 7 days, not the lane's 2 days")

    def test_h6_a_slow_lane_keeps_the_daemons_30_days(self):
        (d,) = self.fixed_lanes(("cys-slow", 10.0, 1 << 20))
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.cap(d)["retain_days"], 30.0, "the cap never keeps less than the daemon would anyway")

    def test_h3_a_second_lane_failure_restores_the_first_and_is_recorded(self):
        d1, d2 = self.fixed_lanes(("cys-a", 30.0, 1 << 30), ("cys-b", 30.0, 1 << 30))
        real = jh._write_atomic

        def fail_on_b(path, text, mode=0o644):
            if path.startswith(d2):
                raise OSError(28, "No space left on device")
            return real(path, text, mode)
        jh._write_atomic = fail_on_b
        try:
            rc, out = self.call(["apply", "A2", "--gib", "2", "--yes"])
        finally:
            jh._write_atomic = real
        self.assertNotEqual(rc, 0, out)
        self.assertEqual((self.cap(d1), self.cap(d2)), (None, None), "no cap of a failed action stays in force")
        rows = list(self.folded().values())
        self.assertEqual(len(rows), 1, rows)
        self.assertEqual(sorted(f["path"] for f in rows[0]["undo"]["files"]),
                         sorted(os.path.join(d, "recall-cap.json") for d in (d1, d2)))
        self.assertNotEqual(rows[0]["result"], "applied")

    def test_h3_a_crash_mid_way_leaves_a_row_that_undo_completes(self):
        d1, d2 = self.fixed_lanes(("cys-a", 30.0, 1 << 30), ("cys-b", 30.0, 1 << 30))
        real = jh._write_atomic

        def die_on_b(path, text, mode=0o644):
            if path.startswith(d2):
                raise KeyboardInterrupt("the process stops here")
            return real(path, text, mode)
        jh._write_atomic = die_on_b
        try:
            with self.assertRaises(KeyboardInterrupt):
                self.call(["apply", "A2", "--gib", "2", "--yes"])
        finally:
            jh._write_atomic = real
        self.assertIsNotNone(self.cap(d1), "the first lane was capped before the stop")
        rows = list(self.folded().values())
        self.assertEqual(len(rows), 1, "the action was recorded BEFORE its first cap")
        rc, out = self.call(["undo", rows[0]["id"]])
        self.assertEqual(rc, 0, out)
        self.assertEqual((self.cap(d1), self.cap(d2)), (None, None))

    def test_h3_a_failed_final_ledger_line_keeps_the_action_undoable(self):
        (d,) = self.fixed_lanes(("cys-a", 30.0, 1 << 30))
        real = jh._append_line

        def fail_the_completion(path, obj):          # the line that says the action is applied cannot be written
            if obj.get("result") == "applied":
                raise OSError(28, "No space left on device")
            return real(path, obj)
        jh._append_line = fail_the_completion
        try:
            rc, out = self.call(["apply", "A2", "--gib", "2", "--yes"])
        finally:
            jh._append_line = real
        rows = list(self.folded().values())
        self.assertEqual(len(rows), 1, out)
        rc, out = self.call(["undo", rows[0]["id"]])
        self.assertEqual(rc, 0, out)
        self.assertIsNone(self.cap(d))

    def test_h4_only_the_newest_choice_is_undone_and_nothing_comes_back(self):
        (d,) = self.fixed_lanes(("cys-a", 30.0, 1 << 30))
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual(rc, 0, out)
        a = list(self.folded())[-1]
        rc, out = self.call(["apply", "A2", "--gib", "7", "--yes"])
        self.assertEqual(rc, 0, out)
        b = [k for k in self.folded() if k != a][-1]
        rc, out = self.call(["undo", a])
        self.assertEqual(rc, 2, out)
        self.assertIn("newer", out)
        self.assertEqual(self.cap(d)["retain_days"], 7.0, "the owner's last choice stays live")
        rc, out = self.call(["undo", b])
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.cap(d)["retain_days"], 1.0, "undoing B brings back A, the choice before it")
        rc, out = self.call(["undo", a])
        self.assertEqual(rc, 0, out)
        self.assertIsNone(self.cap(d))
        rc, out = self.call(["undo", b])
        self.assertEqual(rc, 2, out)
        self.assertIsNone(self.cap(d), "nothing is resurrected")

    def test_h4_undo_refuses_a_file_changed_since(self):
        (d,) = self.fixed_lanes(("cys-a", 30.0, 1 << 30))
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual(rc, 0, out)
        with open(os.path.join(d, "recall-cap.json"), "w", encoding="utf-8") as fh:
            fh.write('{"retain_days": 9, "time": "by hand"}\n')
        rc, out = self.call(["undo", list(self.folded())[-1]])
        self.assertEqual(rc, 2, out)
        self.assertIn("changed", out)
        self.assertEqual(self.cap(d)["retain_days"], 9, "a change made since is left alone")


    # R2-M1 (codex-1 r2 BLOCK, saved case ~/.cys/state/reviewer-codex/s1-home-check/r2/edge_checks.py undo-cloud-parent):
    # undo followed a linked lane folder into Documents and DELETED the cap there. Before undo reads, restores or deletes
    # any recorded file it applies the cloud + link boundary and the identity of the folder apply wrote into; a redirected
    # or protected destination is refused without being read or deleted - both caps stay, undo says why.
    def swap_lane(self, how):
        (d,) = self.fixed_lanes(("cys-a", 30.0, 1 << 30))
        rc, out = self.call(["apply", "A2", "--gib", "1", "--yes"])
        self.assertEqual(rc, 0, out)
        rid = [r for r in self.ledger() if r.get("action") == "A2"][-1]["id"]
        cap = os.path.join(d, jh.CAP_FILE)
        before = open(cap, "rb").read()
        os.rename(d, d + "-original")
        if how == "cloud":
            other = os.path.join(self.home, "Documents", "other-lane")
        elif how == "elsewhere":
            other = os.path.join(self.tmp, "elsewhere", "other-lane")
        else:
            other = d                       # a different real folder at the same path
        os.makedirs(other)
        with open(os.path.join(other, jh.CAP_FILE), "wb") as fh:
            fh.write(before)
        if other != d:
            os.symlink(other, d, target_is_directory=True)
        return rid, before, os.path.join(other, jh.CAP_FILE), os.path.join(d + "-original", jh.CAP_FILE)

    def assert_refused_intact(self, how):
        rid, before, target, original = self.swap_lane(how)
        rc, out = self.call(["undo", rid])
        self.assertEqual(rc, 2, out)
        self.assertIn("not undone", out)
        self.assertTrue(os.path.exists(target), "the destination it was redirected to is not deleted: " + out)
        self.assertEqual(open(target, "rb").read(), before)
        self.assertEqual(open(original, "rb").read(), before, "the original cap is untouched")
        self.assertNotEqual(self.ledger()[-1].get("result"), "undone")

    def test_r2m1_undo_refuses_a_lane_folder_linked_into_a_cloud_root(self):
        self.assert_refused_intact("cloud")

    def test_r2m1_undo_refuses_a_lane_folder_linked_elsewhere(self):
        self.assert_refused_intact("elsewhere")

    def test_r2m1_undo_refuses_a_replaced_lane_folder(self):
        self.assert_refused_intact("replaced")


class Fix1OncePerProcess(TmpHome):
    """Head ruling 2026-11-25 (the ONE READING): inside a cloud root the product touches only the owner-named folder (each
    spelling) and the Desktop itself - one lstat of each, one O_NOFOLLOW open of the found folder - ONCE PER PROCESS
    (cached); nothing else of them is stat'ed, opened or read. Measured before the cache (fix1/m/owner-probes-bd6f3f4c.txt):
    ensure = owner lstat 3 + open 1 + Desktop lstat 1 + stat 1; _d4 = owner lstat 2."""

    def setUp(self):
        super().setUp()
        getattr(jh, "_reset_probes", lambda: None)()        # a fresh process
        os.makedirs(self.desk)
        self.owner = os.path.join(self.desk, jh.OWNER_NAME)
        self.counts = {}

    def counted(self):
        from unittest import mock
        watch = {os.path.normpath(self.owner): "owner", os.path.normpath(self.desk): "desktop"}
        for n in jh.LEGACY_NAMES:
            watch[os.path.normpath(os.path.join(self.desk, n))] = "owner:" + n
        stack = contextlib.ExitStack()
        for name in ("lstat", "stat", "open", "readlink"):
            real = getattr(os, name)

            def wrap(p, *a, _real=real, _name=name, **k):
                with contextlib.suppress(TypeError, ValueError):
                    key = watch.get(os.path.normpath(os.fsdecode(p)))
                    if key:
                        self.counts[(_name, key)] = self.counts.get((_name, key), 0) + 1
                return _real(p, *a, **k)
            stack.enter_context(mock.patch.object(os, name, wrap))
        return stack

    def process(self, *steps):
        runner = FakeRunner({"defaults": (1, "does not exist")})
        c = {"env": self.env, "home": self.home, "platform": "darwin", "state": self.state, "runner": runner}
        with self.counted(), contextlib.redirect_stdout(io.StringIO()):
            for s in steps:
                if s == "resolve":
                    jh.resolve(env=self.env, home=self.home, state=self.state, platform="darwin")
                elif s == "ensure":
                    jh.ensure(env=self.env, home=self.home, state=self.state, platform="darwin", runner=runner)
                elif s == "d4":
                    jh._d4(c, 5.0)
                elif s == "same":
                    jh.same_folder(self.owner, os.path.join(self.desk, jh.OWNER_NAME), "darwin")
        return dict(self.counts)

    def assert_once(self, counts, opened):
        bad = {k: v for k, v in counts.items() if (k[0] in ("lstat", "open") and v > 1) or k[0] in ("stat", "readlink")
               or (k[0] == "open" and k[1] != "owner")}
        self.assertEqual(bad, {}, "counts per process: %r" % counts)
        self.assertEqual(counts.get(("lstat", "desktop"), 0), 1, counts)
        self.assertEqual(counts.get(("lstat", "owner"), 0), 1, counts)
        self.assertEqual(counts.get(("open", "owner"), 0), 1 if opened else 0, counts)

    def test_one_process_touches_each_cloud_path_once(self):
        os.makedirs(self.owner)
        self.assert_once(self.process("resolve", "ensure", "resolve", "d4", "same", "ensure", "d4"), opened=True)

    def test_a_process_after_the_record_is_written_touches_each_once_too(self):
        os.makedirs(self.owner)
        self.process("ensure")
        getattr(jh, "_reset_probes", lambda: None)()        # the next start is a new process
        self.counts.clear()
        self.assert_once(self.process("resolve", "d4", "same", "ensure"), opened=True)

    def test_first_start_that_makes_the_folder_probes_once_and_makes_it(self):
        counts = self.process("ensure")
        self.assertTrue(os.path.isdir(self.owner), "ensure made the folder")
        self.assertEqual(counts.get(("lstat", "owner"), 0), 1, counts)
        self.assertEqual(counts.get(("lstat", "desktop"), 0), 1, counts)
        self.assertEqual({k: v for k, v in counts.items() if k[0] in ("stat", "readlink", "open")}, {}, counts)

    def test_a_folder_the_product_made_is_probed_again_in_the_same_process(self):
        # the cached "absent" is void once the product made the folder - a later question in the same process sees it
        self.process("ensure")
        rec = jh.ensure(env=self.env, home=self.home, state=self.state, platform="darwin", runner=FakeRunner())
        self.assertEqual(rec["state"], "exists", rec)
        self.assertTrue(rec["created_by_product"], rec)


class Cli(TmpHome):
    def test_path_prints_and_makes_nothing(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = jh.main(["path"], runner=FakeRunner(), env=self.env, home=self.home)
        self.assertEqual(rc, 0)
        self.assertEqual(buf.getvalue().strip(), os.path.join(self.home, "Desktop", "cysjavis"))
        self.assertFalse(os.path.exists(self.desk))

    def test_unknown_subcommand_is_usage(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc = jh.main(["nope"], runner=FakeRunner(), env=self.env, home=self.home)
        self.assertEqual(rc, 64)


if __name__ == "__main__":
    unittest.main(verbosity=1)
