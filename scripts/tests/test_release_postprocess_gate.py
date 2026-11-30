"""release-postprocess.py 의 Gatekeeper 게이트 훅(F2)의 밀폐 unittest — 네트워크·토큰·실 DMG 불요.

★왜 이 테스트가 필요한가
  후처리(`scripts/release-postprocess.py`)는 **발행될 실물 바이트**(draft 백업 자산)를 만지는
  마지막 로컬 지점이다. 거기 신설된 Gatekeeper 게이트(`gatekeeper_gate`)가 fail-open 이면 —
  게이트 rc 1(FAIL)·2(판정 불가)를 통과로 세거나, macOS 밖에서 조용히 skip 하거나, main 이
  업로드 **뒤에** 게이트를 부르면 — 봉인 파손 DMG 가 그대로 --apply 되어 2026-08-01 사고
  ("손상되었기 때문에 열 수 없습니다")가 발행 층위에서 재발한다.
  **"통과해선 안 될 rc"를 여기 전부 못박는다.**

★설계
  실제 게이트 스크립트(hdiutil·spctl — macOS 전용·무겁다) 대신 **페이크 게이트**(호출을 기록
  파일에 남기고 지정 rc 로 죽는 셸 스크립트)를 주입한다. 주입 지점은 `gatekeeper_gate` 의
  테스트 전용 키워드 인자(gate_script·user_path_script·sys_platform·machine)다.
  실물 대조는 별도다 — `python3 scripts/release-postprocess.py v0.14.19`(dry-run · 백업 실물
  DMG 에 실평가). 경로는 전부 tempfile — 개인 경로·실 홈 디렉터리 금지(test_release_verify.py 관례).

★확장(2026-08-20 · codex REVISE 수리): 이 파일은 release-gate-gatekeeper.sh 의 두 계약도 박제한다.
  · F1 — SEAL-2 전칭 검사 적대 픽스처 2종(총계 상쇄·표본 밖 flags 변조 → FAIL) — 합성 트리
    (tempfile · 라이브 앱·저장소 무접촉)에 --seal2-only(진단 전용 · ⑤ 단독)로 실검증.
  · F2 — degraded(spctl 실평가 불능)=판정 불가(exit 2) 폐쇄 + 진단 플래그
    (--diagnose-degraded-ok·--seal2-only)가 발행 경로(release-postprocess.py·release.yml)에
    실리지 않는다는 문자열 핀 2건.
  · ⑦ — DMG 봉투 축(격리 사본 DMG 자체의 stapler validate + spctl --type open
    --context context:primary-signature · W-C C2 2026-09-03)의 소스 계약·음성 대조·.app 모드
    비적용·release.yml 요약 승격 4건(DmgAxisTests).

사용: python3 scripts/tests/test_release_postprocess_gate.py
"""

import contextlib
import hashlib
import importlib.util
import io
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

# ★하이픈 파일명(`release-postprocess.py`)은 `import` 문으로 못 부른다 — importlib 로 직접
#   적재한다(test_release_verify.py 와 같은 이유·같은 관례).
_RP_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "release-postprocess.py")
_spec = importlib.util.spec_from_file_location("release_postprocess", _RP_PATH)
rp = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(rp)

_HERE = os.path.dirname(os.path.abspath(__file__))
_GATE_SH = os.path.join(_HERE, "..", "release-gate-gatekeeper.sh")
_RELEASE_YML = os.path.join(_HERE, "..", "..", ".github", "workflows", "release.yml")

V = "0.14.19"


class GatekeeperGateHookTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name
        for arch in ("aarch64", "x64"):
            with open(os.path.join(self.root, "cys_%s_%s.dmg" % (V, arch)), "wb") as fh:
                fh.write(b"\x78\x01fake-dmg-" + arch.encode())
        self.log = os.path.join(self.root, "calls.log")

    def tearDown(self):
        self._tmp.cleanup()

    # ── 헬퍼 ──────────────────────────────────────────────────────────────
    def fake_gate(self, name, rc):
        """호출을 기록하고 지정 rc 로 끝나는 페이크 게이트를 만든다(exit 0/1/2 주입 지점)."""
        path = os.path.join(self.root, name)
        with open(path, "w") as fh:
            fh.write('#!/bin/sh\necho "%s $*" >> "%s"\nexit %d\n' % (name, self.log, rc))
        os.chmod(path, 0o755)
        return path

    def calls(self):
        if not os.path.exists(self.log):
            return []
        with open(self.log) as fh:
            return fh.read().splitlines()

    def run_gate(self, gate_rc=0, user_rc=0, **kw):
        kw.setdefault("sys_platform", "darwin")
        kw.setdefault("machine", "arm64")
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = rp.gatekeeper_gate(self.root, V,
                                    gate_script=self.fake_gate("gate.sh", gate_rc),
                                    user_path_script=self.fake_gate("userpath.sh", user_rc),
                                    **kw)
        return rc, err.getvalue()

    # ── 0. 기준선 ─────────────────────────────────────────────────────────
    def test_00_exit0_passes_and_covers_both_dmgs(self):
        """이게 깨지면 정상 릴리스가 발행 불능(과차단) — 또는 DMG 한쪽이 무검증으로 샌다."""
        rc, _ = self.run_gate(gate_rc=0, user_rc=0)
        self.assertEqual(rc, 0)
        static_calls = [c for c in self.calls() if c.startswith("gate.sh")]
        self.assertEqual(len(static_calls), 2, "정적판이 DMG 2종 전부를 보지 않았다")
        joined = "\n".join(static_calls)
        self.assertIn("cys_%s_aarch64.dmg" % V, joined)
        self.assertIn("cys_%s_x64.dmg" % V, joined)

    def test_01_native_dmg_also_gets_user_path_gate(self):
        """arm64 맥에서 aarch64 DMG 에 상위판(⑥ 봉인 자기파괴 재현)이 안 얹히면
        2026-08-01 사고 경로(.pyc 봉인 자기파괴)가 발행 층위에서 무검증으로 남는다."""
        rc, _ = self.run_gate(machine="arm64")
        self.assertEqual(rc, 0)
        user_calls = [c for c in self.calls() if c.startswith("userpath.sh")]
        self.assertEqual(len(user_calls), 1)
        self.assertIn("cys_%s_aarch64.dmg" % V, user_calls[0])

    def test_02_nonnative_dmg_stays_static_only(self):
        """arm64 에서 x64 DMG 에 상위판을 걸면 Rosetta 2 의존으로 구조적 FAIL 이 되고,
        늘 빨간 게이트는 사람이 끄게 된다(release-gate-gatekeeper.sh 머리 주석
        「verify-gatekeeper-user-path.sh 와의 관계」의 분리 근거)."""
        self.run_gate(machine="arm64")
        self.assertEqual([c for c in self.calls()
                          if c.startswith("userpath.sh") and ("cys_%s_x64.dmg" % V) in c], [])

    def test_03_intel_host_flips_native_to_x64(self):
        """호스트 아키 판정이 고정(aarch64)이면 Intel 맥에서 돌릴 때 상위판이
        자기가 실행 못 하는 DMG 를 잡아 구조적 FAIL — native 는 호스트를 따라야 한다."""
        rc, _ = self.run_gate(machine="x86_64")
        self.assertEqual(rc, 0)
        user_calls = [c for c in self.calls() if c.startswith("userpath.sh")]
        self.assertEqual(len(user_calls), 1)
        self.assertIn("cys_%s_x64.dmg" % V, user_calls[0])

    # ── 1. fail-closed: 통과해선 안 될 rc ─────────────────────────────────
    def test_04_gate_exit1_blocks_with_nonzero(self):
        """rc=1(FAIL)을 통과로 세면 봉인 파손 DMG 가 그대로 --apply 된다."""
        rc, err = self.run_gate(gate_rc=1)
        self.assertEqual(rc, 1)
        self.assertIn("::error::", err)

    def test_05_gate_exit2_blocks_identically(self):
        """rc=2(판정 불가)를 통과로 세면 '측정 불능=통과' 구멍 — 1과 똑같이 죽어야 한다."""
        rc, err = self.run_gate(gate_rc=2)
        self.assertEqual(rc, 2)
        self.assertIn("::error::", err)

    def test_06_user_path_failure_blocks_even_when_static_passed(self):
        """정적판 PASS 가 상위판 FAIL 을 덮으면 ⑥(봉인 자기파괴)이 장식이 된다."""
        rc, _ = self.run_gate(gate_rc=0, user_rc=1)
        self.assertEqual(rc, 1)

    def test_06b_user_path_exit2_blocks_and_surfaces_cause(self):
        """상위판(verify-gatekeeper-user-path.sh)이 rc=2(판정 불가 · 예: Gatekeeper GUI 프롬프트 대기 상한 초과)를
        돌려주면 --apply 를 거부(rc=2 반환)하고 게이트 마지막 줄의 사유를 콘솔 오류에 함께 싣는다(B-437)."""
        from unittest import mock
        user_sh = os.path.join(self.root, "userpath-rc2.sh")
        reason = "UNMEASURED ⑥-A ★봉인 자기파괴 재현 | Gatekeeper GUI prompt pending or exec held (no result within 2 s)"
        verdict = "판정: UNMEASURED(판정 불가) — Gatekeeper GUI prompt pending or exec held (no result within 2 s). 통과가 아니다(배포 금지)."
        with open(user_sh, "w", encoding="utf-8") as fh:
            fh.write('#!/bin/sh\necho "%s"\necho "═══ 7 PASS / 0 FAIL / 2 UNMEASURED ═══"\necho "%s"\nexit 2\n'
                     % (reason, verdict))
        os.chmod(user_sh, 0o755)
        gate_sh = self.fake_gate("gate.sh", 0)
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = rp.gatekeeper_gate(self.root, V,
                                    gate_script=gate_sh,
                                    user_path_script=user_sh,
                                    sys_platform="darwin",
                                    machine="arm64")
        self.assertEqual(rc, 2)
        err_txt = err.getvalue()
        self.assertIn("::error::Gatekeeper 게이트 차단 rc=2", err_txt)
        self.assertIn("Gatekeeper GUI prompt pending or exec held (no result within 2 s)", err_txt)

        # main(["release-postprocess.py", "v...", "--apply"]) 도 동일하게 rc=2 로 즉시 중단하고 업로드(urlopen)를 단 1건도 호출하지 않는다
        tag = "v" + V
        assets_dir = os.path.join(self.root, tag + "-assets")
        os.makedirs(assets_dir, exist_ok=True)
        asset_names = [
            "cys_%s_aarch64.dmg" % V,
            "cys_%s_x64.dmg" % V,
            "cys_%s_x64-setup.exe" % V,
            "cys_%s_x64-setup.zip" % V,
        ]
        fake_assets = []
        for idx, name in enumerate(asset_names, start=1):
            p = os.path.join(assets_dir, name)
            with open(p, "wb") as fh:
                fh.write(b"stub-" + name.encode("ascii"))
            # digest: real release assets carry it (measured 14/14 v0.14.54, 6/6 v0.14.55 draft); H-05 D2 re-downloads without it
            with open(p, "rb") as fh:
                dg = "sha256:" + hashlib.sha256(fh.read()).hexdigest()
            fake_assets.append({"id": idx, "name": name, "size": os.path.getsize(p), "digest": dg,
                                "url": "https://example.invalid/" + name})
        uploads = []
        err_main = io.StringIO()
        orig_gate = rp.gatekeeper_gate
        with mock.patch.object(rp, "BACKUP_ROOT", self.root), \
             mock.patch.object(rp, "gatekeeper_gate", side_effect=lambda outdir, ver, unsafe_skip=False: orig_gate(
                 outdir, ver, unsafe_skip=unsafe_skip,
                 gate_script=gate_sh, user_path_script=user_sh,
                 sys_platform="darwin", machine="arm64")), \
             mock.patch.object(rp, "token", return_value="fake-tok"), \
             mock.patch.object(rp, "api", return_value={"tag_name": tag, "draft": True, "assets": fake_assets, "upload_url": "https://example.invalid/up{?name}"}), \
             mock.patch.object(rp.urllib.request, "urlopen", side_effect=lambda *a, **k: uploads.append(a)), \
             contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err_main):
            rc_main = rp.main(["release-postprocess.py", tag, "--apply"])
        self.assertEqual(rc_main, 2)
        self.assertEqual(uploads, [], "--apply 가 exit 2 에서 차단되지 않고 업로드를 호출했다")
        self.assertIn("Gatekeeper GUI prompt pending or exec held (no result within 2 s)", err_main.getvalue())

    def test_07_non_macos_is_fail_closed_not_skip(self):
        """macOS 밖 무음 skip = 무검증 발행. 판정 불가(비영)로 죽고, 게이트를 돌린
        척(호출 기록)도 남기면 안 된다."""
        rc, err = self.run_gate(sys_platform="linux")
        self.assertEqual(rc, 2)
        self.assertIn("::error::", err)
        self.assertEqual(self.calls(), [])

    def test_08_missing_dmg_is_fail_closed(self):
        """대상 DMG 부재를 통과로 세면 '자산이 없어서 검사를 못 한 묶음'이 발행된다."""
        os.remove(os.path.join(self.root, "cys_%s_x64.dmg" % V))
        rc, _ = self.run_gate()
        self.assertEqual(rc, 2)

    # ── 2. 비상 탈출구 ────────────────────────────────────────────────────
    def test_09_unsafe_skip_opens_loudly_and_runs_nothing(self):
        """탈출구는 열리되 **조용히** 열리면 안 된다 — LOUD 경고 2줄이 사라지면
        평시 우회 플래그로 변질된다(--force-no-verify 선례 동형)."""
        rc, err = self.run_gate(unsafe_skip=True)
        self.assertEqual(rc, 0)
        self.assertEqual(self.calls(), [])
        loud = [ln for ln in err.splitlines() if ln.startswith("!!!!")]
        self.assertGreaterEqual(len(loud), 2, "LOUD 경고 2줄 계약 위반: %r" % err)


class MainWiringContractTests(unittest.TestCase):
    """main() 배선 계약 — 함수가 아무리 옳아도 main 이 안 부르거나(또는 업로드 뒤에 부르면)
    게이트는 장식이다. main 은 token()이 필요해 밀폐 실행이 불가하므로 원문으로 박제한다
    (javis_cycle_verifier.py 의 소스 계약 검사 관례)."""

    def setUp(self):
        with open(_RP_PATH, encoding="utf-8") as fh:
            self.src = fh.read()

    def test_10_gate_called_after_selfverify_and_before_upload(self):
        call = self.src.index("gate_rc = gatekeeper_gate(")
        selfverify = self.src.index("자기 검증 통과")
        upload = self.src.index("── 6. 업로드")
        self.assertGreater(call, selfverify, "게이트가 자기 검증(4단계)보다 앞이다")
        self.assertLess(call, upload, "게이트가 업로드 뒤다 — --apply 를 못 막는다")

    def test_11_unsafe_flag_parsed_from_argv_default_off(self):
        self.assertIn('"--unsafe-skip-gatekeeper" in argv', self.src)

    def test_12_gate_return_value_terminates_main(self):
        """반환값을 버리면(호출만 하면) 비영 rc 가 통과로 둔갑한다."""
        self.assertIn("if gate_rc:\n        return gate_rc", self.src)


class DiagnoseFlagAbsencePins(unittest.TestCase):
    """F2 핀 — 진단 전용 플래그(--diagnose-degraded-ok·--seal2-only)가 발행 경로에 실리는
    순간 빨개진다. 게이트 스크립트가 아무리 옳아도 발행 경로가 진단 플래그를 실으면
    degraded 가 도로 rc=0 이 된다 — 문자열 층위에서 못박는다(F2 수리 2026-08-20)."""

    #   --gktool-only 편입(2026-09-08): 이걸 발행 경로가 실으면 ⑨ 만 돌고 ①~⑧ 이 통째로
    #   건너뛰어진다 — --seal2-only·--runtime-manifest-only 와 정확히 같은 계급의 우회다.
    DIAG_FLAGS = ("--diagnose-degraded-ok", "--seal2-only", "--gktool-only")

    def test_13_postprocess_source_carries_no_diagnose_flag(self):
        with open(_RP_PATH, encoding="utf-8") as fh:
            src = fh.read()
        for flag in self.DIAG_FLAGS:
            self.assertNotIn(flag, src,
                             "release-postprocess.py 가 진단 전용 플래그를 실었다: %s" % flag)

    def test_14_release_yml_carries_no_diagnose_flag(self):
        with open(_RELEASE_YML, encoding="utf-8") as fh:
            yml = fh.read()
        # 핀의 전제: 게이트 스텝 실재 — 스텝 자체가 사라지면 플래그 부재 단언은 공허하다.
        self.assertIn("release-gate-gatekeeper.sh", yml,
                      "게이트 스텝이 release.yml 에서 사라졌다 — 무검증 발행 경로")
        for flag in self.DIAG_FLAGS:
            self.assertNotIn(flag, yml,
                             "release.yml 이 진단 전용 플래그를 실었다: %s" % flag)

    def test_14b_every_workflow_carries_no_bypass_flag(self):
        """★스캔 대상을 **전 워크플로**로 넓힌다(2026-09-17 · 성찰 지적 PP-3).

        종전 핀의 실제 대상은 release.yml 하나뿐이었다. 그런데 게이트를 발행 차단 근거로
        소비하는 자동 경로는 그 뒤로 늘었다(release-postprocess.yml). '금지'가 새 경로에
        대해서는 주석 한 줄로만 지켜지고 있었다는 뜻이다 — 새 워크플로가 추가될 때마다
        사람이 기억해야 하는 금지는 언젠가 잊힌다. 그래서 대상을 열거하지 않고 훑는다.

        `--unsafe-skip-gatekeeper` 도 함께 본다: 종전 어느 검체도 워크플로에서 그 플래그의
        부재를 보지 않았다(release-postprocess.py 소스에서 인자 파싱 존재만 확인했다).
        """
        wf_dir = os.path.join(_HERE, "..", "..", ".github", "workflows")
        names = sorted(n for n in os.listdir(wf_dir) if n.endswith((".yml", ".yaml")))
        self.assertTrue(names, "워크플로 디렉터리가 비었다 — 이 핀이 아무것도 지키지 않는다")
        banned = tuple(self.DIAG_FLAGS) + ("--unsafe-skip-gatekeeper",)
        for name in names:
            with open(os.path.join(wf_dir, name), encoding="utf-8") as fh:
                body = fh.read()
            # 주석에서의 **금지 고지**는 허용한다 — 실제로 스크립트에 실렸는지만 본다.
            code = "\n".join(
                ln for ln in body.splitlines() if not ln.lstrip().startswith("#")
            )
            for flag in banned:
                self.assertNotIn(
                    flag, code,
                    "%s 가 게이트 우회 플래그를 실었다: %s" % (name, flag))


class Seal2UniversalCheckTests(unittest.TestCase):
    """F1 적대 픽스처 — SEAL-2 전칭 검사(파일별 대응·고아·flags 전수)를 합성 트리로 박제.

    구판(레벨별 총계 동일성 + 표본 25개 flags)이 통과시키던 두 결함을 FAIL 로 못박는다:
      (a) 결손 1 + 동수 고아 1 = 총계 상쇄   (b) 구판 표본 밖 1개 flags 변조.
    트리는 tempfile 합성(라이브 앱·저장소 무접촉) — 검사는 파일명 + 헤더 8바이트만 보므로
    pyc 본문은 위조로 충분하다. 호출은 --seal2-only(⑤ 단독 · hdiutil/spctl 불요)."""

    TAG = "cpython-312"   # 픽스처 안 태그 — 게이트는 이 값을 하드코딩하지 않고 파일명에서 추출한다

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.app = os.path.join(self._tmp.name, "Fake.app")
        self.pkg = os.path.join(self.app, "Contents", "Resources", "runtime",
                                "python", "lib", "pkg")
        self.cache = os.path.join(self.pkg, "__pycache__")
        os.makedirs(self.cache)
        # 3N > 25(구판 표본 상한) — "표본 밖" 변조 지점이 실제로 존재하도록 N=12(pyc 36개).
        for i in range(12):
            with open(os.path.join(self.pkg, "m%02d.py" % i), "w") as fh:
                fh.write("x = %d\n" % i)
            for opt in ("", ".opt-1", ".opt-2"):
                self._pyc(os.path.join(self.cache, "m%02d.%s%s.pyc" % (i, self.TAG, opt)))

    def tearDown(self):
        self._tmp.cleanup()

    def _pyc(self, path, flags=1):
        with open(path, "wb") as fh:
            fh.write(b"\x6f\x0d\x0d\x0a")          # magic 4B — 게이트는 값 대조를 안 한다(버전 무관)
            fh.write(struct.pack("<I", flags))     # flags 4B (PEP 552 · 1 = unchecked-hash)
            fh.write(b"\x00" * 8)                  # source-hash 8B — 내용 무관

    def _run(self):
        p = subprocess.run(["bash", _GATE_SH, "--seal2-only", self.app],
                           capture_output=True, text=True)
        return p.returncode, p.stdout + p.stderr

    def test_15_baseline_synthetic_tree_passes(self):
        """기준선 rc=0 — 이게 깨지면 아래 FAIL 단언들은 '무조건 빨간 검사'를 오독한 것이다."""
        rc, out = self._run()
        self.assertEqual(rc, 0, out)
        self.assertIn("OK:", out)

    def test_16_missing_plus_orphan_cancellation_fails(self):
        """(a) 한 소스의 pyc 1종 삭제 + 동수 고아 추가 — 레벨별 총계가 그대로라 구판은 초록."""
        os.remove(os.path.join(self.cache, "m00.%s.opt-2.pyc" % self.TAG))
        self._pyc(os.path.join(self.cache, "ghost.%s.opt-2.pyc" % self.TAG))  # 소스 없는 고아
        rc, out = self._run()
        self.assertEqual(rc, 1, out)
        self.assertIn("MISSING", out)
        self.assertIn("ORPHAN", out)

    def test_17_out_of_sample_flags_tamper_fails(self):
        """(b) 구판 표본(정렬 선두 25개) 밖의 1개를 flags=3 으로 변조 — 전수 판독만 잡는다."""
        victim = sorted(os.listdir(self.cache))[-1]   # 정렬 마지막 = 36개 중 36번째 — 구판 [:25] 밖
        self._pyc(os.path.join(self.cache, victim), flags=3)
        rc, out = self._run()
        self.assertEqual(rc, 1, out)
        self.assertIn("BADFLAGS", out)


@unittest.skipUnless(sys.platform == "darwin",
                     "게이트 전체 실행은 macOS 도구(hdiutil·spctl 등)가 필요하다")
class DegradedClosureTests(unittest.TestCase):
    """F2 — degraded(spctl 실평가 불능)는 기본 모드에서 판정 불가(exit 2)로 폐쇄된다.
    주입점 CYS_GATE_FORCE_DEGRADED=1 은 degraded **방향으로만** 강제한다(full 을 강제하는
    주입점은 우회 벡터라 없다)."""

    def _mini_app(self, root):
        pkg = os.path.join(root, "Fake.app", "Contents", "Resources", "runtime",
                           "python", "lib", "pkg")
        cache = os.path.join(pkg, "__pycache__")
        os.makedirs(cache)
        with open(os.path.join(pkg, "a.py"), "w") as fh:
            fh.write("x = 1\n")
        for opt in ("", ".opt-1", ".opt-2"):
            with open(os.path.join(cache, "a.cpython-312%s.pyc" % opt), "wb") as fh:
                fh.write(b"\x6f\x0d\x0d\x0a" + struct.pack("<I", 1) + b"\x00" * 8)
        return os.path.join(root, "Fake.app")

    def test_18_degraded_closes_exit2_with_gate_mode_line(self):
        env = dict(os.environ, CYS_GATE_FORCE_DEGRADED="1")
        p = subprocess.run(["bash", _GATE_SH, "/nonexistent-target.dmg"],
                           capture_output=True, text=True, env=env)
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        # 폐쇄 직전 GATE_MODE=degraded 를 stdout 마지막 줄로 출력한다(헤더 GATE_MODE 계약).
        lines = [ln for ln in p.stdout.splitlines() if ln.strip()]
        self.assertEqual(lines[-1], "GATE_MODE=degraded", p.stdout)
        # 폐쇄는 대상 평가 이전이다 — 개별 검사(①-⑤)가 하나도 돌지 않아야 한다.
        self.assertNotIn("── 대상 앱", p.stdout)

    def test_19_diagnose_flag_keeps_degraded_open_with_loud_notice(self):
        """진단 옵트인은 폐쇄를 열되(판정 도달 exit 0·1) LOUD 고지를 남긴다 — 가짜 앱은
        codesign 에서 FAIL 이므로 판정 도달 = exit 1 + GATE_MODE=degraded 마지막 줄."""
        with tempfile.TemporaryDirectory() as td:
            app = self._mini_app(td)
            env = dict(os.environ, CYS_GATE_FORCE_DEGRADED="1")
            p = subprocess.run(["bash", _GATE_SH, "--diagnose-degraded-ok", app],
                               capture_output=True, text=True, env=env)
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)   # 판정 도달(폐쇄 아님)
        lines = [ln for ln in p.stdout.splitlines() if ln.strip()]
        self.assertEqual(lines[-1], "GATE_MODE=degraded", p.stdout)
        loud = [ln for ln in p.stdout.splitlines() if ln.startswith("!!!!")]
        self.assertGreaterEqual(len(loud), 2, "LOUD 고지 2줄 계약 위반: %r" % p.stdout)


class DmgAxisTests(unittest.TestCase):
    """⑦ DMG 봉투 축 — 격리 사본 **DMG 자신**의 공증 티켓·Gatekeeper 열기 평가 (W-C C2 · 2026-09-03).

    ★왜 이 축이 필요한가: ①~⑥ 은 DMG **안의 앱**만 평가한다. 그런데 사용자가 브라우저로 받은
      격리 DMG 를 여는 순간 Gatekeeper 가 보는 것은 DMG 자신의 서명·staple 이다 — 봉투가
      빠지거나 깨지면 앱이 온전해도 열리지 않는다. 그 계급을 이 축이 본다.
    ★여기서 못박는 것: (a) 소스 계약(라벨 문자열 + 호출 위치가 ① 부착 뒤·마운트 앞)
      (b) 음성 대조 — 미서명·미공증 합성 DMG 는 두 검사 모두 FAIL 이고 게이트가 비영 종료한다
      (c) `.app` 직접 지정 모드에서는 PASS 를 만들지 않고 "대상 아님" 으로만 남는다
      (d) release.yml 이 ⑦ 라인을 요약으로 승격한다.
    ★(b)(c) 는 macOS 도구(hdiutil·spctl·codesign)를 요구해 darwin 한정이고, (a)(d) 는
      소스 문자열 검사라 플랫폼 무관이다 — 그래서 클래스 단위 skip 을 걸지 않고 메서드별로 건다
      (플랫폼 무관 핀이 macOS 밖 레인에서 조용히 사라지지 않게).
    """

    # ⑦ 라벨 — 게이트 스크립트와 **글자 단위로** 같아야 한다(release.yml 승격 grep 도 이 형식을 본다).
    A_LABEL = "⑦-a stapler validate(DMG)"
    B_LABEL = "⑦-b spctl --assess --type open --context context:primary-signature(DMG)"
    APP_MODE_INFO = "⑦ DMG 축: .app 직접 지정 모드 — 대상 아님(DMG 없음)"

    @staticmethod
    def _gate_src():
        with open(_GATE_SH, encoding="utf-8") as fh:
            return fh.read()

    @staticmethod
    def _fake_app_tree(root):
        """실행 가능 바이너리만 가진 최소 .app — 서명·공증이 없다(음성 대조의 재료)."""
        macos = os.path.join(root, "Fake.app", "Contents", "MacOS")
        os.makedirs(macos)
        exe = os.path.join(macos, "fake")
        with open(exe, "w") as fh:
            fh.write("#!/bin/sh\nexit 0\n")
        os.chmod(exe, 0o755)
        return os.path.join(root, "Fake.app")

    @staticmethod
    def _mini_python_app(root):
        """SEAL-2(⑤)를 통과하는 합성 .app — DegradedClosureTests._mini_app 과 동형 픽스처."""
        pkg = os.path.join(root, "Fake.app", "Contents", "Resources", "runtime",
                           "python", "lib", "pkg")
        cache = os.path.join(pkg, "__pycache__")
        os.makedirs(cache)
        with open(os.path.join(pkg, "a.py"), "w") as fh:
            fh.write("x = 1\n")
        for opt in ("", ".opt-1", ".opt-2"):
            with open(os.path.join(cache, "a.cpython-312%s.pyc" % opt), "wb") as fh:
                fh.write(b"\x6f\x0d\x0d\x0a" + struct.pack("<I", 1) + b"\x00" * 8)
        return os.path.join(root, "Fake.app")

    def _run_gate(self, target):
        p = subprocess.run(["bash", _GATE_SH, target], capture_output=True, text=True)
        return p.returncode, p.stdout + p.stderr

    # ── (a) 소스 계약 — 플랫폼 무관 ────────────────────────────────────────
    def test_20_dmg_axis_source_pins(self):
        """라벨이 바뀌거나 호출이 마운트 뒤로 밀리면 이 핀이 빨개진다.

        위치가 계약인 이유: ⑦ 은 **격리 속성이 붙은 사본**을 평가해야 하고(부착 전이면 격리
        경로가 아니다), 마운트 뒤로 밀면 봉투가 깨진 DMG 가 attach 단계에서 먼저 죽어 어느
        검사도 그 사실을 이름으로 지목하지 못한다.
        """
        src = self._gate_src()
        for token in (self.A_LABEL, self.B_LABEL, self.APP_MODE_INFO,
                      'xcrun stapler validate "$DMG"',
                      "--context context:primary-signature"):
            self.assertIn(token, src, "⑦ 계약 문자열 부재: %r" % token)
        i_quarantine = src.index('ok "① quarantine 부착(DMG)"')
        i_axis = src.index('xcrun stapler validate "$DMG"')
        i_attach = src.index('hdiutil attach "$DMG"')
        self.assertLess(i_quarantine, i_axis, "⑦ 가 ① quarantine 부착보다 앞이다")
        self.assertLess(i_axis, i_attach, "⑦ 가 hdiutil attach 뒤로 밀렸다")
        # ⑦-b 는 ④ 와 같은 관례로 full 모드에서만 돈다(측정 불능을 통과로 세지 않는다).
        self.assertIn('if [ "$MODE" = "full" ]', src)
        # ★기본(발행) 모드의 degraded 는 F2 폐쇄(exit 2)가 ⑦ 보다 앞이라 ⑦ 이 실행되지 않는다.
        #   그 순서가 뒤집히면 fail-closed 이전에 ⑦ 가 도는 동작 회귀다 — 위 quarantine·attach
        #   순서 핀과 같은 계급이라 여기서 잡는다.
        #   (주석 문구 자체를 매칭하던 단언은 2026-09-04 오너 지시 §4 '텍스트 매칭 게이트 신설
        #    금지'에 따라 제거했다 — 게이트는 시스템의 실제 동작을 재는 것만 둔다.)
        i_f2_close = src.index("✗ degraded(spctl assessments disabled)")
        self.assertLess(i_f2_close, i_axis, "F2 degraded 폐쇄가 ⑦ 뒤로 밀렸다")

    # ── (b) 음성 대조 — darwin 한정 ───────────────────────────────────────
    @unittest.skipUnless(sys.platform == "darwin",
                         "합성 DMG 생성·평가는 macOS 도구(hdiutil·spctl)를 요구한다")
    def test_21_unsigned_dmg_fails_dmg_axis(self):
        """미서명·미공증 DMG 가 ⑦ 에서 FAIL 하고 게이트가 비영 종료한다.

        이 음성 대조가 없으면 ⑦ 은 '항상 초록인 검사'일 수 있다(vacuous pass).
        종료 코드는 1(FAIL) 또는 2(판정 불가)를 모두 허용한다 — 합성 DMG 에는 동봉 python
        런타임이 없어 ⑤ SEAL-2 가 대상 0으로 폐쇄(2)되는 경로가 정상이기 때문이다.
        어느 쪽이든 **0 이 아니어야** 한다(업로드 금지).
        """
        with tempfile.TemporaryDirectory() as td:
            src_dir = os.path.join(td, "src")
            os.makedirs(src_dir)
            self._fake_app_tree(src_dir)
            dmg = os.path.join(td, "fake-unsigned.dmg")
            mk = subprocess.run(["hdiutil", "create", "-volname", "FakeNeg",
                                 "-srcfolder", src_dir, "-ov", "-format", "UDZO", dmg],
                                capture_output=True, text=True)
            if mk.returncode != 0 or not os.path.exists(dmg):
                # 측정 불능은 통과가 아니다 — 그러나 밀폐 테스트가 러너 환경 문제로 CI 를
                # 세우는 것도 옳지 않으므로 사유를 남기고 skip 한다(판정은 실물 게이트 실행이 진다).
                self.skipTest("hdiutil create 실패 — 합성 DMG 없음: %s"
                              % (mk.stderr or mk.stdout).strip()[:200])
            rc, out = self._run_gate(dmg)
            self.assertIn("FAIL " + self.A_LABEL, out, out[-2000:])
            self.assertIn("FAIL " + self.B_LABEL, out, out[-2000:])
            self.assertNotEqual(rc, 0, "미서명 DMG 가 통과했다(rc=0)\n%s" % out[-2000:])
            self.assertIn(rc, (1, 2), "예상 밖 종료 코드 rc=%d\n%s" % (rc, out[-2000:]))

    # ── (c) .app 모드 비적용 — darwin 한정 ────────────────────────────────
    @unittest.skipUnless(sys.platform == "darwin",
                         "게이트 전체 실행은 macOS 도구(codesign·spctl 등)를 요구한다")
    def test_22_app_mode_marks_dmg_axis_not_applicable(self):
        """`.app` 직접 지정 모드에서 ⑦ 은 '대상 아님' info 로만 남고 PASS 를 만들지 않는다.

        PASS 를 만들면 DMG 봉투를 **평가하지 않은 실행**이 봉투 통과로 집계돼, 로컬 스모크가
        발행 승인 신호를 위조하게 된다(측정 불능 ≠ 통과).
        """
        with tempfile.TemporaryDirectory() as td:
            app = self._mini_python_app(td)
            rc, out = self._run_gate(app)
            self.assertIn(self.APP_MODE_INFO, out, out[-2000:])
            axis_pass = [ln for ln in out.splitlines() if ln.startswith("PASS ⑦")]
            self.assertEqual(axis_pass, [], "app 모드에서 ⑦ PASS 가 났다: %r" % axis_pass)
            # 합성 앱은 서명·공증이 없어 ②③(④)이 FAIL 이다 — 판정에 도달했음을 함께 확인한다
            # (게이트가 ⑦ info 만 찍고 조용히 성공하는 경로가 없어야 한다).
            self.assertNotEqual(rc, 0, out[-2000:])

    # ── (d) CI 승격 배선 — 플랫폼 무관 ────────────────────────────────────
    def test_23_release_yml_promotes_dmg_axis_lines(self):
        """release.yml 이 ⑦ 라인을 GITHUB_STEP_SUMMARY 로 승격한다(+ 진단 플래그 부재 유지).

        승격이 없으면 ⑦ 의 FAIL·미출력이 20분짜리 로그 안에만 남아 라운드 감사에서 묻힌다
        (GATE_MODE 승격을 넣은 F1 검증 공백 수리와 같은 근거).
        """
        with open(_RELEASE_YML, encoding="utf-8") as fh:
            yml = fh.read()
        # 핀의 전제: 게이트 스텝 실재(스텝이 사라지면 승격 단언은 공허하다 — test_14 관례).
        self.assertIn("release-gate-gatekeeper.sh", yml,
                      "게이트 스텝이 release.yml 에서 사라졌다 — 무검증 발행 경로")
        # 승격 grep 은 게이트 스크립트가 내는 라벨 형식(^PASS/FAIL + ⑦)과 결박된다.
        needle = 'grep -E \'^(PASS|FAIL) ⑦\' "$GLOG"'
        self.assertIn(needle, yml, '⑦ 라인 요약 승격 배선이 없다')
        for flag in DiagnoseFlagAbsencePins.DIAG_FLAGS:
            self.assertNotIn(flag, yml,
                             "release.yml 이 진단 전용 플래그를 실었다: %s" % flag)


class GktoolAxisTests(unittest.TestCase):
    """⑨ gktool 실평가 축(오너 참고2 · CONTRACTS §B-12 · 신설 2026-09-08)의 계약을 박제한다.

    이 축이 없던 동안 게이트의 Gatekeeper 판정은 전부 `spctl` 한 도구에 걸려 있었다
    (release-pipeline-map §7 "gktool 은 어디에도 배선되지 않았다"). `gktool scan` 은 사용자가
    앱을 **처음 열 때** 도는 스캔 경로를 부르므로 spctl 과 다른 축이다.

    여기서 못박는 것 넷:
      ① 발행 경로가 fail-hard 다 — 게이트 rc 를 삼키는 배선(continue-on-error·rc 무시)이 없다.
      ② 도구 부재는 **SKIP 이되 무음이 아니다**(사유 1줄) · 그 외 비영 rc 는 FAIL 이다.
      ③ 격리 없는 대상의 allowed 는 공허다 — 발행 모드에서 통과로 세지 않는다.
      ④ CI 가 ⑨ 라인을 요약으로 승격한다(gktool 없는 초록과 있는 초록의 구분).
    """

    def _src(self):
        with open(_GATE_SH, encoding="utf-8") as fh:
            return fh.read()

    # ── (a) 소스 계약 — 플랫폼 무관 ──────────────────────────────────────
    def test_26_axis_runs_after_spctl_on_quarantined_copy(self):
        """⑨ 는 ④ 뒤, **설치 모사 사본($APP)** 을 대상으로 돈다.

        원본(APP_SRC)을 대상으로 하면 격리가 없어 평가가 공허해지고(아래 test_28 의 근거),
        ④ 앞으로 올라가면 spctl 판정 없이 gktool 만 본 실행이 생긴다."""
        src = self._src()
        call = 'gktool_check "$APP" "$APP_NAME" "$QAPP"'
        # 먼저 호출 실재를 단언한다 — index() 로 바로 가면 호출이 바뀌었을 때 ValueError 로
        # 죽어 "무엇이 왜 틀렸는가"가 로그에서 사라진다(적색이긴 하나 진단이 아니다).
        # assertIn 이 아니라 assertTrue 인 이유: 실패 시 컨테이너(40KB 셸 스크립트) 전문이
        # 로그에 덤프돼 진단이 묻힌다. 여기서 필요한 것은 사실 한 줄이다.
        self.assertTrue(call in src,
                        "⑨ 호출(%s)이 사라졌거나 대상이 격리 사본($APP)이 아니다 — "
                        "원본($APP_SRC)을 재면 격리가 없어 평가가 공허하다" % call)
        i_spctl = src.index('SPCTL_OUT="$(spctl --assess --type execute')
        i_gk = src.index(call)
        self.assertLess(i_spctl, i_gk, "⑨ 가 ④ 앞으로 올라갔다")
        # 루프 대상은 사본($APP)이지 원본($APP_SRC)이 아니다 — 문자열이 아니라 인자 자체가 계약.
        self.assertNotIn('gktool_check "$APP_SRC"', src,
                         "⑨ 가 격리 없는 원본을 평가한다 — 첫-실행 경로를 재지 않는다")

    def test_27_absent_tool_skips_loudly_and_other_axes_stay_closed(self):
        """도구 부재 = SKIP(사유 1줄) · 그 외 비영 rc = FAIL(bad → FAIL_N → exit 1)."""
        src = self._src()
        self.assertIn('SKIP ⑨ gktool 실평가($name) — gktool 부재', src,
                      "도구 부재를 무음으로 넘긴다 — 측정 0회가 로그에서 사라진다")
        self.assertIn('bad "⑨ gktool scan($name)" "rc=$rc', src,
                      "비영 rc 를 bad 로 세지 않으면 이 축은 fail-hard 가 아니다")
        # 부재 판정의 유일한 근거는 해소 실패다 — env 로 부재를 강제하는 주입점이 있으면
        # 그것이 곧 우회 벡터다(CYS_GATE_FORCE_DEGRADED 가 degraded '방향으로만' 열린 것과 같은 규율).
        self.assertNotIn("CYS_GATE_FORCE_NO_GKTOOL", src,
                         "도구 부재를 env 로 강제하는 주입점 = ⑨ 우회 벡터")

    def test_28_missing_quarantine_is_vacuous_not_pass(self):
        """격리 없는 대상의 rc=0 은 공허다 — 발행 모드에서 PASS 로 세지 않는다.

        실측 근거(2026-09-08): 같은 미서명 합성 앱이 격리 부착 **전** rc=0(allowed by system
        policy), **후** rc=70. 격리가 빠지면 gktool 은 첫-실행 재검증 경로를 아예 돌지 않는다."""
        src = self._src()
        i_guard = src.index('quarantine 부재로 평가가 공허하다')
        i_ok = src.index('ok "⑨ gktool scan($name)"')
        self.assertLess(i_guard, i_ok, "격리 부재 폐쇄가 PASS 분기 뒤로 밀렸다")

    # ── (b) CI 배선 — 플랫폼 무관 ────────────────────────────────────────
    def test_29_release_yml_gate_step_is_fail_hard_and_promotes_axis(self):
        """release.yml 게이트 스텝: rc 전파(fail-hard) + ⑨ 라인 요약 승격."""
        with open(_RELEASE_YML, encoding="utf-8") as fh:
            yml = fh.read()
        self.assertIn("release-gate-gatekeeper.sh", yml,
                      "게이트 스텝이 사라졌다 — 무검증 발행 경로")
        # 스텝 블록만 잘라 본다(파일 전역 금지어로 만들면 무관한 스텝의 정당한 사용까지 막는다).
        i = yml.index("bash scripts/release-gate-gatekeeper.sh")
        head = yml.rindex("      - name:", 0, i)
        nxt = yml.find("\n      - name:", i)
        block = yml[head:nxt if nxt != -1 else len(yml)]
        # 블록 절단이 성립했는지 먼저 본다 — 경계를 못 찾아 파일 끝까지 삼켰다면 아래 단언은
        # 이 스텝이 아니라 남은 워크플로 전체를 재는 것이라 의미가 다르다(측정 대상 확인).
        self.assertIn("release-gate-gatekeeper.sh", block, "스텝 블록 절단 실패")
        # 키는 **스텝 들여쓰기(8칸) 라인**으로만 판정한다 — 주석·run 스칼라 본문 속 같은 낱말을
        # 잡으면 거짓 적색이 되고, 반대로 전역 검색은 무관한 스텝의 정당한 사용까지 막는다.
        self.assertIsNone(re.search(r"(?m)^ {8}continue-on-error:", block),
                          "게이트 스텝이 continue-on-error 로 rc 를 삼킨다 — 발행 차단이 무력화된다")
        self.assertIn('[ "$rc" -eq 0 ] || exit "$rc"', block,
                      "게이트 rc 를 스텝 밖으로 전파하지 않는다 — 실패해도 잡이 계속 간다")
        self.assertIn("grep -E '^(PASS|FAIL|SKIP) ⑨' \"$GLOG\"", yml,
                      "⑨ 라인 요약 승격 배선이 없다")
        self.assertIn("grep -E '^GKTOOL_AXIS=' \"$GLOG\"", yml,
                      "GKTOOL_AXIS 요약 승격 배선이 없다 — gktool 없는 초록이 증적에서 안 보인다")

    # ── (c) 음성 대조 — darwin + gktool 실재 한정 ─────────────────────────
    @unittest.skipUnless(sys.platform == "darwin", "gktool 은 macOS 도구다")
    def test_30_unsigned_quarantined_app_fails_gktool_axis(self):
        """격리 부착 미서명 앱이 ⑨ 에서 FAIL 하고 비영 종료한다(vacuous pass 차단).

        이 대조가 없으면 ⑨ 는 '항상 초록인 검사'일 수 있다 — DmgAxisTests 의 ⑦ 음성 대조와
        같은 근거다. 호출은 --gktool-only(진단 · macOS 마운트 도구 불요)."""
        import shutil as _sh
        gk = _sh.which("gktool") or ("/usr/bin/gktool" if os.path.exists("/usr/bin/gktool") else "")
        if not gk:
            self.skipTest("gktool 부재 — 이 기계에서는 ⑨ 자체가 SKIP 계약이다")
        with tempfile.TemporaryDirectory() as td:
            app = os.path.join(td, "FakeNeg.app")
            os.makedirs(os.path.join(app, "Contents", "MacOS"))
            exe = os.path.join(app, "Contents", "MacOS", "FakeNeg")
            with open(exe, "w", encoding="utf-8") as fh:
                fh.write("#!/bin/sh\nexit 0\n")
            os.chmod(exe, 0o755)
            with open(os.path.join(app, "Contents", "Info.plist"), "w", encoding="utf-8") as fh:
                fh.write('<?xml version="1.0" encoding="UTF-8"?>\n'
                         '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
                         '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
                         '<plist version="1.0"><dict>'
                         '<key>CFBundleExecutable</key><string>FakeNeg</string>'
                         '<key>CFBundleIdentifier</key><string>com.example.fakeneg</string>'
                         '<key>CFBundleName</key><string>FakeNeg</string>'
                         '<key>CFBundlePackageType</key><string>APPL</string>'
                         '</dict></plist>\n')
            q = subprocess.run(["xattr", "-w", "com.apple.quarantine",
                                "0083;6a000000;CI;00000000-0000-0000-0000-000000000000", app],
                               capture_output=True, text=True)
            if q.returncode != 0:
                self.skipTest("xattr -w 실패 — 격리 부착 불가: %s" % (q.stderr or "")[:200])
            p = subprocess.run(["bash", _GATE_SH, "--gktool-only", app],
                               capture_output=True, text=True)
            out = p.stdout + p.stderr
            self.assertIn("FAIL ⑨", out, out[-2000:])
            self.assertNotEqual(p.returncode, 0,
                                "격리 부착 미서명 앱이 ⑨ 를 통과했다(rc=0)\n%s" % out[-2000:])


class RuntimeManifestAxisTests(unittest.TestCase):
    """⑧ runtime-manifest 축 — 합성 .app 으로 양·음성을 전부 잰다(부트 v2 §2-10 G5 · W-C C1).

    이 축이 존재하는 이유: ②(codesign)는 **이 산출물이 mac 에서 봉인돼 있는가**를 보고,
    ⑧ 은 **배송될 매니페스트가 실제 트리와 맞는가**를 본다. 그 매니페스트는 Windows 설치본에서
    코드서명이 없는 자리를 대신할 유일한 변조 탐지 수단이라, 틀린 채로 나가면 그 레인의 봉인이
    통째로 거짓이 된다. 등급은 FAIL 이다(발행 차단 — master 판정 2026-09-04 D1 레인 분리).

    호출은 --runtime-manifest-only(⑧ 단독 · hdiutil/spctl/codesign 불요)라 macOS 도구 없이 돈다.
    """

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.app = os.path.join(self._tmp.name, "Fake.app")
        self.res = os.path.join(self.app, "Contents", "Resources")
        self.rt = os.path.join(self.res, "runtime")
        os.makedirs(os.path.join(self.rt, "python", "bin"))
        with open(os.path.join(self.rt, "python", "bin", "python3"), "w") as fh:
            fh.write("ELF-ish\n")
        os.makedirs(os.path.join(self.rt, "node", "bin"))
        os.makedirs(os.path.join(self.rt, "node", "lib", "node_modules", "npm", "bin"))
        with open(os.path.join(self.rt, "node", "lib", "node_modules", "npm", "bin",
                               "npm-cli.js"), "w") as fh:
            fh.write("#!/usr/bin/env node\n")
        os.symlink("../lib/node_modules/npm/bin/npm-cli.js",
                   os.path.join(self.rt, "node", "bin", "npm"))
        self.man = os.path.join(self.res, "runtime-manifest.json")
        self._emit()

    def tearDown(self):
        self._tmp.cleanup()

    def _emit(self):
        seal = os.path.join(_HERE, "..", "..", "cysjavis-pack", "bin", "javis_runtime_seal.py")
        p = subprocess.run([sys.executable, seal, "emit", "--root", self.rt,
                            "--out", self.man, "--app-version", V, "--source", "test"],
                           capture_output=True, text=True)
        self.assertEqual(0, p.returncode, "픽스처 매니페스트 산출 실패: %s" % (p.stdout + p.stderr))

    def _run(self):
        p = subprocess.run(["bash", _GATE_SH, "--runtime-manifest-only", self.app],
                           capture_output=True, text=True)
        return p.returncode, p.stdout + p.stderr

    def test_20_baseline_matching_manifest_passes(self):
        """기준선 rc=0 — 이게 깨지면 아래 FAIL 단언들은 '무조건 빨간 검사'를 오독한 것이다."""
        rc, out = self._run()
        self.assertEqual(0, rc, out)
        self.assertIn("PASS ⑧", out)

    def test_21_added_file_blocks_release(self):
        """설치 후 오염 계급(npm i -g 가 번들 안으로) — 2026-09-04 오너 머신 실사고와 같은 형상."""
        d = os.path.join(self.rt, "node", "lib", "node_modules", "@openai", "codex")
        os.makedirs(d)
        with open(os.path.join(d, "package.json"), "w") as fh:
            fh.write("{}\n")
        rc, out = self._run()
        self.assertEqual(1, rc, out)
        self.assertIn("FAIL ⑧", out)
        self.assertIn("@openai", out, "원인 파일을 지목해야 안내다")

    def test_22_symlink_replaced_by_copy_blocks_release(self):
        """★`find -type f` 기반 매니페스트가 구조적으로 눈머는 자리 — 링크가 실복사본이 되면
        번들 npm 호출 전체가 MODULE_NOT_FOUND 로 깨진다(restore-runtime-symlinks.sh:11-13)."""
        link = os.path.join(self.rt, "node", "bin", "npm")
        target = os.path.join(self.rt, "node", "lib", "node_modules", "npm", "bin", "npm-cli.js")
        os.remove(link)
        with open(target) as src, open(link, "w") as dst:
            dst.write(src.read())
        rc, out = self._run()
        self.assertEqual(1, rc, out)
        self.assertIn("node/bin/npm", out)

    def test_23_missing_manifest_blocks_release(self):
        """산출물이 runtime/ 을 실으면서 매니페스트를 빠뜨리면 발행 금지 — Windows 레인의
        변조 탐지가 통째로 사라지기 때문이다(그 레인엔 코드서명 대체물이 없다)."""
        os.remove(self.man)
        rc, out = self._run()
        self.assertEqual(1, rc, out)
        self.assertIn("매니페스트 부재", out)

    def test_24_no_runtime_tree_is_undecidable_not_pass(self):
        """런타임 미동봉 앱은 '통과'가 아니라 '대상 아님/판정 불가'(exit 2)다 — 측정 불능을
        초록으로 접지 않는다(이 게이트 전체의 규율)."""
        import shutil as _sh
        _sh.rmtree(self.rt)
        rc, out = self._run()
        self.assertEqual(2, rc, out)
        self.assertNotIn("PASS ⑧", out)

    def test_25_release_paths_carry_no_diagnostic_flag(self):
        """--runtime-manifest-only 는 진단 전용이다. 발행 경로가 이걸 실으면 ⑧ 만 돌고
        ①~⑦ 이 통째로 건너뛰어진다 — --seal2-only 와 같은 계급의 핀."""
        for path in (_RP_PATH, _RELEASE_YML):
            with open(path, encoding="utf-8") as fh:
                self.assertNotIn("--runtime-manifest-only", fh.read(),
                                 "발행 경로가 진단 전용 플래그를 실었다: %s" % path)


_USER_PATH_SH = os.path.join(_HERE, "..", "verify-gatekeeper-user-path.sh")


class UserPathProbeExecBoundTests(unittest.TestCase):
    """B-437 (WP3-GKPROMPT-0.14.53) — verify-gatekeeper-user-path.sh 의 ⑥-A·⑥-B probe python
    스폰 대기 상한(CYS_GATE_PROBE_EXEC_TIMEOUT_SECS · 기본 60초)을 밀폐 픽스처로 박제한다.

    실제 DMG · 실제 hdiutil/spctl/codesign 을 전혀 부르지 않는다(데스크톱 Gatekeeper GUI 프롬프트
    유발 금지). PATH 선두에 가짜 hdiutil·spctl·codesign·xattr·ditto·uuidgen·xcrun 스텁을 두고,
    마운트 지점 안의 cys.app/Contents/Resources/runtime/python/bin/python3 에 가짜 인터프리터를
    심어 `verify-gatekeeper-user-path.sh` 본체를 그대로 실행한다."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name
        self.bin_dir = os.path.join(self.root, "fake-bin")
        os.makedirs(self.bin_dir)
        self.dmg = os.path.join(self.root, "fake.dmg")
        with open(self.dmg, "wb") as fh:
            fh.write(b"fake-dmg-bytes")
        self._install_fake_macos_tools()

    def tearDown(self):
        import signal
        for name in (
            "child-a.pid", "child-b.pid",
            "parent.pid", "child.pid", "grandchild.pid", "reparented.pid",
            "trap-parent.pid", "trap-child.pid", "trap-grandchild.pid",
            "caller-sentinel.pid",
        ):
            p = os.path.join(self.root, name)
            if os.path.exists(p):
                try:
                    with open(p, encoding="utf-8") as fh:
                        os.kill(int(fh.read().strip()), signal.SIGKILL)
                except Exception:
                    pass
        self._tmp.cleanup()

    def _write_exec(self, path, body):
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(body)
        os.chmod(path, 0o755)

    def _install_fake_macos_tools(self):
        # fake hdiutil: attach 시 mountpoint 에 합성 cys.app 생성 + FAKE_MNT_PATH 기록
        self._write_exec(os.path.join(self.bin_dir, "hdiutil"), """#!/usr/bin/env bash
if [ "${1:-}" = "attach" ]; then
  mp=""
  while [ $# -gt 0 ]; do
    if [ "$1" = "-mountpoint" ]; then mp="$2"; shift 2; else shift; fi
  done
  mkdir -p "$mp/cys.app/Contents/Resources/runtime/python/bin"
  cp "$FAKE_PY_TEMPLATE" "$mp/cys.app/Contents/Resources/runtime/python/bin/python3"
  chmod 755 "$mp/cys.app/Contents/Resources/runtime/python/bin/python3"
  printf '%s' "$mp" > "$FAKE_MNT_RECORD"
  exit 0
fi
exit 0
""")
        self._write_exec(os.path.join(self.bin_dir, "mount"), """#!/usr/bin/env bash
if [ -f "${FAKE_MNT_RECORD:-}" ]; then
  printf '/dev/disk99s1 on %s (hfs, local, read-only, quarantine)\\n' "$(cat "$FAKE_MNT_RECORD")"
fi
""")
        self._write_exec(os.path.join(self.bin_dir, "xattr"), """#!/usr/bin/env bash
if [ "${1:-}" = "-w" ]; then
  printf '%s' "$3" > "$FAKE_XATTR_FILE"
  exit 0
elif [ "${1:-}" = "-p" ]; then
  [ -f "$FAKE_XATTR_FILE" ] && cat "$FAKE_XATTR_FILE" && exit 0
  exit 1
fi
exit 0
""")
        self._write_exec(os.path.join(self.bin_dir, "ditto"), """#!/usr/bin/env bash
cp -R "$1" "$2"
""")
        self._write_exec(os.path.join(self.bin_dir, "spctl"), """#!/usr/bin/env bash
echo "$*: accepted source=Notarized Developer ID"
exit 0
""")
        self._write_exec(os.path.join(self.bin_dir, "codesign"), """#!/usr/bin/env bash
exit "${FAKE_CODESIGN_RC:-0}"
""")
        self._write_exec(os.path.join(self.bin_dir, "xcrun"), """#!/usr/bin/env bash
echo "The validate action worked!"
exit 0
""")
        self._write_exec(os.path.join(self.bin_dir, "uuidgen"), """#!/usr/bin/env bash
echo "00000000-0000-0000-0000-000000000000"
""")

    def _run_user_path(self, py_body, timeout_secs="2", extra_env=None, proc_timeout=8):
        py_tmpl = os.path.join(self.root, "fake-python3.sh")
        self._write_exec(py_tmpl, py_body)
        env = dict(os.environ)
        env["PATH"] = self.bin_dir + ":" + env.get("PATH", "/usr/bin:/bin")
        env["FAKE_PY_TEMPLATE"] = py_tmpl
        env["FAKE_MNT_RECORD"] = os.path.join(self.root, "mnt.rec")
        env["FAKE_XATTR_FILE"] = os.path.join(self.root, "xattr.val")
        if timeout_secs is not None:
            env["CYS_GATE_PROBE_EXEC_TIMEOUT_SECS"] = str(timeout_secs)
        if extra_env:
            env.update(extra_env)
        p = subprocess.run(["bash", _USER_PATH_SH, "--quarantine-flags", "0081", self.dmg],
                           capture_output=True, text=True, env=env, timeout=proc_timeout)
        return p.returncode, p.stdout + p.stderr

    def test_31_6a_hang_is_bounded_exits2_unmeasured_and_kills_child(self):
        """G1/G4: ⑥-A probe python 이 상한(2초)보다 오래 멈추면 상한+여유 안에 종료되고,
        UNMEASURED 사유를 찍으며, exit 2(판정 불가)로 끝나고 자식 프로세스를 남기지 않는다."""
        import time as _time
        pid_file = os.path.join(self.root, "child-a.pid")
        py_body = (
            "#!/usr/bin/env bash\n"
            "echo $$ > \"%s\"\n"
            "exec sleep 30\n"
        ) % pid_file
        # The 2 s cap is counted in ticks (run_bounded_py: 10 x `sleep 0.2`), so on a loaded host the cap itself
        # stretches, and the rest of the script (stub spawns before 6-A) stretches more. The old bound timed the
        # whole script against 6.0 s and went red on loaded hosts (7.47 s at load ~27). The bound below times only
        # the hang - from the fake python's pid file (written as it starts) to the script's exit - against the
        # same 10 ticks measured on this host right before and after. Measured: real script 1.0-1.25 x ticks at
        # load ~20, cap doubled 2.0-2.3 x, cap removed = the proc_timeout guard. proc_timeout stays below the
        # fake child's sleep 30 so a script that waits for the child cannot finish inside the guard.
        def _ten_ticks():
            t = _time.monotonic()
            subprocess.run(["bash", "-c", "for i in 1 2 3 4 5 6 7 8 9 10; do sleep 0.2; done"], check=True)
            return _time.monotonic() - t
        cal0 = _ten_ticks()
        t0 = _time.monotonic()
        rc, out = self._run_user_path(py_body, timeout_secs="2", proc_timeout=25)
        t_end = _time.time()
        elapsed = _time.monotonic() - t0
        ticks = (cal0 + _ten_ticks()) / 2
        self.assertEqual(rc, 2, out)
        self.assertIn(
            "UNMEASURED ⑥-A ★봉인 자기파괴 재현 | Gatekeeper GUI prompt pending or exec held (no result within 2 s)",
            out, out)
        self.assertIn("═══ 7 PASS / 0 FAIL / 2 UNMEASURED ═══", out, out)
        self.assertNotIn("판정: PASS", out, out)
        self.assertTrue(os.path.exists(pid_file), "가짜 python 이 스폰되지 않았다")
        span = t_end - os.stat(pid_file).st_mtime
        self.assertLess(span, 1.6 * ticks,
                        "대기 상한(2s = 10 ticks) 안에 끊기지 않았다: hang %.2fs, 10 ticks %.2fs, whole run %.2fs\n%s"
                        % (span, ticks, elapsed, out))
        with open(pid_file, encoding="utf-8") as fh:
            child_pid = int(fh.read().strip())
        with self.assertRaises(ProcessLookupError, msg="타임아웃 후 자식(pid=%d)이 살아 있다" % child_pid):
            os.kill(child_pid, 0)

    def test_32_6b_hang_is_bounded_exits2_unmeasured_and_kills_child(self):
        """G1: ⑥-A 는 즉시 통과하고 ⑥-B(PYTHONDONTWRITEBYTECODE=1) 에서만 멈출 때도
        동일하게 상한 안에 종료되고 UNMEASURED + exit 2 + 자식 정리까지 성립한다."""
        pid_file = os.path.join(self.root, "child-b.pid")
        py_body = (
            "#!/usr/bin/env bash\n"
            "if [ \"${PYTHONDONTWRITEBYTECODE:-}\" = \"1\" ]; then\n"
            "  echo $$ > \"%s\"\n"
            "  exec sleep 30\n"
            "fi\n"
            "exit 0\n"
        ) % pid_file
        rc, out = self._run_user_path(py_body, timeout_secs="2", proc_timeout=8)
        self.assertEqual(rc, 2, out)
        self.assertIn("PASS ⑥-A ★봉인 자기파괴 재현", out, out)
        self.assertIn(
            "UNMEASURED ⑥-B SEAL-1 완화(PYTHONDONTWRITEBYTECODE=1) | Gatekeeper GUI prompt pending or exec held (no result within 2 s)",
            out, out)
        self.assertIn("═══ 8 PASS / 0 FAIL / 1 UNMEASURED ═══", out, out)
        self.assertNotIn("판정: PASS", out, out)
        with open(pid_file, encoding="utf-8") as fh:
            child_pid = int(fh.read().strip())
        with self.assertRaises(ProcessLookupError, msg="⑥-B 타임아웃 후 자식(pid=%d)이 살아 있다" % child_pid):
            os.kill(child_pid, 0)

    def test_33_control_fast_return_preserves_pass_and_fail_verdicts(self):
        """G2 대조군: 상한 안에 반환되면 기존 PASS(exit 0) 및 FAIL(exit 1) 출력 줄·종료 코드가 그대로 유지된다."""
        rc_ok, out_ok = self._run_user_path("#!/usr/bin/env bash\nexit 0\n", timeout_secs="5")
        self.assertEqual(rc_ok, 0, out_ok)
        self.assertIn("PASS ⑥-A ★봉인 자기파괴 재현 | .pyc 0→0 · 실행 후에도 봉인 유지", out_ok)
        self.assertIn("PASS ⑥-B SEAL-1 완화(PYTHONDONTWRITEBYTECODE=1) | .pyc 0→0 · 봉인 유지", out_ok)
        self.assertIn("═══ 9 PASS / 0 FAIL ═══", out_ok)
        self.assertIn("판정: PASS — 브라우저 다운로드 → 드래그 설치 → 첫 실행 경로가 안전하다.", out_ok)

        rc_fail, out_fail = self._run_user_path("#!/usr/bin/env bash\necho boom >&2\nexit 7\n", timeout_secs="5")
        self.assertEqual(rc_fail, 1, out_fail)
        self.assertIn("FAIL ⑥-A ★봉인 자기파괴 재현 | 동봉 python 실행 실패(rc=7)", out_fail)
        self.assertIn("FAIL ⑥-B SEAL-1 완화(PYTHONDONTWRITEBYTECODE=1) | 동봉 python 실행 실패(rc=7)", out_fail)
        self.assertIn("═══ 7 PASS / 2 FAIL ═══", out_fail)
        self.assertIn("판정: FAIL — 이 빌드는 실사용자 경로에서 차단될 수 있다. 배포 금지.", out_fail)

        # 자식이 상한 안에 우연히 종료 코드 124 로 즉시 죽은 경우에도 UNMEASURED(exit 2)로 오인하지 않고 FAIL(exit 1) 유지
        rc_124, out_124 = self._run_user_path("#!/usr/bin/env bash\necho err124 >&2\nexit 124\n", timeout_secs="5")
        self.assertEqual(rc_124, 1, out_124)
        self.assertIn("FAIL ⑥-A ★봉인 자기파괴 재현 | 동봉 python 실행 실패(rc=124)", out_124)
        self.assertNotIn("UNMEASURED", out_124)

    def test_34_invalid_timeout_env_rejected_exit2(self):
        """음수·0·비정수 CYS_GATE_PROBE_EXEC_TIMEOUT_SECS 는 판정 불가(exit 2)로 즉시 거부된다."""
        for bad_val in ("0", "-5", "abc"):
            rc, out = self._run_user_path("#!/usr/bin/env bash\nexit 0\n", timeout_secs=bad_val)
            self.assertEqual(rc, 2, "bad_val=%r should exit 2: %s" % (bad_val, out))

    def test_35_g6_ambient_pythondontwritebytecode_scrubbed_on_6a_deliberate_verdict_change(self):
        """G6(BAR-R2-AMEND-1): 호출자 환경에 PYTHONDONTWRITEBYTECODE=1 이 상속돼 있어도
        ⑥-A 는 이를 제거(env -u PYTHONDONTWRITEBYTECODE)한 plain env 로 측정한다(의도된 판정 변경).
        PYTHONDONTWRITEBYTECODE=1 일 때만 0(성공)이고 아니면 7(실패)을 돌려주는 가짜 인터프리터를
        호출자 PYTHONDONTWRITEBYTECODE=1 아래에서 돌리면:
          · 신판: ⑥-A 는 FAIL(rc=7), ⑥-B 는 명시적 PYTHONDONTWRITEBYTECODE=1 로 PASS → 전체 rc=1(FAIL).
          · 구판(f0ac3b0c 상속 동작): 호출자의 PYTHONDONTWRITEBYTECODE=1 이 ⑥-A 에도 새어 들어가
            ⑥-A·⑥-B 모두 PASS → 전체 rc=0(거짓 PASS)."""
        py_body = (
            "#!/usr/bin/env bash\n"
            "if [ \"${PYTHONDONTWRITEBYTECODE:-}\" = \"1\" ]; then\n"
            "  exit 0\n"
            "fi\n"
            "echo 'plain-env unmitigated failure' >&2\n"
            "exit 7\n"
        )
        rc_new, out_new = self._run_user_path(
            py_body, timeout_secs="5", extra_env={"PYTHONDONTWRITEBYTECODE": "1"}
        )
        self.assertEqual(rc_new, 1, out_new)
        self.assertIn("FAIL ⑥-A ★봉인 자기파괴 재현 | 동봉 python 실행 실패(rc=7)", out_new)
        self.assertIn("PASS ⑥-B SEAL-1 완화(PYTHONDONTWRITEBYTECODE=1) | .pyc 0→0 · 봉인 유지", out_new)
        self.assertIn("═══ 8 PASS / 1 FAIL ═══", out_new)
        self.assertIn("판정: FAIL — 이 빌드는 실사용자 경로에서 차단될 수 있다. 배포 금지.", out_new)

        # 대조(구판 f0ac3b0c 의 상속 동작): ⑥-A 에서 env -u PYTHONDONTWRITEBYTECODE 를 빼면 같은 호출자 환경에서 거짓 PASS(rc=0)가 난다
        with open(_USER_PATH_SH, encoding="utf-8") as fh:
            cur_src = fh.read()
        self.assertIn('env -u PYTHONDONTWRITEBYTECODE "$PY"', cur_src)
        inherited_sh = os.path.join(self.root, "verify-inherited-env.sh")
        self._write_exec(
            inherited_sh,
            cur_src.replace('env -u PYTHONDONTWRITEBYTECODE "$PY"', '"$PY"', 1),
        )
        py_tmpl = os.path.join(self.root, "fake-python3.sh")
        self._write_exec(py_tmpl, py_body)
        env = dict(os.environ)
        env["PATH"] = self.bin_dir + ":" + env.get("PATH", "/usr/bin:/bin")
        env["FAKE_PY_TEMPLATE"] = py_tmpl
        env["FAKE_MNT_RECORD"] = os.path.join(self.root, "mnt.rec")
        env["FAKE_XATTR_FILE"] = os.path.join(self.root, "xattr.val")
        env["CYS_GATE_PROBE_EXEC_TIMEOUT_SECS"] = "5"
        env["PYTHONDONTWRITEBYTECODE"] = "1"
        p_old = subprocess.run(
            ["bash", inherited_sh, "--quarantine-flags", "0081", self.dmg],
            capture_output=True, text=True, env=env, timeout=8,
        )
        out_old = p_old.stdout + p_old.stderr
        self.assertEqual(p_old.returncode, 0, out_old)
        self.assertIn("PASS ⑥-A ★봉인 자기파괴 재현", out_old)
        self.assertIn("PASS ⑥-B SEAL-1 완화(PYTHONDONTWRITEBYTECODE=1)", out_old)
        self.assertIn("판정: PASS", out_old)

        # 리터럴 부모 커밋(f0ac3b0c) 스크립트가 git 객체에 존재하면 그 원문으로도 동일하게 PASS(rc=0) 대조
        git_show = subprocess.run(
            ["git", "-C", _HERE, "show", "f0ac3b0c:scripts/verify-gatekeeper-user-path.sh"],
            capture_output=True, text=True,
        )
        if git_show.returncode == 0 and git_show.stdout:
            parent_sh = os.path.join(self.root, "verify-parent-f0ac3b0c.sh")
            self._write_exec(parent_sh, git_show.stdout)
            p_parent = subprocess.run(
                ["bash", parent_sh, "--quarantine-flags", "0081", self.dmg],
                capture_output=True, text=True, env=env, timeout=8,
            )
            out_parent = p_parent.stdout + p_parent.stderr
            self.assertEqual(p_parent.returncode, 0, out_parent)
            self.assertIn("PASS ⑥-A ★봉인 자기파괴 재현", out_parent)
            self.assertIn("판정: PASS", out_parent)

    def test_36_term_ignoring_descendant_tree_killed_on_expiry_and_trap_without_signalling_caller_pgid(self):
        """G1/G4 tightened (BAR-R2-AMEND-1 · codex r1 major):
        가짜 인터프리터가 TERM 을 무시(trap '' TERM)하는 자식·손자 및 중간 부모 종료로 조기 재입양(PPID=1)된
        손자까지 스폰한 뒤 멈췄을 때:
          (a) 타임아웃(exit 2) 후 부모·자식·손자·조기 재입양 손자 PID 가 단 하나도 살아남지 않고,
              호출자 프로세스 그룹의 파수꾼(sentinel)은 시그널을 받지 않는다.
          (b) 게이트 실행 도중 외부 SIGTERM(trap cleanup)을 보냈을 때도 동일하게 자손 트리가 전부 소멸한다."""
        import time as _time
        parent_pid_f = os.path.join(self.root, "parent.pid")
        child_pid_f = os.path.join(self.root, "child.pid")
        grand_pid_f = os.path.join(self.root, "grandchild.pid")
        reparent_pid_f = os.path.join(self.root, "reparented.pid")

        # 호출자 프로세스 그룹에 속한 파수꾼(sentinel) 프로세스 — 호출자 PGID 에 시그널이 잘못 전파되면 죽는다
        sentinel = subprocess.Popen(["sleep", "30"])
        with open(os.path.join(self.root, "caller-sentinel.pid"), "w", encoding="utf-8") as fh:
            fh.write(str(sentinel.pid))
        try:
            py_body = (
                "#!/usr/bin/env bash\n"
                "echo $$ > \"%s\"\n"
                "# 1) 중간 셸이 즉시 죽어 타임아웃 전에 이미 PPID=1 로 재입양되는 TERM-무시 손자\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"'\n"
                "# 2) 부모 아래 살아있는 TERM-무시 자식 + 그 아래 TERM-무시 손자\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"; exec sleep 30' </dev/null >/dev/null 2>&1 &\n"
                "echo $! > \"%s\"\n"
                "exec sleep 30\n"
            ) % (parent_pid_f, reparent_pid_f, grand_pid_f, child_pid_f)

            rc, out = self._run_user_path(py_body, timeout_secs="1", proc_timeout=8)
            self.assertEqual(rc, 2, out)
            self.assertIn("UNMEASURED ⑥-A ★봉인 자기파괴 재현", out, out)
            for label, pf in (
                ("parent", parent_pid_f),
                ("TERM-ignoring child", child_pid_f),
                ("TERM-ignoring grandchild", grand_pid_f),
                ("early-reparented TERM-ignoring grandchild", reparent_pid_f),
            ):
                self.assertTrue(os.path.exists(pf), "%s pid 기록 누락" % label)
                with open(pf, encoding="utf-8") as fh:
                    pid = int(fh.read().strip())
                with self.assertRaises(ProcessLookupError, msg="타임아웃 후 %s(pid=%d)가 살아 있다" % (label, pid)):
                    os.kill(pid, 0)

            self.assertIsNone(sentinel.poll(), "호출자 프로세스 그룹의 파수꾼이 시그널로 죽었다(rc=%r)" % sentinel.returncode)

            # (b) 외부 SIGTERM(trap cleanup) 경로 검증
            t_parent_f = os.path.join(self.root, "trap-parent.pid")
            t_child_f = os.path.join(self.root, "trap-child.pid")
            t_grand_f = os.path.join(self.root, "trap-grandchild.pid")
            trap_py_body = (
                "#!/usr/bin/env bash\n"
                "echo $$ > \"%s\"\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"; exec sleep 30' </dev/null >/dev/null 2>&1 &\n"
                "echo $! > \"%s\"\n"
                "exec sleep 30\n"
            ) % (t_parent_f, t_grand_f, t_child_f)
            py_tmpl = os.path.join(self.root, "fake-python3-trap.sh")
            self._write_exec(py_tmpl, trap_py_body)
            env = dict(os.environ)
            env["PATH"] = self.bin_dir + ":" + env.get("PATH", "/usr/bin:/bin")
            env["FAKE_PY_TEMPLATE"] = py_tmpl
            env["FAKE_MNT_RECORD"] = os.path.join(self.root, "mnt-trap.rec")
            env["FAKE_XATTR_FILE"] = os.path.join(self.root, "xattr-trap.val")
            env["CYS_GATE_PROBE_EXEC_TIMEOUT_SECS"] = "30"
            gate_proc = subprocess.Popen(
                ["bash", _USER_PATH_SH, "--quarantine-flags", "0081", self.dmg],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env,
            )
            deadline = _time.monotonic() + 5.0
            while _time.monotonic() < deadline:
                if all(os.path.exists(f) and os.path.getsize(f) > 0 for f in (t_parent_f, t_child_f, t_grand_f)):
                    break
                _time.sleep(0.05)
            self.assertTrue(os.path.exists(t_grand_f), "trap 검체 손자 스폰 전 대기 시간 초과")
            gate_proc.terminate()
            gate_proc.communicate(timeout=6)
            for label, pf in (
                ("trap-parent", t_parent_f),
                ("trap TERM-ignoring child", t_child_f),
                ("trap TERM-ignoring grandchild", t_grand_f),
            ):
                with open(pf, encoding="utf-8") as fh:
                    pid = int(fh.read().strip())
                with self.assertRaises(ProcessLookupError, msg="외부 SIGTERM trap 후 %s(pid=%d)가 살아 있다" % (label, pid)):
                    os.kill(pid, 0)
            self.assertIsNone(sentinel.poll(), "외부 SIGTERM trap 후 호출자 PGID 파수꾼이 죽었다")
        finally:
            sentinel.kill()
            sentinel.wait()

    def test_37_term_during_cleanup_grace_retains_ownership_and_kills_whole_tree(self):
        """G1/G4 tightened (BAR-R3-AMEND-2 · codex r2 major):
        kill_owned_tree 의 TERM→KILL 유예 구간(sleep 0.2) 한가운데에서 게이트가 외부 SIGTERM/SIGINT(반복 포함)를
        받더라도 소유 상태(BOUNDED_PID · OWNED_PGID · OWNED_TREE)를 잃지 않고 정리 도중 조기 중단되지 않으며:
          (a) 타임아웃 정리 유예 구간(6번째 sleep 0.2) 도중 외부 SIGTERM(2회 연속) 주입 시 루트·자식·손자·재입양 손자
              PID 가 단 하나도 살아남지 않고 게이트는 fail-closed(rc≠0)로 종료하며 호출자 PGID 파수꾼은 무사하다.
          (b) 일반 실행 중 외부 SIGTERM 으로 진입한 EXIT cleanup 의 유예 구간(sleep 0.2) 도중 추가 SIGTERM+SIGINT 가
              주입되더라도 자손 트리가 전부 소멸하고 호출자 PGID 파수꾼은 무사하다."""
        import time as _time
        sleep_stub = os.path.join(self.bin_dir, "sleep")
        sleep_count_f = os.path.join(self.root, "sleep02.count")
        injected_a_f = os.path.join(self.root, "injected-a.rec")
        arm_b_f = os.path.join(self.root, "arm-b.flag")
        injected_b_f = os.path.join(self.root, "injected-b.rec")

        self._write_exec(
            sleep_stub,
            "#!/usr/bin/env bash\n"
            "if [ \"${1:-}\" = \"0.2\" ]; then\n"
            "  c=0\n"
            "  if [ -f \"${FAKE_SLEEP_COUNT_FILE:-}\" ]; then\n"
            "    c=$(cat \"$FAKE_SLEEP_COUNT_FILE\" 2>/dev/null || echo 0)\n"
            "  fi\n"
            "  c=$((c + 1))\n"
            "  if [ -n \"${FAKE_SLEEP_COUNT_FILE:-}\" ]; then\n"
            "    echo \"$c\" > \"$FAKE_SLEEP_COUNT_FILE\"\n"
            "  fi\n"
            "  if [ \"${FAKE_SLEEP_MODE:-}\" = \"expiry_grace\" ] && [ \"$c\" -eq 6 ]; then\n"
            "    echo \"$c\" > \"${FAKE_SLEEP_INJECTED_FILE:-/dev/null}\"\n"
            "    kill -TERM \"$PPID\" 2>/dev/null || true\n"
            "    kill -TERM \"$PPID\" 2>/dev/null || true\n"
            "  elif [ \"${FAKE_SLEEP_MODE:-}\" = \"trap_grace\" ] && [ -f \"${FAKE_SLEEP_ARM_FILE:-}\" ] && [ ! -f \"${FAKE_SLEEP_INJECTED_FILE:-}\" ]; then\n"
            "    echo \"$c\" > \"${FAKE_SLEEP_INJECTED_FILE:-/dev/null}\"\n"
            "    kill -TERM \"$PPID\" 2>/dev/null || true\n"
            "    kill -INT \"$PPID\" 2>/dev/null || true\n"
            "  fi\n"
            "fi\n"
            "exec /bin/sleep \"$@\"\n",
        )

        sentinel = subprocess.Popen(["/bin/sleep", "30"])
        try:
            # (a) 타임아웃 kill_owned_tree 유예 구간(6번째 sleep 0.2) 도중 반복 SIGTERM 주입
            a_root_f = os.path.join(self.root, "a-root.pid")
            a_child_f = os.path.join(self.root, "a-child.pid")
            a_grand_f = os.path.join(self.root, "a-grand.pid")
            a_early_f = os.path.join(self.root, "a-early-reparent.pid")
            a_term_reparent_f = os.path.join(self.root, "a-term-reparent.pid")

            a_py_body = (
                "#!/usr/bin/env bash\n"
                "trap \"\" TERM\n"
                "echo $$ > \"%s\"\n"
                "# 1) 타임아웃 전 이미 PPID=1 로 입양된 TERM-무시 손자\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec /bin/sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"'\n"
                "# 2) 첫 TERM 에 죽는 중간 부모 아래에서 유예 구간 도중 PPID=1 로 입양되는 TERM-무시 손자\n"
                "bash -c '(trap \"\" TERM; exec /bin/sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"; exec /bin/sleep 30' </dev/null >/dev/null 2>&1 &\n"
                "# 3) TERM-무시 자식 + 그 아래 TERM-무시 손자\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec /bin/sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"; exec /bin/sleep 30' </dev/null >/dev/null 2>&1 &\n"
                "echo $! > \"%s\"\n"
                "exec /bin/sleep 30\n"
            ) % (a_root_f, a_early_f, a_term_reparent_f, a_grand_f, a_child_f)

            py_tmpl_a = os.path.join(self.root, "fake-python3-r3a.sh")
            self._write_exec(py_tmpl_a, a_py_body)
            env_a = dict(os.environ)
            env_a["PATH"] = self.bin_dir + ":" + env_a.get("PATH", "/usr/bin:/bin")
            env_a["FAKE_PY_TEMPLATE"] = py_tmpl_a
            env_a["FAKE_MNT_RECORD"] = os.path.join(self.root, "mnt-r3a.rec")
            env_a["FAKE_XATTR_FILE"] = os.path.join(self.root, "xattr-r3a.val")
            env_a["CYS_GATE_PROBE_EXEC_TIMEOUT_SECS"] = "1"
            env_a["FAKE_SLEEP_COUNT_FILE"] = sleep_count_f
            env_a["FAKE_SLEEP_MODE"] = "expiry_grace"
            env_a["FAKE_SLEEP_INJECTED_FILE"] = injected_a_f

            p_a = subprocess.run(
                ["bash", _USER_PATH_SH, "--quarantine-flags", "0081", self.dmg],
                capture_output=True, text=True, env=env_a, timeout=10,
            )
            out_a = p_a.stdout + p_a.stderr
            self.assertTrue(os.path.exists(injected_a_f), "유예 구간(6번째 sleep 0.2) SIGTERM 주입이 실행되지 않았다: %s" % out_a)
            self.assertNotEqual(p_a.returncode, 0, "유예 구간 SIGTERM 주입 후 게이트가 0 으로 종료했다: %s" % out_a)
            self.assertIn(p_a.returncode, (2, 143), "예상 밖 종료 코드(rc=%d): %s" % (p_a.returncode, out_a))
            for label, pf in (
                ("a-root", a_root_f),
                ("a-child", a_child_f),
                ("a-grandchild", a_grand_f),
                ("a-early-reparented", a_early_f),
                ("a-term-reparented", a_term_reparent_f),
            ):
                self.assertTrue(os.path.exists(pf), "%s pid 기록 누락" % label)
                with open(pf, encoding="utf-8") as fh:
                    pid = int(fh.read().strip())
                with self.assertRaises(
                    ProcessLookupError,
                    msg="타임아웃 유예 구간 SIGTERM 주입 후 %s(pid=%d)가 살아남았다" % (label, pid),
                ):
                    os.kill(pid, 0)
            self.assertIsNone(sentinel.poll(), "타임아웃 유예 구간 SIGTERM 후 호출자 PGID 파수꾼이 죽었다")

            # (b) 일반 실행 중 외부 SIGTERM -> EXIT cleanup 의 kill_owned_tree 유예 구간 도중 추가 SIGTERM+SIGINT 주입
            b_root_f = os.path.join(self.root, "b-root.pid")
            b_child_f = os.path.join(self.root, "b-child.pid")
            b_grand_f = os.path.join(self.root, "b-grand.pid")
            b_py_body = (
                "#!/usr/bin/env bash\n"
                "trap \"\" TERM\n"
                "echo $$ > \"%s\"\n"
                "bash -c 'trap \"\" TERM; (trap \"\" TERM; exec /bin/sleep 30) </dev/null >/dev/null 2>&1 & echo $! > \"%s\"; exec /bin/sleep 30' </dev/null >/dev/null 2>&1 &\n"
                "echo $! > \"%s\"\n"
                "exec /bin/sleep 30\n"
            ) % (b_root_f, b_grand_f, b_child_f)
            py_tmpl_b = os.path.join(self.root, "fake-python3-r3b.sh")
            self._write_exec(py_tmpl_b, b_py_body)
            env_b = dict(os.environ)
            env_b["PATH"] = self.bin_dir + ":" + env_b.get("PATH", "/usr/bin:/bin")
            env_b["FAKE_PY_TEMPLATE"] = py_tmpl_b
            env_b["FAKE_MNT_RECORD"] = os.path.join(self.root, "mnt-r3b.rec")
            env_b["FAKE_XATTR_FILE"] = os.path.join(self.root, "xattr-r3b.val")
            env_b["CYS_GATE_PROBE_EXEC_TIMEOUT_SECS"] = "30"
            env_b["FAKE_SLEEP_COUNT_FILE"] = os.path.join(self.root, "sleep02-b.count")
            env_b["FAKE_SLEEP_MODE"] = "trap_grace"
            env_b["FAKE_SLEEP_ARM_FILE"] = arm_b_f
            env_b["FAKE_SLEEP_INJECTED_FILE"] = injected_b_f

            gate_b = subprocess.Popen(
                ["bash", _USER_PATH_SH, "--quarantine-flags", "0081", self.dmg],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env_b,
            )
            deadline = _time.monotonic() + 5.0
            while _time.monotonic() < deadline:
                if all(os.path.exists(f) and os.path.getsize(f) > 0 for f in (b_root_f, b_child_f, b_grand_f)):
                    break
                _time.sleep(0.05)
            self.assertTrue(os.path.exists(b_grand_f), "b-grandchild 스폰 대기 초과")
            with open(arm_b_f, "w", encoding="utf-8") as fh:
                fh.write("armed\n")
            gate_b.terminate()
            out_b_stdout, out_b_stderr = gate_b.communicate(timeout=8)
            out_b = (out_b_stdout or "") + (out_b_stderr or "")
            self.assertTrue(os.path.exists(injected_b_f), "EXIT cleanup 유예 구간 중 추가 SIGTERM+SIGINT 주입이 실행되지 않았다: %s" % out_b)
            self.assertNotEqual(gate_b.returncode, 0, "EXIT cleanup 중 추가 시그널 후 0 으로 종료했다: %s" % out_b)
            for label, pf in (
                ("b-root", b_root_f),
                ("b-child", b_child_f),
                ("b-grandchild", b_grand_f),
            ):
                with open(pf, encoding="utf-8") as fh:
                    pid = int(fh.read().strip())
                with self.assertRaises(
                    ProcessLookupError,
                    msg="EXIT cleanup 유예 구간 중 추가 시그널 후 %s(pid=%d)가 살아남았다" % (label, pid),
                ):
                    os.kill(pid, 0)
            self.assertIsNone(sentinel.poll(), "EXIT cleanup 유예 구간 시그널 후 호출자 PGID 파수꾼이 죽었다")
        finally:
            if os.path.exists(sleep_stub):
                os.remove(sleep_stub)
            for pf_name in (
                "a-root.pid", "a-child.pid", "a-grand.pid", "a-early-reparent.pid", "a-term-reparent.pid",
                "b-root.pid", "b-child.pid", "b-grand.pid",
            ):
                pf = os.path.join(self.root, pf_name)
                if os.path.exists(pf):
                    try:
                        with open(pf, encoding="utf-8") as fh:
                            os.kill(int(fh.read().strip()), 9)
                    except Exception:
                        pass
            sentinel.kill()
            sentinel.wait()


class PublishedSumsPreservationH05Tests(unittest.TestCase):
    """H-05 (0.14.56): P9-DESIGN-R2 §5 D1-a/b/c and D2, plus the P9-DESIGN-R3 §6-2 coverage list.

    Hermetic: a fake GitHub (release GET, asset download, DELETE, upload POST) and the real make-win-zip.py.
    The Gatekeeper gate is replaced, because its own contract is pinned by the classes above; the hook on the
    fake gate is the one point between self-verification and upload where a test can change a candidate."""

    VER = "9.9.1"

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="rp-h05-")
        self.tag = "v" + self.VER
        self.outdir = os.path.join(self.root, self.tag + "-assets")
        self.blobs, self.assets, self.calls = {}, [], []
        self.gate_hook = None
        self.delete_hook = None

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def add(self, name, data, digest="auto"):
        url = "https://example.invalid/a/" + name
        self.blobs[url] = data
        a = {"id": len(self.assets) + 1, "name": name, "size": len(data), "url": url}
        if digest == "auto":
            a["digest"] = "sha256:" + hashlib.sha256(data).hexdigest()
        elif digest is not None:
            a["digest"] = digest
        self.assets = [x for x in self.assets if x["name"] != name] + [a]
        return a

    def release(self, with_zip=True, sums=None):
        v = self.VER
        self.add("cys_%s_aarch64.dmg" % v, b"dmg-arm" * 10)
        self.add("cys_%s_x64.dmg" % v, b"dmg-x64" * 10)
        self.add("cys_%s_x64-setup.exe" % v, b"MZ-fake-setup-" + v.encode() * 50)
        self.add("latest.json", b'{"version":"%s"}' % v.encode())
        if with_zip:
            self.add("cys_%s_x64-setup.zip" % v, b"PK-fake-zip-bytes")
        if sums is not None:
            self.add(rp.SUMS_NAME, sums)

    def regenerated(self):
        names = sorted(a["name"] for a in self.assets if a["name"] != rp.SUMS_NAME)
        return "".join("%s  %s\n" % (hashlib.sha256(self.blobs["https://example.invalid/a/" + n]).hexdigest(), n)
                       for n in names).encode()

    def run_main(self, apply_=False, draft=True):
        rel = {"tag_name": self.tag, "draft": draft, "assets": self.assets,
               "upload_url": "https://example.invalid/up{?name}"}
        if draft == "absent":
            del rel["draft"]

        def fake_api(path, tok, method="GET", data=None, ctype="application/json"):
            self.calls.append((method, path))
            if method == "DELETE" and self.delete_hook:
                self.delete_hook()
            return rel if method == "GET" else {}

        def fake_download(url, dest, tok):
            self.calls.append(("DL", os.path.basename(dest)))
            with open(dest, "wb") as fh:
                fh.write(self.blobs[url])

        def fake_urlopen(req, *a, **k):
            self.calls.append(("POST", req.full_url.split("name=")[-1], len(req.data or b"")))
            return io.BytesIO(b"")

        def fake_gate(outdir, version, unsafe_skip=False):
            if self.gate_hook:
                self.gate_hook()
            return 0

        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(rp, "BACKUP_ROOT", self.root), \
             mock.patch.object(rp, "token", return_value="fake-tok"), \
             mock.patch.object(rp, "api", side_effect=fake_api), \
             mock.patch.object(rp, "download", side_effect=fake_download), \
             mock.patch.object(rp.urllib.request, "urlopen", side_effect=fake_urlopen), \
             mock.patch.object(rp, "gatekeeper_gate", side_effect=fake_gate), \
             contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = rp.main(["release-postprocess.py", self.tag] + (["--apply"] if apply_ else []))
        return rc, out.getvalue(), err.getvalue()

    def writes(self):
        return [c for c in self.calls if c[0] in ("DELETE", "POST")]

    def read(self, name):
        with open(os.path.join(self.outdir, name), "rb") as fh:
            return fh.read()

    PUB = "SHA256SUMS.published.txt"

    def test_h05_01_published_sums_preserved_before_regeneration(self):
        """D1-a: the release's own SHA256SUMS.txt bytes survive step 3 under SHA256SUMS.published.txt."""
        self.release(sums=b"0" * 64 + "  old-asset\n".encode())
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        self.assertTrue(os.path.exists(os.path.join(self.outdir, self.PUB)), "published SUMS bytes were not preserved")
        self.assertEqual(self.read(self.PUB), b"0" * 64 + b"  old-asset\n")
        self.assertEqual(self.read(rp.SUMS_NAME), self.regenerated(), "the uploader path must hold the regenerated SUMS")

    def test_h05_02_public_mismatch_blocks_before_any_delete_or_post(self):
        """D1-b public-mismatch: draft=False and published != regenerated -> ::error::, both kept, no remote write."""
        self.release(sums=b"0" * 64 + b"  old-asset\n")
        rc, out, err = self.run_main(apply_=True, draft=False)
        self.assertNotEqual(rc, 0)
        self.assertEqual(self.writes(), [], "a public release whose SUMS differs was modified")
        self.assertIn("public-mismatch", out + err)
        self.assertIn("::error::", err)
        self.assertEqual(self.read(self.PUB), b"0" * 64 + b"  old-asset\n")
        self.assertEqual(self.read(rp.SUMS_NAME), self.regenerated())

    def test_h05_03_draft_mismatch_warns_preserves_and_continues(self):
        """D1-b draft-mismatch: a warning, never an error; both kept; the upload still happens."""
        self.release(sums=b"0" * 64 + b"  old-asset\n")
        rc, out, err = self.run_main(apply_=True, draft=True)
        self.assertEqual(rc, 0, err)
        self.assertIn("draft-mismatch", out + err)
        self.assertIn("::warning::", out + err)
        self.assertEqual(self.read(self.PUB), b"0" * 64 + b"  old-asset\n")
        self.assertIn(("POST", rp.SUMS_NAME, len(self.regenerated())), self.calls)

    def test_h05_04_equal_state_is_named(self):
        self.release(with_zip=True)
        self.add(rp.SUMS_NAME, self.regenerated())
        rc, out, err = self.run_main(draft=False)
        self.assertEqual(rc, 0, err)
        self.assertIn("equal", out)
        self.assertEqual(self.read(self.PUB), self.read(rp.SUMS_NAME))

    def test_h05_05_missing_zip_bootstrap_runs_make_win_zip(self):
        """R3 §6-2 item 1: no zip and no SUMS in the release -> the zip is MADE (real make-win-zip.py), SUMS
        lists it, the state is named bootstrap, nothing is preserved because nothing was published."""
        self.release(with_zip=False, sums=None)
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        zipname = "cys_%s_x64-setup.zip" % self.VER
        self.assertTrue(os.path.exists(os.path.join(self.outdir, zipname)), "bootstrap did not create the zip")
        self.assertIn(zipname.encode(), self.read(rp.SUMS_NAME))
        self.assertIn("bootstrap", out)
        self.assertFalse(os.path.exists(os.path.join(self.outdir, self.PUB)))

    def test_h05_06_rerun_keeps_an_identical_preserved_file_untouched(self):
        """R3 §6-2 item 2a: second post-process of the same tag finds the preserved copy equal and leaves it."""
        self.release(sums=b"0" * 64 + b"  old-asset\n")
        self.assertEqual(self.run_main(draft=True)[0], 0)
        st1 = os.stat(os.path.join(self.outdir, self.PUB))
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        st2 = os.stat(os.path.join(self.outdir, self.PUB))
        self.assertEqual((st1.st_ino, st1.st_mtime_ns), (st2.st_ino, st2.st_mtime_ns), "preserved copy was rewritten")

    def test_h05_07_rerun_refuses_to_overwrite_a_differing_preserved_file(self):
        """R3 §6-2 items 2b/4: the release SUMS changed since the copy was taken -> ::error::, copy kept, no write."""
        self.release(sums=b"0" * 64 + b"  old-asset\n")
        self.assertEqual(self.run_main(draft=True)[0], 0)
        self.add(rp.SUMS_NAME, b"1" * 64 + b"  other-asset\n")
        rc, out, err = self.run_main(apply_=True, draft=True)
        self.assertNotEqual(rc, 0)
        self.assertIn("::error::", err)
        self.assertEqual(self.read(self.PUB), b"0" * 64 + b"  old-asset\n", "the earlier evidence was overwritten")
        self.assertEqual(self.writes(), [])

    def test_h05_08_cache_hit_needs_digest_equality(self):
        """D2: a same-size stale local copy with a present, different digest is downloaded again."""
        self.release(with_zip=True)
        os.makedirs(self.outdir, exist_ok=True)
        stale = b'{"version":"9.9.0"}'
        self.assertEqual(len(stale), len(self.blobs["https://example.invalid/a/latest.json"]))
        with open(os.path.join(self.outdir, "latest.json"), "wb") as fh:
            fh.write(stale)
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        self.assertIn(("DL", "latest.json"), self.calls)
        self.assertEqual(self.read("latest.json"), self.blobs["https://example.invalid/a/latest.json"])

    def test_h05_09_absent_digest_is_never_a_cache_hit(self):
        self.release(with_zip=True)
        self.add("latest.json", b'{"version":"9.9.1"}', digest=None)
        os.makedirs(self.outdir, exist_ok=True)
        with open(os.path.join(self.outdir, "latest.json"), "wb") as fh:
            fh.write(b'{"version":"9.9.0"}')
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        self.assertIn(("DL", "latest.json"), self.calls)
        self.assertEqual(self.read("latest.json"), b'{"version":"9.9.1"}')

    def test_h05_10_equal_digest_is_still_a_cache_hit(self):
        """Control for 08/09: identical bytes with an equal digest are not downloaded again."""
        self.release(with_zip=True)
        os.makedirs(self.outdir, exist_ok=True)
        with open(os.path.join(self.outdir, "latest.json"), "wb") as fh:
            fh.write(self.blobs["https://example.invalid/a/latest.json"])
        rc, out, err = self.run_main(draft=True)
        self.assertEqual(rc, 0, err)
        self.assertNotIn(("DL", "latest.json"), self.calls)

    def test_h05_11_sums_candidate_changed_after_selfverify_blocks_upload(self):
        """D1-c: the file the uploader opens must be the bytes step 4 verified."""
        self.release(with_zip=True)
        self.gate_hook = lambda: open(os.path.join(self.outdir, rp.SUMS_NAME), "ab").write(b"x")
        rc, out, err = self.run_main(apply_=True, draft=True)
        self.assertNotEqual(rc, 0)
        self.assertEqual(self.writes(), [], "an unverified SUMS candidate reached DELETE/POST")

    def test_h05_12_zip_changed_after_sums_blocks_upload(self):
        self.release(with_zip=False)
        zipname = "cys_%s_x64-setup.zip" % self.VER
        self.gate_hook = lambda: open(os.path.join(self.outdir, zipname), "ab").write(b"tail")
        rc, out, err = self.run_main(apply_=True, draft=True)
        self.assertNotEqual(rc, 0)
        self.assertEqual(self.writes(), [], "a zip that no longer matches its SUMS line reached DELETE/POST")

    def test_h05_13_release_without_a_draft_key_is_treated_as_public(self):
        """D1-b fail-closed: only an explicit draft=true earns the warning; a missing key blocks like public."""
        self.release(sums=b"0" * 64 + b"  old-asset\n")
        rc, out, err = self.run_main(apply_=True, draft="absent")
        self.assertNotEqual(rc, 0)
        self.assertIn("public-mismatch", out + err)
        self.assertEqual(self.writes(), [])

    def test_h05_14_posted_bytes_are_the_verified_bytes(self):
        """D1-c: a candidate changed on disk after the check (here: during the first DELETE) must not reach POST."""
        self.release(with_zip=True, sums=b"0" * 64 + b"  old-asset\n")
        want = self.regenerated()
        self.delete_hook = lambda: open(os.path.join(self.outdir, rp.SUMS_NAME), "ab").write(b"tampered\n")
        rc, out, err = self.run_main(apply_=True, draft=True)
        posted = [c for c in self.calls if c[0] == "POST" and c[1] == rp.SUMS_NAME]
        self.assertEqual(posted, [("POST", rp.SUMS_NAME, len(want))], "POST sent bytes other than the verified SUMS")


if __name__ == "__main__":
    unittest.main(verbosity=2)
