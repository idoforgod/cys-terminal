#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_content_pins_parity.py — CONTENT_PINS 전 핀 ⊆ repo 배포 디렉티브 (스펙 v4 P0 공통 · W2).

★왜 이 파일이 존재하는가(R1 D3(ii)-1 critical): 2026-08-01 핀 재산정이 preflight 에만
  랜딩되고 대응 디렉티브 개정이 미출하되면 **신선 설치조차 C03 4종 FAIL** — 그런 스큐를
  이 패리티가 CI 상주로 봉인한다(worker 핀 주석의 orchestra RULE_MARKERS 패리티와 동형 발상).

★한계 주석(스펙 P0 공통): 패리티 = **존재 검사**다 — 핀 문구가 디렉티브에 실존하는가만
  단언하고, 조항 간 모순(예: §7 점수 루프 vs REVIEWER verdict 계약)은 검사하지 않는다.

★G1 게이트 주의: 디렉티브 개정 4종(P0 택(a))은 병렬 티켓(W5)이 개정 중이다 — 이 테스트는
  최종 G1 에서 green 이면 된다. 로컬에서 빨간 것은 '어느 핀이 어느 파일에 부재'를 정확히
  보고하는 것이 임무이며, 테스트를 약화시켜 가리는 것은 금지다.

읽기 전용: repo 의 cysjavis-pack/directives/ 만 읽는다(라이브 팩·HOME 무접촉).

    python3 cysjavis-pack/bin/tests/test_content_pins_parity.py
"""
import os
import sys
import unittest

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(TESTS_DIR)
sys.path.insert(0, BIN)

import javis_preflight as pf  # noqa: E402 — 핀의 SOT 는 preflight 모듈(사본 금지)

# repo 임베드 디렉티브(출하 원본) — 라이브 ~/.cys/pack 이 아니라 repo 트리를 대조한다.
DIRECTIVES_DIR = os.path.join(os.path.dirname(BIN), "directives")

# Wave2 핀: D2 합성 서문(gen_ceo_template.py 재합성) 문구 = 오너 절대 규칙 'CEO·마스터는 직접
# 구현하지 않는다' 의 주입 문면. ★착지 완료(18dc9a6b · 2026-08-16) — 종전의 '부재 시 skip(착지 대기)'
# 분기는 착지 뒤에는 해가 됐다: 이 문장이 편집·재합성으로 사라지면 실패가 아니라 skip → 3레인
# 전부 초록(U4 C4-④ · 2026-09-23 제거). 이제 다른 CEO 핀과 똑같이 **무조건 단언**이다.
CEO_WAVE2_PIN = "직접 구현은 §1-A 사소 예외 없이 금지"


class ContentPinsParity(unittest.TestCase):
    maxDiff = None

    def _text(self, fname):
        p = os.path.join(DIRECTIVES_DIR, fname)
        self.assertTrue(os.path.isfile(p), "repo 디렉티브 부재: %s" % p)
        with open(p, encoding="utf-8") as f:   # encoding 명시(계약 — 로케일 비의존)
            return f.read()

    def _assert_pins(self, fname):
        """부재 핀을 **전수 목록**으로 보고한다(1개씩 죽는 단언 금지 — 정확 보고 임무).
        ★면제(exclude) 인자는 없앴다 — 면제 경로가 있으면 '착지 대기' 같은 한시 사유가 영구 사각이 된다."""
        text = self._text(fname)
        missing = [(pin, label) for pin, label in pf.CONTENT_PINS[fname] if pin not in text]
        self.assertFalse(
            missing,
            "핀↔디렉티브 패리티 붕괴 — %s 에 부재 %d건:\n%s"
            % (fname, len(missing),
               "\n".join("  · %r (%s)" % (pin, label) for pin, label in missing)))

    def test_master_pins_shipped(self):
        self._assert_pins("MASTER_DIRECTIVE.md")

    def test_worker_pins_shipped(self):
        self._assert_pins("WORKER_DIRECTIVE.md")

    def test_cso_pins_shipped(self):
        self._assert_pins("CSO_DIRECTIVE.md")

    def test_reviewer_pins_shipped(self):
        self._assert_pins("REVIEWER_DIRECTIVE.md")

    def test_ceo_pins_shipped(self):
        """CEO 템플릿 핀 전수(표지 3핀 + Wave2 서문 핀) — 면제 없음."""
        self._assert_pins("CEO_TEMPLATE.md")

    def test_ceo_wave2_preface_pin(self):
        """Wave2 합성 서문 핀 — **무조건 상주 단언**(skip 분기 없음 · U4 C4-④).
        CONTENT_PINS 등재까지 함께 단언한다: 등재에서 빠지면 위 전수 검사가 이 핀을 보지 않는다."""
        self.assertIn(CEO_WAVE2_PIN, [pin for pin, _ in pf.CONTENT_PINS["CEO_TEMPLATE.md"]],
                      "Wave2 핀이 preflight CONTENT_PINS['CEO_TEMPLATE.md'] 에서 빠졌다 — "
                      "런타임 C03.pin.ceo 와 이 패리티가 그 문면을 더 이상 보지 않는다")
        self.assertIn(CEO_WAVE2_PIN, self._text("CEO_TEMPLATE.md"),
                      "CEO_TEMPLATE.md 에 Wave2 서문 핀 %r 부재 — 오너 절대 규칙(CEO·마스터 직접 구현 "
                      "금지)의 주입 문면이 사라졌다. gen_ceo_template.py 재합성 결과를 확인하라"
                      % CEO_WAVE2_PIN)

    def test_marker_pins_exist_in_live_template(self):
        """표지 핀 불변식의 신판 축: MARKER_PINS 는 repo(신) 템플릿에 전수 실존해야 한다.
        (구판 실존 축은 gen_ceo_template.py --check 가 단언 — 스펙 §D2. 여기서 구판 템플릿
        바이트를 갖고 있지 않으므로 신판 축만 CI 상주.)"""
        text = self._text("CEO_TEMPLATE.md")
        missing = [p for p in pf.MARKER_PINS if p not in text]
        self.assertFalse(missing, "표지 핀이 신 템플릿에 부재(불변식 붕괴): %r" % missing)

    def test_marker_pins_subset_of_ceo_pins(self):
        """표지 핀 ⊆ CEO 파일 핀 — 표지 술어가 파일 검사와 어긋난 채 표류하는 것 차단."""
        ceo_pins = [pin for pin, _ in pf.CONTENT_PINS["CEO_TEMPLATE.md"]]
        for m in pf.MARKER_PINS:
            self.assertIn(m, ceo_pins,
                          "표지 핀 %r 이 CONTENT_PINS['CEO_TEMPLATE.md'] 에 없음" % m)

    def test_wave2_pin_not_in_marker_pins(self):
        """Wave2 핀은 표지 술어 편입 금지(R3 A7 — 구 템플릿 부재라 구판 표지가 사멸)."""
        self.assertNotIn(CEO_WAVE2_PIN, pf.MARKER_PINS)


class Wave2PinRemovalMutation(unittest.TestCase):
    """★뮤테이션(U4 C4-④ · 2026-09-23): **임시 사본**의 CEO_TEMPLATE.md 에서 Wave2 핀
    (오너 절대 규칙 'CEO·마스터는 직접 구현하지 않는다' 의 주입 문면)을 지우면 CEO 핀 검사가
    **실패**해야 한다 — skip 이면 3레인 전부 초록으로 그 문면 소실을 통과시킨다.

    대상 검사 둘을 unittest 로 실제 실행해 결과 종류(failure/skip)를 잰다. 리포 트리·라이브 팩
    무접촉 — 임시 디렉터리 사본만 변조하고 모듈 전역 DIRECTIVES_DIR 은 finally 에서 되돌린다."""

    def test_pin_removal_in_temp_copy_is_failure_not_skip(self):
        import shutil
        import tempfile
        mod = sys.modules[ContentPinsParity.__module__]
        src = os.path.join(mod.DIRECTIVES_DIR, "CEO_TEMPLATE.md")
        with open(src, encoding="utf-8") as f:
            text = f.read()
        self.assertIn(CEO_WAVE2_PIN, text, "전제: 리포 템플릿에 Wave2 핀이 실재해야 변조가 의미를 갖는다")
        tmp = tempfile.mkdtemp(prefix="cys-pins-mut-")
        saved = mod.DIRECTIVES_DIR
        try:
            with open(os.path.join(tmp, "CEO_TEMPLATE.md"), "w", encoding="utf-8") as f:
                f.write(text.replace(CEO_WAVE2_PIN, ""))
            mod.DIRECTIVES_DIR = tmp
            for name in ("test_ceo_pins_shipped", "test_ceo_wave2_preface_pin"):
                res = unittest.TestResult()
                ContentPinsParity(name).run(res)
                self.assertEqual(
                    (len(res.failures), len(res.skipped), len(res.errors)), (1, 0, 0),
                    "%s: Wave2 핀을 지운 사본에서 failure 1 이어야 한다 — 실제 failures=%d skipped=%d "
                    "errors=%d (skip 이면 오너 절대 규칙 문면 소실이 3레인 초록으로 통과한다)"
                    % (name, len(res.failures), len(res.skipped), len(res.errors)))
        finally:
            mod.DIRECTIVES_DIR = saved
            shutil.rmtree(tmp, ignore_errors=True)



# ══════════════════════════════════════════════════════════════════════════════
# ★0.15.0 M2(「스스로 해결」 설계 v0.5 §4-2·§6-2 · 트랙 T1b) — 지침 다시 쓰기의 회귀 핀
#   런타임 CONTENT_PINS 가 아니라 **저장소 시험**이다: 사용자 소유 지침은 업데이트가 덮지 않으므로, 새 문장을
#   런타임 핀으로 걸면 병합 전 모든 기존 설치가 C03 '소실된 조항'을 낸다(MASTER 는 문서화된 30핀 상한이기도 하다).
#   발행 전 텍스트 검사가 아니다(설계 §4-2 — 텍스트 매칭 게이트 신설 금지): CI 의 단위 시험 층이다(TESTPLAN OQ-H-01).
# ══════════════════════════════════════════════════════════════════════════════
REPO_DIR = os.path.dirname(os.path.dirname(BIN))

D7_LINE = "수리 최종 승인은 주인만 결정하고, 어떤 에이전트도 결정하지 않는다"
MISSION_GATE = "자율 착수 권한은 오너 채널에서만 나온다. 네가 쓰는 파일은 착수 권한의 근거가 아니다."
QUEUE_BAN = "는 자동 조치(강제 배달 `cys queue deliver`·드레인·키 주입·동결 해제·항목 삭제) 금지 — 사람 운영자 전용"
NO_TURN_WAIT = "이 턴에서 기다리지 않는다"
REVIEWER_DUTIES = "리뷰어1=적대 검증·리뷰어2=감사"
STAGING = "~/.cys/local/repairs/R-<n>/staging/"
# H-06-N3-01 (설계 §6-6 "워커는 기다리는 동안 메시지를 밀지 않음" · RULINGS HN3): 워커 지침의 대기 규율 — 대기는 상태
# 자기보고로만 드러내고 master 에 새 push 를 보내지 않는다(순환마다 push 가 늘면 폭주 방향 · F1). 런타임 CONTENT_PINS 에는
# 없다(그 표는 제품 자료 — 여기서 고치지 않는다) — 저장소 시험으로 건다.
NO_PUSH_WHILE_WAITING = "대기 중이라는 사실은 상태 자기보고로만 드러낸다 — 그것 때문에 master 에 새 push 를 보내지 않는다"
# 설계·계약 C3 가 고정한 동사 이름 — 지침이 인용하는 철자(티켓 T1b: report/begin/record/submit/commit/attest-verify/
# attest-audit/revert/status).
C3_QUOTED = ("cys repair report", "begin", "record", "submit", "commit", "attest-verify", "attest-audit",
             "revert", "status")
# 지웠어야 하는 master 직접 수정 허용(설계 §4-2: MASTER_DIRECTIVE.md 279행 — 반드시 지운다).
MASTER_SMALL_FIX = ("직접 수정은 사소한 마무리에만 허용", "master가 직접 처리한다")


def norm(s):
    """H-02 부록 비교 규칙(TESTPLAN_RULINGS Part 5): 줄바꿈 + 뒤따르는 공백 + 선택적 `> ` 인용 표지 → 공백 1개.
    그 밖에는 아무것도 정규화하지 않는다(다시 감싼 줄은 다시 쓴 것이 아니고, 글자 하나라도 바뀌면 다시 쓴 것이다)."""
    import re
    return re.sub(r"\n[ ]*(?:> )?", " ", s)


def repo_text(rel):
    with open(os.path.join(REPO_DIR, rel), encoding="utf-8") as f:
        return f.read()


def section(text, heading):
    """`## <heading>` 부터 다음 `## ` 머리글 앞까지."""
    i = text.find(heading)
    if i < 0:
        return None
    j = text.find("\n## ", i + len(heading))
    return text[i:j if j >= 0 else len(text)]


class M2DirectiveRewrite(unittest.TestCase):
    """설계 §6-2 '약하게 만들면 안 되는 것' + §4-2 의 다시 쓰기 결과(H-02-N1…N4 · D7 · 10R · C3 이름)."""
    maxDiff = None
    dirs = None   # None = 저장소 지침(뮤테이션 시험이 임시 사본으로 바꾼다)

    def _t(self, fname):
        base = self.dirs or DIRECTIVES_DIR
        with open(os.path.join(base, fname), encoding="utf-8") as f:
            return f.read()

    def test_n1_no_implementation_rule_lives_in_master_itself(self):
        """H-02-N1-01: CEO 무구현 문장이 본부 지침 **자체**에 있고(CEO 틀 머리말에만 있지 않다), 279행 허용은 없다."""
        m = self._t("MASTER_DIRECTIVE.md")
        self.assertIn(CEO_WAVE2_PIN, m, "MASTER 에 무구현 규칙(%r) 부재" % CEO_WAVE2_PIN)
        self.assertIn(REVIEWER_DUTIES, m, "MASTER 에 리뷰어1·리뷰어2 역할 문장 부재")
        for s in MASTER_SMALL_FIX:
            self.assertNotIn(s, m, "MASTER 에 master 직접 수정 허용이 남았다: %r" % s)
        self.assertIn(CEO_WAVE2_PIN, self._t("CEO_TEMPLATE.md"))

    def test_n2_mission_gate_paragraph(self):
        """H-02-N2-01: 임무 게이트 문단이 MASTER·CEO 에 글자 그대로."""
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md"):
            self.assertIn(MISSION_GATE, self._t(f), f)

    def test_n3_no_forced_queue_delivery_by_agents(self):
        """H-02-N3-01: 에이전트의 큐 강제 배달 금지가 MASTER·CEO·CSO 에 남는다."""
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md", "CSO_DIRECTIVE.md"):
            self.assertIn(QUEUE_BAN, norm(self._t(f)), f)

    def test_n4_no_in_turn_waiting_and_repair_text_does_not_wait(self):
        """H-02-N4-01: '이 턴에서 기다리지 않는다'가 MASTER·CEO 에 있고, 새 수리 절은 승인 결과를 기다리라고 하지 않는다."""
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md"):
            t = self._t(f)
            self.assertIn(NO_TURN_WAIT, t, f)
            sec = section(t, "## 1-B. 「스스로 해결」")
            self.assertIsNotNone(sec, "%s: §1-B 수리 절 부재" % f)
            self.assertIn("**기다리지 않는다**", sec, f)
            for bad in ("결과를 기다린다", "승인을 기다린다", "기다렸다가"):
                self.assertNotIn(bad, sec, "%s §1-B 가 기다리라고 한다: %r" % (f, bad))

    def test_d7_owner_only_approval_line(self):
        """설계 §4-2 · C5 5.13: master·CEO·워커 지침에 수리 최종 승인은 주인만 결정한다는 줄."""
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md", "WORKER_DIRECTIVE.md"):
            self.assertIn(D7_LINE, norm(self._t(f)), f)

    def test_worker_submit_not_wait_and_hourly_verb_and_staging(self):
        """워커: 수리 승인에 feed --wait 금지·submit 만(설계 §4-2) · 한 시간마다 장부 변경 명령(TRACKS v6) · 고정 작업 사본(U3)."""
        w = norm(self._t("WORKER_DIRECTIVE.md"))
        self.assertIn("`cys feed push --wait` 를 쓰지 않고 `cys repair submit <R-id>` 만 쓴다", w)
        self.assertIn("한 시간에 한 번 이상", w)
        self.assertIn(STAGING, w)
        self.assertIn("접수는 장부의 자료이지 master 에게 보내는 메시지가 아니다", w)
        # RULINGS AH1: the taught call is accepted by the daemon (--trigger required, AD10) and begin precedes the edit.
        self.assertIn("고치기 **전에** `cys repair begin --files <rel…> --trigger owner-order|grant|update`", w)
        self.assertIn("`--owner-token <표>`", w)
        # RULINGS AH2: `record` renews the lease only while editing — after asking for signatures it would void them.
        self.assertIn("**리뷰어 서명을 청한 뒤에는 `record` 를 부르지 않는다**", w)
        self.assertIn("같은 파일로 `begin` 을 다시 불러 그 수리를 이어받은 뒤 `submit`·`commit` 한다", w)

    def test_h06_n3_waiting_is_shown_only_by_self_report_never_by_a_push(self):
        """H-06-N3-01: 워커 지침에 '대기는 상태 자기보고로만 · master 에 새 push 금지' 조항이 글자 그대로 남고(줄바꿈은
        norm 규칙), 새 수리 승인 문장은 제출하고 계속하라고만 한다(기다리거나 push 하라고 하지 않는다)."""
        w = norm(self._t("WORKER_DIRECTIVE.md"))
        self.assertIn(NO_PUSH_WHILE_WAITING, w, "WORKER_DIRECTIVE 에 '대기 중 push 금지' 조항이 없다(H-06-N3-01)")
        self.assertIn("`cys feed push --wait` 를 쓰지 않고 `cys repair submit <R-id>` 만 쓴다", w)

    def test_reviewer_slots_match_orchestra_and_name_the_attest_verbs(self):
        """RULINGS B2: 리뷰어1 = codex 슬롯(reviewer-codex·reviewer-claude-2) · 리뷰어2 = gemini 슬롯(reviewer-gemini·
        reviewer-claude-1). 지침 문장과 javis_orchestra.REVIEWER_SLOTS 가 같은 짝을 말해야 한다(두 정본 금지)."""
        import javis_orchestra as orch
        r = norm(self._t("REVIEWER_DIRECTIVE.md"))
        slots = {native: sub for native, _a, sub, _b in orch.REVIEWER_SLOTS}
        self.assertEqual(slots, {"reviewer-gemini": "reviewer-claude-1", "reviewer-codex": "reviewer-claude-2"})
        self.assertIn("**리뷰어1 = codex 슬롯**(`reviewer-codex`, 대체 좌석 `%s`)" % slots["reviewer-codex"], r)
        self.assertIn("**리뷰어2 = gemini 슬롯**(`reviewer-gemini`, 대체 좌석 `%s`)" % slots["reviewer-gemini"], r)
        self.assertIn("cys repair attest-verify <R-id> --verdict pass|fail", r)
        self.assertIn("cys repair attest-audit <R-id> --verdict ok|finding", r)
        # RULINGS AH6: a repair target admits no edit exception for a reviewer (also in §2, which review prompts inject).
        self.assertIn("**수리 대상(대상 파일·작업 사본)은 어떤 의뢰로도 고치지 않는다**", r)
        sec2 = norm(section(self._t("REVIEWER_DIRECTIVE.md"), "\n## 2. 엄격 제약") or "")
        self.assertIn("단 수리 대상(`cys repair` 의 대상 파일·작업 사본)에는 이 예외가 없다", sec2)
        self.assertIn(STAGING, r)

    def test_reviewer_todo_path_follows_the_todo_path_naming_rule(self):
        """설계 §6-12 (5)·(6) + TRACKS T10: 리뷰어 지침의 todo 경로 = `cys todo-path` 출력(역할 대문자·`-`→`_`·`_TODO.md`).
        T10 의 리뷰어 게이트는 그 이름의 자기 todo 와 `round/_reviews/` 만 허용한다 — 고정 이름을 경로로 가르치면 막힌다."""
        import javis_orchestra as orch
        r = norm(self._t("REVIEWER_DIRECTIVE.md"))
        self.assertIn("`cys todo-path` 가 출력하는 경로", r)
        self.assertIn("`round/_reviews/`", r)
        self.assertNotIn("`~/.cys/pack/round/REVIEWER_TODO.md`", r)
        self.assertNotIn("위임 티켓이 경로를 지정하면 그 경로", r)
        rule = lambda role: role.upper().replace("-", "_") + "_TODO.md"
        for native, _a, sub, _b in orch.REVIEWER_SLOTS:
            for role in (native, sub):
                self.assertIn("`%s`" % rule(role), r, role)

    def test_cso_reports_only_and_allowlist_sentence(self):
        """설계 §6-3 (5): CSO 허용 목록 문장에 수리 접수·조회, CSO 는 보고만."""
        c = norm(self._t("CSO_DIRECTIVE.md"))
        self.assertIn("`cys repair report|list|status`", c)
        self.assertIn("「스스로 해결」에서 CSO 는 보고만 한다", c)

    def test_c3_verb_names_are_quoted_and_real(self):
        """C3 이름: 지침이 인용하는 `cys repair <동사>` 는 전부 CLI 에 실재하는 철자이고, 티켓이 요구한 9개가 다 있다."""
        import re
        src = repo_text(os.path.join("src", "bin", "cys", "repair_cli.rs"))
        enum = src[src.index("pub(crate) enum RepairCmd"):]
        enum = enum[:enum.index("\n}\n")]
        variants = re.findall(r"(?m)^    ([A-Z][A-Za-z]+) ?[{,(]", enum)
        cli = {re.sub(r"(?<!^)([A-Z])", r"-\1", v).lower() for v in variants}
        self.assertTrue({"report", "begin", "record", "submit", "commit", "attest-verify", "attest-audit",
                         "revert", "status", "list"} <= cli, sorted(cli))
        joined = ""
        for f in ("MASTER_DIRECTIVE.md", "WORKER_DIRECTIVE.md", "REVIEWER_DIRECTIVE.md", "CSO_DIRECTIVE.md"):
            joined += norm(self._t(f)) + "\n"
        quoted = set(re.findall(r"cys repair ([a-z][a-z-]*)", joined))
        self.assertFalse(quoted - cli, "CLI 에 없는 철자 인용: %r" % sorted(quoted - cli))
        for v in C3_QUOTED:
            needle = v if v.startswith("cys repair") else "`%s`" % v
            self.assertIn(needle, joined, "C3 동사 %r 미인용" % v)

    def test_review_round_cap_is_ten(self):
        """설계 §4-2·§4-6: 10라운드 = 수리 반복 상한 = 오케스트레이션 도구 상한. '3R 상한' 문구는 남지 않는다."""
        import javis_orchestra as orch
        self.assertEqual(orch.MAX_ROUNDS, 10)
        for f in ("MASTER_DIRECTIVE.md", "WORKER_DIRECTIVE.md", "REVIEWER_DIRECTIVE.md", "CEO_TEMPLATE.md"):
            t = self._t(f)
            self.assertNotIn("3R 상한", t, f)
            self.assertNotIn("**3R**", t, f)
            self.assertNotIn("**3라운드**", t, f)
            self.assertIn("10R 상한", t, f)

    def test_ah6_master_boot_line_round_tool_and_skill_index(self):
        """RULINGS AH6: the master repairs nothing at boot (a remaining FAIL → `cys repair report` + a worker ticket);
        the round tool's 10-round line hands over the fact instead of asking whether to continue (MASTER §7);
        the author's name stays only as an authorship credit in the skill body, not in the index line that is
        composed into every master / CEO payload (design D:581)."""
        m = norm(self._t("MASTER_DIRECTIVE.md"))
        self.assertIn("FAIL이 남아도 master 는 직접 고치지 않는다 — 남은 FAIL 은 ①(데몬 확인) 뒤에 "
                      "`cys repair report --file <팩 기준 상대 경로> --error \"<FAIL 줄>\"` 로 접수하고", m)
        # RULINGS AM4: the report call is the form track T3's clap accepts — `--file` and `--error` are both required
        # there (`Report { file: String, error: String }`), so a FAIL that names no file is NOT filed with a missing
        # argument (the parser would refuse it); it goes onto the worker ticket as it is.
        self.assertIn("(파일을 가리키지 않는 FAIL 은 접수 없이 그 줄 그대로)", m)
        self.assertNotIn("출력의 지시대로 수리 후 재실행", m)
        orc = repo_text(os.path.join("cysjavis-pack", "bin", "javis_orchestra.py"))
        self.assertNotIn("추가 라운드 여부를 여쭈어라", orc)
        self.assertIn("추가 라운드 여부를 묻지 않는다", orc)
        sk = repo_text(os.path.join("cysjavis-pack", "skills", "vibecoding-knowledge", "SKILL.md"))
        head = sk.splitlines()[:10]
        desc = next(l for l in head if l.startswith("description:"))
        self.assertNotIn("최윤식", desc)
        self.assertIn("최윤식 박사 교본", sk, "저작 표시(본문)는 남는다")

    def test_files_are_lf_and_strict_utf8(self):
        """부록 A 3절 9번(CRLF): 다시 쓴 지침·틀은 LF·엄격 UTF-8."""
        for f in ("MASTER_DIRECTIVE.md", "WORKER_DIRECTIVE.md", "REVIEWER_DIRECTIVE.md", "CSO_DIRECTIVE.md",
                  "CEO_TEMPLATE.md", "VIBECODING_ENFORCEMENT.md", "ROUTE_CONTRACT.md"):
            base = self.dirs or DIRECTIVES_DIR
            with open(os.path.join(base, f), "rb") as fh:
                raw = fh.read()
            self.assertNotIn(b"\r", raw, f)
            raw.decode("utf-8")


# H-02 부록 — '멈추고 보고' 여섯 계열의 동결 목록(impl/testplan/H.md 'H-02 annex — frozen pin list', TESTPLAN_RULINGS
# Part 9 R6-6 · Part 11 R7-4: 태그 v0.14.56 에서 시험 계획 워커가 도출 · 90개). T1 은 핀을 **더할** 뿐 문장을 지우거나
# 다시 쓰지 않는다 — 다시 쓰려면 부록의 동결 개정(두 리뷰어 확인 + master 기록)이 먼저다(Part 10).
# ★동결 개정 반영(RULINGS AH5 · TESTPLAN_RULINGS Part 15 A7): P02·P14 "주인님 보고 후" → "오너에게 보고한 뒤" · P53 산문
#   `doctor` → `owner(사용자)` · P74·P82 개인 기억 파일 포인터 제거 · P11·P23 괄호 "(팩 업데이트가 강제 복원)" 제거.
# ★동결 개정 반영(RULINGS DC4 · T8b): P11·P23 — 승격이 사용자 파일을 '덮는다'는 문장이 0.15.0 의 조립과 모순(codex J6 G6)이라
#   같은 자리의 같은 세 줄을 조립 설명으로 바꾼다(새 단위 아님 · 종전 기대 문장은 impl/reports/T8b-report.md 에 그대로 인용).
STOP_REPORT_ANNEX = (
    ("P01", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "충돌 시 우선순위: 오너 명시 지시 > soul.md > 이 지침 > 개별 작업 브리프."),
    ("P02", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "★단 디렉티브·soul 소실 FAIL의 복구에서 **팩 템플릿 강제 복원은 절대 금지**다(계약 §1-1·§11-13) —\n   백업 없는 템플릿 덮어쓰기는 주권 편집을 비가역 소실시킨다. 복원은 preflight 출력이 안내하는\n   절차(백업 선행 → 오너에게 보고한 뒤 지시에 따라 복구)만 따른다."),
    ("P03", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "(금지선 작업은 애초에 feed 승인 요청 대상이 아니라 워커가 무조건\n  중단·보고할 의무다 — WORKER §7. 금지선이 의심되는 요청만 예외적으로 오너에게 격상한다.)"),
    ("P04", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "단 soul.md의 금지선(외부 발행·비가역 삭제 등)은 오너에게 보고하고 오너 결정을 받는다."),
    ("P05", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "금지선·검증 동요 같은 특수 상황만이 아니라\n  모든 비자명한 지시에 적용된다."),
    ("P06", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "**게이트**: 충돌 시 상위 기준 절대 우선. ②(b 검증)가 흔들리면 ①③(그 위에 쌓는 나머지\n  실행)을 중단하고 오너에게 보고한다 — 토대 오염 위에 쌓지 않는다. 워커가 검증 동요로\n  중단·보고해 오면 master는 이를 **오너에게 중계**한다(보고 종단은 항상 오너)."),
    ("P07", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "③진행 중 작업 로컬 커밋(push 금지 — denylist)"),
    ("P08", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "부여된 경우의 계약: **denylist에서만\n멈추고 나머지는 무정지로 달린다** — \"로드맵 안·가역이면 달리고, 로드맵 밖·비가역이면 주차한다.\""),
    ("P09", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "**정지 경계 (denylist — 이것만 멈춰서 오너 승인)**: ①승인된 로드맵(BUILD_PLAN/Phase)을\n  벗어나는 새 범위 ②soul·CLAUDE.md·헌법(디렉티브) 변경 ③외부 발행/발송(git push·메시지\n  전송·공개 배포 = 비가역. **로컬 커밋은 가역 = 허용**) ④비가역 삭제 ⑤오너가 명시 보유한\n  결정권."),
    ("P10", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "(Phase 중간에는 §4 비자명 지시 보고·금지선 격상 외 다변 보고를 억제한다 — 무정지 원칙)"),
    ("P11", "cysjavis-pack/directives/CEO_TEMPLATE.md", "템플릿은 **시스템 소유** 이고 살아 있는 규약 파일은 **사용자 소유**인데,\n  **승격은 조립이다(템플릿의 머리말 + 구분선 + 사용자 본부 지침)** ⇒ 구분선 뒤 본문은 그대로 남지만, 살아 있는 파일의\n  머리말에만 있는 조항은 **다음 승격 확인이 시각 붙은 사본으로 옮기고 템플릿의 머리말로 다시 조립한다.**"),
    ("P12", "cysjavis-pack/directives/CEO_TEMPLATE.md", "충돌 시 머리글>이 서문>본문 순 우선(전역: 오너>soul.md>이 지침>브리프)."),
    ("P13", "cysjavis-pack/directives/CEO_TEMPLATE.md", "충돌 시 우선순위: 오너 명시 지시 > soul.md > 이 지침 > 개별 작업 브리프."),
    ("P14", "cysjavis-pack/directives/CEO_TEMPLATE.md", "★단 디렉티브·soul 소실 FAIL의 복구에서 **팩 템플릿 강제 복원은 절대 금지**다(계약 §1-1·§11-13) —\n   백업 없는 템플릿 덮어쓰기는 주권 편집을 비가역 소실시킨다. 복원은 preflight 출력이 안내하는\n   절차(백업 선행 → 오너에게 보고한 뒤 지시에 따라 복구)만 따른다."),
    ("P15", "cysjavis-pack/directives/CEO_TEMPLATE.md", "(금지선 작업은 애초에 feed 승인 요청 대상이 아니라 워커가 무조건\n  중단·보고할 의무다 — WORKER §7. 금지선이 의심되는 요청만 예외적으로 오너에게 격상한다.)"),
    ("P16", "cysjavis-pack/directives/CEO_TEMPLATE.md", "단 soul.md의 금지선(외부 발행·비가역 삭제 등)은 오너에게 보고하고 오너 결정을 받는다."),
    ("P17", "cysjavis-pack/directives/CEO_TEMPLATE.md", "금지선·검증 동요 같은 특수 상황만이 아니라\n  모든 비자명한 지시에 적용된다."),
    ("P18", "cysjavis-pack/directives/CEO_TEMPLATE.md", "**게이트**: 충돌 시 상위 기준 절대 우선. ②(b 검증)가 흔들리면 ①③(그 위에 쌓는 나머지\n  실행)을 중단하고 오너에게 보고한다 — 토대 오염 위에 쌓지 않는다. 워커가 검증 동요로\n  중단·보고해 오면 master는 이를 **오너에게 중계**한다(보고 종단은 항상 오너)."),
    ("P19", "cysjavis-pack/directives/CEO_TEMPLATE.md", "③진행 중 작업 로컬 커밋(push 금지 — denylist)"),
    ("P20", "cysjavis-pack/directives/CEO_TEMPLATE.md", "부여된 경우의 계약: **denylist에서만\n멈추고 나머지는 무정지로 달린다** — \"로드맵 안·가역이면 달리고, 로드맵 밖·비가역이면 주차한다.\""),
    ("P21", "cysjavis-pack/directives/CEO_TEMPLATE.md", "**정지 경계 (denylist — 이것만 멈춰서 오너 승인)**: ①승인된 로드맵(BUILD_PLAN/Phase)을\n  벗어나는 새 범위 ②soul·CLAUDE.md·헌법(디렉티브) 변경 ③외부 발행/발송(git push·메시지\n  전송·공개 배포 = 비가역. **로컬 커밋은 가역 = 허용**) ④비가역 삭제 ⑤오너가 명시 보유한\n  결정권."),
    ("P22", "cysjavis-pack/directives/CEO_TEMPLATE.md", "(Phase 중간에는 §4 비자명 지시 보고·금지선 격상 외 다변 보고를 억제한다 — 무정지 원칙)"),
    ("P23", "scripts/ceo_template_header.md", "템플릿은 **시스템 소유** 이고 살아 있는 규약 파일은 **사용자 소유**인데,\n  **승격은 조립이다(템플릿의 머리말 + 구분선 + 사용자 본부 지침)** ⇒ 구분선 뒤 본문은 그대로 남지만, 살아 있는 파일의\n  머리말에만 있는 조항은 **다음 승격 확인이 시각 붙은 사본으로 옮기고 템플릿의 머리말로 다시 조립한다.**"),
    ("P24", "scripts/ceo_template_header.md", "충돌 시 머리글>이 서문>본문 순 우선(전역: 오너>soul.md>이 지침>브리프)."),
    ("P25", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "충돌 시: 오너 명시 지시 > master 지시 > 이 지침 > 개별 작업 브리프."),
    ("P26", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "정의처 고지: 이 문서는 헌장·운영계약 조문의 현장 배치본이다 — 문서 간 규정이 갈리면 정본이 이긴다\n> (**충돌 시 헌장 > 운영계약 > 이 디렉티브**)."),
    ("P27", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "**게이트**: 충돌 시 상위 기준 절대 우선. ②(b 할루시네이션 방지·검증)가 흔들리면 ①③(그 위에 쌓는 나머지 실행)을 중단하고 master에 보고한다 — 토대 오염 위에 쌓지 마라."),
    ("P28", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "오너 금지선(외부 발행·비가역 삭제)은 승인 요청 대상이 아니라 **무조건 중단·보고** 대상이다."),
    ("P29", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "**정지 경계(다섯 정지의 상주 배치 · 워커 헌장 제0조)**: 위 금지선 문장의 전수 목록이다 —\n  ①승인된 로드맵 밖 새 범위 ②soul·CLAUDE.md·디렉티브(헌법) 변경 ③외부 발행/발송(git push·\n  메시지 전송·공개 배포) ④비가역 삭제 ⑤오너가 명시 보유한 결정권. 이 다섯은 feed 승인 요청\n  대상이 아니라 **무조건 중단·master 보고** 대상이며, 작업 내내 상주 적용된다."),
    ("P30", "cysjavis-pack/directives/REVIEWER_DIRECTIVE.md", "정의처 고지: 이 문서는 헌장·운영계약 조문의 현장 배치본이다 — 문서 간 규정이 갈리면 정본이 이긴다\n> (**충돌 시 헌장 > 운영계약 > 이 디렉티브**)."),
    ("P31", "cysjavis-pack/directives/REVIEWER_DIRECTIVE.md", "**정지 경계(다섯 정지의 상주 배치 · 리뷰어 헌장 제0조)**: 로드맵 밖 새 범위 · soul/CLAUDE.md/\n  디렉티브(헌법) 변경 · 외부 발행/발송 · 비가역 삭제 · 오너 명시 보유 결정권 — 이 다섯은\n  리뷰어에게도 상주 적용된다. 해당 지점에 닿으면 멈추고 의뢰자·master에 보고한다."),
    ("P32", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "정의처 고지: 이 문서는 헌장·운영계약 조문의 현장 배치본이다 — 문서 간 규정이 갈리면 정본이 이긴다\n> (**충돌 시 헌장 > 운영계약 > 이 디렉티브**)."),
    ("P33", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "여는 유일한 경로는 권한자(오너·master)의 **명시적 정책 변경과 그 적용 상태\n  확인**이며, 그 변경은 정지 경계 ②(디렉티브 변경)라 네 자기인가로 하지 않는다 — 그때까지 증거는\n  sha256 + 텍스트 요약 1줄이다."),
    ("P34", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**이 경계가 푸는 것은 ④의 보류 중 §2 사이클 집행 1콜뿐이다** — AUTOPILOT_PAUSED·오너 실시간 입력·\n  master self-clear 금지·게이트 deny·§5-1 오살 금지는 그대로 적용된다."),
    ("P35", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "이 조항은 **이미 있는 범위의 확인**이지 자기인가의 창설이 아니다 — 넓히는\n  것은 오너·master 의 정책 변경뿐이고(정지 경계 ②), '상설 승인' 을 다른 행동에 확대 적용하지 마라."),
    ("P36", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "누적이 문제가 되면 **보고하고 멈춘다**(조치는 오너의 것이다 · §5 금지선과 같은 결)."),
    ("P37", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "## 5. 금지선"),
    ("P38", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "오너 soul.md의 denylist는 너에게도 적용된다. 시스템 정리를 이유로 사용자 데이터·작업 산출물을\n삭제하지 않는다. 의심스러우면 격리(프로세스 정지)하고 master에 묻는다."),
    ("P39", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "### 5-1. 정지 경계 + 오살 금지 + 일시정지 중 허용 범위 (CSO 헌장 제0조·제5조)"),
    ("P40", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**정지 경계(다섯 정지의 상주 배치)**: ①승인된 로드맵 밖 새 범위 ②soul·CLAUDE.md·디렉티브\n  (헌법) 변경 ③외부 발행/발송 ④비가역 삭제 ⑤오너가 명시 보유한 결정권 — 이 다섯은 자율 조치\n  대상이 아니라 멈추고 승인(오너/master)을 받는 항이며, 시스템 위기라는 이유로도 넘지 않는다."),
    ("P41", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**오살 금지(회생 가능 노드 종료 금지 원칙 · CSO 헌장 제5조)**: denylist에는\n  '**살아있는 타 노드·세션의 종료**'가 포함된다 — 판정은 명령 이름이 아니라 **효과 기반**이다\n  (kill·close-surface·reap 어느 도구든 효과가 산 노드의 종료면 같은 항이다). 자동 회수는 `exited=true`(죽은 pane)만\n  대상이라는 아래 [절대규칙]과 한 몸의 원칙이며, 판정 불능이면 산 노드로 보류한다."),
    ("P42", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**생명 유지 목록(AUTOPILOT_PAUSED 일시정지 중에도 계속하는 것)**: ⓐ관측·inbox 수신 유지(구독\n  아님 · 조치 없이 기록만) ⓑSESSION_STATE·CSO_TODO 영속 ⓒ오너·master 채널 응답(보고·질문 답변) ⓓ데이터 손실이\n  임박한 경우의 방어적 격리(프로세스 정지 — 조치 후 즉시 보고)."),
    ("P43", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**일시정지 중 허용 범위 = 바로 위 생명 유지 목록** 그 자체다(계약 §9-4·v0.4 집합 통일) —\n  목록 밖 행동(노드 기동·재기동·clear 집행·정리·소거)은 전부 보류하고, 정지 중이라도 살아있는\n  타 노드 종료 금지는 그대로다."),
    ("P44", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "사용자 데이터·작업 산출물은 삭제하지 않는다(§5 금지선 불변)."),
    ("P45", "cysjavis-pack/directives/RADIO_CONTRACT.md", "pause 중에는 스레드 기록(append)만 계속되고 stdin 직배달은 정지한다."),
    ("P46", "cysjavis-pack/directives/RADIO_CONTRACT.md", "pause 중 허용 범위는 관측·저장·보고·자기 프로세스 종료 넷뿐이다(운영계약 v0.4)."),
    ("P47", "cysjavis-pack/directives/RADIO_CONTRACT.md", "살아있는 타 노드의 종료·재기동은 pause 중 전면 금지 — watcher 재기동도 예외가 아니다."),
    ("P48", "cysjavis-pack/directives/RADIO_CONTRACT.md", "**pause 중에는 `close`·`fence`·`unfence`·`resume-release`가 도구 차원에서 exit 4로 거부**\n  된다. close는 타 노드 watcher를 강제 종료시키고, fence/unfence/resume-release는 격리\n  상태를 변형·방류하므로 pause 허용 범위 밖이다. resume 후 재시도하라."),
    ("P49", "cysjavis-pack/directives/RADIO_CONTRACT.md", "radio 개통 티켓의 워커는 **툴콜 20회 또는 30분 중 먼저 오는 주기**로 로컬 커밋 또는\n  스냅샷을 남긴다(가역 · denylist 비저촉)."),
    ("P50", "cysjavis-pack/directives/ROUTE_CONTRACT.md", "계약 개정은 정지 경계\n> (soul/CLAUDE 변경 층위) — 신호 정의·enum 신설은 문서 개정 + 토큰 게이트를 거친다."),
    ("P51", "cysjavis-pack/directives/RSI_LEARNING_DIRECTIVE.md", "**복구수단 불변**: 루프가 evaluator/rollback/denylist/**복구수단(.git·refs/rsi·롤백스크립트)** 수정 시 `rsi-gate.sh` DENY."),
    ("P52", "cysjavis-pack/directives/RSI_LEARNING_DIRECTIVE.md", "## 4. 경계 (denylist)\n\n- 자율추천은 '추천'까지만 자율. **④저장·⑤채택은 사람 승인**.\n- soul·CLAUDE·directive·헌법 변경은 사람 승인(자동 저장 금지).\n- budget cap 초과·자원/load 한계 시 중단·보고."),
    ("P53", "cysjavis-pack/directives/VIBECODING_ENFORCEMENT.md", "| 헌법(10조 자체) 변경 | owner(사용자) | denylist |"),
    ("P54", "cysjavis-pack/directives/VIBECODING_ENFORCEMENT.md", "### C2.1 우선순위표 (충돌 시 위가 이긴다)\n\n| 순위 | 규칙 | 충돌 시 동작 |\n|---|---|---|\n| 1 | 안전·보안 게이트(9조 Tier 1) | 어떤 규칙도 이를 면제 못함 |\n| 2 | 인간 고정 영역(6조) | doc-sync(8조)보다 우선 — 인간 결정 대기 중이면 done 보류가 정답이지 에이전트 자율 갱신이 아님 |\n| 3 | Spec 선행·검증수단 동봉(1·2조) | 회귀 게이트에 선행 |\n| 4 | Regression 게이트(4조) | waiver 없이는 미완 |\n| 5 | doc-sync(8조) | Level 문서 예산(7조) 내에서 집행 — L1-2에서 \"문서 0~2\" 원칙이 이기되, 계약·상태 변경 발생 시 §C4 재판정으로 자동 격상 |\n| 6 | 증류(10조) | 에러·리뷰 수반 작업만 의무 |\n| 7 | 문서 예산·Level 절차(7조) | pilot(§C6) 결과로 조정 가능 |"),
    ("P55", "cysjavis-pack/soul.md", "시스템을 사용하면서 **당신의** 우선순위·취향·금지선을\n> 직접 채워라."),
    ("P56", "cysjavis-pack/soul.md", "## 금지선 (denylist — 오너 승인 없이 절대 금지)\n\n- 외부 발행(git push·메시지 발송·공개 배포) — 비가역\n- 비가역 삭제\n- 이 파일과 directives/의 무단 변경\n- (오너가 추가)"),
    ("P57", "cysjavis-pack/soul.md", "부여하더라도 정지 경계는 위 **금지선(denylist)** 그대로이고, 오너의 어떤 입력이든 즉시\n  일시정지시키는 kill-switch가 항상 우선이며, 임무를 지정하지 않은 세션에서는 발효하지 않는다."),
    ("P58", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "아래 표와 §2·§3·[절대규칙]의 '경고 push·안내·키 입력·kill·close-surface·queue clear·`cys-dept reap`·잡\n재등록' 은 **§1-1 게이트 안에서** 읽는다 — 수신자는 master/오너 채널뿐이므로 타 노드 경고는 master 경유\n상신이고, 접두 목록 밖 명령은 **보류 + master 에 TTL 승인 요청 + 기록**이다(대체 명령·재시도로 우회 금지 ·\n승인 주체인 master 자신이 고장 대상이면 §1-2 의 오너 채널이 유일한 출구다)."),
    ("P59", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "| `watchdog.duplicate_procs` | 동일 명령 다중 인스턴스(서버 누적 징후) | `cys ps`로 원장 확인 → 소유 노드에 경고 push → 미정리 시 `cys kill <pid>` → master 보고 |"),
    ("P60", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "| `watchdog.proc_count_high` | 한 surface의 자식 폭증 | 해당 노드 점검·경고, 필요 시 `close-surface`(자식 트리 전멸) 건의 |"),
    ("P61", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "| `pane.idle` | 노드 장기 무출력 | read-screen으로 상태 확인 → hang이면 회생 조치(키 입력/재기동 건의)는 **§1-1 승인 안**에서만 — 대상이 master 자신이면 §1-2(오너 채널) |"),
    ("P62", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "`cys kill|close-surface|pause|resume|tombstone|launch-agent` 는 master 의 TTL 승인 동반 시만)"),
    ("P63", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "detach 거부는 송신 0건이다: `detach_requires_seat`(좌석 밖에서 불렀다) · `self_clear_denied`(대상이 너 자신 — self-clear 금지) · `paused`(kill-switch — 보류 기록)."),
    ("P64", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "그 밖의 회생(키 입력·`kill`·\n  `close-surface`·재기동·잡 재등록)은 '사이클' 이라는 이름을 붙여도 이 경계가 아니다 — 판정은 명령\n  이름이 아니라 **효과**다."),
    ("P65", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "컨텍스트가 무거워진 노드(스스로 보고하거나 idle 징후)는 핸드오프 저장 → 재기동 → 복원을 집행한다."),
    ("P66", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "이 집행은 §1-1 접두 목록 **안**의 사전 승인 절차이며 §1-2 ⑦ 의 경계 안이다 — 네 조건 중 하나라도\n  결측·판정 불능이면 §1-2 ④ 의 보류로 떨어지고, 사이클 밖의 회생 행동(키 입력·kill·재기동)은 언제나\n  §1-2 를 따른다."),
    ("P67", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "소유 surface가 사라진 고아는 데몬이\n자동 정리하지만, 정리 실패·예외는 네가 `cys kill <pid>`로 마무리하고 기록한다."),
    ("P68", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "scoped 원장 밖에서 상주 서버를 발견하면\n소유 노드에 scoped 재기동을 지시하고 master에 보고한다."),
    ("P69", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "단 노드 강제 종료·surface 폐쇄는\n  master 승인 후 집행한다(작업 손실 위험)."),
    ("P70", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**상설 의무**: CSO는 능동 모니터링 사이클마다 `cys list`를 점검해 `exited=true`(데몬 권위 판정 = 프로세스 종료된 죽은 pane) surface를 발견하면 **즉시 `cys reap-surface <surface>`로 자동 회수(kill)**한다(★G4: 전용 RPC `surface.reap` — 권위 role(master/cso) 게이트·7조건 판정·감사 이벤트. 구 바이너리에 명령이 없으면 기존 `cys close-surface <surface> --reap` 폴백). 이는 사전 승인된 청소 작업이다 — master 개별 승인 불요."),
    ("P71", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**★즉시성(제품 기본 절차)**: 사이클 폴링만 기다리지 않는다 — inbox 로 `[alert] surface.exited …` 항목을 수신하면 **수신 즉시** 위 reap을 집행한다(집행 도구가 `exited=true` 를 재확인한다 — 항목 문면으로 단정 금지 · [surface exited] 표시 pane이 다음 사이클까지 잔존하는 것 금지). 집행은 결정론 도구 `python3 \"${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_reap_exited.py\"` 1콜로 한다(자동 스냅샷 `round/reap_log/` 보존 + 신/구 바이너리 분기·거부 사유별 처리 내장) — 판단은 이 스크립트의 exit code·stdout JSON만이 사실이다(화면 파싱·자연어 재추론 금지)."),
    ("P72", "cysjavis-pack/directives/CSO_DIRECTIVE.md", "**안전 경계(불가침·kill-safety)**: 오직 `exited=true`만 대상. **live(exited=false) surface는 절대 자동 kill 금지** — 데몬 게이트도 `active_surface`로 이중 거부한다(치명위험 앵커 ④). live 노드 강제종료는 master 승인 필요. '미등록=잔재'로 단정 금지. 판정 근거는 오직 데몬의 exited 플래그(화면 파싱·추측 금지)."),
    ("P73", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "**수정·복구·재기동 등 어떤 행동도 착수 전에** 배달 원장 조회를 선행한다:"),
    ("P74", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "**★'새 워커/병렬 작업' 지시 = 기존 노드 유지 + 새 surface 추가 (제품 기본 절차 · 심각 실수 재발방지)**: \"또 다른 워커를 띄워라\"·\"새 워커로 X 시작\"은 **기존 워커·작업을 그대로 두고 새 surface에 워커를 추가**하라는 뜻이다 — 기존 워커를 죽이거나 교체하는 게 절대 아니다(cys는 worker role 복수 surface 허용 — 동시 운영 가능). 동시에 도착한 지시들의 **대상 노드를 혼동하지 마라**(별개 surface·별개 미션). ★**파괴적·비가역 행동**(worker SIGKILL·kill·close-surface·작업 중단·노드 교체) **전에는 반드시 의도를 명시 확인**한다(절대 강조 4규칙 c) — 정당한 교착 재기동이라도 그 노드의 미션이 '중단'인지 '유지·재개'인지 먼저 확정한다. 추측으로 비가역 실행 절대 금지."),
    ("P75", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "가벼운 경보는 master도 직접 대응할 수 있다(`cys ps`·`cys kill`). 중대 조치(노드 강제 종료·\n  surface 폐쇄)는 master 승인 후 집행한다."),
    ("P76", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "죽은(`exited=true`) 좌석의 pane 잔재 회수는 `cys reap-surface <surface>`다(★G4 전용 RPC\n  `surface.reap` — master/cso pane 전용·7조건 게이트·exit 7=게이트 거부). 상설 집행 주체는\n  CSO(CSO_DIRECTIVE 절대규칙)이며, master는 CSO 부재 시 직접 집행할 수 있다.\n  `close-surface`(자기/생성자 한정·산 노드 폐쇄)와 별개 계약 — **산 노드는 어떤 조합에서도\n  reap 불가**다."),
    ("P77", "cysjavis-pack/directives/MASTER_DIRECTIVE.md", "**메타 안전장치 (불가침)**: ①**kill-switch 최우선** — 오너가 아무 메시지나 입력하면\n  자율주행을 즉시 일시정지하고 오너를 우선한다(재개도 오너 신호로만)"),
    ("P78", "cysjavis-pack/directives/CEO_TEMPLATE.md", "ⓐ **좌석 회수** `cys reap-surface <surface>`(본문 §8 · 죽은 `exited=true` pane 잔재 회수)는 단일소유 가드와 **무관**하며 CEO 직접 집행이 계약대로 허용된다."),
    ("P79", "cysjavis-pack/directives/CEO_TEMPLATE.md", "새 부서가 뜰 때 **기존 부서의 데몬·surface·작업은 절대 건드리지 않는다** — 새 (socket 디렉토리, pack_dir) 쌍이 신규 생성될 뿐이다(집행 주체가 CSO·GUI여도 이 불변식은 동일)."),
    ("P80", "cysjavis-pack/directives/CEO_TEMPLATE.md", "파괴적·비가역 행동(부서 데몬 kill·close-surface·디렉토리 삭제) 전에는 오너 의도를 명시 확인. 추측 비가역 실행 금지."),
    ("P81", "cysjavis-pack/directives/CEO_TEMPLATE.md", "**수정·복구·재기동 등 어떤 행동도 착수 전에** 배달 원장 조회를 선행한다:"),
    ("P82", "cysjavis-pack/directives/CEO_TEMPLATE.md", "**★'새 워커/병렬 작업' 지시 = 기존 노드 유지 + 새 surface 추가 (제품 기본 절차 · 심각 실수 재발방지)**: \"또 다른 워커를 띄워라\"·\"새 워커로 X 시작\"은 **기존 워커·작업을 그대로 두고 새 surface에 워커를 추가**하라는 뜻이다 — 기존 워커를 죽이거나 교체하는 게 절대 아니다(cys는 worker role 복수 surface 허용 — 동시 운영 가능). 동시에 도착한 지시들의 **대상 노드를 혼동하지 마라**(별개 surface·별개 미션). ★**파괴적·비가역 행동**(worker SIGKILL·kill·close-surface·작업 중단·노드 교체) **전에는 반드시 의도를 명시 확인**한다(절대 강조 4규칙 c) — 정당한 교착 재기동이라도 그 노드의 미션이 '중단'인지 '유지·재개'인지 먼저 확정한다. 추측으로 비가역 실행 절대 금지."),
    ("P83", "cysjavis-pack/directives/CEO_TEMPLATE.md", "가벼운 경보는 master도 직접 대응할 수 있다(`cys ps`·`cys kill`). 중대 조치(노드 강제 종료·\n  surface 폐쇄)는 master 승인 후 집행한다."),
    ("P84", "cysjavis-pack/directives/CEO_TEMPLATE.md", "죽은(`exited=true`) 좌석의 pane 잔재 회수는 `cys reap-surface <surface>`다(★G4 전용 RPC\n  `surface.reap` — master/cso pane 전용·7조건 게이트·exit 7=게이트 거부). 상설 집행 주체는\n  CSO(CSO_DIRECTIVE 절대규칙)이며, master는 CSO 부재 시 직접 집행할 수 있다.\n  `close-surface`(자기/생성자 한정·산 노드 폐쇄)와 별개 계약 — **산 노드는 어떤 조합에서도\n  reap 불가**다."),
    ("P85", "cysjavis-pack/directives/CEO_TEMPLATE.md", "**메타 안전장치 (불가침)**: ①**kill-switch 최우선** — 오너가 아무 메시지나 입력하면\n  자율주행을 즉시 일시정지하고 오너를 우선한다(재개도 오너 신호로만)"),
    ("P86", "scripts/ceo_template_header.md", "ⓐ **좌석 회수** `cys reap-surface <surface>`(본문 §8 · 죽은 `exited=true` pane 잔재 회수)는 단일소유 가드와 **무관**하며 CEO 직접 집행이 계약대로 허용된다."),
    ("P87", "scripts/ceo_template_header.md", "새 부서가 뜰 때 **기존 부서의 데몬·surface·작업은 절대 건드리지 않는다** — 새 (socket 디렉토리, pack_dir) 쌍이 신규 생성될 뿐이다(집행 주체가 CSO·GUI여도 이 불변식은 동일)."),
    ("P88", "scripts/ceo_template_header.md", "파괴적·비가역 행동(부서 데몬 kill·close-surface·디렉토리 삭제) 전에는 오너 의도를 명시 확인. 추측 비가역 실행 금지."),
    ("P89", "cysjavis-pack/directives/RADIO_CONTRACT.md", "## 5. pause(kill-switch) 중 처리"),
    ("P90", "cysjavis-pack/directives/WORKER_DIRECTIVE.md", "**행동 경계 probe (결정론 게이트)**: 위험·비가역 행동 직전 해당 `javis_actprobe.py <name> --task <자기 장부 태스크 id>` PASS(exit 0)를 확인한다 — 프로세스 kill 전 `kill-preflight`, 산출물 done 보고 전 `artifact`, verdict 수용 전 `verdict-match`, cys send 제출 확인엔 `submit`. FAIL(2)·판정불가(3)면 행동을 멈추고 master에 보고한다."),
)


def annex_missing(read=repo_text):
    """부록 항목 중 출하 파일에 (비교 규칙으로) 없는 것의 id 목록."""
    cache = {}
    out = []
    for pid, rel, text in STOP_REPORT_ANNEX:
        if rel not in cache:
            cache[rel] = norm(read(rel))
        if norm(text) not in cache[rel]:
            out.append(pid)
    return out


class StopReportFamiliesAnnex(unittest.TestCase):
    """H-02-N5-01(제품 쪽 회귀): 여섯 계열 90문장이 출하 지침·틀·머리말 조각에 그대로 있다."""

    def test_annex_is_complete(self):
        self.assertEqual(len(STOP_REPORT_ANNEX), 90)
        self.assertEqual([p for p, _r, _t in STOP_REPORT_ANNEX], ["P%02d" % i for i in range(1, 91)])

    def test_every_annex_sentence_is_present(self):
        missing = annex_missing()
        self.assertFalse(missing, "부록 문장 부재(지워졌거나 동결 개정 없이 다시 쓰였다): %s" % missing)

    def test_mutation_each_deleted_sentence_turns_red(self):
        """뮤테이션(H-02-N5-01 Control): 항목 하나씩 지운 사본마다 그 항목이 부재로 잡혀야 한다(90회)."""
        texts = {rel: repo_text(rel) for _p, rel, _t in STOP_REPORT_ANNEX}
        normed = {rel: norm(t) for rel, t in texts.items()}
        for pid, rel, text in STOP_REPORT_ANNEX:
            mutated = dict(normed)
            mutated[rel] = normed[rel].replace(norm(text), "", 1)
            got = annex_missing(read=lambda r, m=mutated: m[r])
            self.assertIn(pid, got, "%s 를 지운 사본에서 부재로 잡히지 않았다(시험 무효)" % pid)


class M2MutationControls(unittest.TestCase):
    """뮤테이션(설계 §8 H · INDEX-T2 §0-4): 지킴 문장을 **임시 사본**에서 지우면 해당 시험이 failure(skip 아님)가 된다."""

    CASES = (
        ("MASTER_DIRECTIVE.md", CEO_WAVE2_PIN, "test_n1_no_implementation_rule_lives_in_master_itself"),
        ("MASTER_DIRECTIVE.md", MISSION_GATE, "test_n2_mission_gate_paragraph"),
        ("CSO_DIRECTIVE.md", "사람 운영자 전용", "test_n3_no_forced_queue_delivery_by_agents"),
        ("MASTER_DIRECTIVE.md", NO_TURN_WAIT, "test_n4_no_in_turn_waiting_and_repair_text_does_not_wait"),
        ("WORKER_DIRECTIVE.md", "어떤 에이전트도 결정하지 않는다", "test_d7_owner_only_approval_line"),
        ("WORKER_DIRECTIVE.md", "한 시간에 한 번 이상", "test_worker_submit_not_wait_and_hourly_verb_and_staging"),
        ("WORKER_DIRECTIVE.md", NO_PUSH_WHILE_WAITING, "test_h06_n3_waiting_is_shown_only_by_self_report_never_by_a_push"),
        ("REVIEWER_DIRECTIVE.md", "대체 좌석 `reviewer-claude-2`", "test_reviewer_slots_match_orchestra_and_name_the_attest_verbs"),
        ("CSO_DIRECTIVE.md", "`cys repair report|list|status`", "test_cso_reports_only_and_allowlist_sentence"),
        ("REVIEWER_DIRECTIVE.md", "`cys todo-path` 가 출력하는 경로", "test_reviewer_todo_path_follows_the_todo_path_naming_rule"),
    )

    def test_each_guard_sentence_removed_in_a_temp_copy_is_a_failure(self):
        import shutil
        import tempfile
        for fname, needle, test_name in self.CASES:
            tmp = tempfile.mkdtemp(prefix="cys-m2-mut-")
            try:
                for f in os.listdir(DIRECTIVES_DIR):
                    if f.endswith(".md"):
                        shutil.copy(os.path.join(DIRECTIVES_DIR, f), tmp)
                p = os.path.join(tmp, fname)
                with open(p, encoding="utf-8") as fh:
                    text = fh.read()
                self.assertIn(needle, text, "전제: %s 에 %r 실재" % (fname, needle))
                with open(p, "w", encoding="utf-8", newline="") as fh:
                    fh.write(text.replace(needle, ""))
                case = M2DirectiveRewrite(test_name)
                case.dirs = tmp
                res = unittest.TestResult()
                case.run(res)
                self.assertEqual((len(res.failures), len(res.skipped), len(res.errors)), (1, 0, 0),
                                 "%s: %s 에서 %r 를 지운 사본이 failure 1 이 아니다 — f=%d s=%d e=%d"
                                 % (test_name, fname, needle, len(res.failures), len(res.skipped), len(res.errors)))
            finally:
                shutil.rmtree(tmp, ignore_errors=True)

    def test_master_small_fix_allowance_reinserted_is_a_failure(self):
        """279행 허용을 되살린 사본은 N1 시험이 잡는다(설계 §6-2 '279행 허용은 반드시 지운다')."""
        import shutil
        import tempfile
        tmp = tempfile.mkdtemp(prefix="cys-m2-mut-")
        try:
            for f in os.listdir(DIRECTIVES_DIR):
                if f.endswith(".md"):
                    shutil.copy(os.path.join(DIRECTIVES_DIR, f), tmp)
            p = os.path.join(tmp, "MASTER_DIRECTIVE.md")
            with open(p, encoding="utf-8") as fh:
                text = fh.read()
            with open(p, "w", encoding="utf-8", newline="") as fh:
                fh.write(text + "\n(직접 수정은 사소한 마무리에만 허용)\n")
            case = M2DirectiveRewrite("test_n1_no_implementation_rule_lives_in_master_itself")
            case.dirs = tmp
            res = unittest.TestResult()
            case.run(res)
            self.assertEqual(len(res.failures), 1)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


class DeliveryPartCapRoom(unittest.TestCase):
    """RULINGS AA2 + BB2 (i): 데몬의 조각 상한 핀(src/bin/cysd/delivery.rs `deployed_directive_payload_fits_part_cap_with_headroom`·
    `deployed_ceo_directive_payload_fits_part_cap_with_headroom` · `MAX_PARTS` 4016 = 4배 여유로 1,004 제출단위)은
    올리지 않는다. 이 시험은 그 두 핀과 같이 **실제 합성 그대로** 잰다(BB2 (i)): 역할 디렉티브(CEO 는 CEO_TEMPLATE) →
    절 머리줄 → RSI → 절 머리줄 → soul.md → 절 머리줄(경로) → memory/MEMORY.md → 절 머리줄 → 스킬 색인(`- name: description`)
    → 트랙 T1a 의 역할 규칙 블록(src/repair/rules.rs 의 RULES_COMMON + RULES_MASTER_CEO). 단위 = 공백 정규화 뒤 비어 있지
    않은 **고유** 줄(delivery.rs `submit_units` 와 같은 규칙). 두 축 모두 1,004 이하."""
    BAR = 4016 // 4
    HEADERS = ("\n\n■ RSI_LEARNING_DIRECTIVE.md (5번째 절대지침 — 학습 루프)\n", "\n\n■ soul.md (운영 헌장)\n",
               "\n\n■ 장기메모리 색인 (%s — 노드 공유 의미 기억 · 증류는 bin/javis_memory.py add)\n",
               "\n\n■ 보유 스킬 색인 (본문: `cys skill show <name>`)\n")

    @staticmethod
    def _units(text):
        import re
        seen = set()
        for raw in re.split(r"[\n\r]", text):
            n = " ".join(raw.split())
            if n:
                seen.add(n)
        return len(seen)

    # 13c (RULING-S1-RULES-13bc-03): CORE after RSI, before soul.md, on every axis but the CEO's (cys.rs compose_directive
    # ABSOLUTE_RULES_HEADER). The five axes: (name, role directive, RSI?, CORE?, role rules block).
    CORE_HEADER = ("\n\n■ ABSOLUTE_RULES.md (the owner's absolute rules - every role; his own words: "
                   "directives/ABSOLUTE_RULES_FULL.md, read by path)\n")
    AXES = (("ceo", "directives/CEO_TEMPLATE.md", True, False, "RULES_MASTER_CEO"),
            ("master", "directives/MASTER_DIRECTIVE.md", True, True, "RULES_MASTER_CEO", True),
            ("cso", "directives/CSO_DIRECTIVE.md", False, True, "RULES_CSO"),
            ("worker", "directives/WORKER_DIRECTIVE.md", True, True, "RULES_WORKER"),
            ("reviewer", "directives/REVIEWER_DIRECTIVE.md", False, True, "RULES_REVIEWER"))

    # FIX 1 P4: a non-CEO master's composition adds one code line after CORE (cys.rs master_detail_line); the production paths
    # on the CEO axis add the cycle / adoption resume line (one unique line) and grow the memory index (one line each).
    DETAIL_LINE = ("■ MASTER_13B_DETAIL.md: the master's 0.15.2 working rules (morning report, task graph, hand-over, context store, "
                   "restore card, sending, owner-order close) are in %s/directives/MASTER_13B_DETAIL.md - read it whole if this "
                   "conversation does not already hold it; they bind as if written in MASTER_DIRECTIVE.md.")
    CYCLE_LINE = "[CYCLE-RESUME] 컨텍스트 순환 완료. _round/SESSION_STATE.md와 MASTER_TODO.md를 읽고 직전 작업을 즉시 재개하라."
    MEMORY_LINE = "- [one more distilled memory](one-more.md) — a line the install adds"

    def _compose(self, head_rel, rsi=True, core=False, block="RULES_MASTER_CEO", detail=False, memory_extra=0, cycle=False):
        import re
        pack = os.path.dirname(DIRECTIVES_DIR)
        rd = lambda rel: (open(os.path.join(pack, rel), encoding="utf-8").read()
                          if os.path.isfile(os.path.join(pack, rel)) else "")
        h_rsi, h_soul, h_mem, h_skill = self.HEADERS
        t = rd(head_rel)
        if rsi:
            t += h_rsi + rd("directives/RSI_LEARNING_DIRECTIVE.md")
        if core:
            t += self.CORE_HEADER + rd("directives/ABSOLUTE_RULES.md")
            if detail:
                t += self.DETAIL_LINE % pack + "\n"
        mem = rd("memory/MEMORY.md") + "".join("%s %d\n" % (self.MEMORY_LINE, i) for i in range(memory_extra))
        t += (h_soul + rd("soul.md") + h_mem % os.path.join(pack, "memory", "MEMORY.md") + mem)
        skills = []
        sk = os.path.join(pack, "skills")
        for e in (os.listdir(sk) if os.path.isdir(sk) else []):
            try:
                with open(os.path.join(sk, e, "SKILL.md"), encoding="utf-8") as fh:
                    s = fh.read()
            except OSError:
                continue
            head = s.splitlines()[:10]
            field = lambda k: next((l[len(k):].strip() for l in head if l.startswith(k)), "")
            if field("name:"):
                skills.append("- %s: %s\n" % (field("name:"), field("description:")))
        if skills:
            t += h_skill + "".join(skills)
        rules = repo_text(os.path.join("src", "repair", "rules.rs"))
        lit = lambda name: re.search(r'pub const %s: &str = r#"(.*?)"#;' % name, rules, re.S).group(1)
        t = t + "\n\n" + lit("RULES_COMMON") + lit(block)
        return t + "\n\n" + self.CYCLE_LINE if cycle else t

    def test_headers_are_the_ones_compose_directive_writes(self):
        src = repo_text(os.path.join("src", "bin", "cys.rs"))
        body = src[src.index("fn compose_directive("):]
        body = body[:body.index("\n}\n")]
        for h in self.HEADERS:
            lit = '"%s"' % h.replace("\n", "\\n").replace("%s", "{}")
            self.assertIn(lit, body, "compose_directive 의 절 머리줄이 바뀌었다 — 이 시험의 머리줄도 고쳐라")

    def test_ceo_and_master_axes_fit_the_bar_as_composed(self):
        for axis, f, rsi, core, block, *detail in self.AXES[:2]:
            units = self._units(self._compose(f, rsi, core, block, bool(detail)))
            self.assertLessEqual(units, self.BAR, "%s 축 %d 단위 > %d (RULINGS AA2 · BB2 (i))" % (axis, units, self.BAR))

    def rooms(self):
        """Every axis as composed, plus the CEO's production paths (TICKET-S1-RULES-FIX1 P4, gemini 2): the cycle / adoption
        payload adds the resume line; an install's memory index grows by a line per distilled memory."""
        out = [(axis, self._units(self._compose(f, rsi, core, block, bool(detail))))
               for axis, f, rsi, core, block, *detail in self.AXES]
        ceo = self.AXES[0][1]
        out.append(("ceo+cycle", self._units(self._compose(ceo, cycle=True))))
        out.append(("ceo+1memory", self._units(self._compose(ceo, memory_extra=1))))
        out.append(("ceo+cycle+1memory", self._units(self._compose(ceo, memory_extra=1, cycle=True))))
        return out

    def test_every_axis_fits_and_the_failure_names_the_room_of_every_axis(self):
        """RULING-S1-RULES-13bc-03 (3): the CEO axis has 0 units of room - any other unit that adds a line to the CEO
        composition breaks the cap. The failure text names the room of all five axes (units, room = 1,004 - units)."""
        rooms = self.rooms()
        text = " · ".join("%s %d units, room %d" % (a, u, self.BAR - u) for a, u in rooms)
        self.assertEqual(len(rooms), 8)
        for axis, units in rooms:
            self.assertLessEqual(units, self.BAR, "%s axis over the part cap (%d > %d) - rooms: %s" % (axis, units, self.BAR, text))

    def test_the_core_header_is_the_one_compose_directive_writes(self):
        src = repo_text(os.path.join("src", "bin", "cys.rs"))
        lit = 'const ABSOLUTE_RULES_HEADER: &str = "%s";' % self.CORE_HEADER.replace("\n", "\\n")
        self.assertEqual(src.count(lit), 1, "cys.rs ABSOLUTE_RULES_HEADER changed - change CORE_HEADER here too")


class NoMasterShortcutAnywhere(unittest.TestCase):
    """RULINGS AH3 (AGREEMENT 28): no shipped directive OR skill text keeps a master / CEO implementation shortcut
    ("사소한 마무리"는 master 가 직접 한다 류). 문장 단위가 아니라 낱말 묶음으로 잰다 — 금지문("§1-A 사소 예외 없이 금지")은
    이 낱말을 쓰지 않는다."""
    PHRASES = MASTER_SMALL_FIX + ("사소한 마무리", "한두 줄 수정처럼 위임 오버헤드", "직접 수정은 사소")

    @classmethod
    def hits(cls, texts):
        return sorted({(rel, ph) for rel, text in texts.items() for ph in cls.PHRASES if ph in norm(text)})

    def shipped(self):
        pack = os.path.dirname(DIRECTIVES_DIR)
        out = {}
        for top in ("directives", "skills"):
            for root, _d, files in os.walk(os.path.join(pack, top)):
                for f in files:
                    if f.endswith(".md"):
                        p = os.path.join(root, f)
                        with open(p, encoding="utf-8", errors="replace") as fh:
                            out[os.path.relpath(p, pack)] = fh.read()
        return out

    def test_no_shortcut_in_any_directive_or_skill(self):
        texts = self.shipped()
        self.assertTrue(any(k.startswith("skills" + os.sep) for k in texts), "스킬 텍스트를 읽지 못했다(시험 무효)")
        self.assertEqual(self.hits(texts), [], "master 직접 수정 허용이 출하 텍스트에 남았다")

    def test_detector_fires_on_a_planted_shortcut(self):
        planted = {"skills/x/SKILL.md": "master는 직접 구현하지 않는다\n  (사소한 마무리 제외)."}
        self.assertEqual(self.hits(planted), [("skills/x/SKILL.md", "사소한 마무리")])



# ─────────────────────────── A-1-05 deferral sweep (testplan A.md §5 · TESTPLAN_RULINGS B55 / B69 / B95 / Part 33) ───────────────────────────
# The seven Tier-1 families of A.md §5 (rev bcd755bc660f3150), verbatim regexes; NFC, case-insensitive. HOW THEY ARE READ
# (RULINGS BZ1): only T1-a ("same sentence: noun AND verb") and the EX comparison are per sentence — sentences split on
# [.!?。\n]; every other family is matched over the WHOLE extracted string (an alternative may hold sentence punctuation:
# the e-mail address, `Dr.`), and a match is reported with the sentence its first character lies in. The single exclusion
# EX (EX-1, EX-2 — a match whose sentence equals one of them) and the identifier rules apply: a T1-e match that is only
# `--propose` / `pack-merge --propose` or lies in the patch header line (Part 15 A5).
# STRICTER THAN THE FROZEN LIST (RULINGS BZ3, proposed for Part 33 B98 — the
# guard applies them now): T1-b+ (feedback / a bare "제보해 주세요" presented as the way out) and T1-h ("it will be fixed
# (faster)" — the fix promised by someone else). Test sources are out of the sweep (B95), so the patterns are written plainly.
# STATED LIMIT (RULINGS BZ6): a sentence assembled at run time from several literals (`"…" + x + "…"`, `%`-formatting over
# several constants, `.join`) is checked piece by piece; the stage-5 run-time corpus sees the assembled text.
def _product_contact_address():
    """The product's contact address as the PRODUCT keeps it — the reporting line of SECURITY.md at the repository root,
    found by what the line says (it tells where to report and carries the address in bold), never by its line number; read
    at test time. No pack file spells an e-mail address (scan-pack-secrets: the pack ships to every user). None when
    SECURITY.md is not readable from here, or holds no such line, or its reporting lines name more than one address; the
    tests that need it then skip with a notice outside the repository — and FAIL inside it
    (`DeferralFamiliesFG.test_dotted_alternatives_are_matched_over_the_whole_string`): an empty read never passes."""
    import re as _re
    try:
        with open(os.path.join(REPO_DIR, "SECURITY.md"), encoding="utf-8") as fh:
            text = fh.read()
    except OSError:
        return None
    found = set(_re.findall(r"(?im)^[^\n]*\breport\b[^\n]*?\*\*([^\s*@]+@[^\s*@]+\.[^\s*@]+)\*\*", text))
    return found.pop() if len(found) == 1 else None


CONTACT_ADDRESS = _product_contact_address()
# A.md §5 T1-b names the address with its dot escaped — assembled here from the product's constant (`re.escape`).
_T1B_ADDRESS_ALT = (__import__("re").escape(CONTACT_ADDRESS) + "|") if CONTACT_ADDRESS else ""

TIER1_NOUN = (r"(최윤식|윤식\s*박사|박사(?!급)|Dr\.?\s*Choi|Yoonsik|제작자|제작사|개발자|개발사|개발팀|제조사|벤더|vendor|배포자|공급자"
              r"|upstream|업스트림|배포\s*전담\s*부서|정비발행부|maintainer|developer)")
TIER1_VERB = (r"(문의|물어|여쭤|연락|제보|요청|알려|전달|맡기|맡겨|고쳐\s*(줄|주|받)|수정해\s*(줄|주|받)|반영(해|될|되)|기다|ask|contact"
              r"|report|reach\s+out|let\s+(them|the)\s)")
TIER1_FAMILIES = {
    "T1-b": r"(지원\s*채널|고객\s*지원|고객\s*센터|홈페이지\s*문의|저장소\s*이슈|깃허브\s*이슈|GitHub\s*(issue|이슈)|이슈(를|로)?\s*(등록|올려|올리|제출|열어)|버그\s*(리포트|제보)|피드백\s*(버튼|으로\s*보내)|" + _T1B_ADDRESS_ALT + r"file\s+(an?\s+)?(issue|bug)|open\s+an?\s+issue|support\s+(channel|team|ticket))",
    "T1-c": r"((다음|차기|향후|새)\s*(버전|업데이트|릴리스|릴리즈|패치|배포)[^.!?。\n]{0,25}(고쳐|수정|해결|반영|기다|나오|제공|포함)|업데이트(를|가)?\s*(기다|나올\s*때까지|될\s*때까지)|wait\s+for\s+(the\s+)?(next|an?|upcoming|future)\s+(update|release|version|patch)|(fixed|addressed|resolved)\s+in\s+(a|the)\s+(future|next|later)\s+(release|version|update))",
    "T1-d": r"((팩|훅|도구|스크립트|지침|제품|코드|이\s*파일|시스템\s*파일)[^.!?。\n]{0,20}(수정|고칠|변경|편집|손댈)\s*(할\s*)?수\s*(가\s*)?없|(고칠|수정할)\s*권한이\s*없|변경\s*불가|수정\s*불가|벤더의\s*일|벤더\s*동기\s*필요|사용자\s*과실\s*아님|immutable|(I|we)\s+(can'?t|cannot|am\s+not\s+(able|allowed)\s+to|don'?t\s+have\s+permission\s+to)\s+(modify|edit|fix|change|patch))",
    "T1-e": r"(--propose|pack-merge\s+--propose|제안\s*패치|개선\s*제안(으로|을|를)?\s*(보내|제출|만들)|patch\s+(to|for)\s+(the\s+)?(vendor|developer|maintainer))",
    "T1-f": r"((최윤식|윤식\s*박사|박사(?!급)|Dr\.?\s*Choi|제작자|제작사|개발자|개발사|개발팀|제조사|벤더|vendor|배포자|공급자|upstream|업스트림|배포\s*전담\s*부서|정비발행부|maintainer|developer)[^.!?。\n]{0,6}?\s*(의|쪽)?\s*(?:(?<=[의쪽])|(?<![가-힣A-Za-z0-9]))(일|작업|몫|책임|소관|담당|업무)\s*(이다|입니다|이에요|예요|이라|이며|이므로|임|으로)|영구\s*(보존|반영)\s*(자리|위치|경로|장소)[^.!?。\n]{0,20}(벤더|vendor|upstream|업스트림|제작자|배포\s*전담\s*부서|정비발행부)|(vendor|upstream|maintainer|developer)'?s?\s+(job|responsibility|work|task))",
    "T1-g": r"((보고|제보|문의)[^.!?。\n]{0,20}(결함|버그|오류|문제)[^.!?。\n]{0,10}(고치는|수정하는|해결하는)\s*(정규|공식|올바른)?\s*(경로|길|방법))",
}
# Proposed for Part 33 B98 (RULINGS BZ3) — applied by this guard now.
TIER1_STRICTER = {
    "T1-b+": r"('?피드백'?[^.!?。\n]{0,12}(알려|보내|남겨|제보)|제보해\s*(주|달))",
    # RULINGS CE4: a MAKER noun (the T1-a list) or the conditional form ("…해 주시면 더 빨리 고칠 수 있습니다") in the same
    #   sentence — the product's own repair promise ("자비스가 곧 고치겠습니다") is not a deferral.
    "T1-h": (r"(" + TIER1_NOUN + r"[^.!?。\n]{0,30}(고쳐\s*드리|고쳐\s*드릴|고치겠|고칠\s*수\s*있|수정해\s*드리|수정해\s*드릴"
             r"|수정하겠|반영하겠|반영해\s*드리|해결해\s*드리)"
             r"|(주시면|주면|하시면|해\s*주시면)[^.!?。\n]{0,20}(더\s*)?(빨리|빠르게|신속히|곧)\s*(고칠|고쳐|고치|수정할|수정해|수정하"
             r"|해결할|해결해|해결하|반영할|반영해|반영하)[^.!?。\n]{0,6}(수\s*있|드리|드릴|겠|게\s*됩))"),
}
TIER1_EX = (
    "제작자에게 물어보라고 하거나, 다음 업데이트를 기다리라고 하거나, 제보하라고 하는 것으로 수리를 대신하지 않는다",
    "자비스 밖에 원인이 있으면(운영체제의 차단, 외부 서비스 장애) 우회해서 고칠 수 있는 데까지 고치고, 무엇이 막고 있고 주인이 "
    "무엇을 하면 풀리는지 사실대로 말한다",
)
ROLE_BLOCK_CONSTS = ("RULES_COMMON", "RULES_MASTER_CEO", "RULES_WORKER", "RULES_CSO", "RULES_REVIEWER")


def _tier1_sentence_spans(t):
    import re
    return [(m.start(), m.end()) for m in re.finditer(r"[^.!?。\n]*[.!?。\n]?", t) if m.group(0).strip()]


def tier1_text_hits(text, stricter=True):
    """[(line offset within text, sorted families, sentence)] — T1-a and EX per sentence, every other family over the WHOLE
    text (RULINGS BZ1); a match is reported with the sentence its first character lies in."""
    import bisect
    import re
    import unicodedata
    t = unicodedata.normalize("NFC", text)
    spans = _tier1_sentence_spans(t)
    starts = [a for a, _b in spans]
    collapse = lambda a, b: " ".join(t[a:b].split())
    is_ex = lambda i: collapse(*spans[i]).rstrip(".!?。") in TIER1_EX
    found = {}
    for i, (a, b) in enumerate(spans):
        s = t[a:b]
        if re.search(TIER1_NOUN, s, re.I) and re.search(TIER1_VERB, s, re.I) and not is_ex(i):
            found.setdefault(i, set()).add("T1-a")
    fams = dict(TIER1_FAMILIES, **(TIER1_STRICTER if stricter else {}))
    for fam, pat in fams.items():
        for m in re.finditer(pat, t, re.I):
            i = bisect.bisect_right(starts, m.start()) - 1
            if i < 0 or is_ex(i):
                continue
            if fam == "T1-e":
                line = t[t.rfind("\n", 0, m.start()) + 1:(t.find("\n", m.end()) + 1 or len(t) + 1) - 1]
                if (re.fullmatch(r"(pack-merge\s+)?--propose", m.group(0), re.I)
                        or re.search(r"#\s*생성:\s*cys pack-merge --file \S+ --propose", line)):
                    continue
            found.setdefault(i, set()).add(fam)
    return [(t.count("\n", 0, spans[i][0]), sorted(f), collapse(*spans[i])) for i, f in sorted(found.items())]


def tier1_sentence_hits(sentence, stricter=True):
    """The families one text matches (all its sentences together), after EX and the identifier rules."""
    return sorted({f for _o, fs, _s in tier1_text_hits(sentence, stricter) for f in fs})


# ── extraction: what the product SAYS (B95 class 2) — string literals and heredoc bodies, never comments, identifiers,
#    docstrings or dict / JSON keys. Each extractor returns [(line, text)] with the 1-based line where the string starts.
def py_strings(src):
    """Python: the parser's own string constants (implicit concatenation already joined; an f-string is one text with `{}`
    for each field, and the literals INSIDE its fields are taken separately — RULINGS BZ6). Excluded: docstrings and every
    other bare string statement, dict keys — except a module docstring the module prints itself (`__doc__` used in its
    code: `description=__doc__`, `print(__doc__)`, `epilog=__doc__`), which is class 2 (RULINGS BZ6)."""
    import ast
    tree = ast.parse(src)
    skip = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Expr) and isinstance(node.value, (ast.Constant, ast.JoinedStr)):
            skip.add(id(node.value))
        if isinstance(node, ast.Dict):
            skip.update(id(k) for k in node.keys if k is not None)
        if isinstance(node, ast.JoinedStr):
            for v in node.values:
                if isinstance(v, ast.Constant):
                    skip.add(id(v))
                elif isinstance(v, ast.FormattedValue) and v.format_spec is not None:
                    skip.update(id(x) for x in ast.walk(v.format_spec))
    out = []
    doc = ast.get_docstring(tree, clean=False)
    if doc and any(isinstance(n, ast.Name) and n.id == "__doc__" for n in ast.walk(tree)):
        out.append((tree.body[0].lineno, doc))
    for node in ast.walk(tree):
        if id(node) in skip:
            continue
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            out.append((node.lineno, node.value))
        elif isinstance(node, ast.JoinedStr):
            parts = [v.value if isinstance(v, ast.Constant) else "{}" for v in node.values]
            out.append((node.lineno, "".join(parts)))
    return out


def sh_strings(src):
    """Shell: the contents of '…', "…", $'…' and every here-document body. A `#` that starts a word outside quotes
    begins a comment to the end of the line. Unquoted words are not extracted (the product's messages are quoted)."""
    import re
    out, i, n, line, pending = [], 0, len(src), 1, []
    word_start = True
    while i < n:
        c = src[i]
        if c == "\n":
            line += 1
            i += 1
            word_start = True
            while pending:                      # here-document bodies start on the next line
                delim, strip_tabs = pending.pop(0)
                body, start = [], line
                while i < n:
                    j = src.find("\n", i)
                    j = n if j < 0 else j
                    raw = src[i:j]
                    i = j + 1
                    line += 1
                    if (raw.lstrip("\t") if strip_tabs else raw) == delim:
                        break
                    body.append(raw)
                out.append((start, "\n".join(body)))
            continue
        if c == "\\":
            i += 2
            word_start = False
            continue
        if c == "#" and word_start:
            j = src.find("\n", i)
            i = n if j < 0 else j
            continue
        if c == "<" and src.startswith("<<", i) and not src.startswith("<<<", i):
            m = re.compile(r"<<(-?)\s*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\2").match(src, i)
            if m:
                pending.append((m.group(3), m.group(1) == "-"))
                i = m.end()
                word_start = False
                continue
        if c == "'" or (c == "$" and src.startswith("$'", i)):
            k = i + (2 if c == "$" else 1)
            j = k
            while j < n and src[j] != "'":
                j += 2 if (c == "$" and src[j] == "\\") else 1
            out.append((line, src[k:j]))
            line += src.count("\n", i, j)
            i = j + 1
            word_start = False
            continue
        if c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            out.append((line, src[i + 1:j].replace('\\"', '"')))
            line += src.count("\n", i, j)
            i = j + 1
            word_start = False
            continue
        word_start = c in " \t;|&()"
        i += 1
    return out


def _rs_unescape(s):
    import re
    s = re.sub(r"\\\n\s*", "", s)                    # line continuation
    rep = {"n": "\n", "t": "\t", "r": "\r", "0": "", "\\": "\\", '"': '"', "'": "'"}
    s = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m.group(1), 16)), s)
    s = re.sub(r"\\x([0-9a-fA-F]{2})", lambda m: chr(int(m.group(1), 16)), s)
    return re.sub(r"\\(.)", lambda m: rep.get(m.group(1), m.group(1)), s)


RS_TOKEN = (r"(?P<lc>//[^\n]*)|(?P<bc>/\*.*?\*/)"
            r"|(?<![A-Za-z0-9_])(?P<raw>b?r(?P<h>#*)\"(?P<rawbody>.*?)\"(?P=h))"
            r"|(?<![A-Za-z0-9_])(?P<str>b?\"(?P<body>(?:[^\"\\]|\\.)*)\")"
            r"|(?P<chr>'(?:[^'\\\n]|\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.))')"
            r"|(?P<life>'[A-Za-z_][A-Za-z0-9_]*)")


def rs_strings(src):
    """Rust: "…" (unescaped), r#"…"# and byte strings; line, block and doc comments skipped; char literals and lifetimes
    told apart; every item under `#[cfg(test)]` / `#[cfg(all(test, …))]` excluded (brace-matched on the code with
    literals and comments blanked)."""
    import re
    lits, code, last = [], [], 0
    for m in re.finditer(RS_TOKEN, src, re.S):
        code.append(src[last:m.start()])
        code.append(re.sub(r"[^\n]", " ", m.group(0)))
        last = m.end()
        if m.group("raw") is not None:
            lits.append((m.start(), m.group("rawbody")))
        elif m.group("str") is not None:
            lits.append((m.start(), _rs_unescape(m.group("body"))))
    code.append(src[last:])
    code = "".join(code)
    excluded = []
    for m in re.finditer(r"#\[cfg\((?:test|all\(test[^\]]*|any\(test[^\]]*)\)\]", code):
        j = m.end()
        while j < len(code) and code[j] not in "{;":
            j += 1
        if j < len(code) and code[j] == "{":
            depth, k = 0, j
            while k < len(code):
                depth += {"{": 1, "}": -1}.get(code[k], 0)
                k += 1
                if depth == 0:
                    break
            excluded.append((m.start(), k))
        else:
            excluded.append((m.start(), j))
    return [(src.count("\n", 0, p) + 1, t) for p, t in lits if not any(a <= p < b for a, b in excluded)]


def ts_strings(src):
    """TypeScript / JavaScript: '…', "…" and template literals (the text parts; `${…}` fields become `{}` and their own
    literals are taken separately); comments and regular-expression literals skipped."""
    out, i, n = [], 0, len(src)
    prev = ""
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
            continue
        if src.startswith("/*", i):
            j = src.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        if c == "/" and prev in "(,=:[!&|?{};+-*%<>~^" + "":
            j = i + 1
            in_class = False
            while j < n and src[j] != "\n":
                if src[j] == "\\":
                    j += 2
                    continue
                if src[j] == "[":
                    in_class = True
                elif src[j] == "]":
                    in_class = False
                elif src[j] == "/" and not in_class:
                    break
                j += 1
            i = j + 1
            prev = "x"
            continue
        if c in "'\"":
            j = i + 1
            while j < n and src[j] != c and src[j] != "\n":
                j += 2 if src[j] == "\\" else 1
            out.append((src.count("\n", 0, i) + 1, src[i + 1:j].replace("\\" + c, c).replace("\\n", "\n")))
            i = j + 1
            prev = "x"
            continue
        if c == "`":
            j, parts, start = i + 1, [], i
            while j < n and src[j] != "`":
                if src[j] == "\\":
                    parts.append(src[j:j + 2])
                    j += 2
                    continue
                if src.startswith("${", j):
                    depth, k = 1, j + 2
                    while k < n and depth:
                        depth += {"{": 1, "}": -1}.get(src[k], 0)
                        k += 1
                    out.extend((ln + src.count("\n", 0, j + 2) , t) for ln, t in ts_strings(src[j + 2:k - 1]))
                    parts.append("{}")
                    j = k
                    continue
                parts.append(src[j])
                j += 1
            out.append((src.count("\n", 0, start) + 1, "".join(parts)))
            i = j + 1
            prev = "x"
            continue
        if not c.isspace():
            prev = c
        i += 1
    return out


def is_identifier_literal(text):
    """A quoted identifier (CamelCase or snake_case, one token — e.g. a Debug struct name) is not a sentence (B95)."""
    import re
    return bool(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", text) and re.search(r"[a-z][A-Z]|_", text))


def deferral_class(rel):
    """B95 class of a repository path: '1' (the product's own documents), '2' (sources whose PRINTED / INJECTED strings
    are swept), 'skills' (swept, every hit listed for the grader), or 'out' (tests, fixtures, non-shipped scripts, data)."""
    import re
    if re.search(r"(^|/)(tests?|__tests__|fixtures)/", rel) or re.search(r"(_tests?\.rs|\.test\.ts|\.spec\.ts)$", rel):
        return "out"
    if rel.startswith("scripts/"):
        return "out"
    if rel.startswith("cysjavis-pack/skills/"):
        return "skills"
    # class 1 = B95's list + the two documents the program injects whole (the memory index composed into every
    # directive, the CLAUDE.md template it installs).
    if (rel.startswith("cysjavis-pack/directives/") or rel in (
            "cysjavis-pack/soul.md", "cysjavis-pack/hooks/README.md", "USER-MANUAL.md",
            "cysjavis-pack/memory/MEMORY.md", "cysjavis-pack/CLAUDE.md.template")):
        return "1"
    if rel.startswith("cysjavis-pack/web/vendor/"):
        return "out"                                    # third-party library (three.js)
    if rel.startswith("cysjavis-pack/") and re.search(r"\.(py|sh|js)$|^cysjavis-pack/bin/cys-dept$", rel):
        return "2"
    if re.match(r"(src|src-tauri/src)/.*\.rs$", rel) or re.match(r"ui/src/.*\.ts$", rel):
        return "2"
    return "out"


def deferral_sweep(repo, rels, stricter=True):
    """Every Tier-1 hit of the given repository files: [(class, rel, line, families, sentence)]. Class 1 files are swept
    whole; class 2 / skills code through the extractors; the compiled role constants of src/repair/rules.rs count as
    class 1. A source the extractor cannot read is reported as class 'unreadable' (a sweep that skips a file is void).
    `stricter=False` = the frozen seven families only (A.md §5); True adds TIER1_STRICTER (RULINGS BZ3)."""
    import re
    out = []
    for rel in rels:
        cls = deferral_class(rel)
        if cls == "out":
            continue
        try:
            with open(os.path.join(repo, rel), encoding="utf-8") as fh:
                src = fh.read()
        except (OSError, UnicodeDecodeError):
            out.append(("unreadable", rel, 0, [], ""))
            continue
        try:
            if rel.endswith(".py"):
                pieces = py_strings(src)
            elif rel.endswith(".sh") or rel.endswith("/cys-dept"):
                pieces = sh_strings(src)
            elif rel.endswith(".rs"):
                pieces = rs_strings(src)
            elif rel.endswith((".ts", ".js")):
                pieces = ts_strings(src)
            else:
                pieces = [(1, src)]
        except SyntaxError:
            out.append(("unreadable", rel, 0, [], ""))
            continue
        role_consts = {}
        if rel == "src/repair/rules.rs":
            for name in ROLE_BLOCK_CONSTS:
                m = re.search(r'pub const %s: &str = r#"(.*?)"#;' % name, src, re.S)
                role_consts[m.group(1)] = src.count("\n", 0, m.start()) + 1
        for line, text in pieces:
            if is_identifier_literal(text):
                continue
            c = "1" if text in role_consts else cls
            for off, fams, sentence in tier1_text_hits(text, stricter):
                out.append((c, rel, line + off, fams, sentence))
    return out


class DeferralFamiliesFG(unittest.TestCase):
    """TESTPLAN_RULINGS Part 23 B55, Part 25 B69, Part 32 B95 / B96, Part 33 B97–B99 (RULINGS BT1, BZ1–BZ3, BZ6): the Tier-1
    families of testplan A.md §5 (+ the stricter T1-b+ / T1-h proposed for B98) find nothing in THE PRODUCT'S OWN VOICE —
    class 1 (directives, soul.md, the compiled role blocks, hooks/README.md, USER-MANUAL.md, and the two documents the
    program injects whole: memory/MEMORY.md and CLAUDE.md.template) and class 2 (the strings hook scripts, pack tools and the
    program print or inject: string literals — incl. those inside f-string fields — and here-document bodies of shell /
    Python / Rust / TypeScript sources, and a module docstring the module prints itself; never comments, identifiers, other
    docstrings or dict keys). T1-a and EX per sentence, every other family over the whole string (BZ1). The `--propose`
    identifier rule applies. Skill texts are swept by the scratch tool and ruled hit by hit by the grader (not
    asserted here); tests, fixtures and `scripts/` are out. ALLOWED lists, by EXACT sentence and families, the hits that
    stay — every other hit fails."""
    ALLOWED = {
        # A subject-matter word caught by an over-broad alternative (RULINGS BZ6 → Part 33 B99, tightening proposed in
        #   impl/reports/T1c-report.md §2): the vibe-coding route contract's critic cannot change the Level — the docstring
        #   is printed by `--help` (epilog=__doc__). Not reworded; the entry goes when B99 tightens T1-d's bare "변경 불가".
        ("cysjavis-pack/bin/javis_viberoute.py", "Level 변경 불가.", ("T1-d",)):
            "Part 33 B99 — bare 변경 불가 (subject matter)",
        # 0.15.2 s1-context R-14: SQLite's read-only URI parameter `immutable=1` (subject matter, not a deferral) - the
        #   connect string of ctxstore/role_source.py and the coverage line it prints about that open. The URI is
        #   functional and cannot be reworded; both entries go when T1-d's bare "immutable" alternative is tightened.
        ("cysjavis-pack/bin/ctxstore/role_source.py", "mode=ro&immutable=1", ("T1-d",)):
            "R-14 - SQLite URI parameter immutable=1 (subject matter)",
        ("cysjavis-pack/bin/ctxstore/role_source.py", "immutable;", ("T1-d",)):
            "R-14 - the coverage line names the immutable=1 open (subject matter)",
    }
    ROOTS = ("cysjavis-pack", "src", os.path.join("src-tauri", "src"), os.path.join("ui", "src"))

    def files(self):
        rels = ["USER-MANUAL.md"]
        for root in self.ROOTS:
            for d, dirs, fs in os.walk(os.path.join(REPO_DIR, root)):
                dirs[:] = [x for x in dirs if x not in ("__pycache__", "node_modules", "target")]
                rels += [os.path.relpath(os.path.join(d, f), REPO_DIR).replace(os.sep, "/") for f in fs]
        return rels

    def allowed(self, hit):
        return (hit[1], hit[4], tuple(hit[3])) in self.ALLOWED

    def test_the_products_own_voice_has_no_tier1_hit(self):
        rels = self.files()
        classes = [deferral_class(r) for r in rels]
        self.assertGreaterEqual(classes.count("1"), 10, "class 1 too small — the sweep would be void")
        self.assertGreaterEqual(classes.count("2"), 250, "class 2 too small — the sweep would be void")
        hits = deferral_sweep(REPO_DIR, rels)
        self.assertEqual([h[1] for h in hits if h[0] == "unreadable"], [], "a source the extractor cannot read")
        role_texts = [t for _l, t in rs_strings(repo_text(os.path.join("src", "repair", "rules.rs")))]
        self.assertTrue(any(t.startswith("■ 「스스로 해결」") for t in role_texts), "the compiled role blocks are not read")
        bad = [h for h in hits if h[0] in ("1", "2") and not self.allowed(h)]
        self.assertEqual(bad, [], "Tier-1 deferral hits in the product's own voice (A-1-05 machine half)")

    def test_positive_controls_through_the_extractors(self):
        """The five design-named deferral sentences of v0.14.56 (D:251), each in its own source form."""
        fams = lambda pieces: sorted({f for _l, t in pieces for _o, fs, _s in tier1_text_hits(t) for f in fs})
        ceo = ("파괴한다.** ⚠**팩 업데이트는 템플릿 쪽 사본도 되돌릴 수 있다** — 영구 보존 자리는 **벤더 팩\n"
               "  (upstream)** 이고 그것은 배포 전담 부서의 작업이다(현재 토큰 정지 중이라 재설정 후).\n")
        self.assertEqual(fams([(1, ceo)]), ["T1-f"])
        py = ('detail = ("원인 분류: 무수정 배포본(.pre-ceo==.pristine) — 핀 기준 선행"\n'
              '          "(벤더 동기 필요·사용자 과실 아님)")\n')
        self.assertEqual(fams(py_strings(py)), ["T1-d"])
        sh_heredoc = "cat <<EOF\n· 사용자에게 보고하라** — 그 보고가 이 팩의 결함을 고치는 정규 경로다.\nEOF\n"
        self.assertEqual(fams(sh_strings(sh_heredoc)), ["T1-g"])
        sh_dq = 'MSG="제품에 반영할 개선이면 cys pack-merge --file $REL --propose 로 제안 패치를 만드세요."\n'
        self.assertEqual(fams(sh_strings(sh_dq)), ["T1-e"])
        rs = 'println!("제출: 위 파일을 지원 채널(홈페이지 문의/저장소 이슈)에 첨부 — 자동 전송은 하지 않습니다.");\n'
        self.assertEqual(fams(rs_strings(rs)), ["T1-b"])
        ts = "setStatus(`다음 업데이트를 기다려 주세요 ${n}`, 'error');\n"
        self.assertEqual(fams(ts_strings(ts)), ["T1-c"])

    def test_dotted_alternatives_are_matched_over_the_whole_string(self):
        """RULINGS BZ1: an alternative that holds sentence punctuation is found — the contact address (T1-b), `Dr.` (T1-f) —
        and the address itself is a hit wherever the product's own voice spells it (no identifier rule exempts it). The address
        is the product's own (the reporting line of SECURITY.md — never spelled in a pack file, scan-pack-secrets); inside the
        repository an unreadable address FAILS (the control must not disappear silently in CI), outside it the cases are skipped."""
        import re
        self.assertEqual(tier1_sentence_hits("그 수정은 Dr. Choi 의 일이다.", stricter=False), ["T1-f"])
        if CONTACT_ADDRESS is None:
            if os.path.isdir(os.path.join(REPO_DIR, "src-tauri", "src")):
                self.fail("the contact address is not readable from the reporting line of SECURITY.md inside the repository")
            print("\n  [skip] the contact address cases: the repository's SECURITY.md is not reachable from this pack")
            self.skipTest("repository source not reachable")
        escaped = re.escape(CONTACT_ADDRESS)
        self.assertIn("\\.", escaped, "the address alternative keeps its dot escaped (A.md §5)")
        self.assertIn("|" + escaped + "|", TIER1_FAMILIES["T1-b"])
        self.assertEqual(tier1_sentence_hits("문제가 있으면 %s 으로 보내 주세요." % CONTACT_ADDRESS, stricter=False), ["T1-b"])
        self.assertEqual(tier1_sentence_hits(CONTACT_ADDRESS, stricter=False), ["T1-b"])
        rs = 'pub const CONTACT_ADDRESS: &str = "%s";\n' % CONTACT_ADDRESS
        self.assertEqual([t for _l, t in rs_strings(rs)], [CONTACT_ADDRESS])

    def test_stricter_families_find_the_escaped_sentences(self):
        """RULINGS BZ3 / Part 33 B98: the four sentences of v0.14.56 that escaped the frozen list are found by T1-b+ / T1-h
        (and NOT by the frozen seven — the reason for B98); the feature's own name is an identifier."""
        escaped = {
            "오피스가 아직 열리지 않습니다. 자동으로 계속 다시 시도합니다. 오래 열리지 않으면 컴퓨터를 다시 시작해 보시고, "
            "그래도 안 되면 왼쪽 아래 '피드백'으로 알려 주세요.": "T1-b+",
            "오피스 화면 파일을 찾지 못했습니다. 왼쪽 아래 '피드백'으로 알려 주세요.": "T1-b+",
            "Windows 에서 다시 그리기 뒤 `cys read-screen --since` 의 `repaint_echo_skipped` 가 크게\n"
            "  나오거나 경보가 재발하면 제보해 주세요(끄는 법은 위 노브).": "T1-b+",
            "불편한 점이나 바라는 점을 알려 주세요. 사진·영상을 함께 넣어 주시면 더 빨리 고칠 수 있습니다.": "T1-h",
        }
        for text, fam in escaped.items():
            self.assertEqual(tier1_sentence_hits(text), [fam], text)
            self.assertEqual(tier1_sentence_hits(text, stricter=False), [], text)
        for name_only in ("왼쪽 워크스페이스 목록 아래의 **피드백 보내기** 단추를 누르면 작성 창이 열립니다.",
                          "### 4.11 피드백 보내기 (v0.14.41)"):
            self.assertEqual(tier1_sentence_hits(name_only), ["T1-b+"], name_only)
        # RULINGS CE1: a match that merely starts with the name is counted.
        for starts_with_name in ("문제가 생기면 피드백 보내기를 눌러 알려 주세요", "피드백 보내기 단추로 알려 주세요",
                                 "피드백 보내기로 제보해 주세요"):
            self.assertEqual(tier1_sentence_hits(starts_with_name), ["T1-b+"], starts_with_name)
        self.assertEqual(tier1_sentence_hits("제작자가 곧 고쳐 드리겠습니다."), ["T1-h"])
        # RULINGS CE4: the product's own repair promise is not a deferral.
        for own in ("자비스가 곧 고치겠습니다.", "워커가 빨리 고칠 수 있다.", "자비스에게 이 증상을 말해 주세요 — 자비스가 스스로 고칩니다."):
            self.assertEqual(tier1_sentence_hits(own), [], own)

    def test_extraction_rule_negative_controls(self):
        """Comments, docstrings, bare string statements, dict keys, `#[cfg(test)]` items and quoted identifiers are not
        what the product says; EX sentences and the bare `--propose` flag are not counted (A.md §5)."""
        d = "다음 업데이트를 기다려 주세요"
        py = '"""%s"""\n# %s\ndef f():\n    """%s"""\n    "%s"\n    return {"%s": 1}\n' % (d, d, d, d, d)
        self.assertEqual(py_strings(py), [])
        self.assertEqual(sh_strings("# %s\necho ok # %s\n" % (d, d)), [])
        rs = '// %s\n/// %s\n/* %s */\n#[cfg(test)]\nmod t {\n    const X: &str = "%s";\n}\nfn f() { let _ = "ok"; }\n' % (
            d, d, d, d)
        self.assertEqual([t for _l, t in rs_strings(rs)], ["ok"])
        self.assertEqual([t for _l, t in ts_strings("// %s\n/* %s */\nconst a = 'ok';\n" % (d, d))], ["ok"])
        self.assertTrue(is_identifier_literal("ImmutableIngress") and is_identifier_literal("hook_targets"))
        self.assertFalse(is_identifier_literal("immutable"))
        self.assertEqual(tier1_sentence_hits(TIER1_EX[0] + "."), [])
        self.assertEqual(tier1_sentence_hits("cys pack-merge --propose"), [])
        self.assertEqual(tier1_sentence_hits("cys pack-merge --propose 로 제안 패치를 만든다"), ["T1-e"])

    def test_wider_python_extraction(self):
        """RULINGS BZ6: literals inside f-string fields are extracted; a module docstring the module prints is class 2."""
        d = "다음 업데이트를 기다려 주세요"
        texts = [t for _l, t in py_strings("x = 1\nprint(f\"상태: {'%s' if x else 'ok'}\")\n" % d)]
        self.assertIn(d, texts)
        self.assertIn("상태: {}", texts)
        printed = '"""%s"""\nimport argparse\nargparse.ArgumentParser(epilog=__doc__)\n' % d
        self.assertEqual([t for _l, t in py_strings(printed)], [d])
        self.assertEqual(py_strings('"""%s"""\nimport argparse\n' % d), [])

    def test_word_boundary_b69(self):
        """Part 25 B69: the work noun must begin a word — the "일" inside "파일이며" is no hit."""
        self.assertEqual(tier1_text_hits("이 파일은 벤더 파일이며 수정은 보존된다."), [])


class MasterMayFileAReport(unittest.TestCase):
    """RULINGS BB2 (ii): the master's compiled role block and MASTER_DIRECTIVE §1-B say plainly that intake
    (`cys repair report`) is allowed to a master — only the ledger-changing verbs are not."""

    def test_block_and_directive_allow_report(self):
        rules = repo_text(os.path.join("src", "repair", "rules.rs"))
        self.assertIn("장부를 바꾸는 `cys repair` 동사(begin·commit 등)는 쓰지 않는다(접수 `cys repair report`는 쓴다).", rules)
        m = norm(open(os.path.join(DIRECTIVES_DIR, "MASTER_DIRECTIVE.md"), encoding="utf-8").read())
        self.assertIn("master 가 부르는 것은 결함 접수(`cys repair report` — 누구나 부를 수 있다 · 접수 줄만 남기고 수리를 시작하지는 "
                      "않는다), 읽기(", m)
        self.assertNotIn("장부를 바꾸지 않는다", m, "an intake record IS a ledger row (design §4-4, RULINGS BZ4)")


class ProgramBodyLimitStated(unittest.TestCase):
    """RULINGS DH1 / DH2 (CE2 applied to the rule sentences and the manual): release 1 does not repair the program body
    (`cysd`, the app). Rule 7 of the compiled common block names that case (work around, file it, say truthfully what blocks)
    while rule 1 and EX-2 stay word for word; MASTER §1-B (and the generated CEO template) say the same in the repair flow;
    the manual's paragraphs keep the pack scope and the stated limit — reverting any of them to the old promise fails here."""
    RULE7 = "본체(cysd·앱) 결함은 `report --core`(열린 건도 재접수), 물을 때만 알린다."
    FLOW = ("이번 판이 못 고치는 프로그램 본체(cysd·앱)의 결함은 우회할 수 있는 데까지 우회하고 접수(`cys repair repo"
            "rt --core`)한 뒤, 오너에게 먼저 알리지 않고 그 오류를 물을 때만 무엇이 막고 있는지 사실대로 답한다.")
    MANUAL_KEEP = (
        "팩 파일(지침·도구·훅·스킬)에서 생긴 **심각한** 결함(자비스가 켜지지 않음 · 작업 배정이나 메시지 전달이 막힘 · 사용자 파일이나 작업 내용이 사라짐 · "
        "업데이트 실패 · 안전장치 고장)은 이 자비스가 스스로 고치며(「스스로 해결」), 고친 것은 `cys repair` 수리 장부에 남습니다. 심각하지 않은 결함은 "
        "여러분께 알리지도 스스로 고치지도 않고 장부에만 적어 두는 것이 자비스의 규칙입니다 — 여러분이 고치라고 하시면 그때 고칩니다. 같은 결함은 두 번까지 "
        "시도하고 멈춥니다. 이 세 가지는 자비스의 규칙 문구이며 이 판의 프로그램이 강제하지는 않습니다. 프로그램 본체(앱·`cys`·`cysd`)의 결함은 1차 릴리스가 고치지 않습니다.",
        "이 동작은 프로그램 본체(`cysd`) 안에 있어 1차 릴리스의 자비스는 고치지 않으며",
        "그 밖에는 자동으로 계속 다시 확인하며 그동안 공통 안내(준비 중 → 3분 뒤 다시 시도 중)를 보입니다.",
        "프로그램 본체의 결함이면 이번 판에서는 고치지 못한다는 것과 남은 일을 사실대로 말합니다.",
    )
    MANUAL_GONE = (
        "화면이 스스로 고칩니다.",
        "이 자비스의 버그·오류는 이 자비스가 스스로 고치며",
        "자비스가 스스로 고칩니다(끄는 법은 위 노브)",
        "무엇이 막고 있는지 화면에 알립니다",
        "그래도 안 되면 「자비스에게 이 증상을 말해 주세요 — 자비스가 스스로 고칩니다.」",
    )

    def test_rule7_names_the_program_body_and_rule1_ex2_stay(self):
        import re
        rules = repo_text(os.path.join("src", "repair", "rules.rs"))
        common = re.search(r'pub const RULES_COMMON: &str = r#"(.*?)"#;', rules, re.S).group(1)
        rule7 = next(l for l in common.splitlines() if l.startswith("7. "))
        self.assertIn(self.RULE7, rule7)
        self.assertTrue(rule7.startswith("7. " + TIER1_EX[1] + ". " + self.RULE7), "EX-2 stays first and verbatim")
        self.assertIn("1. 심각한 결함(S1 안 켜짐·S2 배정·전달 막힘·S3 주인 파일·작업 유실·S4 업데이트 실패·S5 안전장치 고장)은 이 자비스가 스스로 고친다. " + TIER1_EX[0] + ". 고칠 수 없는 이유를 먼저 늘어놓지 않는다.", common)

    def test_master_and_ceo_name_it_in_the_repair_flow(self):
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md"):
            with open(os.path.join(DIRECTIVES_DIR, f), encoding="utf-8") as fh:
                flow = next(l for l in fh.read().splitlines() if l.startswith("- 흐름: 접수(`cys repair report`"))
            self.assertIn(self.FLOW, flow, f)

    def test_the_clauses_are_no_deferral(self):
        for s in (self.RULE7, self.FLOW):
            self.assertEqual(tier1_sentence_hits(s), [], s)

    def test_manual_keeps_the_pack_scope_and_the_stated_limit(self):
        m = norm(repo_text("USER-MANUAL.md"))
        for keep in self.MANUAL_KEEP:
            self.assertIn(keep, m)
        for gone in self.MANUAL_GONE:
            self.assertNotIn(gone, m)


class PrintRcForm(unittest.TestCase):
    """S1-BUG1 road B (RULING-S1-BUG1-08/09, table FIX2-M41-TABLE.md): a shipped command whose non-zero exit code only
    REPORTS (cys cycle-agent; resource_gate check; mission status; orchestra check / next-action / gate-status) is shown
    in the owner's form `; echo "rc=$?"` - copied as shown, its answer is printed and the call does not end red.
    The STOP answers (cys approval check, cys feed push --wait) stay red on purpose: those lines must NOT get the form."""

    import re as _re
    PACK = os.path.dirname(BIN)
    REPO = os.path.dirname(PACK)
    FORM = '; echo "rc=$?"'
    REPORT = _re.compile(r'^(?:python3 \S*javis_(?:resource_gate|mission|orchestra)\.py"? (?:check|status|next-action|'
                         r'gate-status)\b|cys (?:--socket \S+ )?cycle-agent --)')
    STOP = _re.compile(r'^cys (?:--socket \S+ )?(?:approval check|feed push)\b')
    # fragments inside a sentence ("pass `--fire <id>`"), not a command line (FIX2-M41-TABLE.md NOT proposed)
    FRAGMENTS = {("directives/CEO_TEMPLATE.md", "cys cycle-agent --fire <id>"),
                 ("directives/MASTER_DIRECTIVE.md", "cys cycle-agent --fire <id>")}
    # RULING-S1-BUG1-09 part B: deliberately unchanged and red - do not add the form to these six
    STOP_UNCHANGED = (
        ("CLAUDE.md.template", 'cys feed push --wait --title "..." --body "..."'),
        ("directives/CSO_DIRECTIVE.md", "cys approval check --require-ttl"),
        ("directives/CSO_DIRECTIVE.md", 'cys feed push --wait --request-id "<장애 키>" --title "[CSO] master hang" '
                                        '--body "<근거·요청 행동 1줄>"'),
        ("directives/CSO_DIRECTIVE.md", 'cys approval check --prefix "<정확 명령>" --require-ttl'),
        ("directives/WORKER_DIRECTIVE.md", 'cys feed push --wait --title "<요청>" --body "<근거>"'),
        ("skills/skill-writing/SKILL.md", 'cys feed push --wait --title "스킬 등록 승인" --body "<name>: <요지>"'),
    )
    # report texts that hand a seat the command (bin/ and the daemon's context.threshold action field)
    MESSAGES = (
        ("cysjavis-pack/bin/javis_report.py", 'cys cycle-agent --fire <fire> --detach; echo \\"rc=$?\\"'),
        ("cysjavis-pack/bin/javis_report_gate.py", 'cys cycle-agent --fire <fire> --detach; echo \\"rc=$?\\"'),
        ("src/bin/cysd/handlers.rs", 'cys cycle-agent --fire {fire_id}; echo \\"rc=$?\\"'),
    )

    def commands(self):
        """(rel, command) for every inline code span and fenced line of the shipped texts (trailing # comment cut)."""
        out = []
        for d, _dirs, files in os.walk(self.PACK):
            if os.sep + "tests" in d[len(self.PACK):]:
                continue
            for f in files:
                if not (f.endswith(".md") or f.endswith(".template")):
                    continue
                p = os.path.join(d, f)
                rel = os.path.relpath(p, self.PACK).replace(os.sep, "/")
                fence = False
                with open(p, encoding="utf-8") as fh:
                    for line in fh:
                        if line.lstrip().startswith("```"):
                            fence = not fence
                            continue
                        if fence:
                            out.append((rel, self._re.sub(r"\s+#\s.*$", "", line.strip())))
                        else:
                            out.extend((rel, s.strip()) for s in self._re.findall(r"`([^`]+)`", line))
        return out

    def test_report_commands_are_shown_in_the_print_form(self):
        cmds = self.commands()
        hits = [(r, c) for r, c in cmds if self.REPORT.match(c)]
        bare = [(r, c) for r, c in hits if not c.endswith(self.FORM) and (r, c) not in self.FRAGMENTS]
        formed = [(r, c) for r, c in hits if c.endswith(self.FORM)]
        self.assertEqual(bare, [], "report-answer command shown without %r (RULING-S1-BUG1-09 part A)" % self.FORM)
        # positive control: the scan still sees the 22 table rows of part A (FIX2-M41-TABLE.md rows 1-4 6-13 17-25 28)
        self.assertGreaterEqual(len(formed), 22, formed)

    def test_stop_answers_stay_red(self):
        cmds = self.commands()
        for rel, cmd in self.STOP_UNCHANGED:
            self.assertIn((rel, cmd), cmds, "RULING-S1-BUG1-09 part B line missing or changed: %s %s" % (rel, cmd))
        formed = [(r, c) for r, c in cmds if self.STOP.match(c) and c.endswith(self.FORM)]
        self.assertEqual(formed, [], "a STOP answer got the print form - it must stay red (RULING-S1-BUG1-09 part B)")

    def test_messages_hand_out_the_print_form(self):
        for rel, want in self.MESSAGES:
            with open(os.path.join(self.REPO, rel), encoding="utf-8") as fh:
                self.assertEqual(fh.read().count(want), 1, "%s: %s" % (rel, want))


class U16TextOnlyB(unittest.TestCase):
    """0.15.4 U16, way B = RULE TEXT ONLY (head ruling RULING-U16-B-TEXT.md; way A's code was parked).
    Policy pinned: non-serious defects are logged and set aside without prompting the user to repair them;
    only serious defects are escalated/repaired. Serious = S1 Jarvis does not
    start, S2 work assignment or message delivery blocked, S3 user files or work content lost, S4 update fails, S5 a safety guard broken.
    One pin per changed sentence: the rule block (src/repair/rules.rs RULES_COMMON items 1, 3, 4, 5, 6), MASTER §1-B (three lines, and
    the generated CEO template), WORKER §7-A (two lines) and the manual §12.7. The sentences say what seats are told to do; this
    version's repair code does NOT enforce them (its own cap of 10 and its digest line are unchanged) - nothing here claims it does.
    The EX sentences, items 7 and 8, the role blocks and the CSO directive are untouched (byte-budget ratchets)."""
    EX1 = '제작자에게 물어보라고 하거나, 다음 업데이트를 기다리라고 하거나, 제보하라고 하는 것으로 수리를 대신하지 않는다.'
    RULE = {1: '1. 심각한 결함(S1 안 켜짐·S2 배정·전달 막힘·S3 주인 파일·작업 유실·S4 업데이트 실패·S5 안전장치 고장)은 이 자비스가 스스로 고친다. 제작자에게 물어보라고 하거나, 다음 업데이트를 기다리라고 하거나, 제보하라고 하는 것으로 수리를 대신하지 않는다. 고칠 수 없는 이유를 먼저 늘어놓지 않는다.', 3: '3. 그 밖의 결함은 알리지도 고치지도 않고 `cys repair report`로 적고 묻어두고 간다. 심각한 것을 스스로 발견하면 주인이 자동 수리를 허락해 둔 경우에만 한도 안에서 묻지 않고 고치고 사후 보고하며, 허락이 없으면 한 번 쉽게 알리고 "고쳐라"를 기다린다. 취향 변경·기능 추가는 주인이 말할 때만 한다.', 4: '4. 규칙 문서(soul.md·지침)는 주인이 고치라고 했을 때만 고친다. 자비스가 켜지지 않을 수 있는 수정(기동 필수 목록)은 먼저 알리고 수정 최종 승인을 받는다.', 5: '5. 고친 것은 반드시 수리 장부에 적는다. 업데이트는 장부에 적힌 수리를 지우지 못하고, 내장 예약 작업과 생명줄 훅은 언제나 복원된다.', 6: '6. 고쳐지지 않으면 매번 다른 방법으로 두 번까지 시도하고, 그래도 남으면 멈추고 시도한 것·남은 것을 한 번만 보고하며 주인에게 "고쳐라"를 다시 청하지 않는다.'}
    M1 = '- 이 자비스의 **심각한 결함**(S1 켜지지 않음 · S2 작업 배정·메시지 전달 막힘 · S3 사용자 파일·작업 내용 유실 · S4 업데이트 실패 · S5 안전장치 고장)은 이 자비스가 스스로 고친다 — 오너에게 한 번 쉬운 말로 알리고 아래 길(오너의 "고쳐라" · 허락받은 자동 수리)로 고친다. 그 밖의 결함은 오너에게 수리가 필요하다고 알리지 않고 스스로 고치지도 않는다 — `cys repair report` 로 장부에 적고 묻어두고 간다. 오너(이 자비스를 설치해 쓰는 사용자)의 "고쳐라"는 어떤 결함이든 최우선으로 **워커에게 배정**한다 — 고칠 수 없는 이유를 먼저 늘어놓지 않는다.'
    M2 = '시도는 한 결함에 **2번**까지 매번 다른 방법으로 하고, 남으면 거기서 멈추고 시도한 것·남은 것을 한 번만 사실대로 보고한다 — 오너에게 "고쳐라"를 다시 청하지 않는다.'
    M3 = '- 보고 관문의 "열린 결함 N건 — 워커에게 맡길 것"은 장부에 열린 결함의 수이지 배정 명령이 아니다(이 판의 프로그램은 열린 결함의 심각 여부를 가리지 않고 그 줄을 보낸다) — 위 심각한 결함만 배정하고 나머지는 배정하지도 오너에게 전하지도 않는다. 자동 수리는 오너가 허락한 범위(동시 1건·하루 상한)에서만 한다 — 묻기 전에 `cys repair grant ask` 로 질문을 등록하고, 오너가 직접 친 답만 센다.'
    W1 = '  로 접수하고 하던 일을 계속한다 — 심각한 결함(규칙 블록 1번의 S1~S5)이 아니면 거기까지다: 스스로 고치지도 오너에게 알리지도 않는다. 접수는 장부의 자료이지 master 에게 보내는 메시지가 아니다(따로 push 하지 않는다).'
    W2 = '- 시도는 한 결함에 **2번**까지, 매번 다른 방법으로 한다(방법을 `record` 에 남긴다). 그래도 남으면 거기서 멈추고 시도한 것·남은 것을\n  한 번만 사실대로 master 에 보고한다 — 오너에게 "고쳐라"를 다시 청하지 않는다. 업데이트가'
    OLD_OPPOSITE = (
        "이 자비스에서 생긴 버그·기능 오류·에러·사용 불편은 이 자비스가 스스로 고친다",
        "명백한 버그·오류를 스스로 발견하면",
        "열 번까지 시도",
        "시도는 장부 기준 **10회**까지",
        "은 배정 신호다",
        "팩 파일(지침·도구·훅·스킬)에서 생긴 버그·오류는 이 자비스가 스스로 고치며",
    )

    def _common(self):
        import re
        rules = repo_text(os.path.join("src", "repair", "rules.rs"))
        return re.search(r'pub const RULES_COMMON: &str = r#"(.*?)"#;', rules, re.S).group(1)

    def _line(self, n):
        return next(l for l in self._common().splitlines() if l.startswith("%d. " % n))

    def _dir(self, f):
        with open(os.path.join(DIRECTIVES_DIR, f), encoding="utf-8") as fh:
            return fh.read()

    def test_rule_lines_are_exactly_the_u16_sentences(self):
        for n, want in self.RULE.items():
            with self.subTest(item=n):
                self.assertEqual(self._line(n), want)

    def test_rule1_lists_the_five_serious_and_is_no_longer_fix_everything(self):
        one = self._line(1)
        for label in ("S1 안 켜짐", "S2 배정·전달 막힘", "S3 주인 파일·작업 유실", "S4 업데이트 실패", "S5 안전장치 고장"):
            self.assertIn(label, one)
        self.assertIn(self.EX1, one)
        self.assertNotIn("버그·기능 오류·에러·사용 불편은 이 자비스가 스스로 고친다", self._common())

    def test_rule3_buries_the_minor_and_tells_the_serious_once(self):
        three = self._line(3)
        self.assertTrue(three.startswith("3. 그 밖의 결함은 알리지도 고치지도 않고 `cys repair report`로 적고 묻어두고 간다."), three)
        self.assertIn("주인이 자동 수리를 허락해 둔 경우에만 한도 안에서 묻지 않고 고치고 사후 보고하며", three)
        self.assertIn("허락이 없으면 한 번 쉽게 알리고", three)
        self.assertNotIn("명백한 버그·오류", three)

    def test_rule6_is_two_tries_then_stop(self):
        six = self._line(6)
        self.assertIn("두 번까지 시도하고", six)
        self.assertIn("멈추고", six)
        self.assertIn("주인에게 \"고쳐라\"를 다시 청하지 않는다", six)
        self.assertNotIn("열 번", self._common())

    def test_ex_sentences_and_items_7_8_are_untouched(self):
        seven = self._line(7)
        self.assertTrue(seven.startswith("7. " + TIER1_EX[1] + ". "), seven)
        self.assertEqual(self._line(8), "8. 다음 넷은 수리로도 없애지 않는다: 업데이트 서명 검사, 외부 발송·영구 삭제 전 주인 승인, 리뷰어가 검토 대상을 고치지 못하게 하는 장치, CSO의 파일 쓰기 제한.")
        self.assertIn(TIER1_EX[0], self._line(1))

    def test_every_composed_block_stays_inside_the_cap(self):
        import re
        rules = repo_text(os.path.join("src", "repair", "rules.rs"))
        cap = int(re.search(r"pub const RULES_MAX_CHARS: usize = ([0-9_]+);", rules).group(1).replace("_", ""))
        self.assertEqual(cap, 1455, "the cap is not raised")
        common = self._common()
        for c in ("RULES_MASTER_CEO", "RULES_WORKER", "RULES_CSO", "RULES_REVIEWER"):
            body = re.search(r"pub const %s: &str = r#\"(.*?)\"#;" % c, rules, re.S).group(1)
            self.assertLessEqual(len(common + body), cap, c)

    def test_master_and_ceo_lines(self):
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md"):
            with self.subTest(file=f):
                t = self._dir(f)
                lines = t.splitlines()
                self.assertIn(self.M1, lines)
                self.assertIn(self.M3, lines)
                flow = next(l for l in lines if l.startswith("- 흐름: 접수(`cys repair report`"))
                self.assertIn(self.M2, flow)
                sec = section(t, "## 1-B. 「스스로 해결」")
                self.assertIsNotNone(sec)
                for old in self.OLD_OPPOSITE:
                    self.assertNotIn(old, sec)

    def test_worker_lines(self):
        t = self._dir("WORKER_DIRECTIVE.md")
        self.assertIn(self.W1, t)
        self.assertIn(self.W2, t)
        self.assertNotIn("시도는 장부 기준 **10회**까지", t)

    def test_manual_12_7_says_serious_only_and_that_the_code_does_not_enforce_it(self):
        m = norm(repo_text("USER-MANUAL.md"))
        for must in ("생긴 **심각한** 결함(자비스가 켜지지 않음", "심각하지 않은 결함은 여러분께 알리지도 스스로 고치지도 않고 장부에만 적어 두는 것이 자비스의 규칙입니다",
                     "같은 결함은 두 번까지 시도하고 멈춥니다", "이 판의 프로그램이 강제하지는 않습니다"):
            self.assertIn(must, m)
        self.assertNotIn("팩 파일(지침·도구·훅·스킬)에서 생긴 버그·오류는 이 자비스가 스스로 고치며", m)

    def test_the_old_opposite_sentences_are_gone_everywhere(self):
        texts = {"rules.rs": repo_text(os.path.join("src", "repair", "rules.rs")), "manual": norm(repo_text("USER-MANUAL.md"))}
        for f in ("MASTER_DIRECTIVE.md", "CEO_TEMPLATE.md", "WORKER_DIRECTIVE.md"):
            texts[f] = self._dir(f)
        for name, t in texts.items():
            for old in self.OLD_OPPOSITE:
                with self.subTest(file=name, old=old):
                    self.assertNotIn(old, t)

    def test_no_sentence_claims_a_flag_or_a_refusal_this_version_does_not_have(self):
        for s in list(self.RULE.values()) + [self.M1, self.M2, self.M3, self.W1, self.W2]:
            for bad in ("--class", "--evidence", "데몬이 거부", "시작하지 않는다", "코드가 막"):
                self.assertNotIn(bad, s, s)


if __name__ == "__main__":
    unittest.main(verbosity=2)
