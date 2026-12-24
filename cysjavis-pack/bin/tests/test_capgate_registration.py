#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_capgate_registration.py — WP-3 A(0.14.31) 능력 게이트 **등록 조건**과 C82 배선의 회귀를 막는다.

초안 codex(gpt-6-astra) · 워커 전 행 검토 후 채택 + 판정 불능 갈래(§2) 보강.

무엇을 막는가:
  ① 등록 조건 두 개(데몬 `alert_route.enabled` ∧ 설치본 지침 신판 표지)가 OR 로 느슨해지거나
     한쪽만 보고하는 회귀 — 부분 배포(A만 등록)는 CSO 가 경보 없이 능력만 잃는 상태이고
     그것이 봉인표 ③(자가치유 전멸)의 실현이다.
  ② `enabled` 를 truthiness 로 읽는 회귀(`1`·`"true"` — 파이썬에서 `1 == True` 다).
  ③ 표지를 부분 문자열로 읽는 회귀(표지를 **인용한 산문**이 신판으로 오독된다).
  ④ 판정 불능(구 바이너리 rc≠0 · `cys` 부재 · 지침 판독 실패)을 '등록해도 됨' 으로 접는 회귀.
  ⑤ C82 가 동사 부재를 PASS('드리프트 없음')로 접거나 측정 시각을 빠뜨리는 회귀.
  ⑥ capgate 를 상시 등록 목록(`SELFCORR_HOOKS`)에 편입하거나 matcher 를 다는 회귀.
  ⑦ eligibility 선택 키를 필수로 바꿔 **구 운영 표 전체를 손상으로 만드는** 회귀
     (그러면 stop·brief-warn 등록까지 함께 죽는다).

무엇을 **막지 못하는가**(정직): 등록 조건이 참이어도 경보가 실제로 CSO inbox 에 배달되는지는
여기서 재지 않는다 — 그것은 WP-3 B 의 드릴 소관이다. 이 검체는 "등록해도 되는가" 만 판정한다.

라이브 무접촉: HOME·PATH·CYS_PACK_DIR·TMPDIR 전부 임시 디렉터리이고 `cys`·`claude` 는 스텁이다.

실행: CYS_PACK_DIR="$(mktemp -d)" JAVIS_ROOT="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_capgate_registration.py
"""
import io
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

BIN = Path(__file__).resolve().parent.parent
PACK = BIN.parent
sys.path.insert(0, str(BIN))
# 검체 실행이 배포 원본에 __pycache__ 파일을 추가하지 않게 한다(SEAL-1 census 와 같은 목적).
# ★환경변수 이름을 이 파일에 **적지 않는다**: `test_pyseal_census.py` 의 참조 파일 집합 핀은
#   그 문자열을 담은 파일을 '새 python 강제점' 으로 보고 등재를 요구한다. 여기서 필요한 것은
#   이 프로세스의 바이트코드 억제뿐이고, 훅이 스폰하는 python 은 `_lib.sh` 가 이미 봉인한다.
sys.dont_write_bytecode = True
import javis_preflight as pf  # noqa: E402
import javis_guard_register as gr  # noqa: E402


class _CapgateEnv(unittest.TestCase):
    """격리 환경 + 스텁 헬퍼(테스트 없음). 두 테스트 클래스가 공유한다 —
    상속으로 재실행되면 같은 케이스가 두 번 돌아 실행 시간만 두 배가 된다."""

    def setUp(self):
        # 매 테스트마다 환경 전체를 교체해 상속된 소켓·CYS_BIN·프로필 우회를 없앤다.
        tmp = tempfile.TemporaryDirectory(prefix="capgate-registration-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.home = self.root / "home"
        self.bin = self.root / "bin"
        self.pack = self.root / "pack"
        self.javis = self.root / "javis"
        self.scratch = self.root / "tmp"
        for directory in (self.home, self.bin, self.pack / "directives",
                          self.javis, self.scratch):
            directory.mkdir(parents=True)
        self.calls = self.root / "calls.log"
        self.calls.write_text("", encoding="utf-8")
        env = mock.patch.dict(os.environ, {
            "HOME": str(self.home), "PATH": str(self.bin),
            "CYS_PACK_DIR": str(self.pack), "JAVIS_ROOT": str(self.javis),
            "TMPDIR": str(self.scratch),
            "CYS_PY": str(self.bin / "python3"),
        }, clear=True)
        env.start()
        self.addCleanup(env.stop)
        previous_cwd = os.getcwd()
        os.chdir(self.root)
        self.addCleanup(os.chdir, previous_cwd)
        # PATH에는 임시 디렉터리 하나만 두고 필요한 인터프리터/유틸만 연결한다.
        # cys/claude는 아래의 인자 검증 스텁 외에는 발견될 수 없다.
        (self.bin / "python3").symlink_to(sys.executable)
        (self.bin / "bash").symlink_to("/bin/bash")
        (self.bin / "dirname").symlink_to("/usr/bin/dirname")
        # ★데몬 소켓 실물(빈 파일로 충분 — preflight 는 실재만 본다): 없으면 `_capgate_gate` 는
        #   데몬을 **깨우지 않고** 미등록을 낸다(H-SEED-2 경합의 원인 제거). 아래 대부분의
        #   케이스는 "데몬은 있는데 응답이 이러할 때" 를 재므로 소켓을 먼저 놓는다.
        self.sock = self.home / ".local" / "state" / "cys" / "cys.sock"
        self.sock.parent.mkdir(parents=True, exist_ok=True)
        self.sock.write_text("", encoding="utf-8")
        self.good_status = {"alert_route": {"enabled": True}}
        self.new_directive = "# CSO\n%s\n본문\n" % pf.CSO_DIRECTIVE_REV_MARKER
        self.directive = self.pack / "directives" / "CSO_DIRECTIVE.md"
        self.directive.write_text(self.new_directive, encoding="utf-8")

    def _stub(self, name, responses):
        """실제 subprocess로 실행되며 예상하지 않은 동사는 실패하고 로그에 남는다."""
        lines = ["#!/bin/sh", "printf '%%s\\n' \"%s $*\" >> %s"
                 % (name, shlex.quote(str(self.calls))), 'case "$*" in']
        for args, (rc, output) in responses.items():
            lines.append("  %s) printf '%%s\\n' %s; exit %d ;;"
                         % (shlex.quote(args), shlex.quote(output), rc))
        lines.extend(["  *) echo 'unexpected stub arguments' >&2; exit 97 ;;", "esac"])
        path = self.bin / name
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        path.chmod(0o755)

    def _status_stub(self, status, rc=0):
        self._stub("cys", {"status --json": (rc, json.dumps(status))})

    def _assert_calls(self, expected):
        self.assertEqual(self.calls.read_text(encoding="utf-8").splitlines(), expected,
                         "예정한 스텁 명령만 정확히 호출해야 한다")

    def _assert_registration(self, status, text, expected, missing=(), present=(), rc=0):
        """★expected 는 **3값**이다(R2): "on"|"off"|"unknown".

        판정 불능(unknown)과 조건 거짓(off)은 다른 사실이다 — 전자는 해제 사유가 아니다.
        """
        self._status_stub(status, rc)
        self.directive.write_text(text, encoding="utf-8")
        state, why = pf.Preflight(fix=False, skips=[])._capgate_gate()
        self.assertEqual(state, expected, "등록 상태는 %r 기대, 실제 %r · 사유=%s"
                         % (expected, state, why))
        self.assertIsInstance(why, str, "판정 사유는 문자열이어야 한다")
        for condition in missing:
            self.assertIn(condition, why, "미충족 조건 %r을 사유에 밝혀야 한다" % condition)
        for condition in present:
            self.assertNotIn(condition, why, "충족 조건 %r을 결핍으로 보고하면 안 된다" % condition)
        if rc == 0:
            # 순수 판정기는 **둘 다 잰** 문맥의 2값 요약 — 상태와 어긋나면 안 된다.
            ok, _pw = pf.capgate_registration_verdict(status, text)
            self.assertIs(ok, expected == pf.CAPGATE_ON,
                          "순수 판정과 설치본 판정이 갈렸다(%s vs %s)" % (ok, expected))
        self._assert_calls(["cys status --json"])

    def _c82(self):
        preflight = pf.Preflight(fix=False, skips=[])
        preflight.c82_gate_corpus_drift()
        self.assertEqual(len(preflight.results), 1, "C82 결과는 정확히 한 건이어야 한다")
        result = preflight.results[0]
        self.assertEqual(result["id"], "C82.gate-corpus-drift", "C82 결과 식별자를 유지해야 한다")
        return result

    def _profile_with_capgate(self, extra_user_hook=True):
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        cmd = pf._cys_hook_cmd(pf.CAPGATE_HOOK[0])
        blocks = [{"hooks": [{"type": "command", "command": cmd, "timeout": 15}]}]
        if extra_user_hook:
            blocks.append({"hooks": [{"type": "command", "command": "echo user-own-hook"}]})
        sp.write_text(json.dumps({"hooks": {"PreToolUse": blocks,
                                            "Stop": [{"hooks": [{"type": "command",
                                                                 "command": "echo keep-me"}]}]}},
                                 indent=2), encoding="utf-8")
        return sp

    # ── ★R2: C28 을 **실제로 실행**해서 잰다(codex: 소스 문자열 검사는 집행의 증거가 아니다) ──
    def _run_c28(self, settings_path, fix=True, status=None, rc=0, directive=None,
                 sock=True, table=None):
        """C28 을 격리 상태에서 1회 실행하고 (결과 dict, settings 본문) 을 돌려준다."""
        hooks = self.pack / "hooks"
        hooks.mkdir(exist_ok=True)
        (hooks / pf.CAPGATE_HOOK[0]).write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        if directive is not None:
            self.directive.write_text(directive, encoding="utf-8")
        if table is not None:
            tdir = self.pack / "state"
            tdir.mkdir(exist_ok=True)
            (tdir / "hook-targets.json").write_text(json.dumps(table), encoding="utf-8")
        if status is None:
            self._stub("cys", {})
        else:
            self._status_stub(status, rc)
        if not sock and self.sock.exists():
            self.sock.unlink()
        p = pf.Preflight(fix=fix, skips=[])
        with mock.patch.object(pf, "resolve_registration_targets",
                               return_value=([str(settings_path)], None)):
            p.c28_self_correction()
        res = [r for r in p.results if r["id"] == "C28.self-correction"]
        self.assertEqual(len(res), 1, "C28 결과는 한 건이어야 한다: %s" % p.results)
        return res[0], json.loads(settings_path.read_text(encoding="utf-8"))

    @staticmethod
    def _capgate_cmds(doc):
        return [h.get("command", "") for b in doc.get("hooks", {}).get("PreToolUse", [])
                for h in b.get("hooks", [])
                if pf.CAPGATE_HOOK[0] in h.get("command", "")]


class CapgateRegistration(_CapgateEnv):
    """등록 조건 · C82 · 배선 계약."""

    def test_both_conditions_enable_registration(self):
        # AND 조건을 과도하게 닫아 정상 신판도 등록되지 않는 회귀를 잡는다.
        self.assertIs(pf.capgate_alert_route_enabled(self.good_status), True,
                      "JSON boolean true는 경보 라우팅 지원이어야 한다")
        self.assertIs(pf.capgate_marker_ok(self.new_directive), True,
                      "첫 20행 내 독립 표지는 신판이어야 한다")
        self._assert_registration(self.good_status, self.new_directive, pf.CAPGATE_ON)


    def test_only_daemon_support_missing(self):
        # 지침은 준비됐어도 데몬 미지원이면 경보 없는 능력 제한을 등록하면 안 된다.
        self._assert_registration({"alert_route": {"enabled": False}}, self.new_directive,
                                  pf.CAPGATE_OFF, ("데몬 alert_route 미지원",), ("신판 표지",))


    def test_only_directive_marker_missing(self):
        # 데몬만 배포된 상태를 준비 완료로 접는 OR 조건 회귀를 잡는다.
        self._assert_registration(self.good_status, "# CSO\n구판 지침\n", pf.CAPGATE_OFF,
                                  ("설치본 CSO_DIRECTIVE", "신판 표지"), ("데몬 alert_route",))


    def test_both_conditions_missing(self):
        # 둘 다 빠졌을 때 한 조건만 보고하면 부분 배포 원인을 놓친다.
        self._assert_registration({"alert_route": {"enabled": False}}, "# 구판\n", pf.CAPGATE_OFF,
                                  ("데몬 alert_route 미지원", "설치본 CSO_DIRECTIVE", "신판 표지"))


    def test_old_status_nonzero_defers_registration(self):
        # 성공 JSON이 stdout에 있어도 실패 종료를 지원 증거로 사용하면 안 된다.
        # ★R2: rc≠0 은 **판정 불능**이지 '미지원' 이 아니다 — 해제 사유가 되면 안 된다.
        self._assert_registration(self.good_status, self.new_directive, pf.CAPGATE_UNKNOWN,
                                  ("rc=2", "판정 불능"), rc=2)


    def test_old_status_without_alert_route_defers_registration(self):
        # 구 status 스키마의 결측을 기본 true로 보정하는 회귀를 잡는다.
        # ★R2: '구 데몬' 은 **상태 문서로 식별되는** 응답에 alert_route 가 없을 때다.
        self._assert_registration({"daemon": {"version": "0.14.30"}, "surfaces": []},
                                  self.new_directive, pf.CAPGATE_OFF,
                                  ("데몬 alert_route 미지원",))


    def test_unidentifiable_status_is_undecidable_not_unsupported(self):
        """★R2 blocking(codex): 빈 객체·다른 도구의 JSON 은 **미지원의 증거가 아니다**.

        이것을 '조건 거짓' 으로 읽으면 부분 응답 한 번이 살아 있는 게이트를 지운다.
        """
        self._assert_registration({}, self.new_directive, pf.CAPGATE_UNKNOWN,
                                  ("상태 문서로 식별되지 않는다",))


    def test_empty_directive_is_undecidable_not_old(self):
        """★R2 blocking(codex): 설치·병합이 제자리 갱신하는 **찰나의 0바이트**를 '구판' 으로
        읽으면 정상 게이트를 지운다. 읽었지만 내용이 없는 것은 결측이다."""
        self._assert_registration(self.good_status, "   \n", pf.CAPGATE_UNKNOWN,
                                  ("비어 있다",))


    def test_prose_quotation_is_not_a_revision_marker(self):
        # substring 검사로 바뀌면 표지를 설명하는 구판 산문까지 신판이 된다.
        text = "# CSO\n표지 %s 를 확인하라.\n" % pf.CSO_DIRECTIVE_REV_MARKER
        self.assertIs(pf.capgate_marker_ok(text), False, "산문에 인용된 표지는 신판이 아니다")
        self._assert_registration(self.good_status, text, pf.CAPGATE_OFF, ("신판 표지",))


    def test_marker_line_boundary(self):
        # 첫 20행 포함 경계와 strip 후 정확 행 등가가 함께 유지되어야 한다.
        marker = pf.CSO_DIRECTIVE_REV_MARKER
        self.assertIs(pf.capgate_marker_ok("\n" * 19 + "  " + marker + "  \n"), True,
                      "20번째 행의 공백으로 둘러싸인 정확 표지는 유효해야 한다")
        self.assertIs(pf.capgate_marker_ok("\n" * 20 + marker), False,
                      "21번째 행 표지는 유효 범위 밖이어야 한다")


    def test_integer_enabled_is_unsupported(self):
        # Python의 1 == True 때문에 동등 비교로 느슨해지는 회귀를 잡는다.
        status = {"alert_route": {"enabled": 1}}
        self.assertIs(pf.capgate_alert_route_enabled(status), False, "정수 1은 boolean true가 아니다")
        self._assert_registration(status, self.new_directive, pf.CAPGATE_OFF,
                                  ("데몬 alert_route 미지원",))


    def test_string_enabled_is_unsupported(self):
        # 비어 있지 않은 문자열의 truthiness를 지원 여부로 읽으면 안 된다.
        status = {"alert_route": {"enabled": "true"}}
        self.assertIs(pf.capgate_alert_route_enabled(status), False, "문자열 true는 boolean true가 아니다")
        self._assert_registration(status, self.new_directive, pf.CAPGATE_OFF,
                                  ("데몬 alert_route 미지원",))


    def test_old_binary_gate_corpus_is_skip(self):
        # 미지원 동사를 PASS(드리프트 없음)나 치명 실패로 오독하는 회귀를 잡는다.
        self._stub("cys", {"gate-corpus --json": (2, "error: unrecognized subcommand 'gate-corpus'")})
        result = self._c82()
        self.assertEqual(result["status"], pf.SKIP, "구 바이너리는 C82 SKIP 기대")
        self.assertIn("구 바이너리", result["detail"], "SKIP 사유에 구 바이너리를 명시해야 한다")
        self._assert_calls(["cys gate-corpus --json"])

    def _assert_c82_version(self, live, expected):
        self._stub("cys", {"gate-corpus --json": (0, json.dumps({
            "measured_on": "2.1.241", "gates": []}))})
        self._stub("claude", {"--version": (0, live + " (Claude Code)")})
        # 시계만 고정하고 버전 조회는 실제 subprocess로 수행한다.
        measured_at = "2026-09-07 12:34:56+0900"
        with mock.patch.object(pf.time, "strftime", return_value=measured_at):
            result = self._c82()
        self.assertEqual(result["status"], expected, "claude=%s일 때 C82 %s 기대" % (live, expected))
        for evidence in ("measured_on=2.1.241", "claude=" + live, "측정 " + measured_at):
            self.assertIn(evidence, result["detail"], "C82 detail에 근거 %r이 있어야 한다" % evidence)
        self._assert_calls(["cys gate-corpus --json", "claude --version"])

    def test_c82_version_drift_warns_with_measurement_time(self):
        # 설치 버전이 달라졌는데 PASS하거나 측정 시각을 생략하는 회귀를 잡는다.
        self._assert_c82_version("2.1.261", pf.WARN)

    def test_c82_matching_version_passes_with_measurement_time(self):
        # 일치 분기도 시각이 없으면 언제 확인한 결과인지 알 수 없다.
        self._assert_c82_version("2.1.241", pf.PASS)

    def test_registration_wiring(self):
        # 상시 등록 목록 편입·matcher 추가는 조건부 등록/전 도구 관찰 계약을 깨뜨린다.
        self.assertNotIn("role-capability-gate.sh", [name for name, _ in pf.SELFCORR_HOOKS],
                         "capgate는 상시 SELFCORR_HOOKS에 없어야 한다")
        self.assertEqual(pf.CAPGATE_HOOK, ("role-capability-gate.sh", [("PreToolUse", None)]),
                         "CAPGATE_HOOK은 matcher 없는 PreToolUse 튜플이어야 한다")
        self.assertEqual(pf.HOOK_TIMEOUT_S[("role-capability-gate.sh", "PreToolUse")], 15,
                         "preflight capgate timeout은 15초여야 한다")
        spec = gr.HOOKS["capgate"]
        self.assertEqual(spec["event"], "PreToolUse", "등록 도구도 PreToolUse여야 한다")
        self.assertNotIn("matcher", spec, "matcher는 None 값도 아닌 키 자체 부재여야 한다")
        self.assertEqual(spec["timeout"], 15, "등록 도구 timeout도 15초여야 한다")
        self.assertEqual(spec["script"], "hooks/role-capability-gate.sh", "등록할 훅 경로가 일치해야 한다")
        self.assertEqual(gr.HOOK_ELIGIBILITY_KEY["capgate"], "capgate", "대상표 키는 capgate여야 한다")
        self.assertEqual(gr.REQUIRED_ELIGIBILITY_KEYS, ("guard_stop", "brief_warn"),
                         "구 대상표의 필수 키 두 개를 유지해야 한다")
        self.assertEqual(gr.ELIGIBILITY_DEFAULT, {"capgate": "allow"}, "capgate 결측 기본값은 allow여야 한다")

    def test_legacy_targets_without_capgate_are_valid_and_allowed(self):
        # 선택 키를 필수로 바꾸면 구 운영표 전체가 손상이 되어 기존 훅까지 멈춘다.
        path = self.pack / "state" / "hook-targets.json"
        path.parent.mkdir()
        path.write_text(json.dumps({
            "schema_version": 1, "policy": {"unknown_profile": "deny"},
            "profiles": [{"basename": ".claude", "role": "master",
                          "eligibility": {"guard_stop": "deny", "brief_warn": "allow"}}],
        }), encoding="utf-8")
        table, err = gr._load_targets(str(path))
        self.assertIsNone(err, "capgate 키 없는 구 대상표는 손상이 아니어야 한다: %s" % err)
        self.assertIsNotNone(table, "구 대상표 실물을 로드해야 하며 표 부재 폴백이면 안 된다")
        ok, why = gr._decide(table, ".claude", "capgate", gr.HOOKS["capgate"],
                             force_master=False, force_unknown=False)
        self.assertIs(ok, True, "구 대상표 capgate는 강제 우회 없이 allow 기대: %s" % why)

    def test_hook_self_test_exits_zero(self):
        # 라이브러리 부재의 조기 exit 0을 self-test 성공으로 착각하지 않도록 출력도 잰다.
        hooks = self.pack / "hooks"
        hooks.mkdir()
        for name in ("role-capability-gate.sh", "_lib.sh"):
            shutil.copyfile(PACK / "hooks" / name, hooks / name)
        # SAFEIO FIX1: the hook's one pack module, where the pack ships it (bin/ beside hooks/). Without it the gate
        #   is degraded on purpose (no realpath: links are not resolved, the brain CLI is refused) and says so.
        (self.pack / "bin").mkdir(exist_ok=True)
        shutil.copyfile(PACK / "bin" / "javis_safe_io.py", self.pack / "bin" / "javis_safe_io.py")
        self._stub("cys", {})
        result = subprocess.run([str(self.bin / "bash"), str(hooks / "role-capability-gate.sh"),
                                 "--self-test"], capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, "훅 self-test exit 0 기대:\n%s\n%s"
                         % (result.stdout, result.stderr))
        self.assertIn("self-test OK:", result.stdout, "강등 종료가 아니라 내장 검체 완주가 필요하다")
        self._assert_calls([])


class CapgateUndecidable(_CapgateEnv):
    """★판정 불능 갈래 — '잴 수 없다' 를 '괜찮다' 로 접는 회귀를 막는다(결측은 값이 아니다)."""

    def test_missing_cys_binary_defers_registration(self):
        # PATH 에 cys 가 없으면 데몬 지원 여부를 **알 수 없다** — 그것은 등록 근거가 아니다.
        state, why = pf.Preflight(fix=False, skips=[])._capgate_gate()
        self.assertEqual(state, pf.CAPGATE_UNKNOWN, "cys 부재는 판정 불능이다: %s" % why)
        self.assertIn("cys 바이너리 미발견", why, "판정 불능 사유를 밝혀야 한다")
        self._assert_calls([])

    def test_unreadable_directive_defers_registration(self):
        # 지침을 못 읽는 것과 구판인 것은 다른 사실이고, 둘 다 등록 근거는 아니다.
        self._status_stub(self.good_status)
        self.directive.unlink()
        state, why = pf.Preflight(fix=False, skips=[])._capgate_gate()
        self.assertEqual(state, pf.CAPGATE_UNKNOWN, "지침 판독 불가는 판정 불능이다: %s" % why)
        self.assertIn("판독 불가", why, "판독 불가를 '구판' 으로 접으면 안 된다")

    def test_missing_socket_defers_without_waking_daemon(self):
        """★소켓이 없으면 **데몬을 깨우지 않고** 미등록이다(R1).

        종전에는 이 축이 실제 `cys` 를 띄웠고, 그 바이너리는 자기 HOME 아래에 팩·상태를
        부트스트랩한다 — HOME 이 임시 디렉터리인 문맥에서 그 부수효과가 정리와 경합해
        부트 헬스 검체(H-SEED-2)가 `Directory not empty` 로 크래시했다. preflight 는 관측이다.
        """
        self._status_stub(self.good_status)
        self.sock.unlink()
        state, why = pf.Preflight(fix=False, skips=[])._capgate_gate()
        self.assertEqual(state, pf.CAPGATE_UNKNOWN, "소켓 부재는 판정 불능이다: %s" % why)
        self.assertIn("표지 0건", why)
        self._assert_calls([])          # ★호출 0 — 데몬을 깨우지 않았다

    def test_marker_rejects_non_string(self):
        # 판독 실패(None)를 빈 문자열로 흡수하면 예외 대신 조용한 오답이 된다.
        for bad in (None, 3, b"bytes", ["x"]):
            self.assertIs(pf.capgate_marker_ok(bad), False,
                          "비-문자열 %r 은 신판일 수 없다" % (bad,))

    def test_c82_skips_without_cys_binary(self):
        # cys 가 없으면 코퍼스 실측 버전 자체를 조회할 수 없다 — SKIP 이지 PASS 가 아니다.
        result = self._c82()
        self.assertEqual(result["status"], pf.SKIP, "cys 부재는 C82 SKIP 기대")
        self._assert_calls([])

    def test_c82_skips_when_claude_version_unavailable(self):
        # 코퍼스는 읽었으나 비교 대상이 없다 — 드리프트 '없음' 이 아니라 판정 불능이다.
        self._stub("cys", {"gate-corpus --json": (0, json.dumps(
            {"measured_on": "2.1.241", "gates": [{"id": "folder-trust"}]}))})
        result = self._c82()
        self.assertEqual(result["status"], pf.SKIP, "claude 부재는 C82 SKIP 기대")
        self.assertIn("measured_on=2.1.241", result["detail"], "읽어낸 사실은 남겨야 한다")
        self.assertIn("측정 ", result["detail"], "측정 시각 병기는 SKIP 갈래에도 적용된다")
        self._assert_calls(["cys gate-corpus --json"])

    def test_c82_warns_on_non_json_response(self):
        # rc=0 인데 JSON 이 아니면 스키마 스큐다 — 조용히 넘기면 드리프트를 영영 못 본다.
        self._stub("cys", {"gate-corpus --json": (0, "not json at all")})
        result = self._c82()
        self.assertEqual(result["status"], pf.WARN, "비-JSON 응답은 WARN 기대")
        self._assert_calls(["cys gate-corpus --json"])

    def test_hook_self_test_via_sh_exits_zero(self):
        # 등록되는 command 문자열은 `sh <path>` 다 — bash 로만 통과하면 배포 형상과 다르다.
        hooks = self.pack / "hooks"
        hooks.mkdir()
        for name in ("role-capability-gate.sh", "_lib.sh"):
            shutil.copyfile(PACK / "hooks" / name, hooks / name)
        # SAFEIO FIX1: the hook's one pack module, where the pack ships it (bin/ beside hooks/). Without it the gate
        #   is degraded on purpose (no realpath: links are not resolved, the brain CLI is refused) and says so.
        (self.pack / "bin").mkdir(exist_ok=True)
        shutil.copyfile(PACK / "bin" / "javis_safe_io.py", self.pack / "bin" / "javis_safe_io.py")
        self._stub("cys", {})
        (self.bin / "sh").symlink_to("/bin/sh")
        result = subprocess.run([str(self.bin / "sh"), str(hooks / "role-capability-gate.sh"),
                                 "--self-test"], capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, "sh 실행 self-test exit 0 기대:\n%s\n%s"
                         % (result.stdout, result.stderr))
        self.assertIn("self-test OK:", result.stdout, "강등 종료가 아니라 내장 검체 완주가 필요하다")


class CapgateDeregistration(_CapgateEnv):
    """★R1: 조건이 **거짓이 되면** 등록을 되돌린다 — 목록에서 빼는 것과 지우는 것은 다르다.

    종전 결함(두 리뷰어 동시 지적): 조건이 거짓이면 `_reg_hooks` 에서 빼기만 해서, 이미
    settings.json 에 실린 훅은 계속 발화하는데 C28 은 '등록 보류' 라고 보고했다 —
    판정문이 사실과 반대였다(§8 검증 결과 재작성 금지 · 부분 배포 = 봉인표 ③).
    """

    def test_unregister_removes_only_our_hook(self):
        sp = self._profile_with_capgate()
        p = pf.Preflight(fix=True, skips=[])
        self.assertTrue(p._event_hook_registered(str(sp), "PreToolUse", pf.CAPGATE_HOOK[0]),
                        "선행 조건: 능력 게이트가 등록돼 있어야 한다")
        err = p._unregister_event_hook(str(sp), "PreToolUse", pf.CAPGATE_HOOK[0])
        self.assertIsNone(err, "해제 실패: %s" % err)
        self.assertFalse(p._event_hook_registered(str(sp), "PreToolUse", pf.CAPGATE_HOOK[0]),
                         "해제 후에도 등록으로 판정된다(훅이 계속 발화한다)")
        data = json.loads(sp.read_text(encoding="utf-8"))
        cmds = [h["command"] for b in data["hooks"]["PreToolUse"] for h in b["hooks"]]
        self.assertEqual(cmds, ["echo user-own-hook"], "사용자 자신의 훅까지 지웠다: %s" % cmds)
        self.assertEqual(len(data["hooks"]["Stop"]), 1, "다른 이벤트를 건드렸다")

    def test_unregister_drops_empty_block(self):
        sp = self._profile_with_capgate(extra_user_hook=False)
        p = pf.Preflight(fix=True, skips=[])
        self.assertIsNone(p._unregister_event_hook(str(sp), "PreToolUse", pf.CAPGATE_HOOK[0]))
        data = json.loads(sp.read_text(encoding="utf-8"))
        self.assertEqual(data["hooks"]["PreToolUse"], [],
                         "빈 훅 블록이 남았다(하네스가 읽는 잡음): %s" % data["hooks"]["PreToolUse"])

    def test_unregister_is_noop_when_absent(self):
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        sp.write_text(json.dumps({"hooks": {"PreToolUse": [
            {"hooks": [{"type": "command", "command": "echo other"}]}]}}), encoding="utf-8")
        p = pf.Preflight(fix=True, skips=[])
        self.assertIsNone(p._unregister_event_hook(str(sp), "PreToolUse", pf.CAPGATE_HOOK[0]))
        data = json.loads(sp.read_text(encoding="utf-8"))
        self.assertEqual([h["command"] for b in data["hooks"]["PreToolUse"] for h in b["hooks"]],
                         ["echo other"], "없는 훅을 지우려다 남의 것을 건드렸다")

    def test_undecidable_keeps_live_registration(self):
        """★R2 blocking: 판정 불능(소켓 미실재)이 **살아 있는 게이트를 해제하면 안 된다**.

        리뷰어 PoC: 콜드 부트(데몬 미기동)에서 `preflight --fix` 가 PreToolUse 배열을 `[]` 로
        만들었고, 그 뒤 `cys boot` 가 CSO·reviewer 좌석을 무게이트로 띄웠다(감사 에러 1·3 재현).
        """
        sp = self._profile_with_capgate()
        res, doc = self._run_c28(sp, fix=True, status=None, sock=False)
        self.assertEqual(len(self._capgate_cmds(doc)), 1,
                         "판정 불능인데 등록이 해제됐다(콜드 부트마다 게이트가 꺼진다): %s" % doc)
        self.assertIn("판정 불능", res["detail"], "문면이 사실과 달라졌다: %s" % res["detail"])
        self.assertIn("유지", res["detail"], "유지했다는 사실을 적어야 한다: %s" % res["detail"])

    def test_undecidable_status_rc_keeps_live_registration(self):
        """★R2 blocking PoC ⓐ: 소켓은 실재하는데 `cys status` rc≠0 → 해제 금지."""
        sp = self._profile_with_capgate()
        res, doc = self._run_c28(sp, fix=True, status=self.good_status, rc=1)
        self.assertEqual(len(self._capgate_cmds(doc)), 1,
                         "rc≠0(판정 불능)인데 등록이 해제됐다: %s" % doc)
        self.assertIn("판정 불능", res["detail"])

    def test_positively_false_condition_unregisters(self):
        """조건이 **양성으로 거짓**(상태 문서에 alert_route 없음)이면 해제한다."""
        sp = self._profile_with_capgate()
        res, doc = self._run_c28(sp, fix=True,
                                 status={"daemon": {"version": "0.14.30"}, "surfaces": []})
        self.assertEqual(self._capgate_cmds(doc), [],
                         "조건 거짓인데 등록이 남았다: %s" % doc)
        self.assertEqual([h["command"] for b in doc["hooks"]["PreToolUse"] for h in b["hooks"]],
                         ["echo user-own-hook"], "사용자 훅까지 지웠다: %s" % doc)
        self.assertIn("해제", res["detail"], "해제 사실을 문면에 적어야 한다: %s" % res["detail"])

    def test_differently_quoted_registration_is_seen_and_removed(self):
        """★R2 blocking(codex): 따옴표 표기가 다른 **정상 등록**을 '미등록'으로 오보고하지 않는다."""
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        quoted = 'sh "%s"' % os.path.join(pf.pack_dir(), "hooks", pf.CAPGATE_HOOK[0])
        sp.write_text(json.dumps({"hooks": {"PreToolUse": [
            {"hooks": [{"type": "command", "command": quoted, "timeout": 15}]}]}}),
            encoding="utf-8")
        self.assertFalse(pf.Preflight._event_hook_registered(str(sp), "PreToolUse",
                                                             pf.CAPGATE_HOOK[0]),
                         "선행 조건: 바이트 동등 술어는 이 표기를 못 본다")
        self.assertTrue(pf.Preflight._event_hook_present_any(str(sp), "PreToolUse",
                                                             pf.CAPGATE_HOOK[0]),
                        "소유 술어가 표기 차이를 흡수하지 못한다")
        res, doc = self._run_c28(sp, fix=True,
                                 status={"daemon": {}, "surfaces": []})
        self.assertEqual(self._capgate_cmds(doc), [],
                         "표기가 다른 등록이 해제되지 않았다: %s" % doc)
        self.assertIn("능력 게이트 조건 거짓 — 해제", res["detail"],
                      "살아 있던 등록을 보지 못하고 '보류'로 보고했다: %s" % res["detail"])

    def test_conditions_met_registers(self):
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        sp.write_text("{}", encoding="utf-8")
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive)
        self.assertEqual(len(self._capgate_cmds(doc)), 1,
                         "조건 충족인데 등록되지 않았다: %s · %s" % (doc, res["detail"]))

    def test_table_deny_profile_is_not_registered(self):
        """★R2 blocking: 대상표가 `capgate: deny` 라고 선언한 프로필은 **부팅 경로도** 제외한다."""
        prof = self.home / ".claude-2"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        sp.write_text("{}", encoding="utf-8")
        table = {"schema_version": 1, "policy": {"unknown_profile": "deny"},
                 "profiles": [{"basename": ".claude-2",
                               "eligibility": {"guard_stop": "deny", "brief_warn": "deny",
                                               "capgate": "deny"}}]}
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive, table=table)
        self.assertEqual(self._capgate_cmds(doc), [],
                         "표가 deny 한 프로필에 등록했다: %s" % doc)

    def test_table_deny_profile_is_unregistered_even_when_conditions_hold(self):
        sp = self._profile_with_capgate()
        # `.claude` 를 deny 로 선언한 표
        table = {"schema_version": 1, "policy": {"unknown_profile": "deny"},
                 "profiles": [{"basename": ".claude",
                               "eligibility": {"guard_stop": "deny", "brief_warn": "allow",
                                               "capgate": "deny"}}]}
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive, table=table)
        self.assertEqual(self._capgate_cmds(doc), [],
                         "표 deny 프로필의 잔존 등록이 해제되지 않았다: %s" % doc)

    def test_corrupt_table_defers_registration(self):
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        sp.write_text("{}", encoding="utf-8")
        tdir = self.pack / "state"
        tdir.mkdir(exist_ok=True)
        (tdir / "hook-targets.json").write_text("{", encoding="utf-8")
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive)
        self.assertEqual(self._capgate_cmds(doc), [],
                         "손상 표에서 등록했다(하드코딩 폴백 금지): %s" % doc)
        self.assertIn("능력 게이트 판정 불능", res["detail"],
                      "손상 표를 조용히 무시했다: %s" % res["detail"])
        self.assertIsNotNone(pf.capgate_table_denied_basenames(str(self.pack))[1],
                             "손상 표가 err 없이 통과했다")


class CapgateRegistrarEligibility(_CapgateEnv):
    """★R1: 두 번째 등록 경로(javis_guard_register)도 **같은** 자격 판정을 통과해야 한다."""

    def _run(self, **kw):
        import io as _io
        buf = _io.StringIO()
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        (prof / "settings.json").write_text("{}", encoding="utf-8")
        rc, rows, _cmd, _spec = gr.process([str(prof)], "capgate", True, False,
                                           str(self.pack), out=buf, **kw)
        return rc, rows, buf.getvalue(), (prof / "settings.json").read_text(encoding="utf-8")

    def test_ineligible_registration_is_refused_with_zero_writes(self):
        # `cys` 부재(구 데몬) — 자격 판정 불능은 미자격이고, 그때 쓰기는 0이어야 한다.
        rc, rows, out, settings = self._run()
        self.assertEqual(rc, gr.EXIT_TARGET, "자격 미충족인데 rc=%s: %s" % (rc, out))
        self.assertEqual(rows, [], "자격 미충족인데 프로필 행이 생겼다")
        self.assertIn("등록 중단(쓰기 0)", out)
        self.assertEqual(json.loads(settings), {}, "쓰기 0 계약 위반: %s" % settings)

    def test_force_flag_is_the_only_bypass(self):
        rc, _rows, out, _s = self._run(force_ineligible=True)
        self.assertNotIn("등록 중단(쓰기 0)", out, "--force-ineligible 이 막혔다")
        self.assertIn("--force-ineligible", out, "우회 사실을 문면에 남겨야 한다")

    def test_eligible_registration_proceeds(self):
        rc, rows, out, _s = self._run(eligibility=lambda _p: (True, "검체: 조건 충족"))
        self.assertIn("등록 조건(CONTRACTS §C): 충족", out)
        self.assertNotIn("등록 중단(쓰기 0)", out)
        self.assertTrue(rows, "자격 충족인데 등록 행이 없다: %s" % out)

    def test_eligibility_requires_both_conditions(self):
        # 지침 표지만 참이면 자격이 아니다(데몬 조건이 사라지는 회귀).
        ok, why = gr._capgate_eligibility(str(self.pack))
        self.assertIs(ok, False, "cys 부재인데 자격이 났다: %s" % why)
        self.assertIn("cys", why)
        self.assertEqual(gr.CSO_DIRECTIVE_REV_MARKER, pf.CSO_DIRECTIVE_REV_MARKER,
                         "두 등록 경로의 표지 문자열이 갈라졌다(§C 계약은 하나다)")



# ─────────────────────────────────────────────────────────────────────────────
# ★독립 재유도(triage 2026-09-08 · P2-WP3A-capgate) — 등록기 잔여 5갈래.
#   전부 **실행**해서 잰다(소스 문자열 단언 0 — C28 을 돌리거나 판정 함수를 직접 부른다).
# ─────────────────────────────────────────────────────────────────────────────
class TriageRegistrationGaps(_CapgateEnv):
    """부팅 등록기의 잔여 결함(triage CONFIRMED 5종)."""

    def _env_recording_cys(self, status, varname="CYS_NO_AUTOSTART"):
        """`cys` 스텁 — 호출 시의 env 한 개를 `<log>.env` 에 남긴다."""
        envlog = self.root / "cys-env.log"
        path = self.bin / "cys"
        body = "\n".join([
            "#!/bin/sh",
            'printf "%s=%s\\n" ' + shlex.quote(varname)
            + ' "${' + varname + '-<unset>}" >> ' + shlex.quote(str(envlog)),
            'printf "%s\\n" ' + shlex.quote(json.dumps(status)),
        ]) + "\n"
        path.write_text(body, encoding="utf-8")
        path.chmod(0o755)
        return envlog

    # ── ① 역사적 표지만으로 데몬을 **깨우며** 조회한다 ─────────────────────────
    def test_alert_probe_seals_daemon_autostart(self):
        """★triage(codex major): 이 축은 `cys status --json` 를 **autostart 봉인 없이** 부른다.

        `_capgate_daemon_present()` 는 죽은 데몬이 남긴 `cysd.log`·`topology.json` 만으로도
        참이 되고(표지는 종료해도 남는다), 그 뒤의 `cys status` 는 `connect()` 실패 경로에서
        **형제 cysd 를 detached 로 기동**한다(src/bin/cys.rs:2258 — 옵트아웃은
        `CYS_NO_AUTOSTART=1` 뿐이다). 6초 타임아웃은 이미 태어난 데몬을 되돌리지 못한다.
        preflight 는 부트 체인의 첫 단계이고 이 축은 자기 주석에 '데몬을 깨우지 않는다'
        고 적고 있다(H-SEED-2 가 잡은 부수효과와 같은 층).
        """
        # 살아 있는 소켓을 지우고 **역사적 표지**만 남긴다 — 그래도 present 가 참이다.
        self.sock.unlink()
        (self.sock.parent / "cysd.log").write_text("stopped\n", encoding="utf-8")
        present, why = pf.Preflight(fix=False, skips=[])._capgate_daemon_present()
        self.assertTrue(present, "선행 사실: 역사적 표지만으로 present 가 참이다(%s)" % why)
        envlog = self._env_recording_cys(self.good_status)
        axis, _why = pf.Preflight(fix=False, skips=[])._capgate_alert_axis()
        self.assertIs(axis, True, "선행 사실: 이 축이 실제로 `cys status --json` 을 불렀다")
        self.assertEqual(envlog.read_text(encoding="utf-8").strip(),
                         "CYS_NO_AUTOSTART=1",
                         "등록 프로브가 데몬 autostart 를 봉인하지 않았다 — 부트 첫 단계의 "
                         "읽기 전용 관측이 데몬을 낳는다")

    def test_manual_registrar_probe_seals_daemon_autostart(self):
        """수동 등록기(`javis_guard_register._capgate_eligibility`)도 같은 봉인이 필요하다."""
        envlog = self._env_recording_cys(self.good_status)
        ok, why = gr._capgate_eligibility(str(self.pack))
        self.assertTrue(ok, "선행 사실: 자격 판정이 실제로 데몬에 물었다(%s)" % why)
        self.assertEqual(envlog.read_text(encoding="utf-8").strip(),
                         "CYS_NO_AUTOSTART=1",
                         "수동 등록기의 자격 프로브가 데몬 autostart 를 봉인하지 않았다")

    # ── ② matcher 가 달린 기존 등록이 '등록됨' 으로 인정된다 ────────────────────
    def test_matcher_scoped_registration_is_repaired(self):
        """★triage(codex major): `matcher: "Bash"` 가 달린 등록을 그대로 두면 게이트가
        **Bash 에만** 붙는다 — CronCreate·Agent·Edit/Write 는 무게이트가 되고 예산 계수도
        Bash 호출만 센다. `_event_hook_registered` 는 matcher 축을 아예 보지 않아서
        C28 이 '이미 등록됨' 으로 건너뛴다(조용한 게이트 면제).
        """
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        cmd = pf._cys_hook_cmd(pf.CAPGATE_HOOK[0])
        sp.write_text(json.dumps({"hooks": {"PreToolUse": [
            {"matcher": "Bash",
             "hooks": [{"type": "command", "command": cmd, "timeout": 15}]}]}}),
            encoding="utf-8")
        # 선행 사실: 계약상 capgate 는 matcher 가 없어야 한다(전 도구).
        self.assertEqual([m for _ev, m in pf.CAPGATE_HOOK[1]], [None],
                         "계약 확인: capgate 선언에는 matcher 가 없다")
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive)
        blocks = [b for b in doc["hooks"]["PreToolUse"]
                  if any(pf.CAPGATE_HOOK[0] in h.get("command", "")
                         for h in b.get("hooks", []))]
        self.assertTrue(blocks, "등록이 사라졌다: %s · %s" % (doc, res["detail"]))
        self.assertTrue(any(not b.get("matcher") for b in blocks),
                        "matcher 로 좁혀진 등록이 교정되지 않았다 — 게이트가 Bash 에만 붙는다: %s"
                        % doc)

    # ── ③ 부팅 등록기와 수동 등록기가 손상 표를 다르게 읽는다 ──────────────────
    def test_schema_mismatch_table_defers_like_the_manual_registrar(self):
        """★triage(codex major): 수동 등록기가 **손상**이라 거부하는 표를 부팅 등록기는
        조용히 통과시킨다(`capgate_table_denied_basenames` 는 schema_version 도 값 어휘도
        보지 않는다). 운영자가 선언한 제외가 부팅 경로에서만 사라진다.
        """
        tdir = self.pack / "state"
        tdir.mkdir(exist_ok=True)
        table = {"schema_version": 99, "policy": {"unknown_profile": "deny"},
                 "profiles": [{"basename": ".claude",
                               "eligibility": {"guard_stop": "allow", "brief_warn": "allow",
                                               "capgate": "DENY"}}]}
        tpath = tdir / "hook-targets.json"
        tpath.write_text(json.dumps(table), encoding="utf-8")
        _tbl, err = gr._load_targets(str(tpath))
        self.assertIsNotNone(err, "선행 사실: 수동 등록기는 이 표를 손상으로 거부한다")
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        sp.write_text("{}", encoding="utf-8")
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive)
        self.assertEqual(self._capgate_cmds(doc), [],
                         "손상 표(수동 등록기는 거부)인데 부팅 경로가 등록했다: %s · %s"
                         % (doc, res["detail"]))

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0,
                     "root 는 퍼미션으로 판독 불가를 만들 수 없다")
    def test_unreadable_installed_table_is_not_absence(self):
        """★triage(codex major): 설치된 표를 **읽지 못한 것**과 표가 **없는 것**이 같은 값으로
        접힌다 — 판독 실패가 조용히 예시표/기본값 폴백이 되어 운영자의 제외가 사라진다.
        """
        tdir = self.pack / "state"
        tdir.mkdir(exist_ok=True)
        tpath = tdir / "hook-targets.json"
        tpath.write_text(json.dumps({"schema_version": 1,
                                     "policy": {"unknown_profile": "deny"},
                                     "profiles": [{"basename": ".claude",
                                                   "eligibility": {"guard_stop": "allow",
                                                                   "brief_warn": "allow",
                                                                   "capgate": "deny"}}]}),
                         encoding="utf-8")
        os.chmod(str(tpath), 0)
        self.addCleanup(os.chmod, str(tpath), 0o600)
        self.assertIsNone(pf._read_text_tolerant(str(tpath)),
                          "선행 사실: 이 표는 판독 불가다")
        deny, err = pf.capgate_table_denied_basenames(str(self.pack))
        self.assertIsNotNone(err,
                             "판독 실패가 '표 부재'(폴백)로 접혔다 — 결측은 값이 아니다: %r"
                             % (deny,))

    # ── ④ 명시 명명 파이프 주소가 표지 폴백을 건너뛴다 ─────────────────────────
    def test_named_pipe_socket_falls_back_to_hub_markers(self):
        r"""★triage(codex major · Windows): `CYS_SOCKET=\\.\pipe\cys` 면 두 등록기 모두
        파일시스템 `exists()` 하나로 판정을 끝내고 허브 표지를 **보지 않는다**.

        명명 파이프는 인스턴스가 사용 중이거나 메타데이터 조회가 실패해도 stat 이 실패한다 —
        그때 살아 있는 데몬을 '미실재' 로 읽으면 preflight 는 영구 `unknown`, 수동 등록은 거부다
        (R2 B8 이 넣었다고 적은 '플랫폼 공통 표지 폴백' 이 이 환경에는 닿지 않는다).
        """
        pipe = "\\\\.\\pipe\\cys"
        self.assertFalse(os.path.exists(pipe), "선행 사실: 이 경로는 파일로 실재하지 않는다")
        self.assertTrue(self.sock.exists(), "선행 사실: 허브 표지는 살아 있다")
        with mock.patch.dict(os.environ, {"CYS_SOCKET": pipe}):
            present, why = pf.Preflight(fix=False, skips=[])._capgate_daemon_present()
            self.assertTrue(present,
                            "명명 파이프 주소에서 허브 표지 폴백이 동작하지 않았다: %s" % why)
            gpresent, gwhy = gr._daemon_present()
            self.assertTrue(gpresent,
                            "수동 등록기도 같은 갈래다: %s" % gwhy)

    # ── ⑤ 판정 불능이 다음 부팅으로 이어지지 않는다 ────────────────────────────
    def test_undecidable_capgate_is_persisted_for_recheck(self):
        """★triage(codex major): `unknown` 은 등록도 해제도 하지 않는데, 그 사실이 **어디에도
        남지 않는다**.

        preflight 를 자동으로 돌리는 유일한 지점은 `javis_bootstrap.py:2701` 이고 그 앞의
        레인 마커 fast path(`_marker_fresh`)는 **같은 pack_version 이면 preflight 를 통째로
        생략**한다. 즉 그 팩 버전의 첫 부팅이 판정 불능이면 게이트는 그 버전 내내 미등록으로
        남고, 두 번째 부팅부터는 경고조차 나오지 않는다.
        복구 재측정을 하려면 '미해소' 사실이 **부팅 체인이 읽을 수 있는 곳에 남아야** 한다.
        (이 검체는 지속화 축만 핀한다 — 소비 축(fast path 우회)은 부트 하네스가 따로 핀해야 한다.)
        """
        sp = self._profile_with_capgate()
        res, doc = self._run_c28(sp, fix=True, status=None, sock=False)
        self.assertIn("판정 불능", res["detail"], "선행 사실: 이 실행은 판정 불능이다")
        self.assertEqual(len(self._capgate_cmds(doc)), 1,
                         "선행 사실: 판정 불능은 등록을 건드리지 않는다")
        roots = [self.javis, self.pack / "state", self.sock.parent]
        found = []
        for root in roots:
            for dirpath, _dirs, files in os.walk(str(root)):
                for name in files:
                    fp = os.path.join(dirpath, name)
                    try:
                        body = open(fp, "rb").read()
                    except OSError:
                        continue
                    if b"capgate" in body or "capgate" in name:
                        found.append(fp)
        self.assertTrue(found,
                        "판정 불능이 지속 기록으로 남지 않았다 — 다음 부팅은 fast path 로 "
                        "preflight 자체를 건너뛰므로 재측정 기회가 없다(탐색 대상: %s)"
                        % [str(r) for r in roots])

    # ── ④ 교정 실패를 성공으로 보고하지 않는다(수렴 R2) ─────────────────────
    def test_failed_scope_repair_is_not_reported_as_fixed(self):
        """★R2 minor(claude 리뷰어): matcher 범위 교정에서 **해제가 실패했는데** 등록기를 그대로
        부르면, 등록기는 우리 명령이 이미 있다고 보고(=matcher 로 좁혀진 그 항목이 남아 있으니)
        아무것도 붙이지 않은 채 성공을 돌려준다. 그러면 한 실행이 "교정 실패" 경고와
        "등록됨" 성공을 **동시에** 낸다 — settings.json 은 여전히 Bash 전용인데 보고만 FIXED 다
        (계획 §8 "검증 결과를 재작성하지 않는다"). 상태는 자가 해소되지만 **문면이 사실과
        어긋나는 것**이 결함이다.
        """
        prof = self.home / ".claude"
        prof.mkdir(parents=True, exist_ok=True)
        sp = prof / "settings.json"
        cmd = pf._cys_hook_cmd(pf.CAPGATE_HOOK[0])
        scoped = {"hooks": {"PreToolUse": [
            {"matcher": "Bash",
             "hooks": [{"type": "command", "command": cmd, "timeout": 15}]}]}}
        sp.write_text(json.dumps(scoped), encoding="utf-8")
        seen = []
        _orig_reg = pf.Preflight._register_event_hook

        def _record(inner, settings_path, event, script_name, matcher=None, timeout=None):
            seen.append((script_name, event))
            return _orig_reg(inner, settings_path, event, script_name, matcher, timeout)

        with mock.patch.object(pf.Preflight, "_unregister_event_hook",
                               return_value="settings.json 쓰기 실패(모의)"), \
                mock.patch.object(pf.Preflight, "_register_event_hook", _record):
            res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                     directive=self.new_directive)
        self.assertNotIn((pf.CAPGATE_HOOK[0], "PreToolUse"), seen,
                         "해제가 실패했는데 등록기를 불렀다 — 등록기는 '이미 있음'(=좁혀진 그 "
                         "항목)으로 보고 아무것도 하지 않은 채 성공을 돌려주므로, 한 실행이 "
                         "'교정 실패' 경고와 '등록됨' 성공을 동시에 낸다: %r" % (seen,))
        # ※문면 축은 여기서 재지 않는다 — C28 의 detail 은 `warns[:3]`/`fixed[:6]` 로 잘려서
        #   이 픽스처(훅 본체 다수 부재)의 경고 목록 뒤로 밀린다. 재는 것은 **호출 사실**이다.
        self.assertNotIn("%s(PreToolUse)" % pf.CAPGATE_HOOK[0], res["detail"],
                         "해제가 실패했는데 '등록됨' 을 보고했다: %s" % res["detail"])
        blocks = [b for b in doc["hooks"]["PreToolUse"]
                  if any(pf.CAPGATE_HOOK[0] in h.get("command", "")
                         for h in b.get("hooks", []))]
        self.assertTrue(blocks and all(b.get("matcher") for b in blocks),
                        "계측 타당성 실패: 해제가 실패했으면 범위는 그대로여야 한다: %s" % doc)


class CapgateDenyResidualMarker(_CapgateEnv):
    """★성찰 P11(2026-09-10) — deny 프로필 **해제 실패**를 '등록 반영 완료' 로 처리하면 미해소
    표식이 지워지고 다음 부팅의 fast path 가 C28 을 생략한다(그 프로필은 범위 밖 게이트를 문 채
    굳는다). ON 완료 조건에 **deny 프로필 잔존 등록 0** 이 들어가야 한다.
    교차: pack-capgate-role G9(같은 표식·같은 완료 조건 계약)."""

    DENY_TABLE = {"schema_version": 1, "policy": {"unknown_profile": "deny"},
                  "profiles": [{"basename": ".claude",
                                "eligibility": {"guard_stop": "deny", "brief_warn": "allow",
                                                "capgate": "deny"}}]}

    def _marker(self):
        return Path(pf.capgate_unresolved_path(str(self.pack)))

    def test_deny_unregister_failure_keeps_unresolved_marker(self):
        sp = self._profile_with_capgate()
        self._marker().parent.mkdir(parents=True, exist_ok=True)
        self._marker().write_text('{"state":"unknown"}', encoding="utf-8")
        with mock.patch.object(pf.Preflight, "_unregister_event_hook",
                               return_value="settings.json 잠금 실패(모의)"):
            res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                     directive=self.new_directive, table=self.DENY_TABLE)
        self.assertTrue(self._capgate_cmds(doc),
                        "계측 타당성: 해제가 실패했으면 잔존 등록이 남아 있어야 한다: %s" % doc)
        self.assertTrue(self._marker().exists(),
                        "deny 프로필 해제가 실패했는데 미해소 표식을 지웠다 — 다음 부팅이 "
                        "C28 을 재진입하지 않는다: %s" % res["detail"])
        # ※문면 축은 여기서 재지 않는다 — C28 의 detail 은 `warns[:3]` 로 잘려 이 픽스처(훅 본체
        #   다수 부재)의 경고 목록 뒤로 밀린다(형제 검체 `test_failed_scope_repair…` 와 같은 이유).
        #   재는 것은 **표식의 생존**이다 = 다음 부팅이 C28 을 재진입한다는 사실 자체.
        self.assertTrue(res["detail"], "판정 행이 비어 있다")


    def test_deny_unregister_success_resolves_marker(self):
        """음성 대조 — 같은 픽스처에서 해제가 **성공**하면 표식은 해소된다(과잉 보류 0)."""
        sp = self._profile_with_capgate()
        self._marker().parent.mkdir(parents=True, exist_ok=True)
        self._marker().write_text('{"state":"unknown"}', encoding="utf-8")
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive, table=self.DENY_TABLE)
        self.assertEqual(self._capgate_cmds(doc), [],
                         "계측 타당성: 해제가 성공했어야 한다: %s" % doc)
        self.assertFalse(self._marker().exists(),
                         "잔존 0 인데 표식이 남았다(과잉 보류): %s" % res["detail"])




class ReflectRegistrarGaps(_CapgateEnv):
    """★0.14.31 성찰(2026-09-10) — 등록기 잔여 결함 G9. 전부 **실행**해서 잰다."""

    def _table_with_basename(self, bn):
        return {"schema_version": 1, "policy": {"unknown_profile": "deny"},
                "profiles": [{"basename": bn,
                              "eligibility": {k: "allow" for k in gr.REQUIRED_ELIGIBILITY_KEYS}}]}

    def test_non_string_basename_is_corruption_not_a_traceback(self):
        """G9: 배열·객체 basename 은 unhashable 예외로 C28 을 **중단**시켰고, 그러면 재시도 표식이
        만들어지지 않아 다음 부팅이 재측정하지 않았다. 손상은 err 문자열 → UNKNOWN·표식이어야 한다."""
        for bn in ([".claude"], {"name": ".claude"}, None, ""):
            with self.subTest(basename=bn):
                doc = self._table_with_basename(bn)
                idx, err = gr.validate_targets_doc(doc)      # 예외 0 이 곧 검체다
                self.assertIsNone(idx)
                self.assertTrue(err and "basename" in err, "손상 사유가 basename 을 지목하지 않는다: %r" % err)
                tdir = self.pack / "state"
                tdir.mkdir(exist_ok=True)
                (tdir / "hook-targets.json").write_text(json.dumps(doc), encoding="utf-8")
                denied, perr = pf.capgate_table_denied_basenames(str(self.pack))
                self.assertIsNotNone(perr, "preflight 가 손상 표를 err 없이 통과시켰다")
                self.assertFalse(denied, "손상 표에서 deny 집합이 비어 있지 않다: %r" % (denied,))

    def test_corrupt_basename_keeps_registration_and_leaves_a_recheck_marker(self):
        """G9: 기존 등록 유지(등록도 해제도 아님) + 미해소 표식이 남아 다음 부팅이 재측정한다."""
        sp = self._profile_with_capgate()
        res, doc = self._run_c28(sp, fix=True, status=self.good_status,
                                 directive=self.new_directive,
                                 table=self._table_with_basename([".claude"]))
        self.assertIn("판정 불능", res["detail"], "손상 표가 판정 불능으로 접히지 않았다: %s" % res["detail"])
        self.assertEqual(len(self._capgate_cmds(doc)), 1, "손상 표에서 등록이 바뀌었다: %s" % doc)
        found = []
        for root in (self.javis, self.pack / "state", self.sock.parent):
            for dirpath, _dirs, files in os.walk(str(root)):
                for name in files:
                    fp = os.path.join(dirpath, name)
                    if name == "hook-targets.json":
                        continue
                    try:
                        body = open(fp, "rb").read()
                    except OSError:
                        continue
                    if b"capgate" in body or "capgate" in name:
                        found.append(fp)
        self.assertTrue(found, "손상 표에서 재시도 표식이 남지 않았다 — 다음 부팅이 재측정하지 않는다")


class ReflectHookCommandQuoting(_CapgateEnv):
    """★0.14.31 성찰 G3(blocking)·G11(major) — 등록 문자열의 인용 규율과 등록 축 미러 7종 파리티."""

    HOSTILE_PACKS = ("pack $HOME", "pack$(touch CAPGATE_PROBE)", "pack`touch CAPGATE_PROBE2`",
                     'pack"q', "pack'q", "pack q", "pack;touch CAPGATE_PROBE3", "pack\\q")

    def _argv_via(self, cmd, shell_fn):
        """`sh`/`bash` 를 **기록 함수**로 가려 cmd 를 bash 로 실제 실행 — 훅이 받은 argv(NUL 구분)."""
        rec = self.root / ("argv-%s.bin" % shell_fn)
        if rec.exists():
            rec.unlink()
        prog = "%s() { printf '%%s\\0' \"$@\" > %s; }\n%s\n" % (shell_fn, shlex.quote(str(rec)), cmd)
        r = subprocess.run(["/bin/bash", "-c", prog], cwd=str(self.root), capture_output=True,
                           text=True, timeout=30, env={"PATH": str(self.bin), "HOME": str(self.home)})
        self.assertEqual(r.returncode, 0, "명령이 실행되지 않았다: %r / %r" % (cmd, r.stderr))
        body = rec.read_bytes() if rec.exists() else b""
        return [a.decode("utf-8", "replace") for a in body.split(b"\0")[:-1]]

    def _probes(self):
        return [p for p in ("CAPGATE_PROBE", "CAPGATE_PROBE2", "CAPGATE_PROBE3")
                if (self.root / p).exists() or (self.home / p).exists()]

    def test_unix_command_passes_hostile_pack_paths_as_one_literal_argument(self):
        spec = {"script": "hooks/" + pf.CAPGATE_HOOK[0]}
        for name in self.HOSTILE_PACKS:
            with self.subTest(pack=name):
                pack = self.root / name
                (pack / "hooks").mkdir(parents=True, exist_ok=True)
                want = os.path.join(str(pack), spec["script"])
                cmd = gr._command_str(spec, str(pack))
                argv = self._argv_via(cmd, "sh")
                self.assertEqual(argv, [want], "인자가 하나의 정확한 경로가 아니다: %r ← %r" % (argv, cmd))
                self.assertEqual(self._probes(), [], "부수 실행이 일어났다: %r ← %r" % (self._probes(), cmd))

    def test_windows_command_passes_hostile_pack_paths_as_one_literal_argument(self):
        spec = {"script": "hooks/" + pf.CAPGATE_HOOK[0]}
        for name in self.HOSTILE_PACKS:
            if "\\" in name:
                continue                      # windows 갈래는 역슬래시를 정슬래시로 접는다(경로 구분자)
            with self.subTest(pack=name):
                pack = self.root / name
                (pack / "hooks").mkdir(parents=True, exist_ok=True)
                with mock.patch.object(os, "name", "nt"):
                    cmd = gr._command_str(spec, str(pack))
                self.assertTrue(cmd.startswith('bash "'), cmd)
                want = os.path.join(str(pack), spec["script"]).replace("\\", "/")
                argv = self._argv_via(cmd, "bash")
                self.assertEqual(argv, [want], "인자가 하나의 정확한 경로가 아니다: %r ← %r" % (argv, cmd))
                self.assertEqual(self._probes(), [], "부수 실행이 일어났다: %r ← %r" % (self._probes(), cmd))

    def test_safe_paths_stay_byte_identical_with_preflight(self):
        """안전 문자 경로(배포 기본형)는 종전 문자열 그대로 — preflight·Rust writer 와 byte-identical."""
        spec = {"script": "hooks/" + pf.CAPGATE_HOOK[0]}
        self.assertEqual(gr._command_str(spec, pf.pack_dir()), pf._cys_hook_cmd(pf.CAPGATE_HOOK[0]))
        # ★계정명은 `x`(제네릭 더미)로 적는다 — 발행 경로에는 스캐너가 둘이고 더미 이름 목록이
        #   서로 다르다: `scripts/secret-scan.sh` 는 user·x·youruser·USERNAME·runner·home,
        #   `scripts/scan-pack-secrets.sh` 는 x·you·NAME. **교집합은 `x` 하나뿐**이므로 팩 트리의
        #   더미 계정명은 `x` 로 고정한다(0.14.32 · 0.14.31 pack-artifacts 적색 71건의 원인).
        with mock.patch.object(os, "name", "nt"):
            self.assertEqual(gr._command_str(spec, "C:\\Users\\x\\.cys\\pack"),
                             'bash "C:/Users/x/.cys/pack/hooks/%s"' % pf.CAPGATE_HOOK[0])

    def test_registration_axis_mirrors_match_preflight(self):
        """G11: 미러 7종을 **전부** assertEqual 로 잰다(주석이 약속한 '파리티는 검체가 잰다')."""
        # ① 지침 표지
        self.assertEqual(gr.CSO_DIRECTIVE_REV_MARKER, pf.CSO_DIRECTIVE_REV_MARKER)
        # ② 데몬 실재 표지 집합
        self.assertEqual(tuple(gr.HUB_LIVE_MARKERS), tuple(pf.Preflight.HUB_LIVE_MARKERS))
        # ③ 허브 상태 디렉터리(현 플랫폼 · XDG 유무·상대 XDG)
        for xdg in (None, "/x/state", "rel/state"):
            with mock.patch.dict(os.environ, {}, clear=False):
                os.environ.pop("XDG_STATE_HOME", None)
                if xdg is not None:
                    os.environ["XDG_STATE_HOME"] = xdg
                self.assertEqual(gr._hub_state_dir(), pf._hub_state_dir(), "XDG=%r" % xdg)
        # ④ 명명 파이프 주소 판별
        for v in ("\\\\.\\pipe\\cys", "//./pipe/cys", "/tmp/cys.sock", "", None, 7, "pipe"):
            self.assertEqual(gr.is_pipe_address(v), pf._is_pipe_address(v), repr(v))
        # ⑤ 무기동 조회 env
        base = {"PATH": "/x", "CYS_NO_AUTOSTART": "0"}
        self.assertEqual(gr.no_autostart_env(base), pf._no_autostart_env(base))
        self.assertEqual(gr.no_autostart_env(), pf._no_autostart_env())
        # ⑥ 팩 위치 4단 폴백 — 키 **순서**까지
        self.assertEqual(tuple(gr.PACK_DIR_ENV_KEYS), tuple(pf.PACK_DIR_ENV_KEYS))
        keys = pf.PACK_DIR_ENV_KEYS
        for i in range(len(keys) + 1):
            with mock.patch.dict(os.environ, {}, clear=False):
                for k in keys:
                    os.environ.pop(k, None)
                for j, k in enumerate(keys):
                    if j >= i:
                        os.environ[k] = "/p/%d" % j
                self.assertEqual(gr._pack_dir(), pf.pack_dir(), "첫 %d 키 부재" % i)
        # ⑦ 훅 명령 문자열(안전 경로 byte-identical · 인용 규칙은 G3 검체가 잰다)
        self.assertEqual(gr._command_str({"script": "hooks/" + pf.CAPGATE_HOOK[0]}, pf.pack_dir()),
                         pf._cys_hook_cmd(pf.CAPGATE_HOOK[0]))

class HookPathQuoting(_CapgateEnv):
    """0.15.3 HOOK-SPACE: a home / pack path with a space or a quote left every registered hook unable to start
    (`sh <path>` unquoted, rc 127) while preflight reported PASS. Covers the three Python writers, the in-place
    migration of the 0.15.2 strings, the start probe behind C08/C28 and the readers of the quoted form."""

    # (pack folder name, must the registered string differ from the 0.15.2 one)
    SHAPES = (("pack-plain", False), ("pack 홍길동x", True), ("pack홍길동", False), ("pack a b", True),
              ("pack o'brien", True), ("pack ", True), ("pack$HOME", True), ("pack`touch HS_PROBE`", True),
              ('pack"q', True), ("pack'$q", True))

    def _use_pack(self, name):
        self.pack = self.root / name / ".cys-x" / "pack" if name.startswith("far ") else self.root / name / "pack"
        (self.pack / "directives").mkdir(parents=True, exist_ok=True)
        (self.pack / "hooks").mkdir(parents=True, exist_ok=True)
        os.environ["CYS_PACK_DIR"] = str(self.pack)
        self.directive = self.pack / "directives" / "CSO_DIRECTIVE.md"
        self.directive.write_text(self.new_directive, encoding="utf-8")
        for script in sorted({r[1] for r in self._rows()} | {"role-bootstrap-legacy.sh"}):
            (self.pack / "hooks" / script).write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        return str(self.pack)

    @staticmethod
    def _rows():
        return pf.Preflight(fix=False, skips=[])._reconcile_hook_table()

    def _script(self, script):
        return os.path.join(str(self.pack), "hooks", script)

    def _old(self, script):
        return "sh " + self._script(script)      # the 0.15.2 string

    def _argv(self, cmd):
        rec = self.root / "argv.bin"
        if rec.exists():
            rec.unlink()
        prog = "sh() { printf '%%s\\0' \"$@\" > %s; }\n%s\n" % (shlex.quote(str(rec)), cmd)
        r = subprocess.run(["/bin/bash", "-c", prog], cwd=str(self.root), capture_output=True, text=True,
                           timeout=30, env={"PATH": str(self.bin), "HOME": str(self.home)})
        self.assertEqual(r.returncode, 0, "command did not run: %r / %r" % (cmd, r.stderr))
        body = rec.read_bytes() if rec.exists() else b""
        return [a.decode("utf-8", "replace") for a in body.split(b"\0")[:-1]]

    def test_every_writer_hands_the_script_to_sh_as_one_word_and_all_agree(self):
        import javis_dept_migrate as dm
        for name, changed in self.SHAPES:
            with self.subTest(pack=name):
                pack = self._use_pack(name)
                want = self._script("role-bootstrap.sh")
                cmd = pf._cys_hook_cmd("role-bootstrap.sh")
                self.assertEqual(self._argv(cmd), [want], cmd)
                self.assertEqual(dm._hook_cmd(pack), cmd)
                self.assertEqual(gr._command_str({"script": "hooks/role-bootstrap.sh"}, pack), cmd)
                self.assertEqual(cmd != self._old("role-bootstrap.sh"), changed, cmd)
                self.assertFalse((self.root / "HS_PROBE").exists(), "a substitution ran")

    def test_quoting_vectors_and_product_rows_match_the_rust_writer(self):
        import javis_dept_migrate as dm
        # the same vectors are asserted in src/pack.rs `hs_unix_quoting_vectors_match_the_python_writers`
        for pack, want in (("/p/pack", "sh /p/pack/hooks/role-bootstrap.sh"),
                           ("/p/홍길동", "sh /p/홍길동/hooks/role-bootstrap.sh"),
                           ("/p/a b", "sh '/p/a b/hooks/role-bootstrap.sh'"),
                           ("/p/o'b", 'sh "/p/o\'b/hooks/role-bootstrap.sh"'),
                           ("/p/o'$`\"b", 'sh "/p/o\'\\$\\`\\"b/hooks/role-bootstrap.sh"')):
            os.environ["CYS_PACK_DIR"] = pack
            self.assertEqual(pf._cys_hook_cmd("role-bootstrap.sh"), want)
            self.assertEqual(dm._hook_cmd(pack), want)
        source = PACK.parent / "src" / "pack.rs"
        if not source.is_file():
            self.skipTest("installed pack: the Rust source is not shipped")
        body = source.read_text(encoding="utf-8").split("pub const PRODUCT_HOOK_ROWS", 1)
        self.assertEqual(len(body), 2, "src/pack.rs has no PRODUCT_HOOK_ROWS")
        rows = re.findall(r'\("([A-Za-z]+)", "([a-z0-9-]+\.sh)"\)', body[1].split("];", 1)[0])
        self.assertEqual(sorted(rows), sorted((r[0], r[1]) for r in self._rows()))

    def test_windows_form_is_the_0152_string(self):
        import javis_dept_migrate as dm
        pack = "C:\\Users\\x\\my o'b\\.cys\\pack"
        os.environ["CYS_PACK_DIR"] = pack
        want = 'bash "C:/Users/x/my o\'b/.cys/pack/hooks/role-bootstrap.sh"'
        with mock.patch.object(os, "name", "nt"):
            self.assertEqual(pf._cys_hook_cmd("role-bootstrap.sh"), want)
            self.assertEqual(dm._hook_cmd(pack), want)
            self.assertEqual(gr._command_str({"script": "hooks/role-bootstrap.sh"}, pack), want)

    def _installed_0152(self, prof=".claude"):
        """A settings file as 0.15.2 wrote it on this pack, plus the user's own entries."""
        hooks, n = {}, 0
        for event, script, _life, _kind, matcher, timeout in self._rows():
            if event == "statusLine":
                continue
            h = {"type": "command", "command": self._old(script)}
            if timeout is not None:
                h["timeout"] = timeout
            entry = {"hooks": [h]}
            if matcher is not None:
                entry["matcher"] = matcher
            hooks.setdefault(event, []).append(entry)
        hooks["SessionStart"][0]["hooks"].append({"type": "command", "command": "sh /somewhere/mine.sh"})
        hooks["Stop"].insert(0, {"hooks": [{"type": "command", "command": "echo user-own-hook"}]})
        hooks["Stop"].append({"hooks": [{"type": "command", "command": self._old("my-own-hook.sh")}]})
        for entry in hooks["UserPromptSubmit"]:
            for h in entry["hooks"]:
                if h["command"] == self._old("role-bootstrap.sh"):     # fixed by hand with double quotes
                    h["command"] = 'sh "%s"' % self._script("role-bootstrap.sh").replace('"', '\\"').replace(
                        "$", "\\$").replace("`", "\\`")
        doc = {"hooks": hooks, "model": "opus",
               "statusLine": {"type": "command",
                              "command": "CYS_PREV_STATUSLINE='echo a b' " + self._old("cys-statusline.sh")}}
        d = self.home / prof
        d.mkdir(parents=True, exist_ok=True)
        sp = d / "settings.json"
        sp.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding="utf-8")
        return sp, doc

    def _expected_after(self, before):
        want = json.loads(json.dumps(before))
        products = {(r[0], r[1]) for r in self._rows()}
        for event, entries in want["hooks"].items():
            for entry in entries:
                for h in entry["hooks"]:
                    for ev, script in products:
                        if ev == event and (h["command"] == self._old(script)
                                            or h["command"].startswith('sh "') and script in h["command"]):
                            h["command"] = pf._cys_hook_cmd(script)
        want["statusLine"]["command"] = ("CYS_PREV_STATUSLINE='echo a b' "
                                         + pf._cys_hook_cmd("cys-statusline.sh"))
        return want

    def test_update_rewrites_the_old_strings_in_place_only(self):
        for name in ("pack a b", "far o'brien", "pack$HOME"):
            with self.subTest(pack=name):
                self._use_pack(name)
                sp, before = self._installed_0152()
                _res, after = self._run_c28(sp, fix=True, status=self.good_status)
                self.assertEqual(after, self._expected_after(before))
                again = sp.read_bytes()
                self._run_c28(sp, fix=True, status=self.good_status)
                self.assertEqual(sp.read_bytes(), again, "a second run changed the file")
                self.assertFalse((self.root / "HS_PROBE").exists(), "a substitution ran")

    def test_an_unaffected_path_is_left_byte_for_byte(self):
        for name in ("pack-plain", "pack홍길동"):
            with self.subTest(pack=name):
                self._use_pack(name)
                sp, _before = self._installed_0152()
                doc = json.loads(sp.read_text(encoding="utf-8"))
                p = pf.Preflight(fix=True, skips=[])
                raw = sp.read_bytes()
                p._migrate_quoting_pass([str(sp)])
                self.assertEqual(sp.read_bytes(), raw)
                self.assertEqual(json.loads(raw.decode("utf-8")), doc)

    def test_check_mode_fails_and_names_a_hook_that_cannot_start(self):
        for name in ("pack a b", "pack`touch HS_PROBE`"):
            with self.subTest(pack=name):
                self._use_pack(name)
                sp, _doc = self._installed_0152()
                raw = sp.read_bytes()
                res, _after = self._run_c28(sp, fix=False, status=self.good_status)
                self.assertEqual(res["status"], pf.FAIL, res)
                self.assertIn(self._script("restore-card.sh"), res["detail"])
                self.assertEqual(sp.read_bytes(), raw, "check mode wrote the file")
                self.assertFalse((self.root / "HS_PROBE").exists(), "a substitution ran")

    def test_a_registered_hook_whose_script_is_gone_is_a_fail(self):
        for name in ("pack a b", "pack-plain"):
            with self.subTest(pack=name):
                self._use_pack(name)
                sp, _doc = self._installed_0152()
                _res, after = self._run_c28(sp, fix=True, status=self.good_status)
                self.assertNotIn(pf.HOOK_CANNOT_START, _res["detail"], _res)
                os.remove(self._script("owner-orders.sh"))
                res, _after = self._run_c28(sp, fix=False, status=self.good_status)
                self.assertEqual(res["status"], pf.FAIL, res)
                self.assertIn(pf.HOOK_CANNOT_START, res["detail"])
                self.assertIn(self._script("owner-orders.sh"), res["detail"])

    def test_a_script_the_ledger_records_as_deleted_is_not_a_start_failure(self):
        self._use_pack("pack a b")
        sp, _doc = self._installed_0152()
        self._run_c28(sp, fix=True, status=self.good_status)
        os.remove(self._script("owner-orders.sh"))
        tombs = ({"hooks/owner-orders.sh": "R-1"}, {})
        with mock.patch.object(pf, "lane_tombstones", return_value=tombs), \
                mock.patch.object(pf, "lane_lifeline_scripts", return_value=set()):
            res, _after = self._run_c28(sp, fix=False, status=self.good_status)
        self.assertNotIn(pf.HOOK_CANNOT_START, res["detail"], res)

    def test_a_failed_migration_write_is_reported_and_keeps_the_old_registration(self):
        self._use_pack("pack a b")
        sp, _doc = self._installed_0152()
        raw = sp.read_bytes()
        p = pf.Preflight(fix=True, skips=[])
        with mock.patch.object(pf._lock, "atomic_write_text", side_effect=PermissionError("denied")), \
                mock.patch.object(pf, "resolve_registration_targets", return_value=([str(sp)], None)):
            done, errs = p._migrate_quoting_pass([str(sp)])
            p.c08_hook_registered()                       # the registrar path writes through the same helper
        self.assertEqual(done, [])
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("denied", errs[0])
        row = [r for r in p.results if r["id"] == "C08.hook-registered"][0]
        self.assertEqual(row["status"], pf.FAIL, row)
        self.assertIn("denied", row["detail"])
        self.assertEqual(sp.read_bytes(), raw)

    def test_c08_does_not_pass_a_session_start_hook_that_cannot_start(self):
        self._use_pack("pack a b")
        sp, _doc = self._installed_0152()
        self._run_c28(sp, fix=True, status=self.good_status)
        os.remove(self._script("session-start.sh"))
        p = pf.Preflight(fix=False, skips=[])
        with mock.patch.object(pf, "resolve_registration_targets", return_value=([str(sp)], None)):
            p.c08_hook_registered()
        res = [r for r in p.results if r["id"] == "C08.hook-registered"][0]
        self.assertEqual(res["status"], pf.FAIL, res)
        self.assertIn(self._script("session-start.sh"), res["detail"])

    def test_owner_predicate_and_temp_scan_read_the_quoted_form(self):
        self._use_pack("pack a b")        # no `.cys` in the path: only the pack prefix can claim it
        prefix = os.path.join(str(self.pack), "hooks") + os.sep
        cmd = pf._cys_hook_cmd("inject-context.sh")
        self.assertTrue(pf._hook_entry_is_ours(cmd, "inject-context.sh", prefix), cmd)
        self.assertFalse(pf._hook_entry_is_ours("sh '/home/x/my tools/hooks/inject-context.sh'",
                                                "inject-context.sh", prefix))
        temp = os.path.join(str(self.scratch), "a b", "hooks", "x.sh")
        sp = self.root / "temp-settings.json"
        sp.write_text(json.dumps({"hooks": {"Stop": [{"hooks": [
            {"type": "command", "command": "sh '%s'" % temp}]}]}}), encoding="utf-8")
        self.assertEqual(pf.Preflight(fix=False, skips=[])._temp_hooks_in(str(sp)), [("Stop", 0, 0)])

    def test_department_backfill_replaces_the_old_string_and_keeps_the_sibling(self):
        import javis_dept_migrate as dm
        pack = self._use_pack("pack a b")
        sp = self.root / "dept-settings.json"
        sp.write_text(json.dumps({"hooks": {"UserPromptSubmit": [{"hooks": [
            {"type": "command", "command": self._old("role-bootstrap.sh")},
            {"type": "command", "command": "sh /somewhere/mine.sh"}]}]}}), encoding="utf-8")
        action, detail = dm._register_hook(str(sp), dm._hook_cmd(pack), True)
        self.assertEqual(action, "fixed", detail)
        got = json.loads(sp.read_text(encoding="utf-8"))["hooks"]["UserPromptSubmit"]
        self.assertEqual([[h["command"] for h in e["hooks"]] for e in got],
                         [[dm._hook_cmd(pack), "sh /somewhere/mine.sh"]])

    def test_guard_registrar_counts_another_quoting_of_the_same_command(self):
        pack = self._use_pack("pack홍길동")
        cmd = gr._command_str({"script": "hooks/completion-guard.sh"}, pack)
        old = "sh '%s'" % self._script("completion-guard.sh")      # what 0.15.2 wrote for this path
        obj = {"hooks": {"Stop": [{"hooks": [{"type": "command", "command": old}]}]}}
        self.assertEqual(gr._count_registered(obj, "Stop", cmd), 1)
        self.assertTrue(gr._same_command(old, cmd))
        self.assertFalse(gr._same_command("sh /a b/x.sh", "sh '/a b/x.sh'"))


class HookExpandingLegacy(_CapgateEnv):
    """0.15.3 HOOK-SPACE FIX1: "already registered" only for a stored command the shell runs as exactly the intended
    literal path. A line of ours that the shell would expand (or run as something else) is rewritten where it sits,
    never counted as registered and never left beside the new one."""

    _use_pack = HookPathQuoting._use_pack
    _rows = staticmethod(HookPathQuoting._rows)
    _script = HookPathQuoting._script
    SIBLING = "sh /somewhere/mine.sh"
    # (pack folder, a folder the shell would reach instead - created with its own scripts)
    SHAPES = (("pack$HOME", None), ("pack$(touch${IFS}HS_PROBE)", None), ("pack`touch HS_PROBE`", None),
              ("pack*", "pack!"))

    def _arm(self, name, decoy=None):
        """Every script (ours and the decoy's) appends its own path to ran.log when it runs."""
        self._use_pack(name)
        log = self.root / "ran.log"
        body = "#!/bin/sh\nprintf '%%s\\n' \"$0\" >> %s\n" % shlex.quote(str(log))
        roots = [self.pack] + ([self.root / decoy / "pack"] if decoy else [])
        for root in roots:
            (root / "hooks").mkdir(parents=True, exist_ok=True)
            for script in {r[1] for r in self._rows()}:
                (root / "hooks" / script).write_text(body, encoding="utf-8")
        return str(self.pack)

    def _forms(self, script):
        return ("sh " + self._script(script), 'sh "%s"' % self._script(script))

    def _really_run(self, cmd):
        """(rc, scripts that ran, was the probe file created) for `cmd` in the real /bin/sh."""
        log, probe = self.root / "ran.log", self.root / "HS_PROBE"
        for f in (log, probe):
            if f.exists():
                f.unlink()
        r = subprocess.run(["/bin/sh", "-c", cmd], cwd=str(self.root), capture_output=True, text=True, timeout=30,
                           env={"PATH": "/bin:/usr/bin", "HOME": str(self.home)})
        ran = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
        made = probe.exists()
        if made:
            probe.unlink()
        return r.returncode, ran, made

    def _is_literal(self, cmd, script):
        return self._really_run(cmd) == (0, [self._script(script)], False)

    def _ours(self, doc, script):
        return [h["command"] for e in doc.get("hooks", {}).values() for g in e for h in g["hooks"]
                if script in h["command"]]

    # ── the guard registrar ──
    def _registrar(self, old, apply=True, extra=None):
        spec = gr.HOOKS["capgate"]
        profile = self.home / ".claude-1"
        profile.mkdir(exist_ok=True)
        sp = profile / "settings.json"
        group = {"hooks": [{"type": "command", "command": old, "timeout": spec["timeout"]},
                           {"type": "command", "command": self.SIBLING}]}
        doc = {"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo k"}]},
                                        group] + (extra or [])}}
        sp.write_text(json.dumps(doc), encoding="utf-8")
        before = sp.read_bytes()
        rc, rows, want, _spec = gr.process([str(profile)], "capgate", apply, False, str(self.pack), out=io.StringIO(),
                                           table_source="hardcoded", eligibility=lambda _: (True, "fixture"))
        return rc, rows, want, sp, doc, before

    def test_registrar_replaces_a_line_the_shell_would_expand_where_it_sits(self):
        script = os.path.basename(gr.HOOKS["capgate"]["script"])
        for name, decoy in self.SHAPES:
            for form in (0, 1):
                with self.subTest(pack=name, form=form):
                    self._arm(name, decoy)
                    old = self._forms(script)[form]
                    literal = self._is_literal(old, script)
                    rc, rows, want, sp, doc, before = self._registrar(old)
                    after = json.loads(sp.read_text(encoding="utf-8"))
                    self.assertEqual(rc, 0, rows)
                    if literal:      # a quoted glob: the shell runs exactly our script - already registered
                        self.assertEqual(rows[0]["action"], "ALREADY(1)", rows)
                        self.assertEqual(sp.read_bytes(), before)
                        continue
                    self.assertEqual(rows[0]["action"], "MIGRATED(1)", rows)
                    expected = json.loads(json.dumps(doc))
                    expected["hooks"]["PreToolUse"][1]["hooks"][0]["command"] = want
                    self.assertEqual(after, expected)
                    self.assertEqual(self._really_run(self._ours(after, script)[0]),
                                     (0, [self._script(script)], False))
                    again = sp.read_bytes()
                    gr.process([str(self.home / ".claude-1")], "capgate", True, False, str(self.pack),
                               out=io.StringIO(), table_source="hardcoded", eligibility=lambda _: (True, "fixture"))
                    self.assertEqual(sp.read_bytes(), again, "a second run changed the file")

    def test_registrar_dry_run_and_a_line_beside_the_current_one(self):
        script = os.path.basename(gr.HOOKS["capgate"]["script"])
        self._arm("pack$HOME")
        old = self._forms(script)[0]
        rc, rows, want, sp, _doc, before = self._registrar(old, apply=False)
        self.assertEqual(rows[0]["action"], "WOULD-MIGRATE(1)", rows)
        self.assertEqual(sp.read_bytes(), before)
        current = {"hooks": [{"type": "command", "command": want, "timeout": gr.HOOKS["capgate"]["timeout"]}]}
        rc, rows, want, sp, _doc, _before = self._registrar(old, extra=[current])
        after = json.loads(sp.read_text(encoding="utf-8"))
        self.assertEqual(self._ours(after, script), [want], after)
        self.assertEqual(after["hooks"]["PreToolUse"][1]["hooks"], [{"type": "command", "command": self.SIBLING}])

    def test_registrar_a_write_that_fails_keeps_the_file_and_says_error(self):
        script = os.path.basename(gr.HOOKS["capgate"]["script"])
        self._arm("pack$HOME")
        with mock.patch.object(gr, "_atomic_write", side_effect=PermissionError("denied")):
            rc, rows, _want, sp, _doc, before = self._registrar(self._forms(script)[0])
        self.assertNotEqual(rc, 0, rows)
        self.assertEqual(rows[0]["action"], "ERROR", rows)
        self.assertIn("denied", rows[0]["note"])
        self.assertEqual(sp.read_bytes(), before)

    # ── preflight ──
    def _settings_with(self, form, extra_current=False):
        hooks = {}
        for event, script, _life, _kind, matcher, timeout in self._rows():
            if event == "statusLine":
                continue
            h = {"type": "command", "command": self._forms(script)[form]}
            if timeout is not None:
                h["timeout"] = timeout
            entry = {"hooks": [h, {"type": "command", "command": self.SIBLING}]}
            if matcher is not None:
                entry["matcher"] = matcher
            hooks.setdefault(event, []).append(entry)
            if extra_current:
                cur = dict(h, command=pf._cys_hook_cmd(script))
                other = {"hooks": [cur]}
                if matcher is not None:
                    other["matcher"] = matcher
                hooks[event].append(other)
        line = "CYS_PREV_STATUSLINE='echo a b' " + self._forms("cys-statusline.sh")[form]
        doc = {"hooks": hooks, "statusLine": {"type": "command", "command": line}}
        d = self.home / ".claude"
        d.mkdir(parents=True, exist_ok=True)
        sp = d / "settings.json"
        sp.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding="utf-8")
        return sp, doc

    def test_preflight_fails_then_rewrites_a_line_the_shell_would_expand(self):
        for name, decoy in self.SHAPES:
            for form in (0, 1):
                for beside in (False, True):
                    with self.subTest(pack=name, form=form, beside=beside):
                        self._arm(name, decoy)
                        if self._is_literal(self._forms("restore-card.sh")[form], "restore-card.sh"):
                            continue
                        sp, before = self._settings_with(form, beside)
                        raw = sp.read_bytes()
                        res, _ = self._run_c28(sp, fix=False, status=self.good_status)
                        self.assertEqual(res["status"], pf.FAIL, res)
                        self.assertIn(pf.HOOK_CANNOT_START, res["detail"])
                        self.assertEqual(sp.read_bytes(), raw, "check mode wrote")
                        self.assertFalse((self.root / "HS_PROBE").exists(), "a substitution ran")
                        p = pf.Preflight(fix=False, skips=[])
                        self.assertFalse(p._statusline_registered(str(sp)))
                        self.assertEqual(p._reg_state(str(sp), "SessionStart", "restore-card.sh", "event",
                                                      "registered"), "unregistered")
                        self.assertEqual(p._reg_state(str(sp), "SessionStart", "restore-card.sh", "event",
                                                      "unregistered"), "registered")
                        _res, after = self._run_c28(sp, fix=True, status=self.good_status)
                        for _ev, script, *_r in self._rows():
                            if _ev == "statusLine":
                                continue
                            mine = [c for c in self._ours(after, script)]
                            want = pf._cys_hook_cmd(script)
                            self.assertEqual(set(mine), {want} if mine else set(), (script, mine))
                        for event, entries in before["hooks"].items():
                            siblings = [h for g in after["hooks"][event] for h in g["hooks"]
                                        if h["command"] == self.SIBLING]
                            self.assertEqual(len(siblings), len(entries) if not beside else len(entries) // 2, event)
                        with mock.patch.object(pf, "resolve_registration_targets", return_value=([str(sp)], None)):
                            p = pf.Preflight(fix=True, skips=[])
                            p.c32_statusline()
                        line = json.loads(sp.read_text(encoding="utf-8"))["statusLine"]["command"]
                        self.assertEqual(line, "CYS_PREV_STATUSLINE='echo a b' " + pf._cys_hook_cmd("cys-statusline.sh"))

    def test_reconcile_never_says_registered_for_an_expanding_line_it_could_not_rewrite(self):
        self._arm("pack$HOME")
        sp, _doc = self._settings_with(0)
        raw = sp.read_bytes()
        with mock.patch.object(pf, "resolve_registration_targets", return_value=([str(sp)], None)), \
                mock.patch.object(pf, "_settings_rmw", return_value="denied"), \
                mock.patch.object(pf.Preflight, "_capgate_gate", return_value=(pf.CAPGATE_ON, "fixture")):
            dry = pf.Preflight(fix=True, skips=[]).reconcile_hooks(True)
            live = pf.Preflight(fix=True, skips=[]).reconcile_hooks(False)
        for report in (dry, live):
            wanted = [r for r in report["hooks"] if r["desired"] == "registered"]
            self.assertTrue(wanted)
            self.assertEqual([(r["event"], r["script"]) for r in wanted
                              if r["targets"][0]["state"] == "registered"], [])
        self.assertTrue(live["errors"])
        self.assertEqual(sp.read_bytes(), raw)

    # ── the department backfill ──
    def test_department_backfill_removes_an_expanding_line_even_beside_the_current_one(self):
        import javis_dept_migrate as dm
        for name, decoy in self.SHAPES:
            for form in (0, 1):
                with self.subTest(pack=name, form=form):
                    pack = self._arm(name, decoy)
                    old = self._forms("role-bootstrap.sh")[form]
                    if self._is_literal(old, "role-bootstrap.sh"):
                        continue
                    new = dm._hook_cmd(pack)
                    sp = self.root / "dept-settings.json"
                    sibling = {"type": "command", "command": self.SIBLING}
                    sp.write_text(json.dumps({"hooks": {"UserPromptSubmit": [
                        {"hooks": [{"type": "command", "command": old}, sibling]},
                        {"hooks": [{"type": "command", "command": new}]}]}}), encoding="utf-8")
                    action, detail = dm._register_hook(str(sp), new, True)
                    self.assertEqual(action, "fixed", detail)
                    got = json.loads(sp.read_text(encoding="utf-8"))["hooks"]["UserPromptSubmit"]
                    self.assertEqual([[h["command"] for h in e["hooks"]] for e in got], [[self.SIBLING], [new]])

    def test_department_backfill_a_write_that_fails_is_an_error_and_keeps_the_file(self):
        import javis_dept_migrate as dm
        pack = self._arm("pack$HOME")
        sp = self.root / "dept-settings.json"
        sp.write_text(json.dumps({"hooks": {"UserPromptSubmit": [{"hooks": [
            {"type": "command", "command": self._forms("role-bootstrap.sh")[0]}]}]}}), encoding="utf-8")
        raw = sp.read_bytes()
        with mock.patch.object(dm.os, "replace", side_effect=PermissionError("denied")):
            action, detail = dm._register_hook(str(sp), dm._hook_cmd(pack), True)
        self.assertEqual(action, "error", detail)
        self.assertIn("denied", detail)
        self.assertEqual(sp.read_bytes(), raw)

    # ── three more shapes that could compare equal but run differently (G-R1) ──
    def test_tilde_backslash_and_double_quoted_dollar_lines_are_rewritten(self):
        script = os.path.basename(gr.HOOKS["capgate"]["script"])
        cases = (("tilde", "~/pack", None, 0), ("backslash-space", "a\\ b", "a b", 0),
                 ("trailing-backslash", "x\\", "x", 0), ("double-quoted-dollar", "q$HOME", None, 1))
        for label, name, decoy, form in cases:
            with self.subTest(case=label):
                if label == "tilde":
                    pack = "~/pack"                       # a folder literally named "~" under the working folder
                    self._use_pack("~")
                    os.environ["CYS_PACK_DIR"] = pack
                    self.pack = Path(pack)
                    log = self.root / "ran.log"
                    body = "#!/bin/sh\nprintf '%%s\\n' \"$0\" >> %s\n" % shlex.quote(str(log))
                    for d in (self.root / "~" / "pack" / "hooks", self.home / "pack" / "hooks"):
                        d.mkdir(parents=True, exist_ok=True)
                        (d / script).write_text(body, encoding="utf-8")
                else:
                    self._arm(name, decoy)
                old = self._forms(script)[form]
                before_run = self._really_run(old)
                self.assertNotEqual(before_run, (0, [self._script(script)], False), "the shape runs the intended file")
                rc, rows, want, sp, _doc, _b = self._registrar(old)
                self.assertEqual(rows[0]["action"], "MIGRATED(1)", (rows, before_run))
                after = json.loads(sp.read_text(encoding="utf-8"))
                self.assertEqual(self._ours(after, script), [want])
                self.assertEqual(self._really_run(want), (0, [self._script(script)], False), want)

    # ── one reader of words, three copies ──
    WORDS = (("sh /p/a.sh", ["sh", "/p/a.sh"]), ("sh '/p/a b.sh'", ["sh", "/p/a b.sh"]),
             ('sh "/p/\\$x/a.sh"', ["sh", "/p/$x/a.sh"]), ('sh "/p/$x/a.sh"', None), ("sh /p/$x/a.sh", None),
             ("sh /p/`x`/a.sh", None), ('sh "/p/`x`/a.sh"', None), ("sh /p/pack*/a.sh", None),
             ("sh /p/pa?k/a.sh", None), ("sh /p/[ab]/a.sh", None), ('sh "/p/pack*/a.sh"', ["sh", "/p/pack*/a.sh"]),
             ("sh ~/a.sh", None), ("sh /p/~/a.sh", ["sh", "/p/~/a.sh"]), ("X=~/y sh /p/a.sh", None),
             ("sh /p/{a,b}/a.sh", None), ("sh /p/a.sh;x", None), ("sh /p/a.sh\nx", None), ("sh /p/a.sh\\", None),
             ("sh /p/a\\ b.sh", ["sh", "/p/a b.sh"]), ("sh /p/a.sh #c", None), ("sh /p/a#c.sh", ["sh", "/p/a#c.sh"]),
             ("CYS_PREV_STATUSLINE='echo a b' sh /p/a.sh", ["CYS_PREV_STATUSLINE=echo a b", "sh", "/p/a.sh"]))

    def test_the_three_word_readers_agree_on_what_the_shell_runs_literally(self):
        import javis_dept_migrate as dm
        for command, want in self.WORDS:
            with self.subTest(command=command):
                for mod in (pf, gr, dm):
                    self.assertEqual(mod._sh_words(command), want, mod.__name__)

    def test_windows_comparison_and_migration_are_unchanged(self):
        quoted = 'bash "C:/Users/x/my pack$HOME/hooks/role-capability-gate.sh"'
        bare = "bash C:/Users/x/my pack$HOME/hooks/role-capability-gate.sh"
        obj = {"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": bare}]}]}}
        with mock.patch.object(os, "name", "nt"):
            self.assertTrue(gr._same_command(quoted, quoted))
            self.assertFalse(gr._same_command(bare, quoted))
            new, n = gr._migrate_old_forms(obj, gr.HOOKS["capgate"], quoted, "C:/Users/x/my pack$HOME")
            self.assertEqual((new, n), (obj, 0))


class ShippedCsoSheetKeepsTheGuard(_CapgateEnv):
    """0156-GUARDMARK: the living rules write their own CSO sheet over the pack's at the first start after an update. C28 keeps the role
    guard only while the sheet on disk carries the mark, so a shipped sheet without it takes the guard away from every user."""

    def setUp(self):
        super().setUp()
        sheet = PACK.parent / "src" / "living_rules" / "defaults" / "directives" / "CSO_DIRECTIVE.md"
        if not sheet.is_file():
            self.skipTest("installed pack: the Rust source is not shipped")
        self.sheet = sheet.read_text(encoding="utf-8")

    def test_the_mark_and_what_it_promises_stand_together(self):
        self.assertEqual(pf.capgate_marker_ok(self.sheet), "Only through the daemon inbox; never subscribe" in self.sheet,
                         "the mark says that the sheet sends the CSO to the daemon inbox: both or neither")

    def test_the_start_check_keeps_the_guard_and_gives_it_to_a_fresh_install(self):
        for ends in ("\n", "\r\n"):
            for before in (1, 0):
                with self.subTest(line_ends=ends, guard_before=before):
                    sp = self._profile_with_capgate()
                    doc = json.loads(sp.read_text(encoding="utf-8"))
                    if not before:
                        doc["hooks"]["PreToolUse"] = doc["hooks"]["PreToolUse"][1:]
                        sp.write_text(json.dumps(doc), encoding="utf-8")
                    self.assertEqual(len(self._capgate_cmds(doc)), before, "control: the state before the check")
                    self.directive.write_bytes(self.sheet.replace("\n", ends).encode("utf-8"))
                    res, after = self._run_c28(sp, fix=True, status=self.good_status)
                    self.assertEqual(len(self._capgate_cmds(after)), 1, res["detail"])

    def _department(self, base_sheet):
        """A department beside the head office pack, without one rule file of its own: it reads the head office's (living rules)."""
        self.directive.write_text(base_sheet, encoding="utf-8")
        self.pack = self.root / "pack-dept-x"
        (self.pack / "directives").mkdir(parents=True)
        os.environ["CYS_PACK_DIR"] = str(self.pack)

    def _guards_after(self, before, status):
        sp = self._profile_with_capgate()
        doc = json.loads(sp.read_text(encoding="utf-8"))
        if not before:
            doc["hooks"]["PreToolUse"] = doc["hooks"]["PreToolUse"][1:]
            sp.write_text(json.dumps(doc), encoding="utf-8")
        self.assertEqual(len(self._capgate_cmds(doc)), before, "control: the state before the check")
        res, after = self._run_c28(sp, fix=True, status=status)
        return len(self._capgate_cmds(after)), res["detail"]

    def test_a_department_without_its_own_sheet_gets_the_guard_by_the_head_offices_sheet(self):
        self._department(self.sheet)
        for before in (1, 0):
            with self.subTest(guard_before=before):
                n, said = self._guards_after(before, self.good_status)
                self.assertEqual(n, 1, said)
        n, said = self._guards_after(1, None)
        self.assertEqual(n, 1, "no answer from cys takes nothing away: " + said)
        missing = [w for w in gr._capgate_eligibility(str(self.pack))[1].split(" · ") if "CSO_DIRECTIVE" in w]
        self.assertEqual(missing, [], "the second road that registers must read the same sheet")

    def test_the_head_offices_old_sheet_takes_no_guard_from_a_department_and_gives_none(self):
        self._department("# CSO\nan old sheet without the mark\n")
        for before in (1, 0):
            with self.subTest(guard_before=before):
                n, said = self._guards_after(before, self.good_status)
                self.assertEqual(n, before, "as before this cure: " + said)

    def test_after_the_start_check_the_guard_holds_all_four_roles(self):
        """What the check left in the settings is run with the real hook, once per role of the hook's own table; the worker is the control."""
        shell = shutil.which("bash")
        if not shell:
            self.skipTest("no bash: the hook cannot be run")
        for status in (self.good_status, None):  # None: `cys` gives no answer to anything
            with self.subTest(cys_answers=status is not None):
                self._four_roles_are_held(shell, status)

    def _four_roles_are_held(self, shell, status):
        sp = self._profile_with_capgate()
        before = json.loads(sp.read_text(encoding="utf-8"))
        self.directive.write_text(self.sheet, encoding="utf-8")
        res, after = self._run_c28(sp, fix=True, status=status)
        commands = self._capgate_cmds(after)
        self.assertEqual(len(commands), 1, "no guard is left, so no role is held: " + res["detail"])
        kept = [h["command"] for b in after["hooks"]["PreToolUse"] for h in b["hooks"]]
        for b in before["hooks"]["PreToolUse"]:
            for h in b["hooks"]:
                self.assertIn(h["command"], kept, "a hook that stood before the check is gone")
        for name in (pf.CAPGATE_HOOK[0], "_lib.sh"):
            shutil.copy(PACK / "hooks" / name, self.pack / "hooks" / name)
        call = json.dumps({"session_id": "s-1", "tool_name": "Edit",
                           "tool_input": {"file_path": "/nonexistent-repo/a.rs", "old_string": "a", "new_string": "b"}})
        path = os.pathsep.join([os.environ["PATH"], "/usr/bin", "/bin"])  # the hook needs cat and its like; no `cys` lives there
        for role, held in (("cso", True), ("reviewer-gemini", True), ("reviewer-codex", True), ("overseer", True), ("worker", False)):
            with self.subTest(role=role):
                r = subprocess.run([shell, pf._sh_words(commands[0])[-1]], input=call, capture_output=True, text=True, timeout=90,
                                   env=dict(os.environ, CYS_ROLE=role, CYS_PY=sys.executable, PATH=path))
                self.assertIn(r.returncode, (0, 2), r.stderr[-300:])
                verdict = (json.loads(r.stdout or "{}").get("hookSpecificOutput") or {}).get("permissionDecision")
                self.assertEqual(r.returncode == 2 or verdict == "deny", held, "%s: rc=%d %s %s" % (role, r.returncode, r.stdout[:200], r.stderr[-300:]))


if __name__ == "__main__":
    unittest.main(verbosity=2)

