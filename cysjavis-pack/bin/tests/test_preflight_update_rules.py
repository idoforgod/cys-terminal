#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_preflight_update_rules.py — 0.15.0 「스스로 해결」 M11 의 점검 도구 쪽 회귀 하네스.

무엇을 막는가(각 시험은 그 장치를 빼면 적색):
  ① 18개 복구 지점이 묘비(장부에 기록된 삭제)를 '누락'으로 보고 매번 init-pack 을 부르며 FAIL 을 내는 회귀
     (부트 게이트가 영영 READY 가 안 된다 — 설계 §6-11 마).
  ② 훅 묘비를 파일 복구 지점이 '허가된 부재'로 읽는 회귀(종류로 건너뛴다 — RULINGS W3(b)).
  ③ 생명줄 훅 파일(창 시작 훅)이 묘비로 부재 유지되는 회귀(언제나 되살린다 — CONTRACTS 8.7).
  ④ C62 가 user-kept·vendor-first 를 침묵하는 회귀(과제가 남은 상태 — O-C8-1).
  ⑤ 부서당 과제 하나가 실행마다 새 키로 쌓이는 회귀(멱등 키 = 레인 + 보관 집합 지문 — 부록 A-2 #15).
  ⑥ C16 이 schedule.json 을 제자리 덮어쓰기(잠금 없는 절단)로 쓰는 회귀 · 텍스트 모드 CRLF(H6(2) · §4-10).
  ⑦ 부서 일정 심기가 텍스트 모드 CRLF 로 쓰는 회귀(§6-10(6)).

라이브 무접촉: CYS_PACK_DIR·HOME·PATH 는 임시 루트 안 · `cys` 는 스텁 · wakeup 은 팩 안 스텁 스크립트.

실행: CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_preflight_update_rules.py
"""
import contextlib
import io
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(TESTS_DIR)
sys.path.insert(0, BIN)
sys.dont_write_bytecode = True
import javis_preflight as pf  # noqa: E402
import javis_dept_schedule as ds  # noqa: E402

PASS, WARN, FAIL, FIXED = pf.PASS, pf.WARN, pf.FAIL, pf.FIXED
PACK_RS = os.path.join(os.path.dirname(os.path.dirname(BIN)), "src", "pack.rs")


def rust_guides():
    """A5795: {key: the Mac words} of src/pack.rs `script_guide` — what `cys pack-ownership <rel> --guide <key>` says there."""
    with open(PACK_RS, encoding="utf-8") as f:
        src = f.read()
    return {k: w for k, w in re.findall(r'^/// `([a-z-]+)`: [^\n]*\npub const GUIDE_\w+: &str = "([^"\\\n]*)";$', src, re.M)}


class Rig(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="pf-m11-")
        self.addCleanup(shutil.rmtree, self.root, True)
        self.pack = os.path.join(self.root, "pack")
        self.bin = os.path.join(self.root, "bin")
        for d in (self.pack, self.bin, os.path.join(self.root, "home"),
                  os.path.join(self.root, "local", "repairs", "tombstones")):
            os.makedirs(d, exist_ok=True)
        with open(os.path.join(self.root, "local", "repairs", "tombstones", "base.json"), "w") as f:
            f.write("{}")
        self.calls = os.path.join(self.root, "calls.log")
        self.tombs = os.path.join(self.root, "tombs.json")
        self.life = os.path.join(self.root, "life.json")
        open(self.calls, "w").close()
        with open(self.life, "w", encoding="utf-8") as f:
            json.dump([{"rel": "hooks/session-start.sh", "lifeline": True},
                       {"rel": "hooks/role-bootstrap.sh", "lifeline": True}], f)
        self.set_tombs()
        self.set_guides(rust_guides())
        stub = os.path.join(self.bin, "cys")
        with open(stub, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\n"
                    "printf '%%s\\n' \"cys $*\" >> %s\n"
                    "case \"$*\" in\n"
                    "  'pack-ownership <파일> --guide '*' --json') /bin/cat \"%s/guide-$4.json\" || exit 2; exit 0 ;;\n"
                    "  'repair tombstones --json') /bin/cat %s; exit 0 ;;\n"
                    "  'repair boot-critical --list --json') /bin/cat %s; exit 0 ;;\n"
                    "  *) exit 97 ;;\n"
                    "esac\n" % (shlex.quote(self.calls), self.root, shlex.quote(self.tombs), shlex.quote(self.life)))
        os.chmod(stub, 0o755)
        env = mock.patch.dict(os.environ, {
            "HOME": os.path.join(self.root, "home"), "PATH": self.bin, "CYS_PACK_DIR": self.pack,
        }, clear=True)
        env.start()
        self.addCleanup(env.stop)
        pf._TOMB_CACHE.clear()
        self.addCleanup(pf._TOMB_CACHE.clear)

    def set_guides(self, words):
        """The sentences the stub `cys` hands out; {} = a `cys` that knows none (an older binary)."""
        for n in os.listdir(self.root):
            if n.startswith("guide-"):
                os.remove(os.path.join(self.root, n))
        for k, w in words.items():
            with open(os.path.join(self.root, "guide-%s.json" % k), "w", encoding="utf-8") as f:
                json.dump(w, f)

    def set_tombs(self, files=(), hooks=()):
        items = [{"rel": r, "kind": "file", "repair": rep} for r, rep in files]
        items += [{"rel": "settings:%s:%s" % (e, s), "kind": {"hook": {"event": e, "script": s}},
                   "repair": rep} for e, s, rep in hooks]
        with open(self.tombs, "w", encoding="utf-8") as f:
            json.dump(items, f)
        pf._TOMB_CACHE.clear()

    def run_check(self, method, prefix, fix=True):
        p = pf.Preflight(fix=fix, skips=[], mode="fix" if fix else "report")
        getattr(p, method)()
        rows = [r for r in p.results if r["id"].startswith(prefix)]
        self.assertEqual(len(rows), 1, p.results)
        return rows[0]["status"], rows[0]["detail"]

    def init_pack_called(self):
        with open(self.calls, encoding="utf-8") as f:
            return any("init-pack" in line for line in f)


class RestorePoints(Rig):
    def test_tombstoned_bin_tool_is_reported_not_restored(self):
        self.set_tombs(files=[("bin/javis_report.py", "R-11")])
        st, detail = self.run_check("c15_report_tool", "C15")
        self.assertEqual(st, WARN, detail)
        self.assertIn("R-11", detail)
        self.assertFalse(self.init_pack_called(), "묘비 파일 때문에 init-pack 을 부르지 않는다")

    def test_untombstoned_missing_file_still_fails_and_tries_init_pack(self):
        st, detail = self.run_check("c15_report_tool", "C15")
        self.assertEqual(st, FAIL, detail)
        self.assertTrue(self.init_pack_called(), "기록 없는 부재는 지금처럼 복구를 시도한다")

    def test_tombstoned_config_files_c06(self):
        self.set_tombs(files=[("acl.json", "R-12")])
        with open(os.path.join(self.pack, "schedule.json"), "w", encoding="utf-8") as f:
            f.write('{"jobs": []}')
        st, detail = self.run_check("c06_json_files", "C06")
        self.assertEqual(st, WARN, detail)
        self.assertIn("acl.json", detail)
        self.assertIn("R-12", detail)
        self.assertFalse(self.init_pack_called())

    def test_hook_tombstone_does_not_authorise_a_missing_file(self):
        # pack-guard 의 '등록 해제' 묘비는 hooks/pack-guard.sh 파일의 부재를 허가하지 않는다.
        self.set_tombs(hooks=[("PostToolUse", "pack-guard.sh", "R-13")])
        self.assertIsNone(pf.tombstoned_file("hooks/pack-guard.sh"))

    def test_lifeline_file_never_tombstoned(self):
        self.set_tombs(files=[("hooks/session-start.sh", "R-14"), ("hooks/cys-statusline.sh", "R-14")])
        self.assertIsNone(pf.tombstoned_file("hooks/session-start.sh"), "생명줄 파일 묘비는 무효")
        self.assertIsNone(pf.tombstoned_file("hooks/cys-statusline.sh"), "상태줄(목록 밖 생명줄)도 무효")
        st, _ = self.run_check("c07_hook_script", "C07")
        self.assertEqual(st, FAIL, "생명줄 파일 부재는 지금처럼 FAIL")
        self.assertTrue(self.init_pack_called())

    def test_no_cys_means_todays_behaviour(self):
        os.remove(os.path.join(self.bin, "cys"))
        self.set_tombs(files=[("bin/javis_report.py", "R-15")])
        self.assertIsNone(pf.tombstoned_file("bin/javis_report.py"), "cys 부재 = 묘비 없음(지금 동작)")


class LedgerKinds(Rig):
    def ledger(self, entries):
        with open(os.path.join(self.pack, ".merge-pending.json"), "w", encoding="utf-8") as f:
            json.dump(entries, f)

    def test_c62_lists_user_kept_and_vendor_first(self):
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "reason": "merge-conflict",
                                  "caution": "suspect:Empty", "version": "0.15.0", "ts": 1},
                     "hooks/b.sh": {"kind": "vendor-first", "side": "hooks/b.sh.user", "version": "0.15.0", "ts": 1}})
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(st, WARN)
        self.assertIn("user-kept", detail)
        self.assertIn("bin/a.py", detail)
        self.assertIn("suspect:Empty", detail)
        self.assertIn("vendor-first", detail)
        # ★T2g(RULINGS CN2 · CR3): 두 길과 그 조건 — 글자 그대로.
        self.assertIn("★기동 필수 vendor 우선(vendor-first) 1건 — vendor 본을 먼저 살리고 내 수정본은 <파일>.user 에 보관"
                      "(다시 입히기 = 워커가 승인 절차로: 수리로 고친 파일이면 `cys repair reapply <수리번호>`, 직접 고친 "
                      "파일이면 `cys repair begin --files <파일> --trigger update`): hooks/b.sh", detail)

    # ★T2i(RULINGS EF2 · EF3): 기록 없는 보관 사본은 원장이 없어도 · 원장이 다른 파일만 이름 대도 C62 의 목록에 보인다
    #   (글자 그대로). 원장이 그 사본을 이름 대는 종류(vendor-first)면 그 줄에만 나온다. 본 파일 없는 `.user` · 점 디렉터리
    #   안의 사본 · 링크 디렉터리 너머의 사본은 목록 밖이다.
    def test_c62_lists_a_parked_copy_without_a_record(self):
        os.makedirs(os.path.join(self.pack, "hooks"), exist_ok=True)
        for name, body in (("hooks/guard.sh", "new"), ("hooks/guard.sh.user", "mine"), ("hooks/orphan.sh.user", "x")):
            with open(os.path.join(self.pack, name), "w", encoding="utf-8") as f:
                f.write(body)
        os.makedirs(os.path.join(self.pack, ".pristine", "hooks"), exist_ok=True)
        for name in (".pristine/hooks/guard.sh", ".pristine/hooks/guard.sh.user"):
            with open(os.path.join(self.pack, name), "w", encoding="utf-8") as f:
                f.write("p")
        elsewhere = os.path.join(self.root, "elsewhere")
        os.makedirs(elsewhere)
        for name in ("x.sh", "x.sh.user"):
            with open(os.path.join(elsewhere, name), "w", encoding="utf-8") as f:
                f.write("e")
        os.symlink(elsewhere, os.path.join(self.pack, "linked"))
        # ★T2i(RULINGS FH4 — 기대가 바뀜): 원본이 없는 사본(hooks/orphan.sh.user)도 '원본 없음'으로 보인다.
        # ★T2i(RULINGS FP4 — 기대가 바뀜): 기록 없는 사본을 다시 입히는 길은 `cys repair begin` 하나(`reapply` 는 이름 대지 않는다).
        want = ("★기록 없는 보관 사본 2건 — 병합 대기 기록 없이 디스크에 남은 내 수정본 <파일>.user(`--take-new` 로 vendor 본 "
                "유지를 확정했거나 기록이 지워짐 · '원본 없음' = 그 파일이 지워졌거나 업데이트에서 빠짐 · 기동 필수·보호 목록 "
                "파일이면 사본이 있는 동안 되돌리기가 그 파일을 건너뜀 · 다시 입히기 = 워커가 승인 절차로 `cys repair begin --files "
                "<파일> --trigger update` · 다시 입히지 않으려면 그 사본을 다른 이름으로 옮긴다(지우지 않는다)): hooks/guard.sh, "
                "hooks/orphan.sh(원본 없음)")
        self.assertNotIn("cys repair reapply", want)
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual((st, detail), (WARN, want), "원장 없음")
        self.ledger({"bin/other.py": {"kind": "kept-drift", "side": "bin/other.py", "version": "x", "ts": 0}})
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(st, WARN)
        self.assertIn(want, detail, "원장이 다른 파일만 이름 댐")
        # ★FP4 (ii): 그 파일의 기록이 다른 종류(kept-drift)면 '기록 없이'가 아니라 그 종류를 이름 댄다.
        self.ledger({"hooks/guard.sh": {"kind": "kept-drift", "side": "hooks/guard.sh", "version": "x", "ts": 0}})
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertIn("★원장 기록이 이름 대지 않는 보관 사본 1건 — 원장에는 이 파일들이 괄호 안의 종류로 적혀 있으나 그 기록은 이 "
                      "사본(<파일>.user)을 이름 대지 않음(기동 필수·보호 목록 파일이면 사본이 있는 동안 되돌리기가 그 파일을 건너뜀 · "
                      "다시 입히기 = 워커가 승인 절차로 `cys repair begin --files <파일> --trigger update` · 다시 입히지 않으려면 그 "
                      "사본을 다른 이름으로 옮긴다(지우지 않는다)): hooks/guard.sh(원장 기록 'kept-drift')", detail)
        self.assertIn("★기록 없는 보관 사본 1건", detail, "원본 없는 사본은 기록 없이")
        self.ledger({"hooks/guard.sh": {"kind": "vendor-first", "side": "hooks/guard.sh.user", "version": "0.15.0", "ts": 1}})
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(st, WARN)
        self.assertIn("기록 없는 보관 사본 1건", detail, "기록이 이름 대는 사본은 그 줄에만 — 원본 없는 사본은 남는다")
        self.assertNotIn("hooks/guard.sh,", detail)
        self.assertIn("vendor-first) 1건", detail)
        os.remove(os.path.join(self.pack, "hooks", "orphan.sh.user"))
        os.rename(os.path.join(self.pack, "hooks", "guard.sh.user"), os.path.join(self.pack, "hooks", "guard.sh.user.aside"))
        os.remove(os.path.join(self.pack, ".merge-pending.json"))
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual((st, detail), (PASS, "병합 대기 0건 (원장 없음)"), "사본을 옮기면 사라진다")

    # ★T2i(RULINGS FH4): 조사를 끝내지 못하면(읽지 못한 폴더 · 방문 상한) C62 는 '0건'이라고 말하지 않는다 — 원장이 없어도.
    def test_c62_unfinished_scan_never_says_zero(self):
        locked = os.path.join(self.pack, "locked")
        os.makedirs(locked)
        os.chmod(locked, 0)
        self.addCleanup(os.chmod, locked, 0o755)
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(st, WARN)
        self.assertEqual(detail, "★보관 사본 조사 미완(폴더 'locked' 를 읽지 못함(Permission denied)) — 기록 없는 보관 사본이 더 있을 "
                                 "수 있음(이 점검은 '0건'이라고 말하지 않는다)")
        os.chmod(locked, 0o755)
        with open(os.path.join(self.pack, "x.txt"), "w") as f:
            f.write("x")
        with mock.patch.object(pf, "UNRECORDED_SCAN_CAP", 0):
            st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(st, WARN)
        self.assertIn("방문 상한 0개에 닿음", detail)
        st, detail = self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual((st, detail), (PASS, "병합 대기 0건 (원장 없음)"))

    def _wake_rig(self):
        wk = os.path.join(self.pack, "bin")
        os.makedirs(wk, exist_ok=True)
        log = os.path.join(self.root, "wake.log")
        with open(os.path.join(wk, "javis_wakeup.py"), "w", encoding="utf-8") as f:
            f.write("import sys,json\nopen(%r,'a').write(json.dumps(sys.argv[1:])+'\\n')\n" % log)
        ws = os.path.join(self.root, "ws")
        os.makedirs(os.path.join(ws, "_round"), exist_ok=True)
        os.environ["JAVIS_ROOT"] = ws
        return log

    def wakes(self, log):
        if not os.path.exists(log):
            return []
        with open(log, encoding="utf-8") as f:
            return [json.loads(line) for line in f]

    def delivered(self):
        # ★T2i(RULINGS EC6): '보냄' 표지(지문마다 배타 생성) → {과제: 지문}.
        d = os.path.join(self.pack, "state", "notice-marks")
        if not os.path.isdir(d):
            return {}
        out = {}
        for n in os.listdir(d):
            if n.endswith(".sent"):
                task, fp, _s = n.rsplit(".", 2)
                out[task] = fp
        return out

    def test_parked_merge_task_one_key_per_parked_set(self):
        # ★r2(RULINGS AC7): 같은 보관 집합은 **한 번만** 적재한다(배달한 지문을 레인 상태에 둔다) — 종전 r1 은 매 점검마다
        #   적재를 시도하고 큐의 멱등 키에 기댔는데, 그 키는 대기 중일 때만 묶어 배달 뒤에는 같은 과제가 다시 왔다.
        log = self._wake_rig()
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "parked-merge" in x]
        self.assertEqual(len(w), 1, "같은 보관 집합은 한 번만(배달 뒤 다시 적재하지 않는다)")
        k = lambda a: a[a.index("--idempotency-key") + 1]  # noqa: E731
        self.assertIn("pack", k(w[0]), "키에 레인(팩 이름)이 들어간다")
        self.assertIn(k(w[0]).rsplit("-", 1)[1], self.delivered().get("parked-merge", ""), "지문이 레인 상태에 기록된다")
        self.assertIn("master", w[0], "master 큐 — master 가 워커에게 위임")
        self.assertTrue(any("직접 병합 금지" in a for a in w[0]))
        # ★T2g(RULINGS CN2 · CR3): vendor-first 의 두 길과 그 조건 — 글자 그대로.
        self.assertTrue(any("vendor-first 는 승인 절차로 다시 입히기(수리로 고친 파일이면 cys repair reapply <수리번호>, "
                            "직접 고친 파일이면 cys repair begin --files <파일> --trigger update · 주인 승인). master 직접 "
                            "병합 금지" in a for a in w[0]), w[0])
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1},
                     "bin/c.py": {"kind": "user-kept", "side": "bin/c.py.new", "version": "0.15.0", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "parked-merge" in x]
        self.assertEqual(len(w), 2, "집합이 바뀌면 새 과제 한 번")
        self.assertNotEqual(k(w[-1]), k(w[0]))
        # ★T2i(RULINGS FH3 — 기대가 바뀜): 집합이 비어도 표지를 지우지 않는다(다른 지문의 표지를 지우지 않고 나이로만 치운다) —
        #   같은 집합이 '보냄' 뒤 `NOTICE_MARK_MAX_AGE_S` 안에 다시 오면 다시 알리지 않고(C62 WARN 은 매 부트 보인다), 그보다 오래되면
        #   다시 알린다(종전 AC7: 집합이 비면 기록을 지워 곧바로 다시 보였다).
        self.ledger({})
        self.run_check("c62_pack_heal_ledger", "C62")
        self.assertIn("parked-merge", self.delivered(), "표지는 남는다")
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual(len([x for x in self.wakes(log) if "parked-merge" in x]), 2, "나이 안에서는 다시 알리지 않는다")
        d = os.path.join(self.pack, "state", "notice-marks")
        for n in os.listdir(d):
            if n.endswith(".sent"):
                p = os.path.join(d, n)
                with open(p, encoding="utf-8") as f:
                    info = json.load(f)
                info["at"] = info["at"] - pf.NOTICE_MARK_MAX_AGE_S - 1
                with open(p, "w", encoding="utf-8") as f:
                    json.dump(info, f)
        self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual(len([x for x in self.wakes(log) if "parked-merge" in x]), 3, "나이가 지난 표지는 치워지고 다시 알린다")

    def test_parked_merge_fresh_set_is_one_wake_with_its_count_one_task_per_lane(self):
        # S5-MUT part 1 · I-F1-05 (RULINGS JU 1): the parked set is ONE task per lane. test_parked_merge_task_one_key_per_parked_set
        #   grows a set from one file to two — one task per FILE also gives exactly one NEW wake there, so it stayed green under
        #   that mutation. Here a FRESH set of three parked files gives ONE wake whose text carries the count, and the scenario's
        #   shape (several lanes, several files each) gives at most one task per lane.
        log = self._wake_rig()
        stub = os.path.join(self.pack, "bin", "javis_wakeup.py")
        parked = {"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1},
                  "bin/c.py": {"kind": "user-kept", "side": "bin/c.py.new", "version": "0.15.0", "ts": 1},
                  "hooks/d.sh": {"kind": "vendor-first", "side": "hooks/d.sh.user", "version": "0.15.0", "ts": 1}}
        self.ledger(parked)
        self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "parked-merge" in x]
        self.assertEqual(len(w), 1, "a fresh set of three parked files is ONE task for its lane: %r" % w)
        self.assertTrue(any("보관한 수정 3건(pack)" in a for a in w[0]), w[0])
        # two more lanes (department packs), three parked files each
        lanes = {"pack": self.pack}
        for name in ("pack-dept-a", "pack-dept-b"):
            lp = os.path.join(self.root, name)
            os.makedirs(os.path.join(lp, "bin"), exist_ok=True)
            shutil.copyfile(stub, os.path.join(lp, "bin", "javis_wakeup.py"))
            with open(os.path.join(lp, ".merge-pending.json"), "w", encoding="utf-8") as f:
                json.dump(parked, f)
            lanes[name] = lp
            with mock.patch.dict(os.environ, {"CYS_PACK_DIR": lp}):
                self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "parked-merge" in x]
        key = lambda a: a[a.index("--idempotency-key") + 1]  # noqa: E731
        lane_of = lambda a: key(a)[len("parked-merge-"):].rsplit("-", 1)[0]  # noqa: E731 — the key is parked-merge-<lane>-<fp>
        per_lane = {name: [x for x in w if lane_of(x) == name] for name in lanes}
        self.assertEqual({n: len(v) for n, v in per_lane.items()}, {n: 1 for n in lanes},
                         "at most one parked-merge task per lane (the scenario: 39 files / 11 lanes -> <= 11 tasks)")
        self.assertEqual(len(w), len(lanes), w)

    def test_failed_enqueue_is_retried_not_recorded(self):
        # ★T2i(RULINGS GB1 — 기대가 바뀜): 도구가 실패를 알려도 시도 표지는 남는다 — 곧바로 다음 점검은 다시 적재하지 않고(방금의
        #   시도가 진행 중일 수 있다), 표지가 오래되면 번호를 매긴 다시 적재가 한 번 간다. '보냄'은 기록되지 않는다.
        log = self._wake_rig()
        wk = os.path.join(self.pack, "bin", "javis_wakeup.py")
        with open(wk, "w", encoding="utf-8") as f:
            f.write("import sys,json\nopen(%r,'a').write(json.dumps(sys.argv[1:])+'\\n')\nsys.exit(1)\n" % log)
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        clock = [1_000_000.0]
        with mock.patch.object(pf, "_notice_now", lambda: clock[0]):
            self.run_check("c62_pack_heal_ledger", "C62")
            self.assertEqual(self.delivered(), {}, "적재 실패는 '보냄'으로 기록하지 않는다")
            self.run_check("c62_pack_heal_ledger", "C62")
            self.assertEqual(len([x for x in self.wakes(log) if "parked-merge" in x]), 1, "방금의 시도 표지가 있으면 다시 적재하지 않는다")
            clock[0] += pf.NOTICE_PENDING_STALE_S
            self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual(len([x for x in self.wakes(log) if "parked-merge" in x]), 2, "표지가 오래되면 번호를 매긴 다시 적재")

    # ★T2h(RULINGS CW4) → ★T2i(RULINGS EC6 — 기대가 바뀜): 알림 기록('보내는 중' 표지)을 남길 수 없으면 **적재하지 않는다**
    #   (종전: 큐 옆 표지로 데몬 기동당 한 번 보냈다) — 쓸 수 없는 저장소에서 매 점검 되풀이 없음 · stderr 한 줄.
    def _store_unwritable(self):
        os.makedirs(os.path.join(self.pack, "state"), exist_ok=True)
        with open(os.path.join(self.pack, "state", "notice-marks"), "w") as f:
            f.write("not a directory")

    def test_parked_notice_store_unwritable_enqueues_nothing(self):
        log = self._wake_rig()
        self._store_unwritable()
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            for _ in range(3):
                self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual([x for x in self.wakes(log) if "parked-merge" in x], [], "기록을 못 남기면 적재하지 않는다")
        self.assertEqual(err.getvalue().count("알림 'parked-merge' 적재하지 않음"), 3, "점검마다 stderr 한 줄")

    def _stale_ledger(self):
        self.ledger({"hooks/b.sh": {"kind": "vendor-first", "side": "hooks/b.sh.user", "version": "0.15.0", "ts": 1}})

    def test_c68_notice_sent_once_per_state(self):
        log = self._wake_rig()
        self._stale_ledger()
        for _ in range(3):
            self.run_check("c68_merge_pending_age", "C68")
        w = [x for x in self.wakes(log) if "merge-review" in x]
        self.assertEqual(len(w), 1, "같은 잔존 상태는 한 번만(배달 뒤 다시 적재하지 않는다)")
        self.assertIn("merge-review", self.delivered(), "지문이 레인 상태에 기록된다")
        st, detail = self.run_check("c68_merge_pending_age", "C68")
        self.assertIn("wakeup 생략(같은 상태를 이미 보냈거나 다른 점검이 지금 보내는 중)", detail)

    def test_c68_notice_store_unwritable_enqueues_nothing(self):
        log = self._wake_rig()
        self._store_unwritable()
        self._stale_ledger()
        with contextlib.redirect_stderr(io.StringIO()):
            for _ in range(3):
                st, detail = self.run_check("c68_merge_pending_age", "C68")
        self.assertEqual([x for x in self.wakes(log) if "merge-review" in x], [], "기록을 못 남기면 적재하지 않는다")
        self.assertIn("wakeup 적재하지 않음(알림 기록을 남길 수 없음 — 기록 없이 보내면 매 점검 되풀이된다)", detail)

    def test_legacy_user_list_shown_once_per_set(self):
        log = self._wake_rig()
        with open(os.path.join(self.pack, "x.md.user"), "w") as f:
            f.write("old fix")
        self.ledger({"x.md": {"kind": "healed", "side": "x.md.user", "version": "0.14.56", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "legacy-user-list" in x]
        self.assertEqual(len(w), 1, "예전 .user 목록은 주인에게 한 번만(RULINGS AC7)")
        self.assertTrue(any("cys pack-adopt" in a for a in w[0]), "목록 = 되살리기 명령의 모의 판정")
        self.assertIn("legacy-user-list", self.delivered())

    # A5795 (rule 0 · CEO A5840): what a protected repair can reach on this system is decided in Rust; the check prints
    #   the sentence `cys pack-ownership <파일> --guide <열쇠>` returns, and without an answer it promises nothing.
    def _protected_repair_texts(self):
        """→ (C62 detail, the wake texts) with one vendor-first file, one copy without a record and one older copy."""
        log = self._wake_rig()
        for name in ("hooks/guard.sh", "hooks/guard.sh.user", "x.md.user"):
            os.makedirs(os.path.dirname(os.path.join(self.pack, name)), exist_ok=True)
            with open(os.path.join(self.pack, name), "w", encoding="utf-8") as f:
                f.write("mine")
        self.ledger({"hooks/b.sh": {"kind": "vendor-first", "side": "hooks/b.sh.user", "version": "0.15.0", "ts": 1},
                     "x.md": {"kind": "healed", "side": "x.md.user", "version": "0.14.56", "ts": 1}})
        _st, detail = self.run_check("c62_pack_heal_ledger", "C62")
        return detail, "\n".join(a for w in self.wakes(log) for a in w)

    def test_protected_repair_words_come_from_cys(self):
        self.set_guides({k: "<<%s>>" % k for k in rust_guides()})
        detail, wakes = self._protected_repair_texts()
        for key, text in (("reapply-unrecorded", detail), ("reapply-vendor-first", detail), ("wake-parked", wakes), ("wake-legacy", wakes)):
            self.assertIn("<<%s>>" % key, text, "a5795 B12 %s: not the words cys returned" % key)
        self.assertNotIn("승인", detail + wakes, "a5795 B12: the script still carries its own words")

    def test_protected_repair_words_without_an_answer_promise_nothing(self):
        self.set_guides({})
        detail, wakes = self._protected_repair_texts()
        for text in (detail, wakes):
            self.assertIn("기동 필수 파일의 길은 `cys pack-merge` 목록이 말한다", text, "a5795 B12: no neutral line")
            self.assertNotIn("승인", text, "a5795 B12: promises without an answer")

    def test_legacy_user_list_says_the_mac_words(self):
        _detail, wakes = self._protected_repair_texts()
        self.assertIn("(진짜 수정만 수리 흐름으로 다시 입힘 · 기동 필수는 승인 절차 · 판독 불가는 UTF-8 로 바꿔서 · 무조건 되살리기 금지)", wakes)

    def test_report_mode_enqueues_nothing(self):
        log = self._wake_rig()
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62", fix=False)
        self.assertEqual(self.wakes(log), [], "report 모드는 관찰만")

    # ── S1-BUG1 M47 B / T12 (RULING-S1-BUG1-11 B · -12): the lines the 0.15.2 line swap LEFT go to the head seat ONCE per list:
    #    file, line number, new line (payload - a digest cuts the reason at 300 chars, never the payload). A line already a whole
    #    line of the live file is not listed (the seat added it). The same list is not repeated; a changed list is one new notice.
    CSO = "directives/CSO_DIRECTIVE.md"

    def swap_rig(self, live_lines):
        log = self._wake_rig()
        os.makedirs(os.path.join(self.pack, "directives"), exist_ok=True)
        with open(os.path.join(self.pack, self.CSO), "w", encoding="utf-8") as f:
            f.write("\n".join(live_lines) + "\n")
        self.ledger({self.CSO: {"kind": "new-pending", "side": self.CSO + ".new", "version": "0.15.2", "ts": 1}})
        return log

    def audit(self, *entries):
        with open(os.path.join(self.pack, ".merge-audit.jsonl"), "a", encoding="utf-8") as f:
            for e in entries:
                f.write(json.dumps(e, ensure_ascii=False) + "\n")

    def swap_entry(self, left_lines, rel=None, outcome="changed"):
        return {"action": "line-swap", "file": rel or self.CSO, "table": "0.15.2", "replaced": 3,
                "left": len(left_lines), "left_lines": left_lines, "backup": "x", "outcome": outcome,
                "version": "0.15.2", "ts": 1}

    def swap_wakes(self, log):
        return [x for x in self.wakes(log) if "line-swap-left" in x]

    @staticmethod
    def payload(w):
        return json.loads(w[w.index("--payload") + 1])

    def test_m47_t12_line_swap_left_is_one_notice_per_list(self):
        log = self.swap_rig(["# CSO", "edited command line", "other"])
        self.audit({"action": "take-new", "file": self.CSO, "ts": 1},
                   self.swap_entry([{"line": 2, "new": "NEW-A ; echo \"rc=$?\""}, {"line": None, "new": "NEW-B"}]))
        for _ in range(3):
            self.run_check("c62_pack_heal_ledger", "C62")
        w = self.swap_wakes(log)
        self.assertEqual(len(w), 1, "the same list is noticed once")
        self.assertIn("master", w[0], "to the head seat's queue")
        key = w[0][w[0].index("--idempotency-key") + 1]
        self.assertTrue(key.startswith("line-swap-left-pack-"), key)
        self.assertEqual(self.payload(w[0]), {"line_swap_left": [
            {"file": self.CSO, "line": 2, "new": "NEW-A ; echo \"rc=$?\""},
            {"file": self.CSO, "line": None, "new": "NEW-B"}]}, "file, line number, new line - nothing else")
        reason = w[0][w[0].index("--reason") + 1]
        self.assertIn("2", reason)
        self.assertLessEqual(len(reason), 300, "the reason fits a digest line uncut; the lines ride in the payload")
        self.assertIn("line-swap-left", self.delivered())
        # a later entry for the same file is the one that counts; a changed list = one new notice, then quiet
        self.audit(self.swap_entry([{"line": None, "new": "NEW-B"}], outcome="nothing-to-do"))
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        w = self.swap_wakes(log)
        self.assertEqual(len(w), 2, "a changed list is noticed once more")
        self.assertEqual(self.payload(w[1]), {"line_swap_left": [{"file": self.CSO, "line": None, "new": "NEW-B"}]})

    def test_m47_t12_a_line_already_in_the_file_is_not_listed(self):
        log = self.swap_rig(["# CSO", "NEW-B", "other"])
        self.audit(self.swap_entry([{"line": 2, "new": "NEW-A"}, {"line": None, "new": "NEW-B"}]))
        self.run_check("c62_pack_heal_ledger", "C62")
        w = self.swap_wakes(log)
        self.assertEqual(len(w), 1)
        self.assertEqual(self.payload(w[0]), {"line_swap_left": [{"file": self.CSO, "line": 2, "new": "NEW-A"}]})
        # the seat adds the last one: nothing is left, nothing more is sent
        with open(os.path.join(self.pack, self.CSO), "a", encoding="utf-8") as f:
            f.write("NEW-A\n")
        self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual(len(self.swap_wakes(log)), 1)

    def test_m47_t12_nothing_left_or_no_ledger_or_report_mode_sends_nothing(self):
        log = self.swap_rig(["# CSO"])
        self.run_check("c62_pack_heal_ledger", "C62")                       # no .merge-audit.jsonl
        self.audit(self.swap_entry([]), {"action": "line-swap", "file": "x", "left_lines": "not a list"}, )
        with open(os.path.join(self.pack, ".merge-audit.jsonl"), "a", encoding="utf-8") as f:
            f.write("{not json\n")
        self.run_check("c62_pack_heal_ledger", "C62")                       # left 0 + broken rows
        self.audit(self.swap_entry([{"line": 1, "new": "NEW-A"}]))
        self.run_check("c62_pack_heal_ledger", "C62", fix=False)            # report mode only observes
        self.assertEqual(self.swap_wakes(log), [])
        os.remove(os.path.join(self.pack, ".merge-audit.jsonl"))
        os.mkfifo(os.path.join(self.pack, ".merge-audit.jsonl"))           # not a regular file: not read, no hang
        self.run_check("c62_pack_heal_ledger", "C62")
        self.assertEqual(self.swap_wakes(log), [])

    def test_m47_t12_other_notices_unchanged(self):
        # the existing enqueue call carries no --payload (the helper's default path is the old command line)
        log = self._wake_rig()
        self.ledger({"bin/a.py": {"kind": "user-kept", "side": "bin/a.py.new", "version": "0.15.0", "ts": 1}})
        self.run_check("c62_pack_heal_ledger", "C62")
        w = [x for x in self.wakes(log) if "parked-merge" in x]
        self.assertEqual(len(w), 1)
        self.assertNotIn("--payload", w[0])

    def test_m47_z4_the_fallback_list_reaches_the_head_when_the_ledger_cannot_be_written(self):
        # M47 fix Z4 (codex-2 r4 M47-M4, saved case audit_failure): the ledger path is a folder, so the install kept the left lines
        # in <pack>/.line-swap-left.json instead - the head notice still lists them (once), file / line / new line as in T12.
        log = self.swap_rig(["# CSO", "edited command line"])
        os.makedirs(os.path.join(self.pack, ".merge-audit.jsonl"))
        with open(os.path.join(self.pack, ".line-swap-left.json"), "w", encoding="utf-8") as f:
            json.dump({self.CSO: {"outcome": "not-changed:audit-failed", "ts": 1,
                                  "left_lines": [{"line": 2, "new": "NEW-A"}, {"line": None, "new": "NEW-B"}]}}, f)
        self.run_check("c62_pack_heal_ledger", "C62")
        self.run_check("c62_pack_heal_ledger", "C62")
        w = self.swap_wakes(log)
        self.assertEqual(len(w), 1, "the left lines reach the head once")
        self.assertEqual(self.payload(w[0]), {"line_swap_left": [
            {"file": self.CSO, "line": 2, "new": "NEW-A"}, {"file": self.CSO, "line": None, "new": "NEW-B"}]})

    def test_m47_z4_a_ledger_line_after_the_fallback_wins(self):
        # the fallback entry is removed when a later ledger line for the file is written; a stale one (the install could not
        # remove it) never outranks a ledger line with a later ts.
        log = self.swap_rig(["# CSO"])
        with open(os.path.join(self.pack, ".line-swap-left.json"), "w", encoding="utf-8") as f:
            json.dump({self.CSO: {"outcome": "not-changed:audit-failed", "ts": 1, "left_lines": [{"line": 2, "new": "OLD"}]}}, f)
        e = self.swap_entry([{"line": None, "new": "NEW-B"}])
        e["ts"] = 2
        self.audit(e)
        self.run_check("c62_pack_heal_ledger", "C62")
        w = self.swap_wakes(log)
        self.assertEqual(len(w), 1)
        self.assertEqual(self.payload(w[0]), {"line_swap_left": [{"file": self.CSO, "line": None, "new": "NEW-B"}]})


class NoticeMarksRealQueue(Rig):
    """★T2i(RULINGS EC6): 실제 큐(`javis_wakeup.py` enqueue)와 실제 drain(드라이런 — 배달 명령을 실행하지 않고 대기열을 비운다)으로
    — 끼어들기 지점마다 · 두 점검의 엇갈림 · 쓸 수 없는 저장소. 시계는 `pf._notice_now` 를 바꿔 움직인다(잠 없음)."""

    def setUp(self):
        super().setUp()
        self.ws = self.pack   # A4578 S2b: the notice queue is the lane's own pack (_wakeup_enqueue gives JAVIS_ROOT = pack_dir())
        os.makedirs(os.path.join(self.ws, "_round"), exist_ok=True)
        os.environ["JAVIS_ROOT"] = self.ws
        os.environ["JAVIS_WAKEUP_LIVENESS"] = "alive"
        wk = os.path.join(self.pack, "bin")
        os.makedirs(wk, exist_ok=True)
        self.wakeup = os.path.join(wk, "javis_wakeup.py")
        with open(self.wakeup, "w", encoding="utf-8") as f:
            f.write("import runpy, sys\nsys.path.insert(0, %r)\nrunpy.run_path(%r, run_name='__main__')\n"
                    % (BIN, os.path.join(BIN, "javis_wakeup.py")))
        self.clock = [1_000_000.0]
        real_now = pf._notice_now
        pf._notice_now = lambda: self.clock[0]
        self.addCleanup(setattr, pf, "_notice_now", real_now)

    def queued(self):
        d = os.path.join(self.ws, "_round", "wakeups", "pending")
        if not os.path.isdir(d):
            return []
        out = []
        for n in sorted(os.listdir(d)):
            if n.endswith(".json"):
                with open(os.path.join(d, n), encoding="utf-8") as f:
                    out.append(json.load(f))
        return out

    def _deliver_env(self):
        """A4578 S2b r2 (HEAD-RULING-S2B-DRYRUN-712.md): a REAL drain --deliver through a stub `cys` (list = one master row, send = taken);
        a dry run no longer removes or counts."""
        d = os.path.join(self.ws, "stub-cys-bin")
        if not os.path.isdir(d):
            os.makedirs(d)
            with open(os.path.join(d, "cys"), "w", encoding="utf-8") as f:
                f.write('#!/bin/sh\ncase "$1" in list) printf "surface:1\\trole=master\\n" ;; send) echo "QUEUED (depth 1) durable=true" ;; esac\n')
            os.chmod(os.path.join(d, "cys"), 0o755)
        return dict(os.environ, PATH=d + os.pathsep + os.environ.get("PATH", ""))

    def drain(self):
        r = subprocess.run([sys.executable, self.wakeup, "drain", "--deliver"], capture_output=True, text=True, timeout=60,
                           env=self._deliver_env())
        last = (r.stdout.strip().splitlines() or [""])[-1]
        return 0 if last == "nothing pending" else json.loads(last)["delivered"]

    def enqueue(self, task, fp):
        return lambda: pf._wakeup_enqueue(self.wakeup, task, "ec6 notice", "%s-%s" % (task, fp))

    def mark(self, task, fp, state):
        return os.path.join(self.pack, "state", "notice-marks", "%s.%s.%s" % (task, fp, state))

    def test_normal_once_then_drain(self):
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already")
        self.assertEqual(len(self.queued()), 1)
        self.assertEqual(self.drain(), 1)
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already", "배달 뒤에도 다시 적재하지 않는다")
        self.assertEqual(self.drain(), 0)
        self.assertTrue(os.path.exists(self.mark("t", "f1", "pending")) and os.path.exists(self.mark("t", "f1", "sent")))

    def test_interrupted_before_enqueue(self):
        # '보내는 중'만 남기고 멈춘 점검(적재 전) — 방금이면 다른 점검이 보내는 중으로 보고 건드리지 않고, 시간이 지난 뒤의
        # 점검이 같은 키로 적재한다(알림을 잃지 않는다).
        pf._notice_create_mark(self.mark("t", "f1", "pending"))
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already")
        self.assertEqual(self.queued(), [])
        self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertEqual(self.drain(), 1)

    def test_interrupted_between_acceptance_and_sent(self):
        # 큐가 받은 뒤 '보냄' 전에 멈춤 → 다음 점검이 같은 키로 다시 적재: 아직 대기 중이면 큐가 묶는다(배달 1회).
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        os.remove(self.mark("t", "f1", "sent"))
        self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertEqual(len(self.queued()), 1, "대기 중인 같은 키는 묶인다")
        self.assertEqual(self.drain(), 1)
        # 이미 배달된 뒤에 멈춘 경우 → 최악은 한 번 더(그 뒤로는 '보냄'이 있어 되풀이 없음).
        os.remove(self.mark("t", "f1", "sent"))
        self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertEqual(self.drain(), 1, "한 번 더 배달(최악)")
        for _ in range(3):
            self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already")
        self.assertEqual(self.drain(), 0, "되풀이 없음")

    def test_two_concurrent_preflights_enqueue_once(self):
        # A 가 '보내는 중'을 만든 뒤 적재하기 직전에 B 가 끝까지 돈다 → B 는 적재하지 않는다(배타 생성이 적재할 쪽을 정한다).
        seen = []

        def a_enqueue():
            seen.append(pf._notice_once("t", "f1", self.enqueue("t", "f1")))
            return self.enqueue("t", "f1")()

        self.assertEqual(pf._notice_once("t", "f1", a_enqueue), "sent")
        self.assertEqual(seen, ["already"])
        # A 가 적재한 뒤 '보냄' 전에 B 가 돈다 → 역시 적재하지 않는다.
        seen.clear()

        def a_enqueue_then_b():
            ok = self.enqueue("t", "f2")()
            seen.append(pf._notice_once("t", "f2", self.enqueue("t", "f2")))
            return ok

        self.assertEqual(pf._notice_once("t", "f2", a_enqueue_then_b), "sent")
        self.assertEqual(seen, ["already"])
        q = self.queued()
        self.assertEqual(len(q), 1, "한 과제(t)의 대기 기록 하나")
        self.assertEqual(q[0]["idempotency_keys"], ["t-f1", "t-f2"], "각 지문은 한 번씩만 적재됐다")
        self.assertEqual(q[0]["coalesced_count"], 1)
        self.assertEqual(self.drain(), 1)

    def test_unwritable_store_enqueues_nothing(self):
        os.makedirs(os.path.join(self.pack, "state"), exist_ok=True)
        with open(os.path.join(self.pack, "state", "notice-marks"), "w") as f:
            f.write("x")
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            for _ in range(3):
                self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "unrecorded")
        self.assertEqual(self.queued(), [])
        self.assertEqual(err.getvalue().count("적재하지 않음"), 3)

    def test_marks_folder_that_is_not_a_folder_is_not_read_as_pending(self):
        # ★T2i(EC6 수정 — 적색 실행이 찾음): 표지 폴더 자리가 **파일**이면 `makedirs` 가 FileExistsError 를 냈고, 그것이 '보내는
        #   중 표지가 이미 있음'으로 읽혀 기록 없이 매 점검 다시 적재했다. 폴더 자리가 파일 · 파일을 가리키는 링크면 '기록 불가'다.
        st = os.path.join(self.pack, "state")
        os.makedirs(st, exist_ok=True)
        marks = os.path.join(st, "notice-marks")
        other = os.path.join(self.root, "a-file")
        with open(other, "w") as f:
            f.write("x")
        for form in ("file", "link-to-file"):
            if os.path.lexists(marks):
                os.remove(marks)
            if form == "file":
                with open(marks, "w") as f:
                    f.write("x")
            else:
                os.symlink(other, marks)
            with self.assertRaises(NotADirectoryError, msg=form):
                pf._notice_create_mark(self.mark("t", "f1", "pending"))
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "unrecorded", form)
            self.assertEqual(self.queued(), [], form)

    # ★T2i(RULINGS FH3): 적재마다 자기 표지 · 다시 적재는 번호로 묶음 — 한 지문의 배달은 저장소가 어떻든 N + 1 번 이하.
    def test_fh3_sent_never_writable_is_bounded(self):
        os.makedirs(self.mark("t", "f1", "sent"))   # '보냄' 자리가 폴더 — 만들 수 없고, '보냄'으로 세지도 않는다
        delivered = 0
        outcomes = []
        with contextlib.redirect_stderr(io.StringIO()):
            for _ in range(pf.NOTICE_RETRY_MAX + 4):
                outcomes.append(pf._notice_once("t", "f1", self.enqueue("t", "f1")))
                delivered += self.drain()
                self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(delivered, pf.NOTICE_RETRY_MAX + 1, outcomes)
        self.assertEqual(outcomes[:pf.NOTICE_RETRY_MAX + 1], ["sent"] * (pf.NOTICE_RETRY_MAX + 1))
        self.assertEqual(set(outcomes[pf.NOTICE_RETRY_MAX + 1:]), {"exhausted"}, "그 뒤로는 조용하다")

    def test_fh3_folder_turns_read_only_after_the_first_enqueue(self):
        d = os.path.join(self.pack, "state", "notice-marks")

        def enqueue_then_lock():
            ok = self.enqueue("t", "f1")()
            os.chmod(d, 0o555)
            return ok

        self.addCleanup(lambda: os.path.isdir(d) and os.chmod(d, 0o755))
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(pf._notice_once("t", "f1", enqueue_then_lock), "sent")
            self.assertEqual(self.drain(), 1)
            for _ in range(3):
                self.clock[0] += pf.NOTICE_PENDING_STALE_S
                self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "unrecorded")
        self.assertEqual(self.drain(), 0, "다시 적재의 표지를 만들 수 없으면 적재하지 않는다")

    def test_fh3_two_stale_retries_at_once_enqueue_once(self):
        pf._notice_create_mark(self.mark("t", "f1", "pending"), "f1")
        self.clock[0] += pf.NOTICE_PENDING_STALE_S
        seen = []

        def a_enqueue():
            seen.append(pf._notice_once("t", "f1", self.enqueue("t", "f1")))
            return self.enqueue("t", "f1")()

        self.assertEqual(pf._notice_once("t", "f1", a_enqueue), "sent")
        self.assertEqual(seen, ["already"], "B 는 A 의 retry-1 표지를 보고 적재하지 않는다")
        self.assertTrue(os.path.exists(self.mark("t", "f1", "retry-1")))
        self.assertEqual(self.drain(), 1)

    def test_fh3_two_fingerprints_keep_each_others_marks(self):
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertEqual(pf._notice_once("t", "f2", self.enqueue("t", "f2")), "sent")
        for fp in ("f1", "f2"):
            self.assertTrue(os.path.isfile(self.mark("t", fp, "pending")) and os.path.isfile(self.mark("t", fp, "sent")), fp)
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already")

    def test_fh3_non_regular_sent_is_not_sent(self):
        os.makedirs(os.path.join(self.pack, "state", "notice-marks"), exist_ok=True)
        os.symlink(os.path.join(self.root, "nowhere"), self.mark("t", "f1", "sent"))   # 끊긴 링크
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent", "한 번도 받지 않은 알림은 보낸다")
        self.assertEqual(len(self.queued()), 1)
        with open(self.mark("t", "f2", "sent"), "w", encoding="utf-8") as f:
            json.dump({"fp": "other"}, f)   # 다른 지문을 담은 '보냄' = 보냄 아님
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(pf._notice_once("t", "f2", lambda: True), "sent")

    def test_fh3_marks_are_removed_by_age_only(self):
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        pf._notice_create_mark(self.mark("t", "f9", "pending"), "f9")       # '보냄' 없는 지문
        self.clock[0] += pf.NOTICE_MARK_MAX_AGE_S + 1
        pf._notice_gc()
        self.assertFalse(os.path.exists(self.mark("t", "f1", "sent")), "'보냄'이 오래된 지문의 표지는 치운다")
        self.assertFalse(os.path.exists(self.mark("t", "f1", "pending")))
        self.assertTrue(os.path.exists(self.mark("t", "f9", "pending")), "'보냄' 없는 지문의 표지는 남긴다(횟수 상한)")

    def test_failed_enqueue_keeps_its_mark(self):
        # ★T2i(RULINGS GB1): 실패한 적재의 표지도 남는다 — 그 시도는 번호를 소비한다.
        self.assertEqual(pf._notice_once("t", "f1", lambda: False), "failed")
        self.assertTrue(os.path.exists(self.mark("t", "f1", "pending")), "표지는 거둬들이지 않는다")
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "already", "방금의 시도가 있으면 다시 적재하지 않는다")
        self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(pf._notice_once("t", "f1", self.enqueue("t", "f1")), "sent")
        self.assertTrue(os.path.exists(self.mark("t", "f1", "retry-1")))

    def _ledger_unwritable(self):
        wk = os.path.join(self.ws, "_round", "wakeups")
        os.makedirs(os.path.join(wk, "queue.jsonl"), exist_ok=True)   # 감사 원장 자리가 폴더 — 대기 폴더는 쓸 수 있음

    def _drain_count(self):
        n = len(self.queued())
        subprocess.run([sys.executable, self.wakeup, "drain", "--deliver"], capture_output=True, text=True, timeout=60, env=self._deliver_env())
        return n

    def test_gb1_ledger_unwritable_deliveries_stop_at_the_bound(self):
        # ★T2i(RULINGS GB1): 실제 큐 — 대기 폴더는 쓸 수 있고 감사 원장은 못 쓴다: 적재 도구는 항목을 저장한 뒤 원장에서 실패하고,
        #   drain 은 배달(대기 항목 제거) 뒤 원장에서 실패한다. 점검 · drain 을 되풀이해도 배달은 N + 1 에서 멈춘다.
        self._ledger_unwritable()
        delivered, outcomes = 0, []
        for _ in range(pf.NOTICE_RETRY_MAX + 5):
            outcomes.append(pf._notice_once("t", "f1", self.enqueue("t", "f1")))
            delivered += self._drain_count()
            self.clock[0] += pf.NOTICE_PENDING_STALE_S
        self.assertEqual(delivered, pf.NOTICE_RETRY_MAX + 1, outcomes)
        self.assertEqual(outcomes[0], "failed", "도구는 실패를 알렸지만 항목은 저장됐다")
        self.assertEqual(set(outcomes[pf.NOTICE_RETRY_MAX + 1:]), {"exhausted"}, outcomes)

    def test_gb1_a_stop_after_the_store_is_bounded(self):
        # 큐가 받은 뒤 '보냄' 전에 프로세스가 멈춤(적재 뒤 예외) — 표지는 남고, 그 뒤의 점검은 번호를 매겨 N + 1 번까지만.
        def store_then_stop():
            self.enqueue("t", "f1")()
            raise KeyboardInterrupt("stopped after the store")
        with self.assertRaises(KeyboardInterrupt):
            pf._notice_once("t", "f1", store_then_stop)
        delivered = self._drain_count()
        for _ in range(pf.NOTICE_RETRY_MAX + 4):
            self.clock[0] += pf.NOTICE_PENDING_STALE_S
            with contextlib.redirect_stderr(io.StringIO()):
                pf._notice_once("t", "f1", self.enqueue("t", "f1"))
            delivered += self._drain_count()
        self.assertLessEqual(delivered, pf.NOTICE_RETRY_MAX + 1)
        self.assertEqual(delivered, 2, "멈춘 시도 하나 + 번호를 매긴 다시 적재 하나 — 그 뒤 '보냄'이 있어 조용하다")
        self.assertTrue(os.path.exists(self.mark("t", "f1", "sent")))

    def test_result_sentences(self):
        self.assertEqual(set(pf.NOTICE_RESULT_SENTENCES), {"sent", "already", "unrecorded", "exhausted", "failed"})
        self.assertEqual(pf.NOTICE_RESULT_SENTENCES["exhausted"],
                         "wakeup 적재하지 않음(같은 알림을 이미 정해진 횟수만큼 적재했으나 '보냄' 기록이 남지 않음 — 더 보내지 않는다)")
        self.assertEqual(pf.NOTICE_RESULT_SENTENCES["unrecorded"],
                         "wakeup 적재하지 않음(알림 기록을 남길 수 없음 — 기록 없이 보내면 매 점검 되풀이된다)")


class ScheduleWriters(Rig):
    def _spy_fdopen(self):
        seen = []
        real = os.fdopen

        def spy(fd, *a, **kw):
            seen.append(kw.get("newline"))
            return real(fd, *a, **kw)
        return seen, spy

    def test_c16_writes_atomically_with_lf_and_keeps_mode(self):
        p = os.path.join(self.pack, "schedule.json")
        with open(p, "w", encoding="utf-8") as f:
            f.write('{"jobs": []}')
        os.chmod(p, 0o640)
        ino = os.stat(p).st_ino
        seen, spy = self._spy_fdopen()
        with mock.patch.object(pf.os, "fdopen", spy):
            st, detail = self.run_check("c16_report_schedule", "C16")
        self.assertEqual(st, FIXED, detail)
        self.assertIn("\n", seen, "임시 파일을 LF(newline='\\n')로 쓴다")
        self.assertNotEqual(os.stat(p).st_ino, ino, "제자리 절단이 아니라 임시 파일 + 원자 교체")
        self.assertEqual(os.stat(p).st_mode & 0o777, 0o640, "원본 권한 유지")
        data = json.load(open(p, encoding="utf-8"))
        self.assertTrue(any(j.get("id") == "owner-progress-gate-5min" for j in data["jobs"]))
        self.assertNotIn(b"\r", open(p, "rb").read())
        leftovers = [n for n in os.listdir(self.pack) if n.startswith(".schedule.")]
        self.assertEqual(leftovers, [], "임시 파일 잔재 없음")

    def test_dept_schedule_seed_writes_lf(self):
        p = os.path.join(self.root, "dept-schedule.json")
        seen, spy = self._spy_fdopen()
        with mock.patch.object(ds.os, "fdopen", spy):
            self.assertEqual(ds.seed(p), 0)
        self.assertEqual(seen, ["\n"], "부서 일정 심기는 LF")
        self.assertNotIn(b"\r", open(p, "rb").read())


class BrokenJsonBackups(Rig):
    """0.15.4 floor: preflight --fix moves a broken JSON file aside; a later one never takes an earlier copy's name."""

    def test_every_broken_copy_survives(self):
        p = os.path.join(self.pack, "agents.json")
        check = pf.Preflight(fix=True, skips=[], mode="fix")

        def reinstall():
            with open(p, "wb") as f:
                f.write(b"{}\n")
            return True
        check.repair_via_init_pack = reinstall
        broken = [b"{ first\n", b"{ second\n", b"{ third\n"]
        for data in broken:
            with open(p, "wb") as f:
                f.write(data)
            self.assertTrue(check.restore_broken_json(p))
        kept = {}
        for n in os.listdir(self.pack):
            if n.startswith("agents.json.broken-preflight"):
                with open(os.path.join(self.pack, n), "rb") as f:
                    kept[n] = f.read()
        self.assertEqual(sorted(kept.values()), sorted(broken), "a broken copy was written over: %s" % kept)
        self.assertEqual(kept.get("agents.json.broken-preflight"), broken[0], "the first copy keeps its name")


if __name__ == "__main__":
    unittest.main(verbosity=2)
