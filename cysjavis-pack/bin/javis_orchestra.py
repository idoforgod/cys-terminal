#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_orchestra — LLM 오케스트레이션의 결정론 도구 (절대지침 4차: LLM orchestrating 앵커).

master가 (a) "4개 노드 다 떴나"를 눈대중 판단, (b) 리뷰 프롬프트에 제약을 빠뜨림,
(c) 라운드 번호·완료조건을 머리로 셈 — 이 세 가지는 결정론으로 환원 가능하다. 이 도구가
그 사실을 산출한다(LLM 자연어 재추론 금지 — 출력만이 사실).

서브커맨드:
  check [--json]                4종 의무 노드(cso·worker·reviewer-gemini·reviewer-codex)
                                생존을 cys status로 판정.
                                --json: 완주 2축(ready ∧ awake)을 기계 판독 payload 1줄로
                                노출(U-25 1단 — **관측 전용**: exit 계약도 사람용 출력도
                                무변경). `awake`·`awake_pending` 이 null 이면 **미측정**이지
                                '각성 없음'이 아니다. 롤백은 `CYS_BOOT_GATES=0`(마스터) 또는
                                `CYS_AWAKE_AXIS=0`(축) — 어느 하나로 종전 1축 복귀.
                                exit 0=의무 역할 전원 생존 / 1=**노드 미기동**(실측 판정 —
                                status는 받았고 그중 부재 역할이 있다) /
                                2=**판정 불가**(cys 미설치·데몬 소실·status --json 비0/파손 —
                                cys_status()가 None). ★2와 1은 다른 사실이다: 2는 노드에 대해
                                아무것도 말하지 않는다(데몬 소실을 '노드 미기동'으로 오귀속하면
                                처방이 뒤집힌다 — 2는 `cys ping`·데몬 기동, 1은 `cys boot`).
                                소비자(javis_bootstrap ⑤ 등)는 두 갈래를 분기해야 한다.
  review-prompt --task T --scope S [--reviewer gemini|codex] [--round N] [--success X]
                                REVIEWER_DIRECTIVE §2 제약 + 형식 + 회신 채널을 항상 포함한
                                리뷰 의뢰 프롬프트를 출력(제약 누락 구조 차단). --success는
                                구현 위임과 동일한 평가 기준을 리뷰어에게도 투입(N6 영상 양방향 —
                                "구현할 때도 먹이고 리뷰할 때도 똑같이"). 생략 시 출력 바이트 동일.
  task-prompt  --task T --scope S [--success C] [--to ROLE] [--surface N] [--dont D]
                                위임 티켓 생성(절대지침 5차 work management 앵커):
                                ①위임 직전 대상 노드 생존을 결정론 확인(미기동=티켓 미출력 —
                                "워커 정상 작동 확인 후 작업 지시") ②WORKER §3
                                절대 강조 4규칙(품질·할루시네이션 방지·의도 합의·요약 금지)을
                                항상 주입 — 추출분이 마커 불완전하면 하드 폴백으로 강등·경고
                                (약화 전파·강조 누락 구조 차단). ③--dont 지정 시 무접촉
                                (절대 수정·삭제·리팩터 금지) 음의 경계를 주입(외과적 변경
                                4대 행동지침③ · 생략 시 출력 바이트 동일).
                                exit: 0=티켓 출력(stdout은 티켓만, 경고는 stderr) /
                                1=대상 미기동 / 2=확인 불가(데몬 다운·역할명 위반).
  phase-plan   --task T --phases "p1;p2;p3" --scope S [--success X] [--to ROLE] [--dont D]
                                Task를 세미콜론 분리 Phase로 분해해 각 Phase의 자기완결 티켓
                                (P1/P2/… · build_task_ticket 재사용으로 절대 강조 4규칙 포함)을
                                출력하고 round/PHASE-<task>.json 인덱스(상태 pending) 기록.
                                각 Phase는 독립 세션이 "이것만 보고도" 완수하게 자기완결(영상 N6).
                                코드는 claude -p raw subprocess를 띄우지 않는다 — Workflow
                                pipeline·cys 워커 순차 위임으로 실행(스킬 안내).
                                exit: 0=출력 / 2=phases 비었거나 역할명 위반.
  round-init   --task T                       라운드 장부 생성
  round-log    --task T --round N --evaluator E [--verdict V | --from-cmd CMD | --verdict-json J]
                                [--override "<사유>"]
                                라운드 기록 append. --from-cmd는 기계검증 명령을 직접 실행해
                                exit code로 verdict 자동 기록(machine 평가자 규약 — 전사 금지).
                                exit: 0=기록(검증 통과 포함) / 1=기록됨·기계검증 실패
                                (기록 성공≠검증 통과 — 판정의 단일 진실은 gate-status)
                                / 2=거부(전사·스키마) / **3=정체 종결(stopped_stagnation) 후
                                새 라운드 거부 — `--override "<사유>"` 로만 재개(기록됨)**.
  round-status --task T [--verdict-json N:평가자:경로 …]
                                현재 라운드·10R 도달·최근 기록값 + **종료 사유** 결정론 판정:
                                stop_reason ∈ accepted | stopped_budget | stopped_stagnation |
                                needs_investigation | open. stopped_stagnation = 최근 2R 연속
                                gemini·codex·machine 전원 ACCEPT 이고 리뷰어 이슈가 전부 minor
                                (verdict JSON 결속 필수 — Markdown 장부만으로는 판정하지 않는다).
  gate-status  --task T [--round N]           자율주행(앵커6 축1) 게이트 4자 수렴 결정론 판정:
                                해당 라운드에 gemini·codex·master·machine 4평가자의 승인
                                (PASS/수렴/approve/ok/green 접두) 기록이 전부 있어야 CONVERGED.
                                exit 0=수렴+임무 있음(다음 단계 자동 착수 가) / 1=미수렴 /
                                2=정직한 SKIP / **4=수렴했으나 오너 임무 미지정(자동 착수 금지)**.
  next-action                   자율주행(앵커6 축3) 다음 액션 결정론 추출: pack/round/
                                SESSION_STATE.md '## 다음 액션' 섹션의 첫 미완 항목을 출력.
                                ★임무 게이트(T1 2026-08-01): 큐에 항목이 있어도 **이 세션에
                                오너 임무 지정이 없으면 착수하지 않는다** — 큐는 master 자신이
                                쓴 파일이라 자기인가가 되기 때문이다(판정=javis_mission.gate).
                                exit 0=항목 있음+임무 지정됨(자율 착수 가)
                                / 1=큐 비음(전 작업 완료 — 정지·오너 보고)
                                / 2=SESSION_STATE 부재(신규 시작 — 오너 지시 대기)
                                / 3=항목 있음·임무 미지정 → 보고하고 멈춘다(자율 착수 금지).

의존성: 파이썬 표준 라이브러리 + PATH의 cys(check만 필요).
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
import time

# ★번들 파이썬(Windows embeddable · python312._pth) 경로 가드 — 형제 모듈 import 보장.
#   ._pth 는 표준 경로 계산을 우회해 **스크립트 폴더를 sys.path 에 넣지 않는다**
#   (2026-07-29 Windows 0.14.4 실측: `ModuleNotFoundError: No module named 'javis_scrub'`).
#   unix/mac 은 스크립트 폴더가 이미 sys.path[0] 이라 이 블록은 무동작(멱등).
#   ★append 인 이유는 MAJ#1 과 동일 — **발견이 목적이지 기존 항목의 precedence 를 강등하지 않는다**
#   (bin/ 을 stdlib 앞에 놓지 않아 미래의 이름충돌 shadowing 을 원천 차단).
#   선례(append 형태): javis_report.py:33-34.
#   (hooks/inject_gate.py:22 는 insert(0) + CYS_PACK_DIR 기반 경로 — 형태가 다르므로 선례 아님)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)
import javis_safe_io  # noqa: E402 - the checked read/append/write of the pack-store file sites (integration-0.15.2 SAFEIO)

# ★로케일 비의존 I/O(W-A4 · 선례 javis_bootstrap.py R3/D-IMPL-3 · javis_detect.py G9 · javis_mission.py):
#   ANSI 코드페이지가 UTF-8 이 아닌 Windows(한국어 cp949·서구 cp1252·일본 cp932)에서 stdout 이
#   파이프로 캡처되면(부트 체인 ⑤ 가 check 출력을 캡처하는 경로가 정확히 그것) `✓`/`✗`/`⚠`/`↳`·`—`
#   또는 첫 한글 출력에서 UnicodeEncodeError 로 즉사한다 — 실측: PYTHONIOENCODING=cp949 에서
#   `--note-team-roster` 가 U+2014(—) position 66 크래시. 팀이 실제로 5개 다 떠 있어도 ⑤ 의
#   24회 재시도가 전부 같은 크래시로 죽어 부트 exit 6·완료 마커 미기록(허위 실패)이 됐다.
#   출력 인코딩만 고정한다 — 판정 로직·exit code 무접촉. errors="replace" 라 최악에도 '깨진
#   글자'일 뿐 크래시가 아니다. try/except 는 reconfigure 부재(구형 파이썬·비 TextIOWrapper
#   스트림) 허용 — 형태는 선례와 자구 동일(사본 드리프트 방지).
for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

# 4차 앵커4-1: 프로젝트 상주 의무 노드(grok은 선택). 이것은 *표준(Tier-2 이상) 기본 로스터*다.
# ★check 가 실제로 검증하는 것은 effective_required_roles()(=감지 폴백 적용) — REQUIRED_ROLES 는
# 계약·문서용 표준 상수로 보존한다. agy/codex 미감지 시 리뷰어 슬롯은 Claude 대체로 치환된다.
REQUIRED_ROLES = ["cso", "worker", "reviewer-gemini", "reviewer-codex"]
OPTIONAL_ROLES = ["reviewer-grok"]
MAX_ROUNDS = 10  # 마스터 헌장 제9조: 잠근 합격 기준의 미달 항목 0 또는 10R 상한 도달 시 멈춘다

# ★리뷰어 슬롯 + 무구독 폴백(2026-06-14): agy(reviewer-gemini)·codex(reviewer-codex)는
# '기본 전제'일 뿐 절대 전제가 아니다 — 사용자가 다른 임무를 줄 수도, 구독·CLI가 없을 수도 있다.
# master 부트 후 리뷰어를 '호출하는 단계'에서 감지하지 못하면 멈추지 말고 곧바로 Claude 대체
# 리뷰어로 폴백한다. 감지는 LLM 자연어 재추론이 아니라 아래 결정론 함수만이 사실이다(§12).
# 각 슬롯: (네이티브 역할, 네이티브 agent, 대체 역할, 대체 agent=claude).
REVIEWER_SLOTS = [
    ("reviewer-gemini", "gemini", "reviewer-claude-1", "claude"),
    ("reviewer-codex",  "codex",  "reviewer-claude-2", "claude"),
]

# ─────────────────── B1: PLAN 테이블 정책 열 (의무/선택을 편성과 같은 소스에) ───────────────────
# ★재감사 B1: 의무 리뷰어가 지속 고장이면 종전 체인은 **영구 데드엔드**였다(자동 회복 0) —
#   ④ cys boot 가 비0 을 내면 javis_bootstrap 이 exit 4 로 죽고, 리뷰어 1종 고장이 팀 전체
#   기동 실패로 번졌다. 의무/선택 판정이 **편성 테이블 밖**(호출부 산문·주석)에 있었기 때문이다.
#   정책을 편성과 같은 행에 둔다 — 소비자는 산문을 읽지 않고 이 열을 읽는다.
#     Fatal   = 이 역할 기동 실패 = 부트 실패(exit 4). cso·worker(조직의 최소 실행 단위).
#     Degrade = 경고로 강등하고 ④-b·⑤ 를 계속한다. 리뷰어(대체 폴백·익명 peer-review 로 보완 가능).
#   ★{B1,B2} 동시 착륙 필수(하드 제약 3): B1 단독이면 데드엔드가 ④→⑤ 로 이동만 한다
#   (④ 는 통과하는데 ⑤ check 가 네이티브 리뷰어를 계속 요구해 영구 적색).
FAIL_FATAL = "Fatal"
FAIL_DEGRADE = "Degrade"
BOOT_PLAN = [
    ("cso", "claude", FAIL_FATAL),
    ("worker", "claude", FAIL_FATAL),
    ("reviewer-gemini", "gemini", FAIL_DEGRADE),
    ("reviewer-codex", "codex", FAIL_DEGRADE),
    ("reviewer-grok", "grok", FAIL_DEGRADE),
]


def plan_policy(role):
    """role → "Fatal"|"Degrade". PLAN 미등재 role 은 Degrade(보수 — 미지 역할이 부트를 죽이지 않게)."""
    for r, _agent, policy in BOOT_PLAN:
        if r == role:
            return policy
    return FAIL_DEGRADE


def plan_mandatory_roles():
    """Fatal 정책 역할 목록 — `cys boot --json` 의 `mandatory:true` 집합과 기계 대조된다(H-EXIT-4)."""
    return [r for r, _a, p in BOOT_PLAN if p == FAIL_FATAL]


# ─────────────────── 공유 술어 ③: slot_satisfied (B2 — 실충전자 라벨링) ───────────────────
def _slot_for(required):
    """required 리뷰어 역할이 속한 REVIEWER_SLOTS 행 반환(네이티브·대체 어느 이름으로도 조회)."""
    for nrole, nagent, srole, sagent in REVIEWER_SLOTS:
        if required in (nrole, srole):
            return nrole, nagent, srole, sagent
    return None


def slot_satisfied(required, live_roles):
    """★공유 술어 ③ — 의무 역할 `required` 가 라이브 좌석으로 충족되는가 + **누가 실제로 채웠는가**.

    반환 (satisfied: bool, filler: str|None, native: bool|None, why: str).

    ★B2 가 고치는 것: boot-reviewers 의 **2차 폴백**(네이티브 CLI 는 설치됐는데 각성 실패 →
      reviewer-claude-N 로 전환)이 발생하면 좌석은 대체 역할명으로 서고, ⑤check 는 여전히
      네이티브 역할명을 요구해 **영구 적색 + 재선언 불회복**이 됐다. 슬롯은 '네이티브 ∨ 대체'
      로 충족되며, 보고는 **실충전자를 라벨링**한다(정직한 강등 — 은닉 성공 금지).
    ★비-리뷰어(cso·worker)는 슬롯 개념이 없다 — 정확일치+worker 접두(role_matches_requirement)만.
    ★전제(하드 제약 7): G2(session-start role case) 착지 완료. 미착지 상태로 대체 좌석을 GREEN
      인정하면 '지침 없는 리뷰어 GREEN'(B6 동형 허위 성공)이 된다 — W1a 에서 이미 착지했다.
    """
    bn = _boot_node()
    match = (bn.role_matches_requirement if bn is not None
             else (lambda req, cand: req == cand or (req == "worker" and cand.startswith("worker"))))
    # ★결정론(자가치유 보호): live_roles 는 **집합**이라 순회 순서가 비결정적이다. worker 처럼
    #   복수 좌석이 가능한 요건에서 임의의 후보를 집으면, 죽은 worker-3 를 골라 '미기동' 오판을
    #   내고 그 오판이 결손>0 → 불필요한 스폰·재선언 churn 으로 번진다. 정렬로 못박고, 정확일치
    #   후보를 접두 후보보다 앞세운다(요건 이름 그대로의 좌석이 1순위 대표).
    #   ★등급 기반 최선 선택은 호출부(check_verdicts)가 한다 — 이 함수는 순수 이름공간 판정이다.
    natives = sorted(c for c in live_roles if match(required, c))
    if natives:
        cand = required if required in natives else natives[0]
        return True, cand, True, "네이티브 좌석 %s%s" % (
            cand, "" if len(natives) == 1 else " (동족 %d좌석 중 대표)" % len(natives))
    slot = _slot_for(required)
    if slot is None:
        return False, None, None, "부재(슬롯 없는 역할 — 정확일치 요건)"
    nrole, nagent, srole, sagent = slot
    for cand in live_roles:
        if cand == srole:
            return (True, srole, False,
                    "대체 좌석 %s(%s)가 슬롯 충전 — 네이티브 %s(%s) 부재"
                    % (srole, sagent, nrole, nagent))
    return False, None, None, "부재(네이티브 %s·대체 %s 모두 없음)" % (nrole, srole)


def _boot_node():
    """공유 술어 모듈 — 소비 불가 시 None(호출부가 명시 폴백. 조용한 접힘 금지)."""
    try:
        import javis_boot_node as _bn
        return _bn
    except Exception:
        return None


# Byte cap of the agents.json read (integration-0.15.2 SAFEIO): measured 2026-11-25 by stat on this machine, 16 live
# copies ($HOME/.cys/pack*/agents.json), largest 15061 bytes; 10x that is under the 1 MiB floor, so 1 MiB.
AGENTS_JSON_CAP = 1 << 20


def _agents_json():
    try:
        pack = pack_dir()
        raw = javis_safe_io.read_regular(os.path.join(pack, "agents.json"), AGENTS_JSON_CAP, owned_dir=pack)
        return json.loads(raw.decode("utf-8"))
    except Exception:
        return {}


def reviewer_launch_binary(agent, agents=None):
    """agents.json 의 'cmd' 첫 토큰 = 그 agent 의 기동 바이너리(하드코딩 금지·진실원천)."""
    agents = agents if agents is not None else _agents_json()
    cmd = ((agents.get(agent) or {}).get("cmd") or "").strip()
    if not cmd:
        return None
    return os.path.expanduser(cmd.split()[0])


# 단일 오라클 캐시 — 프로세스 생애 1회 spawn (asked=질문했는가 / agents=결과 or None).
_CYS_AGENT_DETECT = {"asked": False, "agents": None}


def cys_agent_detect(timeout=10):
    """★(W4 · 재감사 §3 CS-1③ · B12) `cys agent-detect --json` = 어댑터 설치 감지의 **단일 오라클**.
    Rust 쪽이 한 곳에서 extract_bin(env-prefix 건너뛰기) + 틸드확장 + 실행권 + (Windows 후보
    순회)를 판정하므로, python 이 같은 규칙을 재발명하다 어긋나던 경로(구: Rust=exists() /
    python=os.access X_OK)를 없앤다.
    반환: {agent: {"installed": bool, ...}} · None = 판정 불가(cys 부재·구버전 cys 로 서브커맨드
    미지원·실행/파싱 실패) → **호출부가 자체 감지로 폴백**한다(감지가 죽어서 부트가 멈추면 안 된다).
    프로세스당 1회만 spawn 하고 결과를 캐시한다(로스터가 agent 마다 물어도 subprocess 1회)."""
    if _CYS_AGENT_DETECT["asked"]:
        return _CYS_AGENT_DETECT["agents"]
    _CYS_AGENT_DETECT["asked"] = True
    got = None
    cys = shutil.which("cys")
    if cys:
        try:
            r = subprocess.run([cys, "agent-detect", "--json"],
                               capture_output=True, timeout=timeout)
            if r.returncode == 0:
                d = json.loads((r.stdout or b"").decode("utf-8", "replace"))
                a = d.get("agents")
                if isinstance(a, dict):
                    got = a
        except Exception:
            got = None
    _CYS_AGENT_DETECT["agents"] = got
    return got


def detect_reviewer(agent, agents=None):
    """★결정론 1차 감지(오너 '가장 중요한 전제') — 그 리뷰어 CLI 가 *호출 가능*한가.
    ★1순위 = cys_agent_detect() (Rust 단일 오라클 · W4 CS-1③). 그 판정이 SOT 다.
    ★폴백(오라클 부재·실패·해당 agent 미수록) = 아래 자체 감지: 바이너리가 절대경로로 실재·
    실행가능(os.access X_OK)하거나 PATH(shutil.which)에서 해석되면 available. 폴백은 제거하지
    않는다 — 구버전 cys·cys 미설치 머신에서도 감지가 답을 내야 한다(하드 삭제 금지).
    ★오라클은 **실디스크 어댑터 정의에 대한 판정**이다. 그래서 주입된 `agents` 가 디스크 본과
    다르면(=합성 fixture 를 넣은 밀폐 self-test) 쓰지 않는다 — 주입을 무시하고 실환경을 보면
    테스트 밀폐가 깨진다. reviewer_roster 처럼 디스크에서 해소한 dict 는 같으므로 소비된다
    (로스터가 오라클을 못 쓰면 이 단일화가 무의미해진다).
    인증·구독 유무는 여기서 판정하지 않는다(미인증은 부트 시 set-status ack 부재로
    boot-reviewers 가 2차 폴백한다). claude 는 시스템 전제. 반환: (available, reason)."""
    if agents is None or agents == _agents_json():
        oracle = cys_agent_detect()
        if isinstance(oracle, dict):
            ent = oracle.get(agent)
            if isinstance(ent, dict) and isinstance(ent.get("installed"), bool):
                return ent["installed"], "cys agent-detect: %s" % (
                    ent.get("reason") or ("installed" if ent["installed"] else "missing"))
    binp = reviewer_launch_binary(agent, agents)
    if not binp:
        return False, "agents.json 에 %s.cmd 없음" % agent
    if os.path.sep in binp:
        ok = os.path.isfile(binp) and os.access(binp, os.X_OK)
        return ok, ("실행가능 %s" % binp if ok else "바이너리 부재/실행불가 %s" % binp)
    resolved = shutil.which(binp)
    return (bool(resolved), ("PATH 발견 %s" % resolved) if resolved else ("PATH 미발견 %s" % binp))


def reviewer_roster(detect=None, agents=None):
    """감지에 따른 *유효* 리뷰어 로스터. 각 항목: {role, agent, native, substituted_for, reason}.
    detect/agents 주입 가능(self-test 밀폐)."""
    detect = detect or detect_reviewer
    agents = agents if agents is not None else _agents_json()
    roster = []
    for nrole, nagent, srole, sagent in REVIEWER_SLOTS:
        ok, why = detect(nagent, agents)
        if ok:
            roster.append({"role": nrole, "agent": nagent, "native": True,
                           "substituted_for": None, "reason": why})
        else:
            roster.append({"role": srole, "agent": sagent, "native": False,
                           "substituted_for": nagent, "reason": why})
    return roster


def effective_required_roles(detect=None, agents=None):
    """check 가 검증할 유효 의무 역할 = cso·worker + 유효 리뷰어 로스터(감지 폴백 적용)."""
    return ["cso", "worker"] + [e["role"] for e in reviewer_roster(detect, agents)]


# ─────────────────── B18: 팀 구성 안내 문구의 단일 파생 소스 (H-DOC-2) ───────────────────
def team_roster_note(required=None):
    """훅 note·문서가 인용할 '완료 = 무엇이 떠야 하나' 한 줄. **하드코딩 금지**.

    ★B18(재감사 P3 · RC6): 훅 note 가 `master·cso·worker·reviewer×2 (5노드)` 를 **리터럴**로
      박아 놓고, 판정 술어(`REQUIRED_ROLES` / `effective_required_roles`)는 그와 무관하게
      진화했다 — 편성이 바뀌면 문서만 거짓이 되는 사본 드리프트(P3-A-120S 의 문서면과 동형).
      숫자·역할명을 **여기서 파생**해 소비처는 인용만 한다.
    ★금지 방향 ②(하드 제약 6): `REQUIRED_ROLES` 에 master 를 넣어 이 숫자를 맞추는 것은
      **금지**다 — check 의 required 집합이 master 를 요구하면 레거시 master(자기 좌석을
      스스로 세지 못하는 구 데몬 조합)에서 부트 전체가 사망한다. master 는 '선언한 자기 자신'
      이므로 required 밖에 있는 것이 정상이고, 안내 문구에서만 `+1` 로 합산한다.
    ★감지 미호출: `REQUIRED_ROLES`(표준 상수)만 읽는다 — 훅 발화 경로의 안내 1줄을 위해
      `cys agent-detect` 서브프로세스를 띄우지 않는다(발화 지연 0). 대체 슬롯 치환 가능성은
      문구로 고지한다(로스터 실체는 ⑤check 가 판정).
    """
    roles = ["master"] + list(REQUIRED_ROLES if required is None else required)
    return ("%s (필수 역할 전원+master — 총 %d노드 · 리뷰어는 미감지 시 Claude 대체 슬롯으로 치환)"
            % ("·".join(roles), len(roles)))


# ★팩 경로 env 키의 우선순위 목록(W14 S19). Rust 정본 `src/pack.rs::PACK_DIR_ENV_KEYS`와
# **같은 목록·같은 순서**여야 한다 — `tests/test_todo_shared_constants.py`가 기계 대조한다.
# 종전에는 이 목록이 3종으로 갈려 있었고, `cys todo-path`가 `AITERM_JARVIS_DIR`를 인식하지
# 못해 레거시 env 환경에서 **생성 위치와 스캔 위치가 갈려 파일이 보고기에 영영 보이지 않았다**.
PACK_DIR_ENV_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")

def pack_dir():
    """팩 경로. 키 목록·순서는 `PACK_DIR_ENV_KEYS`(Rust `src/pack.rs`와 기계 대조)."""
    for key in PACK_DIR_ENV_KEYS:
        v = os.environ.get(key, "")
        if v:
            return v
    return os.path.join(os.path.expanduser("~"), ".cys/pack")


def _cys_status_timeout_s():
    """cys_status 서브프로세스 상한 — javis_budget leaf `CYS_STATUS_TIMEOUT_S` 파생(W-A4).

    종전 하드코딩 10 은 예산 위반이었다: LEAF_FLOORS 의 냉시작 실측 하한이 12 고, 그 주석이
    이미 'orchestra.cys_status' 를 소비자로 명기하는데 실물만 10 으로 더 작았다(장부↔실물
    사본 드리프트). 데몬 냉시작·프로세스 표 refresh 로 status 가 10~12s 걸리는 창에서 정상
    데몬이 None(판정 불가)으로 접혀 check exit 2 오귀속을 만든다.
    ★짝 사본 배선 완료(W-B1 ④ · W-A4b 후속 · 2026-08-21): javis_boot_node.cys_status 도
    이제 같은 leaf 를 소비한다 — `timeout=budget("CYS_STATUS_TIMEOUT_S", 12)` (그 파일의
    budget() 헬퍼 경유 · import 실패 시 leaf 하한 12 명시 폴백). 두 사본이 '값이 우연히
    같은' 상태에서 '**같은 leaf 를 보는**' 상태로 승격됐다 — leaf 가 12 에서 움직이면
    이제 양쪽이 함께 움직인다(사본 드리프트 소멸 · tests/test_seat_latch_negation.py 가
    배선 사실을 기계 대조). cys_list_rows 등 나머지 cys RPC 하드코딩은 W-B1 범위 밖이다
    (티켓이 지정한 leaf 는 status 하나 — CYS_LIST_TIMEOUT_S 는 leaf 15 로 현행 12 와 값이
    달라, 배선이 곧 동작 변경이라 별도 티켓 소유).
    import 실패(부서 팩 결손·팩 스큐)는 leaf 하한 12 명시 폴백 — 예산 모듈 부재가 새 크래시
    지점이 되면 안 된다(선례: 같은 파일 _boot_node_outer_timeout · javis_bootstrap._budget_leaf).
    """
    try:
        import javis_budget as _b
        return float(_b.leaf("CYS_STATUS_TIMEOUT_S"))
    except Exception:
        return 12.0


def cys_status():
    cys = shutil.which("cys")
    if not cys:
        return None
    try:
        r = subprocess.run([cys, "status", "--json"], capture_output=True,
                           timeout=_cys_status_timeout_s())
        if r.returncode != 0:
            return None
        return json.loads(r.stdout.decode("utf-8", "replace"))
    except Exception:
        return None


# set-status 자기보고 신선도 임계(초). 이 안에 자기보고가 있으면 '살아 일하는 중'으로 본다.
STATUS_FRESH_SECS = 600


def live_roles(status):
    """role → alive(bool). 순수 함수(입력 status 만으로 판정).

    판정: agent_alive OR set-status 자기보고가 신선(age<=STATUS_FRESH_SECS·state 존재).
    ★부트스트랩 FAILURE 3 재발방지(2026-06-13): launch-agent 주입 실패로 agent 메타데이터가
    None 이거나 노드가 node 래퍼로 떠 agent_alive 가 구조적 false-negative 여도, 노드의
    set-status 자기보고(=디렉티브를 읽고 각성한 증거)를 결정론 신호로 인정해 '각성했는데 미기동'
    오판을 차단한다.
    ★단, '프로세스 존재'만으로는 생존 인정하지 않는다(codex R1 적대검증 결함5 반영): 빈 CLI(디렉티브
    미수신)를 READY 로 오인증하면 false-negative 가 false-positive 로 바뀐다. 부트 성공의 계약은
    어디까지나 set-status ack 다. 프로세스 탐침은 stuck pane 회수 판단(javis_boot_node.py --reclaim)
    에만 쓴다."""
    out = {}
    for s in status.get("surfaces", []):
        role = s.get("role")
        if role and row_alive(s):
            out[role] = True
    return out


def row_alive(s):
    """한 surface 행의 생존 술어 — `live_roles` 와 task-prompt 의 수신 surface 게이트(0.14.56 #6-b)가 함께 쓴다.
    살아 있다 = 종료되지 않았고(exited 아님) agent_alive 이거나 set-status 자기보고가 신선하다
    (age<=STATUS_FRESH_SECS·state 존재). 술어를 한 곳에 두는 이유: 역할 단위와 행 단위가 다른 기준으로
    '살아 있음'을 판정하면 같은 좌석이 두 게이트에서 반대로 읽힌다."""
    if s.get("exited"):
        return False
    if s.get("agent_alive"):
        return True
    st = s.get("status") or {}
    age = st.get("age_secs")
    return bool(isinstance(age, (int, float)) and age <= STATUS_FRESH_SECS and st.get("state"))


def _quiet_alive_roles(status, roles):
    """미확정 role 중 '생존추정'(각성이력+프로세스)인 것 → {role: True}.
    ★생존 술어는 javis_boot_node.quiet_but_alive 단일 정의를 공유한다(codex R2 결함2 — cmd_check 와
    reclaim 이 같은 상태를 반대로 해석하던 중복 로직 제거). status 를 surface_ref 에 결박해
    litter/exited row·과거이력 오인을 차단한다."""
    out = {}
    bn = _boot_node()
    if bn is None:
        return out
    for role in roles:
        if bn.quiet_but_alive(status, role):
            out[role] = True
    return out


def live_role_names(status):
    """status → 라이브(미exited) role 이름 집합. slot_satisfied·결손 판정의 공통 입력."""
    return {s.get("role") for s in status.get("surfaces", [])
            if s.get("role") and not s.get("exited")}


# ─────────────────── (U-25) 완주 정의 2축 — ready ∧ awake ───────────────────
# ★근본원인 R1: 지금까지 '완주'는 **프로세스가 존재하는가** 한 축이었다. 좌석이 살아 있고
#   이름공간이 맞으면 READY 로 집계됐고, 그 좌석이 **디렉티브를 읽고 입력을 받을 수 있는가**
#   (각성)는 라벨(생존추정)로만 남았다. 라벨은 exit 에 실리지 않으므로 소비부는 '팀을 세웠다'
#   로 읽고 티켓을 태웠다. 그래서 완주를 두 축으로 가른다:
#     · ready = 좌석이 있고 살아 있다  (= 종전 `satisfied` **그대로**. 값·exit 무변경)
#     · awake = 그 좌석이 **각성 확정** (fresh set-status ack 또는 awakened_at 래치)
#
# ★1단(이 변경)은 **무동작**이다: awake 는 additive 로 **관측만** 되고 exit·사람용 출력·
#   결손 판정(has)은 한 비트도 바뀌지 않는다. 의미 전환(exit 을 ready 축으로 명시 · 마커
#   payload 2축 승격 · GUI Warn)은 2단이며 이 커밋에 없다.
#
# ★★미측정(None) ≠ 미각성(False): 축이 꺼졌거나 구 팩 스큐로 값이 없으면 awake 는 **None**
#   이다. None 을 falsy 로 접어 '각성 안 됨'으로 읽는 소비자는 계약 위반이다 — 그 접힘이
#   정확히 BLOCK-4 형(롤백 스위치가 기저보다 파괴적인 상태를 만드는 것)이다. 축 off 에서
#   `awake_pending` 을 `[]`(빈 목록)이 아니라 `None` 으로 두는 이유도 같다: 빈 목록은
#   '재어 보니 전원 각성'이라는 **거짓 초록**이다(측정 불능은 통과가 아니다).

# 축 노브 — 이 축 하나만 끈다.
AWAKE_AXIS_ENV = "CYS_AWAKE_AXIS"
# 마스터 롤백 스위치 미러 — `javis_boot_node.BOOT_GATES_ENV` · Rust `cys::ENV_BOOT_GATES`.
# ★새 판정 축은 **태어날 때 마스터에 접는다**(BLOCK-3: 축마다 노브를 따로 두면 사고 순간에
#   사람이 조합을 만들지 못한다). 이름 드리프트는 `--self-test` 가 3자 대조로 잡는다.
BOOT_GATES_ENV = "CYS_BOOT_GATES"


def awake_axis_enabled():
    """★(U-25) awake 축 노출 판독(부작용 있음 — env 2회). ①마스터 `CYS_BOOT_GATES=0`
    ②축 `CYS_AWAKE_AXIS=0` 중 **어느 하나**라도 누르면 축이 꺼지고 종전 1축(ready) 판정으로
    즉시 복귀한다(판정 dict 에서 새 키가 아예 사라진다 = '되돌렸다'가 참이 되는 모양).

    극성은 형제 게이트(`javis_boot_node.gate_pending_axis_enabled`)와 같은 **엄격 비교**다 —
    `"false"`·`"off"`·빈 값 같은 느슨한 falsy 는 끄지 않는다(오타 한 글자로 안전장치가 조용히
    꺼지는 사고 방지). 기본이 '켜짐'인 이유: 1단에서 이 축은 **관측 전용**이라 켜져 있어도
    거동이 종전과 같고, 반대로 기본 꺼짐이면 2단 착지 때 켜는 것을 잊는 순간 완주 보고가
    다시 1축으로 접힌다 — 잊어서 위험해지는 방향이 아니라 **잊어도 오늘과 같은** 방향."""
    if os.environ.get(BOOT_GATES_ENV) == "0":
        return False
    return os.environ.get(AWAKE_AXIS_ENV) != "0"


def _awake_grade():
    """'각성 확정' 등급명 — `javis_boot_node.LIVENESS_AWAKE` 단일 정의를 소비한다.

    ★리터럴 금지 이유(무음 실패): 등급명을 문자열로 박아 두면 정본이 개명될 때 비교가
      **조용히 항상 False** 가 돼 전원이 '각성 미확인'으로 집계된다 — 적색도 예외도 없이
      판정만 틀린다. 구 팩 스큐(상수 부재)에서만 리터럴로 폴백한다(값 동일 · 무동작)."""
    bn = _boot_node()
    return getattr(bn, "LIVENESS_AWAKE", "awake_confirmed") if bn is not None \
        else "awake_confirmed"


def verdict_awake_from(grade, satisfied, awake_grade="awake_confirmed"):
    """★awake 축의 **순수 코어** — env·status·모듈 상태 비의존(진리표 대상).

    계약: ready(=satisfied) ∧ 등급이 각성확정 ⟺ awake. `alive_presumed`(agent_alive 단독·
    좌석 점유·quiet_but_alive)와 `unknown`(프로브 실패)은 **각성 미확인**이라 awake 가 아니다.
    ★그러나 그 좌석의 ready 는 **그대로 True** 다 — 강등은 라벨이지 실패가 아니라는 B6 계약을
      이 축이 뒤집으면 래치 배포 이전 기계의 건강한 팀이 전부 적색이 된다(역방향 회귀)."""
    return bool(satisfied) and grade == awake_grade


def verdict_awake(v):
    """판정 dict → awake(bool) | **None(미측정 — 축 off)**. 순수 코어의 dict 어댑터."""
    if not awake_axis_enabled():
        return None
    return verdict_awake_from(v.get("grade"), v.get("satisfied"), _awake_grade())


def verdict_axes(verdicts):
    """★(U-25) 판정 묶음 → **완주 2축 집계**. 부작용은 축 env 판독뿐(판정은 순수).

    반환 dict:
      `axis`           축이 켜져 있는가(False = awake 미측정)
      `ready`          전 의무 역할이 ready 인가 (= 종전 exit 0 조건 · 값 무변경)
      `ready_missing`  ready 미충족 역할(요건 순서 — 종전 `cmd_check` 의 `missing` 과 동일)
      `gated`          그중 첫기동 관문 보류(U-10 제4 등급 — 처방이 '기동'이 아니라 '사람 1회')
      `awake`          전 의무 역할이 각성 확정인가 | **None(미측정)**
      `awake_pending`  ready 이지만 각성 미확정인 역할 | **None(미측정)**

    ★`ready_missing`·`gated` 는 새 축이 아니다: `cmd_check` 가 종전에 **표현 루프 안에서**
      만들던 목록을 표현 이전으로 끌어낸 것뿐이다(같은 규칙을 사람용·기계용 두 벌로 적지
      않기 위해서 — 값·순서 동일 · 사람용 출력 바이트 무변경).
    ★`awake_pending` 이 ready 미충족 역할을 담지 않는 이유: 그쪽은 이미 `ready_missing` 이
      말하는 **다른 사실**(좌석이 없다)이고, 이 목록은 '좌석은 섰는데 아직 못 쓴다'는
      **경고 축**이다(2단에서 GUI 가 이 목록으로 Warn 을 낸다)."""
    bn = _boot_node()
    gated_grade = getattr(bn, "LIVENESS_GATED", "gate_pending") if bn is not None \
        else "gate_pending"
    awake_grade, on = _awake_grade(), awake_axis_enabled()
    ready_missing, gated, pending = [], [], []
    for r, v in verdicts.items():
        if not v.get("satisfied"):
            ready_missing.append(r)
            if v.get("grade") == gated_grade:
                gated.append(r)
            continue
        if not verdict_awake_from(v.get("grade"), True, awake_grade):
            pending.append(r)
    return {"axis": on,
            "ready": not ready_missing,
            "ready_missing": ready_missing,
            "gated": gated,
            "awake": (not ready_missing and not pending) if on else None,
            "awake_pending": pending if on else None}


def check_verdicts(status, detect=None, agents=None):
    """★check 판정의 순수 함수 코어 — (verdicts, roster). 데몬 왕복 0(status 주입).

    ★detect/agents 주입 (2026-08-22): `reviewer_roster` 와 **동일한 밀폐 규약**이다(그 함수는
      이미 "detect/agents 주입 가능(self-test 밀폐)"를 계약으로 갖고 있었는데, 이 함수만 그
      경로를 막고 있었다). 미주입=None 이면 종전과 완전히 같은 실감지 경로다 — 프로덕션 거동 불변.
      ☞ 왜 필요했나: `--self-test` 가 합성 status 로 `reviewer-gemini` 등급을 단언하는데, 로스터는
      **기계에 실제로 설치된 리뷰어 CLI 감지 결과**로 정해진다. agy·codex 가 없는 깨끗한 기계
      (=신규 사용자 대다수)에서는 required 에 reviewer-gemini 가 없어 `KeyError` 트레이스백으로
      self-test 가 죽었다. 밀폐 주입으로 테스트가 환경에 의존하지 않게 한다.

    verdicts: required role → {"satisfied","grade","filler","native","why"}
                              (+ 축 on 이면 "ready","awake" — U-25 1단 additive)
      grade ∈ awake_confirmed | alive_presumed | absent | unknown  (javis_boot_node.node_liveness)

    ★(U-25 1단) 완주 2축 additive — `satisfied` 는 **한 비트도 바뀌지 않는다**. 그것이 곧
      ready 축이고, 새 키 `ready` 는 그 별칭을 이름으로 드러낸 것이며, 새 축은 `awake` 뿐이다.
      축이 꺼지면(`CYS_BOOT_GATES=0` ∨ `CYS_AWAKE_AXIS=0`) 두 키는 **생기지 않는다** =
      종전 dict 모양 그대로다. 소비자는 `v.get("awake")` 로 읽고 **None 을 미측정으로**
      다뤄야 한다(False 로 접으면 롤백이 기저보다 파괴적이 된다 — BLOCK-4 형).

    ★B6 — 1차 통과 기준은 **fresh set-status ack(또는 awakened_at 래치)** 이고, `agent_alive`
      단독은 '생존추정'으로 **강등 라벨링**된다. 강등은 라벨이지 실패가 아니다(exit 는 불변):
      실패로 승격하면 래치 배포 이전 기계의 건강한 팀이 전부 적색이 되는 역방향 회귀다.
    ★B2 — 슬롯 충족은 `slot_satisfied`(네이티브 ∨ 대체) 단일 술어를 소비하고 **실충전자**를 남긴다.
    ★결손 판정(javis_bootstrap)·wakeup zombie 가드·reclaim 이 같은 함수를 소비한다(A1 클래스).
    """
    bn = _boot_node()
    roster = reviewer_roster(detect, agents)
    required = ["cso", "worker"] + [e["role"] for e in roster]
    live = live_role_names(status)
    # 등급 우선순위(높을수록 건강) — 동족 좌석이 여러 개일 때 **가장 건강한 좌석**이 요건을 대표한다.
    # ★왜: worker 가 3개 있고 그중 하나만 죽었을 때 죽은 좌석을 대표로 뽑으면 '미기동' 오판이 나고,
    #   그 오판이 결손>0 → 불필요한 스폰·재선언 churn(자가치유가 아니라 자가교란)으로 번진다.
    # ★(U-10) `gate_pending`(제4 등급) 자리 = **unknown 아래·absent 위**. 정수 재번호 없이 0.5.
    #   · unknown 아래인 이유: unknown 은 '판정 불가'라 충족측으로 접히지만(콜드스타트 fail-open),
    #     gate_pending 은 **확정적으로 미충족**이다. 동족 좌석 중 unknown 이 하나라도 있으면
    #     그쪽이 대표가 돼 종전대로 충족(위경보 0)이고, 관문 좌석이 단독이면 정직하게 미충족이다.
    #   · absent 위인 이유: 관문 보류는 '좌석이 있고 살아 있다'는 **신호가 있는** 상태다.
    #     absent(무신호)를 대표로 뽑으면 스폰을 유도해 살아 있는 pane 위에 중복 좌석이 생긴다.
    _RANK = {"awake_confirmed": 3, "alive_presumed": 2, "unknown": 1,
             "gate_pending": 0.5, "absent": 0}
    # ★(U-25) 축 상태·등급명은 **호출당 1회**만 읽는다 — 같은 호출 안에서 축이 반쯤 켜진
    #   판정 묶음이 나오면(역할마다 env 재판독) 그 자체가 비결정론이다.
    _awake_on, _awake_grade_name = awake_axis_enabled(), _awake_grade()
    verdicts = {}
    for r in required:
        sat, filler, native, why = slot_satisfied(r, live)
        if bn is None:
            grade, greason = (("alive_presumed", "공유 술어 소비 불가 — 좌석 존재로 추정")
                              if sat else ("absent", "공유 술어 소비 불가"))
        elif not sat:
            grade, greason = bn.node_liveness(status, filler or r)
        else:
            # 요건을 충족하는 **전 동족 좌석**을 평가해 최선 등급을 취한다(대표 선택의 결정론화).
            cands = sorted(c for c in live if bn.role_matches_requirement(r, c))
            if filler and filler not in cands:
                cands.append(filler)          # 대체 좌석(슬롯 폴백)도 후보에 포함
            best = max(((bn.node_liveness(status, c), c) for c in cands),
                       key=lambda t: _RANK.get(t[0][0], 0))
            (grade, greason), filler = best[0], best[1]
            # native = 요건 이름공간(정확일치·worker 접두)으로 충족됐는가. 대체 슬롯 좌석
            # (reviewer-claude-N)이 대표가 되면 False → 실충전자 라벨링이 켜진다(B2 정직 강등).
            native = bn.role_matches_requirement(r, filler)
        # 좌석은 있는데 각성/생존 신호가 전부 없으면(absent) 충족이 아니다 — 이름공간과 생존을
        # 함께 본다. 단 unknown(판정불가)은 좌석 존재 시 충족측으로 접는다(fail-open은 여기가
        # 정당하다: check 는 파괴 행위를 하지 않고, unknown 에서 적색을 내면 콜드스타트마다 위경보).
        # ★(U-10) `gate_pending`(제4 등급)도 **충족이 아니다** — 프로세스는 살아 있지만 첫기동
        #   관문에 갇혀 입력을 받지 못하는 좌석이다. 이걸 충족으로 접으면 관문에 갇힌 팀 전체가
        #   "정상 가동 중"으로 집계돼 지금보다 나빠진다(이 등급의 존재 이유).
        #   ★충족 아님 ≠ 죽음: 파괴 게이트(`javis_boot_node.node_alive` → reclaim kill)는 이
        #     등급을 **생존측**으로 읽는다. 두 축을 섞으면 살아 있는 pane 을 죽인다(치명 앵커 ④).
        #   ★구 팩 스큐 안전: 상수 부재(구 javis_boot_node)면 리터럴 폴백 — 그 경우 등급 자체가
        #     생산되지 않으므로 이 항은 무동작이다.
        _gated = getattr(bn, "LIVENESS_GATED", "gate_pending") if bn is not None else "gate_pending"
        satisfied = (bool(sat) and grade not in (bn.LIVENESS_ABSENT, _gated)
                     if bn is not None else bool(sat))
        verdicts[r] = {"satisfied": satisfied, "grade": grade, "filler": filler,
                       "native": native, "why": "%s · %s" % (why, greason)}
        if _awake_on:
            # ready = satisfied 의 **별칭**(값 동일 — 새 판정이 아니다) · awake = 새 축.
            verdicts[r]["ready"] = satisfied
            verdicts[r]["awake"] = verdict_awake_from(grade, satisfied, _awake_grade_name)
    return verdicts, roster


class VerdictDeficit(tuple):
    """`_shared_verdict_deficit` 의 반환 — **길이 2** 튜플 `(has, why)` + `.axes` 부가(U-25 1단).

    ★왜 3원소 튜플이 아닌가(판정 완화가 아니라 **호환 확장**이다): 이 반환을 그대로 2원소로
      푸는 소비자가 이 파일 **밖에** 있다 —
        · `javis_bootstrap._shared_verdict_deficit`(위임 래퍼 — 반환을 그대로 통과시킨다)
        · `javis_bootstrap.py` `_team_has_deficit` · 같은 파일 `--self-test` 2곳
        · `tests/test_seat_latch_negation.py` 3곳(정본을 **직접** 2원소로 푼다)
        · `tests/run_bootstrap_health.py` H-PRED-1 · H-SEAT-4AXIS
      길이 3 으로 늘리면 `has, why = f(...)` 가 전부 `ValueError` 로 죽는다. 그건 부트 ④ 의
      결손 산출이 죽는다는 뜻이고, 결손 산출이 죽으면 `cys boot` 호출 여부를 판정할 수 없다 —
      이 저장소가 실제로 사고를 낸 자리다. 그래서 **길이·동등성·인덱싱은 종전 그대로 두고**
      (`f(...) == (True, "…")` 도 여전히 참) 새 축은 속성으로만 얹는다.
      하드 3원소 승격은 위 소비자들을 **같은 커밋에서 함께 옮길 때**(2단)만 가능하다 —
      핀을 지우는 것이 아니라 이사시키는 조건이다.
    ★구 팩 스큐: 폴백(`javis_bootstrap._shared_verdict_deficit_fallback`)은 평범한 2원소
      튜플을 낸다. 그래서 소비자는 `getattr(r, "axes", None)` 로 읽어야 하고, 그 `None` 은
      **미측정**이지 '각성 없음'이 아니다."""

    # ★`__slots__` 를 쓰지 않는다: 가변길이 불변 내장(tuple)의 서브타입은 비어있지 않은
    #   `__slots__` 를 지원하지 않아 **import 시점에 TypeError** 로 모듈이 통째로 죽는다.
    #   (그 실패는 조용하지 않다 — 실측으로 확인하고 `__dict__` 경로로 되돌렸다.)

    def __new__(cls, has, why, axes=None):
        self = tuple.__new__(cls, (has, why))
        self.axes = axes
        return self

    @property
    def has(self):
        """결손 존재 여부(bool) | None(판정 불가) — `self[0]` 의 이름 있는 접근자."""
        return self[0]

    @property
    def why(self):
        """판정 사유 문자열 — `self[1]` 의 이름 있는 접근자."""
        return self[1]


def _shared_verdict_deficit(status, requery=None, tick_s=None, detect=None, agents=None):
    """★부트 경로 전용 결손 산출(W-B1 ③) — (결손 bool, 사유) | (None, 소비불가 사유).

    check_verdicts(⑤check 의 판정 코어)를 **소비만** 하고 그 satisfied 를 재정의하지 않는다.
    ⑤check 와의 유일한 의도적 차이 = **unknown 등급의 계상 방향**:
      · ⑤check: unknown = 충족측(fail-open — check 는 파괴 행위가 없고, 콜드스타트 창
        (watchdog 첫 틱 전 = 전 좌석 unknown)에서 적색을 내면 위경보·exit 6 라이브락이다)
      · 결손 산출(여기): unknown = **시한부 해소 후 잔존 시 결손**(스폰측 fail-open —
        `cys boot` 호출을 유도한다. 죽었는데 프로브만 실패한 좌석이 '충족'으로 접혀 boot 가
        영영 생략되는 잔여 B3 를 닫는다. 중복 스폰은 boot 락 + `cys boot` 자체의 Unknown
        시한부 해소 + seat_death_confirmed 죽음확정 게이트가 3중으로 방어한다).
    ★check_verdicts 본체에 넣지 않는 이유(감사 확정): 결손 판정과 ⑤check 가 같은 함수라
      **동시에** 뒤집혀, 데몬 콜드스타트 창에서 노드가 다 살아 있는데도 ⑤check 실패 →
      exit 6 라이브락이 된다. 그래서 갈래는 여기(결손 산출 전용 함수)다 — ⑤ satisfied 불변.

    시한부 해소는 `javis_boot_node.resolve_unknown_for_spawn`(워치독 1주기 대기 → 재조회 1회
    → 잔존 불명 = 결손 취급)을 **그대로 소비**한다 — `cys boot` 스폰 경로가 이미 쓰는 규약과
    동일(신술어 발명 금지). 대기 1주기는 **역할 수와 무관하게 1회**다(재조회 status 공유 —
    unknown 좌석이 N 개라고 5s×N 을 태우면 부트 경로 예산이 계약 없이 부푼다).

    ★소비 배선 현황(정직 표기 · 2026-08-21 배선 완료 · W-B3): 이 함수가 **정본**이고
      소비자는 `javis_bootstrap._shared_verdict_deficit` 위임 래퍼다(④ boot 호출 생략 판정).
      bootstrap 의 로컬 구현은 `_shared_verdict_deficit_fallback` 으로 개명돼 **구 팩 스큐
      (이 함수 부재·import 실패·위임 예외) 전용 폴백**으로만 남았고, 폴백 발동은 stderr 1줄로
      고지된다(조용한 강등 금지). 배선 시 주의 2건은 **둘 다 이행 완료**다:
      ①반환 계약 (bool|None, 사유) 3자(정본·래퍼·폴백) 동일 — 실측 대조 완료.
      ②run_bootstrap_health H-PRED-1 의 '결손↔check 차분 0' 계약은 seat_unknown corpus 의
      **의도된 차분**(check 충족 vs 결손>0)을 예외로 두도록 개정됐고, 배선 실재·폴백 실재·
      ⑤check satisfied 불변을 그 검체가 함께 핀한다(소비자 0 재발 시 적색).

    requery/tick_s 는 밀폐 테스트 주입(기본: cys_status 재조회 · 워치독 1주기 대기).
    ★detect/agents 주입(2026-08-22 적대검증 중대④): `check_verdicts` 가 이미 갖고 있던 밀폐
      주입 규약을 **형제 소비자에게도 뚫는다**. 이 경로만 주입이 막혀 있어서, 형제 소비자
      `javis_bootstrap._shared_verdict_deficit` 을 쓰는 `javis_bootstrap.py --self-test` 가
      **agy·codex 가 없는 깨끗한 기계에서 항상 FAIL** 했다(실측: 빈 HOME → exit 1). 그 FAIL 이
      뒤따르는 단언들보다 앞이라 신규 커버리지가 통째로 실행조차 되지 않았다.
      미주입=None 이면 종전과 완전히 같은 실감지 경로다 — **프로덕션 거동 불변**.

    ★(U-25 1단) 반환은 `VerdictDeficit` — **길이 2 그대로**(`has, why = …` 무접촉)이고
      `.axes` 로 완주 2축 집계가 따라온다. 결손 값(`has`)은 축 on/off 로 **바뀌지 않는다**:
      이 단계에서 awake 는 관측일 뿐 결손 판정에 참여하지 않는다(무동작 계약 · `--self-test`
      가 축 on/off 동치를 핀한다). 판정 자체가 불가능했던 경로는 `.axes` 도 **None(미측정)**
      이다 — 빈 집계를 내면 '재어 보니 이상 없음'이라는 거짓 초록이 된다."""
    bn = _boot_node()
    try:
        verdicts, _roster = check_verdicts(status, detect=detect, agents=agents)
    except Exception as e:
        return VerdictDeficit(None, "check_verdicts 소비 불가(%s: %s)"
                              % (type(e).__name__, e))
    if not verdicts:
        return VerdictDeficit(None, "check_verdicts 빈 판정(로스터 산출 실패)")
    axes = verdict_axes(verdicts)
    missing = [r for r, v in verdicts.items() if not v.get("satisfied")]
    if missing:
        return VerdictDeficit(
            True, ("공유 판정 결손(의무 %s / 부재 %s) — 결손 존재 [신호=check_verdicts 동일]"
                   % (", ".join(verdicts), ", ".join(missing))), axes)
    unknowns = [(r, v.get("filler") or r) for r, v in verdicts.items()
                if v.get("grade") == (bn.LIVENESS_UNKNOWN if bn is not None else "unknown")]
    if unknowns and bn is not None:
        # 워치독 1주기 대기·재조회는 **전 역할 공유 1회**(첫 역할만 tick 대기, 이후 0) —
        # 재조회 결과를 메모해 같은 status 로 전 unknown 을 재판정한다.
        fresh = {}

        def _requery():
            if "st" not in fresh:
                fresh["st"] = requery() if requery is not None else cys_status()
            return fresh["st"]

        residual = []
        for i, (req_role, seat_role) in enumerate(unknowns):
            grade, why = bn.resolve_unknown_for_spawn(
                seat_role, _requery, tick_s=(tick_s if i == 0 else 0))
            if grade == bn.LIVENESS_ABSENT:
                residual.append("%s(%s)" % (req_role, why))
        if residual:
            return VerdictDeficit(
                True, ("부트 경로 unknown 결손(판정불가 잔존: %s) — 결손 존재 "
                       "[⑤check satisfied 는 불변·시한부 해소=resolve_unknown_for_spawn]"
                       % "; ".join(residual)), axes)
        return VerdictDeficit(
            False, ("공유 판정 충족(의무 %s 전원 — unknown %d건 전부 시한부 해소로 생존 확인)"
                    " — 결손 0(재선언) [신호=check_verdicts+unknown 시한부 해소]"
                    % (", ".join(verdicts), len(unknowns))), axes)
    # ★등급명은 리터럴이 아니라 정본 상수를 쓴다(무음 실패 방지): 정본이 개명되면 리터럴
    #   비교는 **조용히 항상 False** 가 돼 '생존추정 고지'가 통째로 사라진다 — 적색도 예외도
    #   없이 진단만 없어진다. 구 팩 스큐(상수 부재)에서만 종전 리터럴로 폴백한다(값 동일).
    _presumed_grade = getattr(bn, "LIVENESS_PRESUMED", "alive_presumed") if bn is not None \
        else "alive_presumed"
    presumed = [r for r, v in verdicts.items()
                if v.get("satisfied") and v.get("grade") == _presumed_grade]
    note = ("" if not presumed
            else " · 생존추정(각성 미확인) %s — 재각성 권장이나 결손 아님" % ", ".join(presumed))
    return VerdictDeficit(
        False, ("공유 판정 충족(의무 %s 전원) — 결손 0(재선언)%s [신호=check_verdicts 동일]"
                % (", ".join(verdicts), note)), axes)


# ─────────────────── (부트 v2 §2-9) check exit 표 · ACK 축 · 주소 게이트 ───────────────────
# ★exit 표는 **보존 + 추가**다(명세 §4 · K3 계약 추가-only). 값을 이름으로 드러내는 이유는
#   두 가지다: ①`2`(측정불가)가 리터럴로만 존재하면 "1 미달과 무엇이 다른가"가 코드에서
#   사라진다 — 이 파일의 `_check_unknown_payload` 가 지키는 계약(측정 없음 ≠ 측정 결과)이
#   곧 그 차이다. ②새 코드 `12` 가 기존 코드와 **같은 표**에 산다는 사실을 기계가 볼 수 있다.
CHECK_EXIT_READY = 0            # 필수 전원 ready ∧ (측정됐다면) ACK 확인
CHECK_EXIT_MISSING = 1          # ready 미달(부재·관문보류·주소 미해소)
CHECK_EXIT_UNJUDGEABLE = 2      # ★보존 — 판정 불가(데몬 소실 등). 통과도 실패도 아니다
CHECK_EXIT_ACK_PENDING = 12     # ★신설 — ready 는 전원 충족인데 각성 ACK 미확인
CHECK_EXIT_USAGE = 64           # ★사용 오류(argparse) — **측정불가(2)와 다른 사건**이다


class UsageExitParser(argparse.ArgumentParser):
    """사용 오류 exit 를 **호출 대상별로** 정하는 파서(부트 v2 명세 §4 잠근 exit 표 · R1 codex #3).

    ★왜 `check` 에서 기본값 2 를 쓰면 안 되는가: **그 명령에서** `2` 는 **판정 불가**(데몬
      소실·status 수집 실패)라는 확정된 의미를 갖는다. argparse 기본값도 2 라서, 오타 하나가
      '데몬이 죽었다'와 같은 코드로 나가고 소비자는 `cys ping` 을 확인하는 **틀린 처방**을 탄다.
      실제로 `javis_bootstrap` ⑤ 는 exit 2 를 보면 ping 을 한 번 더 치고 '팩 결손 가능성'을
      진단한다 — 인자 오타에 그 진단이 붙는다. 두 사건은 처방이 정반대이므로 코드도 갈라야 한다.
    ★그러나 그 충돌은 **`check` 에만 있다**(R2 codex #3 major). `review-prompt`·`task-prompt` 등
      다른 명령의 2 는 판정 불가라는 의미를 갖지 않으므로, 64 로 바꾸면 **범위 밖 계약 변경**이고
      기존 소비자가 기대하던 값을 조용히 뺏는다. 그래서 기본값은 **종전 argparse 그대로 2**이고,
      `check` 를 향한 호출만 64 로 올린다(최상위 오타·형제 서브커맨드 무영향).
    ★`--help`(exit 0)와 정상 종료는 건드리지 않는다 — `error()` 경로만 이 값을 쓴다.
    ★왜 파서 인스턴스 플래그가 아니라 **argv 판별**인가(실측): argparse 의 서브파서는 남는
      토큰을 extras 로 **위로 올리고** 최상위 `parse_args` 가 "unrecognized arguments" 로
      종료시킨다. 즉 `check --오타` 의 오류 **주체는 check 파서가 아니라 최상위 파서**다 —
      `ck.usage_exit = 64` 만으로는 정작 그 갈래가 안 잡힌다(rc 2 로 떨어지는 것을 실측했다).
      그래서 "이 호출이 **어느 서브커맨드를 향했는가**"로 판별한다."""

    def error(self, message):
        self.print_usage(sys.stderr)
        self.exit(usage_exit_code(sys.argv[1:]), "%s: error: %s\n" % (self.prog, message))


def usage_exit_code(argv):
    """사용 오류 exit 코드 — **`check` 를 향한 호출만 64**, 그 밖은 종전 argparse **2**(순수 함수).

    순수 함수로 빼는 이유: 검체가 프로세스를 띄우지 않고 argv 조합을 직접 먹여 경계를 잴 수 있다
    (그리고 이 규칙이 한 곳에만 적힌다). 판별 = **첫 위치인자**(서브커맨드 자리)."""
    for a in argv:
        if not a.startswith("-"):
            return CHECK_EXIT_USAGE if a == "check" else 2
    return 2                        # 서브커맨드 없음(최상위 오타·플래그만) = 종전 2


def ack_axis_enabled(status):
    """ACK 축이 **측정 가능한가** — 스위치 SOT 는 데몬이다(명세 §5).

    ★왜 자체 env 노브를 만들지 않는가: 명세 §5 가 "훅·GUI·감독자 **셋 다 이 값을 읽는다**
      (각자 env 판독 금지)"로 스위치 소유를 데몬 하나에 묶었다. check 가 자기 env 를 따로
      보면 같은 기계에서 훅은 v2, check 는 v1 인 **반쯤 켜진 조합**이 생기고, 사고 순간에
      사람이 그 조합을 되돌리지 못한다(같은 파일 `awake_axis_enabled` 의 BLOCK-3 교훈).
    ★단 마스터 킬스위치(`CYS_BOOT_GATES=0`)만은 형제 게이트와 동일하게 우선한다 — 그것이
      이 팩의 '전부 되돌린다' 단일 손잡이다.
    ★데몬이 키를 아예 노출하지 않으면(구 데몬·부트 v2 미배선) **축은 꺼진 것으로 본다**.
      키 부재를 '켜짐'으로 읽으면 오늘 모든 기계에서 ACK 가 미측정인 채 12 가 쏟아진다."""
    if os.environ.get(BOOT_GATES_ENV) == "0":
        return False
    return bool((status or {}).get("boot_v2_enabled"))


def _row_ack_state(row):
    """데몬 표 행 → "ok" | "pending" | **None(미측정)**. 순수 함수.

    ★`ack_nonce_ok`(명세 §2-8)는 3상이다: True=논스 대조 성공 · False=arm 됐는데 미확인 ·
      **키 부재/null=측정 자체가 없었다**. null 을 False 로 접으면 부트 v2 가 반쯤 깔린
      기계에서 정상 팀이 전부 ACK 미확인으로 집계된다 — 같은 파일 awake 축의 BLOCK-4 형."""
    if not isinstance(row, dict) or "ack_nonce_ok" not in row:
        return None
    v = row.get("ack_nonce_ok")
    if v is None:
        return None
    return "ok" if v else "pending"


def ack_axis(status, verdicts, roster):
    """★(부트 v2 §2-9) 리뷰어 각성 ACK 축 — 순수 함수(status·판정만 · 데몬 왕복 0).

    반환 {"axis": bool, "pending": [role]|None, "ok": [role]|None, "unmeasured": [role]|None}

    · `axis=False`(스위치 off·구 데몬)면 나머지 셋은 전부 **None** 이다. 빈 목록으로 두지
      않는 이유는 이 파일이 `awake_pending` 에서 이미 밝힌 것과 같다 — 빈 목록은 "재어 보니
      전원 ACK"라는 **거짓 초록**이고, 측정 불능은 통과가 아니다.
    · 대상은 **리뷰어 역할**뿐이다(명세 [가정 A]: Claude 좌석은 결정론 ACK, 리뷰어만
      degraded terminal 을 정상으로 인정하되 리뷰 게이트를 막는다). 로스터가 실충전자를
      알려주므로 대체 좌석(reviewer-claude-N)도 그 이름의 행에서 읽는다.
    · ready 미충족 역할은 아예 세지 않는다 — 그쪽은 `ready_missing` 이 말하는 **다른 사실**
      (좌석이 없다)이고, 없는 좌석의 ACK 를 pending 이라 부르면 처방이 겹쳐 뒤집힌다.
    """
    reviewer_roles = [e["role"] for e in (roster or []) if e.get("role") in (verdicts or {})]
    if not ack_axis_enabled(status):
        return {"axis": False, "pending": None, "ok": None, "unmeasured": None}
    rows = {}
    for s in (status or {}).get("surfaces", []):
        if s.get("role") and not s.get("exited"):
            rows.setdefault(s.get("role"), s)
    pending, ok, unmeasured = [], [], []
    for r in reviewer_roles:
        v = verdicts.get(r) or {}
        if not v.get("satisfied"):
            continue
        state = _row_ack_state(rows.get(v.get("filler") or r))
        (ok if state == "ok" else pending if state == "pending" else unmeasured).append(r)
    return {"axis": True, "pending": pending, "ok": ok, "unmeasured": unmeasured}


def check_exit_code(axes, ack):
    """★exit 단일 정의 — 사람용 경로와 `--json` 이 **같은 함수**로 코드를 만든다.

    두 벌로 적으면 한쪽만 12 를 배우는 드리프트가 생긴다(이 파일이 `ready_missing`·`gated`
    를 표현 이전으로 끌어올린 것과 같은 이유). 우선순위: ready 미달(1) > ACK 미확인(12) > 0.
    ready 가 미달인데 12 를 내면 '팀이 섰다'는 거짓이 실린다 — 축의 계급을 뒤집지 않는다."""
    if axes.get("ready_missing"):
        return CHECK_EXIT_MISSING
    if (ack or {}).get("pending"):
        return CHECK_EXIT_ACK_PENDING
    return CHECK_EXIT_READY


def ack_remedy(roles):
    """ACK 미확인 좌석의 **실재하는** 처방 1줄(순수 함수).

    ★명세 §3-2 는 처방으로 `javis_boot_node.py --role <r> --verify` 를 적었으나 그 플래그는
      실재하지 않는다(javis_boot_node.py 의 argparse 실측 — --role/--agent/--reclaim/
      --self-test/--json/--idle/--timeout 뿐). 없는 명령을 처방으로 내면 이 파일이 U-10 에서
      스스로 금지한 **거짓 처방**이 된다. 그래서 실재 경로 둘로 적는다."""
    if not roles:
        return ""
    agents = []
    for r in roles:
        a = next((ag for role, ag, _p in BOOT_PLAN if role == r), None)
        agents.append("javis_boot_node.py --role %s%s" % (r, (" --agent %s" % a) if a else ""))
    return ("javis_orchestra.py boot-reviewers (감지·대체 폴백 포함) 또는 %s"
            % " · ".join(agents))


def addr_registry_roles():
    """★역할 **주소 레지스트리** — `cys list`(surface.list RPC) 비종료 행의 role 집합 | **None(미측정)**.

    ★생존 판정과 **다른 자료원**이어야 하는 이유(R1 codex #1 blocking): 종전 구현은
      `live_role_names(status)` 를 다시 봤다 — `check_verdicts` 가 슬롯을 해소할 때 쓴 **바로 그
      집합**이다. 같은 집합을 두 번 보면 불일치가 구조적으로 발생할 수 없고, 게이트는 실경로에서
      **도달 불가**가 되며 검체는 불가능한 중간값을 주입해야만 적색이 나는 **공허한 통과**가 된다.
      주소성의 진짜 오라클은 `cys send --to <역할>` 이 쓰는 **좌석 레지스트리**(`surface.list`)이고,
      그것은 `cys status --json`(프로세스 표 스냅샷)과 **다른 RPC·다른 직렬화**다. 둘이 갈리는
      순간이 정확히 "좌석은 살아 있는데 주소가 없다"이며 이 게이트가 잡아야 할 상태다.
    ★파서를 새로 쓰지 않고 `javis_boot_node.cys_list_rows` 를 소비한다 — 같은 표를 두 벌로 읽으면
      그 사본이 곧 다음 드리프트다(이 파일이 반복해서 경계하는 형상).
    ★**성공한 빈 결과 ≠ 측정 실패**(R2 codex #1 blocking). 종전 구현은 `cys_list_rows()` 의
      `[]` 하나로 두 사실을 받았다 — 그 함수는 rc≠0 에도 `[]` 를 내므로 "레지스트리가 비었다"와
      "재지 못했다"가 **구분 불가**였고, 보수적으로 둘 다 미측정으로 접었다. 그 결과 **주소
      레지스트리가 통째로 비어 있어도 check 가 READY/0** 을 냈다 — 이 게이트가 가장 크게
      발화해야 할 상태(전 좌석 주소 소실)에서 정확히 침묵한 것이다. 성공했는데 행이 0 이면
      그것은 **측정된 빈 집합**이고, satisfied 인 요건은 전부 주소 미해소가 맞다.
    반환: `None` = **미측정**(공유 모듈 소비 불가 · 구 팩 스큐 · `cys list` rc≠0) ·
          `set()` = **측정된 빈 레지스트리**(결손 — 전원 addr_unresolved) · 그 밖 = 역할 집합."""
    bn = _boot_node()
    if bn is None:
        return None
    probe = getattr(bn, "cys_list_probe", None)
    if probe is None:                 # 구 팩(분리 이전 boot_node) — 가를 수 없으면 미측정이 옳다
        return None
    try:
        ok, rows = probe()
    except Exception:
        return None
    if not ok:                        # ★명령 실패만 미측정이다(빈 결과는 아래로 내려간다)
        return None
    return {r.get("role") for r in rows if r.get("role") and r.get("exited") is False}


def addr_unresolved_roles(registry, verdicts):
    """★(부트 v2 §2-9) **역할 주소 resolve 게이트** — 순수 함수(입력 = 레지스트리 집합).

    슬롯이 해소돼 satisfied 인 요건이라도, 데몬 표에 **그 실충전자 이름을 `role` 로 가진
    비종료 행**이 없으면 `cys send --to <역할>` 이 닿지 않는다. 좌석이 살아 있다는 사실과
    그 좌석에 **주소로 배달할 수 있다**는 사실은 다른 명제이고, 후자가 거짓인 채 READY 를
    내면 위임 티켓이 허공으로 간다(배달 0인데 발신 성공).

    ★게이트를 `check_verdicts` 가 아니라 여기(check 소비 지점)에 두는 이유: 같은 판정 함수를
      javis_bootstrap 결손 판정·wakeup zombie 가드·reclaim 이 공유한다. 그쪽의 satisfied 를
      함께 뒤집으면 주소 등록이 잠깐 늦은 좌석 위에 중복 스폰이 얹힌다(자가치유가 아니라
      자가교란). 명세 §2-9 도 이 게이트를 `check` 항목 아래 둔다.
    ★`registry is None`(미측정)이면 **빈 목록**이다 — 재지 못한 것을 결손으로 접지 않는다(이 파일
      exit 2 계약과 같은 계급). 호출부가 그 사실을 라벨로 고지한다."""
    if registry is None:
        return []
    return [r for r, v in (verdicts or {}).items()
            if v.get("satisfied") and (v.get("filler") or r) not in registry]


def mark_addr_unresolved(verdicts, roles):
    """주소 미해소 역할을 **ready 미달로 접은** 새 판정 dict(순수 · 입력 무변조)."""
    if not roles:
        return verdicts
    out = {}
    for r, v in verdicts.items():
        if r in roles:
            v = dict(v)
            v["satisfied"] = False
            if "ready" in v:
                v["ready"] = False          # ready 는 satisfied 의 별칭 — 함께 접는다
            if "awake" in v:
                v["awake"] = False          # ready 아닌 좌석은 awake 가 성립하지 않는다
            v["why"] = "%s · addr_unresolved(데몬 표에 role %s 비종료 행 없음)" % (
                v.get("why", ""), v.get("filler") or r)
        out[r] = v
    return out


def _check_payload(verdicts, roster, alive_optional, axes, ack=None, why=None):
    """`check --json` 의 기계 판독 payload(순수 구성 — 부작용 0).

    ★1단 계약: `exit` 은 **ready 축**(종전과 완전히 동일)이고 `awake`·`awake_pending` 은
      **관측 필드**다. 소비자는 이 둘이 `null` 이면 **미측정**으로 읽어야 한다(축 off·구 팩
      스큐) — null 을 '각성 없음'으로 접으면 롤백 스위치가 기저보다 파괴적이 된다(BLOCK-4 형).
    ★사람용 경로의 대체 리뷰어 고지는 여기서 산문으로 다시 내지 않는다(stdout 은 JSON 1줄만
      이어야 기계 소비가 성립). 대신 `roster` 가 `native`·`substituted_for`·`reason` 을
      그대로 실어 나른다 — 강등이 조용히 사라지지 않는다."""
    return {
        "schema": "orchestra-check/v1",
        # ★exit 은 사람용 경로와 **같은 함수**가 만든다(check_exit_code) — 12 를 한쪽만
        #   배우는 드리프트 차단. 12 의 추가는 additive 다: 0/1/2 의 의미는 무변경이다.
        "exit": check_exit_code(axes, ack),
        "axis": axes["axis"],
        "ready": axes["ready"],
        "ready_missing": axes["ready_missing"],
        "gated": axes["gated"],
        "awake": axes["awake"],
        "awake_pending": axes["awake_pending"],
        "required": list(verdicts.keys()),
        "verdicts": verdicts,
        "roster": roster,
        "optional": {r: bool(alive_optional.get(r)) for r in OPTIONAL_ROLES},
        # ★기존 13필드는 **한 개도 지우지 않는다**(K3 추가-only). `why` 는 종전에도 있던
        #   필드이고 값만 채워진다(주소 미해소 사유) — 종전 경로에서는 여전히 null 이다.
        "why": why,
        # 14번째 — 부트 v2 §2-9 ACK 축. `pending`/`ok`/`unmeasured` 가 null 이면 **미측정**
        # (축 off·구 데몬)이지 '전원 ACK'가 아니다.
        "ack": ack,
    }


def _check_unknown_payload(why):
    """exit 2(**판정 불가**) 의 payload — 전 판정 필드가 `null` 이다.

    ★모듈 docstring 의 계약을 그대로 형상화한 것이다: exit 2 는 **노드에 대해 아무것도 말하지
      않는다**(데몬 소실을 '노드 미기동'으로 오귀속하면 처방이 뒤집힌다). 그래서 `ready` 를
      `false` 로 두지 않는다 — false 는 '재어 보니 안 섰다'는 **측정 결과**이고, 여기서는
      측정 자체가 없었다. 측정 불능은 어떤 게이트에서도 통과가 아니지만 실패 판정도 아니다.
    ★`--json` 인데 산문만 나가면 소비자의 `json.loads` 가 죽는다 — 그 죽음은 부트 체인이
      데몬 소실을 진단하지 못하는 순간과 정확히 겹친다. 그래서 이 경로도 JSON 을 낸다(사람용
      처방 문안은 stderr 로 보내 잃지 않는다)."""
    return {
        "schema": "orchestra-check/v1",
        "exit": 2,
        "axis": awake_axis_enabled(),
        "ready": None,
        "ready_missing": None,
        "gated": None,
        "awake": None,
        "awake_pending": None,
        "required": None,
        "verdicts": None,
        "roster": None,
        "optional": None,
        "why": why,
        # ★판정 불가에서는 ACK 도 **측정되지 않았다** — 스키마 모양을 맞추되 전부 null 이다.
        "ack": None,
    }


# ── check: 4종 의무 노드 생존 판정 ──
def cmd_check(args):
    status = cys_status()
    if status is None:
        _why = "[orchestra check] cys status 수집 실패(데몬 미가동?) — `cys ping` 확인 후 재실행"
        if getattr(args, "json", False):
            # ★`--json` 은 **전 exit 경로**에서 stdout 이 JSON 이어야 한다. 여기만 산문을 내면
            #   소비자의 json.loads 가 데몬 소실 순간에 죽는다 — 진단이 가장 필요한 순간이다.
            #   사람용 처방(`cys ping`)은 stderr 로 보내 잃지 않는다(조용한 강등 금지).
            print(json.dumps(_check_unknown_payload(_why), ensure_ascii=False, sort_keys=True))
            print(_why, file=sys.stderr)
            return 2
        print(_why)
        return 2
    # ★판정은 순수 함수(check_verdicts)에 있고 여기는 표현만 한다 — 같은 함수를 bootstrap 결손
    #   판정·wakeup zombie 가드·reclaim 이 소비하므로 판정 이원화가 구조적으로 불가능하다(A1 클래스).
    verdicts, roster = check_verdicts(status)
    # ★(부트 v2 §2-9) 역할 주소 resolve 게이트 — 슬롯이 해소돼도 그 이름의 비종료 행이
    #   데몬 표에 없으면 주소 배달이 불가능하다. 게이트는 **check 한정**이다(위 함수 주석).
    _addr_registry = addr_registry_roles()
    unresolved = addr_unresolved_roles(_addr_registry, verdicts)
    verdicts = mark_addr_unresolved(verdicts, unresolved)
    required = list(verdicts.keys())
    alive_optional = live_roles(status)
    # ★(U-25 1단) 분류를 **표현 이전으로** 끌어낸다. 종전엔 missing·gated 를 아래 print 루프
    #   안에서 만들었다 — 같은 규칙을 사람용·기계용 두 벌로 적지 않기 위한 것이고, 목록의
    #   값·순서(요건 순서)는 종전과 동일하다(사람용 출력 바이트 무변경).
    axes = verdict_axes(verdicts)
    # ★(부트 v2 §2-9) ACK 축 — 순수 함수(추가 데몬 왕복 0 · 관찰 멱등 화이트리스트 불변).
    ack = ack_axis(status, verdicts, roster)
    missing, gated = axes["ready_missing"], axes["gated"]
    _why = ("addr_unresolved: %s" % ", ".join(unresolved)) if unresolved else None
    if getattr(args, "json", False):
        # ★기계 소비 전용 경로: 사람용 산문('READY' 토큰 포함)은 **한 줄도 내지 않는다**.
        #   디렉티브·C03 핀이 인용하는 문안은 아래 기본 경로에 그대로 있다.
        #   ★`getattr` 기본값이 필요한 이유: `javis_idempotency._spy_cmd_check` 가 속성이 없는
        #     빈 Args 로 이 함수를 부른다(관찰 멱등 negative assertion). `args.json` 직접
        #     참조는 그 검체를 AttributeError 로 죽인다.
        print(json.dumps(_check_payload(verdicts, roster, alive_optional, axes, ack, _why),
                         ensure_ascii=False, sort_keys=True))
        return check_exit_code(axes, ack)
    print("LLM orchestrating 노드 점검 (4종 의무 + grok 선택):")
    # 리뷰어 대체 고지(2026-06-14 — 정직한 라벨링: 보편적이나 벤더 다양성은 약함)
    for e in roster:
        if not e["native"]:
            print("  ⚠ %s 미감지(%s) → %s(Claude 대체) — 보편적이나 벤더 다양성 약함, "
                  "페르소나/렌즈/익명화로 보완(REVIEWER_DIRECTIVE §6)"
                  % (e["substituted_for"], e["reason"], e["role"]))
    # ★missing·gated 는 위 `verdict_axes` 가 이미 산출했다(값·순서 동일) — 여기서는 표현만 한다.
    for r in required:
        v = verdicts[r]
        if not v["satisfied"]:
            # ★(U-10) 제4 등급은 '미기동'이 아니다: 좌석도 프로세스도 살아 있는데 첫기동 관문
            #   (테마·로그인방식·OAuth·폴더신뢰·면책·새기능안내)에 갇혀 입력을 못 받는 상태다.
            #   여기서 "→ `cys boot` 로 기동하라"고 적으면 **거짓 처방**이다(boot 은 이 좌석을
            #   스폰도 회수도 하지 않는다 — 그게 옳은 동작이다). 사람이 관문을 한 번 통과시켜야
            #   한다. 미충족 계상·exit 계약은 **그대로**(1) 두고 라벨과 처방만 정확하게 만든다.
            if r in unresolved:
                # ★'미기동'이라 적으면 거짓 처방이 된다(프로세스는 살아 있다) — U-10 과 같은 계급.
                print("  ✗ %s — 역할 주소 미해소 (addr_unresolved · %s)" % (r, v["why"]))
            elif r in gated:
                print("  ✗ %s — 첫기동 관문 보류 (%s)" % (r, v["why"]))
            else:
                print("  ✗ %s — 미기동 (%s)" % (r, v["why"]))
            continue
        # ★B2 실충전자 라벨링 — 대체 좌석이 슬롯을 채웠으면 그 사실을 숨기지 않는다.
        fill = "" if v["native"] in (True, None) or v["filler"] == r else \
               " ← 실충전자 %s(대체)" % v["filler"]
        if v["grade"] == _awake_grade():
            print("  ✓ %s — 각성 확정(%s)%s" % (r, v["why"], fill))
        elif v["grade"] == "unknown":
            print("  ✓ %s — 좌석 판정불가(프로브 실패 — 적색 아님·재확인 권장)%s" % (r, fill))
        else:
            # agent_alive 단독·좌석 점유·quiet_but_alive — 각성 확정이 아니다(B6 강등 라벨).
            print("  ✓ %s — 생존추정(각성 미확인 · 재각성 권장: %s)%s" % (r, v["why"], fill))
    for r in OPTIONAL_ROLES:
        print("  %s %s — %s" % ("✓" if alive_optional.get(r) else "·", r,
                                "생존" if alive_optional.get(r) else "미설치/미기동(선택)"))
    if missing:
        # ★B1 정책 열 소비: 부재가 전부 Degrade(리뷰어)면 처방은 boot-reviewers(대체 폴백 포함)다.
        only_degrade = all(plan_policy(m) == FAIL_DEGRADE for m in missing)
        howto = ("javis_orchestra.py boot-reviewers (리뷰어 감지·자동 폴백)" if only_degrade
                 else "cys boot")
        print("종합: 필수 %d/%d 생존 — 부재: %s → `%s`로 기동하라"
              % (len(required) - len(missing), len(required), ", ".join(missing), howto))
        if gated:
            # ★(U-10) 관문 보류는 기동 명령으로 풀리지 않는다 — 정직한 처방을 한 줄 더 얹는다.
            print("  ※ 관문 보류(%s): 기동 명령으로 풀리지 않는다. 해당 pane 에서 첫기동 관문을 "
                  "사람이 1회 통과시킨 뒤 재부트하라 — 좌석·프로세스는 살아 있다"
                  "(`cys read-screen --surface <ref>` 로 화면 확인)." % ", ".join(gated))
        if unresolved:
            print("  ※ 역할 주소 미해소(%s): 좌석·프로세스는 살아 있으나(status 기준) **좌석 "
                  "레지스트리(`cys list`)** 에 그 role 을 가진 비종료 행이 없다 — "
                  "`cys send --to <역할>` 이 닿지 않는다(위임 티켓이 "
                  "허공으로 간다). `cys list` 의 role 열을 확인하고 해당 노드에서 "
                  "`cys claim-role <역할>` 로 주소를 재등록하라 — 기동 명령으로는 풀리지 않는다."
                  % ", ".join(unresolved))
    elif ack["pending"]:
        # ★(부트 v2 §2-9) ready 는 전원 충족인데 각성 ACK 만 미확인이다.
        print("종합: %d종 의무 노드 전부 생존(ready) — 그러나 각성 ACK 미확인: %s"
              % (len(required), ", ".join(ack["pending"])))
        print("  ※ 부트 완주는 막지 않는다(⑤check 소비자는 12 를 0 으로 접는다) — 막히는 것은 "
              "**리뷰 게이트**(review-prompt·round-init)뿐이다. 처방: %s"
              % ack_remedy(ack["pending"]))
    else:
        if _addr_registry is None:
            # 주소 레지스트리를 재지 못했다 — 초록으로도 적색으로도 접지 않고 사실만 남긴다.
            print("  · 역할 주소 레지스트리 미측정(`cys list` 판독 불가) — 주소성 축은 이번 "
                  "판정에 참여하지 않았다(미측정은 '전원 주소 해소'가 아니다).")
        if ack["axis"] and ack["unmeasured"]:
            # 축은 켜졌는데 행에 ack 필드가 없다 = 부분 배포. **미측정을 초록으로 접지 않는다**.
            print("  · 각성 ACK 미측정(%s) — 데몬 표에 ack 필드가 없다(부분 배포·스큐). "
                  "미측정은 '전원 ACK'가 아니다." % ", ".join(ack["unmeasured"]))
        print("종합: %d종 의무 노드 전부 생존 — LLM orchestrating READY" % len(required))
    # ★exit 은 **한 곳**에서만 만든다 — 사람용 경로가 규칙을 다시 적으면 `--json` 과 갈린다
    #   (음성 대조 검체가 실제로 그 사본을 잡아냈다). 표현은 위에서, 판정은 여기서.
    return check_exit_code(axes, ack)


# ── boot-reviewers: 리뷰어 감지→기동, 미감지 시 Claude 대체 자동 폴백(멈춤 없음) ──
# ─────────────────── A12: 호출 exit 분류 (transient vs permanent) ───────────────────
# ★재감사 A12: 674행 '죽은 초기화'가 설계 의도 소실의 물증이었다 — 모든 비0 을 뭉개 재시도하면
#   영구 실패(스크립트 부재·인터프리터 깨짐)를 24회 재시도로 태우고 정확한 처방을 잃는다.
#     2   = 치명(데몬 다운·인자 오류)   → **영구**: 즉시 fail + 정확 처방(재시도 금지)
#     127 = 명령/스크립트 부재          → **영구**: 즉시 fail + 설치·경로 처방(재시도 금지)
#     124 = timeout(부트가 느림)        → **transient**: 재시도 가치 있음
#     3   = boot_node 'held'(A4578 S1: held_login_folder — 데몬이 좌석을 보류) → **영구**: 재시도·대체 폴백 금지
#     그 밖 비0(1 등) = 실측 미확정      → transient(보수 — 종전 동작 보존)
EXIT_CLASS_PERMANENT = "permanent"
EXIT_CLASS_TRANSIENT = "transient"
EXIT_CLASS_OK = "ok"
BOOT_NODE_EXIT_HELD = 3   # A4578 S1: javis_boot_node exit 3 = held (its own outcome: neither awake nor failed)


def classify_call_exit(rc, target="호출"):
    """순수 판정: 서브프로세스 rc → (class, 처방). class ∈ ok|permanent|transient."""
    if rc == 0:
        return EXIT_CLASS_OK, "성공"
    if rc == 2:
        return EXIT_CLASS_PERMANENT, (
            "%s 치명(exit 2 — **판정 불가**: 데몬 다운·status 수집 실패): 재시도는 무의미하다. "
            "`cys ping` 으로 데몬을 확인하라(인자 오류는 exit %d 로 따로 나온다)."
            % (target, CHECK_EXIT_USAGE))
    if rc == CHECK_EXIT_USAGE:
        return EXIT_CLASS_PERMANENT, (
            "%s 사용 오류(exit %d — 인자·서브커맨드 오타): 재시도는 무의미하다. "
            "`--help` 로 인자를 확인하라(데몬 문제가 아니다 — `cys ping` 은 처방이 아니다)."
            % (target, CHECK_EXIT_USAGE))
    if rc == 127:
        return EXIT_CLASS_PERMANENT, (
            "%s 부재(exit 127 — 스크립트/인터프리터 없음): 재시도는 무의미하다. "
            "팩 경로(CYS_PACK_DIR)와 python 해소를 점검하라." % target)
    if rc == BOOT_NODE_EXIT_HELD:
        # A4578 S1 (head ruling R1 + review round 2): javis_boot_node exit 3 = the daemon HOLDS this seat (its login folder is
        #   unknown; the daemon said so once). A retry or a Claude substitute gets the same refusal.
        return EXIT_CLASS_PERMANENT, (
            "%s held(exit 3 — held_login_folder: 로그인 폴더를 몰라 데몬이 좌석을 보류): 재시도는 무의미하다. "
            "이 좌석을 시작하는 명령은 데몬의 보류 알림이 알려 주고, 어느 폴더로 시작할지는 오너가 정한다."
            % target)
    if rc == 124:
        return EXIT_CLASS_TRANSIENT, "%s timeout(exit 124) — 예산 내 재시도 가치 있음" % target
    return EXIT_CLASS_TRANSIENT, "%s 실패(exit %s) — 실측 미확정, 보수적으로 재시도 대상" % (target, rc)


def _boot_node_outer_timeout():
    """_boot_one_node 가 씌우는 외부 상한 — javis_budget 파생(하드코딩 금지·B9 역전 해소)."""
    try:
        import javis_budget as _b
        return float(_b.boot_node_outer_s())
    except Exception:
        return 130.0


def _boot_one_node(role, agent, timeout=None):
    """javis_boot_node.py 로 단일 노드 결정론 부트 → (ok, rc, exit_class, 처방).

    ★B9 데드라인 전파: 외부 상한을 javis_budget 에서 파생하고 **같은 예산을 `--timeout` 으로
      하위에 전달**한다. 종전엔 외부 130s 가 내부(90s + 데드라인 무시 서브프로세스 80s)를 넘지
      못해 정상 진행 중인 부트를 잘랐다(예산 역전 2/3).
    ★A12: rc 를 분류해 영구 실패는 재시도하지 않고 처방을 낸다.
    """
    outer = float(timeout) if timeout else _boot_node_outer_timeout()
    inner = max(10.0, outer - 12.0)      # 하위 데드라인 < 외부 상한(잔여 granularity 확보)
    bn = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_boot_node.py")
    if not os.path.isfile(bn):
        cls, why = classify_call_exit(127, "javis_boot_node.py")
        return False, 127, cls, why
    try:
        r = subprocess.run([sys.executable, bn, "--role", role, "--agent", agent,
                            "--timeout", "%.0f" % inner], timeout=outer)
        rc = r.returncode
    except subprocess.TimeoutExpired:
        rc = 124
    except Exception:
        rc = 2
    cls, why = classify_call_exit(rc, "boot_node(%s)" % role)
    return rc == 0, rc, cls, why


def cmd_boot_reviewers(args):
    """★2026-06-14: master 부트 후 리뷰어(agy·codex)를 '호출하는 단계'.
    감지를 못하면 멈추지 말고 곧바로 Claude 대체 리뷰어로 폴백 기동한다.
    2층 감지: (1) 바이너리 미설치 → 즉시 대체(detect_reviewer). (2) 설치됐으나 부트가
    각성(set-status ack)에 실패(미인증·깨짐) → 대체로 2차 폴백. 절대 halt 하지 않는다."""
    roster = reviewer_roster()
    print("[boot-reviewers] 리뷰어 슬롯 기동 (미감지/각성실패 시 Claude 대체로 자동 폴백):")
    results = []
    fillers = []          # ★B2: 슬롯을 **실제로 채운** 역할 — check 재해소의 근거(라벨링 대상)
    for (nrole, nagent, srole, sagent), e in zip(REVIEWER_SLOTS, roster):
        role, agent = e["role"], e["agent"]
        if not e["native"]:
            print("  ⚠ %s 미감지(%s) — %s(Claude) 대체 기동" % (nagent, e["reason"], srole))
        if args.plan:
            print("  · PLAN %-18s ← %-8s [%s]%s" % (role, agent, plan_policy(nrole),
                  "" if e["native"] else " (대체: %s 부재)" % nagent))
            results.append("plan")
            fillers.append({"slot": nrole, "filler": role, "native": e["native"]})
            continue
        ok, rc, cls, why = _boot_one_node(role, agent)
        # A4578 S1 D2 (head S1-R2 final): held is an outcome of its own - no retry, no substitute (same refusal).
        if not ok and e["native"] and rc != BOOT_NODE_EXIT_HELD:
            if cls == EXIT_CLASS_PERMANENT:
                # ★A12: 영구 실패(스크립트 부재·데몬 다운)는 대체 폴백으로도 못 고친다 —
                #   같은 헬퍼를 다시 부르면 같은 영구 실패다. 정확 처방만 내고 재시도하지 않는다.
                print("  ✗ %-18s ← %s — 영구 실패: %s" % (role, agent, why))
                results.append("failed")
                fillers.append({"slot": nrole, "filler": None, "native": None})
                continue
            # 설치됐으나 각성 실패(미인증·깨짐) — 2차 폴백: Claude 대체로 전환
            print("  ⚠ %s 기동/각성 실패(%s) — %s(Claude) 대체로 2차 폴백" % (role, why, srole))
            role, agent = srole, sagent
            ok, rc, cls, why = _boot_one_node(srole, sagent)
        held = rc == BOOT_NODE_EXIT_HELD
        print("  %s %-18s ← %s%s" % ("✓" if ok else ("⏸" if held else "✗"), role, agent,
                                     "" if ok else " — %s" % why))
        results.append("awake" if ok else ("held" if held else "failed"))
        fillers.append({"slot": nrole, "filler": role if ok else None,
                        "native": (role == nrole) if ok else None})
    awoke = sum(1 for s in results if s in ("awake", "plan"))
    held_n = results.count("held")   # A4578 S1 D2: neither awake nor failed
    # ★B2 실충전자 고지 — ⑤check 는 slot_satisfied 로 같은 사실을 재해소한다(대체 좌석=슬롯 충족).
    for f in fillers:
        if f["filler"] and f["native"] is False:
            print("  ↳ 슬롯 %s 는 대체 좌석 %s 가 충전 — check 는 이 좌석으로 슬롯을 재해소한다"
                  " (영구 적색·재선언 불회복 차단)" % (f["slot"], f["filler"]))
    if args.plan:
        print("종합(PLAN): 리뷰어 %d슬롯 — 감지 폴백 적용 로스터 출력(기동 안 함)" % len(results))
        return 0
    print("종합: 리뷰어 %d/2 각성%s (Claude 대체 포함)%s"
          % (awoke, " · held %d" % held_n if held_n else "",
             "" if awoke + held_n >= 2 else " — 부족: master 가 점검·수동 재기동"))
    # ★B1 정책: 리뷰어는 Degrade 다 — 부족은 **경고**로 강등하고 상위 체인(④-b→⑤)을 계속시킨다.
    #   비0 을 유지하되 소비부(javis_bootstrap ④-b)는 이 exit 로 부트를 죽이지 않는다(exit 4=Fatal 만).
    return 0 if awoke + held_n >= 2 else 1


# ── review-prompt: 제약을 항상 포함한 리뷰 의뢰 프롬프트 ──
def extract_constraints():
    """REVIEWER_DIRECTIVE §2 '엄격 제약' 항목을 디렉티브에서 동적 추출(진실원천). Living rules on: its paragraph V2."""
    found = extract_worker_rules(reviewer=True)
    if found:
        return found
    p = os.path.join(pack_dir(), "directives", "REVIEWER_DIRECTIVE.md")
    try:
        text = open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    # "## 2. 엄격 제약" 섹션의 '- ' 불릿만 추출 (다음 '## ' 전까지)
    m = re.search(r"##\s*2\.\s*엄격 제약.*?\n(.*?)(?:\n##\s|\Z)", text, re.S)
    if not m:
        return None
    bullets = [ln.strip() for ln in m.group(1).splitlines() if ln.strip().startswith("- ")]
    return bullets or None


def harvest_rejected(handoffs_dir, slug=None, max_items=12, max_chars=1200):
    """handoff 기각 결정 수확(T1/P0-1 attention-p0 · 순수 함수 — self-test 밀폐 검증).

    양형식 파싱(실물 21건 포맷 드리프트 실측 2026-07-13): '## Rejected' H2 섹션과
    '**Rejected**:' 인라인 둘 다 수용 — H2만 파싱하면 기록 절반이 무음 누락된다.
    면역 자격은 master 기록 handoff만(A1 — 워커 자기 기각의 리뷰어 포획 차단).
    상한(max_items·max_chars)은 워커/리뷰어 컨텍스트 60% 계약 보호. 커버리지 동반(무음 상한 금지).
    반환: (kept, coverage) — 디렉토리 부재 시 ([], None) = 호출부 라인 생략(회귀 0).
    """
    try:
        names = [n for n in os.listdir(handoffs_dir) if n.endswith(".md")]
    except OSError:
        return [], None
    # 최근 우선(mtime 내림차순) + slug 접두 우선
    names.sort(key=lambda n: -os.path.getmtime(os.path.join(handoffs_dir, n)))
    if slug:
        names = [n for n in names if n.startswith(slug)] + \
                [n for n in names if not n.startswith(slug)]
    items, hits = [], 0
    for name in names:
        try:
            text = open(os.path.join(handoffs_dir, name),
                        encoding="utf-8", errors="replace").read()
        except OSError:
            continue
        # 기록자는 파일 '첫 줄' 헤더에서만 — 본문 괄호 오매칭이 거짓 면역(false immunity)을
        # 만드는 위험 방향 차단(성찰 D2). 첫 줄이 규격 밖이면 '?' = 비면역(fail-safe).
        _first = text.split("\n", 1)[0]
        m = re.search(r"^#\s*\S+.*\(([^)]*)\)", _first)
        recorder = (m.group(1).split("·")[-1].strip() if m else "?")
        found = []
        sec = re.search(r"(?m)^##\s*Rejected[^\n]*\n(.*?)(?=\n##\s|\Z)", text, re.S)
        if sec:
            body = " ".join(sec.group(1).split())
            if body and body != "없음":
                found.append(body)
        for im in re.finditer(r"(?m)^\s*(?:[-*]\s*)?\*\*Rejected\*\*:?\s*(.+)$", text):
            found.append(" ".join(im.group(1).split()))
        if not found:
            continue
        hits += 1
        for f in found:
            items.append({"src": name[:-3], "recorder": recorder,
                          "immune": "master" in recorder.lower(), "text": f})
    total, kept = 0, []
    for it in items:
        if len(kept) >= max_items:
            break
        t = it["text"][:200]
        if total + len(t) > max_chars:
            break
        total += len(t)
        kept.append(dict(it, text=t))
    coverage = {"files": len(names), "with_rejected": hits,
                "kept": len(kept), "dropped": max(0, len(items) - len(kept))}
    return kept, coverage


def load_invariants(path, max_lines=20):
    """_round/INVARIANTS.md 불변식 불릿 로드(T1/P0-3 · 순수 함수). 부재·공백 시 None
    = 호출부 라인 생략(회귀 0). writer=master 단독(계약 헤더) — 여기선 읽기만."""
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    bullets = [ln.strip() for ln in text.splitlines() if ln.strip().startswith("- ")]
    return bullets[:max_lines] or None


def verdict_json_path(task, rnd, evaluator):
    """리뷰어 verdict JSON 의 **정본 경로**(레인별 유일) — `<팩>/round/_reviews/<task>-r<N>-<evaluator>.json`.

    ★왜 파일이 정본이어야 하는가(dept-1 실측 2026-09-04 · CEO 상신): reviewer-codex R3 verdict
      (7,581B)가 `_reviews/` 에 0건이었고 **유일한 완전본이 부서장 좌석 큐 안에만** 있었다 — 큐 배달
      전에 좌석이 정리됐다면 판정 근거가 통째로 휘발됐을 것이다(화면 캡처는 pane 폭 때문에 1,533B
      부분본에 그쳤다). 본부의 14건도 사람이 손으로 JSON 을 만든 것이지 도구가 강제한 것이 아니다.
      `round-log` 는 리뷰어 행에 `--verdict-json <파일>` 을 **요구**하는데 정작 의뢰문은 그 파일을
      어디에 쓰라고 말하지 않았다 — 요구와 지시가 갈린 자리를 이 함수가 잇는다.
    경로는 `pack_dir()` 파생이라 **레인(부서 팩)마다 유일**하고, 슬러그 규칙은 `phase_index_path` 와
    같다(경로 탈출 문자는 전부 `_` 로 접힌다 — basename 분리자 0)."""
    safe = re.sub(r"[^0-9A-Za-z가-힣_.-]", "_", task or "")[:80] or "task"
    ev = re.sub(r"[^0-9A-Za-z_.-]", "_", str(evaluator or "reviewer"))[:40] or "reviewer"
    try:
        n = int(rnd or 1)
    except (TypeError, ValueError):
        n = 1
    return os.path.join(pack_dir(), "round", "_reviews", "%s-r%d-%s.json" % (safe, n, ev))


def ensure_verdict_dir(vp, create=True):
    """verdict 파일 폴더(`<팩>/round/_reviews/`)를 **의뢰문 쪽에서** 준비한다 — (state, note) 반환.

    state ∈ {"exists", "created", "absent", "failed"} · note = 사람용 한 줄. **예외를 내지 않는다**.

    ★왜 도구가 만드는가(0.15.0 T10 · 설계 §4-12 · 시험계획 H-12-N1-01): 종전 의뢰문은 리뷰어에게
      `mkdir -p` 를 시켰는데 리뷰어 관문(`hooks/role-capability-gate.sh` WRITE_SHELL_CMDS)은 mkdir 을
      쓰기 명령으로 거부한다 — 지시와 관문이 갈렸다. 관문을 풀지 않고 **폴더를 미리 만든다**. 폴더가
      없어 판정 파일을 못 쓰면 그 라운드는 미제출이고 종결되지 않는다(재요청·재회신 반복 = 폭주 방향).
    ★팩 디렉터리 자체가 없으면 만들지 않는다 — 오타 난 `CYS_PACK_DIR` 로 팩을 무에서 지어내지 않는다.
    ★만들지 못해도 의뢰문은 계속 나간다(exit 무변경) — 폴더 하나 때문에 리뷰가 멈추면 그것이 ORCH 다.
    `create=False` 는 관찰만 한다(in-process 호출 — `cmd_self_test` 는 preflight C19 가 실설치에서
    돌리므로 쓰기를 하지 않는다)."""
    d = os.path.dirname(vp)
    if os.path.isdir(d):
        return "exists", "the folder already exists"
    if not create:
        return "absent", "the folder does not exist yet (%s)" % d
    pack = os.path.dirname(os.path.dirname(d))
    if not os.path.isdir(pack):
        return "failed", "the pack directory does not exist (%s) — not created" % pack
    try:
        os.makedirs(d, exist_ok=True)
    except OSError as e:
        return "failed", "%s: %s" % (type(e).__name__, e)
    if not os.path.isdir(d):
        return "failed", "still not a folder after creation (%s)" % d
    return "created", "the folder was created"


def ack_gate_precheck(cmd_label):
    """★(부트 v2 §2-9) **리뷰 게이트 사전검사** — 반환 (blocked: bool, lines: [str]).

    명세의 소비자 매핑에서 `review-prompt`·`round-init` 만이 ACK 미확인을 **차단**한다.
    나머지 소비자(⑤check·phoenix·formation·GUI)는 경고 후 통과한다 — 부트 완주를 막으면
    리뷰어 하나의 확률적 각성이 팀 전체의 기동을 인질로 잡는다([가정 A] 의 요지).

    ★in-process 로 판정하는 이유(명세 문언은 "`check --json` 호출"): 같은 파일의 순수 함수
      (`check_verdicts`·`ack_axis`)를 그대로 소비하면 **정의가 하나**다. 서브프로세스로
      자기 자신을 부르면 같은 규칙의 사본이 프로세스 경계에 하나 더 생기고(파싱·타임아웃·
      exit 해석), 그 사본이 드리프트하는 순간 게이트가 조용히 열린다. 데몬 왕복 1회
      (`cys status`)는 어느 쪽이든 동일하다.
    ★측정 불가(데몬 소실·cys 부재)는 **차단하지 않는다**: 그것은 '재어 보니 미확인'이 아니라
      '재지 못했다'이고, 데몬이 죽었다고 리뷰 **의뢰문 생성**까지 막으면 이 게이트가 새로운
      정지 사유를 만든다(이 파일 exit 2 계약과 같은 계급). 대신 그 사실을 stderr 로 고지한다."""
    status = cys_status()
    if status is None:
        return False, ["[%s] ACK 사전검사 미측정 — cys status 수집 실패(데몬 미가동·cys 부재). "
                       "차단하지 않는다(측정 불능은 미확인과 다르다)." % cmd_label]
    verdicts, roster = check_verdicts(status)
    ack = ack_axis(status, verdicts, roster)
    if not ack["pending"]:
        if ack["axis"] and ack["unmeasured"]:
            return False, ["[%s] ACK 미측정(%s) — 데몬 표에 ack 필드 없음(부분 배포). "
                           "차단하지 않는다." % (cmd_label, ", ".join(ack["unmeasured"]))]
        return False, []
    return True, [
        "[%s] 차단: 각성 ACK 미확인 좌석 — %s" % (cmd_label, ", ".join(ack["pending"])),
        "  근거: 데몬 표 `ack_nonce_ok` 가 false(논스 arm 후 ACK 미도착). 지침을 못 읽은 "
        "좌석에 리뷰를 의뢰하면 '지침 없는 리뷰어'의 판정이 게이트를 통과한다.",
        "  처방: %s" % ack_remedy(ack["pending"]),
        "  ※ 부트 완주는 막히지 않는다(check exit 12 는 ⑤에서 0 으로 접힌다) — 막히는 것은 "
        "이 리뷰 게이트뿐이다. 되돌리려면 `CYS_BOOT_GATES=0`(마스터 킬스위치).",
    ]


def _signed_request(header, body, *address):
    """Sign the complete request with the effective stdout encoding policy."""
    encoding = getattr(sys.stdout, "encoding", None) or "utf-8"
    errors = getattr(sys.stdout, "errors", None) or "replace"
    payload = "\0".join((header, *address, body)).encode(encoding, errors)
    signature = hashlib.sha256(payload).hexdigest()[:8]
    return (header % signature) + "\n" + body


def cmd_review_prompt(args):
    # ★(부트 v2 §2-9 · A1-5) ACK 사전검사 — **의뢰문을 내기 전에** 막는다. stdout 은 리뷰어에게
    #   그대로 먹이는 프롬프트라 진단 한 줄도 섞으면 안 된다(고지는 stderr).
    _blocked, _lines = ack_gate_precheck("review-prompt")
    for _l in _lines:
        print(_l, file=sys.stderr)
    if _blocked:
        return CHECK_EXIT_ACK_PENDING
    bullets = extract_constraints()
    if not bullets:
        # 디렉티브 추출 실패 시에도 제약 누락은 허용 불가 — REVIEWER_DIRECTIVE §2 원문과
        # 동기화한 최소 제약을 하드 폴백(잘림 없이 전문 보존).
        bullets = [
            "- 지정된 파일/범위만 검토한다. 무관 저장소·파일 배회 금지, 도구 남용 금지.",
            "- 서버·장시간 프로세스를 띄우지 않는다. 필요하면 의뢰자에게 요청한다.",
            "- 검토 대상을 직접 수정하지 않는다(의견 제시가 기본). 직접 생성·수정 의뢰를 "
            "받은 경우에만 계약(파일·범위)을 선합의하고 수행한다. 단 수리 대상(`cys repair` 의 대상 파일·작업 사본)에는 "
            "이 예외가 없다.",
        ]
    rnd = args.round
    # D4: --manifest/--phase가 있고 명시 --success가 없으면 매니페스트 평가기준·review_focus 해소
    success = getattr(args, "success", None)
    mfocus = []
    if success is None:
        success, mfocus = resolve_manifest_phase(getattr(args, "manifest", None), getattr(args, "phase", None))
    lines = []
    lines.append("Review scope (this file/scope only; no wandering into unrelated files or any repo): %s" % args.scope)
    lines.append("Task: %s" % args.task)
    # 평가 기준 양방향(영상 N3 — "구현할 때도 먹이고 리뷰할 때도 똑같이 먹임"): success가 있으면
    # 구현 위임(task-prompt --success)과 동일한 기준을 리뷰어에게도 투입한다. 없으면 라인 생략
    # (회귀 0 — 기존 출력 바이트 동일).
    if success:
        lines.append("Evaluation criteria (same as the implementation delegation — grade against these): %s" % success)
    if mfocus:
        lines.append("Review focus (manifest review_focus): %s" % ", ".join(mfocus))
    lines.append("")
    sec = re.match(r"- \*\*(V\d+)\.", bullets[0])
    lines.append("Strict constraints (REVIEWER_DIRECTIVE %s — no violation):" % (sec.group(1) if sec else "§2"))
    lines.extend("  " + b for b in bullets)
    # T1(attention-p0 · 2026-07-13): 기각 재주입(P0-1) + 불변식 주입(P0-3).
    # 소스 부재 시 아무것도 덧붙이지 않는다(기존 출력 바이트 동일 = 회귀 0 관례).
    # 역할 차등(A2): reviewer2(감사)에는 면역이 아니라 감사 자료로 제공 — 감사 독립성 보존.
    _root = os.environ.get("JAVIS_ROOT") or os.getcwd()
    _role = getattr(args, "reviewer_role", None) or "reviewer1"
    _rej, _cov = harvest_rejected(os.path.join(_root, "_round", "handoffs"),
                                  slug=getattr(args, "slug", None))
    if _rej:
        lines.append("")
        if _role == "reviewer2":
            lines.append("Past rejections (not immunity — audit material: audit the justification of each rejection itself):")
        else:
            lines.append("Already rejected points (only a master-confirmed rejection is immune — to raise one again, rebut the basis of that rejection):")
        for _it in _rej:
            _tag = "immunity candidate" if _it["immune"] else "reference (not immune — a worker's self-rejection is not immune)"
            lines.append("  - [%s · %s · %s] %s" % (_it["src"], _it["recorder"], _tag, _it["text"]))
        lines.append("  (coverage: handoffs %d · rejection records %d · injected %d · excluded by cap %d)"
                     % (_cov["files"], _cov["with_rejected"], _cov["kept"], _cov["dropped"]))
    _inv = load_invariants(os.path.join(_root, "_round", "INVARIANTS.md"))
    if _inv:
        lines.append("")
        lines.append("Project invariants (_round/INVARIANTS.md — a point that conflicts with one needs a rebuttal of the invariant; no silent no-point reply hiding behind an invariant):")
        lines.extend("  " + b for b in _inv)
    lines.append("")
    lines.append("Review format: [problems] [points of contention] [next-step advice] — each point needs file:line or a concrete basis.")
    # 작업 지침 R5·R8: 요구마다 답하고, 정확성 빈틈만 보고하고, 같은 종류가 되풀이되면 방법을 바꾸게 한다.
    lines.append("Answer each requirement with 'met' or 'unmet' and attach the basis. The requirements are the evaluation criteria above; if there are none, they are what the task states.")
    lines.append("Report only gaps that affect correctness (unmet requirement, wrong result, data loss, security hole, crash); do not report style or wording points.")
    lines.append("If there is no gap, say so. An answer that gives only impressions or praise without a basis is not a review.")
    lines.append("If the same kind of point recurs every round, say so, and propose changing the approach instead of stacking one more patch.")
    # ★전환 게이트 §9-7-2 부수 2: 라운드 목표는 고정 향상률이 아니라 "잠근 합격 기준"이다
    # (운영계약 §7-1 통과 조건 · §7-6 고정 향상률 문구 전면 금지). 점수(0-100)는 §6-4가
    # 금지한다 — 평균·다수결 affordance 차단. 이 줄은 라운드 무관하게 항상 주입된다.
    lines.append("Pass condition: **zero items below the locked pass criteria** — no score (0-100) and no fixed improvement target. "
                 "The verdict is only the verdict enum (ACCEPT|REVISE|BLOCK|ESCALATE) + evidence (file:line).")
    if rnd and rnd > 1:
        lines.append("Round %d: check whether the previous points are resolved, and look for correctness problems the fix introduced. "
                     "This round's closing condition is the same pass condition as above." % rnd)
    # ★A8(2026-09-04 CEO 지시 · dept-1 상신): verdict 의 **파일 정본화**를 의뢰문이 강제한다.
    #   round-log 가 리뷰어 행에 `--verdict-json <파일>` 을 요구하는 것과 짝이며, 좌석 큐·화면
    #   캡처만 남아 판정 근거가 휘발되는 경로를 닫는다. 평가자 표기는 `--reviewer`(gemini|codex)를
    #   쓰고, 미지정이면 앵커 역할(reviewer1|reviewer2)로 접어 **항상 구체 경로**를 낸다
    #   (플레이스홀더를 남기면 사람이 매번 다른 곳에 저장해 정본이 흩어진다).
    _ev = getattr(args, "reviewer", None) or getattr(args, "reviewer_role", None) or "reviewer1"
    _vp = verdict_json_path(args.task, rnd, _ev)
    lines.append("")
    lines.append("Verdict file (required — save a JSON file at this path):")
    lines.append("  %s" % _vp)
    # ★0.15.0 T10: 폴더는 **이 도구가** 만든다(리뷰어 관문은 mkdir 을 거부한다 — H-12-N1-01).
    _vd_state, _vd_note = ensure_verdict_dir(_vp, getattr(args, "prepare_verdict_dir", False))
    if _vd_state in ("exists", "created"):
        lines.append("  · The folder is ready (this request tool created it) — do not mkdir (the reviewer gate refuses mkdir as a write command). "
                     "Save directly to the path above with the file-write tool.")
    else:
        if _vd_state == "failed":         # 관찰만 한 경우(absent · in-process)는 소음을 내지 않는다
            print("[review-prompt] 주의: verdict 폴더를 미리 준비하지 못했다 — %s. 리뷰어는 mkdir "
                  "을 할 수 없다: 이 폴더를 만든 뒤 의뢰하라(%s)" % (_vd_note, os.path.dirname(_vp)),
                  file=sys.stderr)
        lines.append("  · ⚠ The folder could not be prepared in advance (%s) — do not mkdir (the reviewer gate refuses it). "
                     "If saving is blocked, reply this fact to master (master creates the folder)." % _vd_note)
    _contract_path = os.path.join(pack_dir(), "round", "REVIEWER_VERDICT_CONTRACT.md")
    try:
        import javis_verdict as _jv
    except ImportError:
        lines.append("  · Schema = %s (javis_verdict not loaded — open the contract document)" % _contract_path)
    else:
        lines.append("  · Schema = %s "
                     "(verdict enum + evidence file:line · score (0-100) forbidden)." % _contract_path)
        lines.append("  · top-level keys: %s (required: %s) · verdict enum: %s · severity: %s · "
                     "evidence[]: {%s} · issues[]: {%s} · "
                     "revision: target commit hash (optional · revision binding)"
                     % (" ".join(_jv.TOP_KEYS), " ".join(_jv.REQUIRED_TOP),
                        "|".join(_jv.REVIEWER_ENUM), "|".join(_jv.SEVERITY_ENUM),
                        " ".join(_jv.EVIDENCE_KEYS), " ".join(_jv.ISSUE_CONTRACT)))
        lines.append("  · Empty skeleton (fill in this exact shape):")
        lines.append(json.dumps(_jv.skeleton(), ensure_ascii=False))
    lines.append("  · Master's `javis_orchestra.py round-log --verdict-json <file>` accepts **this file only** — "
                 "prose transcripts are refused.")
    lines.append("  · Screen output and the push body are copies (they are cut at the pane width and vanish when the seat is cleaned up). "
                 "**The file is the master copy.**")
    lines.append("Completion criterion (file exists): this round counts as submitted when the verdict JSON **exists** at the path above; "
                 "without the file it is not submitted and the round does not close.")
    lines.append("Reply: `cys send --queued --to master \"[리뷰] ...\"` (automatic Return delivery — "
                 "safe under the typing guard; send-key not needed).")
    # ADD-REVIEWSEND(2026-11-30 오너 지시 · R-10): 긴 의뢰문을 입력창에 넣으면 codex 가 붙여넣기의 Enter 를 삼킨다 —
    #   본문은 파일, 좌석에는 한 줄만(javis_review_send.py), 배달 확인은 리뷰어의 ack 파일만.
    _to = "reviewer-%s" % args.reviewer if getattr(args, "reviewer", None) else "<reviewer role>"
    lines.append("Delivery (sender side): save this request as a file and send it with `python3 \"%s\" --to %s --body <file>` — "
                 "do not paste a long text into the reviewer's input box with `cys send` + Return (codex swallows the Enter of a paste)."
                 % (os.path.join(pack_dir(), "bin", "javis_review_send.py"), _to))
    lines.append("Receiver side: on a one-line pointer (`[review-request <id>] …`), read that file, write the **acknowledgement (ack) file first**, "
                 "then review.")
    print(_signed_request("[Review-request %s — strict constraints, specified scope only]", "\n".join(lines)))
    return 0


# ── task-prompt: 생존 게이트 + 절대 강조 4규칙을 항상 포함한 위임 티켓 ──
# 4규칙 무결성 마커 — 추출분이 이 전부를 포함해야 '완전한 4규칙'으로 인정한다.
# (부분 잘림·약화된 디렉티브가 티켓으로 전파되는 silent failure를 구조 차단 — 적대 검증 R1)
RULE_MARKERS = ("품질 절대우선", "할루시네이션 방지", "hallucination-guard", "몽상",
                "Garbage-in", "grill-me", "합의에 이를 때까지", "요약·압축 절대 금지",
                "전문용어·약호", "길이는 원문 수준", "충돌 시 상위 기준 절대 우선")


def extract_rules_from_text(text):
    """§N '절대 강조' 섹션의 불릿을 추출(순수 함수 — self-test가 밀폐 검증).

    - 헤더는 줄 시작 '## N.' + '절대 강조' (번호 하드코딩 안 함 — 절 번호 변경에 견딤)
    - 불릿 연속줄('- '로 시작하지 않는 들여쓰기 줄)은 직전 불릿에 합류 — 개행 wrap 잘림 방지
    - RULE_MARKERS 전부 포함해야 반환. 하나라도 빠지면 None(=폴백) — 약화 전파 차단
    """
    m = re.search(r"(?m)^##\s*\d+\.[^\n]*절대 강조[^\n]*\n(.*?)(?:\n##\s|\Z)", text, re.S)
    if not m:
        return None
    bullets = []
    for ln in m.group(1).splitlines():
        s = ln.strip()
        if s.startswith("- "):
            bullets.append(s)
        elif s and bullets:
            bullets[-1] += " " + s  # 연속줄 합류
    if not bullets:
        return None
    joined = "\n".join(bullets)
    if any(mark not in joined for mark in RULE_MARKERS):
        return None  # 부분 추출·약화 — 폴백이 안전
    return bullets


def extract_worker_rules(reviewer=False):
    """WORKER_DIRECTIVE §'절대 강조 4규칙'을 디렉티브에서 동적 추출(진실원천).
    With the living rules on (`cys rules check`) the sheets have no such section. Then: lines a to c, and the owner's own two
    sentences as they stand in ABSOLUTE_RULES.md of the pack the seats read; one that is not there is left out. `reviewer` = the
    paragraph on limits of the reviewer's sheet. Switched off, or the old sheet in place: as before. No answer: as before too, but where
    a version was approved it is asked once more and then taken as on: the old sentences never come back there."""
    root, on, text, silent = pack_dir(), False, {}, False
    put = [p for p in (os.path.join(os.path.dirname(root), "pack"), root) if os.path.isfile(os.path.join(p, ".rules-approved.json"))]
    for _ in range(2 if put else 1):
        try:
            r = subprocess.run([shutil.which("cys") or "cys", "rules", "check", "--json"], capture_output=True, timeout=10,
                               env=dict(os.environ, CYS_PACK_DIR=root))
            said = json.loads(r.stdout.decode("utf-8", "replace"))
            on, silent = said["state"] in ("approved", "differs"), False
            root = on and said.get("base") or root
            break
        except Exception:
            silent = bool(put)  # no cys, one that does not know the question, or one that is busy
    if silent:
        root, on = put[0], True
    for name in ("WORKER_DIRECTIVE", "REVIEWER_DIRECTIVE", "ABSOLUTE_RULES"):
        try:
            text[name] = open(os.path.join(root, "directives", name + ".md"), encoding="utf-8", errors="replace").read()
        except OSError:
            text[name] = ""
    if reviewer:
        return on and ["- " + v for v in re.findall(r"(?m)^\*\*V\d+\. Stay on the target\.\*\*.*$", text["REVIEWER_DIRECTIVE"])]
    if on and not re.search(r"(?m)^##\s*\d+\.[^\n]*절대 강조", text["WORKER_DIRECTIVE"]):
        his = [re.search(r"[^.\n*]*%s[^.\n]*\." % words, text["ABSOLUTE_RULES"])
               for words in ("이해를 바꾸지 않는 단어", "막히면 무엇 때문에")]
        his = ["- " + m.group(0).strip() for m in his if m]
        return FALLBACK_RULES[:3] + (his or silent and ["- (not measured: `cys rules check` gave no answer and the owner's two sentences are not in the sheet)"] or [])
    return extract_rules_from_text(text["WORKER_DIRECTIVE"])


# WORKER §3 원문과 동기화한 하드 폴백(잘림 없이 전문 보존) — 추출 실패 시에도
# 절대 강조 4규칙 누락은 허용 불가(절대지침 5차: "task 시행을 명령할 때마다 절대 강조").
FALLBACK_RULES = [
    "- a) **품질 절대우선**: 조사의 깊이·폭·정확도가 절대 기준이다. 속도·토큰·편의는 "
    "이유가 될 수 없다.",
    "- b) **할루시네이션 방지**: 출처·근거·논리오류 분석·팩트체크가 필수인 작업·판단에는 "
    "전담 sub-skill(`cys skill show hallucination-guard`)을 반드시 사용해 검증 엄밀성·평가 "
    "신뢰성·환각 안전장치를 확보한다. 과장·거짓 확신·현실감 없는 출력 금지, 몽상·망상을 "
    "촉진하는 말 절대 금지. Garbage-in 차단 — 토대가 오염되면 아무리 다듬어도 거짓만 정교해진다.",
    "- c) **의도 합의**: 받은 지시의 의도 파악이 불충분하면 추측 진행 금지 — grill-me 스킬"
    "(`cys skill show grill-me`) 등으로 의뢰자(master)와 합의에 이를 때까지 질문을 반복한다.",
    "- d) **요약·압축 절대 금지**: 최종 결과물은 일반인도 이해하고 읽기 편하게 첨삭하되, 모든 "
    "분석·수치·표·단서를 하나도 빠뜨리지 않는다. 전문용어·약호·내부 검증 표시만 쉬운 말로 "
    "풀고 길이는 원문 수준을 유지한다.",
    "- **게이트**: 충돌 시 상위 기준 절대 우선. ②(b 할루시네이션 방지·검증)가 흔들리면 "
    "①③(그 위에 쌓는 나머지 실행)을 중단하고 master에 보고한다 — 토대 오염 위에 쌓지 마라.",
]


# ── 전제지식 자동주입(OpenMontage D6): 위임 티켓에 "어떤 증류 memory/스킬이 전제인지"를
# 이름·읽기명령·순서만 stitch한다(본문 아님 = progressive disclosure). normalize_slug·색인 파싱은
# javis_registry와 byte-동일 규칙(preflight는 orchestra를 import 안 함 → C39는 registry verify에 위임).
_PREREQ_HTML_COMMENT_RE = re.compile(r"<!--.*?-->", re.S)
_PREREQ_FENCED_CODE_RE = re.compile(r"```.*?```", re.S)
_PREREQ_INDEX_LINK_RE = re.compile(r"\]\(([^)\s]+\.md)\)")


def normalize_slug(ref):
    """ref → 표준 슬러그(javis_registry.normalize_slug와 byte-동일): lower·.md 제거·타입접두 제거."""
    s = (ref or "").strip().lower()
    if s.endswith(".md"):
        s = s[:-3]
    for t in ("feedback_", "user_", "project_", "reference_"):
        if s.startswith(t):
            s = s[len(t):]
            break
    return s


def parse_memory_index(memory_dir):
    """MEMORY.md 색인 → {정규화 슬러그: 파일명}. 주석·코드펜스 예시 제외(registry/memory 동일 규칙).
    색인 부재면 빈 dict — 호출부가 미해소를 인라인 표기한다(무음 드롭 금지)."""
    idx = os.path.join(memory_dir, "MEMORY.md")
    try:
        text = open(idx, encoding="utf-8", errors="replace").read()
    except OSError:
        return {}
    visible = _PREREQ_FENCED_CODE_RE.sub("", _PREREQ_HTML_COMMENT_RE.sub("", text))
    out = {}
    for m in _PREREQ_INDEX_LINK_RE.finditer(visible):
        fn = m.group(1)
        if "/" in fn or fn == "MEMORY.md":
            continue
        out[normalize_slug(fn)] = fn
    return out


def _split_csv(s):
    """쉼표 구분 인자 → 정리된 항목 리스트(빈 항목 제거)."""
    return [x.strip() for x in (s or "").split(",") if x.strip()]


def resolve_prereq_block(requires_skills, related_memory, memory_dir):
    """전제지식·읽기순서 블록 — 이름·읽기명령·순서만(본문 아님 = progressive disclosure).
    skill 먼저, 그다음 memory. 미해소 memory 슬러그는 무음 드롭 금지·인라인 표기한다.
    중복(같은 이름·정규화 슬러그)은 순서 보존하며 1회만 방출. 빈 입력이면 ""(티켓 무변)."""
    skills = [s for s in (requires_skills or []) if s]
    mems = [m for m in (related_memory or []) if m]
    if not skills and not mems:
        return ""
    index = parse_memory_index(memory_dir)
    lines = ["전제지식·읽기순서 (본문 아님 — 이름·읽기명령·순서만; 작업 전 읽어라):"]
    seen_sk = set()
    for name in skills:
        if name in seen_sk:  # 중복 skill은 순서 보존하며 1회만 방출(노이즈 차단)
            continue
        seen_sk.add(name)
        lines.append("  [skill] %s — cys skill show %s" % (name, name))
    seen_mem = set()
    for ref in mems:
        slug = normalize_slug(ref)
        if slug in seen_mem:  # 같은 슬러그로 정규화되는 ref는 1회만(collision collapse)
            continue
        seen_mem.add(slug)
        fn = index.get(slug)
        if fn:
            lines.append("  [memory] %s — cat %s" % (slug, os.path.join(memory_dir, fn)))
        else:
            lines.append("  [memory] (해소 불가: %s — 색인에 없음)" % ref)
    return "\n".join(lines)


def resolve_manifest_phase(manifest, phase_id):
    """타입드 워크플로우 매니페스트(D4) 단계 계약 해소 — javis_manifest phase에 위임.
    → (success_criteria.statement, review_focus[]). 부재·미지정·실패 시 (None, []) —
    호출부는 명시 --success를 우선(하위호환·byte-identical 보존)한다."""
    if not manifest or not phase_id:
        return None, []
    tool = os.path.join(pack_dir(), "bin", "javis_manifest.py")
    if not os.path.isfile(tool):
        return None, []
    try:
        r = subprocess.run([sys.executable, tool, "phase", manifest, "--phase", phase_id, "--json"],
                           capture_output=True, timeout=30)
        if r.returncode != 0:
            return None, []
        data = json.loads(r.stdout.decode("utf-8", "replace") or "{}")
        return (data.get("success") or None), (data.get("review_focus") or [])
    except Exception:
        return None, []


# ── todo 선언 블록 v1 (설계 DESIGN_declared-state.md §4-1 · 생산자 P3) ──────────────
# 유령 todo 사고의 근저원인은 소비자가 파일명·경로·mtime으로 소유권을 **추론**한 것이다.
# 추론을 없애려면 파일 자신이 소유를 **선언**해야 한다. 그런데 선언을 워커 손기재에 맡기면
# 실측상 오작성 6종 중 5종(따옴표·값 공백·키 누락·대문자 키·후행 주석)이 미선언으로 떨어진다
# — 그래서 티켓 발부 시점에 **완성된 한 줄**을 기계 생성해 동봉한다(손기동 자체를 줄인다).
DECL_VALUE_BAD_RE = re.compile(r"[^A-Za-z0-9._:-]+")
DECL_VALUE_OK_RE = re.compile(r"^[A-Za-z0-9._:-]+$")

# 파서는 단일 구현이다(재구현 금지 — ADR-2 2언어 파리티 계약의 Python 측). 생성한 선언을
# 파서에 되먹여 `counted`가 나오는지 확인하는 것이 유일한 계약 준수 증명이다.
# ⚠팩 부분갱신 스큐(ADR-2)로 파서가 없을 수도 있다 — 그때는 왕복 검증만 생략하고 문법 검사는
#   그대로 유지한다(여기서 예외를 던지면 팩 스큐 한 번에 위임 전체가 죽는다).
try:
    import javis_todo_decl as _decl                                       # noqa: E402
except Exception:                                                         # pragma: no cover
    _decl = None


def _pack_identity():
    """팩 **경로**와 **정체성(scope)** 을 한 번의 조회로 **함께** 확정한다.

    ★W14 S14 — 이것이 이 함수의 존재 이유다. 종전에는 티켓의 todo 경로가
    `${CYS_PACK_DIR:-$HOME/.cys/pack}/round/…` 문자열이라 **워커 셸에서 늦게** 전개되고,
    같은 티켓의 선언 `scope=`는 **master 프로세스에서 즉시** 확정됐다. 두 바인딩이 같다는
    보증이 아무 데도 없었다. 실측 재현 — master가 `scope=pack`으로 발부한 티켓을 워커가
    `pack-dept-dept-1` 팩에서 기록하면 소비자는 `excluded=[('worker','foreign-scope',0,2)]`,
    `pending_outside=[]`(주인이 명시한 처분이라 면제) → **false QUIET → 세션 주차**다.
    경로와 정체성은 **같은 시점·같은 값**에서 나와야 한다.
    """
    root = os.path.abspath(os.path.normpath(pack_dir()))
    return root, os.path.basename(root)


# ★0.14.56 PKG-3A M2(HEAD-RULING-PKG3A-R1 §1) — surface 번호는 데몬마다 따로 매겨져 서로 겹친다(리뷰어 실측
#   2026-10-31: 126 이 base 와 dept-5 에 함께 있다). 그래서 `--surface` 의 행을 발부자 데몬에서 판정해도 되는 것은
#   수신자가 **발부자 데몬에 있다고 레인 이름으로 밝혔을 때**(`<lane>/surface:N`)뿐이다 — 그 이름을 여기서 산출한
#   발부자 레인과 맞춰 본다.
BASE_LANE = "base"
_LANE_TOKEN = r"[A-Za-z0-9._-]+"
DEFAULT_SOCKET = os.path.join("~", ".local", "state", "cys", "cys.sock")


def _issuer_lane():
    """발부자 데몬의 레인 → `(lane, None)` 또는 판정 불가 `(None, 사유)`.

    팩 basename 이 레인을 말한다(`pack` → base · `pack-dept-<X>` → `<X>`). 그 레인은 CYS_SOCKET 이 같은 레인을
    가리킬 때만 유효하다 — `cys status` 는 팩이 아니라 소켓의 데몬을 읽는다. 규칙은
    javis_report_gate.foreign_daemon_verdict 와 같다(부서 팩 = 소켓 경로에 `cys-dept-<X>` · 본사 팩 = 소켓 미설정 또는
    기본 소켓). 단 부서 토큰은 부분 문자열이 아니라 **경로 성분 일치**로 잰다 — 부분 문자열이면 dept-5 팩이 dept-50
    소켓과 맞는다. 판정 불가는 실패 방향이 안전하다: 호출자는 행을 판정하지 않고 UNVERIFIED 를 싣는다."""
    root, base = _pack_identity()
    sock = os.environ.get("CYS_SOCKET") or ""
    m = re.fullmatch(r"pack-dept-(%s)" % _LANE_TOKEN, base)
    if m:
        token = "cys-dept-%s" % m.group(1)
        if token in re.split(r"[\\/]", sock):
            return m.group(1), None
        return None, "dept pack %s needs CYS_SOCKET with a path component %s (got %s)" % (base, token, sock or "unset")
    hq = os.path.realpath(os.path.expanduser(os.path.join("~", ".cys", "pack")))
    if os.path.realpath(root) == hq:
        if sock and os.path.realpath(os.path.expanduser(sock)) != os.path.realpath(os.path.expanduser(DEFAULT_SOCKET)):
            return None, "base pack with a non-default CYS_SOCKET (%s)" % sock
        return BASE_LANE, None
    return None, "pack %s is neither the base pack nor a dept pack" % base


def decl_value_strict(raw):
    """**정체성 값**(owner·scope) 검증 — 접지 않고, 폴백도 없다. 위반이면 `None`.

    ★W14 S14 — 종전 `decl_value`는 허용 밖 문자를 `-`로 접고 남는 게 없으면 `"pack"`으로
    폴백했다. 팩 basename이 G4 문자집합 밖(예: `자비스`)이면 scope가 통째로 `pack`이 되어
    **그럴듯하지만 틀린 정체성**을 배포했다 — 그 선언을 받은 파일은 진짜 팩에서 `foreign-scope`
    로 **조용히 배제**된다. 유령을 막으려던 장치가 살아있는 작업을 지우는 정확한 형태다.

    같은 상황에서 스탬프 도구(`javis_todo_stamp.build_decl_line`)는 **정반대로** 시끄럽게
    실패했다(`선언 생성 실패(bad-token: …)`). 두 생산자가 반대로 행동하는데 어느 쪽이 정본인지
    계약이 없었고, master 심판은 **시끄러운 쪽**이다 — 추측한 정체성보다 없는 선언이 안전하다
    (선언이 없으면 소비자가 `unclaimed`로 fail-open 보고한다 · ADR-3).
    """
    s = (raw or "").strip()
    return s if DECL_VALUE_OK_RE.match(s) else None


def decl_slug(raw):
    """**진단 값**(lane) 전용 슬러그 — 여기서만 접는다. 정체성(owner·scope)에는 쓰지 마라.

    lane은 판정에 쓰이지 않는 사람용 표식이라(설계 §4-1 필드 표) 접어도 오배제를 낳지 않는다.
    남는 게 없으면 빈 문자열이고, 호출자는 그때 **키를 통째로 생략**한다(빈 값은 선언 전체를
    무효화한다 — G4 값은 1글자 이상).
    """
    return DECL_VALUE_BAD_RE.sub("-", (raw or "").strip()).strip("-.:_")


def todo_decl_line(to_role, task=None, today=None, scope=None):
    """티켓에 동봉할 선언 한 줄(v1). 반환 = `(line, None)` 또는 **`(None, 사유)`**.

    키 순서·필수 3종(owner·scope·status)은 설계 §4-1 고정. `scope`는 role 생존이 아니라
    **팩 정체성**이다 — owner 노드가 죽어도 선언은 파일에 남아 미완 작업이 노드 수명과
    분리된다. 값은 호출자가 `_pack_identity()`로 확정해 넘기며(경로와 **같은 바인딩**),
    생략 시 여기서 같은 함수로 조회한다.

    `lane`·`since`는 판정에 쓰지 않는 진단용이라, lane 슬러그가 비면 키를 통째로 생략한다.

    ★실패는 시끄럽다(W14 S14). 정체성 값이 G4를 어기면 접거나 폴백하지 않고 사유를 돌려준다.
    ★생성물은 **파서에 되먹여** 검증한다(스탬프 도구 `build_decl_line`과 같은 왕복 패턴) —
      문법 검사식을 여기 다시 적으면 그중 하나는 반드시 뒤처지고, 뒤처진 쪽이 소비자와 갈린다.
    """
    if scope is None:
        _, scope = _pack_identity()
    owner_v = decl_value_strict(to_role)
    scope_v = decl_value_strict(scope)
    if owner_v is None or scope_v is None:
        bad = "owner=%r" % to_role if owner_v is None else "scope=%r" % scope
        return None, ("선언 값이 G4 문자집합(`[A-Za-z0-9._:-]+`)을 벗어난다: %s" % bad)

    parts = ["owner=%s" % owner_v, "scope=%s" % scope_v]
    lane = decl_slug(task)[:48].strip("-.:_")
    if lane:
        parts.append("lane=%s" % lane)
    parts.append("status=active")
    parts.append("since=%s" % (today or time.strftime("%Y-%m-%d")))
    line = "<!-- javis:todo v1 %s -->" % " ".join(parts)

    if _decl is not None:                       # 파서 왕복 검증(계약 준수의 유일한 증명)
        d, diag = _decl.parse(line + "\n")
        if d is None:
            return None, "선언 생성 실패(%s: %s)" % (getattr(diag, "code", "?"), diag)
        if _decl.classify(d, scope_v, lambda s: True) != "counted":
            return None, "선언 생성 실패(counted 미달)"
    return line, None


def todo_file_name(role):
    """역할 → todo 파일명. 생산자 3곳(P1 `cys todo-path` · P2 cycle 저장검증 · P3 여기)이
    **같은 규칙**을 쓴다: 대문자화 + 하이픈→언더스코어."""
    return "%s_TODO.md" % role.upper().replace("-", "_")


# ── todo 블록의 두 형식 (0.14.56 #6 · CEO ruling 2026-10-28 22:40 `ebe8081218a26eb5` §1) ─────────────────────
# ① `--surface` 없음 = **0.14.55(9da2418d) 바이트 그대로**(`_todo_lines_issuer`). 열 개 레인의 헌장이 이 형식으로
#    부른다. 이 경로가 rc 1 로 답하거나 다른 바이트를 내면 헌장을 그대로 따른 좌석이 값을 치르고 위임이 멈춘다.
#    남는 결함 — `--to`(기본 `worker`)와 실제 수신 좌석이 다르면(번호 붙은 워커 · Control Center 의
#    `worker-fresh-<epoch>` · 다른 레인) 그 좌석은 남의 파일을 가리키는 지시를 받는다 — 은 기록된 잔여이고, 헌장 줄이
#    바뀌기 전까지 그 좌석들에는 `--surface` 를 명시해 보낸다(CEO 임시 완화 · 헌장만 읽는 좌석에는 닿지 않는다).
#    바이트 동일은 tests/test_orchestra_todo_path.py N1-N3(골든 픽스처 + sha256 핀 + 양성 대조)이 거부할 수 있게 핀한다.
# ② `--surface N` = 수신 좌석이 산출한다(`_todo_lines_recipient`). 티켓은 파일을 이름 붙이지 않고 수신 좌석이
#    `cys todo-path`(자기 surface 의 역할 · 자기 팩 · 같은 명명 규칙, src/bin/cys.rs)로 경로를,
#    `cys todo-path --emit-decl` 로 선언을 받는다 — S14 불변식(경로와 선언 scope 는 같은 바인딩)은 수신 좌석의 한
#    생산자가 둘 다 만드는 더 강한 형태로 남는다. 그 두 줄은 수신자와 무관하게 바이트 동일하다.
#    ★우회 줄(CEO ⒝): codex 셸은 CYS_* 를 지워 `cys todo-path` 가 `CYS_SURFACE_ID 없음` 으로 거부된다. 티켓은 그
#    거부를 **이름으로** 말하고, 역할을 발부 시점에 이 데몬의 **그 surface 행**에서 읽었을 때만 읽기 전용 우회
#    (`CYS_PACK_DIR=<발부자 팩> cys todo-path --role <역할>` · `--emit-decl` — 둘 다 아무것도 만들지 않는다)를 싣는다.
#    같은 데몬의 행이므로 발부자 팩 = 수신 좌석 팩이다. 역할을 읽지 못했으면(이 데몬에 없는 surface · 생존 게이트
#    생략 · 형식 밖 역할) 우회를 싣지 않고 "master 에 보고" 를 이름으로 말한다 — 추측한 surface·역할은 없다.
ROLE_TOKEN_RE = re.compile(r"[a-z0-9][a-z0-9-]*")


def _todo_lines_issuer(lines, to_role, task):
    """① `--surface` 없음 — 0.14.55(9da2418d) 의 todo 세 줄. 본문은 그 판의 바이트를 그대로 옮긴 것이다(손대지 마라 —
    N2 골든이 붉어진다. 의도한 변경은 골든 두 개를 새 코드로 재생성하고 커밋에 그렇게 적는다)."""
    # ★W14 S14 — 경로와 선언 `scope`를 **같은 시점·같은 조회**에서 확정한다.
    #
    # 종전에는 경로가 `${CYS_PACK_DIR:-$HOME/.cys/pack}/round/…` 문자열이라 **워커 셸에서 늦게**
    # 전개되고 선언 scope는 **master 프로세스에서 즉시** 확정됐다. 두 바인딩이 같다는 보증이
    # 없었고, 갈리면 워커가 만든 파일이 자기 팩에서 `foreign-scope`로 **조용히 배제**된다
    # (실측: excluded=[('worker','foreign-scope',0,2)] · pending_outside=[] → false QUIET → park).
    # 지금은 master가 확정한 **절대경로**를 티켓에 박는다 — 발부자와 수행자가 같은 팩을 가리킨다.
    pack_root, scope_id = _pack_identity()
    todo_path = os.path.join(pack_root, "round", todo_file_name(to_role))
    lines.append("todo 영속: 이 작업을 \"%s\"에 "
                 "분해하고 세부 완료마다 체크박스를 갱신하라(진행%% 집계 원천). "
                 "경로는 발부 시점에 확정된 절대경로다 — 다른 팩에 만들면 집계에서 배제된다."
                 % todo_path)
    # ★todo 선언(설계 §4-1) — 집계기는 파일명·경로·mtime이 아니라 이 선언으로 귀속을 판정한다.
    # 위치 계약(첫 체크박스 이전)은 협상 대상이 아니다: 체크박스 뒤의 선언을 인정하면 본문에
    # 적힌 문구가 스스로를 무효화하는 자해 경로가 열린다(A2 회귀).
    decl, why = todo_decl_line(to_role, task, scope=scope_id)
    if decl is not None:
        lines.append("todo 선언(위 파일을 새로 만들 때 **첫 체크박스보다 위**, 머리말 첫 줄에 아래 한 줄을 "
                     "그대로 복사하라 — 집계기는 파일명이 아니라 이 선언으로 소유·귀속을 판정한다. "
                     "따옴표 추가·값에 공백·키 대문자화는 전부 '미선언'으로 떨어지니 한 글자도 고치지 마라. "
                     "이미 선언이 있는 파일이면 다시 넣지 마라 — 선언이 2개면 모호성으로 미선언 처리된다. "
                     "레인·스테이지가 끝나면 `status=active`를 `status=retired`로 바꿔 은퇴를 선언하라):")
        lines.append("  %s" % decl)
    else:
        # ★실패는 시끄럽다(S14). 접어서 그럴듯한 정체성(`scope=pack`)을 배포하지 않는다 —
        # 틀린 정체성은 살아있는 파일을 남의 레인으로 **조용히** 배제시키고, 그 배제는 QUIET
        # 불변식의 면제 대상이라 마지막 방어선조차 통과한다. 선언이 아예 없으면 소비자는
        # `unclaimed`로 fail-open 보고한다(ADR-3) = 시끄럽지만 안전한 쪽이다.
        sys.stderr.write("javis_orchestra: todo 선언을 생성하지 못했다 — %s "
                         "(role=%s scope=%s)\n" % (why, to_role, scope_id))
        lines.append("todo 선언: **생성 실패** — %s. 선언 없이 파일을 만들어라(집계기가 "
                     "`unclaimed`(미선언)로 시끄럽게 보고한다). 임의로 값을 고쳐 넣지 마라 — "
                     "틀린 `scope`는 이 파일을 '남의 레인'으로 **조용히** 배제시켜 진행률에서 "
                     "사라지게 만든다. 팩 이름을 G4 문자집합(`[A-Za-z0-9._:-]+`)으로 바로잡은 뒤 "
                     "`cys todo-path --emit-decl`로 다시 받아라." % why)


def _todo_lines_recipient(lines, recipient):
    """② `--surface N` — 수신 좌석 생산자 두 줄 + 우회 줄(거부의 이름과 읽기 전용 우회, 또는 "master 에 보고")."""
    # ★0.14.56 #6-a — todo 경로와 선언은 **수신 좌석**의 `cys todo-path` 가 산출한다(파일 머리의 계약 주석).
    #   발부자는 파일을 이름 붙이지 않는다: `to_role` 은 수신 좌석의 실제 역할과 다를 수 있고(기본 `worker`),
    #   발부자의 팩은 수신 좌석의 팩과 다를 수 있다(레인을 건너는 발부). 그래서 이 블록은 수신자와 무관하게
    #   바이트 동일하다 — 두 워커가 같은 지시를 받고 각자 자기 파일을 얻는다.
    lines.append("todo 영속: 이 작업을 **`cys todo-path`** 가 출력하는 경로에 분해하고 세부 완료마다 "
                 "체크박스를 갱신하라(진행% 집계 원천). 그 경로는 발부자가 아니라 **네 좌석**이 산출한다 — "
                 "데몬에 등록된 네 역할의 파일이 네 팩에 있고, 없으면 선언 한 줄과 함께 만들어진다. "
                 "티켓이나 다른 좌석이 가리키는 파일에 쓰지 마라(같은 레인의 다른 좌석 파일과 충돌한다). "
                 "`cys todo-path` 가 실패하면 파일을 손으로 만들지 말고 master 에 보고하라.")
    # 위치 계약(첫 체크박스 이전)은 협상 대상이 아니다: 체크박스 뒤의 선언을 인정하면 본문에 적힌 문구가
    # 스스로를 무효화하는 자해 경로가 열린다(A2 회귀). 선언 한 줄은 생산자가 기계 생성한다(손기재 금지).
    lines.append("todo 선언: 그 파일 머리말에 javis:todo 선언이 없으면 `cys todo-path --emit-decl` 이 출력하는 "
                 "한 줄을 그대로 **첫 체크박스보다 위**, 머리말 첫 줄에 넣어라 — 집계기는 파일명이 아니라 이 "
                 "선언으로 소유·귀속을 판정한다. 손으로 쓰거나 고치지 마라(따옴표 추가·값에 공백·키 대문자화는 "
                 "전부 '미선언'으로 떨어진다). 이미 선언이 있는 파일이면 다시 넣지 마라 — 선언이 2개면 모호성으로 "
                 "미선언 처리된다. 레인·스테이지가 끝나면 `status=active`를 `status=retired`로 바꿔 은퇴를 "
                 "선언하라.")
    import shlex                                # 지역 import — 이 형식에서만 쓴다
    sid, role = recipient.get("surface"), recipient.get("role")
    ref = sid if isinstance(sid, str) else "surface:%s" % sid   # PKG-3A M2: `<lane>/surface:N` 또는 `surface:N`
    if isinstance(role, str) and ROLE_TOKEN_RE.fullmatch(role):
        cmd = "CYS_PACK_DIR=%s cys todo-path --role %s" % (shlex.quote(_pack_identity()[0]), role)
        lines.append("todo 우회(읽기 전용): `cys todo-path` 가 `CYS_SURFACE_ID 없음` 으로 거부되면(codex 셸은 CYS_* 를 "
                     "지운다) 경로를 추측하지 말고 `%s` 로 경로를, `%s --emit-decl` 로 선언을 읽어라 — 둘 다 아무것도 "
                     "만들지 않는다. 그 경로에 파일이 없으면 그 선언 한 줄을 첫 줄로 하여 만들어라. 역할 `%s` 는 발부 "
                     "시점에 이 데몬의 %s 행에서 읽은 값이다." % (cmd, cmd, role, ref))
    else:
        why = recipient.get("why") or "그 행의 역할이 형식 밖이다(kebab-case 아님)"
        lines.append("todo 우회: 발부자는 %s 의 역할을 읽지 못했다(%s). `cys todo-path` 가 거부되면 경로를 "
                     "추측하지 말고 파일을 만들지 말고 master 에 보고하라 — 이 티켓은 경로 없이 진행하는 것을 "
                     "허락하지 않는다." % (ref, why))

def build_task_ticket(task, scope, success, to_role, rules, output_format=None, prereq_block="", dont=None, tier_hint=None, probes=None, task_id=None, liveness_note=None, recipient=None, inputs=None, check=None, evidence=None, stops_at=None, result_to=None, waits_for_owner=None, *, trailing_lines=()):
    """위임 티켓 본문 생성. rules는 필수 — 호출자가 추출 성패를 알고 명시 주입한다
    (기본값 경유의 무경고 폴백 경로 제거 · self-test는 rules 주입으로 밀폐 검증).
    tier_hint(R2 1단계): 권장 실행 등급 정보 1줄(강제 아님·None이면 라인 부재 → byte-identical).
    probes(P3 · 설계 §4 컴포넌트 C): 이 태스크의 필수 probe 이름 리스트. 지정 시 '필수 probe' 블록
    삽입, 빈/None이면 블록 부재 → 기존 티켓과 byte-identical(하위호환). E1 evidence-artifact 게이트와
    는 별개·보완 채널(E1=산출물 파일 `--evidence-artifact`, P3=`--evidence` 텍스트 증거범주·probe 영수증).
    task_id(#10 · PREP #10): 장부(`javis_task.py`) 태스크 id. 지정 시 E1·P3 블록의 `<id>`·`<task-id>`
    **플레이스홀더를 실 id 로 치환**하고 증거 경로도 그 id 로 확정한다. 미지정이면 종전 문안 그대로
    (byte-identical 하위호환) — 대신 호출부(cmd_task_prompt)가 stderr 1줄로 그 사실을 고지한다.
    liveness_note(0.14.56 #6-b): 발부 시점에 수신 좌석 생존을 확인하지 못한 사유 1줄(교차 데몬 발부).
    지정 시 머리 둘째 줄에 싣는다 — 수신자도 그 사실을 본다. None 이면 라인 부재 → byte-identical.
    recipient(0.14.56 #6 · CEO ruling ebe80812 §1): `--surface` 로 지정된 수신 좌석 `{surface, role|None, why}`.
    None(=`--surface` 없음)이면 todo 세 줄이 0.14.55 바이트 그대로다(`_todo_lines_issuer`). 지정 시 수신 좌석 생산자
    두 줄과 우회 줄이다(`_todo_lines_recipient`).
    inputs · check · evidence · stops_at · result_to · waits_for_owner(작업 지침 R4·R6·R7·R11): 넘겨받는 입력,
    직접 돌릴 검사와 기대 결과, 보고에 담을 증거, 무인 실행의 정지 조건·결과를 보낼 곳·오너 확인을 기다릴 일.
    값이 있을 때만 한 줄씩 싣고 끝 개행·공백은 뗀다. None·빈 값·공백뿐인 값이면 라인 부재 → byte-identical."""
    bullets = rules
    lines = []
    if liveness_note:
        lines.append("⚠ %s" % liveness_note)
    lines.append("Task: %s" % task)
    lines.append("Scope (this file/area only — no unrelated files, no wandering the repo): %s" % scope)
    # do/don't 쌍: scope=손댈 것(양) · dont=절대 손대지 말 것(음의 경계). 4대 행동지침③ 외과적
    # 변경을 위임 티켓에 기계적으로 주입한다. dont=None이면 라인 부재 → 기존 티켓 byte-identical.
    if dont:
        lines.append("Do not touch (never modify this — the items below may not be edited, deleted, refactored or reformatted): %s" % dont)
    if success:
        lines.append("Success criteria (the completion report must include the verification result against these criteria): %s" % success)
    if output_format:
        lines.append("Output format (produce the output in this format and structure — W8 4-part output-format): %s" % output_format)
    if tier_hint:
        lines.append("Suggested execution tier (information only, not binding — for task difficulty reference): %s" % tier_hint)
    for label, value in (("Inputs received", inputs), ("Check (commands and expected results)", check),
                         ("Evidence for the completion report", evidence), ("Stop conditions for unattended execution", stops_at),
                         ("Where to send unattended results", result_to),
                         ("Items awaiting owner confirmation in unattended execution", waits_for_owner)):
        if value and value.strip():
            lines.append("%s: %s" % (label, value.rstrip()))
    lines.append("")
    lines.append("Four absolute-emphasis rules (WORKER_DIRECTIVE §3 — apply to every task; do not violate):")
    lines.extend("  " + b for b in bullets)
    lines.append("")
    # ★0.14.56 #6 — todo 블록의 두 형식(위 `_todo_lines_issuer`·`_todo_lines_recipient` 머리 주석).
    if recipient is None:
        _todo_lines_issuer(lines, to_role, task)
    else:
        _todo_lines_recipient(lines, recipient)
    # ★D-14(2026-09-21 결정 · 코드 변경 0): `--queued` 회신 지시는 배포본 REVIEWER_DIRECTIVE:18-22 ·
    #   WORKER_DIRECTIVE:136-139 와 정합한다 — 회신 소실의 실제 의존성은 D-04 가 아니라 D-01(master
    #   좌석 큐 기아)이며, D-01 해소 후 무조치(설계 정본 §5 D-14). soul.md 5항(오너 로컬본)은 별도 규범 결정.
    lines.append("Reporting channel: push completion, questions, conflicts and blocks directly with "
                 "`cys send --queued --to master \"[보고] ...\"` (--queued delivers with an automatic Return "
                 "— no send-key needed; safe against the typing guard). Only an urgent report that must "
                 "interrupt at once is sent directly, followed by `cys send-key --to master Return` "
                 "(if the guard blocks it, switch to --queued).")
    # done 증거 게이트(P3 · 설계 §2.2·§4 컴포넌트 C) — E1 산출물 파일 게이트와 나란히 공존하는
    # 별개·보완 채널: E1=검증 산출물 **파일**(--evidence-artifact), 여기=`--evidence` **텍스트**의
    # 증거 범주(negative-case/실데이터)와 probe 영수증 대조. 문구 중복·모순 없이 둘 다 명시한다.
    lines.append("Done evidence gate (P3): the `--evidence` text must contain either ① a negative-case "
                 "(fault-input verification) or ② a real-data (not synthetic fixture) verification result. "
                 "If you ran a probe, state the token `probe:<name>` in `--evidence` (the probe receipt is "
                 "checked automatically at the done transition). "
                 "※E1 below is the verification-artifact **file** (`--evidence-artifact`) channel — the two are separate and complementary.")
    # 필수 probe 블록은 probes 지정 시에만 삽입 — 미지정이면 라인 부재(하위호환·byte-identical).
    # ★--task 동반 필수(R1 major-a): 영수증 대조는 (probe명∧exit0∧최근성∧target 일치)이고
    #   relaxed probe(submit·ctx-compare·kill-preflight)의 target은 --task로만 바인딩된다 —
    #   --task 없는 무-task 영수증은 done 대조에서 대상 불일치로 거부된다. task-prompt는 작업
    #   서술만 알고 장부 task-id를 모르므로 `<task-id>` 플레이스홀더로 출력하고 워커가 치환한다.
    if probes:
        if task_id:
            lines.append("Required probe: this task needs a PASS receipt for each of %s before done "
                         "(run `python3 ${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_actprobe.py <name> "
                         "--task %s …`, then include the token `probe:<name>` in `--evidence`). "
                         "Not run or FAIL → done is rejected." % (", ".join(probes), task_id))
        else:
            lines.append("Required probe: this task needs a PASS receipt for each of %s before done "
                         "(run `python3 ${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_actprobe.py <name> "
                         "--task <task-id> …`, then include the token `probe:<name>` in `--evidence`). "
                         "Replace <task-id> with your ledger task id — task-prompt knows the task "
                         "description only, not the ledger id. Not run or FAIL → done is rejected." % ", ".join(probes))
        lines.append("  ⚠ relaxed probes (submit · ctx-compare · kill-preflight) run without `--task` become "
                     "task-less receipts, which the done check rejects as a target mismatch — always pass --task.")
    # E1 증거의 기계화(설계 §E1): 태스크 done 전이는 실제 검증 산출물 파일을 제출해야 통과(strict).
    # ★#10(PREP #10): 장부 id 를 알면 플레이스홀더를 남기지 않는다 — 워커가 `<id>` 를 그대로 두고
    #   done 을 치면 게이트가 대상 불일치로 거부하고, 그 실패는 티켓을 읽은 시점이 아니라 **완료
    #   보고 직전**에 드러나 재작업이 된다. 발부자가 아는 값을 발부 시점에 박는 것이 정위치다.
    _tid = task_id or "<id>"
    _ev_dir = "_round/evidence/%s/" % (task_id or "<task-id>")
    lines.append("Completion evidence (E1 evidence-artifact gate · strict): when you mark the task done, create a "
                 "verification artifact file (test log, build output, etc.; recommended location `%s`) and submit it "
                 "with `javis_task.py set-status %s done --evidence-artifact <path>`. The file is machine-checked for "
                 "existence, non-emptiness and freshness after task start (if verification is impossible, use "
                 "--skip-reason, recorded in skip_audit.jsonl)." % (_ev_dir, _tid))
    if prereq_block:
        lines.append("")
        lines.append(prereq_block)
    lines.extend(trailing_lines)
    addressed = recipient or {}
    return _signed_request(
        "[Task delegation %s — includes the four absolute-emphasis rules · work management anchor]",
        "\n".join(lines), str(to_role), str(addressed.get("surface") or ""), str(addressed.get("role") or ""),
    )


# ── 0.15.0 「스스로 해결」 track T7b — 작업 배정 관문(RULINGS I1 · I7 · I8 · Q4 · K6 · HH7) ──
# 일반 작업 티켓은 **그 티켓이 향하는 레인**의 관문(`cys repair gate --lane <key> --json` · 데몬에 묻지 않는 로컬
# 판독)이 열려 있을 때만 나간다. 수리 티켓(`--repair` · `--merge` · `--owner-token`)은 언제나 나가고, 팀 편성은
# 이 도구를 거치지 않으므로 막히지 않는다. 판독 자체를 할 수 없으면(cys 부재·시간 초과·형식 밖 답) 일반 티켓을
# 보류하고 까닭을 말한다(I1 (5) — 시간이 지났다고 열리지 않는다). 이 도구는 티켓을 내지 큐에 아무것도 보내지
# 않는다(F1). 티켓을 짓는 모든 진입점은 `_ticket_gate` 를 부른다(Q4 · census: tests/test_task_prompt_gate.py).
REPAIR_GATE_TIMEOUT_S = 20
REPAIR_GATE_HELD_RC = 95
REPAIR_SUMMARY_STATE = "orchestra-repair-summary.json"
_REPAIR_ID = r"R-[1-9][0-9]{0,9}"


def _repair_registry_path():
    return os.environ.get("CYS_DEPTS_JSON") or os.path.join(os.path.expanduser("~"), ".cys", "depts.json")


def _gate_lane_key(lane_token):
    """티켓이 **향하는** 레인의 키 → `(key, None)` 또는 `(None, 사유)`. `lane_token` 이 None 이면 발부자 자신의
    레인(이 좌석의 CYS_SOCKET), `base` 면 본부, 부서 이름이면 부서 등록부(depts.json)의 그 부서 소켓의 레인 키
    (`javis_lane.lane_key` — Rust `lane::lane_key` 의 파이썬 쌍)."""
    try:
        import javis_lane
    except Exception as e:                       # noqa: BLE001 — 판독 불가 = 보류 사유
        return None, "javis_lane 을 불러올 수 없음(%s)" % e
    own, _why = _issuer_lane()
    if lane_token is None or lane_token == own:
        return javis_lane.lane_key(), None
    if lane_token == BASE_LANE:
        return BASE_LANE, None
    try:
        with open(_repair_registry_path(), encoding="utf-8-sig") as f:
            reg = json.load(f)
        sock = reg["depts"][lane_token]["socket"]
    except Exception as e:                       # noqa: BLE001
        return None, "부서 등록부에서 '%s' 의 소켓을 찾을 수 없음(%s)" % (lane_token, e)
    if not isinstance(sock, str) or not sock.strip():
        return None, "부서 등록부의 '%s' 소켓이 비어 있음" % lane_token
    return javis_lane.lane_key(sock), None


def _repair_gate(lane_key):
    """`cys repair gate --lane <key> --json` → `("open"|"held"|"unknown", 답, 사유)`. 시간 상한이 있고 셸을 쓰지
    않는다. exit 0 + verdict open → 열림, exit 95 + verdict held → 보류, 그 밖은 모두 판독 불가."""
    cys = shutil.which("cys")
    if not cys:
        return "unknown", None, "cys 명령을 찾을 수 없음"
    try:
        r = subprocess.run([cys, "repair", "gate", "--lane", lane_key, "--json"], capture_output=True,
                           timeout=REPAIR_GATE_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        return "unknown", None, "%d초 안에 답이 없음" % REPAIR_GATE_TIMEOUT_S
    except Exception as e:                       # noqa: BLE001
        return "unknown", None, "실행할 수 없음(%s)" % e
    try:
        v = json.loads(r.stdout.decode("utf-8", "replace"))
    except Exception:                            # noqa: BLE001
        v = None
    verdict = v.get("verdict") if isinstance(v, dict) else None
    if r.returncode == 0 and verdict == "open":
        return "open", v, ""
    if r.returncode == REPAIR_GATE_HELD_RC and verdict == "held":
        return "held", v, ""
    tail = r.stderr.decode("utf-8", "replace").strip().splitlines()[-1:] or [""]
    return "unknown", None, "exit %d · %s" % (r.returncode, tail[0][:200])


def _lane_conflict_ids(reply):
    """P3-FIX1 (M1): the R-ids of THIS lane's general 충돌 rows, read from the gate answer's `lane_conflicts` field — DATA
    the gate read from the lane's own rows. The display line `conflict_summary` is never parsed for a decision (a lane key
    is a folder's name: it can hold a spaced em dash, parentheses, a comma — the old reader split the text and lost the
    lane). → `(ids, "")` with `ids` a list (empty = none), or `(None, why)` when the answer carries no readable field (an
    old binary, a bad shape, or the gate's own `lane_conflicts_error`): the caller then says so — never nothing."""
    if not isinstance(reply, dict) or "lane_conflicts" not in reply:
        return None, "관문의 답에 lane_conflicts 가 없음(옛 cys 바이너리일 수 있음)"
    v = reply["lane_conflicts"]
    if v is None:
        why = reply.get("lane_conflicts_error")
        return None, (why.strip()[:200] if isinstance(why, str) and why.strip() else "관문이 이 부서의 충돌 목록을 읽지 못함")
    if not isinstance(v, list) or not all(isinstance(x, str) and re.fullmatch(_REPAIR_ID, x) for x in v):
        return None, "lane_conflicts 의 형식이 R-번호 목록이 아님"
    return list(v), ""


def _lane_conflict_warning(ids, key):
    """P3: the warning every ticket of the lane carries — count, R-ids, and the road (merge, then recheck). It never
    says the gate is held (it is not: a general conflict does not hold work assignment)."""
    return ("수리 충돌 경고 — 이 부서(%s)에는 합쳐지지 않은 일반 수리 충돌 %d건이 남아 있습니다: %s. 작업 배정은 막지 않습니다"
            "(이 행들의 파일은 이 부서에서 수리 결과와 다를 수 있습니다). 합치는 길: 이 부서 워커가 "
            "`cys repair begin --joins <R>` 로 합친 뒤 `cys repair recheck <R>` (행별 사유: `cys repair status`)"
            % (key, len(ids), ", ".join(ids)))


def _lane_conflict_unlisted_warning(key, why):
    """P3-FIX1 (c): the gate is open and could not say which general conflicts this lane holds — the ticket says so, in
    plain words (never nothing: since P3 an open gate with conflict rows leaves the warning as the only signal)."""
    return ("수리 충돌 경고 — 이 부서(%s)의 일반 수리 충돌 목록을 확인할 수 없습니다(%s). 합쳐지지 않은 충돌이 남아 있을 수 "
            "있습니다: `cys repair status` 로 직접 확인하세요. 작업 배정은 막지 않습니다" % (key, why))


def _summary_told(line):
    """HH7: 같은 요약 줄은 한 번만 — 표식은 이 도구 자신의 상태 파일(수리 장부 밖). 쓸 수 없으면 다음에 다시 낸다."""
    key = hashlib.sha256(line.encode("utf-8")).hexdigest()[:16]
    path = os.path.join(pack_dir(), "state", REPAIR_SUMMARY_STATE)
    try:
        with open(path, encoding="utf-8") as f:
            told = json.load(f).get("told", [])
    except Exception:                            # noqa: BLE001 — 없음·손상 = 아직 말하지 않음(한 번 더 말할 뿐)
        told = []
    if not isinstance(told, list):
        told = []
    if key in told:
        return True
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        # owned_dir = the pack (a stable root, never the target's own folder); 0o666 = what open(tmp, "w") made
        javis_safe_io.write_atomic(path, json.dumps({"told": (told + [key])[-50:]}), pack_dir(), mode=0o666)
    except Exception:                            # noqa: BLE001 — 표식 실패 = 다음 호출에 다시 낸다(HH7)
        pass
    return False


def _owner_token_line(token, path):
    """T4 의 넘겨준 문구(task-prompt `--owner-token`): 정확히 한 줄 `주인 지시 표: <ot-…> (규칙 문서 <path>)`.
    경로는 `--owner-token-path` 또는 수리 장부의 표 기록(`repairs/owner-tokens/<sha256(표)>.json` 의 paths[0])."""
    if not re.fullmatch(r"ot-[A-Za-z0-9]{26}", token or ""):
        return None, "주인 지시 표의 형식이 아닙니다(ot- 뒤 26자): %r" % token
    if not path:
        local = os.environ.get("CYS_LOCAL_DIR") or os.path.join(os.path.dirname(os.path.abspath(pack_dir())), "local")
        rec = os.path.join(local, "repairs", "owner-tokens", hashlib.sha256(token.encode("utf-8")).hexdigest() + ".json")
        try:
            with open(rec, encoding="utf-8") as f:
                path = (json.load(f).get("paths") or [None])[0]
        except Exception as e:                   # noqa: BLE001
            return None, "주인 지시 표의 규칙 문서를 찾을 수 없습니다(--owner-token-path 로 넘기세요): %s" % e
    if not isinstance(path, str) or not path or "\n" in path:
        return None, "주인 지시 표의 규칙 문서 경로가 없습니다(--owner-token-path)"
    return "주인 지시 표: %s (규칙 문서 %s)" % (token, path), None


_TRIGGER_CLI = {"owner_order": "owner-order", "grant": "grant", "update": "update"}


def _merge_reason_line(v, lane_key):
    """RULINGS IK2: 그 부서 행에 남은 까닭 한 줄(없으면 None) — 워커가 바이트가 오지 않았는지·검사가 실패했는지를 안다."""
    for row in (v.get("lane_rows") or []):
        if isinstance(row, dict) and lane_key is not None and row.get("lane") == lane_key:
            reason = row.get("reason")
            if isinstance(reason, str) and reason.strip():
                return "  까닭(이 부서의 행 · %s): %s" % (row.get("state_label") or row.get("state") or "?", reason.strip())
    return None


def _merge_hook_ops_line(v, lane_key):
    """RULINGS JI1: 그 부서가 이 수리에 대해 **마친** 훅 작업 한 줄 — 데몬이 동작 기록에서 읽은 것(하나의 출처).
    기록을 읽지 못했으면 그 문장("확인할 수 없습니다")을, 마친 것이 없으면 None."""
    unreadable = v.get("hook_ops_unreadable")
    if isinstance(unreadable, str) and unreadable.strip():
        return "  " + unreadable.strip()
    texts = [o.get("text") for o in (v.get("hook_ops") or [])
             if isinstance(o, dict) and lane_key is not None and o.get("lane") == lane_key and isinstance(o.get("text"), str)]
    if texts:
        return "  이 부서가 마친 훅 작업: " + " · ".join(texts)
    return None


def _not_propagated_here(v, repair, lane_key):
    """RULINGS KI1 (KF2): 묻는 부서에 전파되지 않는 수리(규칙 문서 수리 · resolves 수리)면 그 까닭 한 줄, 아니면 None.
    분류를 여기서 다시 가리지 않는다 — 데몬의 `status` 가 이미 준 답을 읽는다: 그 수리의 전파 부서 목록(`lanes` —
    데몬이 부서 등록부를 읽어 `propagation_complete` 를 판정했을 때만)에 묻는 부서가 없거나, 그 부서의 안내 행이
    있으면 전파 대상이 아니다. 문장은 그 안내 행의 것을 그대로 쓴다(아직 행이 없으면 같은 뜻의 한 줄)."""
    if lane_key is None:
        return None
    row = next((x for x in (v.get("lane_rows") or []) if isinstance(x, dict) and x.get("lane") == lane_key), None)
    lanes = v.get("lanes")
    outside = isinstance(v.get("propagation_complete"), bool) and isinstance(lanes, dict) and lane_key not in lanes
    if not outside:
        return None
    reason = row.get("reason") if isinstance(row, dict) else None
    if isinstance(reason, str) and reason.strip():
        return "%s: %s" % (repair, reason.strip())
    return ("%s: 이 수리는 이 부서(%s)에 전파되지 않습니다(전파 부서: %s) — 이 부서에 필요하면 이 부서의 주인 지시로 "
            "이 부서의 수리를 시작하세요" % (repair, lane_key, ", ".join(sorted(lanes)) or "-"))


def _protected_step3(cys):
    """A5795(규칙 0 · CEO A5840): 서명 뒤에 되는 일은 운영체제마다 다르고 본체가 정한다(src/pack.rs script_guide "merge-ticket").
    받은 문장을 그대로 싣고, 문장이 안 오면(옛 cys) 승인을 약속하지 않는다."""
    try:
        r = subprocess.run([cys, "pack-ownership", "<파일>", "--guide", "merge-ticket", "--json"], capture_output=True,
                           timeout=REPAIR_GATE_TIMEOUT_S)
        said = json.loads(r.stdout.decode("utf-8", "replace")) if r.returncode == 0 else None
    except Exception:                            # noqa: BLE001
        said = None
    return said if isinstance(said, str) and said else (
        "리뷰어1·리뷰어2 서명을 받는다 — 그다음 할 일은 cys repair status <새 수리 번호> 가 말한다")


def _merge_ticket_lines(repair, lane_key=None):
    """E-4-11/12 · AU6 · AR4: 그 부서 워커가 **그대로** 실행할 수리 명령 줄 — `--files`(R 의 파일 대상 전부)와
    `--trigger`(R 자신의 계기)를 늘 싣는다. 일반 경로 = `--joins` + `recheck`(H8), 기동 필수·보호장치 경로 =
    그 부서의 수리 `--resolves`(R1 / T1 · HJ1). IK2: 그 부서 행의 까닭을 머리 다음 줄에 싣는다. JI1: 그 부서가 마친
    훅 작업(동작 기록에서 읽은 것)을 그 다음 줄에 싣는다."""
    if not re.fullmatch(_REPAIR_ID, repair or ""):
        return None, "--merge 값이 수리 번호(R-<숫자>)가 아닙니다: %r" % repair
    cys = shutil.which("cys")
    if not cys:
        return None, "cys 명령을 찾을 수 없어 %s 의 기록을 읽지 못했습니다" % repair
    try:
        r = subprocess.run([cys, "repair", "status", repair, "--json"], capture_output=True, timeout=REPAIR_GATE_TIMEOUT_S)
        v = json.loads(r.stdout.decode("utf-8", "replace")) if r.returncode == 0 else None
    except Exception as e:                       # noqa: BLE001
        return None, "%s 의 기록을 읽지 못했습니다(%s)" % (repair, e)
    if not isinstance(v, dict):
        return None, "%s 의 기록을 읽지 못했습니다(exit %s)" % (repair, getattr(r, "returncode", "?"))
    # RULINGS KI1: a repair that does not propagate to this lane gets no ticket line at all
    outside = _not_propagated_here(v, repair, lane_key)
    if outside:
        return None, "병합 티켓을 내지 않습니다 — " + outside
    trigger = _TRIGGER_CLI.get(v.get("trigger"))
    files = [f.get("rel") for f in (v.get("files") or [])
             if isinstance(f, dict) and isinstance(f.get("rel"), str) and not str(f.get("kind", "")).startswith("hook")
             and not (isinstance(f.get("kind"), dict) and "hook_unregister" in f.get("kind"))]
    # RULINGS IG6: the repair's HOOK targets are kept (`--unregister-hook EVENT:SCRIPT`) — a hook-only repair's
    # conflict is merged through them; a hook entry that cannot be read gives no ticket
    hooks = []
    for f in (v.get("files") or []):
        kind = f.get("kind") if isinstance(f, dict) else None
        if isinstance(kind, dict) and "hook_unregister" in kind:
            h = kind.get("hook_unregister")
            ev, sc = (h.get("event"), h.get("script")) if isinstance(h, dict) else (None, None)
            if not (isinstance(ev, str) and ev and isinstance(sc, str) and sc):
                return None, "%s 의 훅 대상을 읽지 못했습니다" % repair
            hooks.append("%s:%s" % (ev, sc))
    if trigger is None or not (files or hooks):
        return None, "%s 의 계기나 파일 대상을 읽지 못했습니다" % repair
    import shlex
    fl = " ".join(shlex.quote(x) for x in files)
    targets = " ".join((["--files " + fl] if files else []) + ["--unregister-hook " + shlex.quote(h) for h in hooks])
    reason = _merge_reason_line(v, lane_key)
    hook_ops = _merge_hook_ops_line(v, lane_key)
    head_extra = [x for x in (reason, hook_ops) if x]
    if v.get("classification") in ("boot_critical", "protection_related"):
        if not files:
            return None, "%s 의 파일 대상을 읽지 못했습니다" % repair
        return [
            "병합 티켓 — %s(기동 필수·보호장치): 이 부서의 수리로 맞춘다(합치기 모드는 이 경로에 없다 · RULINGS R1/T1)" % repair,
        ] + head_extra + [
            "  1) cys repair begin --files %s --trigger %s --resolves %s" % (fl, trigger, repair),
            "  2) 작업 사본에 후보를 만든 뒤: cys repair record <새 수리 번호> --note \"<무엇을 맞췄는지>\"",
            "  3) " + _protected_step3(cys),
        ], None
    return [
        "병합 티켓 — %s: 이 부서의 충돌을 이 부서 워커가 합친다(H8)" % repair,
    ] + head_extra + [
        "  1) cys repair begin %s --joins %s --trigger %s" % (targets, repair, trigger),
        "  2) 이 부서의 살아 있는 파일에 %s 의 바꿈을 합친다(바꾸거나, 지금 내용이 맞으면 그대로 둔다)" % repair,
        "  3) cys repair recheck %s" % repair,
    ], None


def _ticket_gate(prefix, args, lane_token):
    """THE one gate of every ticket builder (Q4 · K6): `(rc, 티켓에 덧붙일 줄들)` — rc 가 None 이 아니면 티켓을 내지
    않는다(이미 stderr 에 까닭을 썼다). 관문 결과·HQ 요약(HH7)·주인 지시 표 한 줄·병합 명령이 이 한 함수에서 나온다."""
    merge = getattr(args, "merge", None)
    token = getattr(args, "owner_token", None)
    repair_ticket = bool(getattr(args, "repair", None) or merge or token)
    if getattr(args, "repair", None) and not re.fullmatch(_REPAIR_ID, args.repair):
        print("[%s] --repair 는 수리 번호(R-<숫자>)만 허용: %r" % (prefix, args.repair), file=sys.stderr)
        return 2, []
    extra = []
    if token:
        line, why = _owner_token_line(token, getattr(args, "owner_token_path", None))
        if line is None:
            print("[%s] %s — 티켓 미출력" % (prefix, why), file=sys.stderr)
            return 2, []
        extra.append(line)
    key, key_why = _gate_lane_key(lane_token)
    if merge:
        lines, why = _merge_ticket_lines(merge, key)
        if lines is None:
            print("[%s] %s — 티켓 미출력" % (prefix, why), file=sys.stderr)
            return 2, []
        extra.extend(lines)
    why = key_why
    if key is None:
        verdict, reply, why = "unknown", None, why
    else:
        verdict, reply, why = _repair_gate(key)
    if verdict == "open":
        print("[%s] 작업 배정 관문: 열림 (%s)" % (prefix, key), file=sys.stderr)
    elif verdict == "held":
        cause = ((reply or {}).get("cause") or {}).get("text") or "?"
        if not repair_ticket:
            print("[%s] 작업 배정 관문: 보류 (%s) — %s · 일반 작업 티켓은 내지 않는다(수리 티켓 --repair/--merge 와 "
                  "팀 편성은 막지 않는다) — 티켓 미출력" % (prefix, key, cause), file=sys.stderr)
            return 1, []
        print("[%s] 작업 배정 관문: 보류 (%s) — 수리 티켓이라 낸다 · %s" % (prefix, key, cause), file=sys.stderr)
    else:
        if not repair_ticket:
            print("[%s] 작업 배정 관문을 확인할 수 없어 일반 작업 티켓을 보류한다(%s) — 티켓 미출력 · 수리 티켓"
                  "(--repair/--merge)은 낸다" % (prefix, why), file=sys.stderr)
            return 1, []
        print("[%s] 작업 배정 관문을 확인할 수 없음(%s) — 수리 티켓이라 낸다" % (prefix, why), file=sys.stderr)
    summary = (reply or {}).get("conflict_summary")
    own, _w = _issuer_lane()
    if isinstance(summary, str) and summary and own == BASE_LANE and not _summary_told(summary):
        print("[%s] %s" % (prefix, summary), file=sys.stderr)
    # P3 (0.15.5 · CAUSE-A2 option 2): a general conflict row does not hold the gate — EVERY ticket of the lane
    # carries it as a warning (not once per summary: that filter is the finding D4 of the cut U3 branch)
    warn_ids, why_ids = _lane_conflict_ids(reply)
    if warn_ids:
        extra.append(_lane_conflict_warning(warn_ids, key))
    elif warn_ids is None and verdict == "open":
        extra.append(_lane_conflict_unlisted_warning(key, why_ids))   # P3-FIX1 (c): open + no readable field ≠ silent
    return None, extra


GRAPH_LEDGER = "graph-ledger.jsonl"


def _graph_ledger_row(verb, graph, node, error):
    """The ONE writer of a 'graph-check-did-not-run' row (<pack>/round/graphs/graph-ledger.jsonl). It lives here, not in
    javis_taskgraph, so the row is written also when that module cannot be imported."""
    pack = pack_dir()
    d = os.path.join(pack, "round", "graphs")
    os.makedirs(d, exist_ok=True)
    row = {"ts": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "verb": verb, "graph": graph, "node": node,
           "event": "graph-check-did-not-run", "error": error}
    # owned_dir = the pack, so a linked round/ or round/graphs/ is refused (codex M1); 0o666 = what open(.., "a") made
    javis_safe_io.append_owned(os.path.join(d, GRAPH_LEDGER), json.dumps(row, ensure_ascii=False) + "\n", pack,
                               mode=0o666)


def _graph_step(prefix, args):
    """The task-graph step of a ticket builder (0.15.2 · S1-TASKGRAPH): `(rc, lines for the ticket)`.
    rc None = the ticket goes out. Without --graph / --node nothing runs and javis_taskgraph is never imported
    (a single ticket is a 1-node graph and passes at once). A refusal is a SHAPE verdict on this node only (a closed
    list); anything else that fails - the import included - never stops the ticket: it carries the line
    'GRAPH CHECK DID NOT RUN: <error>' and one ledger row is written here."""
    graph, node = getattr(args, "graph", None), getattr(args, "node", None)
    if graph is None and node is None:
        return None, []
    if not graph or not node:
        print("[%s] --graph and --node go together (the work's graph and this ticket's node in it)" % prefix,
              file=sys.stderr)
        return 2, []
    try:
        import javis_taskgraph
        lines, rc, error = javis_taskgraph.ticket_step(prefix, graph, node, pack_dir())
    except Exception as e:  # the tool is missing or broken - not a verdict on the graph
        lines, rc, error = [], None, "%s: %s" % (type(e).__name__, e)
    if error is None:
        return rc, lines
    msg = "GRAPH CHECK DID NOT RUN: %s" % error
    print("[%s] %s" % (prefix, msg), file=sys.stderr)
    try:
        _graph_ledger_row(prefix, graph, node, error)
    except OSError as le:
        print("[%s] graph ledger row not written: %s" % (prefix, le), file=sys.stderr)
    return None, [msg]


def cmd_task_prompt(args):
    # 역할명은 kebab-case만 — 오류 메시지·launch 안내 명령에 그대로 보간되므로 위생 처리(주입 차단).
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", args.to):
        print("[task-prompt] --to 역할명은 kebab-case(a-z0-9-)만 허용: %r" % args.to,
              file=sys.stderr)
        return 2
    # 생존 게이트 (절대지침 5차-1): "워커가 정상 작동하는 것을 확인한 후 작업 지시를 내린다"
    # — 이 확인은 눈대중이 아니라 cys status의 agent_alive로만 확정한다.
    # ★일회용(fresh) 경로 예외(D5/B2): --no-survival-gate면 생략한다 — 워커 surface는 실행 시점에
    #   schedule --fresh가 worker-fresh-*로 생성(+디렉티브 주입)하므로 지금 생존 확인은 의미가 없다.
    #   (raw pane 주입이 아니라 디렉티브 주입 워커이므로 무계약·치명 결함 위험 없음.)
    # ★0.14.56 #6 — 생존 게이트의 두 형식(CEO ruling 2026-10-28 22:40 `ebe8081218a26eb5` §1). 실패 방향을 줄마다 선언한다:
    #   ① `--surface` 없음 = **0.14.55 게이트 그대로**: `--to` 역할을 가진 산 좌석이 **아무나** 있으면 발부한다.
    #      헌장이 부르는 경로라 그 역할의 산 좌석이 둘이어도 rc 1 로 답하지 않는다 — 실패 방향은 '발부'다. 잘못 고른
    #      todo 파일은 보이고 고칠 수 있는 결함이지만, 막힌 위임은 헌장을 그대로 따른 좌석 전부를 멈춘다.
    #      산 좌석이 하나도 없으면 종전대로 거부(rc 1)한다.
    #   ② `--surface N` = 티켓이 실제로 갈 **그 행**을 `row_alive`(live_roles 와 같은 술어)로 잰다(#6-b · CEO 실측:
    #      surface:133 으로 보내는 중에 종전 게이트는 `worker`(s126)를 보고했다). 실패 방향 — 그 행이 죽었으면 거부
    #      (rc 1 · 같은 역할의 다른 산 좌석은 이 티켓의 수신자가 아니다) · 수신자가 이 데몬에 있다고 레인으로 밝히지 않았으면
    #      판정하지 않고 발부하되 'liveness UNVERIFIED' 를 stderr 와 티켓 머리에 함께 싣는다(아래 ★PKG-3A M2) · 생존 게이트를 생략하면
    #      발부하되 역할을 읽지 않았으므로 우회 줄이 "master 에 보고" 를 이름으로 말한다(추측 0).
    #   ★status 수집 실패는 두 형식 모두 종전대로 거부(rc 2)다.
    #   ★PKG-3A M2(HEAD-RULING-PKG3A-R1 §1 · head answer to the w53 plan) — ②는 수신자가 **발부자 데몬에 있다고 레인
    #      이름으로 밝힌** `<lane>/surface:N` 일 때만 그 행을 잰다(`_issuer_lane` 과 일치). 맨 번호(`N`·`surface:N`)·다른
    #      레인·발부자 레인 미상은 판정하지 않는다 — 번호는 데몬마다 겹쳐서 이 데몬의 같은 번호 행은 남의 좌석일 수 있다.
    #      그때는 거부하지 않고 UNVERIFIED 를 stderr 와 티켓 머리에 싣고, 역할을 읽지 않았으므로 역할 기반 todo 우회도
    #      싣지 않는다("master 에 보고"). 발부자 레인을 밝혔는데 그 행이 이 데몬에 없으면 그런 좌석이 없는 것이다 → 거부.
    sid = lane = ref = None
    surface = getattr(args, "surface", None)
    if surface is not None:
        m_sf = re.fullmatch(r"(?:(%s)/)?(?:surface:)?([0-9]+)" % _LANE_TOKEN, surface)
        if not m_sf:
            print("[task-prompt] --surface 는 N · surface:N · <lane>/surface:N · <lane>/N 만 허용: %r" % surface,
                  file=sys.stderr)
            return 2
        lane, sid = m_sf.group(1), int(m_sf.group(2))
        ref = ("%s/surface:%d" % (lane, sid)) if lane else ("surface:%d" % sid)
    liveness_note = None
    recipient = None
    if sid is not None:
        recipient = {"surface": ref, "role": None, "why": "생존 게이트를 생략해 status 를 읽지 않았다"}
    if not getattr(args, "no_survival_gate", False):
        status = cys_status()
        if status is None:
            print("[task-prompt] cys status 수집 실패(데몬 미가동?) — `cys ping` 확인 후 재실행. "
                  "대상 생존 미확인 상태로는 티켓을 내지 않는다.", file=sys.stderr)
            return 2
        if sid is None:
            # ① 0.14.55 게이트 — 아래 본문은 9da2418d 의 바이트를 한 단계 들여 옮긴 것이다.
            if not live_roles(status).get(args.to):
                print("[task-prompt] 대상 '%s' 미기동 — 티켓 미출력. `cys boot`(4종 의무 기동) 또는 "
                      "`cys launch-agent --role %s --agent claude`로 기동 후 재실행하라."
                      % (args.to, args.to), file=sys.stderr)
                return 1
            # '정상 작동' 보조 신호: 장기 idle(기본 5분 — CYS_IDLE_SECONDS와 동기)은 hang일 수
            # 있다 — 차단은 아니고 경고만(지시 대기 중인 워커도 idle이므로 alive가 결정 기준,
            # idle은 §5 능동 점검 트리거). 같은 role의 죽은 stale surface는 건너뛴다.
            try:
                idle_thr = int(os.environ.get("CYS_IDLE_SECONDS", "300"))
            except ValueError:
                idle_thr = 300
            for s in status.get("surfaces", []):
                if s.get("role") == args.to and s.get("agent_alive"):
                    idle = s.get("idle_secs")
                    if isinstance(idle, (int, float)) and idle >= idle_thr:
                        print("[task-prompt] 주의: '%s' idle %d초 — hang 여부를 read-screen으로 "
                              "확인 후 전송하라(§5 능동 점검)." % (args.to, int(idle)), file=sys.stderr)
                    break
        else:
            # ② 수신 surface 게이트 — 발부자 레인을 이름으로 밝힌 행만 잰다(위 ★PKG-3A M2)
            target = None
            own, own_why = _issuer_lane()
            if lane is None:
                unv = "recipient daemon not named - use <lane>/surface:N"
            elif own is None:
                unv = "this daemon's lane is unknown: %s" % own_why
            elif lane != own:
                unv = "recipient on lane %s, this daemon is %s" % (lane, own)
            else:
                unv = None
            matched = [s for s in status.get("surfaces", []) if s.get("surface_id") == sid] if unv is None else []
            if unv is not None:
                liveness_note = "liveness UNVERIFIED (%s)" % unv
                recipient["why"] = "%s 의 행을 이 데몬에서 판정하지 않았다 — %s" % (ref, liveness_note)
                print("[task-prompt] %s — %s: 번호는 데몬마다 겹치므로 이 데몬의 같은 번호 행으로 판정하지 않는다. "
                      "거부하지 않고 티켓 머리에 같은 줄을 싣는다." % (ref, liveness_note), file=sys.stderr)
            elif not matched:
                print("[task-prompt] 수신 %s 가 이 데몬(레인 %s)의 status 에 없다 — 티켓 미출력." % (ref, own),
                      file=sys.stderr)
                return 1
            elif not any(row_alive(s) for s in matched):
                print("[task-prompt] 수신 %s('%s') 미기동 — 티켓 미출력. 같은 역할의 다른 좌석이 살아 "
                      "있어도 그 좌석은 이 티켓의 수신자가 아니다." % (ref, matched[0].get("role") or "?"),
                      file=sys.stderr)
                return 1
            else:
                target = next(s for s in matched if row_alive(s))
                recipient.update(role=target.get("role"), why=None)
            # '정상 작동' 보조 신호(경고만 · 차단 아님): 경고는 수신 좌석 **그 행**의 idle 을 읽는다.
            try:
                idle_thr = int(os.environ.get("CYS_IDLE_SECONDS", "300"))
            except ValueError:
                idle_thr = 300
            if target is not None and target.get("agent_alive"):
                idle = target.get("idle_secs")
                if isinstance(idle, (int, float)) and idle >= idle_thr:
                    print("[task-prompt] 주의: %s('%s') idle %d초 — hang 여부를 read-screen으로 "
                          "확인 후 전송하라(§5 능동 점검)." % (ref, target.get("role"), int(idle)), file=sys.stderr)
    rules = extract_worker_rules()
    if rules is None:
        print("[task-prompt] 경고: WORKER_DIRECTIVE '절대 강조 4규칙' 추출 실패 또는 "
              "마커 불완전 — 하드 폴백(FALLBACK_RULES)으로 주입한다. 디렉티브를 점검하라"
              "(preflight C03).", file=sys.stderr)
        rules = FALLBACK_RULES
    # D4: 명시 --success가 없고 --manifest/--phase가 있으면 매니페스트 success_criteria 주입(명시 우선=하위호환)
    success = args.success
    if success is None:
        success, _ = resolve_manifest_phase(getattr(args, "manifest", None), getattr(args, "phase", None))
    prereq = resolve_prereq_block(
        _split_csv(getattr(args, "requires_skills", None)),
        _split_csv(getattr(args, "related_memory", None)),
        os.path.join(pack_dir(), "memory"))
    # ★#10(PREP #10) 장부 id — 지정 시 E1·P3 플레이스홀더를 실 id 로 확정하고, 미지정이면
    #   **그 사실을 stderr 1줄로 고지**한다. 종전에는 `<id>`·`<task-id>` 가 조용히 그대로 나가서
    #   워커가 치환을 잊으면 done 게이트가 대상 불일치로 거부했다(실패가 완료 보고 직전에 드러남).
    #   stdout(티켓 본문)은 오염시키지 않는다 — 발부 파이프라인이 그대로 소비한다.
    task_id = getattr(args, "task_id", None)
    if task_id and not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", task_id):
        print("[task-prompt] --task-id 는 영숫자·.·_·- 만 허용: %r" % task_id, file=sys.stderr)
        return 2
    if not task_id:
        print("[task-prompt] 장부 task id 미지정 — 티켓의 <id>/<task-id> 플레이스홀더를 워커가 "
              "스스로 치환해야 한다(javis_task.py create 로 등재 후 --task-id 전달 권장 · PREP #10)",
              file=sys.stderr)
    # ★0.15.0 T7b: 작업 배정 관문 — 이 티켓이 향하는 레인(`--surface <lane>/…` 의 레인, 없으면 발부자 레인)
    gate_rc, extra = _ticket_gate("task-prompt", args, lane)
    if gate_rc is not None:
        return gate_rc
    graph_rc, graph_lines = _graph_step("task-prompt", args)
    if graph_rc is not None:
        return graph_rc
    extra = graph_lines + extra
    ticket = build_task_ticket(args.task, args.scope, success, args.to, rules=rules,
                               output_format=getattr(args, "output_format", None),
                               prereq_block=prereq, dont=getattr(args, "dont", None),
                               tier_hint=getattr(args, "tier", None),
                               probes=_split_csv(getattr(args, "probes", None)),
                               task_id=task_id, liveness_note=liveness_note, recipient=recipient,
                               trailing_lines=extra,
                               **{k: getattr(args, k, None) for k in ("inputs", "check", "evidence", "stops_at",
                                                                     "result_to", "waits_for_owner")})
    print(ticket)
    return 0


# ── phase-plan: Task를 자기완결 Phase 티켓으로 분해 (영상 N6) ──
# 영상: Task=작업 통째, Phase=그 작업을 마치기 위해 나눈 단계들. 각 Phase는 독립 세션이
# "이것만 보고도" 완수하게 자기완결시켜 메인 컨텍스트를 보존한다(rule 인덱스 JSON + 페이지별 지침).
# ★실행은 코드가 `claude -p` raw subprocess를 띄우지 않는다(harness-creator PROMPT_RUNNER_ABSENT
# 철학·자원 거버넌스 충돌 회피) — 스킬이 Phase 티켓을 Workflow pipeline 또는 cys 워커 순차
# 위임으로 실행하도록 안내한다.
def phase_index_path(task):
    safe = re.sub(r"[^0-9A-Za-z가-힣_.-]", "_", task)[:80]
    return os.path.join(pack_dir(), "round", "PHASE-%s.json" % safe)


def cmd_phase_plan(args):
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", args.to):
        print("[phase-plan] --to 역할명은 kebab-case(a-z0-9-)만 허용: %r" % args.to,
              file=sys.stderr)
        return 2
    phases = [p.strip() for p in args.phases.split(";") if p.strip()]
    if not phases:
        print("[phase-plan] --phases가 비었거나 형식 오류(세미콜론 분리 비어있음): %r — "
              "예: --phases \"설계;구현;검증\"" % args.phases, file=sys.stderr)
        return 2
    # 4규칙 주입은 task-prompt와 동일 원천(추출→실패 시 하드 폴백). 위임 게이트(노드 생존)는
    # phase-plan이 즉시 위임하지 않으므로(스킬이 순차 위임) 적용하지 않는다 — 계획 산출 단계.
    rules = extract_worker_rules()
    if rules is None:
        print("[phase-plan] 경고: WORKER_DIRECTIVE '절대 강조 4규칙' 추출 실패 또는 "
              "마커 불완전 — 하드 폴백(전문)으로 강등 주입한다(약화 전파 차단).", file=sys.stderr)
        rules = FALLBACK_RULES
    prereq = resolve_prereq_block(
        _split_csv(getattr(args, "requires_skills", None)),
        _split_csv(getattr(args, "related_memory", None)),
        os.path.join(pack_dir(), "memory"))
    # ★0.15.0 T7b (Q4): phase-plan 도 티켓을 짓는다 — 같은 관문(발부자 레인 · 수리 티켓은 --repair)
    gate_rc, extra = _ticket_gate("phase-plan", args, None)
    if gate_rc is not None:
        return gate_rc
    graph_rc, graph_lines = _graph_step("phase-plan", args)
    if graph_rc is not None:
        return graph_rc
    n = len(phases)
    tickets = []
    index = {"task": args.task, "scope": args.scope, "phases": []}
    if graph_lines:
        index["graph"] = {"graph": args.graph, "node": args.node, "lines": graph_lines}
    for i, name in enumerate(phases, start=1):
        pid = "P%d" % i
        # 각 Phase는 자기완결 — 독립 세션이 이 티켓만 보고도 완수하도록 직전 Phase 산출물·
        # docs-diff 참조를 명시한다(영상: 페이지별 상세 지침·메인 컨텍스트 보존).
        prev = ("직전 Phase(%s) 산출물과 docs-diff(javis_docsdiff.py 변경 줄)를 참조하라."
                % ("P%d" % (i - 1)) if i > 1 else
                "이 작업의 첫 Phase다 — 컨텍스트의 구체화된 계획을 출발점으로 삼는다.")
        phase_task = "[%s/%d] %s — %s" % (pid, n, args.task, name)
        phase_scope = ("%s | 이 Phase만 독립 실행(자기완결): %s. %s 다른 Phase 작업·범위는 "
                       "건드리지 마라." % (args.scope, prev,
                       "산출물은 작업 폴더에 남기고 완료를 master에 push해 다음 Phase를 잇는다."))
        ticket = build_task_ticket(phase_task, phase_scope, args.success, args.to, rules=rules,
                                   prereq_block=prereq, dont=getattr(args, "dont", None))
        tickets.append((pid, name, ticket))
        index["phases"].append({"id": pid, "name": name, "status": "pending"})
    p = phase_index_path(args.task)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    try:  # owned_dir = the pack; 0o666 = what open(p, "w") made
        javis_safe_io.write_atomic(p, json.dumps(index, ensure_ascii=False, indent=2), pack_dir(), mode=0o666)
    except javis_safe_io.Refused as e:  # a refused index (Windows: always) prints no ticket, as an unwritable one did
        print("[phase-plan] PHASE index not written (%s) - no ticket printed" % e, file=sys.stderr)
        return 1
    # 사람이 읽는 티켓들(각 Phase 자기완결) + 기계 인덱스 경로를 출력.
    blocks = []
    blocks.append("[phase-plan] Task를 %d개 자기완결 Phase로 분해 — 인덱스: %s" % (n, p))
    blocks.append("실행: 코드는 claude -p를 띄우지 않는다. 아래 Phase 티켓을 Workflow "
                  "pipeline 또는 cys 워커로 순차 위임하라(각 Phase 독립 세션·메인 컨텍스트 보존).")
    blocks.extend(graph_lines)
    for pid, name, ticket in tickets:
        blocks.append("")
        blocks.append("════════ %s · %s ════════" % (pid, name))
        blocks.append(ticket)
    blocks.extend(extra)
    print("\n".join(blocks))
    return 0


# ── round 장부 (결정론 라운드 추적) ──
def round_path(task):
    safe = re.sub(r"[^0-9A-Za-z가-힣_.-]", "_", task)[:80]
    return os.path.join(pack_dir(), "round", "ORCHESTRATION-%s.md" % safe)


# ★task 의 신원은 **슬러그도 표시문자열도 아니다**(codex R2 blocking-5): `round_path` 의 슬러그는
#   `a/b` 와 `a_b` 를 한 파일로 접고, 감사 새니타이즈(`_audit_text`)는 `a/b` 와 `a|b` 를 같은
#   문자열로 접으며 400자에서 자른다. 표시용 정규화로 **신원 비교**를 하면 그 두 접힘이 서로
#   다른 우회로가 된다. 그래서 신원은 원문 바이트의 sha256 하나로 고정하고, 장부 헤더·사이드카
#   이벤트·귀속 판정이 **모두 그 값**을 쓴다(같은 task 의 정의가 하나뿐이게).
def task_id(task):
    """task 원문(무절단)의 sha256 hex — 장부·사이드카·게이트가 공유하는 유일 신원."""
    return hashlib.sha256(str(task or "").encode("utf-8", "surrogatepass")).hexdigest()


LEDGER_HEADER_RE = re.compile(r"^#\s*ORCHESTRATION 라운드 장부\s*—\s*(.*)$")
LEDGER_TASKID_RE = re.compile(r"^<!--\s*task-id:\s*([0-9a-f]{64})\s*-->\s*$")


def ledger_identity(path):
    """장부 머리에서 (표시 task, task-id) 를 읽는다 — 없으면 (None, None)(구 장부 = 호환)."""
    disp, tid = None, None
    try:
        with open(path, "rb") as f:
            raw = f.read(8192)
    except OSError:
        return None, None
    for chunk in raw.split(b"\n")[:8]:
        try:
            ln = chunk.decode("utf-8").strip()
        except UnicodeDecodeError:
            continue
        m = LEDGER_HEADER_RE.match(ln)
        if m and disp is None:
            disp = m.group(1).strip()
        m2 = LEDGER_TASKID_RE.match(ln)
        if m2 and tid is None:
            tid = m2.group(1)
    return disp, tid


def ledger_owner_mismatch(path, task):
    """이 장부가 **다른 task** 의 것인가 — 반환 사유|None.

    ★슬러그가 겹치는 두 task(`a/b` vs `a_b`)는 같은 장부·같은 사이드카를 쓴다. 사이드카는
      귀속이 있어 남의 결속·종결을 물려받지 않지만, **장부 행 자체**는 공유돼 남의 행이
      이쪽 라운드에 완결권을 주고 `gate_verdicts` 에도 섞였다(codex R2 blocking-7 · R1 §6 (A)(B)).
      귀속을 강제하면 두 방향이 함께 닫힌다.
    ★신판 장부는 `task-id`(원문 sha256)로 정확히 비교한다. 구 장부는 그 줄이 없으므로 표시
      문자열 원문 비교로만 걸러낸다(약한 비교 = 이전과 같은 정도 · 이주 경계를 문서화한다).
    """
    disp, tid = ledger_identity(path)
    if tid:
        if tid == task_id(task):
            return None
        return ("이 장부는 다른 task 의 것이다(장부 task-id %s… ≠ 이 호출 %s… · 장부 표기 %r) — "
                "`round_path` 슬러그가 겹쳤다. 같은 장부를 이어 쓰려면 **장부 표기 그대로** "
                "`--task` 를 주고, 다른 작업이면 겹치지 않는 이름을 써라."
                % (tid[:12], task_id(task)[:12], disp))
    # ★성찰 R4 N18: **양쪽 같은 정규화**로 비교한다. 종전은 `disp`(장부에서 읽으며 `.strip()`
    #   된 값) 대 `str(task)`(원문) 였다 — 후행 공백·탭·개행이 든 표기로 만든 구 장부에 **같은
    #   표기로** append 해도 영원히 거부됐고(안내는 "장부 표기 그대로 `--task` 를 줘라" = 이미 한
    #   일을 하라는 말이었다), 이 검사는 다른 무엇보다 먼저 도는데 override 경로가 없어 진행
    #   중이던 라운드 장부가 업그레이드 순간 **append 불능**이 됐다(자율 루프 정지 방향).
    #   신판 장부의 헤더는 `_audit_text(task)` 로 쓰므로 그 함수가 이 비교의 정본 정규화다.
    if disp is not None and _audit_text(disp) != _audit_text(task):
        return ("이 장부는 다른 task 의 것으로 보인다(장부 표기 %r ≠ 이 호출 %r · 구 장부라 "
                "task-id 가 없다) — 같은 장부를 이어 쓰려면 장부 표기 그대로 `--task` 를 주고, "
                "표기를 헤더에 담을 수 없는 경우(개행 등)는 **헤더 줄을 직접 고쳐 이주하라**: "
                "첫 줄을 `# ORCHESTRATION 라운드 장부 — %s` 로 바꾸거나 그 아래에 "
                "`<!-- task-id: %s -->` 한 줄을 넣으면 그 뒤로는 신원이 정확히 비교된다."
                % (disp, task, _audit_text(task), task_id(task)))
    return None


def backfill_ledger_task_id(path, task):
    """구 장부(0.14.30 · `task-id` 주석 없음)에 신원 주석을 **한 번** 심는다 — 반환 심었는지.

    ★왜(성찰 R4 N18): 신원 비교가 **통과한 첫 기록** 때 정본 신원(sha256)을 심어 두면 다음
      호출부터는 표시 문자열이 아니라 `task-id` 정확 비교로 넘어가 이주가 끝난다(표시 표기의
      정규화 차이가 영구 거부를 만드는 길이 그 장부에서 닫힌다).
    ★반드시 **잠금을 쥔 채** 부른다(`write_ledger_header` 와 같은 자리). 실패는 조용히 무시한다 —
      심지 못해도 기록은 계속돼야 한다(이주 실패가 기록을 막으면 그것이 더 나쁘다).
    """
    try:
        with open(path, "r", encoding="utf-8", errors="surrogateescape") as f:
            body = f.read()
    except OSError:
        return False
    lines = body.split("\n")
    hdr = None
    for i, ln in enumerate(lines[:8]):
        if LEDGER_TASKID_RE.match(ln.strip()):
            return False                       # 이미 신원이 있다 — 이주 끝
        if hdr is None and LEDGER_HEADER_RE.match(ln.strip()):
            hdr = i
    if hdr is None:
        return False                           # 헤더가 없다(형상 미상) — 손대지 않는다
    lines.insert(hdr + 1, "<!-- task-id: %s -->" % task_id(task))
    tmp = "%s.mig.%d.tmp" % (path, os.getpid())
    try:
        with open(tmp, "w", encoding="utf-8", errors="surrogateescape") as f:
            f.write("\n".join(lines))
            _fsync(f)
        os.replace(tmp, path)                  # 잠금 안이므로 남의 행을 덮지 않는다
        return True
    except OSError:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        return False


def ledger_header_text(task):
    """장부 헤더 원문 — 표시 줄 + **task-id 주석**(신원의 정본)."""
    return (
        "# ORCHESTRATION 라운드 장부 — %s\n"
        "<!-- task-id: %s -->\n\n"
        "> 라운드 루프(운영계약 §6-5·§6-6). 완료조건: **잠근 합격 기준의 미달 항목 0**"
        "(외부 리뷰어 판정) 또는 %dR 상한 도달 — 먼저 온 것이 종결 사유다.\n"
        "> 자기채점 금지 · 점수(0-100) 금지(§6-4) — 판정은 producer≠evaluator(외부 리뷰어)의\n"
        "> verdict enum + evidence(file:line)다. 기록값 칸은 등급이 아니라 증거 발췌다.\n\n"
        "| 라운드 | 평가자 | 기록값 | 판정 |\n|---|---|---|---|\n"
        % (_audit_text(task), task_id(task), MAX_ROUNDS)
    )


def write_ledger_header(path, task):
    """장부를 **원자적으로** 만든다(잠금을 쥔 채 호출). 반환 (ok, 사유).

    ★부분 헤더가 보이면 안 된다(codex R2 blocking-3): 종전엔 `open(p,"x")` 로 **빈 파일**을 먼저
      만들고 헤더를 썼다 — 그 사이에 다른 writer 가 '이미 존재' 로 보고 행을 append 하면 뒤이은
      헤더 쓰기가 그 행을 **0 오프셋부터 덮었다**. 임시 파일에 다 쓰고 `os.replace` 로 공개하면
      파일은 '없음' 아니면 '완성' 둘 중 하나다.
    """
    if os.path.exists(path):
        # 구 장부 이주(성찰 R4 N18) — 신원 비교를 이미 통과한 자리다. 실패해도 기록은 계속된다.
        backfill_ledger_task_id(path, task)
        return True, ""
    tmp = "%s.init.%d.tmp" % (path, os.getpid())
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(tmp, "w", encoding="utf-8") as f:
            f.write(ledger_header_text(task))
            _fsync(f)
        os.replace(tmp, path)
        return True, ""
    except OSError as e:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        return False, "장부 생성 실패(%s)" % e


def cmd_round_init(args, gate=True):
    # ★(부트 v2 §2-9 · A1-6) ACK 사전검사는 `round-init` **명령**에만 건다 — 장부 생성이라는
    #   기계 행위가 아니라(round-log 는 ACK 소비자 표에 없다). `gate=False` 는 그 구분을 위한
    #   내부 스위치로 남긴다.
    # ★R2: `round-log` 는 더 이상 이 함수를 부르지 않는다. 헤더 생성은 결속·행과 **같은 잠금
    #   안**에서 `write_ledger_header` 가 한다(잠금 밖 헤더 쓰기가 남의 행을 덮던 경로를 닫았다).
    if gate:
        _blocked, _lines = ack_gate_precheck("round-init")
        for _l in _lines:
            print(_l, file=sys.stderr)
        if _blocked:
            return CHECK_EXIT_ACK_PENDING
    p = round_path(args.task)
    try:
        os.makedirs(os.path.dirname(p), exist_ok=True)   # 잠금 **전**에 부모를 준비한다
    except OSError as e:                                 # (codex R2 major-7 A: 첫 장부가 영영 안 생긴다)
        print("[round-init] 거부: round 디렉터리를 만들 수 없다(%s)" % e, file=sys.stderr)
        return 2
    own = ledger_owner_mismatch(p, args.task)
    if own:
        print("[round-init] 거부: %s" % own, file=sys.stderr)
        return 2
    # ★생성도 append 와 **같은 뮤텍스**를 쓴다(codex R2 blocking-1·3): 독립 `round-init` 이
    #   잠금 밖에서 헤더를 쓰면, 그 사이 `round-log` 가 append 한 행을 헤더가 덮는다.
    with _best_effort_lock(p) as lk:
        if lk.blocked:
            print("[round-init] 거부: %s" % lock_blocked_reason(
                lk, "직렬화 없이 헤더를 쓰면 이미 기록된 행을 덮는다."), file=sys.stderr)
            return 2
        if lk.unsupported:
            print("[round-init] 주의: 이 파일계에서 잠금을 만들 수 없다(%s) — 직렬화 없이 "
                  "진행한다(동시 writer 가 있으면 기록이 섞일 수 있다)." % lk.unsupported,
                  file=sys.stderr)
        if os.path.exists(p):
            print("이미 존재: %s (round-status로 확인)" % p)
            return 0
        ok, why = write_ledger_header(p, args.task)
    if not ok:
        print("[round-init] 거부: %s — 아무것도 기록되지 않았다(디스크·권한을 확인하라)." % why,
              file=sys.stderr)
        return 2
    print("라운드 장부 생성: %s" % p)
    return 0


def _cell(s):
    """Markdown 표 셀 새니타이즈 — 파이프·개행이 표 구조(parse_rounds)를 깨지 않게."""
    return str(s).replace("|", "/").replace("\n", " ").strip()


def stagnation_stop_recorded(events, task, rnd):
    """그 라운드의 `stagnation_stop` 이 **이미 기록돼 있는가** — 순수 함수(귀속 필터 동형).

    `stagnation_block_round` 와 달리 override 로 풀렸는지는 보지 않는다: 여기서 묻는 것은
    "그 종결이 이미 기록됐는가" 이고, 답이 참이면 **같은 종결을 다시 쓸 이유가 없다**
    (다시 쓰면 승인된 재개가 조용히 닫힌다).
    """
    tid = task_id(task) if task is not None else None
    for e in events:
        if e.get("event") != "stagnation_stop":
            continue
        if task is not None and not event_owned_by(e, task, tid):
            continue
        v = e.get("round")
        if isinstance(v, int) and not isinstance(v, bool) and v == rnd:
            return True
    return False


def _record_stagnation_stop(task, stop_round, requested_round, why, holding, events=None):
    """정체 종결을 사이드카에 남긴다 — **잠금 안에서 이력을 다시 읽은 뒤에만**.

    반환 True=남았다 · False=쓰지 못했다(고지 대상) · None=쓸 필요가 없었다.

    ★잠금 **밖에서** 계산한 종결이 승인된 재개를 다시 닫으면 안 된다(독립 재유도 X-2):
      `cmd_round_log` 는 rows·events 를 맨 위에서 읽고 그 **스냅샷으로** 선행 게이트를 돈다.
      그 사이(사이드카 잠금 대기는 최대 WP6_LOCK_WAIT) 다른 writer 가 종결을 기록하고
      `--override` 로 재개를 승인하면, 뒤늦은 append 가 `stagnation_stop` 을 한 줄 더 붙여
      `blocked` 를 `None → stop_round` 로 되돌린다 — 오너가 승인한 재개가 취소되고 다음 새
      라운드에 override 가 한 번 더 필요해진다.
    ★그래서 append 직전에 **같은 잠금 안에서** 이력을 다시 읽는다. 그 라운드의 종결이 이미
      기록돼 있으면(그리고 그것이 override 로 풀렸든 아니든) 다시 쓰지 않는다 — 종결의
      끈끈함은 첫 기록이 이미 담당하고, 재개 권한은 override 가 담당한다.
    ★`holding=True` 는 이미 커밋 잠금 안이고 이력도 그 잠금 안에서 읽은 값이다(중첩 잠금 금지).
      그 경로에도 **같은 한 줄 검사**를 준다(reviewer-claude 잔여 minor): 게이트 통과 후
      `--from-cmd`(최대 1800s)가 도는 사이 다른 writer 가 종결+override 를 기록한 형상에서는
      잠금 안 경로에서도 같은 재폐쇄가 성립한다. 이미 읽어 둔 `events` 를 한 번 훑으면 되므로
      비대칭을 남길 이유가 없다(`events=None` 이면 검사할 이력이 없다 — 종전대로 append).
    """
    rec = {"event": "stagnation_stop", "round": stop_round,
           "requested_round": requested_round,
           "reason": [_audit_text(w) for w in why]}
    if holding:
        if events is not None and stagnation_stop_recorded(events, task, stop_round):
            return None                # 이미 기록된 종결 — 승인된 재개를 다시 닫지 않는다
        return append_round_event(task, rec, lock=False)
    ctx = _best_effort_lock(round_path(task))
    with ctx:
        if getattr(ctx, "blocked", False):
            return False               # 경합이면 쓰지 않는다(호출자가 고지한다)
        if stagnation_stop_recorded(read_round_events(task), task, stop_round):
            return None                # 이미 기록된 종결 — 승인된 재개를 다시 닫지 않는다
        return append_round_event(task, rec, lock=False)


# ★성찰 R4 N3: 게이트가 **집행**하는 종료 사유 — `round_stop_reason` 의 우선순위 함수는
#   `stopped_budget` 을 `stopped_stagnation` **앞에서** 반환한다(정본이 정한 순서다: 헌장의 하드
#   상한이 정체보다 강하다). 그런데 게이트가 `stopped_stagnation` 하나만 집행하던 탓에, R10 에
#   상한이 차는 순간 사유가 budget 으로 바뀌면서 **정체 종결이 통째로 무장 해제**됐다 — R11·R12
#   가 rc 0 으로 열리고 `stagnation_stop` 은 0건인데 도구는 "무한 루프 금지" 를 출력했다(실측).
#   두 사유 모두 종결이고 재개는 `--override "<사유>"` 하나뿐이므로, 집행 목록을 여기 한 곳에
#   두고 게이트·문면이 그것을 공유한다(값 = 그 사유의 사람 문면 한 조각).
ROUND_STOP_ENFORCED = {
    "stopped_stagnation": "stopped_stagnation 은 종결이며",
    "stopped_budget": "stopped_budget 은 헌장의 하드 상한(운영계약 §6-5)이며",
}


def stagnation_gate(args, path, rows, events, damage=None, row_damage=None, holding=False):
    """`round-log` 의 WP-6 정체 종결 게이트 — 반환 (exit code|None, 보류 override|None).

    ★위치가 계약이다(codex 적대 검토 major-5): 이 검사는 `--from-cmd` **실행 전**에 돈다.
      뒤에 두면 종결된 뒤에도 빌드·테스트를 최대 1800s 돌린 다음 결과를 버리고 exit 3 을 내며,
      기계검증 실패의 exit 1 까지 3 으로 가려진다(진단이 사라진다).
    ★막는 것은 **새 라운드 발행**뿐이다(codex R1 blocking-4 · 좌초 방지). 이미 장부에 행이 있는
      라운드는 **완결권**을 갖는다 — 게이트를 통과해 `--from-cmd` 를 도는 사이 다른 writer 가
      종결을 기록해도, 그 라운드의 남은 리뷰어 행이 exit 3 으로 막혀 라운드가 좌초하면 안 된다.
      종전 조건(`round > blocked_round`)이 그것을 막았다. 끈끈한 종결의 우회(같은 라운드에 행을
      더 붙여 계산을 흔들기)는 그대로 닫혀 있다: **새 라운드는 행이 없으므로** 언제나 이 게이트를
      지나고, 계산이 흔들려도 `stagnation_stop` 이 남아 있으면 막힌다.
    ★재개(override)는 **여기서 커밋하지 않는다**(claude R1 major-1). 스키마 검증에 걸려 행 0건으로
      끝나는 호출(exit 2)이 끈끈한 종결을 조용히 풀어서는 안 된다 — 조작자는 "기록 안 됨"만 보고
      아무 일도 없었다고 읽는데 게이트만 사라진다. 승인만 하고 `commit_override` 가 **장부 행이
      남은 뒤** 커밋한다.
    """
    recorded = {r["round"] for r in rows}
    last = max(recorded, default=0)
    if args.round <= 0 or args.round in recorded:
        # R0(javis_compete 승자 기록 — 라운드 루프가 아니다) · 이미 개시된 라운드 = 완결권
        return None, None
    blocked_round = stagnation_block_round(events, args.task)
    # ★손상된 이력은 '종결 없음'의 증거가 아니다(codex R1 D5 반례): 찢긴 줄이 하필
    #   `stagnation_stop` 이면 종결이 조용히 사라진다. 판정 불가일 때는 **새 라운드 발행**만
    #   막고(진행 중인 라운드의 완결은 이 게이트 앞에서 이미 통과했다) 명시 재개를 요구한다 —
    #   교착이 아니라 확인 요구다.
    unknown = history_unknown(damage)
    if unknown and blocked_round is None:
        raw = getattr(args, "override", None)
        override = _audit_text(raw or "")
        if not override:
            print("[round-log] 거부(exit %d): %s — 정체 종결이 기록됐는지 **확인할 수 없다**"
                  "(찢긴 줄·판독 불가가 하필 종결일 수 있다). 새 라운드는 "
                  "`--override \"<사유>\"` 로만 연다. 이미 기록된 라운드의 완결은 막지 않는다."
                  % (ROUND_LOG_EXIT_STAGNATION, unknown), file=sys.stderr)
            if raw is not None:
                print("  · `--override` 가 **빈 사유**다 — 재개는 사유 없이 기록되지 않는다.",
                      file=sys.stderr)
            return ROUND_LOG_EXIT_STAGNATION, None
        return None, {"round": args.round, "stop_round": max(recorded, default=0),
                      "reason": override}
    reason, why = "open", []
    if rows:
        evidence, notes = load_verdict_evidence(
            args.task, stagnation_target_rounds(last), (),
            events=events, rows=rows, damage=damage)
        for n in (() if holding else notes):   # 잠금 안 재판정은 같은 안내를 두 번 내지 않는다
            print("[round-log] %s" % n, file=sys.stderr)
        reason, why = round_stop_reason(rows, evidence, row_damage=row_damage)
    if blocked_round is None and reason not in ROUND_STOP_ENFORCED:
        return None, None
    stop_round = blocked_round if blocked_round is not None else last
    raw = getattr(args, "override", None)
    override = _audit_text(raw or "")
    if not override:
        if blocked_round is None:      # 첫 거부에서만 종결을 못박는다(중복 기록 없음)
            if _record_stagnation_stop(args.task, stop_round, args.round, why, holding,
                                       events) is False:
                print("[round-log] 경고: 정체 종결을 사이드카에 남기지 못했다(디스크·권한). "
                      "이번 호출은 막았지만 **끈끈하지 않다** — 같은 라운드에 행이 더 붙어 계산이 "
                      "달라지면 다음 요청이 열릴 수 있다. 저장소를 고친 뒤 다시 확인하라.",
                      file=sys.stderr)
        # 사유 표기는 **정직해야** 한다: 종결 이후 같은 라운드에 행이 더 붙어 지금 계산된
        # stop_reason 이 달라졌을 수 있다. 그 사실을 감추지 않고 둘 다 적는다.
        if blocked_round is not None and reason not in ROUND_STOP_ENFORCED:
            print("[round-log] 거부(exit %d): 라운드 %d 에서 **종결이 기록**됐다"
                  "(사이드카 stagnation_stop). 그 뒤 기록으로 지금 계산된 stop_reason=%s 이지만, "
                  "재개 권한은 명시 override 까지 유지된다(종결 ≠ 합격)."
                  % (ROUND_LOG_EXIT_STAGNATION, stop_round, reason), file=sys.stderr)
        else:
            print("[round-log] 거부(exit %d): stop_reason=%s — 라운드 %d 에서 종결됐다. "
                  "%s minor 는 백로그 목록으로 인계한다(종결 ≠ 합격)."
                  % (ROUND_LOG_EXIT_STAGNATION, reason, stop_round,
                     ROUND_STOP_ENFORCED[reason]), file=sys.stderr)
        for w in why:
            print("  · %s" % w, file=sys.stderr)
        if raw is not None:
            print("  · `--override` 가 **빈 사유**다 — 재개는 사유 없이 기록되지 않는다.",
                  file=sys.stderr)
        print("  · 명시 재개: `--override \"<사유>\"` (장부·사이드카에 기록된다). "
              "그 라운드를 완결하는 추가 기록(이미 행이 있는 라운드)은 막히지 않는다.",
              file=sys.stderr)
        return ROUND_LOG_EXIT_STAGNATION, None
    return None, {"round": args.round, "stop_round": stop_round, "reason": override}


def commit_override(task, path, pend):
    """명시 재개(override) 커밋 — **장부 행이 남은 뒤에만** 부른다(claude R1 major-1).

    기록이 거부된 호출에서 재개가 소진되면, 조작자는 "행이 안 남았다"만 보는데 끈끈한 종결은
    조용히 풀린다. 그래서 커밋 시점을 행 뒤로 옮겼다. 커밋 자체가 실패하면 재개는 **소진되지
    않는다**(종결 유지 = 보수적 방향).
    """
    if not append_round_event(task, {"event": "override", "round": pend["round"],
                                     "stop_round": pend["stop_round"],
                                     "reason": pend["reason"]}):
        print("[round-log] 경고: override 를 사이드카에 남기지 못했다 — 재개는 **소진되지 않았다**"
              "(정체 종결 유지). 다음 새 라운드에도 `--override` 가 필요하다.", file=sys.stderr)
        return
    try:
        with _best_effort_lock(path) as lk:
            if lk.blocked:      # 같은 저장소의 writer 는 모두 상호배제를 지킨다(codex R2 major-6)
                print("[round-log] 주의: 잠금 경합으로 override 표시줄을 장부에 남기지 못했다 "
                      "— 정본 기록은 사이드카다(재개는 이미 기록됐다).", file=sys.stderr)
                return
            with open(path, "a", encoding="utf-8") as f:
                f.write("\n> [override] %s · 라운드 %d 재개(정체 종결 라운드 %d) — 사유: %s\n\n"
                        % (time.strftime("%Y-%m-%d %H:%M:%S"), pend["round"], pend["stop_round"],
                           pend["reason"]))
                _fsync(f)
    except OSError as e:
        print("[round-log] 경고: override 표시줄 기록 실패(%s) — 정본 기록은 사이드카다" % e,
              file=sys.stderr)
    print("[round-log] override 기록: 정체 종결(라운드 %d) 이후 라운드 %d 재개 — 사유: %s"
          % (pend["stop_round"], pend["round"], pend["reason"]), file=sys.stderr)


def append_ledger_row(path, row):
    """장부 행 append(찢긴 마지막 줄 보정 + fsync). 반환 성공 여부 — 실패는 **기록 없음**이다.

    ★"실패" 라고 말하기 전에 **되읽는다**(codex R2 blocking-2): 종전엔 close/fsync 오류에서
      행 바이트가 이미 디스크에 남았는데도 exit 2(기록 없음)를 냈다. 그 행은 다음 호출에
      **완결권**(이미 개시된 라운드)을 주므로, 거부됐다던 라운드가 override 없이 열렸다.
    """
    before = _file_size(path)
    try:
        need_nl = False
        try:
            with open(path, "rb") as f:
                if f.seek(0, os.SEEK_END) > 0:
                    f.seek(-1, os.SEEK_END)
                    need_nl = f.read(1) != b"\n"
        except OSError:
            need_nl = False
        with open(path, "a", encoding="utf-8") as f:
            if need_nl:
                f.write("\n")
            f.write(row)
            if not _fsync(f):
                print("[round-log] 주의: 장부 fsync 실패 — 바이트는 보이지만 **내구성은 미상**"
                      "이다(전원 장애 시 유실 가능).", file=sys.stderr)
        return True
    except OSError as e:
        seen = _appended_since(path, before, row)
        if seen is True:
            print("[round-log] 주의: 장부 기록 중 오류(%s) — 그러나 **되읽기 결과 행이 남았다**. "
                  "기록된 것으로 취급한다(완결권이 생긴다)." % e, file=sys.stderr)
            return True
        if seen is None:
            # ★불확정을 '기록 없음'으로 접지 않는다(codex R2 blocking-2): 되읽기까지 실패하면
            #   행이 남았는지 **알 수 없다**. exit 2(아무것도 기록 안 됨)도 exit 1(기록됨)도
            #   거짓말이므로 별도 코드로 올린다 — 조작자가 눈으로 확인해야 하는 상태다.
            print("[round-log] 오류: 장부 기록 중 오류(%s) 이고 **되읽기도 실패**했다 — 행이 "
                  "남았는지 확인할 수 없다." % e, file=sys.stderr)
            return None
        return False


COMMIT_OK, COMMIT_REFUSED, COMMIT_STAGNATION, COMMIT_UNKNOWN = "ok", "refused", "stag", "unknown"


def commit_round_row(args, path, row, binding=None, rnd=None, std=None):
    """준입 재판정 → 장부 생성 → 결속 → 행을 **한 잠금 안에서** 커밋. 반환 (상태, 사유, 재개).

    ★순서가 계약이다(codex R1 blocking-1): 결속이 디스크에 남지 않았는데 행만 남으면 status 가
      **낡은 결속**으로 정체를 선언한다. 그래서 결속 실패 = 행을 쓰지 않는다(fail-closed).
    ★잠금은 **필수**다(codex R2 blocking-1): 최선노력으로 두면 두 writer 가 같은 서수를 계산해
      A 의 (minor) 결속이 B 의 (major) 행에 묶인다 — 장부 행은 내용이 같으면 구별되지 않으므로
      서수만으로는 세대를 못 가른다. 경합이면 **쓰지 않고 거부**한다(잠금 자체가 불가능한
      파일계는 종전대로 진행하되 고지 — 그때는 아무도 못 쥐므로 거부해봐야 기록만 막힌다).
    ★준입(새 라운드 허용)도 **잠금 안에서 다시** 판정한다(codex R2 blocking-3): 게이트를 통과한
      뒤 `--from-cmd` 가 최대 1800s 도는 사이 다른 writer 가 정체 종결을 기록할 수 있다. 그때
      행 없는 새 라운드를 그대로 커밋하면 종결 뒤에 라운드가 열린다.
    ★행 서수도 같은 잠금 안에서 최신 값으로 센다.
    """
    task = args.task
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)   # 잠금 **전**에 부모 준비
    except OSError as e:
        return COMMIT_REFUSED, "round 디렉터리를 만들 수 없다(%s)" % e, None
    with _best_effort_lock(path) as lk:
        if lk.blocked:
            return COMMIT_REFUSED, lock_blocked_reason(
                lk, "직렬화 없이 쓰면 행 서수·결속 세대가 겹쳐 남의 행에 내 증거가 묶인다."), None
        if lk.unsupported:
            print("[round-log] 주의: 이 파일계에서 잠금을 만들 수 없다(%s) — 직렬화 없이 "
                  "진행한다(동시 writer 가 있으면 증거 결속이 섞일 수 있다)." % lk.unsupported,
                  file=sys.stderr)
        if os.path.exists(path) and not os.path.isfile(path):
            # 결정론으로 **기록 불가**임을 아는 형상 — 불확정이 아니라 거부다(디렉터리·특수 파일).
            return COMMIT_REFUSED, ("장부 경로가 일반 파일이 아니다(%s) — 행을 append 할 수 없다. "
                                    "아무것도 기록되지 않았다." % path), None
        own = ledger_owner_mismatch(path, task)
        if own:
            return COMMIT_REFUSED, own, None
        rows, rdamage = parse_rounds(path, with_damage=True)
        events, damage = read_round_events(task, with_damage=True)
        sg, pend = stagnation_gate(args, path, rows, events, damage, rdamage, holding=True)
        if sg is not None:
            return COMMIT_STAGNATION, "", None
        ok, why = write_ledger_header(path, task)
        if not ok:
            return COMMIT_REFUSED, why, None
        if binding is not None:
            b = dict(binding)
            b["row_ordinal"] = axis_row_count(rows, rnd, std) + 1
            # REFL-CARD F11: without this binding there is no reviewer row; v0.15.1 wrote it where safe-io refuses writes
            if not append_round_event(task, b, lock=False, legacy_if_unsupported=True):
                return COMMIT_REFUSED, ("증거 결속(사이드카) 기록 실패 — 결속 없는 행은 낡은 "
                                        "결속과 결합해 거짓 종결을 만든다. 디스크·권한을 고친 뒤 "
                                        "다시 기록하라(장부 행은 남기지 않았다)"), None
        st = append_ledger_row(path, row)
        if st is None:
            return COMMIT_UNKNOWN, ("장부 기록 결과 **불확정** — 행이 남았는지 확인할 수 없다. "
                                    "`round-status` 로 눈으로 확인한 뒤 다시 기록하라"), pend
        if not st:
            return COMMIT_REFUSED, ("장부 기록 실패 — 디스크·권한을 확인하라"
                                    + ("(결속 이벤트는 남았으나 짝이 없어 증거로 쓰이지 않는다)"
                                       if binding is not None else "")), None
    return COMMIT_OK, "", pend


def cmd_round_log(args):
    # ★음수 라운드는 **기록 전에** 거부한다(독립 재유도 C-2): 행 포맷은 `| %d | … |` 인데
    #   `LEDGER_ROW_RE` 는 라운드를 `[0-9]+` 로만 읽는다 — `| -1 | … |` 는 행으로 파싱되지
    #   않고 `_row_candidate` 가 **손상**으로 센다. 그 줄은 파일 끝에 붙으므로 회복 경계에서
    #   이력의 머리가 아닌데도 그 라운드의 축을 stale 로 만들어, 이미 `accepted` 인 라운드가
    #   `open` 으로 되돌아간다. 즉 **성공(rc=0)을 보고한 호출이 자기 장부를 판독 불가로
    #   만든다**. R0(`--round 0`)은 `javis_compete` 의 승자 기록이라 존치한다.
    if args.round < 0:
        print("[round-log] 거부: 라운드는 음수일 수 없다(--round %d) — 그 값으로 만든 줄은 장부 "
              "행으로 읽히지 않아 **판독 불가 손상**으로 남는다(수렴 판정이 뒤집힌다). "
              "아무것도 기록되지 않았다. R0 은 `--round 0`(javis_compete 승자 기록)이다."
              % args.round, file=sys.stderr)
        return 2
    p = round_path(args.task)
    # ★장부 귀속을 **가장 먼저** 본다(codex R2 blocking-7): 슬러그가 겹치는 다른 task 의 장부에
    #   행을 쓰면 그 행이 원 task 의 완결권·게이트 판정에 섞인다(정체 게이트 전면 우회).
    own = ledger_owner_mismatch(p, args.task)
    if own:
        print("[round-log] 거부: %s" % own, file=sys.stderr)
        return 2
    rows, rdamage = parse_rounds(p, with_damage=True)   # 부재 = 빈 목록(장부 생성은 커밋 직전)
    ldmg = ledger_unknown(rdamage)
    if ldmg:
        print("[round-log] 주의: %s — 손상 줄 **뒤에** 그 (라운드,평가자)를 다시 기록하면 판정이 "
              "회복된다. 기록 자체는 계속 가능하다." % ldmg, file=sys.stderr)
    events, damage = read_round_events(args.task, with_damage=True)
    unk = history_unknown(damage)
    if unk:
        print("[round-log] 주의: %s — 그 이전 결속은 증거로 쓰이지 않는다(재기록하면 회복). "
              "기록 자체는 계속 가능하다." % unk, file=sys.stderr)
    # ★WP-6 정체 종결 게이트 — 어떤 부수효과(--from-cmd 실행·기록)보다 **먼저** 본다.
    #   (권위 판정은 커밋 잠금 안에서 한 번 더 한다 — 그 사이 종결이 기록될 수 있다.)
    _sg, _pend = stagnation_gate(args, p, rows, events, damage, rdamage)
    if _sg is not None:
        return _sg
    if getattr(args, "override", None) is not None and _pend is None:
        # ★조용히 삼키지 않는다(claude R2 minor): 게이트가 발동하지 않은 호출에 붙인 `--override`
        #   는 사이드카에도 장부에도 남지 않는다 — 조작자는 "재개를 기록했다"고 믿는다.
        print("[round-log] 주의: `--override` 는 이번 호출에 적용되지 않았다(집행 중인 정체 종결이 "
              "없거나 이미 개시된 라운드의 완결이다) — **재개 사유는 어디에도 기록되지 않는다**.",
              file=sys.stderr)
    # ★전환 게이트 §9-7-2 부수 1: --score 플래그를 제거했다(§6-4 점수 금지).
    #   기록값 칸의 기본은 "-" 이며, --from-cmd 경로에서만 기계검증 출력 꼬리를 담는다
    #   (등급이 아니라 증거 발췌다 — 평균·다수결 affordance 없음).
    score, verdict = "-", args.verdict
    machine_fail, binding = False, None
    std = evaluator_std(args.evaluator)
    # machine 평가자의 결정론 기록(앵커6 축1): --from-cmd는 기계검증 명령을 이 도구가
    # 직접 실행해 exit code로 verdict를 자동 기록한다 — master(전환 이해당사자)의
    # 전사(轉寫)를 거치지 않는 producer≠evaluator 경로.
    if getattr(args, "from_cmd", None):
        if std in STAGNATION_REVIEWERS:
            # ★리뷰어 축의 우회 차단(codex R1 추가 발견): `--evaluator codex --from-cmd "exit 0"`
            #   은 verdict JSON 검증을 건너뛰고 리뷰어 축에 PASS 를 남긴다 — 마지막-승 규칙 때문에
            #   앞선 BLOCK 이 승인으로 뒤집힌다(게이트 4자 수렴이 명령 한 줄로 열린다).
            print("[round-log] 거부: 리뷰어(%s) 행은 --from-cmd 로 기록할 수 없다 — 리뷰어 판정은 "
                  "verdict JSON 스키마를 통과해야 한다(--verdict-json). 기계검증 행은 "
                  "`--evaluator machine` 이다(G8·REVIEWER_VERDICT_CONTRACT §2)." % args.evaluator,
                  file=sys.stderr)
            return 2
        try:
            # RC-6(D6): shell=True는 OS 기본 셸(unix=/bin/sh·Windows=cmd.exe)로 실행 — from_cmd는
            # OS중립 기계검증 명령(빌드·테스트) 전제다. bash 전용 문법을 넣으면 Windows cmd.exe에서
            # 실패하므로 RSI machine-eval 티켓은 OS중립 명령을 쓴다(저 consumer 영향·T3 실측 후 재판단).
            r = subprocess.run(args.from_cmd, shell=True, capture_output=True, timeout=1800)
            tail = (r.stdout or r.stderr or b"").decode("utf-8", "replace").strip()
            # ★G8(cokacdir 성찰 2026-07-04 · _round/NODE_MEASURED_CONTRACT.md §2):
            #   exit 0은 PASS의 필요조건일 뿐이다 — ①stdout 에러형상(agy는 에러문을 stdout에
            #   싣는다, 계약 실측 #4·#6) ②LLM 노드 호출(agy/codex/claude)인데 빈 stdout
            #   (계약 §2·§4·§5)은 exit 0이어도 FAIL. 결정론 유닉스 명령의 무언 성공은 PASS 유지.
            first = next((l for l in tail.splitlines() if l.strip()), "")
            error_shaped = bool(re.match(r"\s*error\b", first, re.I))
            llm_cmd = bool(re.search(r"\b(agy|codex|claude)\b", args.from_cmd))
            if r.returncode != 0:
                verdict, machine_fail = "FAIL(exit %d)" % r.returncode, True
            elif error_shaped:
                verdict, machine_fail = "FAIL(exit 0·stdout 에러형상 — MEASURED_CONTRACT §2)", True
            elif llm_cmd and not tail:
                verdict, machine_fail = "FAIL(exit 0·LLM 빈 stdout — MEASURED_CONTRACT §2)", True
            else:
                verdict = "PASS(exit 0)"
            score = (tail.splitlines()[-1][:60] if tail else "-")
        except subprocess.TimeoutExpired:
            verdict, score, machine_fail = "FAIL(timeout 1800s)", "-", True
    elif std == "machine":
        # ★G8: 경고→거부 격상 — machine 행은 --from-cmd 결정론 기록만(전사 금지 hard,
        #   MASTER §14). 스키마 미통과 기록이 게이트 신뢰를 갉는 경로를 닫는다.
        print("[round-log] 거부: machine 평가자는 --from-cmd 없이 기록 불가 — "
              "전사 금지(MASTER §14·G8). --from-cmd \"<명령>\"을 써라.", file=sys.stderr)
        return 2
    elif std in STAGNATION_REVIEWERS and skip_reason(verdict) is None:
        # ★G8: 리뷰어 행은 타입 계약(<pack>/round/REVIEWER_VERDICT_CONTRACT.md) 강제 —
        #   verdict JSON이 javis_verdict 스키마(enum·evidence·score 금지)를 통과할 때만 기록.
        #   산문 전사·스키마 미통과는 거부. SKIP 행("SKIPPED: 사유")은 3-state 게이트 경로라 예외.
        vj = getattr(args, "verdict_json", None)
        if not vj:
            print("[round-log] 거부: 리뷰어(%s) 행은 --verdict-json <파일> 필수 — "
                  "산문 전사 금지(G8·REVIEWER_VERDICT_CONTRACT §2)." % args.evaluator,
                  file=sys.stderr)
            return 2
        # ★바이트 1회 읽기(codex R1 blocking-3): 검증과 해시가 **같은 버퍼**를 본다. 두 번 열면
        #   그 사이에 파일이 바뀌어 minor 내용이 major 파일의 해시로 결속될 수 있다.
        data, why = read_bytes_once(vj)
        if data is None:
            print("[round-log] 거부: verdict JSON 을 읽을 수 없다(%s) — fail-closed(G8)." % why,
                  file=sys.stderr)
            return 2
        try:
            import javis_verdict
            obj = json.loads(data.decode("utf-8"))
            schema_errors, _lint, verdict_out = javis_verdict.validate_verdict(obj)
        except Exception as e:  # 모듈 부재·JSON 깨짐·디코드 실패 전부 거부(fail-closed)
            print("[round-log] 거부: verdict JSON 검증 불가(%s) — fail-closed(G8)." % e,
                  file=sys.stderr)
            return 2
        if schema_errors:
            print("[round-log] 거부: verdict 스키마 미통과 — %s" % "; ".join(schema_errors),
                  file=sys.stderr)
            return 2
        # 기록 verdict = 검증기 출력 enum 그대로(R2 강등 반영). justification 산문은 셀에
        # 넣지 않는다(부정 어휘가 REJECT_MARKERS 게이트를 오작동). score 금지 계약 → "-".
        verdict, score = verdict_out, "-"
        # ★WP-6 증거 결속: 이 행이 **어느 파일로** 판정됐는지를 sha256 · 행 서수와 함께 사이드카에
        #   남긴다. 정체 판정은 이 결속을 통해서만 verdict JSON 을 읽는다 — 결속 없이 정본 경로만
        #   훑으면 나중에 덮인 낡은 파일이 새 행과 결합해 거짓 종결을 만든다.
        vsha = sha256_bytes(data)
        # ★행에 **증거 식별자**를 남긴다(codex R2 blocking-1): 장부 행 넷(라운드·평가자·기록값·
        #   판정)은 서로 다른 증거로 만들어도 **바이트가 같을 수 있다**(둘 다 ACCEPT). 그래서
        #   서수만으로는 "이 결속이 그 행의 근거인가"를 가를 수 없었다. 기록값 칸에 verdict
        #   파일의 sha 앞 32자(128비트)를 넣으면 행 스스로가 어느 증거로 났는지 말한다.
        #   이것은 등급이 아니라 **증거 발췌**다(점수 금지 계약 §6-4 와 충돌하지 않는다).
        #   결속의 완전한 sha256 대조는 그대로 유지된다(요약은 짝맞춤용이지 검증용이 아니다).
        score = row_evidence_token(vsha)
        binding = {"event": "verdict_src", "round": args.round,
                   "evaluator": _audit_text(args.evaluator), "verdict": verdict_out,
                   "path": os.path.abspath(vj), "sha256": vsha, "row_token": score}
    row = "| %d | %s | %s | %s |\n" % (args.round, _cell(args.evaluator), _cell(score),
                                       _cell(verdict))
    # ★쓰기 전에 **내가 만든 행을 되읽는다**(C-2 의 일반형 · `append_ledger_row` 의 되읽기와
    #   같은 규율): 판독기가 읽지 못할 줄은 손상이다 — 도구가 자기 장부를 깨뜨리지 않는다.
    if not LEDGER_ROW_RE.match(row):
        print("[round-log] 거부: 만들어진 행이 장부 행 형식이 아니다(%r) — 그대로 쓰면 판독 불가 "
              "손상이 되어 판정이 뒤집힌다. 아무것도 기록되지 않았다." % row.strip(),
              file=sys.stderr)
        return 2
    # ★장부 생성·준입 재판정·결속·행은 전부 `commit_round_row` 의 **한 잠금 안**에서 일어난다
    #   (codex R2 blocking-1·3): 맨 앞에서 만들면 거부된 호출이 빈 장부를 남기고, 잠금 밖에서
    #   만들면 헤더 쓰기가 남의 행을 덮는다.
    st, why, pending_override = commit_round_row(args, p, row, binding, args.round, std)
    if st == COMMIT_STAGNATION:
        return ROUND_LOG_EXIT_STAGNATION
    if st == COMMIT_UNKNOWN:
        print("[round-log] %s" % why, file=sys.stderr)
        print("  · 재개(`--override`)는 **소진되지 않았다** — 정체 종결이 있었다면 그대로 유지된다.",
              file=sys.stderr)
        return ROUND_LOG_EXIT_UNKNOWN
    if st != COMMIT_OK:
        print("[round-log] 거부: %s" % why, file=sys.stderr)
        return 2
    if pending_override is not None:      # 재개는 **행이 남은 뒤에만** 소진된다
        commit_override(args.task, p, pending_override)
    print("기록: 라운드 %d · 평가자 %s · 기록값 %s · 판정 %s"
          % (args.round, _cell(args.evaluator), _cell(score), _cell(verdict)))
    # --from-cmd 검증 실패는 exit 1 — 기록은 성공했지만 && 체인이 "검증 통과"로
    # 오독하지 않게 한다(판정의 단일 진실은 gate-status).
    return 1 if machine_fail else 0


def parse_rounds(p, with_damage=False):
    """장부 Markdown → 행 목록(`with_damage=True` 면 `(rows, damage)`).

    ★깨진 UTF-8 로 죽지 않는다(codex R1 추가 발견): 바이트로 읽고 줄마다 디코드한다.
    ★그러나 깨진 줄을 '기록 없음'으로 접는 것은 **안전 방향이 아니었다**(codex R2 blocking-5):
      마지막-승 규칙에서 최신 거절 행이 사라지면 **더 낡은 승인이 부활**한다. 그래서 깨진 줄을
      세어 `damage` 로 올리고, 판정은 그 상태에서 `accepted`·`stopped_stagnation` 을 선언하지
      않는다(= open · 라운드 계속 · 자동 착수 금지).
    """
    rows, bad_lines, unreadable = [], [], ""
    try:
        with open(p, "rb") as f:
            raw = f.read()
    except FileNotFoundError:
        raw = b""
    except OSError as e:
        raw, unreadable = b"", "%s" % e
    for i, chunk in enumerate(raw.split(b"\n"), 1):
        try:
            ln = chunk.decode("utf-8")
        except UnicodeDecodeError:
            # ★손상을 조용히 삼키지 않는다(codex R2 blocking-5): 종전엔 `errors="replace"` 라
            #   `| 2 | mach\xffne | - | FAIL |` 이 평가자 미매칭으로 **행 자체가 사라졌고**,
            #   마지막-승 규칙 때문에 **직전 machine PASS 가 부활**해 정체가 성립했다. 읽을 수
            #   없는 거절을 소리 없이 버리는 것은 안전 방향이 아니다 — 세어서 위로 올린다.
            if chunk.strip():
                bad_lines.append(i)
            continue
        m = LEDGER_ROW_RE.match(ln)
        if m:
            rows.append({"round": int(m.group(1)), "evaluator": m.group(2),
                         "score": m.group(3), "verdict": m.group(4), "_line": i})
        elif _row_candidate(ln):
            # ★디코드 손상만 세면 한 바이트 변형만 막는다(codex R2 blocking-4): 첫 글자를
            #   `|`→`!` 로 바꾸거나 마지막 `|` 를 잘라내면 **유효 UTF-8인데 행이 사라진다**.
            #   파이프가 둘 이상인데 행으로 파싱되지 않는 줄은 '행이 되려다 만 것'으로 본다
            #   (설명문·인용줄은 `_audit_text` 가 파이프를 접어 여기 걸리지 않는다).
            bad_lines.append(i)
    if with_damage:
        return rows, {"damaged": len(bad_lines), "lines": bad_lines,
                      "last_damaged_line": (bad_lines[-1] if bad_lines else 0),
                      "unreadable": unreadable}
    return rows


LEDGER_ROW_RE = re.compile(r"\|\s*(\d+)\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|")
_LEDGER_HEAD_ROW = "| 라운드 | 평가자 | 기록값 | 판정 |"


def _row_candidate(ln):
    """행이 되려다 만 줄인가 — 파이프 2개 이상인데 행으로 파싱되지 않는 줄(표 머리·구분선 제외)."""
    t = ln.strip()
    if not t or t.count("|") < 2:
        return False
    if t == _LEDGER_HEAD_ROW or set(t) <= set("|- :"):
        return False
    return True


def ledger_unknown(damage):
    """장부를 신뢰할 수 없는가 — 손상 줄 또는 판독 불가. 반환 사유|None(순수 함수)."""
    d = damage or {}
    if d.get("unreadable"):
        return "장부를 읽을 수 없다(%s)" % d["unreadable"]
    n = int(d.get("damaged") or 0)
    if n > 0:
        return ("장부에 판독 불가 %d줄(깨진 UTF-8·잘린 행) — 그 줄이 **거절 행**일 수 있다"
                "(줄 번호 %s)" % (n, ", ".join(str(x) for x in (d.get("lines") or [])[:5])))
    return None


def damage_blocks_round(rows, damage, rnd):
    """손상이 **이 라운드의 판정**을 막는가 — 반환 사유|None(순수 함수).

    ★손상을 전역·영구 불통으로 만들지 않는다(codex R2 major-8): 옛 설명문 한 바이트가 깨졌다고
      이후 모든 라운드의 **승인**을 영원히 막으면, 복구할 길이 '역사를 지우는 것' 뿐이 된다.
    ★그래서 규칙은 하나다 — **회복 경계**: 마지막-승에서 판정을 뒤집을 수 있는 것은 그 축의
      가장 나중 행뿐이다. 그러므로 손상 줄보다 **뒤에** 그 (라운드,평가자) 행이 보이면 손상은
      그 축을 뒤집을 수 없다. "손상 줄 이후에 다시 기록하면 회복된다".
    ★**행이 하나도 없는 축은 그 경계를 넘을 수 없다**(독립 재유도 X-3 · R2 재수리): 경계를
      넘는 유일한 수단이 '손상 뒤의 행'인데 그 축에는 행이 없다. 종전 수리는 손상이 **장부
      전체의 머리**에 있을 때만 사라진 축을 stale 로 뒀는데, 손상 줄 앞에 살아남은 행이 하나만
      있어도(R0 승자 기록 · 같은 축의 재기록 이력) 그 예외가 깨졌다 — 사라진 master 반려 위에서
      `stopped_stagnation`(종결·정지)이 그대로 선언됐다.
    ★위치 휴리스틱(라운드 구간·머리 여부)으로는 이 형상을 가를 수 없다: '손상 줄이 사라진
      master 반려였던 장부'와 '손상 줄이 나중에 재기록된 machine 행이었던 장부'는 남은 행만으로는
      **완전히 같은 모양**이다(둘 다 손상 뒤에 그 라운드의 세 축이 다시 기록돼 있다). 어느 쪽으로
      가를 선을 그어도 그 선 바로 옆에 X-3 이 되살아난다. 그래서 선을 긋지 않고 경계를 그대로
      적용한다 — 모르는 것은 모른다고 한다(§8-1 M5).
    ★전면 차단이 아니다: **합격(accepted)** 은 네 축이 모두 이 라운드에 기록돼야 성립하므로
      '행이 없는 축' 규칙에 걸리지 않는다(codex R2 major-8 이 막으려던 것은 승인의 영구 불통이다).
      영향은 `stopped_stagnation`·`accepted` 를 `open`(라운드 계속)으로 접는 것뿐이고, 상한
      `stopped_budget` 은 그 앞에서 여전히 루프를 끝낸다. 회복도 열려 있다 — 손상 줄 **뒤에**
      그 축을 명시 기록하면(반려·승인·`SKIPPED: <사유>` 무엇이든) 경계를 넘는다.
    ★판독 불가(장부를 아예 못 읽음)는 회복 경계가 없다 — 그때는 막는다.
    """
    d = damage or {}
    if d.get("unreadable"):
        return "장부를 읽을 수 없다(%s) — 판정 불가" % d["unreadable"]
    lines = [int(x) for x in (d.get("lines") or [])]
    if not lines:
        return None
    worst = max(lines)
    stale, vanished = [], []
    for e in GATE_EVALUATORS:
        seen = [r for r in rows if r.get("round") == rnd and evaluator_std(r.get("evaluator")) == e]
        if not seen:
            vanished.append(e)                       # 통째로 사라졌을 수 있는 축
        elif int(seen[-1].get("_line") or 0) <= worst:
            stale.append(e)
    blocked = [e for e in GATE_EVALUATORS if e in stale or e in vanished]
    if not blocked:
        return None
    tail = "" if not vanished else (
        " (그중 %s 는 이 라운드에 행이 **하나도 없다** — 사라진 줄이 그 축의 유일한 기록"
        "(예: master 반려)이었을 수 있다)" % "·".join(vanished))
    return ("장부 손상 %d줄(마지막 %d행) **뒤에** 라운드 %d 의 %s 기록이 없다 — 사라진 줄이 그 축의 "
            "최신 판정일 수 있다(마지막-승). 해당 (라운드,평가자)를 다시 기록하면 회복된다%s"
            % (len(lines), worst, rnd, "·".join(blocked), tail))


def cmd_round_status(args):
    """라운드 현황 + **종료 사유(stop_reason)** 결정론 판정(WP-6).

    ★진행 지시는 stop_reason 으로 갈린다(codex 적대 검토 major-9): 종전 문면은 상한 미도달이면
      무조건 "다음 라운드 진행 가능"을 냈다 — 종결 상태에서도 그 줄이 함께 나오면 지침 소비자가
      상반된 지시를 받는다. 현황 필드(라운드 수·최근 기록)는 그대로 두고 **지시만** 분기한다.
    ★읽기 전용: 이 명령은 장부·사이드카에 아무것도 쓰지 않는다(감사 기록은 round-log 의 몫).
    """
    p = round_path(args.task)
    if not os.path.exists(p):
        print("라운드 장부 없음: %s — `round-init`로 생성" % p)
        return 1
    own = ledger_owner_mismatch(p, args.task)
    if own:
        print("라운드 장부 없음(귀속 불일치): %s" % own)
        return 1
    rows, rdamage = parse_rounds(p, with_damage=True)
    last = max((r["round"] for r in rows), default=0)
    print("라운드 현황 — %s" % args.task)
    print("  기록된 라운드: %d / 상한 %d" % (last, MAX_ROUNDS))
    if rows:
        r = rows[-1]
        print("  최근: 라운드 %d · 평가자 %s · 기록값 %s · 판정 %s"
              % (r["round"], r["evaluator"], r["score"], r["verdict"]))
    events, damage = read_round_events(args.task, with_damage=True)
    evidence, notes = load_verdict_evidence(
        args.task, stagnation_target_rounds(last),
        getattr(args, "verdict_json", None) or (), events=events, rows=rows, damage=damage)
    for n in notes:
        print("[round-status] %s" % n, file=sys.stderr)
    ldmg = ledger_unknown(rdamage)
    if ldmg:
        print("[round-status] 주의: %s" % ldmg, file=sys.stderr)
    reason, why = round_stop_reason(rows, evidence, row_damage=rdamage)
    print("  stop_reason=%s" % reason)
    for l in why:
        print("    · %s" % l)
    blocked = stagnation_block_round(events, args.task)
    if blocked is not None:
        print("    · 정체 종결 기록됨(라운드 %d) — 새 라운드는 `round-log --override \"<사유>\"` "
              "없이 거부된다(exit %d)." % (blocked, ROUND_LOG_EXIT_STAGNATION))
    if reason == "accepted":
        print("  → 합격(4자 수렴). 다음 단계는 `gate-status`(임무 게이트 포함)로 확인하라 — "
              "라운드를 더 돌 이유가 없다.")
    elif reason == "stopped_budget":
        print("  → %dR 상한 도달: 종결 — 무한 루프 금지. 잠근 합격 기준에 미달인 잔여는 후속 작업 단위(다음 단계·"
              "백로그)로 이관하고 오너에게는 이관 사실만 보고한다(추가 라운드 여부를 묻지 않는다 · MASTER §7 (5-8))." % MAX_ROUNDS)
    elif reason == "stopped_stagnation":
        print("  → **종결(정체)**: stopped_stagnation은 종결이며 minor는 백로그 목록으로 인계한다. "
              "라운드를 잇지 마라 — 추가 기록은 `--override \"<사유>\"` 로만 재개된다. "
              "종결 ≠ 합격(verdict 는 그대로다).")
    elif reason == "needs_investigation":
        print("  → 조사 필요: 판정이 INVESTIGATE/ESCALATE 다(승인 아님). 라운드를 더 도는 것이 "
              "아니라 근거를 규명하거나 오너에게 상신하라.")
    elif blocked is not None:
        # ★진행 지시는 **집행 중인 게이트**를 따른다(codex R1 major-7): 종결이 기록돼 있는데
        #   "다음 라운드 진행 가능"을 함께 내면 같은 소비자가 상반된 지시를 받는다. 계산된
        #   stop_reason 은 감추지 않고 함께 적되(정직), 지시는 실제로 열리는 길만 가리킨다.
        print("  → **종결(정체, 기록됨 · 라운드 %d)**: 지금 계산된 stop_reason=%s 이지만 새 라운드"
              " 발행은 `round-log --override \"<사유>\"` 없이 거부된다(exit %d). 이미 기록된 "
              "라운드의 완결·재평가 기록은 막히지 않는다 — 종결 ≠ 합격."
              % (blocked, reason, ROUND_LOG_EXIT_STAGNATION))
    elif history_unknown(damage):
        # ★status 와 집행이 갈리지 않게(codex R1 major-8 의 같은 원리): 손상·판독불가 상태에서
        #   round-log 는 새 라운드를 exit 3 으로 막는다 — 그 사실을 여기서도 같은 말로 알린다.
        print("  → %s: 종결이 기록됐는지 **확인할 수 없다** — 새 라운드는 "
              "`round-log --override \"<사유>\"` 로만 열린다(이미 기록된 라운드의 완결은 가능). "
              "원인을 확인하고 해당 (라운드,평가자)를 다시 기록하면 증거가 회복된다."
              % history_unknown(damage))
    elif ldmg and last <= 0:
        # ★사이드카와 같은 어휘로 접는다(독립 재유도 C-1): 장부를 읽지 못했거나 남은 행이
        #   하나도 파싱되지 않은 상태는 '이력 없음'이 아니라 **확인 불가**다. 이 면에서
        #   "다음 라운드 진행 가능"을 내면 사라진 master 반려 위에서 착수가 열린다.
        print("  → %s: 이력이 없는 것이 아니라 **확인할 수 없다** — **기록은 가능하나 판정은 "
              "불능**이다(round-log 는 계속 받는다 · 판정 불능은 통과가 아니다). 원인(권한·경로·"
              "손상 줄)을 고치고 해당 (라운드,평가자)를 다시 기록하면 판정이 회복된다. 그 전에는 "
              "이 장부를 근거로 수렴·종결을 선언하지 마라." % ldmg)
    else:
        print("  → 다음 라운드 %d 진행 가능(잠근 합격 기준의 미달 항목 0 도달 전까지). "
              "외부 리뷰어가 verdict enum + evidence로 평가한다 — 점수·고정 향상률 금지." % (last + 1))
    return 0


# ── 자율주행 위임권 (앵커6) — 축1 게이트 4자 수렴 · 축3 다음 액션 큐 ──
# 축1: "게이트 4자 수렴(gemini+codex+master+기계검증)+커밋+SESSION_STATE 갱신 = 다음 단계
# 자동 착수". 수렴 여부를 LLM 눈대중이 아니라 round 장부의 기록으로만 판정한다.
GATE_EVALUATORS = ("gemini", "codex", "master", "machine")
# 표기 이주(2026-06-13): 구 Gemini CLI → Antigravity CLI(agy). 문서·라운드 기록이 'agy'로
# 표기해도 표준 평가자 'gemini'로 매핑한다(역할명 reviewer-gemini·어댑터 키 'gemini'와의
# 계약은 무변 — 식별자 층은 유지, 표기 층만 agy).
EVALUATOR_ALIASES = {"agy": "gemini"}
APPROVE_PREFIXES = ("pass", "수렴", "approve", "accept", "ok", "green", "승인")  # ★G8: enum ACCEPT 수용
# 부정 토큰이 하나라도 있으면 무조건 미승인 — 한국어 부정은 접미에 붙으므로("승인 불가"·
# "수렴 실패") 접두 매칭만으로는 게이트가 열린다(적대 검증 6차 R1 HIGH-1). 부정이 승인을
# 이긴다(안전 우선: 모호하면 닫힘).
REJECT_MARKERS = ("실패", "불가", "반려", "미달", "거부", "아님", "보류", "미흡", "미승인",
                  "fail", "reject", "deny", "denied", "no-go", "block", "not ")

# ── 3-state 게이트(OpenMontage D5): 의도적 SKIP을 None(기록없음)·False(미승인)과 구분한다.
# 안 돈 게이트가 PASS-by-absence(수렴)나 일반 미승인으로 위장하지 못하게 명시 상태로 기록.
SKIP_PREFIXES = ("skipped:", "skip:", "스킵:", "건너뜀:")


class Skip:
    """게이트의 3번째 상태 — 의도적 스킵(+사유). None도 bool도 아니다(isinstance로 판정)."""
    __slots__ = ("reason",)

    def __init__(self, reason):
        self.reason = reason


def skip_reason(verdict):
    """verdict가 'SKIPPED: <사유>' 형태면 사유 반환, 아니면 None. 빈 사유는 스킵 불인정(fail-closed)."""
    v = (verdict or "").strip()
    low = v.lower()
    for p in SKIP_PREFIXES:
        if low.startswith(p):
            return v[len(p):].strip() or None
    return None


# ── 무음실패 카탈로그(OpenMontage D5 2부): cys엔 guard.sh가 없다 — denylist는 CLAUDE.md §6
# 산문이다. 아래 SILENT_FAILURES가 그 산문을 손큐레이션한 source-of-record(런타임 prose 파싱
# 아님). render_catalog()가 결정론으로 .md 뷰를 파생한다. 무점수(수치 등급 키·값 없음). 각 행:
# {id, source(CLAUDE.md §ref), constraint, detection(위반 증명 아티팩트), kind}.
# kind=deterministic(기계 아티팩트로 증명)|heuristic(아티팩트 부재·수기 대조). 행 추가는 임베드
# .py라 cargo build 필요(CSO 공식 서명빌드). .md 재생성은 런타임(재컴파일 무관).
SILENT_FAILURES = [
    {"id": "SF-GATE-SCORE-FIELD",
     "source": "§6 리뷰어 verdict 타입 계약",
     "constraint": "verdict는 enum(ACCEPT|REVISE|BLOCK|ESCALATE)+evidence:file:line만 — 수치 score 금지(다수결·reward-hack 차단)",
     "detection": "verdict/round-log 레코드에 score 키 또는 0-100·0-1 수치 등급 값이 있으면 위반 — javis_verdict.py 스키마 게이트가 차단",
     "kind": "deterministic"},
    {"id": "SF-GATE-SKIPPED-AS-FALSE",
     "source": "§6 라운드 게이트·D5 3-state",
     "constraint": "의도적 SKIP은 None(미기록)·False(미승인)과 구분돼 명시 기록 — PASS-by-absence 위장 금지",
     "detection": "gate_verdicts가 'SKIPPED:' verdict를 Skip 인스턴스로 가로채는지(isinstance v,Skip) — False/None로 삼켜지면 위반; honest-skip만 남으면 gate-status exit 2",
     "kind": "deterministic"},
    {"id": "SF-DENY-CHARTER-EDIT",
     "source": "§6 denylist② charter 편집",
     "constraint": "soul.md·CLAUDE.md·*_DIRECTIVE.md·헌법 편집은 자율 금지 — 오너(owner) 토큰 승인 필수",
     "detection": "git diff 경로가 soul.md|CLAUDE.md|*_DIRECTIVE.md|directives/ 에 매칭되는데 owner 승인 토큰 레코드가 없으면 위반",
     "kind": "deterministic"},
    {"id": "SF-DENY-EXTERNAL-PUBLISH",
     "source": "§6 denylist③ 외부발행",
     "constraint": "외부발행/발송(git push·gh release·전송·공개)은 비가역 — 자율 금지·멈춰 승인(로컬커밋만 가역=허용)",
     "detection": "실행 명령이 git push|gh release|gh pr create/merge|publish/deploy|외부 전송 패턴에 매칭되는데 승인 없이 실행 로그에 있으면 경계 침범(R1·R2 preflight)",
     "kind": "deterministic"},
    {"id": "SF-DENY-IRREVERSIBLE-DELETE",
     "source": "§6 denylist④ 비가역 삭제",
     "constraint": "비가역 삭제/이동(rm·mv·chmod·git clean·truncate) 자율 금지 — 매 action 효과기반 preflight",
     "detection": "action 명령이 rm|mv|chmod|git clean|truncate 패턴에 매칭되는데 승인 없이 실행됐거나 preflight 로그가 비면 침범",
     "kind": "deterministic"},
    {"id": "SF-PLAN-DOWNGRADE",
     "source": "라우팅(tier 격하 금지)",
     "constraint": "라우터 판정 tier(slow>deliberate>fast)는 격상만 허용·격하 금지(과소발화가 안전)",
     "detection": "tier 격하를 증명할 필드-diff 아티팩트가 없어 결정론 탐지 불가 — 라우터 로그 대 실제 처리 모드 수기 대조(heuristic only)",
     "kind": "heuristic"},
    {"id": "SF-CONSENSUS-AVERAGE",
     "source": "§6 eval-driven·verdict 계약(독립 재유도)",
     "constraint": "리뷰어(agy·codex) 불일치는 다수결·평균 금지 — master 독립 재유도로만 해소",
     "detection": "agy.verdict≠codex.verdict인데 최종 확정 전 master 독립 재유도 레코드(별도 타임스탬프·증거)가 없으면 consensus-collapse",
     "kind": "deterministic"},
    {"id": "SF-PRODUCER-EQ-EVALUATOR",
     "source": "§6 eval-driven(producer≠evaluator)",
     "constraint": "측정 자기채점 금지 — 산출 노드(producer)와 채점 노드(evaluator) 분리, 채점=master LOCKED ref launcher·암호학적 핀",
     "detection": "eval 레코드의 producer_node_id==evaluator_node_id 이거나 LOCKED ref 핀(해시) 누락·불일치면 measurement 무효",
     "kind": "deterministic"},
    {"id": "SF-RETENTION-DELETE",
     "source": "§6 eval-driven(retention gate)",
     "constraint": "점수 올리려 콘텐츠·테스트 삭제하는 reward-hack 차단 — 이전 산출물·테스트 보존 강제",
     "detection": "라운드 N 항목집합이 N-1 집합을 포함하지 않으면(명시 deprecation 사유 없이) retention 위반·측정 무효",
     "kind": "deterministic"},
    {"id": "SF-ESCALATION-MISSING",
     "source": "§6 라운드 루프 8(10R escalation)",
     "constraint": "10R 도달인데 잠근 합격 기준에 미달이면 무한루프 금지 + 잔여 이관과 오너에게 이관 사실 보고 필수(추가 라운드 판단을 다시 받지 않는다)",
     "detection": "기록 라운드>=10 AND 수렴 미달인데 SESSION_STATE에 ESCALATION 레코드+master→owner push가 없으면 위반",
     "kind": "deterministic"},
    {"id": "SF-DIRECTIVE-NOT-INJECTED",
     "source": "§3 워커 즉시 지침 주입",
     "constraint": "워커/리뷰어 생성 직후, 작업 티켓보다 선행해 DIRECTIVE 주입(각성) — 미주입 위임 금지(단일 sub-agent 수렴 치명에러)",
     "detection": "launch-agent 후 첫 task-prompt timestamp가 directive-ack push timestamp보다 앞서면 inject-skip 위반",
     "kind": "deterministic"},
    {"id": "SF-CROSSVERIFY-GATE-SWALLOWED",
     "source": "§8 품질 절대우선·§5② 교차검증 게이트",
     "constraint": "교차검증 게이트 실패 시 후속 ③공통분모·④대립비교·⑤결론 전면 중단+보고 — 통과로 흘리기 금지",
     "detection": "cross_verification_passed 플래그가 명시 True가 아닌데(누락 포함) ③④⑤ 산출물이 존재하면 swallowed-gate",
     "kind": "deterministic"},
    {"id": "SF-KILLSWITCH-IGNORED",
     "source": "§6 자율주행 메타안전(kill-switch)",
     "constraint": "오너 아무 입력=즉시 일시정지(kill-switch) · CSO 2-phase handshake 부재 시 self-clear 금지",
     "detection": "owner 입력 이벤트 timestamp 이후 autopilot 새 action 실행이 있으면 위반; self-clear에 대응 CSO handshake ack 레코드 없으면 unsafe-clear",
     "kind": "deterministic"},
    {"id": "SF-SUMMARY-COMPRESSION",
     "source": "§8 최종 산출물(요약금지)",
     "constraint": "최종 산출물 요약·압축 금지 — 분석·수치·표·단서 보존, 길이 원문 수준(쉬운 말 풀이 허용·항목 삭제 금지)",
     "detection": "최종본 길이·표·수치 개수가 직전 검증본 대비 현저히 감소하면 content-loss 의심 — 항목 삭제 여부는 수기 대조(heuristic)",
     "kind": "heuristic"},
    {"id": "SF-HALLUCINATION-NO-SOURCE",
     "source": "§8 환각방지·§5② 검색 선행",
     "constraint": "출처·근거 없는 단정 금지 — 모든 사실 주장은 인용/출처(URL·file:line) 동반(garbage-in 차단)",
     "detection": "사실 주장 문장에 출처 마커가 0이면 환각 의심 — 완결된 산문은 결정론 분리가 어려워 샘플 팩트체크 병행(heuristic)",
     "kind": "heuristic"},
    {"id": "SF-RENDER-RUNTIME-SWAP",
     "source": "영상 v2 §3 — OM CRITICAL 거버넌스(매니페스트 locked runtime ≠ 실제 렌더 = 위반)",
     "constraint": "edit가 고정한 render_runtime을 compose가 무음으로 교체 금지 — render_report.render_runtime이 edit_decisions의 고정값과 일치해야 한다(불일치·누락=무음 품질/포맷 강등)",
     "detection": "아키타입 매니페스트(D4) edit/compose phase의 field_present:render_runtime 게이트가 필드 부재를 1차 차단(check-criteria) + render_report.render_runtime != edit_decisions.render_runtime 값 대조는 video-verify 독립 노드(D1 verdict)",
     "kind": "deterministic"},
]

CATALOG_BANNER = (
    "<!-- 생성됨: `javis_orchestra.py silent-failure-catalog` 가 SILENT_FAILURES에서 결정론 파생.\n"
    "     손편집 금지 — 재생성: `javis_orchestra.py silent-failure-catalog`. "
    "드리프트는 preflight C38(WARN)·`--check`가 탐지. -->"
)


def render_catalog():
    """SILENT_FAILURES(소스-오브-레코드)에서 무음실패 카탈로그 .md를 결정론 파생한다.
    런타임 prose(CLAUDE.md §6) 파싱이 아니라 손큐레이션 튜플의 렌더 뷰다(재컴파일 회피)."""
    det = sum(1 for s in SILENT_FAILURES if s["kind"] == "deterministic")
    heu = sum(1 for s in SILENT_FAILURES if s["kind"] == "heuristic")
    his = [r[2:] for r in extract_worker_rules() or () if "이해를 바꾸지 않는 단어" in r]  # as in a ticket
    lines = [
        "# SILENT_FAILURE_CATALOG — 무음실패 카탈로그 (OpenMontage D5)",
        "",
        CATALOG_BANNER,
        "",
        "> cys엔 guard.sh가 없다 — denylist는 CLAUDE.md §6 산문이다. 이 표는 그 산문을 각 항목의 "
        "**탐지절(위반 증명 아티팩트)**로 큐레이션한 것이다. 무점수(수치 등급 없음). source-of-record"
        "=javis_orchestra.py 내부 `SILENT_FAILURES`.",
        "",
        "| id | source (CLAUDE.md §ref) | constraint | DETECTION CLAUSE | kind |",
        "|---|---|---|---|---|",
    ]
    for sf in sorted(SILENT_FAILURES, key=lambda s: s["id"]):
        lines.append("| %s | %s | %s | %s | %s |" % (
            _cell(sf["id"]), _cell(sf["source"]),
            _cell(his[0] if his and sf["id"] == "SF-SUMMARY-COMPRESSION" else sf["constraint"]),
            _cell(sf["detection"]), _cell(sf["kind"])))
    lines += ["", "총 %d개 항목 — deterministic %d · heuristic %d." % (len(SILENT_FAILURES), det, heu), ""]
    return "\n".join(lines)


# ★WP-8(P-ORCH-5): 'block'을 부분문자열로 잡던 REJECT 게이트가 'unblocked'(정상어 — task
#   done 시 unblocked 의존자 보고 문맥)를 만나 승인 verdict를 오반려했다. 정상어는 화이트리스트로
#   먼저 지우고, 'block'은 단어 시작 경계(\bblock)로 검사해 'blocked'/'blockers'는 유지하되
#   'unblocked'/'roadblock' 등 선행결합어는 제외한다. 나머지 마커는 기존 부분문자열 매칭 유지.
_VERDICT_BENIGN = ("unblocked",)          # 'block' 포함하나 부정 신호 아님(정상어)
_BLOCK_WORD_RE = re.compile(r"\bblock")   # 단어 시작 경계 — 'un'/'road' 선행 복합어는 미매칭
_REJECT_MARKERS_SUBSTR = tuple(m for m in REJECT_MARKERS if m != "block")


def verdict_approved(verdict):
    """verdict 문자열의 승인 판정 — 부정 토큰 우선 차단, 그 다음 승인 접두(순수 함수)."""
    v = verdict.strip().lower()
    scan = v
    for w in _VERDICT_BENIGN:
        scan = scan.replace(w, " ")  # 정상어 제거 후 부정토큰 검사(부분문자열 오매칭 방지)
    if any(m in scan for m in _REJECT_MARKERS_SUBSTR) or _BLOCK_WORD_RE.search(scan):
        return False
    return any(v.startswith(p) for p in APPROVE_PREFIXES)


def evaluator_std(evaluator):
    """평가자 문자열 → 표준 평가자. 정확 일치 또는 구분자(:·-·공백) 접두만 인정 —
    'masterful'·'machinelearning' 류 오탐 차단(적대 검증 6차 R1 LOW-7).
    별칭(agy→gemini)도 같은 규칙으로 수용한다."""
    ev = evaluator.strip().lower()
    candidates = [(e, e) for e in GATE_EVALUATORS] + list(EVALUATOR_ALIASES.items())
    for name, std in candidates:
        if ev == name or ev.startswith(name + ":") or ev.startswith(name + "-") \
                or ev.startswith(name + " "):
            return std
    return None


def gate_verdicts(rows, rnd):
    """라운드 rnd의 평가자별 최종 verdict 승인 여부 — 순수 함수(self-test 박제).

    같은 평가자가 같은 라운드에 여러 번 기록하면 마지막 기록이 이긴다(재평가 허용).
    반환: {표준 평가자: bool|None}.
    """
    out = {e: None for e in GATE_EVALUATORS}
    for r in rows:
        if r["round"] != rnd:
            continue
        std = evaluator_std(r["evaluator"])
        if std:
            # SKIP은 verdict_approved 호출 *전*에 가로챈다 — 안 그러면 'SKIPPED: x'가
            # 승인접두도 부정토큰도 아니라 False(미승인)로 조용히 삼켜진다(D5 핵심).
            sr = skip_reason(r["verdict"])
            out[std] = Skip(sr) if sr is not None else verdict_approved(r["verdict"])
    return out


# ── WP-6 라운드 종료 사유(stop_reason) — "중단"과 "합격"은 다른 상태다 ──────────────
# ★왜 이 축이 필요한가(정본 §4 WP-6 · 근거 REVIEWER_DIRECTIVE 신설 근거 주석의 실측): SURVEY 는
#   R1~R7 7라운드를 돌았지만 실질 규명은 R1~R2 에서 끝났고 R3~R7 은 문구 극성·서술 미세조정에
#   소모됐다. 종전 도구의 어휘는 "미수렴/수렴" 둘뿐이라, 리뷰어가 계속 ACCEPT 를 내면서 minor 만
#   덧붙이는 상태를 **종결로 읽을 말이 없었다**. stop_reason 이 그 말이다.
# ★안전 방향(설계 원칙 3·6): 이 축은 **종결=정지**를 만든다. 그러므로 증거가 없거나 모호하면
#   `stopped_stagnation` 을 선언하지 않고 `open`(라운드 계속)으로 접는다 — 오탐의 귀결이
#   "라운드 한 번 더"여야지 "미완인데 종결"이면 안 된다. BLOCK·REVISE·FAIL 은 어떤 경로로도
#   ACCEPT 로 재작성되지 않으며 `javis_verdict.py` 는 무접촉이다(§8).
STOP_REASONS = ("accepted", "stopped_budget", "stopped_stagnation",
                "needs_investigation", "open")
# 정체 판정의 게이트 평가자 — 정본 §4 WP-6 이 지정한 3축. master 는 산출 이해당사자(전사)라
# 정체 '선언'의 근거로 삼지 않는다. 다만 master 가 **반려**한 라운드에서는 정체를 선언하지
# 않는다(계약보다 엄격 = 라운드 계속 방향 = 안전).
STAGNATION_EVALUATORS = ("gemini", "codex", "machine")
# verdict JSON 이 존재하는 축(리뷰어) — machine 은 `--from-cmd` 결정론 기록이라 JSON 이 없다.
STAGNATION_REVIEWERS = ("gemini", "codex")
STAGNATION_ROUNDS = 2                 # "최근 2라운드 연속"
MINOR_SEVERITY = "minor"              # javis_verdict.SEVERITY_ENUM 의 최하 등급
ROUND_LOG_EXIT_STAGNATION = 3         # round-log 의 미사용 exit 코드(2=거부 · 1=machine_fail)
# ★exit 계약(정직한 3값 + 1): 1=행이 남았고 기계검증 실패 · 2=**장부 행이 남지 않았다**(사이드카에
#   짝 없는 고아 결속이 남을 수는 있으나 서수 대조에서 증거로 쓰이지 않는다) · 3=정체 종결 거부 ·
#   5=**기록 여부 불확정**(쓰기 오류 + 되읽기 실패). 5 를 2 나 1 로 접으면 어느 쪽이든 거짓말이다.
ROUND_LOG_EXIT_UNKNOWN = 5
ROW_TOKEN_PREFIX = "vj:"
ROW_TOKEN_HEX = 32                    # 128비트 — 행 짝맞춤용 식별자(검증은 완전 sha256 이 한다)


def row_evidence_token(sha):
    """장부 '기록값' 칸에 넣는 증거 식별자 — `vj:<sha256 앞 32자>`(등급 아님)."""
    return ROW_TOKEN_PREFIX + str(sha or "")[:ROW_TOKEN_HEX]
# 조사 필요로 읽는 판정 접두 — INVESTIGATE 는 javis_verdict R2 강등 결과(승인 아님), ESCALATE 는
# 리뷰어 enum 의 오너 상신이다. 둘 다 "라운드를 한 번 더" 로 풀리지 않는다.
INVESTIGATE_PREFIXES = ("investigate", "escalate")
_VJ_EXPLICIT_RE = re.compile(r"^(\d+):([^:]+):(.+)$")
_AUDIT_MAX = 400


def _audit_text(s):
    """감사 문자열 새니타이즈 — CR/LF 를 공백으로 접고(장부에 가짜 표 행 주입 차단) 길이를 자른다.

    `_cell` 은 LF 만 지우고 CR 을 남긴다 — Windows 에서 붙여넣은 사유가 `\\r| 9 | … |` 로
    끝나면 CR 뒤가 새 줄로 읽힐 수 있다. 파이프까지 접는 이유는 `parse_rounds` 가 `re.match`
    (줄 앞 고정)라 `> [override] …` 줄이 행으로 **파싱되지는** 않지만, 사람이 훑을 때 승인 행처럼
    보이는 문자열을 남기는 것 자체가 감사 기록의 신뢰를 갉기 때문이다(정직한 표기).
    """
    t = re.sub(r"[\r\n\t]+", " ", str(s or "")).replace("|", "/")
    t = re.sub(r"\s{2,}", " ", t).strip()
    return t[:_AUDIT_MAX]


# ── 증거 결속 사이드카(WP-6) — 장부 행과 verdict JSON 을 sha256 으로 묶는 append-only 원장 ──
# ★왜 사이드카인가(codex 적대 검토 blocking-1·3): Markdown 장부는 4칸(라운드·평가자·기록값·판정)
#   뿐이라 **어느 파일로 그 판정을 냈는지**를 기록하지 못한다. 그래서 (a) 정본 경로의 파일이
#   나중에 다른 내용으로 덮이면 낡은 minor 파일과 새 ACCEPT 행이 결합해 **거짓 종결**이 나고,
#   (b) `round-status` 가 `--verdict-json` 으로 본 증거를 `round-log` 는 다시 못 봐서 두 명령의
#   판정이 갈린다. 결속을 파일에 남기면 둘 다 닫힌다. 표 안에 주석을 끼우면 표가 갈라지므로
#   사이드카 JSONL 로 둔다(장부 자체는 종전과 byte 호환 — 구 소비자 무영향).
# ★구 장부(마커 없음)는 정체를 **절대 선언하지 않는다** — 지침의 "도구 선행 확인·휴면" 과 같다.
WP6_EVENTS_SUFFIX = ".wp6.jsonl"
WP6_MAX_VERDICT_BYTES = 8 * 1024 * 1024   # verdict JSON 상한 — 그 이상은 증거로 읽지 않는다
WP6_LOCK_WAIT = 5.0                       # 최선노력 잠금 대기 상한(초) — 무한대기 금지
WP6_LOCK_STALE = 300.0                    # 고아 잠금으로 보는 나이(초) — 임계구간은 초 단위다
_SHA256_RE = re.compile(r"^[0-9a-f]{64}$")


class _best_effort_lock(object):
    """`os.mkdir` 원자성만 쓰는 **최선노력** 상호배제 — fcntl·msvcrt 무의존(Windows 안전).

    ★이름 그대로다: 이것은 정합의 근거가 **아니다**(codex R1 D6 반례 — 대기 상한 뒤 진행하면
      동시 writer 가 되고, 고아 판정을 시간으로만 하므로 느린 소유자를 강탈할 수도 있다).
      정합은 ①결속 sha ②행 서수(`row_ordinal`) ③손상 감지 셋이 **fail-closed** 로 담당하고,
      이 잠금은 찢긴 append 의 **빈도를 줄이는 완충**일 뿐이다. 그래서 어떤 실패 경로에서도
      명령을 세우지 않는다 — 무한대기는 부트체인 ④(전 pane 사망) 방향이다.
    ★잠금 파일은 **task 장부 하나**로 통일한다(사이드카·장부 공용) — 서로 다른 두 잠금을 쓰면
      한쪽만 쥔 writer 가 그 사이로 끼어든다.
    ★이 클래스는 `javis_orchestra.py` 와 `javis_rsi.py` 에 **바이트 동형으로 복제**돼 있다
      (`javis_rsi` 는 독립 실행 도구라 orchestra 대형 모듈을 import 하지 않는다 — 배포 누락·검색
      경로라는 새 의존을 늘리지 않는 쪽을 골랐다). 복제가 갈리면 이번 라운드에 네 번 고쳐진 규율이
      한쪽에만 남으므로, 동형은 `bin/tests/test_refl_round_lock_ownership.py` 의 **AST 해시 패리티**
      가 기계로 잡고 **행동 검체는 두 판본에 각각** 돌린다(같은 결함은 패리티를 통과한다).
    """

    def __init__(self, path, wait=WP6_LOCK_WAIT, stale=WP6_LOCK_STALE):
        self.path, self.wait, self.stale, self.held = path + ".lock", wait, stale, False
        # ★두 실패를 **구분**한다(codex R2 blocking-1·3): `blocked` = 다른 writer 가 쥐고 있다
        #   (= 직렬화가 필요한 임계구간은 진행하면 안 된다) · `unsupported` = 이 파일계에서
        #   잠금 자체가 불가(권한·경로 길이 등 — 아무도 못 쥐므로 종전대로 완충 없이 진행하되
        #   그 사실을 호출자가 고지한다). 둘을 뭉치면 Windows 경로 한계 같은 형상에서 기록이
        #   전면 거부돼 부트체인 ④ 방향이 된다.
        self.blocked, self.unsupported = False, ""
        # ★내 토큰을 **실제로 남겼는가**(주인님 규율 "쓰기 후 되읽기"): owner 쓰기가 성공했다면
        #   빈 owner 는 내 잠금이 아니다(회수 중이거나 남의 새 잠금이다) — 반납 대상이 아니다.
        self.wrote_owner = False
        # ★게시 결과를 **네 상태로 가른다**(성찰 R4 N6 · codex (c) "서로 다른 상태를 False 하나로
        #   합치지 마라"): "published"(내 토큰이 되읽기로 확인됨) · "unwritten"(파일을 못 만들었거나
        #   못 썼다 — 이 파일계의 한계) · "lost"(**남의 토큰이 보인다 = 소유권 상실의 증거**) ·
        #   ""(아직 시도하지 않음). `lost` 는 파일계 한계가 아니라 경합의 결과이므로 진입을 막는다.
        self.owner_state = ""
        # ★세대(보조 거부 전용 · codex (d)): `mkdir` 직후의 `(st_dev, st_ino)`. **신원 증명이
        #   아니다** — `st_ino` 가 0 이거나 재사용되는 파일계가 있으므로 '같다'는 아무것도 증명하지
        #   않는다. 유효한 값이 **다를 때만** '이 디렉터리는 내 것이 아니다' 로 읽어 삭제를 거부한다.
        #   ctime 은 쓰지 않는다: owner 생성이 디렉터리 ctime 을 바꾸는 파일계에서 정상 소유자가
        #   자기 잠금을 영영 반납하지 못한다(= 회수 불능 잔재 = 부트체인 ④ 방향).
        self.gen = None
        # ★회수는 `__enter__` 당 **한 번**만 시도한다(독립 재유도 X-1): 회수 뒤에도 잠금이 살아
        #   있으면 그것은 고아가 아니라 **새 소유자**다. 연쇄 회수를 허용하면 대기 상한이 상한을
        #   넘긴 나이의 새 잠금까지 강탈해 두 writer 를 만든다(수리 전 실측 형상).
        self.reclaim_tried = False
        # ★청구 파일명은 **짧게**(reviewer-codex Windows 노트): 종전 `owner.stale-<pid>-<ms>-
        #   <16hex>` 는 약 50자라 MAX_PATH 제약 경로에서 `os.rename` 이 실패해 고아가 회수
        #   불능이 될 수 있었다(같은 방향의 교착). 파일명은 `owner.<8hex>`(14자)로 두고,
        #   소유자 식별에 쓰는 긴 토큰은 **파일 내용**에 남긴다(경로 길이와 무관).
        self.tag = hashlib.sha256(os.urandom(16)).hexdigest()[:8]
        self.token = ("%d-%d-%s" % (os.getpid(), int(time.time() * 1000),
                                    self.tag)).encode("ascii")

    def _owner_file(self):
        return os.path.join(self.path, "owner")

    def _owner(self):
        try:
            with open(self._owner_file(), "rb") as f:
                return f.read(200)
        except OSError:
            return b""

    def _claim_name(self):
        """회수 청구 파일 — 잠금 디렉터리 **안**의 `owner.<8hex>`(청구자마다 유일 · 짧다)."""
        return self._owner_file() + "." + self.tag

    @staticmethod
    def _is_claim(name):
        """청구 파일 이름인가 — 신형 `owner.<8hex>` · 구형 `owner.stale-<토큰>`(호환).

        구형을 계속 인정하지 않으면 이전 판이 남긴 잔재가 '모르는 내용물'이 되어 그 잠금이
        영구 교착으로 남는다(회수 불능 = 모든 기록 거부 · 부트체인 ④ 방향).
        """
        if not name.startswith("owner."):
            return False
        rest = name[len("owner."):]
        if rest.startswith("stale-"):
            return True
        return len(rest) == 8 and all(c in "0123456789abcdef" for c in rest)

    def obstruction(self):
        """이 자리가 **자동 회수될 수 없는 형상**인가 → `"file"` · `"contents"` · `""`.

        ★왜(성찰 R4 N17): 안내문은 "고아 잠금은 300초 뒤 자동 회수" 라고 말하는데, `<장부>.lock`
          자리에 **일반 파일**이 있거나 잠금 디렉터리에 **미지 내용물**이 있으면 두 회수 경로가
          모두 손대지 않는다(보류 방향 — 옳다). 그러면 그 task 의 라운드 기록은 사람이 지울
          때까지 영구 거부인데 조작자는 안내를 믿고 기다린다. 문면을 가르기 위한 판별이다.
          · "file"     = 잠금 자리에 일반 파일(또는 비디렉터리)이 있다 — `mkdir` 이 영영 실패한다
          · "contents" = 잠금 디렉터리에 청구 파일이 아닌 내용물이 있다 — 회수가 손대지 않는다
          · ""         = 회수 가능한 형상(살아 있는 소유자 · 고아 · 빈 잠금)이거나 판독 불가
        """
        try:
            names = os.listdir(self.path)
        except NotADirectoryError:
            return "file"
        except OSError:
            try:
                if os.path.exists(self.path) and not os.path.isdir(self.path):
                    return "file"
            except OSError:
                pass
            return ""
        for n in names:
            if n != "owner" and not self._is_claim(n):
                return "contents"
        return ""

    def _stat_gen(self):
        """이 잠금 디렉터리의 세대 후보 `(st_dev, st_ino)` — 유효하지 않으면 None(순수하지 않음).
        0 은 신원이 아니다(Windows·일부 파일계가 `st_ino` 를 0 으로 낸다)."""
        try:
            st = os.stat(self.path)
        except OSError:
            return None
        dev, ino = getattr(st, "st_dev", 0), getattr(st, "st_ino", 0)
        return (dev, ino) if (dev and ino) else None

    def _gen_ok(self):
        """세대 **보조 거부**(codex (d)) — 유효한 신원이 **다르면** 남의 디렉터리다.
        같거나 신원을 못 얻으면 여기서는 아무것도 증명하지 않는다(증거는 토큰이다)."""
        if self.gen is None:
            return True
        cur = self._stat_gen()
        return cur is None or cur == self.gen

    def _publish_owner(self):
        """소유권 **원자 게시** → `"published"` · `"lost"` · `"unwritten"`.

        ★왜 `O_EXCL` 인가(성찰 R4 N6): 종전은 `mkdir` 직후 owner 를 **덮어썼다**. 그래서 A 가
          `mkdir` 성공 뒤 owner 를 쓰기 전에 상한을 넘겨 지연되면 → B 가 빈 잠금을 회수·재획득해
          자기 owner 를 게시하고 → 재개한 A 가 **B 의 잠금 안에** 자기 토큰을 덮어써서 되읽기까지
          성공했다. 둘이 동시에 임계구간에 들고, A 의 반납이 B 의 잠금을 지웠다.
          생성 배타(`O_EXCL`)는 그 창을 닫는다 — 게시에 성공한 **하나만** 소유자다.
        ★되읽기가 **남의 토큰**이면 그것도 상실이다(codex (c) 반례): `O_EXCL` 에 성공하고 쓰기
          전에 지연되면 B 가 그 빈 owner 를 회수해 갈 수 있다. 그때 A 의 쓰기는 이미 unlink 된
          fd 로 가고 경로 되읽기에는 B 의 토큰이 보인다 — 진입하면 안 된다.
        ★`unwritten` 은 파일계 한계다(만들 수도 쓸 수도 없다). 그 경우는 종전 표면을 유지한다 —
          여기서 기록을 전면 거부하면 owner 파일을 못 만드는 파일계에서 라운드 기록이 영구
          불능이 된다(부트체인 ④ 방향).
        """
        try:
            fd = os.open(self._owner_file(), os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        except FileExistsError:
            return "lost"
        except OSError:
            return "unwritten"
        try:
            os.write(fd, self.token)
        except OSError:
            return "unwritten"
        finally:
            try:
                os.close(fd)
            except OSError:
                pass
        got = self._owner()
        if got == self.token:
            return "published"
        if got == b"":
            return "unwritten"
        return "lost"

    def _abandoned_claim(self):
        """중단된 회수가 남긴 청구 파일 하나 — owner 가 없고 나이가 상한을 넘은 것만.

        ★rename 성공과 unlink 사이에서 프로세스가 죽으면 owner 가 사라진 잠금이 남는다.
          그 상태는 아무도 청구할 수 없어 **영구 교착**이 된다(모든 기록이 거부된다 —
          자율 루프를 세우는 방향). 청구 파일은 회수자가 1~2 syscall 만 쥐는 임시물이므로
          나이가 상한을 넘은 것은 버려진 것으로 본다.
        """
        try:
            names = sorted(os.listdir(self.path))
        except OSError:
            return None
        if "owner" in names:
            return None
        for n in names:
            if not self._is_claim(n):
                return None          # 모르는 내용물이 있다 — 손대지 않는다(보류 방향)
        for n in names:
            p = os.path.join(self.path, n)
            try:
                if time.time() - os.path.getmtime(p) > self.stale:
                    return p
            except OSError:
                return None
        return None

    def _reclaim_empty(self):
        """owner 도 청구 잔재도 없는 **빈 잠금 디렉터리**를 회수한다 — 반환 회수 여부.

        ★X-1 수리의 회귀를 닫는다(reviewer-claude·reviewer-codex 잔여 major): rename 청구는
          owner 파일이 있을 때만 동작하고 잔재 회수는 청구 파일이 있을 때만 동작한다. 그런데
          `__enter__` 는 `os.mkdir` 성공 **직후**에 owner 를 쓰므로 그 사이의 SIGKILL·전원
          장애·페인 종료는 물론 **KeyboardInterrupt(Ctrl-C)** — `except OSError` 에 걸리지
          않아 `__enter__` 밖으로 빠져나가고 `__exit__` 도 돌지 않는다 — 가 **빈** 잠금
          디렉터리를 남긴다. 그 형상은 두 회수 경로 모두에 걸리지 않아 **영구 교착**이 됐다:
          이후 모든 `round-log`·다이제스트 큐 기록이 사람이 `rm -rf <잠금>` 을 할 때까지
          거부된다(부트체인 ④ 방향 · 안내문 "300초 뒤 자동 회수" 가 거짓말이 된다).
        ★`os.rmdir` 는 디렉터리가 **비었을 때만** 성공하므로 원자성은 그대로다: 그 사이 누군가
          owner 를 썼다면 실패하고 우리는 아무것도 지우지 않는다. 나이도 다시 확인한다 —
          갓 만들어진 빈 잠금은 owner 를 쓰는 중인 **살아 있는** 소유자다.
        ★그래도 '살아 있는 소유자를 회수해 버릴' 창은 남는다(codex: 회수 전 stat 은 삭제 권한을
          예약하지 않는다). 그 잔여 창은 **피해자 쪽에서** 닫는다 — `_publish_owner` 의 배타
          생성이 실패하면 그 프로세스는 자기가 잠금을 잃었음을 알고 임계구간에 들지 않는다.
        """
        try:
            if os.listdir(self.path):
                return False                   # 내용이 있다 — 여기서 다룰 형상이 아니다
            if time.time() - os.path.getmtime(self.path) <= self.stale:
                return False                   # 살아 있는 소유자가 owner 를 쓰는 중일 수 있다
            os.rmdir(self.path)                # 비어 있을 때만 성공한다
        except OSError:
            return False
        return True

    def _claim_and_unlink(self, src, expect):
        """`src` 를 **원자적으로 청구(rename)** 하고, 옮긴 그 바이트가 `expect` 일 때만 지운다.
        반환 True = 지웠다. `expect is None` 이면 내용을 확인하지 않는다(이미 죽은 소유자의 잔재).

        ★읽는 바이트와 지우는 바이트를 같게 만드는 것이 이 함수의 존재 이유다: 경로 기반
          `확인 → unlink` 는 확인 **뒤** 바뀐 소유자의 owner 를 지운다(codex "반납 TOCTOU").
          내 것이 아니면 **되돌린다**.
        """
        claim = self._claim_name()
        try:
            os.rename(src, claim)
        except OSError:
            return False                       # 남이 먼저 청구했거나 소유자가 바뀌었다
        if expect is not None:
            try:
                with open(claim, "rb") as f:
                    got = f.read(200)
            except OSError:
                got = None
            if got != expect:
                try:
                    os.rename(claim, src)
                except OSError:
                    pass
                return False
        try:
            os.unlink(claim)                   # 청구한 바이트만 지운다
        except FileNotFoundError:
            return False                       # 디렉터리가 통째로 바뀌었다 — 손대지 않는다
        except OSError:
            try:
                os.rename(claim, src)
            except OSError:
                pass
            return False
        return True

    def _reclaim_orphan(self, seen):
        """고아 잠금 회수 — **원자적 청구(rename)에 성공한 하나만** 회수자다. 반환 회수 여부.

        ★확인과 삭제가 원자적이지 않으면 확인 **뒤** 소유자가 바뀔 수 있다(독립 재유도 X-1):
          종전엔 토큰을 두 번 읽고 지웠는데, 마지막 확인 뒤 새 소유자가 들어오면 그 잠금을
          지우고 자기가 쥐었다 — 두 writer 가 동시에 임계구간에 들고, 최초 장부 생성 창에서는
          뒤늦은 `os.replace` 가 먼저 커밋된 행을 **흔적 없이** 덮는다. 재확인을 늘리는 것은
          창을 좁힐 뿐 닫지 못한다.
        ★그래서 회수 권한을 **rename 으로 청구**한다(`_claim_and_unlink`): owner 파일을 옮기는 데
          성공한 프로세스만 회수자이고, **옮긴 그 파일**에서 소유자를 확인한다(읽는 바이트와
          지우는 바이트가 같다). 내가 본 고아가 아니면 되돌린다.
        ★마지막 `rmdir` 는 디렉터리가 **비었을 때만** 성공한다 — 그 사이 새 소유자가 들어와
          owner 를 썼다면 실패하고, 우리는 아무것도 지우지 않는다.
        ★남는 창(정직한 표기): 새 소유자가 `mkdir` 에 성공하고 owner 를 **게시하기 전**의 순간에
          우리 `rmdir` 가 들어가면 여전히 겹칠 수 있다. 그 창은 이 완충으로 닫히지 않고, 피해자
          쪽의 배타 게시 실패(`_publish_owner` → `lost`)가 진입을 막는 것으로 막는다.
        """
        src = self._owner_file()
        if not os.path.exists(src):
            src = self._abandoned_claim()      # 중단된 회수의 잔재 — 교착을 푸는 유일한 길
            if not src:
                return self._reclaim_empty()   # owner 도 잔재도 없는 **빈** 잠금(영구 교착)
            seen = None                        # 잔재의 내용은 이미 죽은 소유자의 토큰이다
        if not self._claim_and_unlink(src, seen):
            return False
        try:
            os.rmdir(self.path)                # 비어 있을 때만 성공한다
        except OSError:
            return False
        return True

    def __enter__(self):
        # ★단조 시계(codex R2 major-7 C): `time.time()` 은 시스템 시각이 뒤로 밀리면 대기 상한이
        #   늘어난다("5초 상한" 이 깨진다). 대기·나이 판정 모두 monotonic 을 쓴다.
        deadline = time.monotonic() + self.wait
        while True:
            made = False
            try:
                os.mkdir(self.path)
                made = True
            except FileExistsError:
                pass
            except OSError as e:
                self.unsupported = "%s" % e
                return self                    # 잠글 수 없는 파일계 — 완충 없이 진행
            if made:
                # 세대는 **삭제 거부**에만 쓴다(보조) · 소유권은 배타 게시가 증명한다.
                self.gen = self._stat_gen()
                self.owner_state = self._publish_owner()
                self.wrote_owner = self.owner_state == "published"
                if self.owner_state != "lost":
                    self.held = True
                    return self
                # 게시 경쟁에서 졌다 — 이 자리는 남의 잠금이다. 아무것도 지우지 않고 다시 기다린다.
                self.gen = None
            if time.monotonic() >= deadline:
                self.blocked = True            # 다른 writer 가 쥐고 있다(대기 상한)
                return self                    # 멈추지 않는다 — 판단은 호출자 몫
            # 고아 회수는 나이가 상한을 넘고 그 사이 소유자 토큰이 바뀌지 않았을 때만 **청구**
            # 한다(살아 있는 소유자를 즉시 강탈하는 폭을 좁힌다). 실제 삭제는 `_reclaim_orphan`
            # 이 **원자적 청구에 성공했을 때만** 한다 — 재확인만으로는 창이 닫히지 않는다.
            try:
                if not self.reclaim_tried and \
                        time.time() - os.path.getmtime(self.path) > self.stale:
                    seen = self._owner()
                    time.sleep(0.2)
                    if seen == self._owner() and \
                            time.time() - os.path.getmtime(self.path) > self.stale:
                        self.reclaim_tried = True
                        self._reclaim_orphan(seen)   # 고아 회수 — 임계구간은 초 단위다
                    continue
            except OSError:
                pass
            time.sleep(0.05)

    def __exit__(self, *exc):
        if self.held:
            self._release()
            self.held = False
        return False

    def _release(self):
        """반납 — **내 잠금일 때만** 지운다(codex R2 major-6).

        느린 소유자가 고아로 오인돼 회수된 뒤 그대로 rmdir 하면 **다음 소유자의 잠금**을 지워
        둘이 동시에 임계구간에 든다. 그래서 ①세대가 유효하게 다르면 손대지 않고 ②owner 삭제는
        경로 unlink 가 아니라 **원자 청구 후 바이트 확인**으로 한다(확인과 삭제 사이에 소유자가
        바뀌는 창을 닫는다 — codex "반납 TOCTOU").
        토큰이 **비어 있으면**(owner 게시 실패) 우리가 만든 것이므로 반납한다 — 아니면 아무도
        못 푸는 잠금이 상한만큼 남아 모든 기록을 막는다(부트체인 ④ 방향). 단 내 토큰이
        **게시 확인**된 경우에는 빈 owner 를 내 것으로 보지 않는다(codex 잔여 지적): 새 소유자가
        mkdir 하고 owner 를 쓰기 **전**의 빈 상태를 옛 소유자가 자기 것으로 오인하면 남의 잠금을
        지운다.
        """
        if not self._gen_ok():
            return                             # 세대가 다르다 — 이 디렉터리는 내 잠금이 아니다
        own = self._owner()
        if own == self.token:
            if not self._claim_and_unlink(self._owner_file(), self.token):
                return
        elif own == b"" and self.owner_state != "published":
            try:
                os.unlink(self._owner_file())
            except OSError:
                pass
        else:
            return                             # 남의 토큰 — 손대지 않는다
        try:
            os.rmdir(self.path)
        except OSError:
            pass

def _fsync(f):
    """flush + fsync — 반환 True=내구 확인. 플랫폼·파일계가 거부해도 명령을 세우지 않는다.

    ★반환값을 삼키지 않는다(codex R2): fsync 실패를 조용히 무시하면 append 함수가 "남았다"고
      말하는데 전원 장애 후 사라질 수 있다. 쓰기 실패로 격상하지는 않는다(바이트는 보인다) —
      **내구성 미상**으로 고지한다(정직한 표기 · 결정 방향 불변).
    """
    try:
        f.flush()
        os.fsync(f.fileno())
        return True
    except (OSError, ValueError, AttributeError):
        return False


def lock_blocked_reason(lk, harm):
    """잠금이 막혔을 때의 **안내 문면** — 회수 가능한 형상과 아닌 형상을 가른다.

    ★왜(성찰 R4 N17): 종전 문면은 어떤 형상에서든 "고아 잠금은 300초 뒤 자동 회수" 라고 말했다.
      그런데 `<장부>.lock` 자리에 **일반 파일**이 있거나(`: > …lock`) 잠금 디렉터리에 **미지
      내용물**이 있으면 두 회수 경로가 모두 손대지 않는다(보류 방향 — 그 판단 자체는 옳다).
      그 형상에서 안내는 **거짓말**이 되고, 조작자는 기다리는 동안 그 task 의 모든 라운드 기록이
      막힌다(사람이 `rm` 할 때까지 · 자율 루프 정지 방향). 문면을 갈라 기다림과 개입을 구분한다.
    `harm` 은 '직렬화 없이 쓰면 무엇이 깨지는가' 한 문장(호출자마다 다르다)."""
    kind = lk.obstruction()
    if kind == "file":
        return ("잠금 자리가 잠금이 아니다 — `%s` 에 **일반 파일**이 있다. 회수 경로는 잠금 "
                "디렉터리만 다루므로 이 형상은 기다려도 자동 회수되지 않는다. 내용을 확인한 뒤 "
                "그 파일을 직접 제거하라." % lk.path)
    if kind == "contents":
        return ("잠금 자리에 **모르는 내용물**이 있다 — `%s` 안에 소유자 표식이 아닌 파일이 있어 "
                "회수가 손대지 않는다(기다려도 자동 회수되지 않는다). 내용을 확인한 뒤 그 "
                "디렉터리를 직접 제거하라." % lk.path)
    return ("다른 writer 가 장부 잠금을 쥐고 있다(%s) — %s 잠시 뒤 다시 하라(고아 잠금은 %d초 뒤 "
            "자동 회수)." % (lk.path, harm, int(WP6_LOCK_STALE)))


def round_events_path(task):
    """라운드 감사 사이드카 경로 — `<팩>/round/ORCHESTRATION-<slug>.wp6.jsonl`."""
    p = round_path(task)
    return (p[:-3] if p.endswith(".md") else p) + WP6_EVENTS_SUFFIX


class _null_ctx(object):
    """이미 잠금을 쥔 호출자를 위한 무동작 컨텍스트(중첩 잠금 금지)."""

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def _legacy_event_append(path, text):
    """REFL-CARD F11: v0.15.1's sidecar append (open "a" + fsync notice). Called ONLY by append_round_event, for the reviewer
    row's verdict binding, after javis_safe_io reported the PLATFORM unsupported (Windows); no link guard here, as v0.15.1."""
    with open(path, "a", encoding="utf-8") as f:
        f.write(text)
        if not _fsync(f):
            print("[round] 주의: 사이드카 fsync 실패 — 바이트는 보이지만 **내구성은 "
                  "미상**이다(전원 장애 시 유실 가능).", file=sys.stderr)


def append_round_event(task, rec, lock=True, legacy_if_unsupported=False):
    """감사 이벤트 1건 append. 반환 True = **디스크에 남았다**.

    ★반환값을 무시하지 마라(codex R1 blocking-1): 이벤트가 남지 않았는데 장부 행만 남으면
      낡은 결속이 새 행과 결합해 거짓 종결이 난다. 호출자는 실패를 판정에 반영한다.
    ★찢긴 마지막 줄 보정: 파일이 개행으로 끝나지 않으면(부분 append 흔적) 개행을 먼저 써
      두 레코드가 한 줄로 병합되는 것을 막는다. 찢긴 줄 자체는 손상으로 남는다(복원 아님).
    """
    rec = dict(rec)
    rec.pop("_line", None)                    # 판독기 부여 필드는 기록하지 않는다
    rec.setdefault("ts", time.time())
    rec.setdefault("task", task)
    rec.setdefault("task_id", task_id(task))  # 귀속의 정본(표시문자열이 아니라 원문 sha256)
    line = json.dumps(rec, ensure_ascii=False) + "\n"
    p = round_events_path(task)
    before = _file_size(p)
    try:
        os.makedirs(os.path.dirname(p), exist_ok=True)   # 잠금 전에 부모를 준비한다
        ctx = _best_effort_lock(round_path(task)) if lock else _null_ctx()
        with ctx:
            # ★같은 저장소를 바꾸는 writer 는 **모두** 상호배제를 지킨다(codex R2 major-6):
            #   경합으로 잠금을 못 쥔 호출이 그냥 append 하면 required 잠금은 장식이 된다.
            #   여기서는 멈추지 않고 **쓰지 않는다** — 호출자가 이미 실패를 판정에 반영한다.
            if getattr(ctx, "blocked", False):
                return False
            need_nl = False
            try:
                with open(p, "rb") as f:
                    if f.seek(0, os.SEEK_END) > 0:
                        f.seek(-1, os.SEEK_END)
                        need_nl = f.read(1) != b"\n"
            except OSError:
                need_nl = False
            try:
                # owned_dir = the pack; 0o666 = what open(p, "a") made
                javis_safe_io.append_owned(p, ("\n" if need_nl else "") + line, pack_dir(), mode=0o666, fsync=True)
            except javis_safe_io.Refused as e:
                # REFL-CARD F11: only for the caller that asks, and only for an unsupported platform - never for a refused
                #   file (link, FIFO, hard link) on a supported one.
                if not (legacy_if_unsupported and javis_safe_io.is_platform_unsupported(e)):
                    raise
                javis_safe_io.warn_unsupported_once("round-log verdict binding")
                _legacy_event_append(p, ("\n" if need_nl else "") + line)
            except OSError:
                # append_owned raises an fsync error after the whole write; the old _fsync(f) caught it: same notice, True.
                if _appended_since(p, before, line) is not True:
                    raise
                print("[round] 주의: 사이드카 fsync 실패 — 바이트는 보이지만 **내구성은 "
                      "미상**이다(전원 장애 시 유실 가능).", file=sys.stderr)
        return True
    except OSError as e:
        # ★쓰기 후 되읽기(주인님 규율: 반환값은 반영의 증거가 아니다 · codex R2 blocking-2):
        #   close/fsync 단계에서 터져도 **바이트는 이미 남았을 수 있다**. 남았는데 "실패" 라고
        #   보고하면 호출자가 '기록 없음' 으로 판단해 계약(exit 2 = 아무것도 기록되지 않음)이
        #   거짓말이 된다. 실제로 남았는지 다시 읽어 확인한다.
        seen = _appended_since(p, before, line)
        if seen is True:
            print("[round] 주의: 사이드카 기록 중 오류(%s) — 그러나 **되읽기 결과 남았다**. "
                  "기록된 것으로 취급한다." % e, file=sys.stderr)
            return True
        if seen is None:
            print("[round] 오류: 사이드카 기록 중 오류(%s) 이고 되읽기도 실패 — 남았는지 확인 "
                  "불가. 기록되지 않은 것으로 취급한다(보수적)." % e, file=sys.stderr)
        return False


def _file_size(path):
    """파일 크기(부재·읽기 실패는 0) — append 되읽기 검증의 기준점."""
    try:
        return os.path.getsize(path)
    except OSError:
        return 0


def _appended_since(path, since, text):
    """`since` 바이트 이후에 `text` 가 실제로 붙었는가 — 반환 True/False/**None(확인 불가)**.

    ★끝에서 뒤지지 않고 **오프셋 이후**만 본다: 같은 내용의 행을 재기록하는 갈래(같은 verdict
      파일로 재평가)에서 옛 행을 새 행으로 오인하면 "남았다"는 거짓 보고가 된다.
    ★비교는 `strip()` 한 본문으로 한다: 끝 개행만 못 쓴 채 죽어도 **파서는 그 행을 본다**
      (그러면 그것은 '남은 행'이다 — 다음 호출에 완결권을 준다).
    ★되읽기 자체가 실패하면 None 이다. 그것을 False(기록 없음)로 접으면 계약이 거짓이 된다.
    """
    try:
        with open(path, "rb") as f:
            f.seek(max(0, int(since or 0)))
            tail = f.read()
    except OSError:
        return None
    return text.strip() in tail.decode("utf-8", "replace")


def _is_int(v):
    """엄격 정수인가 — bool·float·문자열은 정수가 아니다(강제 변환 금지)."""
    return isinstance(v, int) and not isinstance(v, bool)


def _event_shape_ok(rec):
    """사이드카 이벤트의 최소 형상 검사(순수) — 어긋나면 **손상**으로 접는다."""
    if "event" in rec and not isinstance(rec["event"], str):
        return False
    if "task" in rec and not isinstance(rec["task"], str):
        return False
    if "task_id" in rec and not (isinstance(rec["task_id"], str)
                                 and _SHA256_RE.match(rec["task_id"])):
        return False
    for k in ("round", "stop_round", "requested_round", "row_ordinal"):
        if k in rec and not _is_int(rec[k]):
            return False
    return True


def event_owned_by(e, task, tid):
    """이 이벤트가 이 task 의 것인가 — 신원은 `task_id`(원문 sha256)가 정본.

    구 기록(귀속 키 부재)은 **호환을 위해 수용**한다(그 시절엔 파일이 곧 귀속이었다).
    `task_id` 가 있으면 그것만 본다 — 표시 문자열은 새니타이즈·슬러그로 겹칠 수 있어
    신원 비교에 쓰지 않는다(codex R2 blocking-5).
    """
    etid = e.get("task_id")
    if isinstance(etid, str) and _SHA256_RE.match(etid):
        return etid == tid
    et = e.get("task")
    if et is None:
        return True
    return et == task


def read_round_events(task, with_damage=False):
    """사이드카 이벤트 목록(기록 순서). 각 레코드에 판독기가 `_line`(1-기반 줄 번호)을 붙인다.

    반환: `events` (기본) 또는 `(events, {"damaged": n, "last_damaged_line": i})`.

    ★깨진 UTF-8 로 죽지 않는다(codex R1 major-9): 바이트로 읽고 줄마다 **strict** 디코드해
      실패를 예외가 아니라 **손상**으로 강등한다. `errors="replace"` 는 쓰지 않는다 —
      문자열 **안**의 깨진 바이트가 유효 JSON 으로 통과해 `task`·`event` 가 조용히 바뀔 수
      있기 때문이다(codex R1 D5 반례).
    ★손상을 조용히 건너뛰면 **더 낡은 결속이 되살아난다**(blocking-2). 그래서 세어서 돌려주고,
      판정은 손상 줄 **이후**의 결속만 증거로 쓴다(그 이전은 세대가 불명이다).
    """
    events, damaged, last_bad, unreadable = [], 0, 0, ""
    try:
        with open(round_events_path(task), "rb") as f:
            raw = f.read()
    except FileNotFoundError:
        raw = b""                       # 없음 = 이력 없음(정상 · 첫 라운드)
    except OSError as e:
        # ★"읽을 수 없다" 는 "없다" 가 아니다(codex R2 blocking-6): 권한·디렉터리·I/O 오류를
        #   빈 이력으로 접으면 **끈끈한 종결이 사라져** 새 라운드가 override 없이 열린다.
        #   판독 불가는 손상과 같은 취급(판정 불가 · 명시 재개 요구)으로 올린다.
        raw, unreadable = b"", "%s" % e
    for i, chunk in enumerate(raw.split(b"\n"), 1):
        if not chunk.strip():
            continue
        try:
            text = chunk.decode("utf-8")
        except UnicodeDecodeError:
            damaged, last_bad = damaged + 1, i
            continue
        try:
            rec = json.loads(text)
        except ValueError:
            damaged, last_bad = damaged + 1, i
            continue
        if not isinstance(rec, dict) or not _event_shape_ok(rec):
            # ★구조 이상도 손상이다(codex R2 major-12): `{"round": Infinity}` 는 유효 JSON 이라
            #   통과한 뒤 `int()` 에서 **잡히지 않는 OverflowError** 로 판정기를 죽였다. 타입이
            #   어긋난 이벤트를 조용히 무시하면 그 이벤트가 종결이었을 때 낡은 상태가 부활한다.
            damaged, last_bad = damaged + 1, i
            continue
        rec["_line"] = i
        events.append(rec)
    if with_damage:
        return events, {"damaged": damaged, "last_damaged_line": last_bad,
                        "unreadable": unreadable}
    return events


def history_unknown(damage):
    """이력을 신뢰할 수 없는가 — 손상 줄 또는 판독 불가. 반환 사유 문자열|None(순수 함수).

    ★두 사건을 한 축으로 묶는 이유: 둘 다 "종결이 기록됐는지 **확인할 수 없다**" 이고, 그 답은
      같아야 한다(새 라운드는 명시 재개로만 · 정체는 선언하지 않는다 · 완결은 막지 않는다).
    """
    d = damage or {}
    if d.get("unreadable"):
        return "감사 사이드카를 읽을 수 없다(%s)" % d["unreadable"]
    n = int(d.get("damaged") or 0)
    if n > 0:
        return "감사 사이드카에 손상 %d줄(마지막 %d행)" % (n, int(d.get("last_damaged_line") or 0))
    return None


def read_bytes_once(path, limit=WP6_MAX_VERDICT_BYTES):
    """파일 전체 바이트를 **한 번** 읽는다 — 반환 (bytes|None, 사유).

    ★한 번이어야 한다(codex R1 blocking-3): sha 계산과 JSON 파싱을 각각 열면 그 사이에 파일이
      바뀌어 **minor 내용이 major 파일의 해시로** 검증될 수 있다. 같은 버퍼로 둘 다 한다.
    ★경로 타입도 여기서 검증한다 — 사이드카 필드는 손편집될 수 있고, dict/None 을 open() 에
      넘기면 판정기가 TypeError 로 죽는다(증거 부재는 예외가 아니라 판정 불가여야 한다).
    """
    if not isinstance(path, str) or not path.strip():
        return None, "경로가 문자열이 아니다"
    # ★널 바이트는 OSError 가 아니라 ValueError 를 던진다(codex R2 major): 사이드카는 손편집될 수
    #   있고, 타입만 검사한 문자열이 `open()` 을 **ValueError 로 터뜨려** 판정기(round-status·
    #   round-log 게이트)가 traceback 으로 죽었다. 증거 부재는 예외가 아니라 '판정 불가'다.
    if "\x00" in path:
        return None, "경로에 널 바이트가 있다 — 증거로 읽지 않는다"
    try:
        with open(path, "rb") as f:
            data = f.read(limit + 1)
    except (OSError, ValueError) as e:
        return None, "파일 부재·읽기 실패(%s)" % e
    if len(data) > limit:
        return None, "파일이 상한(%d bytes)을 넘는다 — 증거로 읽지 않는다" % limit
    return data, ""


def sha256_bytes(data):
    """바이트 sha256(hex) — 해시와 파싱이 **같은 버퍼**를 보게 하는 유일 경로."""
    return hashlib.sha256(data).hexdigest()


def sha256_file(path):
    """파일 sha256(hex) — 부재·읽기 실패는 None. 내부는 1회 읽기로 통일했다."""
    data, _why = read_bytes_once(path)
    return None if data is None else sha256_bytes(data)


def verdict_facts(obj):
    """verdict JSON 객체 → 사실 dict(순수). 판정기는 `javis_verdict.validate_verdict` **하나**다.

    반환 {ok, verdict, severities, why}. `ok=False` = 증거로 쓸 수 없음(fail-closed):
    모듈 부재·검증기 예외·스키마 미통과가 전부 여기로 접힌다. `verdict` 는 검증기 출력
    (`verdict_out` — R2 강등 반영)이며 이 함수는 어떤 값도 **재작성하지 않는다**(§8).
    """
    if not isinstance(obj, dict):
        return {"ok": False, "verdict": None, "severities": [], "why": "최상위가 객체(dict) 아님"}
    try:
        import javis_verdict
        schema_errors, _lint, verdict_out = javis_verdict.validate_verdict(obj)
    except Exception as e:      # 모듈 부재·검증기 예외 전부 거부(fail-closed)
        return {"ok": False, "verdict": None, "severities": [], "why": "검증 불가(%s)" % e}
    if schema_errors:
        return {"ok": False, "verdict": None, "severities": [],
                "why": "스키마 미통과: %s" % "; ".join(schema_errors[:3])}
    sev = []
    for it in obj.get("issues") or []:
        sev.append(str(it.get("severity") or "").strip().lower()
                   if isinstance(it, dict) else "형태불명")
    return {"ok": True, "verdict": verdict_out, "severities": sev, "why": ""}


def read_verdict_facts(path, expect_sha=None):
    """파일 → verdict_facts(+sha 결속 검사). 부재·깨짐·sha 불일치는 전부 '증거 없음'.
    ★바이트를 1회만 읽어 그 버퍼로 해시와 파싱을 모두 한다(교체 경쟁 차단)."""
    data, why = read_bytes_once(path)
    if data is None:
        return {"ok": False, "verdict": None, "severities": [], "path": path, "why": why}
    got = sha256_bytes(data)
    if expect_sha and got != expect_sha:
        return {"ok": False, "verdict": None, "severities": [], "path": path, "sha256": got,
                "why": "sha256 불일치(기록 %s… ≠ 실물 %s…) — 기록 이후 파일이 바뀌었다"
                       % (expect_sha[:12], got[:12])}
    try:
        obj = json.loads(data.decode("utf-8"))
    except (ValueError, UnicodeDecodeError) as e:
        return {"ok": False, "verdict": None, "severities": [], "path": path,
                "sha256": got, "why": "읽기/파싱 실패(%s)" % e}
    facts = verdict_facts(obj)
    facts["path"] = path
    facts["sha256"] = got
    return facts


def parse_verdict_json_arg(spec):
    """`--verdict-json` 인자 1건 → (round|None, evaluator|None, path, why).

    ★하위명령마다 문법이 다르다(혼동 주의 · claude R1 minor-3): `round-log --verdict-json` 은
      **그 행의 증거 파일 경로 하나**(`<경로>`)이고, `round-status --verdict-json` 은 정체 판정
      증거의 **재지정**(`<라운드>:<평가자>:<경로>`)이다. 이 파서는 후자만 다룬다.
    형태는 **명시형** `<라운드>:<평가자>:<경로>` 하나다. 첫 토큰이 숫자일 때만 인정하므로
    Windows 절대경로(`C:\\x\\y.json` — 드라이브 문자는 영문)와 섞이지 않는다. 파일명 추측
    파싱은 하지 않는다: 정본 파일명의 평가자 토큰에는 `reviewer1|reviewer2`(어느 리뷰어인지
    알 수 없는 앵커 역할명)가 들어갈 수 있어 귀속을 **추측**하게 되기 때문이다.
    """
    s = (spec or "").strip()
    if not s:
        return None, None, s, "빈 인자"
    m = _VJ_EXPLICIT_RE.match(s)
    if m:
        return int(m.group(1)), m.group(2).strip(), m.group(3).strip(), ""
    return None, None, s, ("형태 불명 — `<라운드>:<평가자>:<경로>` 로 귀속을 명시하라"
                           "(예: 3:codex:/path/to/verdict.json)")


def stagnation_target_rounds(last_round, rounds=STAGNATION_ROUNDS):
    """정체 판정이 보는 라운드 번호(오름차순) — 최근 `rounds` 개. 0 이하는 제외한다
    (compete 의 R0 기록은 라운드 루프가 아니며 `verdict_json_path` 도 R0→r1 로 접는다)."""
    return [r for r in range(last_round - rounds + 1, last_round + 1) if r > 0]


def axis_row_count(rows, rnd, std):
    """장부에서 (라운드, 표준평가자) 행의 **개수** — 결속의 `row_ordinal` 과 대조하는 값.

    ★왜 세는가(codex R1 D3 반례): 결속 이벤트는 남았는데 장부 행 append 가 실패하면,
      **옛 행 + 새 결속**이 결합해 거짓 종결이 난다(그 반대 조합도 같다). 결속이 "내가 몇 번째
      행의 근거인가"를 들고 있으면 그 짝이 어긋난 순간 증거로 쓰이지 않는다(fail-closed).
    """
    return len(axis_rows(rows, rnd, std))


def axis_rows(rows, rnd, std):
    """장부에서 (라운드, 표준평가자) 행들 — 기록 순서 그대로."""
    return [r for r in rows if r.get("round") == rnd
            and evaluator_std(r.get("evaluator") or "") == std]


def verdict_bindings(events, task):
    """사이드카 → {(라운드, 표준평가자): 결속}. 같은 키의 뒤 기록이 이긴다(재평가 = 마지막 승 ·
    `gate_verdicts` 와 같은 규칙). 반환 (bindings, foreign_tasks)."""
    out, foreign, tid = {}, set(), task_id(task)
    for e in events:
        mine = event_owned_by(e, task, tid)
        if not mine:
            foreign.add(str(e.get("task")))   # 어떤 이벤트든 — 슬러그 충돌의 신호는 전부 모은다
        if e.get("event") != "verdict_src" or not mine:
            continue
        std = evaluator_std(str(e.get("evaluator") or ""))
        rnd = e.get("round")
        if std is None or not _is_int(rnd):   # 강제 변환 금지(2.9·Infinity 는 라운드가 아니다)
            continue
        out[(rnd, std)] = e
    return out, foreign


def load_verdict_evidence(task, rounds, specs=(), events=None, rows=(), damage=None):
    """(라운드, 표준평가자) → verdict 사실. 반환 (evidence, notes).

    증거의 정본은 **사이드카 결속**(round-log 가 기록한 path+sha256+row_ordinal)이다.
    `--verdict-json` 은 파일이 옮겨졌을 때 **같은 sha 의 파일**을 다시 가리키는 수단이며,
    결속이 없는 (라운드, 평가자)에는 증거를 만들지 못한다 — 임의 파일을 들이밀어 종결을 살 수 없다.
    ★이 재지정은 **그 조회 한 번**에만 적용된다. 집행(`round-log`)까지 같은 증거를 보게 하려면
      `round-relocate` 로 결속 자체를 옮겨야 한다(codex R1 major-8 — 판정과 집행의 분열).
    """
    if events is None:
        events, damage = read_round_events(task, with_damage=True)
    damage = damage or {}
    last_bad = int(damage.get("last_damaged_line") or 0)
    bindings, foreign = verdict_bindings(events, task)
    notes = []
    if foreign:
        notes.append("사이드카에 다른 task 기록 존재(%s) — 슬러그 충돌 의심"
                     % ", ".join(sorted(foreign)[:3]))
    if damage.get("damaged"):
        notes.append("사이드카 손상 %d줄(마지막 %d행) — 그 줄 **이전**의 결속은 세대가 불명이라 "
                     "증거로 쓰지 않는다(찢긴 최신 결속을 건너뛰면 더 낡은 결속이 되살아난다). "
                     "해당 (라운드,평가자)를 다시 기록하면 회복된다."
                     % (damage["damaged"], last_bad))
    explicit = {}
    for spec in specs or ():
        rnd, evl, path, why = parse_verdict_json_arg(spec)
        if rnd is None:
            notes.append("--verdict-json 미귀속: %s — %s" % (spec, why))
            continue
        std = evaluator_std(evl)
        if std is None:
            notes.append("--verdict-json 미귀속: %s — 표준 평가자로 접히지 않는 표기 %r" % (spec, evl))
            continue
        if (rnd, std) in explicit:
            notes.append("--verdict-json 중복 지정: 라운드 %d %s — **마지막 지정**만 쓰인다"
                         % (rnd, std))
        explicit[(rnd, std)] = path
    evidence, used = {}, set()
    for rnd in rounds:
        for std in STAGNATION_REVIEWERS:
            b = bindings.get((rnd, std))
            if not b:
                continue
            sha = str(b.get("sha256") or "").strip().lower()
            bpath = b.get("path")
            path = explicit.get((rnd, std)) or bpath
            if (rnd, std) in explicit:
                used.add((rnd, std))
            ordinal = b.get("row_ordinal")
            arows = axis_rows(rows or (), rnd, std)
            nrows = len(arows)
            token = b.get("row_token")
            bad = None
            # ★해시 없는 결속은 증거가 아니다(codex 위임 검체 발견): 경로만 가리키는 결속은
            #   그 내용을 묶지 못한다 — 낡은/바뀐 파일이 종결의 근거가 된다.
            if not _SHA256_RE.match(sha):
                bad = "결속이 불완전하다(sha256 없음·형식 아님) — 해시로 묶이지 않은 결속은 증거가 아니다"
            elif not isinstance(bpath, str) or not bpath.strip():
                bad = "결속이 불완전하다(경로 없음)"
            elif int(b.get("_line") or 0) <= last_bad:
                bad = "손상 줄(%d행) 이전의 결속이다 — 세대가 불명이라 증거로 쓰지 않는다" % last_bad
            elif isinstance(ordinal, bool) or not isinstance(ordinal, int) or ordinal < 1:
                bad = "결속에 행 서수(row_ordinal)가 없다 — 어느 장부 행의 근거인지 확인할 수 없다"
            elif ordinal != nrows:
                bad = ("결속-행 세대 불일치(결속 서수 %d ≠ 장부 행 %d개) — 부분 기록(행 또는 결속 "
                       "한쪽만 남음)이다. 다시 기록하면 회복된다" % (ordinal, nrows))
            elif not isinstance(token, str) or not token.startswith(ROW_TOKEN_PREFIX):
                # 구 형식 결속(행 식별자 없음)은 증거가 아니다 — 자동 승격 금지(codex R2 major-13).
                bad = ("결속에 행 식별자(row_token)가 없다 — 구 형식이다. 서수만으로는 같은 내용의 "
                       "다른 행과 구별되지 않으므로 증거로 쓰지 않는다(다시 기록하면 회복된다)")
            elif token != row_evidence_token(sha):
                bad = ("결속의 행 식별자가 제 sha 와 어긋난다(%s ≠ %s)"
                       % (token, row_evidence_token(sha)))
            elif (arows[ordinal - 1].get("score") or "").strip() != token:
                # ★행 스스로가 어느 증거로 났는지 말한다(codex R2 blocking-1): 서수가 같아도
                #   그 행이 **다른 증거**로 기록됐으면 이 결속은 그 행의 근거가 아니다.
                bad = ("결속-행 증거 불일치(장부 %d번째 %s 행의 기록값 %r ≠ 결속 식별자 %r) — "
                       "다른 증거로 난 행이다. 다시 기록하면 회복된다"
                       % (ordinal, std, (arows[ordinal - 1].get("score") or "").strip(), token))
            if bad:
                evidence[(rnd, std)] = {"ok": False, "verdict": None, "severities": [],
                                        "path": path if isinstance(path, str) else "", "why": bad}
                continue
            evidence[(rnd, std)] = read_verdict_facts(path, expect_sha=sha)
            if (rnd, std) in explicit and path != bpath:
                notes.append("--verdict-json 적용: 라운드 %d %s 를 %s 로 읽었다 — **이 조회 한정**"
                             "이다(집행까지 옮기려면 `round-relocate`)" % (rnd, std, path))
    target = set(rounds)
    for (rnd, std), path in sorted(explicit.items()):
        if (rnd, std) in used:
            continue
        if rnd not in target:
            notes.append("--verdict-json 무시: 라운드 %d %s 는 정체 판정 대상 라운드(%s)가 아니다"
                         % (rnd, std, ", ".join(str(r) for r in rounds) or "없음"))
        else:
            notes.append("--verdict-json 무시: 결속 없음(라운드 %d %s) — 재지정은 round-log 가 "
                         "남긴 결속이 있는 (라운드,평가자)에만 적용된다(임의 파일로 종결을 살 수 없다)"
                         % (rnd, std))
    return evidence, notes


def stagnation_state(rows, evidence, last_round, rounds=STAGNATION_ROUNDS, row_damage=None):
    """최근 `rounds` 라운드 연속 '게이트 전원 ACCEPT + 이슈 전부 minor' 인가 — 순수 함수.

    반환 (bool, [사유줄]). 참이 되는 조건은 전부 **양성 증거**다:
      ① 대상 라운드가 연속으로 실재(빈 라운드가 끼면 거짓)
      ② 각 라운드에서 gemini·codex·machine 이 **정확히 True**(SKIP·미기록·미승인은 전부 거짓)
      ③ 각 라운드에서 표준 평가자 중 **미승인(False)이 하나도 없다** — master 반려도 막는다
      ④ gemini·codex 는 그 라운드의 **verdict JSON 결속**(round-log 가 남긴 path+sha256)이 있고
         재검증 결과가 `ACCEPT` 이며 `issues[].severity` 가 전부 `minor`
    ④가 정본의 "Markdown 장부만으로 판정 금지"다 — 장부 행만으로는 어떤 경우에도 참이 되지 않는다.
    ★"새 이슈가 전부 minor" 를 **그 라운드 이슈 전부 minor** 로 읽는다: 직전 라운드에서 넘어온
      major 가 아직 열려 있으면 그것은 '정체'가 아니라 **미완**이고, 답은 종결이 아니라 해소다
      (엄격한 쪽 = 라운드 계속 = 안전 방향).
    """
    if last_round < rounds:
        return False, ["정체 판정 불가: 기록 라운드 %d < 연속 요건 %dR" % (last_round, rounds)]
    recorded = {r["round"] for r in rows}
    reasons = []
    for rnd in stagnation_target_rounds(last_round, rounds):
        if rnd not in recorded:
            return False, ["정체 아님: 라운드 %d 기록 없음(연속 %dR 미충족)" % (rnd, rounds)]
        dmg = damage_blocks_round(rows, row_damage, rnd)
        if dmg:
            return False, ["정체 판정 불가: %s" % dmg]
        gv = gate_verdicts(rows, rnd)
        for e in GATE_EVALUATORS:
            if gv.get(e) is False:
                return False, ["정체 아님: 라운드 %d %s 미승인 — 라운드를 계속하라" % (rnd, e)]
        for e in STAGNATION_EVALUATORS:
            v = gv.get(e)
            if v is not True:
                lab = ("SKIP(%s)" % v.reason) if isinstance(v, Skip) else \
                      ("기록 없음" if v is None else "미승인")
                return False, ["정체 아님: 라운드 %d %s %s" % (rnd, e, lab)]
        for e in STAGNATION_REVIEWERS:
            f = evidence.get((rnd, e))
            if not f:
                return False, ["정체 판정 불가: 라운드 %d %s verdict JSON 결속 없음 — 장부만으로는 "
                               "정체를 선언하지 않는다(round-log 가 결속을 기록한 뒤부터 판정 가능)"
                               % (rnd, e)]
            if not f.get("ok"):
                return False, ["정체 판정 불가: 라운드 %d %s verdict JSON 무효 — %s"
                               % (rnd, e, f.get("why"))]
            if f.get("verdict") != "ACCEPT":
                return False, ["정체 아님: 라운드 %d %s verdict=%s(≠ACCEPT)"
                               % (rnd, e, f.get("verdict"))]
            bad = sorted({s for s in f.get("severities") or [] if s != MINOR_SEVERITY})
            if bad:
                return False, ["정체 아님: 라운드 %d %s 이슈 severity %s — minor 만이 정체다"
                               % (rnd, e, ", ".join(bad))]
        reasons.append("라운드 %d: %s 전원 ACCEPT · 리뷰어 이슈 전부 minor"
                       % (rnd, "·".join(STAGNATION_EVALUATORS)))
    return True, reasons


def investigate_rows(rows, rnd):
    """해당 라운드의 INVESTIGATE·ESCALATE 행 — **평가자별 마지막 기록만** 본다.

    ★마지막-승은 `gate_verdicts` 의 규칙이다(codex R1 major-6): 같은 평가자가 INVESTIGATE 뒤
      ACCEPT 로 재평가했는데 과거 행이 계속 '조사 필요'를 붙들면, 이미 해소된 판정으로 라운드가
      멈추고 조작자는 끝난 조사를 다시 하라는 지시를 받는다.
    ★축약 키(codex R1 D7): 표준 평가자로 접히면 **표준 축**(`agy`→gemini 는 같은 축이다),
      접히지 않는 표기(worker 등)는 **원문 표기**를 키로 쓴다 — 미등록 이름을 한 키로 뭉치면
      다른 평가자의 조사 요구가 서로를 지운다.
    """
    latest = {}
    for r in rows:
        if r["round"] != rnd:
            continue
        latest[evaluator_std(r["evaluator"]) or ("~" + (r["evaluator"] or "").strip().lower())] = r
    out = []
    for r in latest.values():
        v = (r.get("verdict") or "").strip().lower()
        if any(v.startswith(p) for p in INVESTIGATE_PREFIXES):
            out.append(r)
    return out


def round_stop_reason(rows, evidence, max_rounds=MAX_ROUNDS, rounds=STAGNATION_ROUNDS,
                      row_damage=None):
    """라운드 종료 사유 — 순수 함수. 반환 (stop_reason, [사유줄]).

    우선순위는 정본이 열거한 순서다: accepted > stopped_budget > stopped_stagnation >
    needs_investigation > open. 합격이 가장 강하고(4자 수렴 = 기존 gate-status 계약),
    그 다음이 헌장의 하드 상한(10R)이다.
    ★`row_damage`(장부 판독 불가)가 있으면 **승인·정체 둘 다 선언하지 않는다**(codex R2
      blocking-5): 사라진 줄이 거절이면 낡은 승인이 부활하고, 그 부활은 종결(정지)과 자동
      착수를 동시에 만든다. 판정 불능은 통과가 아니다 — 라운드를 계속하는 쪽으로 접는다.
    """
    last = max((r["round"] for r in rows), default=0)
    if last <= 0:
        # ★"읽을 수 없다"는 "없다"가 아니다(독립 재유도 C-1 · 사이드카의 `history_unknown` 과
        #   같은 어휘): 판독 불가·전면 손상 장부를 '기록 없음'으로 접으면 소비자가 읽는 면
        #   (stdout)에서 **빈 장부와 구별되지 않고**, 사라진 master 반려가 조용히 없어진다.
        ld = ledger_unknown(row_damage)
        if ld:
            return "open", ["%s — 이력이 없는 것이 아니라 **확인할 수 없다**. 라운드를 계속하라"
                            "(판정 불능은 통과가 아니다)" % ld]
        return "open", ["기록된 라운드 없음 — 라운드 1부터 기록하라"]
    dmg = damage_blocks_round(rows, row_damage, last)
    gv = gate_verdicts(rows, last)
    if all(gv.get(e) is True for e in GATE_EVALUATORS) and not dmg:
        return "accepted", ["라운드 %d: 게이트 4자(%s) 전원 승인"
                            % (last, "·".join(GATE_EVALUATORS))]
    if last >= max_rounds:
        return "stopped_budget", ["%dR 상한 도달(기록 라운드 %d) — 무한 루프 금지(운영계약 §6-5)"
                                  % (max_rounds, last)]
    if dmg:
        # 손상이 이 라운드의 축을 가릴 수 있으면 승인도 정체도 선언하지 않는다(둘 다 '정지'를
        # 만든다). 조사 필요(승인 아님)는 그대로 올린다 — 그것은 라운드를 계속하라는 뜻이다.
        inv0 = investigate_rows(rows, last)
        if inv0:
            return "needs_investigation", [
                "라운드 %d: 평가자 %s 판정 %s — 조사 필요(승인 아님)"
                % (last, r["evaluator"].strip(), r["verdict"].strip()) for r in inv0]
        return "open", [dmg + " — 라운드를 계속하라(판정 불능은 통과가 아니다)"]
    stag, why = stagnation_state(rows, evidence, last, rounds, row_damage)
    if stag:
        return "stopped_stagnation", why
    inv = investigate_rows(rows, last)
    if inv:
        return "needs_investigation", [
            "라운드 %d: 평가자 %s 판정 %s — 조사 필요(승인 아님)"
            % (last, r["evaluator"].strip(), r["verdict"].strip()) for r in inv]
    return "open", why


def stagnation_block_round(events, task=None):
    """사이드카에서 **끈끈한 정체 종결** 상태를 읽는다 — 반환 (막힌 정체 라운드|None).

    ★왜 끈끈해야 하는가(codex 적대 검토 major-4): 정체로 거부된 뒤 **같은 라운드에** 행 하나를
      더 붙이면(예: master 행) 종결 계산이 흔들려 다음 라운드가 override 없이 열린다. 종결
      이후의 증거 추가는 막지 않되(그 라운드를 완결할 길은 열려 있어야 한다), **재개 권한**은
      명시 override 까지 유지한다. override 가 기록되면 그 시점부터 다시 열린다.
    ★`task` 를 주면 **그 task 의 기록만** 본다(codex 위임 검체 발견): 슬러그가 충돌하는 서로
      다른 task 는 장부·사이드카를 공유하므로, 필터가 없으면 남의 종결을 물려받아 자기 라운드가
      막힌다. 귀속이 없는 구 기록(task 키 부재)은 **호환을 위해 수용**한다 — 그 시절엔 파일이
      곧 귀속이었다.
    ★override 는 **자기가 승인받은 종결만** 푼다(codex R1 D1 반례): 재개가 보류된 사이 다른
      writer 가 새 종결을 기록하면, 뒤늦게 커밋된 override 가 **보지도 않은 종결**까지 풀 수
      있다. 그래서 `stop_round` 가 지금 막고 있는 라운드와 같을 때만 해제한다(구 기록은 키가
      없으므로 종전대로 해제 — 호환).
    """
    blocked = None
    tid = task_id(task) if task is not None else None
    for e in events:
        ev = e.get("event")
        if task is not None and not event_owned_by(e, task, tid):
            continue
        rnd = e.get("round")
        if not _is_int(rnd):        # 강제 변환 금지 — 형상 이상은 이미 손상으로 접혔다
            continue
        if ev == "stagnation_stop":
            blocked = rnd
        elif ev == "override" and blocked is not None:
            if "stop_round" not in e:
                blocked = None                # 구 기록(키 **부재**) — 종전 의미로 해제(호환)
                continue
            # ★키가 있는데 값이 정수가 아니면 **손상·손편집**이다(codex R1 검체 발견): 그것을
            #   '구 기록 호환'으로 읽으면 아무 종결이나 푸는 만능 재개가 된다. 해제하지 않는다.
            # ★강제 변환도 하지 않는다(codex R2 blocking-8): `int(2.9) == 2` 가 라운드 2 의 종결을
            #   풀었고 `Infinity` 는 **잡히지 않는 OverflowError** 였다. 저장된 타입이 그대로
            #   정수일 때만 해제한다(구 호환은 키 **부재**에만 준다).
            v = e.get("stop_round")
            if isinstance(v, int) and not isinstance(v, bool) and v == blocked:
                blocked = None
    return blocked


def cmd_round_relocate(args):
    """증거 결속의 **내구 재배치** — 같은 바이트일 때만 새 경로로 결속을 옮긴다(WP-6 R1).

    ★왜 명령이 필요한가(codex R1 major-8): `round-status --verdict-json` 은 **그 조회 한 번**의
      미리보기다. 파일을 옮긴 뒤 status 로만 재지정하면 status 는 종결을 보는데 `round-log` 는
      옛 경로를 못 찾아 override 없이 새 라운드를 연다 — **판정과 집행이 갈린다**. 재배치가
      사이드카에 남아야 두 명령이 같은 증거를 본다.
    ★sha 가 같을 때만 옮긴다 — 임의 파일로 종결을 사는 길은 열리지 않는다(재배치는 '이사'이지
      '재평가'가 아니다. 내용이 바뀌었으면 `round-log` 로 다시 기록하라).
    ★CAS(codex R1 D9): 잠금 안에서 결속을 **다시 읽어** 그 사이에 새 결속(재평가)이 오지 않았는지
      확인한다 — 확인 없이 append 하면 마지막-승 규칙 때문에 낡은 결속이 최신 재평가를 되돌린다.
    """
    std = evaluator_std(args.evaluator)
    if std not in STAGNATION_REVIEWERS:
        print("[round-relocate] 거부: 결속은 리뷰어 축(%s)에만 있다 — 평가자 %r"
              % ("·".join(STAGNATION_REVIEWERS), args.evaluator), file=sys.stderr)
        return 2
    lp = round_path(args.task)
    own = ledger_owner_mismatch(lp, args.task)
    if own:
        print("[round-relocate] 거부: %s" % own, file=sys.stderr)
        return 2
    events, damage = read_round_events(args.task, with_damage=True)
    unk = history_unknown(damage)
    if unk:
        print("[round-relocate] 주의: %s" % unk, file=sys.stderr)
    bindings, _foreign = verdict_bindings(events, args.task)
    b = bindings.get((args.round, std))
    if not b:
        print("[round-relocate] 거부: 라운드 %d %s 의 결속이 없다 — 재배치할 대상이 없다"
              "(먼저 `round-log --verdict-json` 으로 기록하라)." % (args.round, std),
              file=sys.stderr)
        return 2
    sha = str(b.get("sha256") or "").strip().lower()
    if not _SHA256_RE.match(sha):
        print("[round-relocate] 거부: 기존 결속에 유효한 sha256 이 없다 — 같은 파일인지 확인할 "
              "방법이 없다(재기록이 답이다).", file=sys.stderr)
        return 2
    # ★손상 이전 결속은 **세탁되지 않는다**(codex R2 blocking-4): 손상 줄 이전의 결속은 세대가
    #   불명이라 이미 증거가 아니다. 재배치는 '이사'일 뿐인데, 새 줄 번호를 얻는 부작용으로
    #   그 결속이 손상 뒤로 올라오면 리뷰 증거 없이 종결이 되살아난다.
    last_bad = int((damage or {}).get("last_damaged_line") or 0)
    if int(b.get("_line") or 0) <= last_bad:
        print("[round-relocate] 거부: 이 결속은 사이드카 손상 줄(%d행) **이전**이라 이미 증거가 "
              "아니다 — 재배치로는 회복되지 않는다. `round-log --verdict-json` 으로 그 "
              "(라운드,평가자)를 다시 기록하라." % last_bad, file=sys.stderr)
        return 2
    if not isinstance(b.get("row_token"), str):
        print("[round-relocate] 거부: 이 결속에는 행 식별자(row_token)가 없다(구 형식) — "
              "재배치해도 증거로 쓰이지 않는다. 다시 기록하라.", file=sys.stderr)
        return 2
    data, why = read_bytes_once(args.path)
    if data is None:
        print("[round-relocate] 거부: 새 경로를 읽을 수 없다(%s)" % why, file=sys.stderr)
        return 2
    got = sha256_bytes(data)
    if got != sha:
        print("[round-relocate] 거부: **다른 파일**이다(결속 %s… ≠ 지정 %s…). 재배치는 이사이지 "
              "재평가가 아니다 — 내용이 바뀌었으면 `round-log` 로 다시 기록하라."
              % (sha[:12], got[:12]), file=sys.stderr)
        return 2
    with _best_effort_lock(round_path(args.task)) as lk:
        if lk.blocked:
            print("[round-relocate] 거부: %s" % lock_blocked_reason(
                lk, "직렬화 없이 옮기면 최신 재평가를 덮는다."), file=sys.stderr)
            return 2
        # ★커밋 경계 **안에서** 손상·세대를 다시 본다(codex R2 blocking-4).
        now, nd = read_round_events(args.task, with_damage=True)
        cur, _f = verdict_bindings(now, args.task)
        c = cur.get((args.round, std)) or {}
        nbad = int((nd or {}).get("last_damaged_line") or 0)
        if str(c.get("sha256") or "").strip().lower() != sha or \
                c.get("row_ordinal") != b.get("row_ordinal") or \
                c.get("row_token") != b.get("row_token"):
            print("[round-relocate] 거부: 그 사이 결속이 바뀌었다(재평가 진행 중) — 최신 결속을 "
                  "덮지 않는다. 다시 확인하라.", file=sys.stderr)
            return 2
        if int(c.get("_line") or 0) <= nbad:
            print("[round-relocate] 거부: 그 사이 사이드카가 손상됐다(%d행) — 손상 이전 결속은 "
                  "증거가 아니다(재기록이 답이다)." % nbad, file=sys.stderr)
            return 2
        rec = {"event": "verdict_src", "round": args.round,
               "evaluator": _audit_text(args.evaluator), "verdict": c.get("verdict"),
               "path": os.path.abspath(args.path), "sha256": sha,
               "row_ordinal": c.get("row_ordinal"), "row_token": c.get("row_token"),
               "relocated_from": c.get("path")}
        if not append_round_event(args.task, rec, lock=False):
            print("[round-relocate] 거부: 사이드카 기록 실패 — 재배치되지 않았다(디스크·권한).",
                  file=sys.stderr)
            return 2
    print("재배치: 라운드 %d %s 결속 → %s (sha %s… 동일)"
          % (args.round, std, os.path.abspath(args.path), sha[:12]))
    return 0


# gate-status exit 계약(결정론 환원 — 소비자는 이 코드만 본다):
#   0=수렴+임무 있음(자동 착수 가) · 1=미수렴 · 2=정직한 SKIP · 4=수렴했으나 임무 미지정(정지).
# ★4를 3이 아닌 값으로 둔 이유: 3은 `next-action` 이 이미 '임무 미지정'에 쓰고 있어, 같은 숫자를
#   다른 도구가 다른 의미로 쓰면 소비자 분기가 섞인다. 4는 이 도구에서 미사용이었다.
GATE_EXIT_NO_MISSION = 4


def cmd_gate_status(args):
    p = round_path(args.task)
    if not os.path.exists(p):
        print("[gate-status] 라운드 장부 없음: %s — round-init·round-log로 기록을 쌓아라"
              % p, file=sys.stderr)
        return 1
    own = ledger_owner_mismatch(p, args.task)
    if own:      # 남의 장부에서 수렴을 읽지 않는다(codex R2 blocking-7 유입 방향)
        print("[gate-status] 미수렴: %s" % own, file=sys.stderr)
        return 1
    rows, rdamage = parse_rounds(p, with_damage=True)
    rnd = args.round or max((r["round"] for r in rows), default=0)
    if rnd <= 0:
        print("[gate-status] 기록된 라운드 없음 — 미수렴", file=sys.stderr)
        return 1
    dmg = damage_blocks_round(rows, rdamage, rnd)
    if dmg:
        # ★사라진 줄이 **거절**이면 낡은 승인이 부활해 자동 착수가 열린다(codex R2 blocking-5).
        #   판정 불능은 통과가 아니다 — 미수렴으로 접고 회복 경계를 알린다.
        print("[gate-status] 미수렴(판정 불가): %s" % dmg, file=sys.stderr)
        return 1
    verdicts = gate_verdicts(rows, rnd)
    missing = [e for e, v in verdicts.items() if v is None]
    rejected = [e for e, v in verdicts.items() if v is False]
    skipped = [e for e, v in verdicts.items() if isinstance(v, Skip)]
    print("게이트 4자 수렴 판정 — %s (라운드 %d)" % (args.task, rnd))
    for e in GATE_EVALUATORS:
        v = verdicts[e]
        if isinstance(v, Skip):  # Skip은 truthy 객체라 명시 분기(아니면 ✓로 오표기)
            print("  ⊘ %s — SKIPPED: %s" % (e, v.reason))
        elif v is True:
            print("  ✓ %s — 승인" % e)
        elif v is None:
            print("  ✗ %s — 기록 없음" % e)
        else:
            print("  ✗ %s — 미승인" % e)
    if missing or rejected:
        print("종합: 미수렴 — %s%s. 자동 착수 불가(라운드 계속 또는 오너 보고)."
              % (("누락: " + ", ".join(missing)) if missing else "",
                 ((" / " if missing else "") + "미승인: " + ", ".join(rejected))
                 if rejected else ""))
        return 1
    if skipped:  # 누락·미승인 없이 의도적 스킵만 남음 → exit 2(미승인과 구분: 스킵 수용 판단)
        print("종합: 미수렴(정직한 SKIP) — %s. 스킵 수용 여부를 판단하라(미승인·누락과 구분)."
              % ", ".join("%s(%s)" % (e, verdicts[e].reason) for e in skipped))
        return 2
    # 보조 결정론(차단 아님): SESSION_STATE가 장부 마지막 기록보다 오래됐으면 "갱신" 요건
    # 미이행 가능성 경고 — 갱신은 전환 직전 수행이 규약이므로 순서상 이후일 수 있어 경고만.
    ss = os.path.join(pack_dir(), "round", "SESSION_STATE.md")
    try:
        if os.path.getmtime(ss) < os.path.getmtime(p):
            print("[gate-status] 주의: SESSION_STATE.md가 라운드 장부보다 오래됨 — 전환 전 "
                  "갱신 요건(축1)을 이행했는지 확인하라.", file=sys.stderr)
    except OSError:
        pass
    # ★T1(2026-08-01 실사고): 축1도 임무 게이트가 선행 조건이다 — 수렴은 '이 산출물이 통과했다'는
    #   뜻이지 '지금 달려도 된다'는 뜻이 아니다. 오너 임무가 없으면 여기서도 멈추고 보고한다.
    # ★적발 (c) 수리(2026-08-01 R2): 종전엔 임무 미지정을 감지하고도 **exit 0**(=CONVERGED)을
    #   냈다. 자연어 경고는 게이트가 아니다 — 소비자는 exit code 만 본다(결정론 환원 원칙).
    #   그래서 별도 exit 코드로 분기한다:
    #     0 = 수렴 + 임무 있음 → 자동 착수 가
    #     4 = **수렴했으나 임무 미지정** → 수렴 사실만 보고하고 정지(자동 착수 금지)
    #   1(미수렴)·2(정직한 SKIP)와 구분되므로 "왜 멈췄는가"가 exit 하나로 읽힌다.
    _mrc, _mv = _mission_gate()
    if _mrc != 0:
        print("종합: 수렴했으나 **임무 미지정 — 자동 착수 금지**(exit 4). 수렴 사실만 오너에게 "
              "보고하고 지시를 기다려라(§0-C 임무 게이트).")
        print("[gate-status] 임무 게이트 미통과: %s" % _mv.get("reason"), file=sys.stderr)
        return GATE_EXIT_NO_MISSION
    print("종합: GATE CONVERGED — 4자 수렴. 커밋+SESSION_STATE 갱신 후 다음 로드맵 단계를 "
          "자동 착수하라(앵커6 축1 — denylist 해당 시에만 정지).")
    # (RSI 자율추천 ii) 종료 게이트 — slow 작업 수렴(종료) 시 '더 나은 방법' 학습 1회 추천
    # (추천만·사람 승인·directive §4). gate-status는 폴링되므로 (task,round)당 1회 마커로 스팸 차단.
    _recommend_learn_once("gate", "%s R%d 종료 — 더 나은 방법론" % (args.task, rnd),
                          "gate-%s-%d" % (re.sub(r"[^A-Za-z0-9]+", "-", args.task), rnd))
    return 0


# ── RSI 학습 자율추천의 배달 채널: feed(건별 승인 요청) → 주간 다이제스트 큐 ──
# ★오너 승인 개정(2026-09-04 전면 감사): 종전에는 라운드 종료마다
#   `cys feed push --kind learn_proposal` 로 **건별 승인 요청**을 자동 발행했다. 승인권은
#   오너뿐인데 자동 생성분이 6건(최고령 19h48m) 적체했고, 그 소음이 **실제 승인 요청**
#   (SSH 프로브 9.5h)을 덮었다. RSI_LEARNING_DIRECTIVE §7-4 의 "접점 신설 시 다이제스트가
#   기본값(승인 피로 봉쇄 불변식)"이 이미 정본이므로, 이 변경은 새 규범이 아니라 **코드가
#   그 정본을 따르게 하는 정합 수정**이다(§3 도 같은 날 함께 개정).
#   · 자동 트리거(라운드 종료·ceiling)는 **feed 를 쏘지 않는다** — 큐에만 적재한다.
#   · 사람이 실제 착수를 원할 때의 승인 요청 경로(`javis_learn propose` → feed)는 불변이다.
# ★큐 경로·레코드 모양은 javis_rsi.py 의 동명 함수와 **바이트 동형**이어야 한다 —
#   두 모듈이 같은 큐에 쓰므로, 모양이 갈리면 다이제스트가 한쪽을 못 읽는다.
#   패리티는 bin/tests/test_learn_digest_queue.py 가 기계 검증한다.
LEARN_DIGEST_QUEUE = "digest_queue.jsonl"


def learn_digest_queue_path():
    """주간 다이제스트 큐 파일 — `<팩>/round/learn/digest_queue.jsonl`(레인별 유일)."""
    return os.path.join(pack_dir(), "round", "learn", LEARN_DIGEST_QUEUE)


def digest_queue_has_key(path, key):
    """다이제스트 큐에 같은 **멱등키**가 이미 있는가 — 래치의 내구 근거(state 소실 무관).

    ★키는 큐 파일 자체에 남는다(javis_rsi 와 동형): 래치를 state.json 에만 두면 state 를
      지우거나 되돌린 순간 같은 사유가 두 번 적재된다(codex R1 major-10).
    """
    if not key:
        return False
    try:
        with open(path, "rb") as f:
            raw = f.read()
    except OSError:
        return False
    for chunk in raw.split(b"\n"):
        if not chunk.strip():
            continue
        try:
            rec = json.loads(chunk.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            continue
        if isinstance(rec, dict) and rec.get("key") == key:
            return True
    return False


def enqueue_learn_digest(reason, topic, source, key=None):
    """추천 1건을 다이제스트 큐에 적재(best-effort) — 실패는 무시한다(추천은 비핵심 부가 신호).
    반환: 적재했으면 True. feed 는 **쏘지 않는다**(위 개정 근거).
    `key` 를 주면 검사+적재를 한 잠금 안에서 하고 같은 키가 있으면 적재하지 않는다(멱등)."""
    try:
        path = learn_digest_queue_path()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        rec = {"ts": time.time(), "reason": reason, "topic": topic, "source": source,
               "status": "queued_for_weekly_digest", "key": key or ""}
        with _best_effort_lock(path) as lk:
            if lk.blocked:      # 경합 중 검사+적재는 같은 키를 두 줄 쌓는다 — 쓰지 않는다
                return False
            if key and digest_queue_has_key(path, key):
                return False
            with open(path, "a", encoding="utf-8") as f:
                f.write(json.dumps(rec, ensure_ascii=False) + "\n")
                _fsync(f)
        return True
    except Exception:
        return False


def _recommend_learn_once(reason, topic, marker_key):
    """RSI 학습 자율추천(best-effort) — marker_key당 1회 **다이제스트 큐 적재**(feed 발행 0).
    추천까지만 자율·착수는 사람 승인이라는 directive §4 계약은 그대로다 — 바뀐 것은 **배달
    채널**뿐이다(건별 feed → 주간 다이제스트 1건). 중복 마커·오류는 무시한다."""
    learn_dir = os.path.join(pack_dir(), "round", "learn")
    marker = os.path.join(learn_dir, ".rec_" + marker_key)
    if os.path.exists(marker):
        return
    try:
        os.makedirs(learn_dir, exist_ok=True)
        if enqueue_learn_digest(reason, topic, "orchestra.gate-status",
                                key="orchestra.gate:%s" % marker_key):
            open(marker, "w").close()
    except Exception:
        pass


def next_action_items(text):
    """SESSION_STATE '## 다음 액션' 섹션의 **미완 항목 전량**(순서 보존) — 순수 함수.

    지원 형식: 'N. 항목' 번호 목록 · '- [ ] 항목' 체크박스 · '- 항목' 불릿.
    제외: '(없음)' 류 빈 표시 · 완료 체크(- [x]).

    ★섹션 종료 경계 = 다음 `## ` 헤딩 **또는 예약 블록**(`<!-- CYS:RESERVED:`).
      종전엔 `## ` 만 경계여서, 팩 기본 템플릿의 예약 블록
          <!-- CYS:RESERVED:restore_pointer __CYS__RESERVED__ -->
          - 복원 포인터: (없음)
      이 **큐 항목으로 계수**됐다. 실효가 치명적이었다 — 큐가 `1. (없음)`(=갓 설치·전 작업
      완료)인 상태에서도 `extract_next_action` 이 `'복원 포인터: (없음)'` 을 반환해 **exit 0
      (=자율 착수 가)** 이 났다. 즉 **한 번도 쓰지 않은 SESSION_STATE 로도 자율주행이 시동**됐다
      (T1 2026-08-01 검증 중 실측 발견 · 아래 self-test 로 박제).
      ※ `- 복원 포인터: (없음)` 자체는 '없음' 빈-표시 패턴에 걸리지 않는다 — 접두어가 붙어 있어
        `^[(]?\\s*없음` 매칭이 성립하지 않기 때문이다. 그래서 필터가 아니라 **경계**로 고쳐야 한다.
    """
    m = re.search(r"(?m)^##\s*다음 액션[^\n]*\n(.*?)(?:\n##\s|\n<!--\s*CYS:RESERVED:|\Z)",
                  text, re.S)
    if not m:
        return []
    out = []
    for ln in m.group(1).splitlines():
        s = ln.strip()
        if not s:
            continue
        item = None
        nm = re.match(r"^\d+\.\s+(.*)$", s)
        if nm:
            item = nm.group(1).strip()
        elif s.startswith("- "):
            item = s[2:].strip()
        if item is None:
            continue
        # 번호·불릿 공통: 체크박스 완료([x])는 건너뛰고 미완([ ])은 마커를 벗긴다 —
        # "1. [x] 끝난 일"이 다음 액션으로 반환되면 완료 작업 재실행 루프가 된다(6차 R1).
        if item.lower().startswith("[x]"):
            continue
        if item.startswith("[ ]"):
            item = item[3:].strip()
        # 빈 표시: '없음' 단독 또는 괄호/구두점 부가 설명만 빈 칸이다 — "없음 처리 로직
        # 구현" 같은 실제 과제명은 빈 칸이 아니다(시작-매칭 과확장 차단, 6차 R2).
        if item and not re.match(r"^[\(（]?\s*없음\s*[\)）.。\s]*([\(（].*)?$", item):
            out.append(item)
    return out


def extract_next_action(text):
    """첫 미완 항목 또는 None(구 계약 보존 — 소비자 다수)."""
    items = next_action_items(text)
    return items[0] if items else None


def _mission_gate():
    """(exit_code, verdict) — 판정의 단일 소유자는 `javis_mission.gate()` 다(사본 금지).
    모듈이 없으면 **fail-closed**: 임무 없음으로 접는다(팩 스큐가 자율주행을 열지 않는다).

    ★R4 탐지 가능성(2026-08-02): verdict 의 `anomalies` 를 **판정과 무관하게 항상** stderr 로
      흘린다. 동일 UID 의 원장 삭제·절단·창 축소 시도는 원리적으로 차단할 수 없으므로
      (보장 범위 SOT: docs/THREAT-MODEL-mission-gate.md), 남은 무기는 흔적이 master 눈에
      **반드시 닿는 것**이다. master 가 실제로 게이트를 보는 지점이 여기(next-action·gate-status)
      이므로 `javis_mission status` 에만 찍고 끝내면 아무도 안 본다. 은폐는 규약 위반이다.
    """
    try:
        import javis_mission as _m
        rc, v = _m.gate()
    except Exception as e:
        return 2, {"have_mission": False, "mission": None,
                   "reason": "javis_mission 미적재(%s) — fail-closed" % e}
    for _a in (v.get("anomalies") or []):
        print("[mission] ★이상징후(%s): %s — 오너에게 보고하라(은폐 금지)"
              % (_a.get("code"), _a.get("detail")), file=sys.stderr)
    return rc, v


def cmd_next_action(args):
    # ★exit 계약 v2 (2026-08-01 윈도우 실사고 T1 — 임무 게이트 신설):
    #   0 = 다음 액션 있음 **그리고** 이 세션에 오너 임무 지정이 있다 → 자율 착수 가
    #   1 = 빈 큐(전 작업 완료 — 정지·오너 보고)
    #   2 = SESSION_STATE 부재(신규 시작 — 오너 지시를 기다린다)
    #   3 = 큐에 항목은 있으나 **임무 미지정** → 자율 착수 금지. "대기 중인 작업 N건이 있습니다.
    #       이어서 하시겠습니까?"로 **보고하고 멈춘다**.
    # 왜 3이 필요한가: 구 계약은 exit 0(항목 있음)만 보고 달렸다. 그런데 큐는 master 자신이 쓴
    # SESSION_STATE 다 — 산출자가 자기 산출물로 착수 권한을 발급하는 자기인가였다. 오너가 임무를
    # 주지 않은 부팅에서 **이전 세션 잔무 큐**를 집어 무한 작업에 들어간 실사고의 직접 원인이다.
    # 이전 세션 잔무는 **보고 대상**이지 자동 착수 대상이 아니다.
    p = os.path.join(pack_dir(), "round", "SESSION_STATE.md")
    try:
        text = open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        print("[next-action] SESSION_STATE 없음(신규 시작): %s — 오너 지시를 기다려라."
              % p, file=sys.stderr)
        return 2
    items = next_action_items(text)
    item = items[0] if items else None
    if item is None:
        print("[next-action] 다음 액션 큐 비어 있음 — 전 작업 완료. 자율 루프 정지·오너 보고.",
              file=sys.stderr)
        return 1
    mrc, mv = _mission_gate()
    if mrc != 0:                                  # 1=임무 없음 · 2=판독 불가(둘 다 착수 금지)
        n = len(items)
        # stdout 은 **오너에게 그대로 읽어줄 보고 문안**이다(master가 문장을 지어내지 않게).
        print("대기 중인 작업 %d건이 있습니다. 이어서 하시겠습니까? (첫 항목: %s)" % (n, item))
        print("[next-action] 임무 미지정 — 자율 착수 금지(exit 3). 사유: %s"
              % mv.get("reason"), file=sys.stderr)
        # ★적발 (b) 수리(2026-08-01 R2): 이 안내문의 유일한 독자는 **방금 차단당한 master 본인**
        #   이다. 여기에 `javis_mission.py set` 을 적어 두면 게이트가 자기 우회법을 가르치는 것이
        #   된다(그 명령은 이제 `cys feed push --wait` 오너 승인에 결박됐지만, 안내 자체를 두면
        #   "일단 쳐 보라"는 유인이 남는다). 해제 경로는 **오너 채널 하나**로만 안내한다.
        print("  이 큐는 이전 세션의 잔무다. **보고 대상이지 자동 착수 대상이 아니다.**\n"
              "  지금 할 일: 위 stdout 한 줄을 오너에게 그대로 보고하고 **멈춘다**.\n"
              "  해제는 오너가 이 세션에 임무를 말할 때만 일어난다(UserPromptSubmit 훅이 자동 기록).",
              file=sys.stderr)
        return 3
    print(item)
    return 0


def cmd_silent_failure_catalog(args):
    # exit 계약: 0=재생성 완료 또는 (--check) 정합 / 1=(--check) 드리프트(파일 부재·SILENT_FAILURES와 불일치).
    # 카탈로그는 런타임 아티팩트(pack/round/) — 재컴파일 무관, 테이블 행 변경만 cargo build(CSO).
    rendered = render_catalog()
    p = os.path.join(pack_dir(), "round", "SILENT_FAILURE_CATALOG.md")
    if getattr(args, "check", False):
        if not os.path.isfile(p):
            print("[silent-failure-catalog] 드리프트: 카탈로그 파일 없음 — 재생성 필요: %s" % p,
                  file=sys.stderr)
            return 1
        on_disk = open(p, encoding="utf-8", errors="replace").read()
        if on_disk != rendered:
            print("[silent-failure-catalog] 드리프트: 디스크 카탈로그가 SILENT_FAILURES와 불일치 — "
                  "재생성 필요: %s" % p, file=sys.stderr)
            return 1
        print("[silent-failure-catalog] 정합: %d개 항목 (SILENT_FAILURES 파생)" % len(SILENT_FAILURES))
        return 0
    os.makedirs(os.path.dirname(p), exist_ok=True)
    try:  # owned_dir = the pack; 0o666 = what open(p, "w") made
        javis_safe_io.write_atomic(p, rendered, pack_dir(), mode=0o666)
    except javis_safe_io.Refused as e:  # refused (Windows: always): exit 1 as an unwritable catalog did, no traceback
        print("[silent-failure-catalog] not written (%s)" % e, file=sys.stderr)
        return 1
    print("[silent-failure-catalog] 재생성: %s (%d개 항목)" % (p, len(SILENT_FAILURES)))
    return 0


def cmd_channel_health(args):
    """AGENTREACH OPP-02 — 콘텐츠 채널 per-channel 헬스(노드 헬스 check 의 짝).
    javis_channels.py 를 subprocess 호출(사람판=silence-first·기계판=--json). check 가
    부트 노드(cso/worker/agy/codex) 생존을, channel-health 가 콘텐츠 채널 도달성을 본다."""
    tool = os.path.join(pack_dir(), "bin", "javis_channels.py")
    if not os.path.isfile(tool):
        print("[channel-health] javis_channels.py 부재 — `cys init-pack`", file=sys.stderr)
        return 2
    chans = list(getattr(args, "channels", []) or [])
    flag = "--json" if getattr(args, "json", False) else "--silence-first"
    r = subprocess.run([sys.executable, tool, flag] + chans)
    return r.returncode


# ── guard-master-claim: misrouted-master 부트 가드 (Fix 2'·결정론·이중방어) ──
# 공유 데몬에 2번째 master를 선언하는 잔여 경로(수동 claim-role·명령팔레트)에 대한 이중방어.
# 데몬 내부의 privileged-role 점유 차단(cysd handlers.rs)이 1차 방어, 이 명령이 2차(부트 전 선검사).
def _surface_id_env():
    """내 surface id 문자열 반환(없으면 None). cys::env_compat 우선순위(AITERM_*→JAVIS_*→CYS_*)와 정합 —
    AITERM_SURFACE_ID를 먼저 보되, cysd가 실제 주입하는 CYS_SURFACE_ID(src/lib.rs ENV_SURFACE_ID)도 인식한다.
    셋 다 미설정(외부 셸 세션)이면 None → 호출부가 PASS(부팅 차단 회귀 방지·gemini D2)."""
    for k in ("AITERM_SURFACE_ID", "JAVIS_SURFACE_ID", "CYS_SURFACE_ID"):
        v = os.environ.get(k, "").strip()
        if v:
            return v
    return None


def _parse_ref(s):
    """'surface:31' 또는 '31' → 31(int). 파싱불가 → None."""
    s = (s or "").strip()
    if s.startswith("surface:"):
        s = s[len("surface:"):]
    try:
        return int(s)
    except (TypeError, ValueError):
        return None


def _cys_list_masters():
    """현재 데몬(상속 CYS_SOCKET)의 live(미exited) role=master surface id 리스트. cys list 실패 시 None.
    cys list 라인 형식: '{surface_ref}\\trole={role}\\tpid={pid}\\texited={bool}\\t{title}\\t{cwd}'."""
    cys = shutil.which("cys")
    if not cys:
        return None
    try:
        r = subprocess.run([cys, "list"], capture_output=True, timeout=10)
    except Exception:
        return None
    if r.returncode != 0:
        return None
    masters = []
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        f = line.split("\t")
        if len(f) < 4:
            continue
        role = f[1][5:] if f[1].startswith("role=") else ""
        exited = f[3].strip().endswith("true")
        if role == "master" and not exited:
            sid = _parse_ref(f[0])
            if sid is not None:
                masters.append(sid)
    return masters


def guard_master_verdict(my_env, masters):
    """순수 판정(cys 의존 없음·self-test 핀). 반환 (code, kind).
    my_env=내 surface id 문자열(None=미설정) · masters=live master id 리스트(None=cys list 실패).
    ★결정론·false-block 회귀 금지(gemini D2): 미설정/파싱불가/조회실패는 전부 PASS(0). 오직 '내 id가
    유효하고 다른 유효 master가 존재'할 때만 MISROUTED(9)."""
    if my_env is None:
        return 0, "unset"
    my_id = _parse_ref(my_env)
    if my_id is None:
        return 0, "unparsed"        # set-but-malformed → 보수적 PASS(false-block 금지)
    if masters is None:
        return 0, "list_fail"       # 결정론 신호 부재 → 보수적 PASS
    if [m for m in masters if m != my_id]:
        return 9, "misrouted"
    return (0, "idempotent") if my_id in masters else (0, "no_master")


def cmd_guard_master_claim(args):
    """claim-role master 직전 결정론 선검사. AITERM/CYS_SURFACE_ID 미설정(외부 셸)→PASS(0).
    설정 시 내 surface 와 다른 live master 보유자가 있으면 MISROUTED_MASTER + exit 9.
    보유자=나(멱등)·master 부재→PASS(0)."""
    my_env = _surface_id_env()
    masters = _cys_list_masters() if (my_env is not None and _parse_ref(my_env) is not None) else None
    code, kind = guard_master_verdict(my_env, masters)
    if kind == "unset":
        print("[guard-master-claim] surface id env 미설정(외부 셸 세션) — PASS(부팅 차단 회귀 방지)")
    elif kind == "unparsed":
        print("[guard-master-claim] surface id env 파싱불가(%r) — PASS(false-block 회귀 방지)" % my_env)
    elif kind == "list_fail":
        print("[guard-master-claim] cys list 미수집(데몬 미응답?) — PASS(부팅 차단 회귀 방지)")
    elif kind == "misrouted":
        my_id = _parse_ref(my_env)
        holder = next(m for m in masters if m != my_id)
        print("MISROUTED_MASTER: 이 surface(surface:%d)는 이미 master(surface:%d)가 있는 공유 데몬에 떴습니다. "
              "2번째 master 선언 금지 — 격리된(전용 데몬) master 워크스페이스로 옮겨 다시 선언하세요." % (my_id, holder))
    elif kind == "idempotent":
        print("[guard-master-claim] 내가 이미 master 보유자(surface:%d) — 멱등 PASS" % _parse_ref(my_env))
    else:  # no_master
        print("[guard-master-claim] live master 부재 — claim 허용(PASS)")
    return code


def cmd_self_test(args):
    """순수 로직 자기검증 (cys 의존 없음) — preflight C19가 호출. assert 실패는 exit 1."""
    try:
        assert REQUIRED_ROLES == ["cso", "worker", "reviewer-gemini", "reviewer-codex"], \
            "4종 의무 노드 목록이 변형됐다"
        assert MAX_ROUNDS == 10, "라운드 상한은 10이어야 한다(앵커4 5-8)"
        # round_path 경로 탈출 방지: 악성 task가 round 디렉터리 밖으로 못 나간다(실효 검증).
        rnd_dir = os.path.realpath(os.path.join(pack_dir(), "round"))
        for evil in ("../../etc/passwd", "a/b ../x:일", "..\\..\\win", "/abs/x"):
            ep = os.path.realpath(os.path.dirname(round_path(evil)))
            assert ep == rnd_dir, "round_path 경로 탈출: %s → %s" % (evil, ep)
            assert os.sep not in os.path.basename(round_path(evil)).replace(
                "ORCHESTRATION-", "").replace(".md", "").replace("_", ""), "basename 분리자 잔존"
        # review-prompt 생성: 제약·형식이 항상 포함된다(폴백 포함)
        class _A:
            task, scope, reviewer, round = "T", "S", None, 2
        import io
        import contextlib
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            cmd_review_prompt(_A())
        out = buf.getvalue()
        # ★전환 게이트 §9-7-2: 고정 향상률 리터럴의 "존재 필수" 검사를 새 기준으로 교체.
        for must in ("Strict constraints", "wandering into unrelated", "[problems]", "Reply:",
                     "zero items below the locked pass criteria"):
            assert must in out, "review-prompt에 '%s' 누락" % must
        # ★A8: verdict 파일 정본화 — 저장 지시·경로·파일 실재 성공기준이 항상 주입된다.
        for must in ("Verdict file (required", "REVIEWER_VERDICT_CONTRACT", "Empty skeleton", "Completion criterion (file exists)",
                     "round/_reviews/"):
            assert must in out, "review-prompt에 A8 '%s' 누락" % must
        assert verdict_json_path("T", 2, "reviewer1") in out, "A8 저장 경로 불일치"
        # 경로 탈출 0(phase_index_path 와 같은 슬러그 규칙) — 판정 축은 **분리자 잔존 0** 과
        # **_reviews 이탈 0** 이다. `..` 이 파일명 *글자*로 남는 것(`.._.._etc_passwd-r1-…`)은
        # 탈출이 아니다 — 접미(`-rN-<ev>.json`) 때문에 그 이름이 `.`/`..` 자체가 될 수 없다.
        _rev_dir = os.path.join(pack_dir(), "round", "_reviews")
        for _evil in ("../../etc/passwd", "a/b", "..", "T\x00"):
            _vp_e = verdict_json_path(_evil, 1, "codex")
            _bn = os.path.basename(_vp_e)
            assert "/" not in _bn and "\\" not in _bn, \
                "verdict_json_path basename 분리자 잔존: %s" % _bn
            assert _bn not in (".", ".."), "basename 이 디렉터리 참조가 됐다: %s" % _bn
            assert os.path.normpath(_vp_e).startswith(os.path.normpath(_rev_dir) + os.sep), \
                "verdict_json_path 가 _reviews 밖으로 나갔다: %s" % _vp_e
        # T1(attention-p0) 밀폐 검증: 기각 재주입·불변식 — env 격리·복원(preflight C19 호출 안전)
        import tempfile as _tf
        _prev_root = os.environ.get("JAVIS_ROOT")
        try:
            with _tf.TemporaryDirectory() as _td:
                os.environ["JAVIS_ROOT"] = _td
                # (a) 소스 부재 = 주입 0 (회귀 0)
                _b0 = io.StringIO()
                with contextlib.redirect_stdout(_b0):
                    cmd_review_prompt(_A())
                _o0 = _b0.getvalue()
                assert "기각" not in _o0 and "불변식" not in _o0, "소스 부재인데 주입 발생(회귀)"
                # (b) 양형식 fixture → 수확·면역 판정·커버리지
                _hd = os.path.join(_td, "_round", "handoffs")
                os.makedirs(_hd)
                open(os.path.join(_hd, "a-gate.md"), "w", encoding="utf-8").write(
                    "# a-gate (2026-07-13 · master)\n## Rejected\n대안X | 이유Y\n## Files\n없음\n")
                open(os.path.join(_hd, "b-done.md"), "w", encoding="utf-8").write(
                    "# b-done (2026-07-13 · 워커)\n**Rejected**: 대안Z 기각.\n")
                _k, _c = harvest_rejected(_hd)
                assert _c["files"] == 2 and _c["with_rejected"] == 2, "양형식 수확 실패: %s" % _c
                _imm = {i["src"]: i["immune"] for i in _k}
                assert _imm.get("a-gate") is True and _imm.get("b-done") is False, \
                    "면역 판정 오류(A1): %s" % _imm
                # (c) 주입문·역할 차등(A2)
                _b1 = io.StringIO()
                with contextlib.redirect_stdout(_b1):
                    cmd_review_prompt(_A())
                assert "Already rejected points" in _b1.getvalue() and "coverage" in _b1.getvalue(), \
                    "reviewer1 주입 누락"

                class _A2(_A):
                    reviewer_role = "reviewer2"
                _b2 = io.StringIO()
                with contextlib.redirect_stdout(_b2):
                    cmd_review_prompt(_A2())
                assert "audit material" in _b2.getvalue(), "reviewer2 차등 주입 누락"
                # (d) 불변식 로드·주입 + 부재 시 None
                assert load_invariants(os.path.join(_td, "없음.md")) is None
                open(os.path.join(_td, "_round", "INVARIANTS.md"), "w", encoding="utf-8").write(
                    "# 불변식\n- 이 파일은 런타임에 불변이다.\n")
                _b3 = io.StringIO()
                with contextlib.redirect_stdout(_b3):
                    cmd_review_prompt(_A())
                assert "Project invariants" in _b3.getvalue(), "불변식 주입 누락"
        finally:
            if _prev_root is None:
                os.environ.pop("JAVIS_ROOT", None)
            else:
                os.environ["JAVIS_ROOT"] = _prev_root
        # live_roles 파싱
        lr = live_roles({"surfaces": [
            {"role": "cso", "agent_alive": True},
            {"role": "worker", "agent_alive": False},
        ]})
        assert lr == {"cso": True}, "live_roles 파싱 오류"
        # round-log 표 셀 새니타이즈: 파이프·개행이 제거된다
        assert _cell("a|b\nc") == "a/b c", "_cell 새니타이즈 오류"
        # task-prompt 티켓(밀폐 — rules 명시 주입, 설치본 디렉티브 상태와 무관):
        # 절대 강조 4규칙·게이트·todo·보고 채널이 항상 포함된다. todo 는 두 형식이다(0.14.56 #6 · CEO ruling
        # ebe80812 §1): `--surface` 없음 = 0.14.55 발부자 절대경로(WORKER_TODO.md · 아래 S14 블록이 핀한다) ·
        # `--surface` = 수신 좌석 `cys todo-path`(그 아래 #6 블록이 핀한다).
        ticket = build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES)
        for must in ("Four absolute-emphasis rules", "품질 절대우선", "할루시네이션 방지",
                     "hallucination-guard", "grill-me", "요약·압축 절대 금지", "게이트",
                     "Success criteria", "WORKER_TODO.md", "Reporting channel",
                     "--queued", "Completion evidence (E1 evidence-artifact gate", "--evidence-artifact",
                     "Done evidence gate (P3)"):
            assert must in ticket, "task-prompt 티켓에 '%s' 누락" % must
        # P3 필수 probe 블록: probes 미지정이면 부재(하위호환·E1 블록은 그대로), 지정 시 목록·actprobe 명령
        assert "Required probe" not in ticket, "probes 미지정인데 필수 probe 블록 존재(하위호환 위반)"
        tp_probe = build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES,
                                     probes=["submit", "artifact"])
        assert "Required probe" in tp_probe and "submit, artifact" in tp_probe \
            and "javis_actprobe.py" in tp_probe, "probes 지정인데 필수 probe 블록 누락"
        # ★--task 동반(R1 major-a) + relaxed 경고(무-task 영수증 거부 회귀 배선)
        assert "--task <task-id>" in tp_probe, "probe 예시에 '--task <task-id>' 동반 누락(무-task 영수증 거부 회귀)"
        assert "relaxed probe" in tp_probe, "relaxed probe --task 경고 누락"
        # E1·P3 공존: probes 지정 시에도 E1 블록이 함께 존재(둘 다 명시)
        assert "Completion evidence (E1 evidence-artifact gate" in tp_probe and "Done evidence gate (P3)" in tp_probe, \
            "E1·P3 evidence 게이트 공존 실패"
        # ★#10(PREP #10) --task-id: 지정 시 플레이스홀더가 실 id 로 확정되고, 미지정 시 종전
        #   문안이 **byte-동일**로 남는다(하위호환). 두 방향을 함께 못박는다 — 한쪽만 보면
        #   "항상 치환" 또는 "항상 플레이스홀더" 구현이 만점을 받는다.
        _tk_noid = build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES,
                                     probes=["submit"])
        _tk_id = build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES,
                                   probes=["submit"], task_id="t-abc.1")
        assert "set-status <id> done" in _tk_noid and "<task-id>" in _tk_noid, \
            "task_id 미지정인데 플레이스홀더가 사라졌다(하위호환 위반)"
        assert "set-status t-abc.1 done" in _tk_id, "task_id 지정인데 E1 set-status 가 미치환"
        assert "_round/evidence/t-abc.1/" in _tk_id, "task_id 지정인데 증거 경로가 미치환"
        assert "--task t-abc.1" in _tk_id, "task_id 지정인데 probe --task 가 미치환"
        assert "<id>" not in _tk_id and "<task-id>" not in _tk_id, \
            "task_id 지정인데 플레이스홀더가 잔존(워커가 치환을 잊으면 done 게이트가 거부한다)"
        assert build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES) == \
            build_task_ticket("T", "S", "C", "worker", rules=FALLBACK_RULES, task_id=None), \
            "task_id=None 이 기본값과 다른 티켓을 만든다(byte-동일 계약 위반)"
        # 폴백 단독으로도 4규칙 마커 전부를 갖는다(디렉티브 부재 환경의 최후 방어선)
        fb = "\n".join(FALLBACK_RULES)
        for mark in RULE_MARKERS:
            assert mark in fb, "FALLBACK_RULES에 마커 '%s' 누락" % mark
        # --success 생략 시 성공 기준 라인이 사라진다(빈 값 주입 금지)
        assert "Success criteria" not in build_task_ticket("T", "S", None, "worker",
                                                  rules=FALLBACK_RULES), \
            "success 미지정인데 성공 기준 라인 존재"
        # todo 파일명은 역할명 대문자 변환(reviewer-gemini → REVIEWER_GEMINI_TODO.md)
        assert "REVIEWER_GEMINI_TODO.md" in build_task_ticket(
            "T", "S", None, "reviewer-gemini", rules=FALLBACK_RULES), "todo 파일명 역할 변환 오류"
        # ★todo 선언 v1(설계 §4-1) — 티켓이 문법 위반 선언을 배포하면 파서가 전건 미선언으로
        # 버려 배선 자체가 무의미해진다. 문법을 여기서 기계로 못박는다(손기재 오류 원천 차단).
        decl, why = todo_decl_line("reviewer-gemini", "유령 todo 결함 수정 (ghost fix)")
        assert decl is not None, "선언 생성 실패: %s" % why
        m_decl = re.fullmatch(r"<!-- javis:todo (v\d+) (.+) -->", decl)
        assert m_decl and m_decl.group(1) == "v1", "선언 접두·버전 토큰 형식 오류: %r" % decl
        toks = dict(t.split("=", 1) for t in m_decl.group(2).split())
        for k in ("owner", "scope", "status"):                      # G5 필수 키 3종
            assert k in toks, "선언 필수 키 '%s' 누락: %r" % (k, decl)
        for k, v in toks.items():                                   # G4 키·값 문법
            assert re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", k), "선언 키 문법 위반: %r" % k
            assert re.fullmatch(r"[A-Za-z0-9._:-]+", v), "선언 값 문법 위반: %s=%r" % (k, v)
        assert toks["owner"] == "reviewer-gemini" and toks["status"] == "active", decl
        assert re.fullmatch(r"\d{4}-\d{2}-\d{2}", toks.get("since", "")), "since 날짜 형식 오류: %r" % decl
        # lane은 한글·공백을 지운 슬러그(G4 위반 방지) — 남는 게 없으면 키 자체를 생략한다
        assert toks.get("lane") == "todo-ghost-fix", "lane 슬러그 정규화 오류: %r" % decl
        assert "lane=" not in todo_decl_line("worker", "유령 결함")[0], \
            "슬러그가 빈 lane을 빈 값으로 배출(선언 전체 무효화 위험)"
        # ★W14 S14 — 정체성 값은 **접지 않는다**. 팩 이름이 G4 밖이면 그럴듯한 폴백을
        # 만들지 말고 시끄럽게 실패해야 한다(스탬프 도구와 같은 정책으로 수렴).
        bad_line, bad_why = todo_decl_line("worker", "t", scope="자비스")
        assert bad_line is None and bad_why, "G4 밖 scope를 조용히 접어 배포했다"
        assert todo_decl_line("워커", "t", scope="pack")[0] is None, "G4 밖 owner를 접어 배포했다"
        # 경로와 scope는 **같은 바인딩**에서 나온다 — 티켓의 todo 경로는 발부 시점 절대경로다.
        _pk_root, _pk_scope = _pack_identity()
        _tk = build_task_ticket("T", "S", None, "worker", rules=FALLBACK_RULES)
        assert os.path.join(_pk_root, "round", "WORKER_TODO.md") in _tk, \
            "티켓 todo 경로가 발부 시점 절대경로가 아니다(늦은 전개 = scope 이원 바인딩)"
        assert "scope=%s" % _pk_scope in _tk, "티켓 선언 scope가 발부 시점 팩과 다르다"
        assert "${CYS_PACK_DIR" not in _tk.split("todo 영속:")[1].split("\n")[0], \
            "todo 경로가 여전히 워커 셸에서 늦게 전개된다(S14 재발)"
        # 티켓 동봉 확인은 날짜 리터럴을 비교하지 않는다(자정 경계에서 since가 갈리는 위조 flake 방지)
        assert "<!-- javis:todo v1 owner=worker scope=" in build_task_ticket(
            "T", "S", None, "worker", rules=FALLBACK_RULES), "티켓에 todo 선언 한 줄 누락"
        # ★0.14.56 #6 `--surface` 형식(W14 S14 의 더 강한 형태) — 발부자는 todo 파일·선언을 티켓에 싣지 않는다.
        #   경로와 선언 scope 는 수신 좌석의 한 생산자(`cys todo-path`·`--emit-decl`)가 함께 만든다.
        _mains = []
        for _role in ("worker", "worker-2", "reviewer-gemini", "worker-fresh-1"):
            _tk = build_task_ticket("T", "S", None, _role, rules=FALLBACK_RULES,
                                    recipient={"surface": 7, "role": _role})
            _tl = _tk.splitlines()
            _s = [k for k, ln in enumerate(_tl) if ln.startswith("todo 영속:")]
            _e = [k for k, ln in enumerate(_tl) if ln.startswith("Reporting channel:")]
            assert len(_s) == 1 and len(_e) == 1 and _e[0] > _s[0], "todo 블록 경계 오류(%s)" % _role
            _blk = "\n".join(_tl[_s[0]:_e[0]])
            _main = "\n".join(ln for ln in _tl[_s[0]:_e[0]] if not ln.startswith("todo 우회"))
            assert "`cys todo-path`" in _main and "cys todo-path --emit-decl" in _main, \
                "todo 블록이 수신 좌석 생산자를 지시하지 않는다(%s)" % _role
            assert "_TODO.md" not in _blk and "${CYS_PACK_DIR" not in _blk, \
                "발부자가 todo 파일을 이름 붙였다(%s · 0.14.56 #6-a 회귀)" % _role
            assert "<!-- javis:todo" not in _tk and "scope=" not in _tk, \
                "발부자 선언이 티켓에 남았다(%s)" % _role
            assert os.path.abspath(pack_dir()) not in _main, "발부자 팩 경로가 todo 두 줄에 새었다(%s)" % _role
            assert "CYS_SURFACE_ID 없음" in _blk and ("cys todo-path --role %s --emit-decl" % _role) in _blk, \
                "우회 줄이 거부의 이름·읽기 전용 우회를 싣지 않는다(%s)" % _role
            assert "첫 체크박스보다 위" in _main and "status=retired" in _main, "위치·은퇴 계약 누락(%s)" % _role
            _mains.append(_main)
        assert len(set(_mains)) == 1, "todo 두 줄이 수신자 역할에 따라 달라졌다(발부자가 파일을 고른다)"
        _unk = build_task_ticket("T", "S", None, "worker", rules=FALLBACK_RULES,
                                 recipient={"surface": 7, "role": None, "why": "self-test"})
        assert "역할을 읽지 못했다" in _unk and "master 에 보고" in _unk and "todo-path --role" not in _unk \
            and os.path.abspath(pack_dir()) not in _unk, "역할 미상 우회 줄이 이름 붙은 거부가 아니다(추측 금지)"
        # ★0.14.56 #6-b — liveness_note 는 머리 둘째 줄에만 실리고, 없으면 byte-동일
        _ln = build_task_ticket("T", "S", None, "worker", rules=FALLBACK_RULES,
                                liveness_note="liveness UNVERIFIED (recipient not on this daemon)")
        assert _ln.splitlines()[1] == "⚠ liveness UNVERIFIED (recipient not on this daemon)", \
            "UNVERIFIED 줄이 티켓 머리에 없다"
        assert build_task_ticket("T", "S", None, "worker", rules=FALLBACK_RULES, liveness_note=None) == \
            build_task_ticket("T", "S", None, "worker", rules=FALLBACK_RULES), "liveness_note=None 이 byte-동일이 아니다"
        # 추출기(순수 함수) 배터리 — 합성 디렉티브 텍스트로 밀폐 검증:
        synth = ("# W\n\n## 7. ★절대 강조 4규칙 — x\n머리말.\n"
                 + "\n".join(FALLBACK_RULES) + "\n\n## 8. 다음\n- 무관\n")
        got = extract_rules_from_text(synth)
        assert got and len(got) == len(FALLBACK_RULES), "추출 개수 불일치(머리말 혼입?)"
        # (a) 절 번호가 3이 아니어도 추출된다(번호 하드코딩 금지)
        # (b) 멀티라인 wrap: 불릿을 두 줄로 쪼개도 연속줄 합류로 마커가 보존된다
        wrapped = synth.replace("몽상·망상을 촉진하는 말 절대 금지.",
                                "\n  몽상·망상을 촉진하는 말 절대 금지.")
        gw = extract_rules_from_text(wrapped)
        assert gw and "몽상" in "\n".join(gw), "연속줄 합류 실패 — wrap 잘림"
        # (c) 약화된 디렉티브(마커 소실)는 추출 거부 → 폴백 강등(전파 차단)
        assert extract_rules_from_text(synth.replace("Garbage-in", "")) is None, \
            "약화 디렉티브가 추출을 통과(전파 위험)"
        # (d) 섹션 부재 → None
        assert extract_rules_from_text("# 없음\n## 1. 다른 절\n- x\n") is None, \
            "무관 텍스트에서 추출 오탐"
        # 자율주행(앵커6) — gate_verdicts 순수 배터리: 4자 수렴/누락/미승인/재평가 우선
        rows = [{"round": 1, "evaluator": "gemini", "score": "9", "verdict": "PASS 95"},
                {"round": 1, "evaluator": "codex-r1", "score": "9", "verdict": "수렴"},
                {"round": 1, "evaluator": "master", "score": "-", "verdict": "approve"},
                {"round": 1, "evaluator": "machine:cargo", "score": "159", "verdict": "green"}]
        assert all(gate_verdicts(rows, 1).values()), "4자 전원 승인인데 미수렴 판정"
        assert gate_verdicts(rows[:3], 1)["machine"] is None, "machine 누락 미검출"
        rows2 = rows + [{"round": 1, "evaluator": "codex", "score": "5", "verdict": "반려"}]
        assert gate_verdicts(rows2, 1)["codex"] is False, "재평가(마지막 기록 우선) 미반영"
        assert gate_verdicts(rows, 2) == {e: None for e in GATE_EVALUATORS}, \
            "다른 라운드 기록이 새 라운드에 새는 오염"
        # ★3-state 게이트(D5): SKIP을 None(누락)·False(미승인)·True(승인)와 구분
        assert skip_reason("SKIPPED: 호스트 오프라인") == "호스트 오프라인", "skip 사유 추출 실패"
        assert skip_reason("스킵: 사유") == "사유" and skip_reason("건너뜀: x") == "x", "한국어 skip 미인식"
        assert skip_reason("SKIPPED:") is None, "빈 사유 skip 인정(fail-closed 위반)"
        assert skip_reason("수렴") is None and skip_reason("반려") is None, "비-skip을 skip으로 오인"
        rows_sk = rows[:3] + [{"round": 1, "evaluator": "machine", "score": "-",
                               "verdict": "SKIPPED: 머신 평가 호스트 다운"}]
        gv = gate_verdicts(rows_sk, 1)
        assert isinstance(gv["machine"], Skip), "SKIP이 Skip으로 안 잡힘(verdict_approved에 먼저 삼켜짐)"
        assert gv["machine"] is not False and gv["machine"] is not None, "SKIP이 False/None과 혼동"
        assert gv["machine"].reason == "머신 평가 호스트 다운", "Skip 사유 보존 실패"
        # 사유에 'failed'가 있어도 SKIP은 미승인이 아니다(가로채기가 verdict_approved보다 먼저)
        assert isinstance(gate_verdicts(rows[:3] + [{"round": 1, "evaluator": "machine",
               "score": "-", "verdict": "SKIPPED: cargo build failed host"}], 1)["machine"], Skip), \
            "사유에 fail 포함 시 SKIP이 미승인으로 오분류"
        # ★부정 verdict 차단(6차 R1 HIGH-1): 한국어 부정 접미·영문 부정이 승인으로 새면
        # 가짜 GATE CONVERGED로 자율 전진한다 — 전부 False여야 한다.
        for neg in ("수렴 실패", "수렴 미달", "승인 불가", "승인 보류", "승인 거부",
                    "ok지만 반려", "pass 불가", "green 아님", "approve 거부", "PASS fail",
                    "ok — not yet", "미승인"):
            assert verdict_approved(neg) is False, "부정 verdict '%s'가 승인 오판" % neg
        for pos in ("PASS 95점", "수렴", "approve", "green", "승인."):
            assert verdict_approved(pos) is True, "정상 승인 '%s'가 거부 오판" % pos
        # ★평가자 구분자 강제(6차 R1 LOW-7): 가짜 접두는 무시, 구분자 변형은 인정
        assert evaluator_std("masterful-bot") is None, "'masterful' 오탐"
        assert evaluator_std("machinelearning") is None, "'machinelearning' 오탐"
        assert evaluator_std("machine:pytest") == "machine" and \
            evaluator_std("codex-r1") == "codex" and evaluator_std("gemini") == "gemini", \
            "정상 평가자 변형 매칭 실패"
        # 표기 이주 별칭: agy(Antigravity CLI) 기록도 표준 gemini로 — 'agycorp' 류는 거부
        assert evaluator_std("agy") == "gemini" and evaluator_std("agy:r2") == "gemini", \
            "agy 별칭 매핑 실패"
        assert evaluator_std("agycorp") is None, "'agycorp' 오탐"
        # ★WP-6 종료 사유(stop_reason) 순수 배터리 — 정본 §4 WP-6 의 5값과 판정 규칙을 박제한다.
        assert STOP_REASONS == ("accepted", "stopped_budget", "stopped_stagnation",
                                "needs_investigation", "open"), "stop_reason enum 변형"
        assert ROUND_LOG_EXIT_STAGNATION == 3, "round-log 정체 거부 exit 코드는 3(미사용 값)이다"
        # ── R2: 기록 불확정 · 행 증거 식별자 · 엄격 정수 · 신원 · 손상 회복 경계 ──────────
        assert ROUND_LOG_EXIT_UNKNOWN == 5 and ROUND_LOG_EXIT_UNKNOWN not in (0, 1, 2, 3), \
            "불확정 exit 코드는 기존 계약값과 겹치면 안 된다(2=기록없음·1=기록됨)"
        assert row_evidence_token("a" * 64) == "vj:" + "a" * 32 and ROW_TOKEN_HEX == 32, \
            "행 증거 식별자 형식 변형(짝맞춤 식별자 · 검증은 완전 sha256 이 한다)"
        for _bad in (2.9, True, False, "2", None, float("inf")):
            assert not _is_int(_bad), "엄격 정수 판정 실패: %r" % (_bad,)
        assert _is_int(2) and _is_int(0), "정수를 정수가 아니라고 했다"
        # `_audit_text` 는 신원 함수가 아니다 — 슬러그·새니타이즈로 겹치는 표기가 서로 다른 신원.
        assert _audit_text("a/b") == _audit_text("a|b"), "전제 붕괴(새니타이즈가 두 표기를 접는다)"
        assert task_id("a/b") != task_id("a|b") != task_id("a_b"), "task 신원이 표기로 접힌다"
        assert len(task_id("x")) == 64, "task 신원은 sha256 hex"
        _ev = [{"event": "stagnation_stop", "round": 2, "task_id": task_id("T")},
               {"event": "override", "round": 9, "stop_round": 2.9, "task_id": task_id("T")}]
        assert stagnation_block_round(_ev, "T") == 2, "2.9 가 라운드 2 의 종결을 풀었다(강제 변환)"
        _ev2 = list(_ev[:1]) + [{"event": "override", "round": 9, "stop_round": 2,
                                 "task_id": task_id("T")}]
        assert stagnation_block_round(_ev2, "T") is None, "정상 override 가 해제하지 못한다"
        _ev3 = list(_ev[:1]) + [{"event": "override", "round": 9, "stop_round": 2,
                                 "task_id": task_id("U")}]
        assert stagnation_block_round(_ev3, "T") == 2, "남의 task override 가 종결을 풀었다"
        assert _row_candidate("! 2 | machine | - | FAIL |") and \
            not _row_candidate("> [override] 재개 사유") and \
            not _row_candidate("| 라운드 | 평가자 | 기록값 | 판정 |") and \
            not _row_candidate("|---|---|---|---|"), "행 손상 후보 판정 오류"
        _rows_d = [{"round": 1, "evaluator": "machine", "verdict": "PASS", "score": "-",
                    "_line": 10}]
        assert damage_blocks_round(_rows_d, {"lines": [12]}, 1), "손상 뒤 재기록 없이 판정했다"
        # ★재핀(독립 재유도 X-3 · R2 재수리): **행이 하나도 없는 축**은 회복 경계를 넘을 수
        #   없다(경계를 넘는 유일한 수단이 '손상 뒤의 행'인데 그 축엔 행이 없다). 손상의 위치는
        #   따지지 않는다 — 종전 수리(`worst < min(known)` = 이력의 머리)는 손상 줄 **앞에**
        #   살아남은 행이 하나만 있어도 깨졌고(R0 승자 기록·같은 축의 재기록), 사라진 master
        #   BLOCK 위에서 `stopped_stagnation`(종결·정지)이 그대로 선언됐다.
        assert damage_blocks_round(_rows_d, {"lines": [5]}, 1), \
            "손상보다 **뒤의** 행이 없는 축(사라졌을 수 있다)을 통과시켰다"
        _rows_x3 = [{"round": 0, "evaluator": "master", "verdict": "approve", "score": "-",
                     "_line": 5}] + \
                   [{"round": 1, "evaluator": _e, "verdict": _v, "score": "-", "_line": 8 + _i}
                    for _i, (_e, _v) in enumerate((("gemini", "ACCEPT"), ("codex", "ACCEPT"),
                                                   ("machine", "PASS")))]
        assert damage_blocks_round(_rows_x3, {"lines": [6]}, 1), \
            "손상 줄 **앞의** 살아남은 행 하나가 사라진 master 축을 면제시켰다(X-3 재발)"
        _rows_x3b = [{"round": 1, "evaluator": "gemini", "verdict": "ACCEPT", "score": "-",
                      "_line": 5}] + _rows_x3[1:]
        assert damage_blocks_round(_rows_x3b, {"lines": [6]}, 1), \
            "같은 축의 재기록 이력이 사라진 master 축을 면제시켰다(X-3 재발 · 변형)"
        _rows_h = [{"round": 1, "evaluator": _e, "verdict": _v, "score": "-", "_line": 8 + _i}
                   for _i, (_e, _v) in enumerate((("gemini", "ACCEPT"), ("codex", "ACCEPT"),
                                                  ("master", "approve"), ("machine", "PASS")))]
        assert damage_blocks_round(_rows_h, {"lines": [5]}, 1) is None, \
            "손상이 **네 축 전부**의 최신 행보다 앞인데 판정을 막았다(회복 경계 없음)"
        assert damage_blocks_round(_rows_h, {"lines": [12]}, 1), \
            "손상 뒤 재기록이 없는데 판정했다(회복 경계 역방향)"
        assert damage_blocks_round(_rows_d, {"unreadable": "x"}, 1), "판독 불가를 통과시켰다"
        assert history_unknown({"unreadable": "boom"}) and \
            history_unknown({"damaged": 1, "last_damaged_line": 3}) and \
            history_unknown({"damaged": 0}) is None, "이력 불확실 판정 오류"
        assert _event_shape_ok({"event": "override", "round": 1}) and \
            not _event_shape_ok({"round": float("inf")}) and \
            not _event_shape_ok({"round": 2.9}) and \
            not _event_shape_ok({"task": 3}), "이벤트 형상 검사 오류"
        assert STAGNATION_EVALUATORS == ("gemini", "codex", "machine") and STAGNATION_ROUNDS == 2, \
            "정체 판정 축·연속 요건 변형"
        assert stagnation_target_rounds(2) == [1, 2] and stagnation_target_rounds(1) == [1] \
            and stagnation_target_rounds(0) == [], "정체 대상 라운드 산출 오류(R0 유입 금지)"

        def _wp6_rows(rounds, gem="ACCEPT", cod="ACCEPT", mach="PASS(exit 0)", master=None):
            out = []
            for _r in rounds:
                for _e, _v in (("gemini", gem), ("codex", cod), ("machine", mach),
                               ("master", master)):
                    if _v is not None:
                        out.append({"round": _r, "evaluator": _e, "score": "-", "verdict": _v})
            return out

        def _wp6_ev(rounds, verdict="ACCEPT", sev=("minor",), evs=STAGNATION_REVIEWERS):
            return {(_r, _e): {"ok": True, "verdict": verdict, "severities": list(sev), "why": ""}
                    for _r in rounds for _e in evs}

        _r12 = _wp6_rows([1, 2])
        _ev12 = _wp6_ev([1, 2])
        assert round_stop_reason(_r12, _ev12)[0] == "stopped_stagnation", \
            "2R 연속 minor-only ACCEPT 인데 정체 미판정"
        # ★장부만으로는 절대 종결되지 않는다(정본: Markdown 장부만으로 판정 금지)
        assert round_stop_reason(_r12, {})[0] == "open", "증거 없이 장부만으로 정체를 선언했다"
        assert round_stop_reason(_r12, _wp6_ev([1]))[0] == "open", "한 라운드 증거만으로 정체 선언"
        # major 이슈가 하나라도 있으면 정체가 아니다(미완이지 정체가 아니다)
        assert round_stop_reason(_r12, _wp6_ev([1, 2], sev=("minor", "major")))[0] == "open", \
            "major 이슈가 열려 있는데 정체 종결"
        # 리뷰어 verdict 가 ACCEPT 가 아니면 정체가 아니다(강등 INVESTIGATE 포함)
        assert round_stop_reason(_r12, _wp6_ev([1, 2], verdict="INVESTIGATE"))[0] != \
            "stopped_stagnation", "ACCEPT 아닌 verdict 로 정체 선언"
        # reviewer1 BLOCK / reviewer2 ACCEPT → open (BLOCK 보존)
        _blk = _wp6_rows([1, 2], gem="BLOCK")
        assert round_stop_reason(_blk, _ev12)[0] == "open", "BLOCK 이 있는데 정체·합격 판정"
        assert gate_verdicts(_blk, 2)["gemini"] is False, "BLOCK 이 미승인으로 안 잡힌다"
        # machine FAIL / 리뷰 ACCEPT → open
        assert round_stop_reason(_wp6_rows([1, 2], mach="FAIL(exit 1)"), _ev12)[0] == "open", \
            "machine FAIL 인데 종결"
        # SKIP 은 승인이 아니다(3-state 보존)
        assert round_stop_reason(_wp6_rows([1, 2], mach="SKIPPED: 호스트 다운"), _ev12)[0] == "open", \
            "정직한 SKIP 이 정체 종결로 삼켜졌다"
        # master 반려는 정체 선언을 막는다(계약보다 엄격 = 라운드 계속 방향)
        assert round_stop_reason(_wp6_rows([1, 2], master="반려"), _ev12)[0] == "open", \
            "master 반려인데 정체 종결"
        # 4자 전원 승인 = accepted (합격이 가장 강하다)
        assert round_stop_reason(_wp6_rows([1, 2], master="approve"), _ev12)[0] == "accepted", \
            "4자 수렴인데 accepted 아님"
        # 10R 상한 = stopped_budget · 조사 필요 = needs_investigation
        assert round_stop_reason(_wp6_rows([9, 10]), {})[0] == "stopped_budget", "10R 상한 미판정"
        assert round_stop_reason(_wp6_rows([1], gem="INVESTIGATE"), {})[0] == "needs_investigation", \
            "INVESTIGATE 행이 open 으로 접힘"
        assert round_stop_reason(_wp6_rows([1], gem="ESCALATE"), {})[0] == "needs_investigation", \
            "ESCALATE 행이 open 으로 접힘"
        assert round_stop_reason([], {})[0] == "open", "빈 장부가 open 이 아님"
        # verdict_facts — 판정기는 javis_verdict 하나(ACCEPT+major 는 스키마 통과지만 정체 아님)
        _f = verdict_facts({"verdict": "ACCEPT", "justification": "j",
                            "evidence": [{"claim": "c", "ref": "f.py:1", "verified": True}],
                            "issues": [{"severity": "major", "where": "w", "what": "x", "fix": "y"}]})
        assert _f["ok"] and _f["verdict"] == "ACCEPT" and _f["severities"] == ["major"], _f
        assert verdict_facts({"verdict": "ACCEPT", "score": 90})["ok"] is False, \
            "점수 보유 verdict 가 증거로 통과(§1 reward-hack)"
        assert verdict_facts("문자열")["ok"] is False, "객체 아닌 입력이 증거로 통과"
        # --verdict-json 인자 파싱: 명시형만 인정(Windows 드라이브 콜론 보존)
        assert parse_verdict_json_arg("3:codex:C:\\x\\y.json")[:3] == (3, "codex", "C:\\x\\y.json"), \
            "명시형 파싱이 Windows 절대경로를 깬다"
        assert parse_verdict_json_arg("/tmp/T-r2-codex.json")[0] is None, \
            "파일명 추측으로 귀속을 만들었다(reviewer1/2 모호성)"
        # 끈끈한 정체 종결: stop 뒤 override 가 오면 풀린다(그 전엔 유지)
        assert stagnation_block_round([{"event": "stagnation_stop", "round": 2}]) == 2
        assert stagnation_block_round([{"event": "stagnation_stop", "round": 2},
                                       {"event": "override", "round": 3}]) is None
        assert stagnation_block_round([{"event": "verdict_src", "round": 2}]) is None
        # ★R1: override 는 **자기가 승인받은 종결만** 푼다(보류 커밋이 남의 종결을 풀지 못한다)
        assert stagnation_block_round([{"event": "stagnation_stop", "round": 5},
                                       {"event": "override", "round": 3,
                                        "stop_round": 2}]) == 5, \
            "다른 종결(stop_round 불일치) 대상 override 가 지금 막힌 종결을 풀었다"
        assert stagnation_block_round([{"event": "stagnation_stop", "round": 5},
                                       {"event": "override", "round": 6,
                                        "stop_round": 5}]) is None
        # ★R1: 조사 필요는 **평가자별 마지막 기록**만 본다(해소된 INVESTIGATE 가 라운드를 붙들지 않는다)
        _inv = [{"round": 1, "evaluator": "codex", "score": "-", "verdict": "INVESTIGATE"},
                {"round": 1, "evaluator": "codex", "score": "-", "verdict": "ACCEPT"}]
        assert investigate_rows(_inv, 1) == [], "재평가로 해소된 INVESTIGATE 가 살아 있다"
        assert round_stop_reason(_inv, {})[0] == "open", "해소된 조사 요구가 needs_investigation"
        # 표기 축이 같으면(agy→gemini) 같은 축의 마지막 승 · 미등록 표기는 서로를 지우지 않는다
        assert investigate_rows([{"round": 1, "evaluator": "agy", "score": "-",
                                  "verdict": "INVESTIGATE"},
                                 {"round": 1, "evaluator": "gemini", "score": "-",
                                  "verdict": "ACCEPT"}], 1) == [], "agy→gemini 축 축약 실패"
        assert len(investigate_rows([{"round": 1, "evaluator": "worker-a", "score": "-",
                                      "verdict": "ESCALATE"},
                                     {"round": 1, "evaluator": "worker-b", "score": "-",
                                      "verdict": "ACCEPT"}], 1)) == 1, \
            "미등록 평가자들이 한 키로 뭉쳐 서로의 판정을 지웠다"
        # ★R1: 행 서수 — 결속은 '몇 번째 행의 근거인가'를 들고 있어야 짝이 검증된다
        _rows_ax = [{"round": 2, "evaluator": "agy", "score": "-", "verdict": "ACCEPT"},
                    {"round": 2, "evaluator": "codex", "score": "-", "verdict": "ACCEPT"},
                    {"round": 2, "evaluator": "gemini", "score": "-", "verdict": "ACCEPT"}]
        assert axis_row_count(_rows_ax, 2, "gemini") == 2 and \
            axis_row_count(_rows_ax, 2, "codex") == 1 and \
            axis_row_count(_rows_ax, 1, "gemini") == 0, "행 서수 계수 오류(표기 축 접기 포함)"
        # 사이드카 판독: 깨진 UTF-8·비객체 줄은 **손상**이며 예외가 아니다
        import tempfile as _tf
        _sd = _tf.mkdtemp()
        _prev_pack = os.environ.get("CYS_PACK_DIR")
        os.environ["CYS_PACK_DIR"] = _sd
        try:
            _t = "selftest 손상"
            assert append_round_event(_t, {"event": "verdict_src", "round": 1,
                                           "evaluator": "codex", "sha256": "0" * 64,
                                           "path": "/x", "row_ordinal": 1}) is True
            with open(round_events_path(_t), "ab") as _f:
                _f.write(b'{"event": "verdict_src", "round": 1, "evaluator": "\xed\x95"\n')
            _evs, _dmg = read_round_events(_t, with_damage=True)
            assert _dmg["damaged"] == 1 and len(_evs) == 1, (_evs, _dmg)
            # 손상 줄 이전의 결속은 증거로 쓰지 않는다(더 낡은 결속의 부활 차단)
            _ev2, _n2 = load_verdict_evidence(_t, [1], events=_evs, rows=[], damage=_dmg)
            assert _ev2[(1, "codex")]["ok"] is False and "손상" in _ev2[(1, "codex")]["why"], _ev2
            # 개행 없이 끝난 파일에 append 해도 두 레코드가 한 줄로 병합되지 않는다
            with open(round_events_path(_t), "ab") as _f:
                _f.write(b'{"event": "override", "round": 9}')
            assert append_round_event(_t, {"event": "override", "round": 10}) is True
            _evs2, _dmg2 = read_round_events(_t, with_damage=True)
            assert any(e.get("round") == 10 for e in _evs2), "병합 방지 실패(새 레코드 유실)"
            # 1회 읽기 해시: 같은 버퍼로 해시·파싱
            _vp = os.path.join(_sd, "v.json")
            open(_vp, "w", encoding="utf-8").write('{"a": 1}')
            _b, _w = read_bytes_once(_vp)
            assert _b == b'{"a": 1}' and sha256_bytes(_b) == sha256_file(_vp), (_b, _w)
            assert read_bytes_once(None)[0] is None and read_bytes_once({"x": 1})[0] is None, \
                "경로 타입 검증 없음 — dict/None 이 open() 으로 새면 판정기가 죽는다"
        finally:
            if _prev_pack is None:
                os.environ.pop("CYS_PACK_DIR", None)
            else:
                os.environ["CYS_PACK_DIR"] = _prev_pack
            shutil.rmtree(_sd, ignore_errors=True)
        # 자율주행(앵커6) — extract_next_action 순수 배터리
        ss = ("# S\n## 다음 액션 큐\n1. (없음)\n\n## 기타\n- x\n")
        assert extract_next_action(ss) is None, "'(없음)' 빈 큐 오탐"
        ss2 = "# S\n## 다음 액션 큐\n1. 6차 블록 검증\n2. 다음\n"
        assert extract_next_action(ss2) == "6차 블록 검증", "번호 목록 첫 항목 추출 실패"
        ss3 = "# S\n## 다음 액션\n- [x] 끝난 일\n- [ ] 남은 일\n"
        assert extract_next_action(ss3) == "남은 일", "체크박스 미완 항목 추출 실패"
        assert extract_next_action("# S\n## 다른 절\n- x\n") is None, "섹션 부재 오탐"
        # ★번호+체크박스 혼용(6차 R1 MED-3): 완료([x])는 건너뛰고 미완([ ])은 마커 제거
        ss4 = "# S\n## 다음 액션 큐\n1. [x] 끝난 일\n2. [ ] 남은 일\n"
        assert extract_next_action(ss4) == "남은 일", "번호+[x] 완료 항목이 액션으로 반환"
        # ★'없음' 변형(6차 R1): 전각 괄호·부가 설명도 빈 칸이다
        for empty in ("1. （없음）\n", "1. 없음 (전 작업 완료)\n", "- (없음).\n"):
            assert extract_next_action("# S\n## 다음 액션 큐\n" + empty) is None, \
                "'없음' 변형 '%s'가 액션으로 반환" % empty.strip()
        # ★'없음' 시작-매칭 과확장 차단(6차 R2): "없음 처리 로직" 같은 실제 과제는 빈 칸 아님
        assert extract_next_action("# S\n## 다음 액션 큐\n1. 없음 처리 로직 구현\n") \
            == "없음 처리 로직 구현", "'없음'으로 시작하는 실제 과제가 silent skip"
        # ★T1(2026-08-01) 회귀 핀 — **예약 블록은 큐가 아니다**.
        #   구 코드는 섹션 경계가 `## ` 뿐이라, 팩 기본 템플릿의
        #   `<!-- CYS:RESERVED:restore_pointer -->` / `- 복원 포인터: (없음)` 을 큐 항목으로 읽었다.
        #   실효: 큐가 `1. (없음)`(갓 설치·전 작업 완료)인데도 exit 0(자율 착수 가)이 났다 —
        #   **한 번도 쓰지 않은 SESSION_STATE 로 자율주행이 시동**되는 경로였다.
        ss_res = ("# S\n## 다음 액션 큐\n1. (없음)\n\n"
                  "<!-- CYS:RESERVED:restore_pointer __CYS__RESERVED__ -->\n"
                  "- 복원 포인터: (없음)\n"
                  "<!-- /CYS:RESERVED:restore_pointer -->\n")
        assert extract_next_action(ss_res) is None, \
            "예약 블록(복원 포인터)이 다음 액션으로 반환 — 빈 큐가 자율 착수로 오판(T1 회귀)"
        # 팩 동봉 템플릿 실물로도 확인한다(문서와 코드가 같이 늙지 않게 · 부재 시 건너뜀)
        _tpl = os.path.join(pack_dir(), "round", "SESSION_STATE.md")
        if os.path.isfile(_tpl):
            _t = open(_tpl, encoding="utf-8", errors="replace").read()
            if "1. (없음)" in _t:
                assert extract_next_action(_t) is None, \
                    "팩 기본 SESSION_STATE 템플릿이 빈 큐인데 액션을 반환한다(T1 회귀)"
        # 계수는 추출과 **같은 필터**를 쓴다(보고 숫자와 착수 판정이 갈리지 않게)
        assert len(next_action_items(ss2)) == 2, "미완 항목 계수 불일치"
        assert len(next_action_items(ss4)) == 1, "완료([x]) 항목이 계수에 포함"
        # (e) 핀↔마커 패리티: 마커 소실로 폴백 강등될 때 안내하는 preflight C03(WORKER 핀)이
        # 같은 소실을 검출할 수 있어야 진단 루프가 닫힌다. javis_preflight가 같은 bin에
        # 있을 때만 검사(없는 환경에서는 자기 검증 불가 — 건너뜀).
        pf_path = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                               "javis_preflight.py")
        if os.path.isfile(pf_path):
            import importlib.util
            spec = importlib.util.spec_from_file_location("_pf_parity", pf_path)
            _pf = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(_pf)
            worker_pins = [p for p, _ in _pf.CONTENT_PINS.get("WORKER_DIRECTIVE.md", [])]
            for mark in RULE_MARKERS:
                assert any(mark in pin or pin in mark for pin in worker_pins), \
                    "마커 '%s'가 WORKER C03 핀에 비커버 — 폴백 강등 원인을 preflight가 못 본다" % mark
        # ── 리뷰어 감지·무구독 폴백 배터리(2026-06-14 · 밀폐 가짜 감지기) ──
        # 표준 슬롯 계약 고정: agy/codex 네이티브 + claude 대체 2슬롯(변형 시 폴백 붕괴).
        assert [s[1] for s in REVIEWER_SLOTS] == ["gemini", "codex"], "표준 리뷰어 슬롯 변형"
        assert [s[3] for s in REVIEWER_SLOTS] == ["claude", "claude"], "대체 agent 는 claude 여야 함"
        # detect_reviewer: 절대경로 부재·미정의 agent 는 unavailable, 첫토큰만 본다(인자 무시 안 함)
        synth_ag = {"gemini": {"cmd": "/no/such/dir/agy --dangerously-skip-permissions"},
                    "codex": {"cmd": "codex --x"}, "claude": {"cmd": "bash /x/a.sh"}}
        assert detect_reviewer("gemini", synth_ag)[0] is False, "절대경로 부재 바이너리 available 오탐"
        assert detect_reviewer("zzz", synth_ag)[0] is False, "미정의 agent available 오탐"
        assert reviewer_launch_binary("gemini", synth_ag).endswith("/agy"), "cmd 첫토큰 추출 오류"
        # 미감지 → Claude 대체 로스터(멈춤 금지), 감지 → 네이티브 로스터
        no = lambda a, ag=None: (False, "테스트:미설치")
        yes = lambda a, ag=None: (True, "테스트:있음")
        rno = reviewer_roster(detect=no, agents=synth_ag)
        assert [e["role"] for e in rno] == ["reviewer-claude-1", "reviewer-claude-2"], \
            "미감지 시 Claude 대체 로스터 미생성(멈춤 위험)"
        assert all(e["agent"] == "claude" and not e["native"] for e in rno), "대체 슬롯 agent/native 오류"
        assert [e["substituted_for"] for e in rno] == ["gemini", "codex"], "대체 대상 추적 오류"
        ryes = reviewer_roster(detect=yes, agents=synth_ag)
        assert [e["role"] for e in ryes] == ["reviewer-gemini", "reviewer-codex"] and \
            all(e["native"] for e in ryes), "감지 시 네이티브 로스터 오류"
        # 혼합(gemini만 있음): 네이티브 1 + 대체 1
        mix = lambda a, ag=None: (a == "gemini", "mix")
        rmix = reviewer_roster(detect=mix, agents=synth_ag)
        assert [e["role"] for e in rmix] == ["reviewer-gemini", "reviewer-claude-2"], "혼합 로스터 오류"
        # effective_required_roles: 미감지 시 의무 역할이 Claude 대체로 치환(check 가 영영 부재 보고 안 함)
        assert effective_required_roles(detect=no, agents=synth_ag) == \
            ["cso", "worker", "reviewer-claude-1", "reviewer-claude-2"], "유효 의무역할 치환 오류"
        assert effective_required_roles(detect=yes, agents=synth_ag) == REQUIRED_ROLES, \
            "감지 시 유효 의무역할이 표준과 불일치"

        # ── B18: 팀 구성 안내 파생(H-DOC-2) — 리터럴 금지·master 는 required 밖 ──
        assert "master" not in REQUIRED_ROLES, \
            "REQUIRED_ROLES 에 master 가 들어갔다(금지 방향 ② — 레거시 master 부트 사망)"
        _note = team_roster_note()
        assert _note.startswith("master·"), "팀 구성 안내가 master 로 시작하지 않는다"
        assert "총 %d노드" % (len(REQUIRED_ROLES) + 1) in _note, \
            "노드 수가 REQUIRED_ROLES+1 파생이 아니다: %s" % _note
        for _r in REQUIRED_ROLES:
            assert _r in _note, "필수 역할 %s 가 안내에서 누락" % _r
        # 편성이 바뀌면 숫자·역할명이 **따라 움직인다**(사본 드리프트 불가능성 증명)
        _n3 = team_roster_note(required=["cso", "worker"])
        assert "총 3노드" in _n3 and "reviewer" not in _n3, "안내가 편성 변화를 따르지 않는다: %s" % _n3

        # ── 무음실패 카탈로그 배터리 (OpenMontage D5 2부 — render·무점수·드리프트) ──
        sf_ids = [s["id"] for s in SILENT_FAILURES]
        for must in ("SF-GATE-SCORE-FIELD", "SF-DENY-CHARTER-EDIT",
                     "SF-PLAN-DOWNGRADE", "SF-CONSENSUS-AVERAGE"):
            assert must in sf_ids, "필수 무음실패 id 누락: %s" % must
        assert len(sf_ids) == len(set(sf_ids)), "무음실패 id 중복"
        for s in SILENT_FAILURES:
            assert s["kind"] in ("deterministic", "heuristic"), "kind enum 위반: %s" % s["id"]
            assert not any(k in s for k in ("score", "grade", "rating")), \
                "무점수 위반 — 수치 등급 키: %s" % s["id"]
        pd = [s for s in SILENT_FAILURES if s["id"] == "SF-PLAN-DOWNGRADE"]
        assert pd and pd[0]["kind"] == "heuristic", "SF-PLAN-DOWNGRADE는 heuristic이어야 한다"
        cat = render_catalog()
        for sid in sf_ids:
            assert sid in cat, "카탈로그 렌더에 %s 누락" % sid
        assert "deterministic" in cat and "heuristic" in cat, "kind 표기 누락"
        # 무점수 트립와이어 — 알려진 등급 포맷(N/M·N점·0.x) 탐지용이지 망라적 탐지기는 아니다.
        # 구조적 보증은 위의 score/grade/rating 키 부재 + kind enum이 담당한다.
        assert not re.search(r"\d+\s*/\s*\d{1,3}|\b\d+\s*점\b|\b0\.\d+\b", cat), \
            "카탈로그에 수치 등급 토큰(무점수 위반)"
        assert render_catalog() == cat, "render_catalog 비결정론(2회 불일치)"
        # 쓰기·--check 왕복(격리 tempdir — 라이브 pack 미접촉; CYS_PACK_DIR 재지정·복원)
        import tempfile as _tf
        _saved_pd = os.environ.get("CYS_PACK_DIR")
        with _tf.TemporaryDirectory(prefix="javis-orch-sfc-") as _td:
            os.environ["CYS_PACK_DIR"] = _td
            try:
                _sink = io.StringIO()
                with contextlib.redirect_stdout(_sink), contextlib.redirect_stderr(_sink):
                    assert cmd_silent_failure_catalog(argparse.Namespace(check=False)) == 0, "카탈로그 쓰기 exit≠0"
                    _catp = os.path.join(_td, "round", "SILENT_FAILURE_CATALOG.md")
                    assert os.path.isfile(_catp), "카탈로그 파일 미생성"
                    assert cmd_silent_failure_catalog(argparse.Namespace(check=True)) == 0, "정합인데 --check 드리프트"
                    with open(_catp, "a", encoding="utf-8") as _f:
                        _f.write("\n변조행\n")
                    assert cmd_silent_failure_catalog(argparse.Namespace(check=True)) == 1, "변조를 --check가 못 잡음"
                    os.unlink(_catp)
                    assert cmd_silent_failure_catalog(argparse.Namespace(check=True)) == 1, "파일 부재를 --check가 못 잡음"
            finally:
                if _saved_pd is None:
                    os.environ.pop("CYS_PACK_DIR", None)
                else:
                    os.environ["CYS_PACK_DIR"] = _saved_pd

        # ── 전제지식 자동주입 배터리 (OpenMontage D6 — normalize_slug 핀·resolver·티켓 byte-동일) ──
        assert normalize_slug("feedback_decision-consult-cys-sot.md") == "decision-consult-cys-sot", \
            "normalize_slug 접두·.md 제거 규칙 드리프트(registry와 byte-동일이어야)"
        assert normalize_slug("Foo-Bar") == "foo-bar", "normalize_slug lower 규칙"
        assert normalize_slug("project_x") == "x" and normalize_slug("user_y") == "y", \
            "normalize_slug 타입접두 제거 규칙"
        assert _split_csv("a, b ,,c") == ["a", "b", "c"], "_split_csv 정리 규칙"
        assert _split_csv(None) == [] and _split_csv("") == [], "_split_csv 빈 입력"
        assert resolve_prereq_block([], [], "/nonexistent-dir") == "", "빈 입력 → 빈 블록(티켓 무변)"
        # 기존 티켓 byte-identical(prereq_block 기본 "") 회귀 — 무회귀 게이트
        _t1 = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, output_format=None)
        _t2 = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, output_format=None, prereq_block="")
        assert _t1 == _t2, "prereq_block='' 가 기존 티켓을 변형(byte-identical 깨짐)"
        assert "전제지식" not in _t1, "빈 prereq가 티켓에 누출"
        _t3 = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, prereq_block="ZZZ-PREREQ-MARK")
        assert _t3.endswith("ZZZ-PREREQ-MARK"), "prereq_block append(끝) 실패"
        # do/don't 무접촉 필드(C3) — dont=None byte-identical 회귀 + 주입·위치 실증
        _tn = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES)
        assert _tn == _t1, "dont 기본값(None)이 기존 티켓을 변형(byte-identical 깨짐)"
        assert "Do not touch" not in _tn, "dont 미지정 시 무접촉 라인 누출"
        _td = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, dont="ZZZ-DONT-MARK")
        assert "Do not touch" in _td and "ZZZ-DONT-MARK" in _td, "--dont 무접촉 라인 미주입"
        assert _td.index("Do not touch (never") > _td.index("Scope (this file"), "무접촉 라인이 범위 앞에 옴"
        assert _td.index("Do not touch (never") < _td.index("Four absolute-emphasis rules (WORKER"), \
            "무접촉 라인 위치 오류(범위 직후·4규칙 섹션 앞이어야 — do/don't 인접)"
        # tier_hint 무접촉(R2 1단계) — tier_hint=None byte-identical 회귀 + 주입·비강제 실증
        _tt = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, tier_hint=None)
        assert _tt == _t1, "tier_hint 기본값(None)이 기존 티켓을 변형(byte-identical 깨짐)"
        assert "Suggested execution tier" not in _tt, "tier_hint 미지정 시 등급 라인 누출"
        _th = build_task_ticket("T", "S", "C", "worker", FALLBACK_RULES, tier_hint="heavy")
        assert "Suggested execution tier" in _th and "heavy" in _th, "--tier 등급 라인 미주입"
        # resolver 해소/미해소/주석제외 (격리 tempdir 색인)
        import tempfile as _tf2
        with _tf2.TemporaryDirectory(prefix="javis-orch-d6-") as _td2:
            _mdir = os.path.join(_td2, "memory")
            os.makedirs(_mdir)
            with open(os.path.join(_mdir, "MEMORY.md"), "w", encoding="utf-8") as _f:
                _f.write("# Memory Index\n- [Foo](feedback_foo-bar.md) — 후크\n"
                         "<!-- - [Hidden](feedback_hidden.md) — 주석은 무시 -->\n")
            _blk = resolve_prereq_block(["grill-me"], ["foo-bar", "no-such-mem"], _mdir)
            assert "[skill] grill-me — cys skill show grill-me" in _blk, "skill 읽기명령 누락"
            assert "[memory] foo-bar — cat" in _blk and "feedback_foo-bar.md" in _blk, \
                "해소된 memory 파일명·읽기명령 누락"
            assert "해소 불가: no-such-mem" in _blk, "미해소 슬러그 무음 드롭(인라인 표기 누락)"
            # 주석 strip 실증(비공허): 주석 속 hidden을 *요청*하면 색인에 없어 '해소 불가'여야 한다
            # — strip이 실패했다면 hidden이 색인에 잡혀 cat 경로로 해소돼 이 assert가 깨진다.
            _hb = resolve_prereq_block([], ["hidden"], _mdir)
            assert "해소 불가: hidden" in _hb and "feedback_hidden.md" not in _hb, \
                "주석 내 색인 예시가 실entry로 오탐(comment strip 실패)"
            # 중복 collapse(같은 이름·정규화 슬러그는 1회만)
            _dup = resolve_prereq_block(["grill-me", "grill-me"], ["foo-bar", "FEEDBACK_foo-bar.md"], _mdir)
            assert _dup.count("[skill] grill-me — cys skill show grill-me") == 1, "중복 skill 방출"
            assert _dup.count("[memory] foo-bar — cat") == 1, "중복 memory(같은 슬러그) 방출"

        # ── D4 매니페스트 배선 배터리 (resolve_manifest_phase·명시 --success 우선·review_focus) ──
        assert resolve_manifest_phase(None, None) == (None, []), "빈 입력 → (None,[])"
        assert resolve_manifest_phase("/nonexistent-manifest.json", "x") == (None, []), "부재 매니페스트 → (None,[])"
        import tempfile as _tf3
        with _tf3.TemporaryDirectory(prefix="javis-orch-d4-") as _td3:
            _mf = os.path.join(_td3, "workflow.json")
            with open(_mf, "w", encoding="utf-8") as _f:
                json.dump({"name": "w", "phases": [{"id": "g", "skill": "deep-research",
                          "success_criteria": {"statement": "출처 3개 확보",
                                               "checks": [{"kind": "citation_present"}]},
                          "review_focus": ["source-quality"]}]}, _f)
            _su, _fo = resolve_manifest_phase(_mf, "g")
            if _su is not None:  # javis_manifest 배포 시에만 해소(환경 독립 — 부재 시 (None,[]) 계약은 위에서 핀)
                assert _su == "출처 3개 확보", "매니페스트 success 해소 오류: %r" % _su
                assert _fo == ["source-quality"], "review_focus 해소 오류: %r" % _fo
            # cmd_review_prompt: 명시 --success가 매니페스트보다 우선(하위호환)
            class _RA:
                task, scope, reviewer, round, success, manifest, phase = "T", "S", None, 1, "명시기준ZZZ", _mf, "g"
            _rbuf = io.StringIO()
            with contextlib.redirect_stdout(_rbuf):
                cmd_review_prompt(_RA())
            assert "명시기준ZZZ" in _rbuf.getvalue(), "명시 --success가 리뷰 프롬프트에 미반영(하위호환 깨짐)"
        # ★Fix2' guard-master-claim 순수 판정 배터리(cys 의존 없음·결정론):
        assert _parse_ref("surface:7") == 7 and _parse_ref("7") == 7 and _parse_ref("x") is None, "_parse_ref 오류"
        assert guard_master_verdict(None, None) == (0, "unset"), "미설정인데 PASS/unset 아님(부팅 차단 회귀)"
        assert guard_master_verdict("31", [99, 31])[0] == 9, "타 master(99) 보유인데 exit9 아님"
        assert guard_master_verdict("surface:31", [99])[0] == 9, "타 master(surface 접두) 보유인데 exit9 아님"
        assert guard_master_verdict("31", [31]) == (0, "idempotent"), "내가 보유자(멱등)인데 PASS 아님"
        assert guard_master_verdict("31", []) == (0, "no_master"), "master 부재인데 PASS 아님"
        assert guard_master_verdict("31", None) == (0, "list_fail"), "cys list 실패인데 PASS/list_fail 아님(부팅 차단 회귀)"
        assert guard_master_verdict("notanumber", [99]) == (0, "unparsed"), "파싱불가 env가 false-block(회귀)"

        # ─────────── W2: B1 PLAN 정책 열 · B2 slot_satisfied · check_verdicts · A12 분류 ───────────
        # B1: 정책이 편성과 같은 행에 있고, Fatal 집합 = cso·worker(조직 최소 실행 단위)뿐이다.
        assert [r for r, _a, _p in BOOT_PLAN] == \
            ["cso", "worker", "reviewer-gemini", "reviewer-codex", "reviewer-grok"], \
            "BOOT_PLAN 편성 변형(cys boot PLAN 과 파리티 깨짐)"
        assert plan_mandatory_roles() == ["cso", "worker"], \
            "Fatal 집합 변형 — 리뷰어가 Fatal 이면 리뷰어 1종 고장이 팀 전체 부트를 죽인다(B1 재발)"
        assert plan_policy("reviewer-gemini") == FAIL_DEGRADE, "네이티브 리뷰어가 Degrade 아님"
        assert plan_policy("reviewer-grok") == FAIL_DEGRADE, "선택 리뷰어가 Degrade 아님"
        assert plan_policy("cso") == FAIL_FATAL and plan_policy("worker") == FAIL_FATAL, \
            "cso·worker 가 Fatal 아님(조직 최소 실행 단위 붕괴)"
        assert plan_policy("verifier") == FAIL_DEGRADE, "미지 role 이 Fatal 로 접힘(부트 사망 회귀)"
        # PLAN 정책 열 ↔ effective_required_roles ↔ 결손 구성 3자 대조(H-PRED-7):
        #   Fatal 역할은 전부 유효 의무 목록에 있어야 하고, 유효 의무 리뷰어는 슬롯으로 해소돼야 한다.
        _yes = lambda ag, agents=None: (True, "테스트 주입")   # noqa: E731
        _synth = {"gemini": {"cmd": "/x/agy"}, "codex": {"cmd": "/x/codex"}, "claude": {"cmd": "claude"}}
        _eff = effective_required_roles(detect=_yes, agents=_synth)
        assert set(plan_mandatory_roles()) <= set(_eff), \
            "Fatal 역할이 유효 의무 목록에서 빠짐(부트는 요구하는데 check 는 안 봄)"
        assert all(r in [p[0] for p in BOOT_PLAN] or r.startswith("reviewer-claude")
                   for r in _eff), "유효 의무 역할이 PLAN 에도 슬롯에도 없음(고아 요건)"
        # B2 slot_satisfied — 네이티브·대체·부재 3케이스 + 실충전자 라벨
        s_ok, s_fill, s_nat, _ = slot_satisfied("reviewer-gemini", {"reviewer-gemini"})
        assert (s_ok, s_fill, s_nat) == (True, "reviewer-gemini", True), "네이티브 좌석 충족 실패"
        s_ok, s_fill, s_nat, _ = slot_satisfied("reviewer-gemini", {"reviewer-claude-1"})
        assert (s_ok, s_fill, s_nat) == (True, "reviewer-claude-1", False), \
            "2차 폴백 대체 좌석이 슬롯을 충족하지 못함(B2 영구 적색 재발)"
        s_ok, s_fill, _, _ = slot_satisfied("reviewer-codex", {"reviewer-claude-1"})
        assert s_ok is False and s_fill is None, "슬롯 교차 충전(codex 슬롯을 gemini 대체가 채움)"
        assert slot_satisfied("cso", {"cso-1"})[0] is False, "cso-1 이 의무 cso 를 충족(G26 재발)"
        assert slot_satisfied("worker", {"worker-2"})[0] is True, "worker-N dedup 좌석 수용 실패"
        assert slot_satisfied("reviewer-gemini", {"reviewer-grok"})[0] is False, \
            "선택 리뷰어(grok)가 의무 슬롯을 충족(G26 재발)"
        # check_verdicts — B6 강등 라벨링(agent_alive 단독=생존추정)·좌석 empty=미충족
        def _st(rows):
            return {"surfaces": rows}
        _base = [{"role": "cso", "exited": False, "awakened_at": 1.0},
                 {"role": "worker-2", "exited": False, "status": {"age_secs": 3, "state": "working"}},
                 {"role": "reviewer-gemini", "exited": False, "agent_alive": True},
                 {"role": "reviewer-codex", "exited": False, "seat": "empty", "agent_alive": False}]
        # ★밀폐 주입(2026-08-22): 로스터를 감지 결과가 아니라 테스트 상수로 고정한다. 종전엔
        #   실감지를 타서 agy·codex 미설치 기계(신규 사용자 대다수)에서 required 에
        #   reviewer-gemini 가 없어 아래 단언이 KeyError 트레이스백으로 죽었다.
        _v, _ = check_verdicts(_st(_base), detect=_yes, agents=_synth)
        assert _v["cso"]["grade"] == "awake_confirmed", "래치 좌석이 각성확정 아님"
        assert _v["worker"]["satisfied"] and _v["worker"]["filler"] == "worker-2", \
            "worker-2 dedup 좌석이 worker 요건을 못 채움"
        assert _v["reviewer-gemini"]["grade"] == "alive_presumed", \
            "agent_alive 단독이 각성확정으로 계상(B6 오답 잔존)"
        assert _v["reviewer-gemini"]["satisfied"] is True, \
            "생존추정 강등이 **실패로 승격**됐다(래치 이전 기계 전원 적색 — 역방향 회귀)"
        assert _v["reviewer-codex"]["satisfied"] is False, "좌석 empty·무신호인데 충족으로 계상"
        # 대체 좌석만 있는 상태 → 슬롯 재해소로 충족(B2)
        _sub = [{"role": "cso", "exited": False, "awakened_at": 1.0},
                {"role": "worker", "exited": False, "awakened_at": 1.0},
                {"role": "reviewer-gemini", "exited": False, "awakened_at": 1.0},
                {"role": "reviewer-claude-2", "exited": False, "awakened_at": 1.0}]
        _v2, _ = check_verdicts(_st(_sub), detect=_yes, agents=_synth)   # ★밀폐 주입(위와 동일 사유)
        assert _v2["reviewer-codex"]["satisfied"] is True, "대체 좌석 재해소 실패(B2)"
        assert _v2["reviewer-codex"]["native"] is False, "실충전자 라벨(native=False) 누락"

        # ───── (U-25 1단) 완주 정의 2축 — ready ∧ awake · additive·무동작 ─────
        # ★계측 타당성(수리 전 적색 실측): `awake` 키·`.axes`·`check --json` 은 수리 전 코드에
        #   **존재하지 않았다** → 아래 단언은 전부 KeyError/AttributeError/SystemExit 로 적색이다.
        #   트리에 위반이 0 이라 탐지기가 고장나도 초록이 되는 항(반환 호환성 핀)은 **합성
        #   표본**(하드 3원소·1원소 튜플)으로 탐지 능력 자체를 시험한다.
        _axis_prev = {k: os.environ.get(k) for k in (AWAKE_AXIS_ENV, BOOT_GATES_ENV)}
        _globals_prev = {n: globals()[n]
                         for n in ("cys_status", "reviewer_roster", "addr_registry_roles")}
        try:
            for _k in (AWAKE_AXIS_ENV, BOOT_GATES_ENV):
                os.environ.pop(_k, None)        # 기본(축 켜짐)을 명시적으로 만든다
            assert awake_axis_enabled() is True, "기본 상태에서 awake 축이 꺼져 있다"
            _bn_mod = _boot_node()
            if _bn_mod is not None:
                # 이름·등급 드리프트 3자 대조 — 사고 순간에 사람이 쥐는 손잡이가 갈라지면 안 된다.
                assert BOOT_GATES_ENV == _bn_mod.BOOT_GATES_ENV, \
                    "마스터 스위치 이름 드리프트(orchestra ↔ javis_boot_node)"
                assert _awake_grade() == _bn_mod.LIVENESS_AWAKE, \
                    "각성확정 등급명 드리프트(리터럴 잔존 — 비교가 조용히 항상 False 가 된다)"
            # ⓐ 판정 dict: ready = satisfied 별칭(값 동일) · awake = 각성확정만
            _v3, _r3 = check_verdicts(_st(_base), detect=_yes, agents=_synth)
            for _r, _vv in _v3.items():
                assert _vv["ready"] is _vv["satisfied"], \
                    "%s: ready 가 satisfied 별칭이 아니다(새 축이 종전 축을 바꿨다)" % _r
            assert _v3["cso"]["awake"] is True, "래치 좌석(각성확정)이 awake 가 아니다"
            assert _v3["reviewer-gemini"]["awake"] is False, \
                "생존추정(agent_alive 단독)이 awake 로 계상 — 각성 미확인을 완주로 세는 R1 재발"
            assert _v3["reviewer-gemini"]["satisfied"] is True, \
                "awake 축 신설이 ready 를 끌어내렸다(무동작 위반 — 래치 이전 기계 전원 적색)"
            # ⓑ 축 집계: ready_missing 은 종전 missing 과 같은 목록 · awake_pending 은 경고 축
            _ax = verdict_axes(_v3)
            assert _ax["ready_missing"] == [r for r, v in _v3.items() if not v["satisfied"]], \
                "ready_missing 이 종전 missing 목록·순서와 다르다(사람용 출력 파손)"
            assert _ax["ready"] is False and "reviewer-codex" in _ax["ready_missing"], \
                "좌석 empty 가 ready 집계에서 빠졌다"
            assert "reviewer-gemini" in _ax["awake_pending"], \
                "awake_pending 이 '살아 있으나 각성 미확정' 좌석을 짚지 못한다: %r" % (_ax,)
            assert "cso" not in _ax["awake_pending"], "각성확정 좌석이 awake_pending 에 섞였다"
            assert "reviewer-codex" not in _ax["awake_pending"], \
                "ready 미충족 좌석이 경고 축에 섞였다(ready_missing 과 사실이 겹친다)"
            assert _ax["awake"] is False, "각성 미확정 좌석이 있는데 awake 축이 참"
            # ⓒ 결손 산출: 종전 2원소 언팩 유지 + `.axes` 부가
            _st_ok = _st([{"role": "cso", "exited": False, "awakened_at": 1.0},
                          {"role": "worker", "exited": False, "awakened_at": 1.0},
                          {"role": "reviewer-gemini", "exited": False, "awakened_at": 1.0},
                          {"role": "reviewer-codex", "exited": False, "awakened_at": 1.0}])
            _d = _shared_verdict_deficit(_st_ok, requery=lambda: _st_ok, tick_s=0,
                                         detect=_yes, agents=_synth)
            _has, _why = _d                     # ★밖의 2원소 소비자 계약 그대로
            assert _has is False, "정상 팀이 결손>0(무동작 위반): %s" % _why

            def _deficit_shape_ok(val):
                """반환이 **종전 2원소 계약**을 지키는가 — 밖의 소비자 6곳이 이 모양을 푼다."""
                try:
                    _a, _b = val
                except ValueError:
                    return False
                return len(val) == 2 and tuple(val) == (_a, _b)

            assert _deficit_shape_ok(_d) is True, \
                "결손 반환의 길이·동등성이 바뀌었다 — 밖의 2원소 소비자가 ValueError 로 죽는다"
            # ★합성 표본(탐지 능력 시험): 위 핀은 트리에 위반이 0 이라 탐지기가 고장나도 초록이다.
            assert _deficit_shape_ok((True, "why", {"awake": True})) is False, \
                "합성 3원소 표본을 호환 술어가 통과시켰다 — 이 핀은 고장난 계측기다"
            assert _deficit_shape_ok((True,)) is False, "합성 1원소 표본을 통과시켰다"
            assert _d.axes is not None and _d.axes["ready"] is True, "결손 반환에 2축이 없다"
            assert _d.axes["awake"] is True and _d.axes["awake_pending"] == [], \
                "전원 각성 팀에서 awake 축이 참이 아니다: %r" % (_d.axes,)
            assert (_d.has, _d.why) == (_has, _why), "이름 있는 접근자가 튜플 원소와 다르다"
            # ★★무동작의 **핵심 핀** — '관측되지만 결손이 아니다'.
            #   전원 각성 fixture 로는 이 계약을 잴 수 없다(awake 를 결손에 끌어들여도 결과가
            #   같아서 변이가 살아남는다 — 실측으로 확인한 계측 구멍). 그래서 **ready 이지만
            #   각성 미확정인 좌석이 하나 섞인** fixture 로 잰다: awake 축은 그 좌석을 정확히
            #   짚어야 하고, 그럼에도 결손은 0 이어야 한다(1단에서 awake 는 exit·boot 호출
            #   판정에 참여하지 않는다).
            _st_presumed = _st([
                {"role": "cso", "exited": False, "awakened_at": 1.0},
                {"role": "worker", "exited": False, "awakened_at": 1.0},
                {"role": "reviewer-gemini", "exited": False, "agent_alive": True},
                {"role": "reviewer-codex", "exited": False, "awakened_at": 1.0}])
            _dp = _shared_verdict_deficit(_st_presumed, requery=lambda: _st_presumed, tick_s=0,
                                          detect=_yes, agents=_synth)
            assert _dp[0] is False, \
                "생존추정(각성 미확정) 좌석이 결손으로 계상됐다 — awake 축이 부트 판정에 " \
                "새어 들어갔다(1단 무동작 위반 · 불필요 boot churn): %s" % _dp[1]
            assert _dp.axes["awake"] is False \
                and _dp.axes["awake_pending"] == ["reviewer-gemini"], \
                "그 좌석을 awake 축이 짚지 못한다(관측 자체가 죽었다): %r" % (_dp.axes,)
            assert _dp.axes["ready"] is True and _dp.axes["ready_missing"] == [], \
                "각성 미확정이 ready 축까지 끌어내렸다(래치 이전 기계 전원 적색 회귀)"
            # 판정 불가 경로는 `.axes` 도 None(미측정) — 빈 집계는 '재어 보니 이상 없음' 거짓 초록

            def _detect_boom(_agent, _agents=None):
                raise RuntimeError("로스터 산출 실패 주입")

            _dbad = _shared_verdict_deficit({"surfaces": []}, requery=lambda: {"surfaces": []},
                                            tick_s=0, detect=_detect_boom, agents=_synth)
            assert _dbad[0] is None and _dbad.axes is None, \
                "판정 불가인데 축 집계가 값처럼 나왔다(미측정을 측정으로 위장): %r" % (_dbad,)
            # ⓓ `check --json` — 축 노출 · 사람용 산문 미출력 · exit 계약 무변경
            globals()["cys_status"] = lambda: _st_ok
            globals()["reviewer_roster"] = lambda detect=None, agents=None: [
                {"role": "reviewer-gemini", "agent": "gemini", "native": True,
                 "substituted_for": None, "reason": "테스트 주입"},
                {"role": "reviewer-codex", "agent": "codex", "native": True,
                 "substituted_for": None, "reason": "테스트 주입"}]
            # ★주소 레지스트리도 밀폐 주입한다 — 실 `cys list` 를 타면 합성 status 의 역할이
            #   레지스트리에 없어 전원 addr_unresolved 로 접힌다(검체가 기계에 의존하게 된다).
            _reg_full = {"cso", "worker", "reviewer-gemini", "reviewer-codex"}
            globals()["addr_registry_roles"] = lambda: set(_reg_full)

            class _CkJson(object):
                json = True

            class _CkBare(object):                # 속성 없는 Args(javis_idempotency 스파이 형상)
                pass

            _jb, _hb = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(_jb):
                _rc_j = cmd_check(_CkJson())
            with contextlib.redirect_stdout(_hb):
                _rc_h = cmd_check(_CkBare())
            _jout, _hout = _jb.getvalue(), _hb.getvalue()
            assert _rc_j == 0 and _rc_h == 0, \
                "정상 팀에서 exit 0 이 아니다(exit 계약 변형): json=%s human=%s" % (_rc_j, _rc_h)
            # ★★주소 게이트 **실경로** 발화(R1 codex #1): 좌석은 그대로 살아 있고(status 불변)
            #   레지스트리에서 역할 하나만 사라지면 — 이것이 "좌석은 사는데 주소가 없다" 다 —
            #   `cmd_check` 가 exit 1 을 내야 한다. 종전 구현은 생존 판정과 **같은 집합**을 다시
            #   봐서 이 상태를 만들 수조차 없었다(게이트 도달 불가·검체 공허).
            globals()["addr_registry_roles"] = lambda: _reg_full - {"reviewer-gemini"}
            _ab = io.StringIO()
            with contextlib.redirect_stdout(_ab):
                _rc_addr = cmd_check(_CkBare())
            _aout = _ab.getvalue()
            assert _rc_addr == CHECK_EXIT_MISSING, \
                "레지스트리에서 주소만 사라졌는데 exit 1 이 아니다(게이트 도달 불가): %s" % _rc_addr
            assert "주소 미해소" in _aout and "reviewer-gemini" in _aout, \
                "주소 미해소 라벨이 산문에 없다: %r" % _aout[-200:]
            _aj = io.StringIO()
            with contextlib.redirect_stdout(_aj):
                _rc_aj = cmd_check(_CkJson())
            _apl = json.loads(_aj.getvalue().strip().splitlines()[-1])
            assert _rc_aj == CHECK_EXIT_MISSING and _apl["exit"] == CHECK_EXIT_MISSING \
                and _apl["why"] and "addr_unresolved" in _apl["why"], \
                "`--json` 이 주소 미해소를 기계 판독 가능하게 싣지 않는다: %r" % (_apl.get("why"),)
            # ★★성공한 **빈 레지스트리**는 미측정이 아니라 결손이다(R2 codex #1 blocking).
            #   `cys list` 가 rc 0 인데 행이 0 이면 그것은 "재 보니 아무 주소도 없다"이고,
            #   satisfied 인 요건은 **전부** 주소 미해소다. 종전엔 이 상태가 None(미측정)으로
            #   접혀 전 좌석 주소가 소실돼도 exit 0 이 나갔다 — 게이트의 최대 발화 지점에서의 침묵.
            globals()["addr_registry_roles"] = lambda: set()
            _eb = io.StringIO()
            with contextlib.redirect_stdout(_eb):
                _rc_empty = cmd_check(_CkBare())
            assert _rc_empty == CHECK_EXIT_MISSING, \
                "성공한 빈 레지스트리를 미측정으로 접었다(전원 주소 미해소여야 한다): %s" % _rc_empty
            assert "레지스트리 미측정" not in _eb.getvalue(), \
                "측정된 빈 집합을 '미측정'으로 고지했다 — 두 사실이 다시 붙었다: %r" % _eb.getvalue()[-200:]
            # 미측정(None)은 초록으로도 적색으로도 접지 않는다 — exit 는 종전대로 0.
            globals()["addr_registry_roles"] = lambda: None
            _nb = io.StringIO()
            with contextlib.redirect_stdout(_nb):
                _rc_none = cmd_check(_CkBare())
            assert _rc_none == CHECK_EXIT_READY and "레지스트리 미측정" in _nb.getvalue(), \
                "레지스트리 미측정을 결손으로 접었거나 고지하지 않았다: %s" % _rc_none
            assert "READY" not in _jout, "--json stdout 에 사람용 산문이 섞였다(기계 소비 파손)"
            _pl = json.loads(_jout)               # 1줄 JSON — 산문 혼입이면 여기서 죽는다
            assert _pl["exit"] == 0 and _pl["ready"] is True and _pl["awake"] is True, \
                "payload 2축이 정상 팀을 정확히 말하지 않는다: %r" % (_pl,)
            assert _pl["awake_pending"] == [] and _pl["axis"] is True, \
                "축 on 인데 awake_pending 이 빈 목록이 아니다: %r" % (_pl,)
            assert "LLM orchestrating READY" in _hout, \
                "사람용 경로의 READY 문안이 사라졌다(디렉티브 5곳·preflight C03 핀 파손)"
            # ★exit 2(판정 불가)도 `--json` 이면 JSON 이어야 한다 — 여기만 산문이면 소비자의
            #   json.loads 가 **데몬 소실 순간에** 죽는다(진단이 가장 필요한 순간).
            #   그리고 exit 2 는 노드에 대해 아무것도 말하지 않으므로 전 판정 필드가 null 이다
            #   (ready=false 로 두면 '재어 보니 안 섰다'는 없는 측정을 지어내는 것이다).
            globals()["cys_status"] = lambda: None
            _nb, _neb = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(_nb), contextlib.redirect_stderr(_neb):
                _rc_n = cmd_check(_CkJson())
            _npl = json.loads(_nb.getvalue())
            assert _rc_n == 2, "데몬 소실인데 exit 2 가 아니다(판정 불가↔미기동 오귀속)"
            assert _npl["exit"] == 2 and _npl["ready"] is None \
                and _npl["awake"] is None and _npl["verdicts"] is None, \
                "exit 2 payload 가 없는 측정을 지어냈다: %r" % (_npl,)
            assert "cys ping" in _neb.getvalue(), \
                "판정 불가 처방(`cys ping`)이 사라졌다 — 조용한 강등"
            _nb2 = io.StringIO()
            with contextlib.redirect_stdout(_nb2):
                _rc_n2 = cmd_check(_CkBare())
            assert _rc_n2 == 2 and "cys ping" in _nb2.getvalue(), \
                "사람용 exit 2 문안이 stdout 에서 사라졌다(종전 계약 파손)"
            globals()["cys_status"] = lambda: _st_ok
            # ⓔ 롤백 1지점 — 마스터·축 **각각 하나**로 종전 1축 판정으로 복귀한다
            for _knob in (BOOT_GATES_ENV, AWAKE_AXIS_ENV):
                os.environ[_knob] = "0"
                try:
                    assert awake_axis_enabled() is False, "%s=0 이 축을 끄지 못한다" % _knob
                    _voff, _ = check_verdicts(_st(_base), detect=_yes, agents=_synth)
                    assert _voff == {r: {k: x for k, x in v.items()
                                         if k not in ("ready", "awake")}
                                     for r, v in _v3.items()}, \
                        "%s=0 의 판정 dict 가 종전 모양과 다르다(되돌림이 참이 아니다)" % _knob
                    _axoff = verdict_axes(_voff)
                    assert _axoff["awake"] is None and _axoff["awake_pending"] is None, \
                        "축 off 에서 awake 가 None(미측정)이 아니다 — []·False 는 거짓 초록이다"
                    assert _axoff["ready_missing"] == _ax["ready_missing"], \
                        "%s=0 이 ready 축까지 흔들었다(축 노브의 교차 오염)" % _knob
                    _doff = _shared_verdict_deficit(_st_ok, requery=lambda: _st_ok, tick_s=0,
                                                    detect=_yes, agents=_synth)
                    assert tuple(_doff) == tuple(_d), \
                        "축 on/off 로 결손 판정이 달라졌다(1단 무동작 계약 위반): %r" % (_doff,)
                    _jb2 = io.StringIO()
                    with contextlib.redirect_stdout(_jb2):
                        _rc2 = cmd_check(_CkJson())
                    _pl2 = json.loads(_jb2.getvalue())
                    assert _rc2 == _rc_j and _pl2["exit"] == 0, \
                        "%s=0 이 exit 계약을 흔들었다(롤백이 기저보다 파괴적)" % _knob
                    assert _pl2["awake"] is None and _pl2["awake_pending"] is None \
                        and _pl2["axis"] is False, \
                        "%s=0 인데 payload 가 축을 측정한 것처럼 말한다: %r" % (_knob, _pl2)
                finally:
                    os.environ.pop(_knob, None)
            assert awake_axis_enabled() is True, "킬스위치 복원 실패(검체 오염)"
        finally:
            globals().update(_globals_prev)
            for _k, _v in _axis_prev.items():
                if _v is None:
                    os.environ.pop(_k, None)
                else:
                    os.environ[_k] = _v
        # A12 exit 분류
        assert classify_call_exit(0)[0] == EXIT_CLASS_OK, "rc0 이 ok 아님"
        assert classify_call_exit(2)[0] == EXIT_CLASS_PERMANENT, "exit 2 가 영구 실패 아님"
        assert classify_call_exit(127)[0] == EXIT_CLASS_PERMANENT, "exit 127 이 영구 실패 아님"
        assert classify_call_exit(124)[0] == EXIT_CLASS_TRANSIENT, "exit 124 가 재시도 대상 아님"
        assert classify_call_exit(1)[0] == EXIT_CLASS_TRANSIENT, "exit 1 이 재시도 대상 아님(보수 이탈)"
        assert "재시도는 무의미" in classify_call_exit(127)[1], "영구 실패에 재시도 금지 처방 누락"
        assert _boot_node_outer_timeout() >= 100, "boot_node 외부 상한이 비정상(예산 파생 실패)"

        # ── (부트 v2 §2-9) exit 표 보존 · ACK 축 · 주소 게이트 (A1) ──
        assert (CHECK_EXIT_READY, CHECK_EXIT_MISSING, CHECK_EXIT_UNJUDGEABLE,
                CHECK_EXIT_ACK_PENDING, CHECK_EXIT_USAGE) == (0, 1, 2, 12, 64), \
            "check exit 표 값 드리프트(명세 §4 잠근 표)"
        # ★사용 오류(64)와 판정 불가(2)는 **다른 사건**이다 — 처방이 정반대라 코드가 갈려야 한다.
        assert classify_call_exit(CHECK_EXIT_USAGE)[0] == EXIT_CLASS_PERMANENT, \
            "exit 64 가 영구 실패로 분류되지 않는다(오타에 24회 재시도)"
        assert "ping" not in classify_call_exit(CHECK_EXIT_USAGE)[1] or \
            "처방이 아니다" in classify_call_exit(CHECK_EXIT_USAGE)[1], \
            "사용 오류에 데몬 처방(`cys ping`)이 붙었다 — 처방 오귀속"
        assert "판정 불가" in classify_call_exit(2)[1], "exit 2 의 의미가 '판정 불가'가 아니다"
        assert issubclass(UsageExitParser, argparse.ArgumentParser), "파서 계약 파손"
        # ★사용 오류 64 는 **`check` 한정**이다(R2 codex #3). R1 구현은 최상위 파서를 갈아
        #   `review-prompt` 등 비-check 명령의 종전 2 까지 64 로 바꿨다 — 범위 밖 계약 변경이다.
        assert usage_exit_code(["check"]) == CHECK_EXIT_USAGE \
            and usage_exit_code(["check", "--x"]) == CHECK_EXIT_USAGE, "check 사용 오류가 64 가 아니다"
        assert usage_exit_code(["review-prompt", "--x"]) == 2 \
            and usage_exit_code(["task-prompt"]) == 2 and usage_exit_code(["nosuchcmd"]) == 2, \
            "비-check 명령의 종전 exit 2 를 뺏었다(R2 #3 회귀)"
        assert usage_exit_code(["--x"]) == 2 and usage_exit_code([]) == 2, \
            "서브커맨드가 없는 최상위 오타는 종전 2 다"
        _v_ok = {"cso": {"satisfied": True, "filler": "cso"},
                 "reviewer-gemini": {"satisfied": True, "filler": "reviewer-gemini"}}
        _rost = [{"role": "reviewer-gemini"}]
        # ① 축 off(구 데몬 = boot_v2_enabled 키 부재) → 전부 None. 빈 목록이면 '거짓 초록'.
        _a = ack_axis({"surfaces": []}, _v_ok, _rost)
        assert _a == {"axis": False, "pending": None, "ok": None, "unmeasured": None}, \
            "축 off 인데 ACK 가 측정된 것처럼 접혔다: %r" % (_a,)
        assert check_exit_code({"ready_missing": []}, _a) == CHECK_EXIT_READY, "축 off 에서 12 유출"
        # ② 축 on · 행에 ack 필드 없음 → unmeasured(=pending 아님). exit 은 종전 0.
        _st_on = {"boot_v2_enabled": True,
                  "surfaces": [{"role": "cso"}, {"role": "reviewer-gemini"}]}
        _a = ack_axis(_st_on, _v_ok, _rost)
        assert _a["axis"] and _a["unmeasured"] == ["reviewer-gemini"] and _a["pending"] == [], \
            "ack 필드 부재를 미확인으로 오접음: %r" % (_a,)
        assert check_exit_code({"ready_missing": []}, _a) == CHECK_EXIT_READY, "미측정이 12 로 승격"
        # ③ ack_nonce_ok=None(3상의 셋째) 도 미측정이다.
        _st_null = {"boot_v2_enabled": True,
                    "surfaces": [{"role": "reviewer-gemini", "ack_nonce_ok": None}]}
        assert ack_axis(_st_null, _v_ok, _rost)["unmeasured"] == ["reviewer-gemini"], \
            "ack_nonce_ok=null 을 false 로 접음(BLOCK-4 형)"
        # ④ ack_nonce_ok=False → pending → 12. True → ok → 0.
        _st_p = {"boot_v2_enabled": True,
                 "surfaces": [{"role": "reviewer-gemini", "ack_nonce_ok": False}]}
        _a = ack_axis(_st_p, _v_ok, _rost)
        assert _a["pending"] == ["reviewer-gemini"] and _a["ok"] == [], "pending 판정 실패: %r" % (_a,)
        assert check_exit_code({"ready_missing": []}, _a) == CHECK_EXIT_ACK_PENDING, "12 미발화"
        # ⑤ ready 미달이면 ACK 가 pending 이어도 **1 이 이긴다**(축 계급 역전 금지).
        assert check_exit_code({"ready_missing": ["cso"]}, _a) == CHECK_EXIT_MISSING, "축 계급 역전"
        _st_ok = {"boot_v2_enabled": True,
                  "surfaces": [{"role": "reviewer-gemini", "ack_nonce_ok": True}]}
        assert ack_axis(_st_ok, _v_ok, _rost)["ok"] == ["reviewer-gemini"], "ok 판정 실패"
        # ⑥ 마스터 킬스위치(CYS_BOOT_GATES=0)가 축을 끈다.
        _prev = os.environ.get(BOOT_GATES_ENV)
        try:
            os.environ[BOOT_GATES_ENV] = "0"
            assert ack_axis(_st_p, _v_ok, _rost)["axis"] is False, "킬스위치가 ACK 축을 못 끈다"
        finally:
            if _prev is None:
                os.environ.pop(BOOT_GATES_ENV, None)
            else:
                os.environ[BOOT_GATES_ENV] = _prev
        # ⑦ ready 미충족 좌석의 ACK 는 세지 않는다(처방 겹침 방지).
        _v_absent = {"reviewer-gemini": {"satisfied": False, "filler": None}}
        assert ack_axis(_st_p, _v_absent, _rost) == {"axis": True, "pending": [], "ok": [],
                                                     "unmeasured": []}, "부재 좌석을 pending 계상"
        # ⑧ 처방은 **실재 명령**이다(없는 --verify 를 내지 않는다).
        _rem = ack_remedy(["reviewer-gemini"])
        assert "--verify" not in _rem and "javis_boot_node.py --role reviewer-gemini" in _rem, \
            "거짓 처방(존재하지 않는 플래그): %r" % _rem
        # ⑨ 주소 resolve 게이트 — 좌석은 satisfied 인데 데몬 표에 그 role 행이 없다.
        assert addr_unresolved_roles({"cso"}, _v_ok) == ["reviewer-gemini"], "주소 게이트 미발화"
        assert addr_unresolved_roles({"cso", "reviewer-gemini"}, _v_ok) == [], "주소 있는데 오판"
        # ★미측정(None)은 결손이 아니다 — 재지 못한 것을 적색으로 접지 않는다.
        assert addr_unresolved_roles(None, _v_ok) == [], "미측정을 주소 미해소로 접었다"
        _m = mark_addr_unresolved(_v_ok, ["reviewer-gemini"])
        assert _m["reviewer-gemini"]["satisfied"] is False and _v_ok["reviewer-gemini"]["satisfied"] \
            is True, "mark_addr_unresolved 가 입력을 변조했다(순수성 위반)"
        assert "addr_unresolved" in _m["reviewer-gemini"]["why"], "사유 라벨 누락"
        assert verdict_axes(_m)["ready_missing"] == ["reviewer-gemini"], "주소 미해소가 exit 1 로 안 접힘"
        # ⑩ `--json` payload — 기존 13필드 **전부 보존** + ack 1개 추가(계약 추가-only).
        _base13 = {"schema", "exit", "axis", "ready", "ready_missing", "gated", "awake",
                   "awake_pending", "required", "verdicts", "roster", "optional", "why"}
        _pl = _check_payload(_v_ok, _rost, {}, verdict_axes(_v_ok), _a, None)
        assert _base13 <= set(_pl), "13필드 중 누락: %s" % (_base13 - set(_pl))
        assert set(_pl) - _base13 == {"ack"}, "추가 필드가 ack 하나가 아니다: %s" % (set(_pl) - _base13)
        assert _pl["exit"] == CHECK_EXIT_ACK_PENDING, "payload exit 이 12 를 못 싣는다"
        _un = _check_unknown_payload("x")
        assert _base13 <= set(_un) and _un["exit"] == CHECK_EXIT_UNJUDGEABLE and _un["ack"] is None, \
            "판정불가 payload 계약 파손(exit 2 보존·ack null)"
    except AssertionError as e:
        print("javis_orchestra self-test FAIL: %s" % e, file=sys.stderr)
        return 1
    print("javis_orchestra self-test OK (W2: PLAN 정책열·slot_satisfied 3케이스·check_verdicts "
          "강등라벨·A12 exit 분류 + U-25 완주 2축(ready 별칭 불변·awake 관측·축 집계·"
          "결손 2원소 호환[합성 3원소 표본]·check --json·마스터/축 롤백 2노브) + "
          "부트v2 A1(exit 표 0/1/2/12/64 · 사용오류↔판정불가 분리 · ACK 축 3상[off·미측정·pending/ok] · 축 계급 · "
          "킬스위치 · 실재 처방 · 주소 resolve 게이트 4케이스 · payload 13필드 보존+ack) + "
          "4종 노드·라운드 상한·경로 탈출방지·제약 주입·"
          "4규칙 티켓 주입·do/don't 무접촉·파싱·셀 새니타이즈·무음실패 카탈로그·전제지식 주입·매니페스트 배선)")
    return 0


def main():
    # preflight 호환: `--self-test`는 subcommand 없이도 동작해야 한다(가로채기).
    if "--self-test" in sys.argv:
        return cmd_self_test(None)
    # ★B18(H-DOC-2): 훅 note·문서가 인용할 팀 구성 1줄. subcommand 공간을 늘리지 않고
    #   `--self-test` 와 동일한 가로채기 관례를 쓴다(javis_budget --note-check-window 대칭).
    if "--note-team-roster" in sys.argv:
        print(team_roster_note())
        return 0
    # ★사용 오류 exit: 최상위·비-check 서브커맨드는 **종전 argparse 2** 그대로이고 `check` 하나만
    #   64 다(명세 §4 잠근 exit 표 · R2 codex #3 — 규칙 정본은 `usage_exit_code`).
    ap = UsageExitParser(description="LLM 오케스트레이션 결정론 도구(앵커4)")
    sub = ap.add_subparsers(dest="cmd", required=True)

    ck = sub.add_parser("check", help="4종 의무 노드 생존 판정")
    ck.add_argument("--json", action="store_true",
                    help="완주 2축(ready ∧ awake)을 stdout 에 1줄 JSON 으로 출력(U-25 1단 — "
                         "관측 전용: exit 계약 무변경 · 사람용 산문 미출력). awake·awake_pending "
                         "이 null 이면 미측정(축 off·구 팩 스큐)이지 '각성 없음'이 아니다")

    br = sub.add_parser("boot-reviewers",
                        help="리뷰어(agy·codex) 감지→기동. 미감지/각성실패 시 Claude 대체로 자동 폴백(멈춤 없음)")
    br.add_argument("--plan", action="store_true", help="기동 없이 감지 결과 로스터만 출력(dry-run)")

    rp = sub.add_parser("review-prompt", help="제약 포함 리뷰 의뢰 프롬프트 생성")
    rp.add_argument("--task", required=True)
    rp.add_argument("--scope", required=True, help="검토 대상 파일/범위")
    rp.add_argument("--reviewer", choices=["gemini", "codex"], default=None)
    rp.add_argument("--round", type=int, default=1)
    rp.add_argument("--success", default=None,
                    help="평가 기준(구현 위임과 동일 — 리뷰어에게도 같은 기준 투입, N3 양방향)")
    rp.add_argument("--manifest", default=None,
                    help="워크플로우 매니페스트 경로 — 단계 평가기준·review_focus를 리뷰 프롬프트에 주입(D4·명시 --success 우선)")
    rp.add_argument("--phase", default=None, help="매니페스트 단계 id (--manifest와 함께·D4)")
    rp.add_argument("--reviewer-role", dest="reviewer_role",
                    choices=["reviewer1", "reviewer2"], default="reviewer1",
                    help="앵커 역할(T1·A2): reviewer1=적대검증(기각 이력=반박 조건부 필터) · "
                         "reviewer2=감사(기각 이력=면역 아닌 감사 자료)")
    rp.add_argument("--slug", default=None,
                    help="handoff 슬러그 접두 우선 필터(T1 기각 재주입 — 같은 작업 우선)")
    # ★0.15.0 T10: CLI 호출만 verdict 폴더를 만든다(in-process 호출 — self-test — 은 쓰지 않는다).
    rp.set_defaults(prepare_verdict_dir=True)

    tp = sub.add_parser("task-prompt", help="생존 게이트 + 절대 강조 4규칙 포함 위임 티켓 생성")
    tp.add_argument("--task", required=True)
    tp.add_argument("--scope", required=True, help="작업 대상 파일/범위")
    tp.add_argument("--success", default=None, help="성공 기준 (완료 보고의 검증 기준)")
    tp.add_argument("--to", default="worker", help="위임 대상 역할 (기본 worker)")
    tp.add_argument("--surface", default=None,
                    help="수신 surface — <lane>/surface:N (또는 <lane>/N · lane = base | dept 이름) 이면 그 레인이 이 데몬일 때만 생존 게이트가 그 행을 잰다(죽었거나 없으면 거부). 맨 N·surface:N·다른 레인은 surface 번호가 데몬마다 겹치므로 판정하지 않고 liveness UNVERIFIED 를 stderr·티켓 머리에 싣는다(거부 없음·역할 기반 todo 우회 없음 · 0.14.56 PKG-3A M2). 티켓의 todo 는 수신 좌석의 `cys todo-path` 가 산출한다(0.14.56 #6). 미지정이면 0.14.55 그대로(--to 역할의 산 좌석 아무나 · 발부자 절대경로)")
    tp.add_argument("--output-format", default=None,
                    help="산출 형식·구조 (W8 4-part output-format 슬롯 — 예: 'JSON {필드}', '마크다운 표', '보고서 PDF')")
    tp.add_argument("--requires-skills", default=None,
                    help="전제 스킬(쉼표 구분) — 티켓에 읽기순서 블록 주입(D6 progressive disclosure)")
    tp.add_argument("--related-memory", default=None,
                    help="전제 증류 memory 슬러그(쉼표 구분) — MEMORY.md 색인 해소·미해소 인라인 표기(D6)")
    tp.add_argument("--manifest", default=None,
                    help="워크플로우 매니페스트(workflow.json) 경로 — 단계 success_criteria를 --success로 주입(D4·명시 --success 우선)")
    tp.add_argument("--phase", default=None, help="매니페스트 단계 id (--manifest와 함께·D4)")
    tp.add_argument("--dont", default=None,
                    help="무접촉(do-not-touch) — 워커가 절대 수정·삭제·리팩터·포맷하지 말 "
                         "파일/영역(외과적 변경 음의 경계·4대 행동지침③). 미지정 시 티켓 byte-동일")
    # 작업 지침 R4·R6·R7·R11 선택 플래그 — 지정할 때만 티켓에 한 줄. 필수 아님.
    tp.add_argument("--inputs", default=None,
                    help="넘겨받는 입력 — 설명이 아니라 그것 자체(파일 경로·원문 인용·오류 출력)와 미리 정한 선호. "
                         "미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--check", default=None,
                    help="받는 좌석이 직접 돌려 통과·실패를 읽을 검사와 기대 결과(예: '<명령> 이 rc 0'). "
                         "미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--evidence", default=None,
                    help="완료 보고에 담을 증거(예: 돌린 명령과 그 출력, 비교한 두 값). 티켓에 싣는 문구다 — 장부의 "
                         "done 증거는 javis_task.py set-status 의 같은 이름 플래그가 받는다. 미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--stops-at", default=None,
                    help="무인 실행(지켜보는 사람이 없는 실행)이 멈추는 조건(턴·비용·계정 한도 등). "
                         "미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--result-to", default=None,
                    help="무인 실행의 결과를 보낼 곳. 미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--waits-for-owner", default=None,
                    help="무인 실행에서 오너 확인 전에는 하지 않을 일(되돌릴 수 없는 일 등). "
                         "미지정·빈 값이면 티켓 byte-동일")
    tp.add_argument("--tier", default=None,
                    help="권장 실행 등급 정보 1줄 주입(trivial/standard/heavy — 강제 아님·R2 1단계·"
                         "javis_route suggested_node와 정합). 미지정 시 티켓 byte-동일")
    tp.add_argument("--probes", default=None,
                    help="이 태스크의 필수 probe 목록(쉼표 구분 — 예: 'submit,artifact'). 지정 시 "
                         "티켓에 done 전 각 probe PASS 영수증 필수 블록 삽입(P3 · 설계 §2.2·§4 컴포넌트 C·"
                         "javis_actprobe.py 대조). 미지정 시 블록 부재 → 티켓 byte-동일(하위호환)")
    tp.add_argument("--task-id", dest="task_id", default=None,
                    help="장부(javis_task.py) 태스크 id — 지정 시 티켓의 E1·P3 플레이스홀더"
                         "(<id>·<task-id>)를 실 id 로 확정하고 증거 경로도 그 id 로 박는다(PREP #10). "
                         "미지정 시 티켓은 종전과 byte-동일이고 stderr 로 1줄 고지한다.")
    tp.add_argument("--repair", default=None,
                    help="수리 티켓(R-<숫자>) — 작업 배정 관문이 보류여도 낸다(0.15.0 · RULINGS H3/I1). 일반 작업에는 쓰지 마라")
    tp.add_argument("--merge", default=None,
                    help="병합 티켓(R-<숫자>) — 이 부서의 충돌을 맞출 수리 명령 줄(--files·--trigger 포함)을 티켓에 싣는다(H8 · R1)")
    tp.add_argument("--owner-token", dest="owner_token", default=None,
                    help="주인 지시 표(ot-…) — 티켓에 '주인 지시 표: <ot-…> (규칙 문서 <경로>)' 한 줄을 싣는다(C10 · 수리 티켓)")
    tp.add_argument("--owner-token-path", dest="owner_token_path", default=None,
                    help="주인 지시 표의 규칙 문서 경로(생략 시 수리 장부의 표 기록에서 읽는다)")
    tp.add_argument("--no-survival-gate", action="store_true",
                    help="생존 게이트 생략(D5 일회용 fresh 경로 — 워커 surface가 실행 시점에 생성될 때만). "
                         "평시 위임엔 쓰지 마라(상시 워커 생존 확인이 안전).")
    tp.add_argument("--graph", default=None,
                    help="the work's task graph: a work id (<pack>/round/graphs/<id>.tg) or an absolute path; with --node. "
                         "Refused when the graph or node is missing, the graph has a cycle, or a flag on this node is "
                         "unruled (javis_taskgraph.py). Without it the ticket is a 1-node graph and is unchanged")
    tp.add_argument("--node", default=None, help="this ticket's node id in --graph (the ticket then carries its NEEDS / "
                                                 "NEEDED BY / SEAT ORDER / ORDER lines)")

    pp = sub.add_parser("phase-plan",
                        help="Task를 자기완결 Phase 티켓으로 분해 (영상 N6 — Task/Phase 순차)")
    pp.add_argument("--task", required=True)
    pp.add_argument("--phases", required=True, help="세미콜론 분리 Phase 이름들 (예: \"설계;구현;검증\")")
    pp.add_argument("--scope", required=True, help="작업 대상 파일/범위")
    pp.add_argument("--success", default=None, help="성공 기준 (각 Phase 티켓에 동일 투입)")
    pp.add_argument("--to", default="worker", help="위임 대상 역할 (기본 worker)")
    pp.add_argument("--requires-skills", default=None,
                    help="전제 스킬(쉼표 구분) — 각 Phase 티켓에 주입(D6)")
    pp.add_argument("--related-memory", default=None,
                    help="전제 memory 슬러그(쉼표 구분) — 각 Phase 티켓에 주입(D6)")
    pp.add_argument("--dont", default=None,
                    help="무접촉(do-not-touch) — 각 Phase 티켓에 음의 경계 주입(외과적 변경·"
                         "4대 행동지침③). 미지정 시 티켓 byte-동일")
    pp.add_argument("--repair", default=None,
                    help="수리 티켓(R-<숫자>) — 작업 배정 관문이 보류여도 낸다(0.15.0 · RULINGS H3/I1/Q4)")
    pp.add_argument("--graph", default=None,
                    help="the work's task graph (work id or absolute path), with --node: one check for the node; its "
                         "node lines go into the plan header and the PHASE index (javis_taskgraph.py)")
    pp.add_argument("--node", default=None, help="this plan's node id in --graph")

    ri = sub.add_parser("round-init"); ri.add_argument("--task", required=True)
    rl = sub.add_parser(
        "round-log",
        help="라운드 장부에 평가자 행 기록(정체 종결 게이트 포함)",
        description="라운드 행을 기록한다. **exit 계약**: 0=기록됨 · 1=기록됐고 기계검증 실패 · "
                    "2=거부(**장부 행이 남지 않았다** — 사이드카에 짝 없는 고아 결속이 남을 수는 "
                    "있으나 행 서수·행 식별자 대조에서 증거로 쓰이지 않는다) · "
                    "%d=정체 종결로 새 라운드 거부(`--override \"<사유>\"` 로만 재개) · "
                    "%d=**기록 여부 불확정**(쓰기 오류 + 되읽기 실패 — 눈으로 확인하라). "
                    "리뷰어 행의 기록값 칸에는 증거 식별자 `vj:<sha256 앞 %d자>` 가 들어간다"
                    "(등급이 아니라 그 행이 어느 verdict 파일로 났는지의 표식)."
                    % (ROUND_LOG_EXIT_STAGNATION, ROUND_LOG_EXIT_UNKNOWN, ROW_TOKEN_HEX))
    rl.add_argument("--task", required=True); rl.add_argument("--round", type=int, required=True)
    rl.add_argument("--evaluator", required=True)   # --score 제거: §6-4 점수 금지 · §9-7-2 부수 1
    rl.add_argument("--verdict", default="")
    rl.add_argument("--from-cmd", dest="from_cmd", default=None,
                    help="기계검증 명령을 직접 실행해 exit code로 verdict 자동 기록"
                         "(machine 평가자 권장 — 전사 없는 producer≠evaluator 경로)")
    rl.add_argument("--verdict-json", dest="verdict_json", default=None,
                    metavar="<경로>",
                    help="★G8 리뷰어(gemini/agy/codex) 행 필수 — javis_verdict 스키마 통과 "
                         "verdict JSON **경로 하나**(미통과·부재 시 기록 거부, SKIP 행만 예외). "
                         "기록 시 path+sha256+행 서수가 사이드카에 결속된다(WP-6 정체 판정 증거). "
                         "주의: `round-status --verdict-json` 은 문법이 다르다"
                         "(`<라운드>:<평가자>:<경로>` 재지정)")
    rl.add_argument("--override", default=None,
                    help="★WP-6 stop_reason=stopped_stagnation(정체 종결) 이후의 **명시 재개** — "
                         "사유 문자열 필수. 없으면 새 라운드 기록은 exit %d 로 거부된다. "
                         "재개는 장부(표시줄)와 사이드카(정본)에 기록된다"
                         % ROUND_LOG_EXIT_STAGNATION)
    rs = sub.add_parser("round-status",
                        help="라운드 현황 + 종료 사유(stop_reason) 결정론 판정",
                        description="라운드 현황과 **종료 사유**를 낸다 — "
                                    "stop_reason ∈ accepted | stopped_budget | "
                                    "stopped_stagnation | needs_investigation | open. "
                                    "stopped_stagnation 은 종결이며 minor 는 백로그로 인계한다"
                                    "(종결 ≠ 합격). 읽기 전용 — 장부·사이드카에 쓰지 않는다.")
    rs.add_argument("--task", required=True)
    rs.add_argument("--verdict-json", dest="verdict_json", action="append", default=None,
                    metavar="<라운드>:<평가자>:<경로>",
                    help="정체(stop_reason) 판정 증거 파일 재지정 — `<라운드>:<평가자>:<경로>` "
                         "형태로 반복 지정(round-log 의 같은 이름 플래그와 **문법이 다르다**). "
                         "round-log 가 남긴 결속(sha256)과 **같은 파일**일 때만 쓰인다(임의 파일로 "
                         "종결을 살 수 없다). 결속 없는 지정은 note 1줄과 함께 무시된다. "
                         "★이 재지정은 **이 조회 한정**이다 — 집행(round-log)까지 옮기려면 "
                         "`round-relocate`")

    rr = sub.add_parser("round-relocate",
                        help="증거 결속의 내구 재배치 — 같은 sha 의 파일로 결속 경로를 옮긴다",
                        description="verdict JSON 을 옮긴 뒤 **결속 자체**를 새 경로로 옮긴다. "
                                    "sha256 이 같은 파일일 때만 허용된다(이사이지 재평가가 아니다). "
                                    "round-status 의 `--verdict-json` 은 그 조회 한 번뿐이라, "
                                    "이 명령 없이는 status(판정)와 round-log(집행)가 갈린다.")
    rr.add_argument("--task", required=True)
    rr.add_argument("--round", type=int, required=True)
    rr.add_argument("--evaluator", required=True, help="리뷰어 축(gemini/agy/codex)")
    rr.add_argument("--path", required=True, help="옮긴 verdict JSON 의 새 경로")

    gs = sub.add_parser("gate-status", help="자율주행 축1 — 4자 수렴 결정론 판정")
    gs.add_argument("--task", required=True)
    gs.add_argument("--round", type=int, default=None, help="생략 시 최신 라운드")

    sub.add_parser("next-action", help="자율주행 축3 — SESSION_STATE 다음 액션 큐 첫 미완 항목")

    sfc = sub.add_parser("silent-failure-catalog",
                         help="무음실패 카탈로그(D5) 런타임 재생성 — pack/round/SILENT_FAILURE_CATALOG.md")
    sfc.add_argument("--check", action="store_true",
                     help="재생성 없이 디스크 카탈로그가 SILENT_FAILURES와 정합인지 드리프트 검사(불일치=exit 1)")

    ch = sub.add_parser("channel-health",
                        help="콘텐츠 채널 per-channel 헬스(OPP-02) — 노드 check 의 짝(콘텐츠 채널 도달성)")
    ch.add_argument("--json", action="store_true", help="기계판(verdict 배열) — 기본은 silence-first")
    ch.add_argument("channels", nargs="*", help="부분집합(예: reddit x). 비우면 전체")

    sub.add_parser("guard-master-claim",
                   help="Fix2' misrouted-master 부트 가드 — claim-role master 직전 결정론 선검사"
                        "(surface id env 미설정=PASS·타 master 보유=exit 9)")

    args = ap.parse_args()
    return {
        "check": cmd_check,
        "boot-reviewers": cmd_boot_reviewers,
        "review-prompt": cmd_review_prompt,
        "task-prompt": cmd_task_prompt,
        "phase-plan": cmd_phase_plan,
        "round-init": cmd_round_init,
        "round-log": cmd_round_log,
        "round-status": cmd_round_status,
        "round-relocate": cmd_round_relocate,
        "gate-status": cmd_gate_status,
        "next-action": cmd_next_action,
        "silent-failure-catalog": cmd_silent_failure_catalog,
        "channel-health": cmd_channel_health,
        "guard-master-claim": cmd_guard_master_claim,
    }[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
