#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
javis_phoenix.py — 불사조(무손실 복원) Phase 2: 부활 저널 상태머신 MVP (M1 단일 게이트)

설계 근거: _round/ZERO_LOSS_RESTORE_DESIGN.md §9.4-2 · §11(M1/M5/M9) · §10(운영 수칙)
원칙(P2 재사용 제1원칙): 신규 부활 엔진을 만들지 않는다 — 기존 프리미티브
  (cys restore · node-recover · watch · reinject · attest · javis_state_snapshot)를
  '단계별 저널 상태머신'으로 접착만 한다. 이 파일이 더하는 것은 저널·재개·정직한
  라벨(M9)·회로차단기(M5)·조정 패스(B1)라는 '얇은 접착층'뿐이다.

핵심 안전 성질(설계 §11):
  · M9 정직한 상태 enum: 부활 결과는 VERIFIED / UNVERIFIED / FAILED 로만 분리 출력한다.
    - resume된 세션의 실제 session_id 를 topology 기록과 대조해 일치할 때만 VERIFIED.
    - 미검증 복원은 "성공(success)" 문자열을 절대 출력하지 않는다. "무출력=성공" 해석 금지.
    - (§10.2 조용한 오복원: 엉뚱한 세션에 붙고 성공 로그를 남기는 것이 명백한 실패보다 위험.)
  · M5 크래시 루프 회로차단기: T분 내 N회 부활 시도 → 차단기 OPEN → 직전 세대 롤백 제안
    → 정지 + 알림. (차단기 자신의 사망=폭주 방향이므로 meta-drill로 시험한다.)
  · P4 단계별 저널: 생성→기동(ready)→resume→디렉티브 주입(reinject)→G2 ack→검증(verify)의
    각 단계를 저널에 기록하고, 중단 시 완료 단계는 skip하고 미완 단계부터 재개한다.
    dedup 키 = (role, ticket_id) — role당 복수 워커 정책과 충돌하지 않게 티켓 ID를 포함한다.

라이브 게이트(제품 기본값 — 상시 라이브·기본 허용·명시적 opt-out):
  저널·산출은 항상 소켓의 상태 디렉터리 하위 'phoenix/'에만 쓴다(라이브 상태 파일 자체는 무접촉).
  기본값 = 라이브 허용(불사조 가동 시작·상시 라이브 고정). opt-out `PHOENIX_FORBID_LIVE=1` 일 때만
  라이브 상태 디렉터리 대상 실행을 거부한다(격리 하네스·순수 개발 재현용). 레거시 `PHOENIX_ALLOW_LIVE`
  는 더 이상 필요 없다(설정돼 있어도 무해하게 무시). 개발·검증은 여전히 격리 하네스 소켓(--socket)을 쓴다.

spawn(생성) 백엔드 2종:
  · production(기본): `cys restore` — 실제 죽은 역할을 topology에서 일괄 재기동(실 프리미티브 재사용).
  · surrogate(--stub / 하네스): `cys new-surface` + 경량 stub 에이전트. 실 claude/agy/codex를
    스폰하지 않고(토큰0·자원 안전) 저널·M9·M5·B1 기계를 격리에서 증명한다. surrogate의
    session_id 대조로 M9의 VERIFIED/UNVERIFIED 두 라벨을 정직하게 재현한다.

서브커맨드:
  status     — 저널·신뢰 상태(GREEN/AMBER/RED 개념)·회로차단기 상태를 정직하게 출력(무변경)
  restore    — 부활 저널 상태머신 실행(재개 가능). --stub 이면 surrogate 백엔드.
  reconcile  — B1 조정 패스: topology 위임 대장 vs 실측(surface·WORKER_TODO) 대조·불일치 보고
  drill      — 하네스에서 완료 기준 drill(중단→재개·M9·M5) 자체 실행용 헬퍼(무손실 하네스가 호출)
  gen-manual — 세대 스냅샷에 '독립 수동 복원 스크립트'(데몬/hook 비의존 평문) 동봉(⑥·M1 출하조건)
  gen-protect— M4 역할기반 쓰기보호 스크립트 생성(기본 DRY-RUN — 라이브 파일에 적용하지 않음)
  deploy     — Phase 3로 연기(quiescent→스냅샷→적용→drill 내장). 지금은 안내만 출력.
"""

import argparse
import atexit
import glob
import json
import locale
import math
import os
import re
import shutil
import signal
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
import threading
import time

HOME = os.path.expanduser("~")

# 플랫폼 분기(Windows 패리티) — 상태 디렉터리·소켓 규약이 Rust(src/lib.rs·state.rs)와 정합해야 한다.
IS_WINDOWS = os.name == "nt"


def _live_state_dir():
    """라이브 상태 디렉터리 — unix: ~/.local/state/cys · Windows: %LOCALAPPDATA%\\cys
    (Rust cys::socket_path / state.rs state_dir 의 기본 데몬 규약과 정합)."""
    if IS_WINDOWS:
        base = os.environ.get("LOCALAPPDATA") or os.path.join(HOME, "AppData", "Local")
        return os.path.realpath(os.path.join(base, "cys"))
    return os.path.realpath(os.path.join(HOME, ".local", "state", "cys"))


LIVE_STATE = _live_state_dir()

# 부활 저널의 단계(P4) — 순서 고정
STAGES = ["spawn", "ready", "resume", "reinject", "g2_ack", "verify"]

# M5 회로차단기 기본 파라미터(환경변수로 격리 drill에서 조정 가능)
BREAKER_N = int(os.environ.get("PHOENIX_BREAKER_N", "3"))       # T분 내 N회
BREAKER_T = int(os.environ.get("PHOENIX_BREAKER_T", "300"))     # T초 창

# ★Phase 6: boot-epoch 세대 태그(DRILL_LIVE_2 수리). 데몬 기동마다 바뀌는 식별자(daemon.started_at)를
#   저널 완료 마킹에 붙이고, skip 판정은 '완료 마킹의 epoch == 현재 epoch'일 때만 유효로 본다.
#   재부팅을 넘긴(=이전 세대) 완료 마킹은 stale로 무효화 → 재spawn 대상(잘못-skip 방지).
#   PHOENIX_EPOCH_GATE=0 이면 게이트를 끈다(레거시 동작 — 하네스 A/B 재현 전용, 평시 사용 금지).
EPOCH_GATE = os.environ.get("PHOENIX_EPOCH_GATE", "1") != "0"
_ACTIVE_EPOCH = None  # cmd_restore 시작 시 cys status의 daemon.started_at로 취득

# ★Phase 10: 부활 완결성(retry-until-full) — DRILL_LIVE_3 부분실패(cso 3/4) 수리.
#   대량 동시 스폰 시 한 역할이 readiness 경합/타임아웃으로 미스폰돼도 재시도해 roster 전원 부활까지 COMPLETE.
#   부분 부활 = INCOMPLETE(잔여 역할 정직 명시·escalation). 스폰 후 settle·재시도 backoff 증가로 경합 완화(부활 폭풍 방지).
SPAWN_RETRIES = int(os.environ.get("PHOENIX_SPAWN_RETRIES", "3"))       # 미스폰 역할 재시도 횟수
SPAWN_SETTLE = float(os.environ.get("PHOENIX_SPAWN_SETTLE", "1.0"))     # 스폰 후 surface 등장 정착 대기
SPAWN_BACKOFF = float(os.environ.get("PHOENIX_SPAWN_BACKOFF", "1.5"))   # 재시도 간격 기준(회차마다 증가)

# ★W1/C1 exit code 계약: run_restore 최종 판정 → 프로세스 exit code(P0-1 신호 역전 수리).
#   과거: cmd_restore 는 FAILED 여도 dict 만 return → 프로세스는 항상 exit 0 → cysd 가 완전실패와 성공을
#   구분 불가(exit 1 은 오히려 미포착 예외 crash 때만 나와 신호가 뒤집혀 있었다). 이제 판정을 결정론 exit 로 방출한다.
#   cysd 재시도 정책과 정합: 5(BREAKER)·6(손상/identity)=재시도 금지, 1·3=1회 지연 재시도, 0=성공(재시도 없음).
PHOENIX_EXIT_OK = 0        # VERIFIED · VERIFIED_FRESH · NOOP · LEASE_HELD(멱등 skip — 다른 restore가 담당)
PHOENIX_EXIT_FAILED = 1    # FAILED · INCOMPLETE(재시도 소진 후 미부활) — 재시도 가치 있음
PHOENIX_EXIT_DEGRADED = 3  # UNVERIFIED · DEGRADED(부활은 됐으나 세션 미검증) — 재시도 가치 있음
PHOENIX_EXIT_BREAKER = 5   # BREAKER_OPEN(크래시루프 정지) — 재시도 금지(폭주 방지·사람 승인)
PHOENIX_EXIT_CORRUPT = 6   # 손상 감지 / cys identity 불일치 — 재시도 금지(사람 개입)
CYS_RESTORE_EXIT_BUSY = 75  # A4578 S2 m0: `cys restore` = cys::EXIT_BOOT_BUSY (lib.rs): busy, nothing started, try later


def restore_exit_code(result):
    """run_restore 결과 dict → 프로세스 exit code(C1 계약). 최악 조건 우선(worst-wins):
    실 미부활(INCOMPLETE)이 세션 미검증(UNVERIFIED)보다, 손상/차단기가 그보다 상위다.
    result 가 dict 가 아니면(비정상) 보수적으로 FAILED(1) — 성공 오판 방지.
    ★LEASE_HELD(exit 0): 다른 복원이 `restore.run.lock` 또는 `restore.lease` 를 쥐고 있어 0.5 s 간격으로 4번 시도한 뒤(약 1.5 s · _acquire_lock_file)
    **아무것도 계산하지 않고** 물러났다는 뜻이다 — 복원이 끝났다는 뜻이 아니다. exit 0 만으로는 VERIFIED·NOOP 와
    구별되지 않으므로, 데몬은 `PHOENIX_RESULT_FILE` 에 남긴 판정(cmd_restore)으로 그것을 가려 한 번 재확인한다."""
    if not isinstance(result, dict):
        return PHOENIX_EXIT_FAILED
    verdict = result.get("phoenix_restore")
    completeness = result.get("completeness")
    if result.get("corruption"):
        return PHOENIX_EXIT_CORRUPT
    if verdict == "BREAKER_OPEN":
        return PHOENIX_EXIT_BREAKER
    # INCOMPLETE(readiness 기반 실 미부활)는 verdict 가 무엇이든 최우선 실패 신호 — 침묵 성공 금지.
    if verdict == "FAILED" or completeness == "INCOMPLETE":
        return PHOENIX_EXIT_FAILED
    if verdict in ("UNVERIFIED", "DEGRADED"):
        return PHOENIX_EXIT_DEGRADED
    # VERIFIED · VERIFIED_FRESH · VERIFIED_SEAT_ONLY(★D1) · NOOP · LEASE_HELD → 성공/무해(0)
    #   ★미지의 판정이 여기로 떨어지는 것은 **catch-all** 이다 — 새 값은 위 목록에 이름으로 올린다.
    return PHOENIX_EXIT_OK

# ★Phase 11: 독약 세션(unresumable) fresh-spawn fallback — DRILL_LIVE_4 §15 수리.
#   완결성(Phase10)은 resume(세션핀) 기반 spawn 을 반복하는데, 세션이 독약(resume 불가·손상)이면 매 재시도가
#   동일하게 실패한다(DRILL_LIVE_4: claude --resume 워커만 부활 실패). 근본 = §3 원칙5 "N회 resume 실패→
#   무 resume(fresh) 기동 + 원장 재주입" 미구현. 수리: resume 재시도 소진 후에도 미부활이면, 해당 역할을
#   fresh(무 resume) 재기동으로 '강등'해 roster 100% 부활을 보장한다(독약 세션이 무한 재시도로 roster 를
#   막지 않게). fresh 전환은 저널·결과에 정직 명시(resumed→fresh — 세션 보존 실패를 숨기지 않는다).
#   resume 성공은 그대로 우선(fresh 는 최후수단). PHOENIX_POISON_FRESH_FALLBACK=0 이면 강등을 끈다(A/B 재현용).
POISON_FRESH_FALLBACK = os.environ.get("PHOENIX_POISON_FRESH_FALLBACK", "1") != "0"

CYS = None  # lazy resolve

# ★phoenix protocol version — Rust cys::pack::PHOENIX_PROTOCOL_VERSION 과 동기(identity 3중 대조·B1 self-test 표기).
PHOENIX_PROTOCOL_VERSION = "1"


# ------------------------------------------------------------------ 기반 유틸

# ★F-1(0.14.31): Rust claude_project_component 와 같은 ASCII 경로 치환 — 세션 파일 대조용.
def _claude_project_component(cwd):
    return "".join(c if c.isascii() and (c.isalnum() or c == "-") else "-" for c in (cwd or ""))


# ★F-1(0.14.31): Rust `cys::resolve_claude_config_dir` 와 같은 기본값 — `CYS_ACCOUNT_DIR`(비어 있지 않을 때)
#   아니면 `~/.cys/claude`. `cys restore` 는 phoenix 의 자식이라 같은 env 를 본다(결정론 입력 동일).
# ★리뷰 R2(minor-4 · 정직): 아래 예상은 CLI `resolve_resume_suffix` 의 **규칙**을 미러하지만 env 는 **phoenix 자기 프로세스**의
#   `CYS_ACCOUNT_DIR` 로 푼다. 새 surface 기동에서 CLI 는 데몬이 surface.create 시점에 자기 env 로 푼 `recorded_cfg` 를 쓰므로
#   phoenix env ≠ 데몬 env 면 예상과 실제가 갈릴 수 있다 — 갈림의 귀결은 verify 의 unverified/fork 의심(거짓 fresh 0)이다.
def _default_claude_config_dir():
    env = os.environ.get("CYS_ACCOUNT_DIR") or ""
    if env:
        return env
    return os.path.join(os.path.expanduser("~"), ".cys", "claude")


# ★F-1(0.14.31): CLI 와 같은 결정론 입력으로 fresh **예상**만 판정(관측 아님·claude 한정).
#   리뷰 R1(codex major): 결측 필드의 기본값 규칙을 CLI(`run_restore` → `resolve_resume_suffix`)와 **완전히**
#   같게 둔다 — agent 부재는 CLI 가 스폰 자체를 건너뛰고(`agent 미상 — 건너뜀`), config dir 부재는
#   `resolve_claude_config_dir()` 로, cwd 부재는 빈 문자열로 접는다. 경로 문자열도 Rust 의 format 그대로
#   (`{cfg}/projects/{comp}/{sid}.jsonl`) 만든다 — 두 벌이 갈리면 성공한 fresh 각성이 'fork 의심' 으로 오보된다.
def _session_project_dir(entry):
    """topology entry → claude 세션 파일 디렉터리 `{cfg}/projects/{munge(cwd)}` (Rust format 그대로 · 정규화 0).
    cfg None/부재 → 기본값 · 빈 문자열은 Rust `Some("")` 처럼 빈 접두 그대로 · cwd 부재 → 빈 munge(이중 슬래시)."""
    cfg = entry.get("claude_config_dir")
    if not isinstance(cfg, str):
        cfg = _default_claude_config_dir()
    comp = _claude_project_component(entry.get("cwd") or "")
    return "%s/projects/%s" % (cfg, comp)


# ★F-1(0.14.31 · 리뷰 R3 · codex major): Rust `cys::pack::PACK_DIR_ENV_KEYS` 와 **같은 순서·같은 빈값 규칙**
#   (빈 문자열은 미설정 취급). 다른 팩을 읽으면 아래 어댑터 판정이 CLI 와 갈린다.
PACK_DIR_ENV_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")


def _pack_dir():
    for k in PACK_DIR_ENV_KEYS:
        v = os.environ.get(k)
        if v:
            return v
    return os.path.join(HOME, ".cys", "pack")


_AGENTS_CACHE = {}


def _agents_json():
    """`<pack>/agents.json` 파싱 결과(경로+mtime+크기 키 캐시) 또는 None(읽기·파싱 실패·객체 아님).
    읽기 전용 · stdlib 만 · 명시 UTF-8(Windows 기본 코드페이지 의존 제거)."""
    path = os.path.join(_pack_dir(), "agents.json")
    try:
        st = os.stat(path)
    except OSError:
        return None
    key = (path, st.st_mtime_ns, st.st_size)
    if key in _AGENTS_CACHE:
        return _AGENTS_CACHE[key]
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError, UnicodeDecodeError):
        data = None
    if not isinstance(data, dict):
        data = None
    _AGENTS_CACHE[key] = data
    return data


def resume_arg_effect(agent):
    """이 어댑터 선언이 **효력 있는 resume 접미**를 낼 수 있는가 → ("effective"|"no_effect"|"unknown", 근거).

    ★리뷰 R3(codex major): Rust `launch_agent_on_surface` 는 `spec["resume_arg"].as_str()` 이 없으면 접미를
    아예 붙이지 않고(`effective_resume=false`), 붙여도 **공백뿐이면** `apply_resume_suffix` 가 효력 false 를
    돌려준다 — 둘 다 **fresh 기동 + 전문 디렉티브**다. 그리고 `fill_missing_fields` 가 계층으로 채우는 키는
    `ready_marker`·`approval_patterns`·`first_run_gates` **셋뿐**이라 `resume_arg` 는 디스크 선언이 전부다.
    그래서 디스크 어댑터가 있는데 `resume_arg` 가 부재/null/비문자열/공백이면 **no_effect**(=fresh 예상)다.

    "unknown" 두 경우의 접기 방향(=오늘의 예상 유지)과 그 근거:
      · agents.json 을 못 읽음 → CLI 도 `load_agent_spec` 에서 하드 실패해 **좌석을 띄우지 못한다**
        (resume/fresh 를 가릴 좌석 자체가 없다).
      · 어댑터 키가 디스크에 없음 → Rust 는 **임베드 통본**으로 폴백하고 그 통본은 실 `resume_arg` 를 싣는다
        (출하 팩 핀 `shipped claude adapter declares a non-empty resume_arg` 가 그 전제를 기계로 잰다).
    두 경우 모두 `cli_fresh_roles` 의 **관측**이 뒤에서 한 번 더 잡는다(예상이 틀려도 관측이 승격한다)."""
    data = _agents_json()
    if data is None:
        return "unknown", "agents_unreadable"
    spec = data.get(agent)
    if not isinstance(spec, dict):
        return "unknown", "adapter_absent"
    if "resume_arg" not in spec:
        return "no_effect", "resume_arg_absent"
    arg = spec.get("resume_arg")
    if not isinstance(arg, str) or not arg.strip():
        return "no_effect", "resume_arg_blank"
    return "effective", ""


# ★F-1(0.14.31 · 리뷰 R3 · codex major): **관측** 채널 — CLI 가 무 resume 로 띄웠을 때만 내는 줄
#   (`src/bin/cys.rs launch_agent_on_surface` · `requested_resume && !effective_resume` 분기). 예상(mirror)이
#   틀려도 이 줄이 오면 그 역할은 fresh 다(승격 전용 · 부재를 '재개했다' 로 읽지 않는다 — 줄이 잘리거나 그
#   restore 가 그 역할을 띄우지 않았을 수도 있다). 소스 핀 검체가 CLI 문면과 대조한다.
_CLI_FRESH_LINE_RE = re.compile(r"(?m)^\[launch-agent\] fresh 각성\(role=([^ ·)]+)")


def cli_fresh_roles(text):
    """CLI 출력(stdout+stderr)에서 **무 resume 로 뜬** 역할 집합."""
    return {m.group(1) for m in _CLI_FRESH_LINE_RE.finditer(text or "")}


_RESTORE_OUTCOME_RE = re.compile(r"(?m)^\[restore\] role=(\S+) outcome=(\w+)$")
# A5816: role, conversation, project folder of a seat `cys restore` resumes elsewhere than its record says (lib.rs restore_resume_label)
_RESTORE_RESUME_RE = re.compile(r"(?m)^\[restore\] role=(\S+) resume=(\S+) in=(.+)$")


def restore_outcomes(text):
    """A4578 S2 r2 (codex M4, M5): role -> the word `cys restore` printed for it (cys.rs restore_outcome); a role it did not name is not in it."""
    return dict(_RESTORE_OUTCOME_RE.findall(text or ""))


def legacy_verify_outcome(exp, obs, resume_mode=None):
    """비-F1(재개 예상) 역할의 topology 축 판정 — 순수 함수(진리표 검체 대상) → (outcome, reason).

    ★리뷰 R3b(codex major): `resume_mode == "unknown"`(어댑터 선언을 **읽지 못했다**)이면 CLI 가 그 좌석을
    재개로 띄웠는지 무 resume 로 띄웠는지 모른다. 그때 topology 핀 일치(exp == obs)는 "같은 대화가 이어졌다"
    의 증거가 아니다 — 이 축의 관측은 데몬이 들고 있던 **이전 세션 id**(stale)를 그대로 돌려줄 수 있고,
    그것이 정확히 F-1 이 막으려는 거짓 verified 다. 그래서 unknown 은 verified 를 **낼 수 없다**: 정직한
    unverified 로 접는다(스폰 0 · 파괴 0 · 좌석 무접촉 — 사람이 `cys status --json` 으로 본다).

    미상이 아닌 값(effective/no_effect/None=판정 대상 아님)에서는 종전 진리표 그대로다(무회귀)."""
    verified = bool(exp) and bool(obs) and (exp == obs)
    if verified and resume_mode == "unknown":
        return "unverified", ("resume 모드 미상(어댑터 resume_arg 판독 실패) — 핀 일치(%r)가 같은 대화의 "
                              "증거가 아니다(데몬 stale 신원 가능) · 자기채점 금지" % obs)
    if verified:
        return "verified", "세션 일치"
    # ★Phase 5 ③: transient(재핀 전·미관측)와 fork(진짜 오복원·상이 세션)를 구분해 라벨링.
    # 둘 다 unverified(정직성 불변)지만 사유를 남겨 라이브 grace 캘리브레이션·진단을 돕는다.
    if not obs:
        return "unverified", "transient(세션 재핀 전 — grace 소진·미관측)"
    if exp and obs != exp:
        return "unverified", "fork(관측 세션≠핀 — 진짜 오복원 의심)"
    return "unverified", "핀 부재(expected 미기록)"


def fresh_expected(entry):
    agent = entry.get("agent")
    if agent != "claude":
        return False, ""          # 타 어댑터(F-1 범위 밖) · agent 부재(CLI 가 스폰하지 않는다)
    sid = entry.get("session_id")
    if not isinstance(sid, str) or not sid.strip():
        return True, "no_session"     # Rust: `.filter(|s| !s.trim().is_empty())` — 공백만이면 부재
    # Rust 는 부재 검사에만 trim 을 쓰고 경로에는 **원문 id** 를 쓴다(`{cfg}/projects/{comp}/{id}.jsonl`).
    #   ★리뷰 R1b: CLI 는 이제 placeholder 없는 어댑터(`resume_arg: "--continue"`)에도 같은 파일 검사를 **앞**에서
    #   한다(파일 없음 → 접미 0 · fresh) — 그래서 이 예상은 어댑터 설정을 모르고도 CLI 와 갈리지 않는다.
    path = "%s/%s.jsonl" % (_session_project_dir(entry), sid)
    missing = not os.path.isfile(path)   # Rust `Path::is_file` 와 동일 (A4578 S1 R4: a directory is no transcript)
    if missing:
        return True, "no_session_file"
    # ★리뷰 R3(codex major): 세션 파일이 있어도 **어댑터가 효력 있는 접미를 못 내면** CLI 는 fresh 로 띄운다
    #   (`resume_arg` 부재/공백). 파일 실재만으로 '재개' 를 예상하면 phoenix 는 구 관측기로 내려가고, 데몬이
    #   들고 있던 stale `agent_session_id` 로 **거짓 verified** 를 낼 수 있다(가장 위험한 방향).
    if resume_arg_effect(agent)[0] == "no_effect":
        return True, "no_resume_arg"
    return False, ""


# ★F-1(리뷰 R1b · codex major): fresh 는 **세션에 대한 주장**이라 세션 증거가 필요하다. 스폰 **전** 그 좌석의 프로젝트
#   디렉터리에 이미 있던 세션 파일 stem 들을 재고로 찍어 두고, 관측된(좌석 결속) 세션이 그 재고에 **없고** 지금
#   파일이 **있으면** 새 세션이다. 재고에 있으면 기존 대화 재개(fork · 타 역할 세션일 수 있음) 의심이다.
def session_inventory(entry):
    """스폰 전 세션 재고 → (project_dir, sorted stems | None). 디렉터리 부재 = [](재개할 파일이 없다) ·
    그 밖의 OSError = None(재고 판정 불가 → verify 는 미확정 방향). stdlib os 만(Windows 안전)."""
    d = _session_project_dir(entry)
    try:
        names = os.listdir(d)
    except FileNotFoundError:
        return d, []
    except OSError:
        return d, None
    return d, sorted(n[:-len(".jsonl")] for n in names if n.endswith(".jsonl"))


# ★F-1(0.14.31 · 리뷰 R1 · codex BLOCK): **예상(expectation)과 결과(outcome)를 가른다.**
#   종전 HEAD(5d6efa4 · 미배포)는 fresh 예상을 `fresh_fallback=True`(독약 강등의 결과 플래그)에 실어, 관문에
#   갇혀 디렉티브를 받지 못한 좌석도 surface 만 살아 있으면 verify 가 'fresh'(성공) 로 접었다 — 저널이 각성을
#   거짓 보고하고 차단기를 리셋했다. 이제 예상은 `fresh_expected` 로만 기록하고, 'fresh' 결과는 아래 증거가
#   **전부** 있을 때만 준다(없으면 unverified · verify done=False · 최종 enum UNVERIFIED → exit 3).
#   ★리뷰 R3: `no_resume_arg`(어댑터가 효력 있는 접미를 못 냄 · 예상) · `cli_fresh`(CLI 가 실제로 무 resume 로
#   띄웠다 · 관측) 를 더한다 — 둘 다 "이어받을 대화가 없다" 는 같은 F-1 부류다(독약 강등 `poison` 과 구분).
F1_FRESH_REASONS = ("no_session", "no_session_file", "no_resume_arg", "cli_fresh")
#   이 기동에 귀속되는 주입 증거로 인정하는 reinject 종류. ack=각성 핑 ACK(가장 강함) · injected=ACK 없어 전문을
#   **직접** 주입(관문 가드 `gate_guard_check` 를 통과했다 = 관문 없는 프롬프트 대기 좌석). queued(큐 전환=배달
#   예약)·skip(빈 셸)·fail(관문 Hold 포함)·unknown 은 증거가 아니다. `awakened_at` 래치는 topology 에서 하이드
#   레이션될 수 있어(역사 래치) 이 기동의 증거로 쓰지 않는다(codex 지적).
F1_ACCEPTED_REINJECT_KINDS = ("ack", "injected")
#   좌석 결속 세션 신원(`cys status --json`.surfaces[].registered_session_id — SessionStart 훅이 자기 pane 에서 등록한
#   transcript 의 stem)을 기다리는 폴링 횟수(1.5s 간격 · 상수 · 노브 아님). 훅은 기동 직후 발화하므로 보통 첫 시도에
#   잡힌다 — 이것은 재핀 지연(usage 수집기 5s 백오프)을 기다리는 창이다.
F1_REGISTERED_GRACE_TRIES = 6
#   ★리뷰 R2: F-1 verify 가 재관측 대상(아래 F1_REOBSERVABLE)으로 끝나면 같은 restore 실행 안에서 되돌린 단계를 다시 도는
#   횟수 상한(총 pass 수 · 2 = 1회 재시도). 살아 있는 역할은 다음 restore 의 target 이 아니므로 이 실행이 유일한 기회다.
F1_REVERIFY_PASSES = 2
F1_REOBSERVABLE = ("unobserved", "file_missing", "unbound_now", "changed", "evidence_unbound", "pre_existing")
#   세션 id 는 파일명 한 조각이어야 한다(경로 구분자·공백 금지) — 화면·문자열 유래 값이 파일 경로로 승격되지 않게.
F1_SID_RE = re.compile(r"^[A-Za-z0-9._-]{1,128}$")

# `cys reinject --check` 의 **줄 단위** 안정 문면(src/bin/cys.rs run_reinject · 검체가 소스 핀으로 대조).
_REINJECT_ACK_LINE_RE = re.compile(r"(?m)^디렉티브 생존 확인 \(ACK 수신\)")
_REINJECT_INJECTED_LINE_RE = re.compile(r"(?m)^reinjected \d+ bytes → surface:")
_REINJECT_SKIP_LINE_RE = re.compile(r"(?m)check reinject skip")
_REINJECT_NOACK_RE = re.compile(r"\[reinject\] ACK 없음")
# ★U8 P0-M2(0.14.41): ACK 없음이 곧 드리프트가 아니다 — CLI 가 세션 기록으로 핑의 운명을 읽고 **재주입하지 않은**
#   결과를 줄 머리 문면으로 낸다. 바쁨(핑이 에이전트 큐에 회색 대기) = `busy` · 판정 불가/좌석·세션 멱등 소진/ack 전용
#   ACK 미수신 = `held`. 둘 다 F-1 인정 종류(ack·injected) 밖이다 — 주입하지 않은 것을 주입 증거로 세지 않는다.
_REINJECT_BUSY_LINE_RE = re.compile(r"(?m)^재주입 보류\(핑 전달됨·대상 바쁨")
_REINJECT_HELD_LINE_RE = re.compile(r"(?m)^재주입 (?:보류|생략)\(")


def classify_reinject_result(rc, stdout, stderr):
    """`cys reinject --check` 결과 → 구조화 증거 종류(리뷰 R1 · R1b 강화). 판독은 CLI 의 **줄 단위** 문면만 본다 —
    부분 문자열(종전 `"ACK" in out`)은 role 이름(`… (BACKEND)`) 같은 임의 텍스트에 위조됐다(codex major).
    순서(fail-closed): rc≠0=fail → stderr 의 큐 전환(`--queued`)은 **어느 양성 종류보다 먼저** queued(배달 예약은
    증거 아님) → ack 줄 ∧ `ACK 없음` 동반(한 호출에서 상호배제 · 모순 출력) = unknown → ack → injected → skip →
    busy → held → unknown(★U8 P0-M2: 재주입 보류 두 종류는 성공 증거가 아니다)."""
    out = stdout or ""
    err = stderr or ""
    if rc != 0:
        return "fail"
    if "--queued" in err:
        return "queued"
    ack = _REINJECT_ACK_LINE_RE.search(out) is not None
    if ack and _REINJECT_NOACK_RE.search(err):
        return "unknown"   # 모순 출력은 성공 증거가 아니다
    if ack:
        return "ack"
    if _REINJECT_INJECTED_LINE_RE.search(out):
        return "injected"
    if _REINJECT_SKIP_LINE_RE.search(out):
        return "skip"
    if _REINJECT_BUSY_LINE_RE.search(out):
        return "busy"
    if _REINJECT_HELD_LINE_RE.search(out):
        return "held"
    return "unknown"


#   stage_reinject 가 쓰는 두 형식만 인정(`reinject rc=<n> kind=<k> …` · `reinject skip kind=skip: …`) · 종류 뒤에 경계 요구
#   (`kind=ack_bad` 의 접두 `ack` 를 받지 않는다).
_REINJECT_KIND_RE = re.compile(r"^reinject (?:rc=-?\d+|skip) kind=([a-z]+)(?![A-Za-z0-9_])")


def _reinject_kind(evidence):
    """stage_reinject 증거 문자열(`reinject rc=N kind=<k> …`)에서 종류를 꺼낸다. 표기 부재·형식 이탈(구판 저널·
    stdout 에 섞인 `kind=`)=unknown."""
    m = _REINJECT_KIND_RE.match(evidence or "")
    return m.group(1) if m else "unknown"


def _surface_status_row(socket, surface):
    """`cys status --json`.surfaces 의 **원본 행**(surface_ref 대조). `_live_surfaces_raw` 는 판정 필드
    (gate_pending·awakened_at·directive_verified)를 버리므로 F-1 verify 는 원본 행을 읽는다. 실패=None."""
    st = _status_json(socket)
    if st is None:
        return None
    for s in st.get("surfaces", []):
        if s.get("surface_ref") == surface or ("surface:%s" % s.get("surface_id")) == surface:
            return s
    return None


def _registered_sid(row):
    """status 행의 **좌석 결속 신원**(SessionStart 훅이 등록한 transcript stem) 또는 None.
    행 부재·키 부재·null·비문자열·빈 문자열은 전부 None — **결측은 값이 아니다**(미관측과 '없음' 을 섞지 않는다)."""
    if not isinstance(row, dict):
        return None
    sid = row.get("registered_session_id")
    return sid if isinstance(sid, str) and sid else None


def f1_fresh_verify(rr, row, session_file_exists=None):
    """F-1 fresh **예상** 역할의 verify 판정(순수 함수) → (outcome, missing_reason_or_None, evidence).

    'fresh' 는 세 축이 **전부** 있을 때만:
      (a) 좌석: status 행이 있고 exited=false ∧ agent_alive=true ∧ **gate_pending 키가 있고 null**(관문 통과 — 키 부재
          (구 데몬)·객체(보류)·stale 표식 모두 미통과);
      (b) 이 기동의 주입 증거 reinject∈{ack, injected};
      (c) ★세션 소유·신선 증거(리뷰 R1b · codex major): `rr["observed_sid"]` 가 **좌석 결속 출처**(`observed_sid_source
          == "registered"` — SessionStart 훅이 자기 pane 에서 등록한 transcript stem)이고, 파일명 한 조각이며, 스폰 전
          재고 `rr["fresh_pre_sids"]` 에 **없고**, `<fresh_pre_dir>/<sid>.jsonl` 이 **지금 있다**.
          재고에 있으면 provenance="pre_existing"(기존 대화 재개 의심 · 타 역할 세션이거나 stale 신원 — fork 의심으로
          라벨하되 '증명된 타 세션' 이라 주장하지 않는다). 휴리스틱(topology mtime stash)·화면 유래 신원은 소유 증거가
          아니라 미확정이다. 관측 전(None)은 transient.
          ★리뷰 R2(codex major): 캐시된 관측만으로는 부족하다 — **지금** `row["registered_session_id"]` 가 그 세션이어야
          하고(키 부재="unbound_now" · 다름="changed"), 주입 증거도 그 세션이 결속된 채 수집됐어야 한다
          (`rr["reinject_sid"]` == 관측 세션 · 아니면 "evidence_unbound"). 관측 뒤 다른 세션 B 가 등록되면 A 의 파일이
          남아 있어도 fresh 가 아니다(B 의 대화를 A 라고 보고하는 경로 차단).
    하나라도 빠지면 'unverified' 와 빠진 항목(사람이 읽는 사유). `session_file_exists` 는 검체 주입용(기본 os.path.exists)."""
    exists = session_file_exists or os.path.exists
    stages = (rr.get("stages") or {}) if isinstance(rr, dict) else {}
    rj = stages.get("reinject") or {}
    if not rj:
        kind = "missing"
    elif rj.get("done"):
        kind = _reinject_kind(rj.get("evidence"))
    else:
        kind = "fail"
    ev = {"reinject_kind": kind, "g2_ack": bool((stages.get("g2_ack") or {}).get("done")),
          "gate_cleared": None, "agent_alive": None, "exited": None,
          "provenance": None, "observed_sid": rr.get("observed_sid") if isinstance(rr, dict) else None,
          "observed_sid_source": rr.get("observed_sid_source") if isinstance(rr, dict) else None,
          # ★리뷰 R2: 지금 좌석에 결속된 신원 · 주입 직후 결속 신원(증거 귀속) — 둘 다 관측 세션과 같아야 fresh.
          # ★리뷰 R3(codex major): 주입 **직전** 결속 신원도 같아야 한다(아래 elif 근거).
          "registered_now": row.get("registered_session_id") if isinstance(row, dict) else None,
          "reinject_sid": rr.get("reinject_sid") if isinstance(rr, dict) else None,
          "reinject_sid_before": rr.get("reinject_sid_before") if isinstance(rr, dict) else None}
    missing = []
    if not isinstance(row, dict):
        missing.append("status 행 부재(surface 미발견 또는 status --json 실패)")
    else:
        ev["exited"] = row.get("exited")
        ev["agent_alive"] = row.get("agent_alive")
        if row.get("exited") is not False:
            missing.append("exited≠false")
        if row.get("agent_alive") is not True:
            missing.append("agent_alive≠true")
        if "gate_pending" not in row:
            missing.append("gate_pending 키 부재(구 데몬 · 관문 통과 판정 불가)")
        elif row.get("gate_pending") is not None:
            ev["gate_cleared"] = False
            missing.append("gate_pending=%s(관문 보류 · 주입 0)"
                           % json.dumps(row.get("gate_pending"), ensure_ascii=False)[:80])
        else:
            ev["gate_cleared"] = True
    if kind not in F1_ACCEPTED_REINJECT_KINDS:
        missing.append("이 기동의 주입 증거 미충족(reinject=%s · 인정=%s)" % (kind, "|".join(F1_ACCEPTED_REINJECT_KINDS)))
    # (c) 세션 소유·신선 증거.
    sid = rr.get("observed_sid") if isinstance(rr, dict) else None
    src = rr.get("observed_sid_source") if isinstance(rr, dict) else None
    pre = rr.get("fresh_pre_sids") if isinstance(rr, dict) else None
    pre_dir = rr.get("fresh_pre_dir") if isinstance(rr, dict) else None
    if not isinstance(pre, list) or not isinstance(pre_dir, str):
        ev["provenance"] = "no_inventory"
        missing.append("스폰 전 세션 재고 부재(구판 저널 또는 재고 판정 불가) — 새 세션인지 판정 불가")
    elif not sid:
        ev["provenance"] = "unobserved"
        missing.append("좌석 결속 세션 미관측(transient · SessionStart 등록 전) — 새 세션인지 판정 불가")
    elif src != "registered":
        ev["provenance"] = "unbound"
        missing.append("관측 세션 %r 의 출처가 좌석 결속이 아님(source=%s · 휴리스틱/화면 유래는 소유 증거 아님)" % (sid, src))
    elif not F1_SID_RE.match(sid):
        ev["provenance"] = "invalid_id"
        missing.append("관측 세션 id 형식 이탈(%r · 파일명 한 조각이 아님)" % sid[:40])
    elif not isinstance(row, dict) or "registered_session_id" not in row:
        # ★리뷰 R2(codex major): 캐시된 관측이 아니라 **지금** 좌석에 결속된 신원이 그 세션이어야 한다.
        ev["provenance"] = "unbound_now"
        missing.append("지금 좌석 결속 신원을 읽지 못했다(status 행/registered_session_id 키 부재) — 관측 세션 %r 의 현재 결속 미확인" % sid)
    elif row.get("registered_session_id") != sid:
        ev["provenance"] = "changed"
        missing.append("좌석 결속 세션이 관측 뒤 바뀌었다(관측 %r → 지금 %r) — 캐시된 관측·주입 증거는 그 세션의 것이 아니다 · 재관측 대상"
                       % (sid, row.get("registered_session_id")))
    elif sid in pre:
        ev["provenance"] = "pre_existing"
        missing.append("fork 의심: 관측 세션 %r 이 스폰 전 재고에 이미 있었다(기존 대화 재개 · 타 역할 세션 또는 stale 신원) — fresh 아님" % sid)
    elif rr.get("reinject_sid") != sid or rr.get("reinject_sid_before") != sid:
        # ★리뷰 R2(codex): 주입 증거는 **그 세션이 결속된 채** 수집됐어야 한다(주입 직후 결속 신원 = 관측 세션).
        # ★리뷰 R3(codex major): 직후만으로는 부족하다 — 주입 **직전** 결속이 미관측(None)이면 그 ACK 를 어느
        #   세션도 소유하지 않는다. 실제 사고 형태: 등록 전 폴링이 신원을 못 잡고, 세션 A 가 각성 핑에 답하고,
        #   그 사이 B 가 등록하면 직후 읽기는 B 를 준다 → 다음 pass 가 A 의 ACK 를 B 의 증거로 채택했다.
        #   그래서 **직전·직후·관측 셋이 모두 같은 세션**일 때만 증거로 인정한다.
        #   ★정직: 같은 값 두 번을 읽었다는 것은 **양 끝점 일치**이지 그 사이 무전환의 증명이 아니다
        #   (B→A→B 전환은 두 읽기를 다 통과한다). 이 축이 주는 것은 '미관측·명백한 전환' 의 배제다.
        ev["provenance"] = "evidence_unbound"
        missing.append("주입 증거가 관측 세션 %r 에 귀속되지 않았다(주입 직전 결속=%r · 직후 결속=%r) — 재주입·재검증 대상"
                       % (sid, rr.get("reinject_sid_before"), rr.get("reinject_sid")))
    elif not exists(os.path.join(pre_dir, sid + ".jsonl")):
        ev["provenance"] = "file_missing"
        missing.append("관측 세션 %r 의 파일이 아직 없다(첫 메시지 미기록 또는 stale 신원) — 새 세션 확정 불가" % sid)
    else:
        ev["provenance"] = "new"
    ev["missing"] = missing
    if missing:
        return "unverified", " · ".join(missing), ev
    return "fresh", None, ev


# ★D1(defect `D5H-20261028-PHOENIX-PIN-VERIFY-SAME-SOURCE`) — 재개(resume) 역할의 세션 검증.
#   종전 결함: 기대 핀(`:2895` ← 로스터 병합 `:1650-1652`)과 관측 핀(`_topology_session_for` `:2326-2331`)이
#   **같은 topology 의 같은 필드**라서 비교가 구조적으로 참이었다 — VERIFIED 가 독립 증거 없이 섰다.
#   이제 관측은 **좌석 결속 신원**(`status --json`.surfaces[].registered_session_id — SessionStart 훅이 자기
#   pane 안에서 `usage.register` 로 등록 · 매 등록 덮어씀)이고, 판정은 아래 합(conjunction)이다.
RESUME_SEAT_BOUND_AGENTS = ("claude",)     # 데몬 계약: codex/gemini 좌석은 이 필드가 null(src/bin/cys.rs:1230)
#   재관측이 바꿀 수 있는 사유만 되돌린다 — attribution 은 스폰 **전** 자료로 결정되므로 재관측 대상이 아니다.
RESUME_REOBSERVABLE = ("observe", "compare", "file")


def _flat_surface_refs(live_map):
    """role→[surface…] 맵을 **전 키**(미claim `"-"` 포함 · exited 행 포함)의 surface_ref 평면 집합으로.
    역할별로 읽으면 역할 재claim 이 '새 pane' 으로 보인다(`:1864` 가 role=null skip 을 P1-6 회귀로 적은 자리)."""
    if not isinstance(live_map, dict):
        return None
    return {s.get("surface") for ss in live_map.values() for s in (ss or []) if isinstance(s, dict)
            and s.get("surface")}


def resumed_verify_outcome(rr, row, agent, entry=None, session_file_exists=None):
    """재개 예상 역할의 verify 판정(순수 함수) → (outcome, missing_or_None, evidence).
    outcome: 'verified'(독립 증거 있음) · 'seat_only'(좌석은 살았으나 이 어댑터엔 대화 신원 채널이 없다)
    · 'unverified'. ★독립 증거 없이는 'verified' 를 낼 수 없다(틀리면 거짓 NOT-verified 방향으로만 틀린다)."""
    exists = session_file_exists or os.path.exists
    ev = {"agent": agent, "expected_sid": rr.get("expected_sid"),
          "registered_now": row.get("registered_session_id") if isinstance(row, dict) else None,
          "registered_before": rr.get("registered_before"),
          "registered_before_measured": rr.get("registered_before_measured"),
          "registered_before_surface": rr.get("registered_before_surface"),
          "surface_ref": rr.get("surface_ref"),
          "observed_sid_source": rr.get("resume_observed_source"),
          "pre_source": rr.get("pre_spawn_snapshot_source"),
          "pre_known": rr.get("pre_spawn_snapshot_known"),
          "pre_enumerated": rr.get("pre_spawn_snapshot_enumerated"),
          "channel": "registered" if agent in RESUME_SEAT_BOUND_AGENTS else "none"}
    if not isinstance(row, dict):
        return "unverified", "status 행 부재(surface 미발견 또는 status --json 실패)", dict(ev, leg="seat")
    missing = []
    if row.get("exited") is not False:
        missing.append("exited≠false")
    if row.get("agent_alive") is not True:
        missing.append("agent_alive≠true")
    if missing:
        return "unverified", " · ".join(missing), dict(ev, leg="seat")
    if agent not in RESUME_SEAT_BOUND_AGENTS:
        return "seat_only", ("이 어댑터(%s)는 좌석이 자기 대화 신원을 등록하지 않는다(데몬 계약상 "
                             "registered_session_id=null) — 좌석 생존만 확인됨" % agent), dict(ev, leg="channel")
    if "registered_session_id" not in row:
        return "unverified", "registered_session_id 키 부재(0.14.31 이전 데몬 — 좌석 결속 신원 관측 불가)", \
               dict(ev, leg="channel")
    exp = rr.get("expected_sid")
    if not isinstance(exp, str) or not exp or not F1_SID_RE.match(exp):
        return "unverified", "기대 핀 부재·형식 이탈(%r)" % (exp,), dict(ev, leg="pin")
    if rr.get("resume_mode") == "unknown":
        return "unverified", "resume 모드 미상(어댑터 resume_arg 판독 실패) — 자기채점 금지", dict(ev, leg="guard")
    reg = row.get("registered_session_id")
    if not reg:
        return "unverified", "좌석 결속 신원 미관측(grace 소진 · SessionStart 등록 전)", dict(ev, leg="observe")
    if reg != exp:
        return "unverified", ("좌석 결속 신원 %r ≠ 핀 %r — 재개된 좌석이 기대한 대화를 잇고 있지 않다"
                              % (reg, exp)), dict(ev, leg="compare")
    # ★attribution(귀속) — 벽시계를 쓰지 않는다(`created_at` 은 보고·영속 전용 · src/bin/cysd/state.rs:1918).
    #   ⒜이 restore 가 만든 pane 이거나(스폰 전 스냅샷에 없고 스폰 후에 있다), ⒝등록 신원이 이 restore 중에
    #   바뀌었다(스폰 전 실측 ≠ 핀). 둘 다 아니면 이전 점유자의 등록일 수 있어 verified 로 올리지 않는다.
    pre, post, sref = (rr.get("pre_spawn_surface_refs"), rr.get("post_spawn_surface_refs"),
                       rr.get("surface_ref"))
    pre_is_observation = (rr.get("pre_spawn_snapshot_source") == "status_json"
                          and rr.get("pre_spawn_snapshot_known") is True
                          and rr.get("pre_spawn_snapshot_enumerated") is True
                          and isinstance(pre, (list, tuple, set)))
    pre_read_here = (rr.get("registered_before_measured") is True
                     and rr.get("registered_before_surface") == sref)
    pane_is_new = (pre_is_observation and isinstance(post, (list, tuple, set)) and sref is not None
                   and sref not in pre and sref in post and not pre_read_here)
    transitioned = (pre_read_here and isinstance(rr.get("registered_before"), str)
                    and rr.get("registered_before") != exp)
    ev.update(pane_is_new=pane_is_new, transitioned=transitioned,
              pre_is_observation=pre_is_observation, pre_read_here=pre_read_here)
    if not (pane_is_new or transitioned):
        if not pre_is_observation:
            why = ("스폰 전 스냅샷이 관측이 아니다(출처=%r · 신뢰=%r · 열거=%r) — 부재한 관측을 '부재의 관측'"
                   "으로 읽지 않는다" % (rr.get("pre_spawn_snapshot_source"),
                                        rr.get("pre_spawn_snapshot_known"),
                                        rr.get("pre_spawn_snapshot_enumerated")))
        elif pre_read_here:
            why = "이 pane 은 restore 전에 관측됐고 등록 신원이 바뀌지 않았다(이전 점유자 등록 가능)"
        else:
            why = "이 pane 은 스폰 전 스냅샷에 이미 있었다"
        return "unverified", "이 기동에의 귀속 미성립 — %s" % why, dict(ev, leg="attribution")
    d = rr.get("resume_project_dir")
    if isinstance(d, str) and d:
        ev["project_dir_source"] = "journal"
    else:
        d = _session_project_dir(entry) if isinstance(entry, dict) and entry else None
        ev["project_dir_source"] = "derived"
    if not (isinstance(d, str) and d):
        return "unverified", "프로젝트 디렉터리 미상 — transcript 실재를 확인할 수 없다", dict(ev, leg="file")
    if not exists(os.path.join(d, exp + ".jsonl")):
        return "unverified", "핀 %r 의 transcript 가 지금 없다" % exp, dict(ev, leg="file")
    return "verified", None, dict(ev, leg="all")


def _d1_resume_verdict(socket, j, role, surface, exp, obs, stub, entry):
    """재개 예상 역할의 판정 한 지점 — stub 은 종전 진리표, prod 는 좌석 결속 증거 합(`resumed_verify_outcome`).
    저널에 `resume_evidence` 를 남기고 (outcome, reason) 을 돌려준다. 공유 블록에서 결함 3 가드 **뒤**에 온다."""
    if stub:
        return legacy_verify_outcome(exp, obs, j["roles"][role].get("resume_mode"))
    row = _surface_status_row(socket, surface)
    outcome, missing, ev = resumed_verify_outcome(j["roles"][role], row,
                                                  (entry or {}).get("agent"), entry=entry)
    j["roles"][role]["resume_evidence"] = ev
    if outcome == "verified":
        reason = ("★재개 확정: 좌석이 **자기 pane 안에서** 등록한 대화 신원 %r 이 핀과 같고, 이 기동에 귀속된다"
                  "(%s) · transcript 실재(%s). 기대값은 스폰 전 스냅샷에서 고정됐다(자기채점 아님)"
                  % (ev.get("registered_now"),
                     "이 restore 가 만든 pane" if ev.get("pane_is_new") else "등록 신원이 이 restore 중 전환",
                     ev.get("project_dir_source")))
    elif outcome == "seat_only":
        reason = ("★좌석만 확인(agent=%s): %s — 좌석 생존은 관측했으나 **같은 대화가 이어졌다는 증거는 없다**"
                  "(세션 연속성 미측정 · 통과 아님)" % (ev.get("agent"), missing))
    else:
        reason = ("★재개 미확정(정직 unverified · leg=%s): %s · 기대=%r 좌석등록=%r. 자기채점 금지 — "
                  "`cys status --json`(registered_session_id·agent_alive)·`cys read-screen` 으로 확인하라"
                  % (ev.get("leg"), missing, exp, ev.get("registered_now")))
    return outcome, reason


def restore_final_enum(outcomes):
    """역할별 outcome → 최종 enum(순수 함수 · 끝단 `:3106-3122` 순서 그대로 + seat_only 한 칸).
    unverified 가 최우선, 그 다음 fresh(세션 보존 실패를 숨기지 않는다), 그 다음 seat_only,
    남은 비성공은 FAILED(실 미부활을 '세션 미검증' 으로 뭉개지 않는다 — exit 계약 `:111-112`)."""
    if not outcomes:
        return "NOOP"
    vals = set(outcomes.values())
    if vals <= {"verified"}:
        return "VERIFIED"
    if "unverified" in vals:
        return "UNVERIFIED"
    if "fresh" in vals and vals <= {"verified", "fresh", "seat_only"}:
        return "VERIFIED_FRESH"
    if "seat_only" in vals and vals <= {"verified", "seat_only"}:
        return "VERIFIED_SEAT_ONLY"
    return "FAILED"


def deploy_verdict_for(final, completeness):
    """deploy 판정 매퍼(순수 함수 · 종전 `cmd_deploy` 분기 그대로 + VERIFIED_SEAT_ONLY 를 성공으로 명시).
    ★D1: 이 값을 성공 집합에 넣지 않으면 codex/gemini 역할 하나가 있는 부서의 **모든 배포**가 DEGRADED(3)로
    떨어지고 차단기 리셋(`:4248`)도 건너뛴다 — 비차단 drill 은 전부 --stub 이라 어느 레인도 보지 못한다."""
    if final == "LEASE_HELD":
        return "LEASE_HELD", 3
    if completeness == "NOOP" and final == "NOOP":
        return "COMPLETE", 0
    if completeness == "COMPLETE" and final in ("VERIFIED", "VERIFIED_FRESH", "VERIFIED_SEAT_ONLY"):
        return "COMPLETE", 0
    if completeness == "COMPLETE":
        return "DEGRADED", 3
    return "FAILED", 1


def f1_result_partition(target_roles, outcomes, roles):
    """★리뷰 R2(minor-3): restore 결과의 fresh 분할(순수 함수) → (fresh_roles, fresh_reasons, fresh_fallback_roles, f1_roles).
    fresh_roles = outcome 'fresh' 전부 · fresh_reasons = 그 역할들의 fresh_reason(부재=poison · 구 저널) ·
    fresh_fallback_roles = 그중 독약 강등(Phase11 의 본래 뜻 · 하네스 `poison_downgraded_to_fresh` 등식 대조 키) ·
    f1_roles = 그중 F-1 세션 부재(no_session*). unverified 역할은 어느 목록에도 들지 않는다."""
    fresh_roles = [r for r in target_roles if outcomes.get(r) == "fresh"]
    fresh_reasons = {r: (roles.get(r) or {}).get("fresh_reason", "poison") for r in fresh_roles}
    fresh_fallback_roles = [r for r in fresh_roles if fresh_reasons[r] == "poison"]
    f1_roles = [r for r in fresh_roles if fresh_reasons[r] in F1_FRESH_REASONS]
    return fresh_roles, fresh_reasons, fresh_fallback_roles, f1_roles


def migrate_f1_journal(j):
    """미배포 HEAD(5d6efa4) 저널 형식 이관 — F-1 예상을 `fresh_fallback`(결과 플래그)에 실었던 레코드를
    `fresh_expected` 로 옮기고, 증거 없이 done 된 verify 를 해제한다(재검증 대상). 독약(poison) 레코드는 무접촉.
    반환: 이관된 역할 목록(호출부가 jevent 로 남긴다)."""
    moved = []
    for role, rr in (j.get("roles") or {}).items():
        if not isinstance(rr, dict):
            continue
        if rr.get("fresh_reason") in F1_FRESH_REASONS and rr.get("fresh_fallback"):
            rr.pop("fresh_fallback", None)
            rr["fresh_expected"] = True
            v = (rr.get("stages") or {}).get("verify")
            if isinstance(v, dict) and v.get("done") and rr.get("fresh_evidence") is None:
                v["done"] = False
            moved.append(role)
            continue
        # ★리뷰 R1b: 직전 미배포 HEAD(dc3a158) 형식 — fresh 를 각성 증거만으로 확정(세션 소유·신선 증거 없음).
        #   캐시된 '성공' 이 dedup 으로 살아남지 않게 verify done 을 해제한다(검증기만 바꾸면 캐시가 남는다 — codex).
        if rr.get("fresh_expected") and rr.get("outcome") == "fresh":
            fev = rr.get("fresh_evidence")
            # ★리뷰 R2: ef1d3e4 형식(주입 증거의 세션 귀속 `reinject_sid` 없음)도 캐시 성공을 무효화한다.
            # ★리뷰 R3(codex major): 44713ff 형식(직전 결속 `reinject_sid_before` 없음)도 무효화한다 — 그 레코드는
            #   정확히 지금 고치는 경쟁(등록 전 주입 → 다른 세션 등록)의 산물일 수 있고, 검증기만 고치면 캐시된
            #   '성공' 이 dedup 으로 살아남는다. 무효화의 귀결은 재검증(스폰 0 · 좌석 무접촉)이지 파괴가 아니다.
            bound = (rr.get("reinject_sid") is not None
                     and rr.get("reinject_sid") == rr.get("observed_sid")
                     and rr.get("reinject_sid_before") == rr.get("observed_sid"))
            if not (isinstance(fev, dict) and fev.get("provenance") == "new" and bound):
                v = (rr.get("stages") or {}).get("verify")
                if isinstance(v, dict) and v.get("done"):
                    v["done"] = False
                    moved.append(role)
    return moved


# ---------------- ★D3(0.14.55): fresh 표지를 **그것을 쓴 부팅**으로 범위 한정 ----------------
# 결함 D5H-20261028-PHOENIX-STALE-FRESH-MARKER · 설계 DESIGN.md(d1a4037e)+R2(7a90a1b5)+R3(14f45914).
#
# ★무엇이 결함이었나: 저널은 부팅을 넘어 산다(자동복원은 `restore --auto` 뿐이라 티켓이 늘 "default" —
#   `journal-default.json`). 그런데 fresh 표지(`fresh_fallback` 등)는 **한 번의 실행 결과**인데 해제 자리가
#   `migrate_f1_journal` 의 구판 형식 이관 한 곳뿐이고 그 조건이 F-1 사유를 요구해 `"poison"` 레코드는 거기
#   **도달하지 못한다**. 그 결과 지난 부팅의 표지가 이번 부팅의 verify 첫 조건으로 읽혀 증거 0으로 'fresh' 를
#   내고 VERIFIED_FRESH·exit 0 이 됐다(관문에 갇힌 좌석도 성공으로 셌다).
# ★왜 '지우기' 가 아니라 '범위 한정' 인가: 표지는 그것을 쓴 실행에 대해서는 **참**이다. 그래서 stage 마킹이
#   이미 쓰는 세대 규율(`stage_done`)을 그대로 빌려, **이 부팅이 쓴 표지만** 살린다.
FRESH_MARKER_KEYS = ("fresh_fallback", "fresh_reason", "fresh_expected", "fresh_pre_sids",
                     "fresh_pre_dir", "fresh_evidence",
                     # ★F-1 잔여: `f1_fresh_verify` 의 provenance 축 입력들(이전 부팅 값이 새 세션을
                     #   'pre_existing'·'evidence_unbound' 로 만든다) — 표지와 함께 범위 한정한다.
                     "observed_sid_source", "reinject_sid", "reinject_sid_before")

# ★`expected_sid`·`observed_sid` 는 **일부러 넣지 않는다**: spawn 단계가 live surface 를 가진 need 역할마다
#   verify 앞에서 `expected_sid` 를 다시 쓰고(아래 spawn 블록) resume 단계가 `observed_sid` 를 다시 쓴다 ⇒
#   지워도 되살아나므로, 엄격성은 `fresh_scope_guard_fires` 가 만든다(설계 R2 §2-2).
FRESH_SCOPE_KEYS = ("fresh_scope_stripped", "fresh_scope_epoch")


def marker_is_current(rr, epoch):
    """이 역할 레코드의 fresh 표지가 **이번 부팅의 것**인가 — `stage_done` 의 세대 규율을 그대로 복제한다.

    대조(같은 순서·같은 방향):
      · `if not EPOCH_GATE: return True`  ← 레거시 모드는 세대를 **무시**한다(stale 취급이 아니다)
      · `if cur is None: return False`    ← 세대 미상은 보수적으로 stale
      · `return s.get("epoch") == cur`    ← 마킹 세대 부재·상이면 stale
    ⛔한 파일에 '이 부팅' 정의를 둘로 두지 않기 위해 값도 같은 `_ACTIVE_EPOCH` 를 쓴다."""
    if not EPOCH_GATE:
        return True
    if epoch is None:
        return False
    return rr.get("fresh_epoch") == epoch


def scope_fresh_markers(j, epoch):
    """낡은 fresh 표지를 걷어내고, 걷어냈다는 사실을 **이번 부팅 이름으로** 남긴다. 반환 [(role, 사유)].

    ★표식(`FRESH_SCOPE_KEYS`)은 **파생 상태**다 — 입력이 아니다:
      ⑴저장된 세대가 이번 부팅이 **아닐 때만** 지운다(같은 부팅의 재시도에서는 **보존** — 데몬은 0 이 아닌
        종료코드에 1회 재시도하므로 같은 세대에서 이 함수가 다시 돈다).
      ⑵「걷어낼 것이 있나」 판정은 `FRESH_MARKER_KEYS` **만** 본다. ⛔표식을 그 판정에 넣으면 패스가 자기
        표식을 보고 매 부팅 다시 표식을 달아 **영구 적색**이 된다(설계 R3 §1 — 실측으로 잡은 함정이다).
      ⑶실제로 걷어낸 그 패스만 표식을 쓴다.
    ⛔예외는 삼키지 않고 **걷어내는 쪽**으로 접는다(엄격 방향) — 보존 쪽으로 접으면 거짓 성공이 살아난다."""
    out = []
    for role in list((j.get("roles") or {})):
        rr = (j.get("roles") or {}).get(role)
        if not isinstance(rr, dict):
            continue
        if rr.get("fresh_scope_epoch") != epoch:      # ⑴ 이번 부팅의 표식이 아니면 제거
            for k in FRESH_SCOPE_KEYS:
                rr.pop(k, None)
        if not any(k in rr for k in FRESH_MARKER_KEYS):   # ⑵ 표지 자체로만 판정
            continue
        try:
            if marker_is_current(rr, epoch):
                continue
            why = ("세대 미상(status --json 판독 실패)" if epoch is None
                   else "표지에 세대 없음(이 수리 이전 저널)" if rr.get("fresh_epoch") is None
                   else "표지 세대 %s ≠ 이번 부팅 %s" % (rr.get("fresh_epoch"), epoch))
        except Exception as _e:
            # ★예외 경로(건너뛰기가 아니다): 판정이 불가능하면 표지를 **신뢰하지 않는다**.
            why = "범위 판정 실패(%s) — 표지를 걷어낸다(보존하지 않는다)" % type(_e).__name__
        for k in FRESH_MARKER_KEYS:
            rr.pop(k, None)
        rr.pop("fresh_epoch", None)   # ★스탬프도 표지와 함께 — 남겨 두면 읽히지 않는 찌꺼기가 된다
        rr["fresh_scope_stripped"] = why
        rr["fresh_scope_epoch"] = epoch               # ⑶ 걷어낸 패스만 표식을 쓴다
        out.append((role, why))
    return out


def fresh_scope_guard_fires(rr, epoch):
    """이번 부팅에서 낡은 표지를 걷어낸 역할인가 — verify 의 비-F1 분기 **첫 조건**이 이것을 본다.

    ★왜 필요한가: 표지를 걷어낸 역할을 그대로 두면 `legacy_verify_outcome` 로 내려가는데, 그 비교의 두 변은
      **같은 topology 필드**(기대=roster 병합한 `session_id` · 관측=`_topology_session_for`)라 값이 같아
      'verified' 가 나온다 ⇒ 걷어내기만으로는 **거짓 VERIFIED** 다(설계 R2 §1·R3, 실측 반증).
      그래서 이 부팅에 판정 재료가 없다는 사실을 **독립적으로** 보고한다. ⛔표식의 존재만으로 발화하지 않고
      세대 일치를 요구한다 — 그렇지 않으면 다음 부팅이 영구 적색이 된다."""
    return bool(rr.get("fresh_scope_stripped")) and rr.get("fresh_scope_epoch") == epoch


def p11_seat_evidence(row):
    """Phase 11(독약 강등) 표지가 **이번 부팅의 것**일 때도 좌석이 말해 주어야 'fresh' 다 → (ok, 미충족사유).

    ★조건 목록은 `f1_fresh_verify` 의 좌석 축과 **내용·순서가 같다**(검체 `d3_seat_condition_lists_identical`
      이 소스에서 두 목록을 뽑아 대조한다). ⛔`f1_fresh_verify` 는 **리팩터하지 않는다** — 그 함수는 `ev` 를
      채우고 `missing` 문자열을 **순서대로** 쌓으며 출하 검체 7곳이 그 값을 읽는다(0.14.55 범위 밖)."""
    if not isinstance(row, dict):
        return False, "status 행 부재(surface 미발견 또는 status --json 실패)"
    if row.get("exited") is not False:
        return False, "exited≠false"
    if row.get("agent_alive") is not True:
        return False, "agent_alive≠true"
    if "gate_pending" not in row:
        return False, "gate_pending 키 부재(구 데몬 · 관문 통과 판정 불가)"
    if row.get("gate_pending") is not None:
        return False, "gate_pending 보류(관문 보류 · 주입 0)"
    return True, None


def _which(name):
    import shutil
    return shutil.which(name)


# ★W1/B3·§5-1: 표준 설치 경로 폴백 후보(GUI/데몬 최소 PATH 에 cys 가 없을 때). 라이브 실증(2026-07-06):
#   GUI 기동 데몬 PATH=/usr/bin:/bin:/usr/sbin:/sbin 뿐 → /opt/homebrew/bin/cys 미탐색 → 리터럴 'cys'
#   FileNotFoundError → auto-restore exit 1 침묵사. 폴백은 identity-check 통과 시에만 채택한다.
_CYS_STD_PATHS = ["/opt/homebrew/bin/cys", "/usr/local/bin/cys"]


def _extract_version(text):
    """`cys --version`('cys 0.12.20') / daemon.version('0.12.20') 에서 x.y.z 를 추출(진단 로깅용)."""
    m = re.search(r"\d+\.\d+\.\d+", text or "")
    return m.group(0) if m else ""


# ★W1 identity 3중 대조 필드(§5-1② · codex R3 blocking): 버전 문자열 단일 대조는 shadowing 구멍
#   (같은 version 문자열의 다른 빌드·다른 embedded pack·다른 protocol 이 통과). 3필드 전건 일치를 요구한다.
_IDENTITY_FIELDS = ("build_id", "embedded_pack_hash", "protocol_version")

# ★W1(gate2): 해석된 cys 의 identity 검증 상태(결과 JSON `cys_identity` 로 노출).
#   "verified"=3중 대조 match · "degraded-unverified"=inconclusive 채택(데몬 미도달 등 — 검증 통과 아님·정직 분리).
#   mismatch 는 채택 자체가 없다(exit 6). None=미해석(직접 함수 호출 등).
_CYS_IDENTITY = None

# 재시도 파라미터(gate2 fix 2a·gemini): 데몬 소켓 기동 직후 status 미도달(inconclusive) 레이스 해소.
_IDENTITY_RETRY_TRIES = int(os.environ.get("PHOENIX_IDENTITY_RETRY_TRIES", "2"))
_IDENTITY_RETRY_SLEEP = float(os.environ.get("PHOENIX_IDENTITY_RETRY_SLEEP", "1.0"))


def _cys_self_identity(candidate):
    """후보 cys 자신의 3필드 self-report(`cys phoenix-identity` — 데몬 불요·컴파일타임 상수). 실패=None."""
    try:
        r = _run_decoded([candidate, "phoenix-identity"], timeout=10)
    except (subprocess.TimeoutExpired, FileNotFoundError, OSError):
        return None
    try:
        return json.loads(r.stdout or "{}")
    except Exception:
        return None


def _daemon_identity(candidate, socket):
    """대상 데몬의 3필드(`cys status --json`.daemon). 서브프로세스 실패/미도달/파싱실패=None."""
    cmd = [candidate]
    if socket:
        cmd += ["--socket", socket]
    cmd += ["status", "--json"]
    try:
        r = _run_decoded(cmd, timeout=12)
    except (subprocess.TimeoutExpired, FileNotFoundError, OSError):
        return None
    try:
        return (json.loads(r.stdout or "{}").get("daemon") or {})
    except Exception:
        return None


def _cys_identity_check(candidate, socket):
    """★3중 대조(§5-1②): 후보 self-report(phoenix-identity) ↔ 대상 데몬 status.daemon 의
    build_id·embedded_pack_hash·protocol_version 전건 일치 검증. 반환 (status, field, detail):
      · ('match', None, detail)        전 3필드 일치(같은 빌드·팩·프로토콜 확증)
      · ('mismatch', <field>, detail)  특정 필드 불일치/부재(다른 빌드/팩/프로토콜 — shadowing 차단, 어느 필드인지 명시)
      · ('inconclusive', reason, '')   self-report 또는 데몬 status 미도달로 대조 불가."""
    self_id = _cys_self_identity(candidate)
    if not self_id:
        return ("inconclusive", "self-report(phoenix-identity) 실패 — 구버전 cys(커맨드 부재) 의심", "")
    dmn = _daemon_identity(candidate, socket)
    if not dmn:
        return ("inconclusive", "데몬 status 미도달(대조 불가)", "")
    for f in _IDENTITY_FIELDS:
        sv, dv = self_id.get(f), dmn.get(f)
        if not sv or not dv:
            return ("mismatch", f, "self=%r daemon=%r(필드 부재 — 구버전/legacy 의심)" % (sv, dv))
        if sv != dv:
            return ("mismatch", f, "self=%r daemon=%r" % (sv, dv))
    return ("match", None, "build_id=%s proto=%s" % (self_id.get("build_id"), self_id.get("protocol_version")))


def _identity_with_retry(candidate, socket):
    """★gate2 fix 2a(gemini): inconclusive 는 데몬 소켓 기동 직후 status 미도달 레이스일 수 있으므로,
    1s 간격 재시도 후 재대조한다(mismatch·match 는 즉시 확정 — 재시도 불요). 최종 (status, field, detail)."""
    status, field, detail = _cys_identity_check(candidate, socket)
    tries = 0
    while status == "inconclusive" and tries < _IDENTITY_RETRY_TRIES:
        tries += 1
        time.sleep(_IDENTITY_RETRY_SLEEP)
        status, field, detail = _cys_identity_check(candidate, socket)
    return status, field, detail


def _accept_with_identity(socket, candidate, source_label, allow_inconclusive):
    """★gate2 fix 1·2: 후보 cys 를 3중 identity 계약으로 채택/거부한다(PHOENIX_CYS·PATH·표준경로 공통 경로).
      · match        → 채택(_CYS_IDENTITY='verified')
      · mismatch     → 어디서든 즉사(exit 6·불일치 필드 명시) — 적극적 모순은 availability 명분으로 통과 불가
      · inconclusive → allow_inconclusive 면 채택하되 **'검증 통과'가 아니라 degraded availability exception**으로
                       분리 기록(_CYS_IDENTITY='degraded-unverified'·저널+stderr). 아니면 exit 6.
    ★fix 2c(provenance): 'Rust 가 주입했다'는 출처를 env 토큰으로 증명하는 방식은 채택하지 않는다 — env 토큰은
       위조 가능해 shadowing 을 못 막는다(같은 토큰을 심으면 우회). 정직한 해법은 검증 실패를 숨기지 않고
       degraded 로 분리 보고하는 것(availability 는 지키되 'verified' 라 거짓말하지 않는다)."""
    global _CYS_IDENTITY
    status, field, detail = _identity_with_retry(candidate, socket)
    if status == "match":
        _CYS_IDENTITY = "verified"
        sys.stderr.write("[phoenix] cys 채택(%s): %s — 3중 identity match(%s)\n" % (source_label, candidate, detail))
        sys.stderr.flush()
        return candidate
    if status == "mismatch":
        _resolve_die(socket, "cys(%s=%s) identity 3중 대조 불일치 — 불일치 필드=%s (%s). "
                     "다른 빌드/팩/프로토콜 스큐 차단·exit 6." % (source_label, candidate, field, detail), 6)
    # inconclusive
    if not allow_inconclusive:
        _resolve_die(socket, "cys(%s=%s) identity inconclusive(%s) — positive proof 요구 경로라 채택 거부·exit 6. "
                     "PHOENIX_CYS 로 이 데몬과 동일 빌드의 cys 를 명시하라." % (source_label, candidate, field), 6)
    _CYS_IDENTITY = "degraded-unverified"
    _resolve_journal_mark(socket, "degraded",
                          "cys(%s=%s) identity inconclusive(%s) — availability 위해 채택하되 '검증 통과' 아님"
                          "(degraded-unverified 분리 보고)." % (source_label, candidate, field))
    sys.stderr.write("[phoenix] ★degraded availability exception: cys(%s=%s) identity **unverified(degraded)** — "
                     "재시도 후에도 inconclusive(%s). 채택하되 3중 대조 미완(검증 통과 아님).\n"
                     % (source_label, candidate, field))
    sys.stderr.flush()
    return candidate


# _resolve_cys(record=False) 동안만 False — resolve 저널 3 헬퍼가 journal-resolve.json 을 쓰지 않는다(0.14.56 plan,
# 같은 identity 계약·같은 exit 6). 쓰기 금지 경로(plan)가 아니면 언제나 True.
_RESOLVE_RECORD = True


def _resolve_journal_start(socket):
    """★gemini major: _resolve_cys die 전에 저널 뼈대(ticket=resolve·타임스탬프·stage=resolve_cys)를 먼저
    생성한다 — die 로 무단 종료해도 저널에 시도 이력이 남게 하는 관측 사각 제거. best-effort."""
    if not _RESOLVE_RECORD:
        return
    try:
        j = load_journal(socket, "resolve")
        jevent(j, "*", "resolve_cys", "start", "cys 실행 경로 해석 시작")
        save_journal(socket, "resolve", j)
    except Exception:
        pass


def _resolve_journal_mark(socket, status, msg):
    """resolve 저널에 이벤트 1건 기록(degraded 채택 등 — die 아닌 경로). best-effort."""
    if not _RESOLVE_RECORD:
        return
    try:
        j = load_journal(socket, "resolve")
        jevent(j, "*", "resolve_cys", status, msg[:280])
        save_journal(socket, "resolve", j)
    except Exception:
        pass


def _resolve_die(socket, msg, code):
    """★gemini major: resolve 실패를 저널에 기록한 뒤 die — 침묵사(저널 무이력 종료) 차단."""
    if _RESOLVE_RECORD:
        try:
            j = load_journal(socket, "resolve")
            jevent(j, "*", "resolve_cys", "fail", msg[:280])
            j.setdefault("resolve", {})["failed_at"] = _now()
            save_journal(socket, "resolve", j)
        except Exception:
            pass
    die(msg, code=code)


def _resolve_cys(socket, record=True):
    """cys 실행 경로 해석(§5-1 W1). 우선순위: PHOENIX_CYS > which('cys') > 표준경로 폴백.
    ★리터럴 'cys' 최종 폴백은 제거됨 — PATH 미해석 침묵 통과가 FileNotFoundError→exit 1 침묵사 근원(2026-07-06).
    ★gate2: 모든 실행 경로(PHOENIX_CYS·_which PATH·표준경로)에 3중 identity 계약을 적용한다 — 어느 경로든
       mismatch=exit 6. inconclusive 정책만 경로별 차등:
      · PHOENIX_CYS(명시)·_which PATH 후보 → X_OK + identity. inconclusive 는 재시도 후 degraded-unverified 로
        채택(분리 보고) — 하네스·격리·비데몬 서브커맨드에서 데몬 미도달 inconclusive 가 정상 존재하므로.
      · 표준경로 폴백(PATH·PHOENIX_CYS 모두 미해석) → positive proof 요구: **match 만** 채택(inconclusive=exit 6).
      · PHOENIX_STRICT_CYS=1 / 하네스(--socket·PHOENIX_FORBID_LIVE) → 표준경로 폴백 자체 금지(미해석=exit 6).
    실패·채택·degraded 전부 저널·stderr(→cysd phoenix-restore.log)에 기록한다.
    record=False(plan): 같은 계약·같은 exit 6, 저널(journal-resolve.json)만 쓰지 않는다 — stderr 는 그대로."""
    global _RESOLVE_RECORD
    _RESOLVE_RECORD = bool(record)
    try:
        return _resolve_cys_body(socket)
    finally:
        _RESOLVE_RECORD = True


def _resolve_cys_body(socket):
    _resolve_journal_start(socket)
    explicit = os.environ.get("PHOENIX_CYS")
    if explicit:
        if not (os.path.isfile(explicit) and os.access(explicit, os.X_OK)):
            _resolve_die(socket, "PHOENIX_CYS(%s) 실행 불가(파일 부재/실행권한 없음) — 무검증 수용 금지·exit 6." % explicit, 6)
        return _accept_with_identity(socket, explicit, "PHOENIX_CYS", allow_inconclusive=True)
    found = _which("cys")
    if found:
        # ★gate2 fix 1(BLOCKING): PATH 후보도 identity gate 를 우회하지 않는다(과거엔 곧바로 return).
        return _accept_with_identity(socket, found, "PATH(which)", allow_inconclusive=True)
    # 여기부터 표준경로 폴백 — PATH·PHOENIX_CYS 모두 cys 미해석.
    strict = os.environ.get("PHOENIX_STRICT_CYS") == "1"
    harness = bool(socket) or os.environ.get("PHOENIX_FORBID_LIVE") == "1"
    if strict:
        _resolve_die(socket, "PHOENIX_STRICT_CYS=1 이나 cys 를 PHOENIX_CYS/PATH 로 해석하지 못했다 — 표준경로 폴백 "
                     "금지(exit 6). Rust auto-restore 의 PHOENIX_CYS 주입이 누락됐을 수 있다(B3).", 6)
    if harness:
        _resolve_die(socket, "하네스 모드(--socket/PHOENIX_FORBID_LIVE)에서 cys 미해석 — 표준경로 폴백 금지"
                     "(테스트 독립성·exit 6). 격리 실행은 PHOENIX_CYS 로 대상 cys 를 명시하라.", 6)
    for c in _CYS_STD_PATHS:
        if os.path.isfile(c) and os.access(c, os.X_OK):
            # 표준경로는 PATH-미해석 추측 후보 — positive proof(match) 요구(inconclusive 도 거부).
            return _accept_with_identity(socket, c, "표준경로", allow_inconclusive=False)
    _resolve_die(socket, "cys 실행 경로 미해석(PHOENIX_CYS·PATH·표준경로 %s 모두 실패) — 리터럴 폴백 제거됨"
                 "(침묵사 방지·exit 6)." % _CYS_STD_PATHS, 6)


def die(msg, code=2):
    sys.stderr.write("[phoenix][FATAL] %s\n" % msg)
    sys.exit(code)


def _force_utf8_stdio():
    """★(0.14.48 · A) 이 프로세스의 stdout·stderr 를 UTF-8 로 재설정한다 — `main()` 첫 줄에서만 부른다.

    왜: 데몬은 자동 복원용 phoenix 를 UTF-8 강제 변수 없이 띄우고 stdout 을 파일로 돌린다. 그러면 파이썬은
    시스템 기본 코드페이지(한국어 윈도우 cp949 · 영문 윈도우 cp1252)로 쓰는데, 로그·결과 JSON 의 줄표(—)·★·한글이
    그 코드페이지에 없으면 UnicodeEncodeError 로 복원 전체가 종료코드 1 이 됐다(실측: 윈도우 11 러너 cp1252 ·
    맥 cp949 모의). 코드가 인코딩을 직접 적으면 인터프리터가 어떤 모드로 뜨든 결과가 같다.
    · errors="backslashreplace" — 대리 문자처럼 UTF-8 로도 못 쓰는 값이 와도 죽지 않는다.
    · None·닫힌 스트림·reconfigure 가 없는 대역은 그대로 둔다(지원 전제 = 열린 표준 스트림).
    · import 시점에는 부르지 않는다 — 이 모듈을 불러 쓰는 쪽의 stdout 을 import 만으로 바꾸지 않는다."""
    for stream in (sys.stdout, sys.stderr):
        try:
            if stream is not None:
                stream.reconfigure(encoding="utf-8", errors="backslashreplace")
        except Exception:
            pass


def log(msg):
    line = "[phoenix] %s\n" % msg
    try:
        try:
            sys.stdout.write(line)
        except UnicodeEncodeError:
            # ★(0.14.48 · A) `main()` 을 거치지 않은 호출(이 모듈을 import 해 쓰는 경로)은 stdout 이 재설정돼 있지 않다 —
            #   그 스트림이 못 쓰는 글자는 이스케이프로 바꿔 남긴다. 진단 한 줄 때문에 복원이 죽지 않는다.
            #   (다시 쓰는 것은 write 가 실패했을 때뿐이다 — flush 실패로는 같은 줄을 두 번 쓰지 않는다.)
            enc = getattr(sys.stdout, "encoding", None) or "ascii"
            sys.stdout.write(line.encode(enc, "backslashreplace").decode(enc, "replace"))
        sys.stdout.flush()
    except (ValueError, AttributeError, OSError, LookupError):
        pass  # 진단 스트림에 쓰지 못함(닫힘 · 없음 · write/flush 의 OSError) — 버린다 · 죽지 않는다


_SNAP_MOD = None


def _snap_mod():
    """형제 파일 javis_state_snapshot 모듈 로드·캐시. Windows 파이프→state_dir 매핑 규칙의 단일 소스이며
    (Rust state.rs 정합) phoenix 는 여기서 재사용한다(중복 구현 금지). mac 경로는 이 함수를 호출하지 않는다."""
    global _SNAP_MOD
    if _SNAP_MOD is None:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import javis_state_snapshot as _s
        _SNAP_MOD = _s
    return _SNAP_MOD


def _win_pipe_slug(socket):
    """Windows named pipe 슬러그 — 규칙 단일 소스는 javis_state_snapshot(중복 구현 금지)."""
    return _snap_mod()._win_pipe_slug(socket)


def _win_state_dir_for_socket(socket):
    """Windows 소켓(named pipe)→상태 디렉터리 — 규칙 단일 소스는 javis_state_snapshot(중복 구현 금지)."""
    return _snap_mod()._win_state_dir_for_socket(socket)


def state_dir_for(socket):
    """소켓 경로에서 데몬 상태 디렉터리를 파생. unix=소켓 부모(하네스 격리 계약과 동일) ·
    Windows=named pipe 슬러그 매핑(Rust state_dir 규칙 — 파이프엔 파일시스템 부모가 없다)."""
    if socket:
        if IS_WINDOWS:
            return _win_state_dir_for_socket(socket)
        return os.path.realpath(os.path.dirname(socket))
    # 소켓 미지정 시 라이브 기본
    return LIVE_STATE


def phoenix_home_path(socket):
    """<상태 디렉터리>/phoenix/ 경로만 계산한다 — 디렉터리를 만들지 않는다(0.14.56 plan: 읽기 경로는 쓰지 않는다).
    PHOENIX_FORBID_LIVE 거부는 phoenix_home 과 같다."""
    sd = state_dir_for(socket)
    if sd == LIVE_STATE and os.environ.get("PHOENIX_FORBID_LIVE") == "1":
        die("라이브 상태 디렉터리(%s) 대상 실행이 opt-out(PHOENIX_FORBID_LIVE=1)으로 거부됐다. "
            "격리 하네스에서 개발하려면 --socket 으로 하네스 소켓을 주거나 PHOENIX_FORBID_LIVE 를 해제하라." % sd)
    return os.path.join(sd, "phoenix")


def phoenix_home(socket):
    """저널·산출 루트 = <상태 디렉터리>/phoenix/. 라이브 상태 파일 자체는 절대 건드리지 않는다(phoenix/ 하위만).
    ★제품 기본값 — 상시 라이브(기본 허용). opt-out PHOENIX_FORBID_LIVE=1 일 때만 라이브 대상 거부.
    쓰는 쪽이 부른다 — phoenix_home_path 에 makedirs 를 더한 것."""
    home = phoenix_home_path(socket)
    os.makedirs(home, exist_ok=True)
    return home


class _CapR:
    """subprocess 결과 대역(returncode/stdout/stderr) — _run_capture 반환형.

    ★리뷰 R3b(codex): `stderr_raw` 는 **분류에 쓰지 않는 원문 stderr** 다. 타임아웃 시 `stderr` 는
    진단 문안("TIMEOUT %ss")으로 대체되는데, 그 문안이 실제 CLI 출력(예: `[launch-agent] fresh 각성`)을
    덮으면 관측 채널이 조용히 사라진다. 분류기(`classify_reinject_result` 등)는 종전대로 `stderr` 만 보고,
    관측 전용 소비처(`spawn_production`)만 이 원문을 함께 읽는다 — 타임아웃을 ACK 로 오분류하지 않는다."""
    def __init__(self, returncode=124, stdout="", stderr="", stderr_raw=""):
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr
        self.stderr_raw = stderr_raw


def _run_capture(cmd, env, timeout):
    """★Windows hang 방지 캡처(CI run 28733378888 케이스③ 12분 hang 수리). 파이프 대신 임시파일로 stdout/stderr 를
    받고 '직접 자식(cys.exe) 종료'만 기다린다 — 데몬을 스폰하지 않는 명령에도 안전하고, 스폰하는 명령(cys list)에서
    치명적이다: `cys list` 는 detached cysd 를 스폰하는데 Rust spawn 이 bInheritHandles=TRUE 라, 파이썬 subprocess 가
    cys.exe 에 물려준 inheritable 파이프 write 핸들을 cysd 가 상속해 계속 연다. 그러면 subprocess.run(capture_output=
    True)+communicate() 는 EOF 를 영영 못 받아 hang 하고, timeout 후 정리 communicate() 는 timeout 이 없어 무한 대기한다
    (=CI 12분 스텝 타임아웃). 임시파일 리다이렉트는 파이프 EOF 문제를 없애고, p.wait() 는 데몬이 아니라 cys.exe 종료만
    기다린다(cys.exe 는 lazy-spawn 후 곧 종료). 크로스플랫폼(테스트는 mac 에서도 가능). 반환=_CapR."""
    import tempfile
    of = tempfile.TemporaryFile()
    ef = tempfile.TemporaryFile()
    r = _CapR()
    try:
        try:
            p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=of, stderr=ef, env=env)
        except (FileNotFoundError, OSError) as e:
            # ★codex major(Windows 대칭): cys.exe 미해석/실행불가 → 비구조화 crash 대신 구조화 실패(rc=127).
            r.returncode = 127
            r.stderr = "cys 실행 불가(%s: %s) cmd=%r" % (type(e).__name__, e, cmd)
            return r
        try:
            p.wait(timeout=timeout)
            r.returncode = p.returncode
        except subprocess.TimeoutExpired:
            for killer in (lambda: p.kill(),):
                try:
                    killer()
                except Exception:
                    pass
            try:
                p.wait(timeout=5)
            except Exception:
                pass
            r.returncode = 124
        of.seek(0); ef.seek(0)
        r.stdout = of.read().decode("utf-8", "replace")
        se = ef.read().decode("utf-8", "replace")
        r.stderr = se if se else ("TIMEOUT %ss" % timeout if r.returncode == 124 else "")
        r.stderr_raw = se  # ★리뷰 R3b: 문안 대체와 무관한 원문(관측 전용 · 분류 미사용)
    finally:
        of.close(); ef.close()
    return r


def _decode_captured(b):
    """타임아웃이 잘라 온 캡처 바이트를 **손실 없이·예외 없이** 문자열로 만든다.

    ★리뷰 R4(codex major): 종전엔 `b.decode()`(strict UTF-8)였다. 타임아웃은 출력을 멀티바이트 문자
    **한가운데서** 자를 수 있고(완전한 fresh 각성 줄 + 뒤에 `0xe2` 한 바이트), 그때 이 표현식이
    `UnicodeDecodeError` 를 던져 `cys()` 밖으로 나가 `spawn_production()` 이 통째로 죽었다 —
    관측을 보존하고 유계 실패를 보고하는 대신, 남은 복원 단계를 **버리는** 경로였다(치명위험 ③).
    Windows 캡처 경로(`_run_capture`)는 이미 `("utf-8", "replace")` 로 읽고 있었다 — 대칭 회복이다.
    바이트가 아닌 입력(str · None · 구 파이썬의 빈 값)은 그대로/빈 문자열로 접는다."""
    if b is None:
        return ""
    if isinstance(b, bytes):
        return b.decode("utf-8", "replace")
    return b or ""


def _dec_any(b):
    """★(0.14.48 · A) 상대가 **무슨 인코딩으로 쓰는지 정해져 있지 않은** 출력(운영체제 도구 · 사용자가 준 셸 명령 ·
    자식 파이썬)을 예외 없이 문자열로 만든다. UTF-8 로 먼저 풀고, 안 되면 시스템 기본 인코딩으로 대체 문자와 함께 푼다.
    글자는 표시 · 세대 이름(숫자·영문) 추출 · ASCII 표지(KeepAlive·RunAtLoad) 검색에만 쓰고 — 셋 다 ASCII 라 오독에
    영향받지 않는다 — 성패는 호출처가 종료코드로 본다. 여기서 예외가 나면 이미 실행된 명령의 종료코드까지 잃는다.
    글자의 정확성은 약속하지 않는다(두 인코딩 모두에서 유효한 바이트는 UTF-8 로 읽힌다). (Rust CLI 출력처럼 UTF-8 이 계약인 자리는 `_decode_captured` 를 쓴다.)"""
    if b is None:
        return ""
    if not isinstance(b, bytes):
        return b or ""
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        pass
    try:
        return b.decode(locale.getpreferredencoding(False) or "utf-8", "replace")
    except LookupError:
        return b.decode("utf-8", "replace")


def _run_decoded(cmd, dec=_decode_captured, **kw):
    """★(0.14.48 · A) 하위 프로세스 출력을 **바이트로 받아 명시적으로** 푼다 — `text=True`(= 부모의 기본 인코딩으로 풀기)를
    쓰지 않는다. 종전에는 cp949 부모가 `cys status --json` 의 UTF-8 출력(좌석 제목·작업 폴더의 한글)을 받다
    UnicodeDecodeError 로 복원 본체에 닿기도 전에 죽었다(실측). 반환은 `subprocess.run` 과 같은 꼴이고
    stdout·stderr 만 문자열이다. TimeoutExpired 등 예외는 그대로 올린다(호출처의 기존 처리 유지)."""
    r = subprocess.run(cmd, capture_output=True, **kw)
    r.stdout = dec(r.stdout)
    r.stderr = dec(r.stderr)
    return r


def _run_capture_progress(cmd, env, timeout, stall_s, poll_s=1.0):
    """★리뷰 F1·W4(0.14.42): `_run_capture` 에 **진행 감시**를 더한 실행기 — 상한(timeout) 안이라도 stdout·stderr 가
    stall_s 초 동안 한 바이트도 늘지 않으면 행으로 보고 끊는다(rc 124 · `stalled=True`). 임시파일 캡처라 파이프 EOF
    문제가 없고(_run_capture 와 같은 이유) 크기(fstat)만 본다 — 스레드 0 · 외부 명령 0 · 판독 1초 간격.
    종료 문안은 플랫폼별 종전 경로와 같다: unix 는 타임아웃이면 stderr 를 "TIMEOUT …" 으로 대체(subprocess.run 경로),
    Windows 는 캡처된 stderr 가 있으면 그대로(_run_capture 경로). 원문은 stderr_raw 로 보존한다."""
    import tempfile
    of = tempfile.TemporaryFile()
    ef = tempfile.TemporaryFile()
    r = _CapR()
    r.stalled = False

    def _size():
        try:
            return os.fstat(of.fileno()).st_size + os.fstat(ef.fileno()).st_size
        except Exception:
            return -1          # 판독 불가 = 진행으로 본다(행 판정은 증명될 때만 · 상한은 그대로 선다)

    try:
        try:
            p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=of, stderr=ef, env=env)
        except (FileNotFoundError, OSError) as e:
            r.returncode = 127
            r.stderr = "cys 실행 불가(%s: %s) cmd=%r" % (type(e).__name__, e, cmd)
            return r
        t0 = time.monotonic()
        last_t, last_n = t0, 0
        exited = False
        while True:
            left = timeout - (time.monotonic() - t0)
            if left <= 0:
                break
            try:
                p.wait(timeout=max(0.01, min(poll_s, left)))
                exited = True
                break
            except subprocess.TimeoutExpired:
                pass
            n, now = _size(), time.monotonic()
            if n != last_n or n < 0:
                last_t, last_n = now, n
            elif now - last_t >= stall_s:
                r.stalled = True
                break
        if exited:
            r.returncode = p.returncode
        else:
            try:
                p.kill()
            except Exception:
                pass
            try:
                p.wait(timeout=5)
            except Exception:
                pass
            r.returncode = 124
        of.seek(0)
        ef.seek(0)
        r.stdout = of.read().decode("utf-8", "replace")
        se = ef.read().decode("utf-8", "replace")
        r.stderr_raw = se
        if r.returncode == 124 and (not IS_WINDOWS or not se):
            r.stderr = "TIMEOUT %ss" % timeout + (" (무출력 %ss — 행 의심)" % stall_s if r.stalled else "")
        else:
            r.stderr = se
    finally:
        of.close()
        ef.close()
    return r


# ★리뷰 F1·W4: cys() 무출력 상한(초). spawn_production 이 `cys restore` **한 호출 동안만** 켜고 finally 에서 되돌린다 —
#   그 밖의 cys() 호출(상태 조회·재주입·저널)은 이 값을 보지 않는다(None). 호출 인자로 넘기지 않는 이유: 검체들이 cys()
#   를 고정 서명(`*args, socket, timeout`)의 대역으로 갈아 끼운다 — 새 키워드를 넘기면 그 대역들이 TypeError 로 죽는다.
_CYS_STALL_S = None


def cys(*args, socket=None, timeout=25):
    cmd = [CYS]
    if socket:
        cmd += ["--socket", socket]
    cmd += [str(a) for a in args]
    env = dict(os.environ)
    env.pop("AITERM_SOCKET", None)
    # ★리뷰 F1·W4: 무출력 상한이 켜져 있고 상한보다 작을 때만 진행 감시 실행기(두 플랫폼 공통 · 임시파일 캡처).
    #   상한 이상이면(1단위 · 롤백 노브 90) 무출력 판정이 닿을 수 없으므로 종전 경로 그대로다.
    stall = _CYS_STALL_S
    if stall is not None and stall < timeout:
        return _run_capture_progress(cmd, env, timeout, stall)
    # ★Windows: 임시파일 캡처(_run_capture)로 detached cysd 파이프 상속 hang 회피. mac 은 기존 경로 유지(무회귀).
    if IS_WINDOWS:
        return _run_capture(cmd, env, timeout)
    try:
        r = _run_decoded(cmd, timeout=timeout, env=env)
        return r
    except subprocess.TimeoutExpired as e:
        class _R:
            returncode = 124
            stdout = _decode_captured(e.stdout)
            stderr = "TIMEOUT %ss" % timeout
            # ★리뷰 R3b(codex major): 타임아웃 전까지 나온 stderr 원문을 **버리지 않는다**(Windows 경로는
            #   이미 보존한다 — 대칭). `stderr` 자리를 덮으면 분류기가 타임아웃을 ACK 로 읽을 수 있으므로
            #   별도 필드에 둔다: 관측 전용 소비처(`spawn_production` 의 fresh 각성 줄)만 읽는다.
            stderr_raw = _decode_captured(e.stderr)
        return _R()
    except (FileNotFoundError, OSError) as e:
        # ★codex major: CYS 해석 후에도 파일이 사라지거나 실행 불가면 여기서 비구조화 exit 1 crash 가 났다.
        #   구조화 실패(rc=127)로 강등해 상위 판정(스폰 실패→INCOMPLETE 등)이 정직히 흐르게 한다.
        class _R:
            returncode = 127
            stdout = ""
            stderr = "cys 실행 불가(%s: %s) cmd=%r" % (type(e).__name__, e, cmd)
        return _R()


def get_boot_epoch(socket):
    """boot-epoch = 데몬 기동 세대 식별자. cys status --json 의 daemon.started_at 실측(재시작마다 변경).
    이 값이 저널 완료 마킹의 세대 유효성 기준이다(재부팅을 넘긴 마킹 = stale). 획득 실패 시 None
    → 호출측(stage_done)이 보수적으로 stale 취급(=재spawn, 잘못-skip 아님)."""
    r = cys("status", "--json", socket=socket, timeout=12)
    if getattr(r, "returncode", 1) != 0:
        return None
    try:
        st = json.loads(r.stdout or "{}")
    except Exception:
        return None
    sa = (st.get("daemon") or {}).get("started_at")
    if sa is None:
        return None
    return "sa:%s" % sa


def _atomic_write_json(path, obj, keep_bak=False):
    """tmp+fsync+replace+dir fsync — javis_state_snapshot 과 동일한 원자성 규약.
    ★os.replace(os.rename 아님): 대상이 이미 존재해도 원자적 덮어쓰기. POSIX는 rename과 동일 동작(mac 무변경)이고
    Windows는 os.rename 이 대상 존재 시 FileExistsError 로 죽어(저널은 반복 갱신됨) 반드시 replace 여야 한다.
    ★C2(W3): keep_bak=True 면 새 내용으로 덮기 **직전**에 현재 유효본을 `<path>.bak` 으로 보존한다 —
    손상 폴백 체인의 '직전 유효본' 소스. 현재 파일이 손상(파싱 실패)이면 백업하지 않는다(손상 전파 차단)."""
    d = os.path.dirname(path) or "."   # PKG-3A #14: a bare relative path names the current directory
    os.makedirs(d, exist_ok=True)  # 읽기 경로 헬퍼는 디렉터리를 만들지 않는다(phoenix_home_path) — 쓰는 쪽이 만든다
    tmp = os.path.join(d, ".tmp-%d-%s" % (os.getpid(), os.path.basename(path)))
    try:   # PKG-3A #14: the temp never outlives a failed dump or replace
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(obj, f, ensure_ascii=False, indent=1)
            f.flush()
            os.fsync(f.fileno())
        if keep_bak and os.path.exists(path):
            try:
                if _roster_file_status(path) == "valid":  # 유효본만 .bak 으로 승격(손상 백업 금지)
                    shutil.copy2(path, path + ".bak")
            except Exception:
                pass
        os.replace(tmp, path)
    finally:
        try:
            os.unlink(tmp)
        except OSError:
            pass
    try:
        dfd = os.open(d, os.O_RDONLY)
        os.fsync(dfd)
        os.close(dfd)
    except Exception:
        pass


def read_topology(socket):
    """데몬 상태 디렉터리의 topology.json(위임 대장의 진실). 읽기 전용."""
    sd = state_dir_for(socket)
    p = os.path.join(sd, "topology.json")
    if not os.path.exists(p):
        return {"entries": [], "updated_at": 0, "_path": p, "_missing": True}
    try:
        t = json.load(open(p, encoding="utf-8"))
        t["_path"] = p
        return t
    except Exception as e:
        return {"entries": [], "updated_at": 0, "_path": p, "_error": str(e)}


# ---------------- desired-state 로스터 (Phase 4 · DRILL_LIVE_1 desired-state 침식 수리) ----------------
# 문제(§12): topology.json = persist_topology가 !exited(라이브)만 쓰는 actual-state라, 부분 부활 직후
#   미부활 역할이 선언(desired)에서 삭제된다 → phoenix가 "죽은 역할 0(NOOP)" 오판.
# 수리(§12 원칙2 tombstone): phoenix가 관측 시점에 desired 로스터를 조기·단조 영속(침식 전 전 역할 박제).
#   desired는 관측으로만 늘고, ★tombstone(의도적 폐역)으로만 준다 — transient 사망으로 줄지 않는다.
#   죽은 역할 판정 = desired − 현재 생존. topology 침식과 무관해진다.

def _roster_file_status(path):
    """★C2 sentinel(W4 게이트): 상태파일 3분류 — 부재='missing'(fresh install 정상)·파싱성공='valid'·
    파싱실패='corrupt'. corrupt 를 missing 과 **구분**해, 손상 desired 가 빈 상태(fresh)로 위장해 통과하는
    silent-empty 를 차단하는 근거를 제공한다(현행 load_* 는 corrupt 를 missing 과 동일 빈집합 처리 — 그 구멍)."""
    if not os.path.exists(path):
        return "missing"
    try:
        with open(path, encoding="utf-8") as f:
            json.load(f)
        return "valid"
    except Exception:
        return "corrupt"


def desired_roster_path(socket):
    return os.path.join(phoenix_home_path(socket), "desired_roster.json")


def load_desired_roster(socket):
    p = desired_roster_path(socket)
    if not os.path.exists(p) and _roster_file_status(p + ".bak") == "valid":
        p += ".bak"   # 0156-ROSTER: gone beside its last good copy = damage, not a fresh install (_desired_view says it and holds)
    if os.path.exists(p):
        try:
            d = json.load(open(p, encoding="utf-8"))
            return d.get("roster", {}), set(d.get("tombstones", []))
        except Exception:
            # ★C2: 손상은 침묵 빈집합이 아니라 로그(sentinel 이 run_restore 진입에서 부활 차단). 전체 복원 체인=W3.
            log("★C2 경고: desired_roster 파싱 실패(손상) — %s (빈 상태 반환은 run_restore sentinel 이 차단)" % p)
    return {}, set()


def _snapshot_roster_entries(socket, skipped=None):
    """직전 세대 스냅샷(javis_state_snapshot)의 topology.json 로스터 — §12가 실증한 안전망.
    라이브 상태 디렉터리 대상일 때만 유효(격리 하네스는 자기 topology만 씀). best-effort.
    skipped(list)를 주면 파싱에 실패해 건너뛴 세대 이름을 거기에 덧붙인다(0.14.56 plan P7) — 반환값은 같다."""
    if state_dir_for(socket) != LIVE_STATE:
        return {}
    snap = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_state_snapshot.py")
    gen_root = os.path.join(HOME, ".cys", "state-generations")
    try:
        gens = sorted(g for g in os.listdir(gen_root) if re.match(r"\d{8}T\d{6}Z", g))
    except Exception:
        return {}
    # ★E3 주의(gemini W6): 여기는 단일 '최신 세대' 선택(heal 소스)이라 GC 처럼 union 보호가 불가능하다.
    #   mtime max 를 쓰면 cp/touch 오염 세대가 '최신'으로 오선택돼 stale topology 로 heal 할 위험이 있어,
    #   명목(이름) 기준을 유지한다(best-effort 소스 — 데이터 손실 아님). P2-5 의 실질 수리(오삭제 방어)는
    #   compute_gc 의 명목∪실효 union 이 담당한다.
    for g in reversed(gens):  # 이름(명목) 최신 세대부터
        tp = os.path.join(gen_root, g, "topology.json")
        if os.path.exists(tp):
            try:
                t = json.load(open(tp, encoding="utf-8"))
                return {e["role"]: e for e in t.get("entries", []) if e.get("role")}
            except Exception:
                if skipped is not None:
                    skipped.append(g)
                continue
    return {}


_SNAPSHOT_ROSTER_ENTRIES = _snapshot_roster_entries  # 출하 함수 객체(검체 대역과 구별 — _desired_view)


def _snapshot_tombstones(socket):
    """직전 세대 스냅샷 topology.json 의 tombstones 필드(옵션A: 데몬이 여기에 묘비를 영속) — desired 손상 시
    묘비 복원 소스. 라이브 대상일 때만 유효(격리 하네스는 자기 topology 만). 반환 set|None(스냅샷 부재)."""
    if state_dir_for(socket) != LIVE_STATE:
        return None
    gen_root = os.path.join(HOME, ".cys", "state-generations")
    try:
        gens = sorted(g for g in os.listdir(gen_root) if re.match(r"\d{8}T\d{6}Z", g))
    except Exception:
        return None
    for g in reversed(gens):  # 명목 최신 세대부터(_snapshot_roster_entries 와 동일 규약)
        tp = os.path.join(gen_root, g, "topology.json")
        if os.path.exists(tp):
            try:
                t = json.load(open(tp, encoding="utf-8"))
                return set(x for x in t.get("tombstones", []) if isinstance(x, str))
            except Exception:
                continue
    return None


# ---------------- C2(W3): 손상 격리 + 폴백 체인 ----------------
# retention-critical(desired/dept) 파일이 파싱 실패(손상)면 침묵 빈-empty 통과 금지(W4 sentinel). W3 는 그 위에
# 완전한 복원 체인을 얹는다: .corrupt-<ts> 로 격리(최근 3개만·inode DoS 차단) → .bak(직전 유효본) → 세대 스냅샷 →
# 전부 불가면 unrecoverable(exit 6). 폴백으로 복원되면 degraded(묘비 불확실 → 부활 보류 + log line + journal event + exit code, fail-safe).

def _isolate_corrupt(path):
    """손상 파일을 `<path>.corrupt-<ts>` 로 격리(원본 자리 비움) 후 최근 3개만 유지·초과 prune(inode DoS 차단).
    반환: 격리된 경로(str)|None(격리 실패)."""
    ts = time.strftime("%Y%m%dT%H%M%S", time.gmtime()) + "-%06d" % (int(time.time() * 1e6) % 1000000)
    dst = "%s.corrupt-%s" % (path, ts)
    isolated = None
    try:
        os.replace(path, dst)  # 손상 원본을 자리에서 치워 다음 로드가 폴백/빈 상태로 가게
        isolated = dst
    except Exception:
        isolated = None
    _prune_corrupt(path, keep=3)
    return isolated


def _prune_corrupt(path, keep=3):
    """`<path>.corrupt-*` 격리본을 최근 keep 개만 남기고 오래된 것 제거(이름=시각순 정렬 규약)."""
    d = os.path.dirname(path) or "."
    prefix = os.path.basename(path) + ".corrupt-"
    try:
        cands = sorted(f for f in os.listdir(d) if f.startswith(prefix))
    except OSError:
        return
    for f in cands[:-keep] if len(cands) > keep else []:
        try:
            os.remove(os.path.join(d, f))
        except OSError:
            pass


_NOTICE_MAX_FILES = 30          # 전체 폴더 목록을 한 번 훑어 고른 후보 중 여는 파일 수 상한(목록 크기 상한 아님)
_NOTICE_MAX_BYTES = 1 << 20     # 일반 파일의 열기 전 getsize 기준 1 MiB(읽는 바이트 수 자체의 상한 아님)
_NOTICE_MAX_LINES = 3           # 로그에 경로를 적는 줄 수 상한(넘는 것은 개수만 한 줄)


def _notice_requalified_corrupt(socket):
    """★(0.14.48 · A) 앞선 판(0.14.44~0.14.47)은 기본 인코딩이 UTF-8 이 아닌 기계에서 **멀쩡한** 로스터·저널을 못 읽어
    `.corrupt-<시각>` 으로 치웠다. 그렇게 치워진 것 가운데 UTF-8 로 읽으면 유효한 JSON 인 격리본을 찾아 한 줄씩 알린다.
    **되돌리지 않는다** — 격리본이 지금 상태보다 낡았을 수 있고, 역할 묘비의 원본은 데몬의 topology 다(부서 묘비는
    dept_roster 가 원본). 사람이 내용을 보고 정한다. 파일은 건드리지 않는다(읽기만). 반환 = 알린 경로 목록(시험용).
    · 복원 잠금을 쥔 채 도는 덤 알림이다. 폴더 전체 목록을 한 번 훑고(목록 크기 상한 없음), 격리 시각순 최근
      `_NOTICE_MAX_FILES` 개를 후보로 고른 뒤 이름순으로 검사한다. 후보 중 여는 파일은 최대 `_NOTICE_MAX_FILES` 개다.
    · 일반 파일을 전제로 열기 전 getsize 가 `_NOTICE_MAX_BYTES` 를 넘으면 건너뛴다. 읽는 바이트 수 자체의 상한은 아니다.
    · 유효한 격리본 중 이름순 끝의 `_NOTICE_MAX_LINES` 개를 예시로 로그에 적는다. 시간상 가장 최근이라는 보장은 없다.
      건너뛴 것은 알림에서 빠질 뿐 복원 판정에는 쓰이지 않는다."""
    found = []
    try:
        home = phoenix_home(socket)
        names = sorted(os.listdir(home))
    except Exception:
        return found
    cands = []
    for name in names:
        if ".corrupt-" not in name:
            continue
        base = name.split(".corrupt-", 1)[0]
        if not (base in ("desired_roster.json", "dept_roster.json") or (base.startswith("journal-") and base.endswith(".json"))):
            continue
        cands.append(name)
    cands.sort(key=lambda n: n.split(".corrupt-", 1)[1])  # 격리 시각 순(이름 규약) — 최근 것부터 남긴다
    for name in sorted(cands[-_NOTICE_MAX_FILES:]):
        path = os.path.join(home, name)
        try:
            if os.path.getsize(path) > _NOTICE_MAX_BYTES:
                continue
            with open(path, encoding="utf-8") as f:
                json.load(f)
        except Exception:
            continue  # 진짜 손상본 — 알릴 것이 없다
        found.append(path)
    for path in found[-_NOTICE_MAX_LINES:]:  # 로그는 이름순 끝의 몇 개를 예시로만 기록(시간상 최신 보장 없음) — 반복 알림의 줄 수 제한
        log("★격리본 알림: %s 은 UTF-8 로 읽으면 멀쩡한 JSON 이다 - 앞선 판이 인코딩 오판으로 치운 파일일 수 있다. "
            "자동으로 되돌리지 않는다(내용 확인 뒤 필요하면 사람이 되돌린다)." % path)
    if len(found) > _NOTICE_MAX_LINES:
        log("★격리본 알림: 같은 폴더에 그런 파일이 %d개 더 있다(%s)." % (len(found) - _NOTICE_MAX_LINES, home))
    return found


def _recovered_provenance(path):
    """복구본에 영속된 degraded provenance(`recovered_from`)를 읽는다 — 있으면 dict{source,ts}, 없으면 None.
    ★codex W3 BLOCKING: 이 필드가 존재하는 한(파일이 유효 JSON 이어도) 부활 보류가 유지된다 — degraded 가
    복구 1회로 휘발하지 않고 auto-retry 전반에 걸쳐 영속(fail-safe). 해제=검증된-건강 topology replace 또는 --rebase."""
    try:
        with open(path, encoding="utf-8") as f:
            d = json.load(f)
        rf = d.get("recovered_from")
        return rf if isinstance(rf, dict) else None
    except Exception:
        return None


def _write_recovered(path, obj, source):
    """복구본을 provenance(`recovered_from`)와 함께 원자적으로 쓴다 — degraded 영속의 단일 지점."""
    obj = dict(obj)
    obj["recovered_from"] = {"source": source, "ts": _now()}
    obj.setdefault("updated_at", _now())
    _atomic_write_json(path, obj, keep_bak=False)


def _recover_retention_file(socket, path, kind):
    """retention-critical 파일 상태를 판정하고, 손상이면 폴백 체인으로 복원한다(복원분을 path 에 되써 후속
    load_* 가 정상 읽게 한다). ★codex W3 BLOCKING: 복구본에 `recovered_from` provenance 를 영속해 degraded
    부활 보류가 1회로 휘발하지 않게 한다(다음 auto-retry 도 동일 hold). 반환 dict:
      · {'status':'valid'}              정상(provenance 없음)
      · {'status':'missing'}            부재(fresh install 정상 — hard-fail 아님)
      · {'status':'degraded','source':..,'isolated':..,'pending':bool}  손상→폴백 복원 또는 valid+provenance(보류 유지)
      · {'status':'unrecoverable','isolated':..}          손상→전 폴백 실패(exit 6)"""
    st = _roster_file_status(path)
    if st == "missing":
        return {"status": "missing"}
    if st == "valid":
        # ★영속된 degraded: 유효 JSON 이어도 provenance 가 있으면 아직 보류 상태(전 auto-retry 지속).
        prov = _recovered_provenance(path)
        if prov:
            return {"status": "degraded", "source": prov.get("source"), "pending": True, "isolated": None}
        return {"status": "valid"}
    # corrupt — 격리 후 폴백 체인
    isolated = _isolate_corrupt(path)
    bak = path + ".bak"
    if _roster_file_status(bak) == "valid":
        try:
            with open(bak, encoding="utf-8") as f:
                bak_obj = json.load(f)
            _write_recovered(path, bak_obj, "bak")
            return {"status": "degraded", "source": "bak", "isolated": isolated}
        except Exception:
            pass
    if kind == "desired_roster":
        snap_r = _snapshot_roster_entries(socket)
        snap_t = _snapshot_tombstones(socket)
        if snap_r or snap_t:
            try:
                _write_recovered(path, {"roster": snap_r, "tombstones": sorted(snap_t or [])}, "snapshot")
                return {"status": "degraded", "source": "snapshot", "isolated": isolated}
            except Exception:
                pass
    elif kind == "dept_roster":
        # 부서는 glob(cys-dept-*)∪registry 로 재발견 가능(discover_depts) — 빈 상태로 복원하면 observe 가 roster 를
        #   재구성한다. 단 묘비는 스냅샷 소스가 없어 소실 → degraded(부활 보류). '전부 불가' 아님(재발견 경로 존재).
        try:
            _write_recovered(path, {"roster": {}, "tombstones": []}, "discovery")
            return {"status": "degraded", "source": "discovery", "isolated": isolated}
        except Exception:
            pass
    return {"status": "unrecoverable", "isolated": isolated}


# ---------------- A-S3 tombstone intent 저널 (다운타임 폴백) ----------------
# 데몬이 topology 묘비 유일 작성자(옵션A). CLI 폐역은 데몬 RPC 경유가 정석이나, 데몬 다운타임엔 append-only
# intent 저널에 기록하고 observe 가 replace **이전** 멱등 적용 → 데몬 복귀 후 RPC 재동기 → **갱신 rev 담긴
# topology.json 디스크 영속을 phoenix 가 로드 확인한 후에만 절단**(gemini R3: RPC 응답 시점 절단 금지·TOCTOU).

def _intent_journal_path(socket):
    return os.path.join(phoenix_home_path(socket), "tombstone-intents.jsonl")


def _append_tombstone_intent(socket, role, remove):
    """다운타임 폴백 — intent 를 append-only jsonl 에 배타 락으로 기록(C2 정책: 원자 append·부분절단 내성).
    ★D2(W5): 락을 unix flock·Windows msvcrt 통합(_try_lock_nb, best-effort NB) — 과거 Windows 무락(P1-8)을
    제거. 락 실패해도 단문 append(원자성)·corrupt-line-skip 내성으로 진행(가용성). a+ 로 열어 Windows msvcrt
    byte0 락 영역이 프로세스 간 일치하게 한다(write 는 append 모드라 end 로 간다)."""
    p = _intent_journal_path(socket)
    line = json.dumps({"op": "remove" if remove else "add", "role": role, "ts": _now()}, ensure_ascii=False)
    try:
        os.makedirs(os.path.dirname(p), exist_ok=True)  # _intent_journal_path 는 디렉터리를 만들지 않는다
        with open(p, "a+", encoding="utf-8") as f:
            _try_lock_nb(f)  # best-effort 배타 락(unix flock·Windows msvcrt.locking) — 실패해도 append 진행
            f.write(line + "\n")
    except Exception:
        pass


def _read_tombstone_intents(socket):
    """intent jsonl 파싱 → [{op, role, ts}]. 손상 라인은 skip(부분절단·조작 내성)."""
    p = _intent_journal_path(socket)
    out = []
    if os.path.exists(p):
        try:
            with open(p, encoding="utf-8") as f:
                for ln in f:
                    ln = ln.strip()
                    if not ln:
                        continue
                    try:
                        out.append(json.loads(ln))
                    except Exception:
                        continue
        except Exception:
            pass
    return out


def _apply_intents_to_tombstones(intents, tombstones):
    """intent 를 기록 순서대로 tombstones 집합에 멱등 적용(add→추가·remove→제거)."""
    for it in intents:
        role = it.get("role")
        if not role:
            continue
        if it.get("op") == "remove":
            tombstones.discard(role)
        else:
            tombstones.add(role)
    return tombstones


def _truncate_tombstone_intents(socket):
    """intent 저널 절단(소화 완료). ★gemini R3: 호출측이 topology.json 디스크 영속(갱신 rev·묘비 반영) 확인 후에만."""
    p = _intent_journal_path(socket)
    try:
        if os.path.exists(p):
            os.remove(p)
    except Exception:
        pass


def _resync_intents_if_daemon_up(socket, intents):
    """★A-S3: 데몬 복귀 시 미소화 intent 를 RPC(cys tombstone) 로 재동기하고, topology.json 을 다시 로드해
    intent 효과가 **디스크에 영속**(add 역할이 topology 묘비에 존재·remove 역할이 부재)됐음을 확인한 후에만
    절단한다(gemini R3 TOCTOU: RPC 응답 직후 데몬이 topology 영속 전 크래시하면 묘비 소실 — 그 전에 절단 금지).
    반환: True(절단됨)/False(보류)."""
    if not intents:
        return False
    for it in intents:
        role = it.get("role")
        if not role:
            continue
        args = ["tombstone", role]
        if it.get("op") == "remove":
            args.append("--remove")
        r = cys(*args, socket=socket, timeout=12)
        if getattr(r, "returncode", 1) != 0:
            return False  # 데몬 미도달/RPC 실패 — 다음 observe 에서 재시도(절단 보류)
    # ★영속 확인: topology.json 재로드 → intent 효과가 디스크에 반영됐는지.
    topo2 = read_topology(socket)
    if "_error" in topo2 or "schema_version" not in topo2:
        return False  # 손상/legacy — 확인 불가, 절단 보류
    topo_tombs = set(t for t in topo2.get("tombstones", []) if isinstance(t, str))
    for it in intents:
        role = it.get("role")
        if not role:
            continue
        if it.get("op") == "remove" and role in topo_tombs:
            return False  # remove 미반영
        if it.get("op") != "remove" and role not in topo_tombs:
            return False  # add 미반영
    _truncate_tombstone_intents(socket)  # 디스크 영속 확인 완료 → 절단
    return True


def _ephemeral_verdict(role, entry=None):
    """★P2-1 legacy migration 결정표(codex W2 minor): 세 판정 반환.
    · 'ephemeral' = 명백한 일회성 → quarantine(부활 대상 제외·엔트리 제거). 근거: source 플래그
      (source∈{fresh,ephemeral}·데몬 기록) 또는 이름의 '-fresh-' **부분문자열**(worker-fresh-<epoch> 등).
    · 'ambiguous' = 비표준 변형('fresh' 포함하나 '-fresh-' 패턴 아님) → 부활 보류 + escalation(사람 판단).
    · 'normal' = metadata 無 비-fresh → 보존·정상 부활(오판 금지)."""
    e = entry or {}
    if e.get("source") in ("fresh", "ephemeral"):
        return "ephemeral"
    r = str(role or "")
    if "-fresh-" in r:
        return "ephemeral"
    if "fresh" in r.lower():
        return "ambiguous"
    return "normal"


def _is_ephemeral_role(role, entry=None):
    """★P2-1: 명백한 ephemeral(quarantine 대상)인가. ambiguous/normal 은 False(관측 병합 단계 제외 판정용)."""
    return _ephemeral_verdict(role, entry) == "ephemeral"


def _try_lock_nb(f):
    """★D2(W5): 비차단 배타 락 1회 시도(unix·Windows 통합). 반환 True(획득)·False(다른 보유)·None(락 기구
    미가용=fail-open). unix=fcntl.flock(LOCK_EX|NB) · Windows=msvcrt.locking(LK_NBLCK, byte0). 둘 다 프로세스
    사망 시 OS 가 자동 해제(stale lock 없음). Windows 는 seek(0)로 동일 바이트 영역을 잠가 상호배제를 보장한다."""
    if IS_WINDOWS:
        try:
            import msvcrt
        except Exception:
            return None
        try:
            f.seek(0)
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
            return True
        except OSError:
            return False          # 다른 프로세스가 byte0 보유 — 경합
        except Exception:
            return None           # 예기치 못한 실패 → fail-open
    try:
        import fcntl
    except Exception:
        return None
    try:
        fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        return True
    except OSError:
        return False
    except Exception:
        return None


def _acquire_roster_lock(socket, tag="roster", tries=40, sleep=0.05):
    """★P1-7(W3): desired/dept read-modify-write 직렬화 lock. reconcile·roster·inherit·restore 가 동시에
    desired/dept 를 RMW 하면 lost update 가 난다 — `<phoenix_home>/<tag>.lock` 에 비차단 배타 락을 tries×sleep
    동안 재시도해 직렬화한다. ★D2(W5): unix flock·Windows msvcrt 통합(_try_lock_nb) — 과거 Windows fail-open
    (P1-8)을 제거. 끝내 못 잡거나 락 기구 미가용이면 fail-open(핸들 보유·경고) — 무한 블록/행 금지. 반환 handle|None."""
    try:
        p = os.path.join(phoenix_home(socket), "%s.lock" % tag)
        f = open(p, "a+")  # 무truncate·생성·byte0 락 대상(Windows msvcrt 영역 일치)
    except Exception:
        return None
    for _ in range(max(1, tries)):
        r = _try_lock_nb(f)
        if r is True:
            return f
        if r is None:
            return f  # 락 기구 미가용 → fail-open(가용성)
        time.sleep(sleep)  # r is False(다른 보유) → 재시도
    log("★P1-7: roster RMW lock(%s) 확보 실패(경합 지속) — fail-open 진행(가용성)." % tag)
    return f  # 못 잡아도 핸들 보유(fail-open·무한 블록 금지)


def observe_and_persist_roster(socket, rebase=False):
    """desired 로스터 관측·영속의 공개 진입점. ★P1-7(W3): RMW 를 roster.lock flock 으로 직렬화(lost update 차단)."""
    _lock = _acquire_roster_lock(socket, "roster")
    try:
        return _observe_and_persist_roster_locked(socket, rebase)
    finally:
        _release_lease(_lock)


def one_record_per_role(entries, socket=None):
    """A4578 S2: the record of each role that `cys restore` starts - the twin of cys.rs one_record_per_role (same order of choice, same
    file of cases: tests/fixtures/a4578_s2_records.json). Its cwd is the folder `cys restore` starts it in (codex S2 r2 M3); saved_cwd keeps its own."""
    entries = [e for e in entries or [] if isinstance(e, dict) and isinstance(e.get("role"), str) and e["role"]]
    try:
        with open(_dept_discovery_roots()[1], encoding="utf-8-sig") as f:
            row = next((r for r in json.load(f)["depts"].values() if r.get("socket") == socket), {})
    except (OSError, ValueError, KeyError, AttributeError):
        row = {}
    pack, own = row.get("pack_dir") or os.path.join(HOME, ".cys", "pack"), row.get("cwd") or HOME
    own = own if isinstance(own, str) and os.path.isdir(own) else HOME   # A4578 S2 D1: a registered folder that is gone = home, as cys.rs lane_folder
    ours = lambda e: e.get("cwd") == own or (str(e.get("cwd") or "") + os.sep).startswith(pack.rstrip(os.sep) + os.sep)  # noqa: E731
    out = {}
    for role in dict.fromkeys(e["role"] for e in entries):
        every = [e for e in entries if e["role"] == role]
        pool = [e for e in every if e.get("unknown_kept") is not True] or every
        talk = any(e.get("session_id") for e in pool)
        marked = [e for e in pool if e.get("holder") is True and (e.get("session_id") or not talk)]
        answered = [e for e in pool if isinstance(e.get("answered_at"), (int, float))]   # UPDATE4-2: the newest answer comes first, as cys.rs
        marked = [max(answered, key=lambda e: e["answered_at"])] if answered else marked
        pick = (marked[:1] or [e for e in pool if ours(e)][-1:] or pool[-1:])[0]
        mine = (marked or len(pool) == 1 or ours(pick)) and os.path.isdir(str(pick.get("cwd") or ""))
        out[role] = pick if mine else dict(pick, cwd=own, saved_cwd=pick.get("cwd"))
    return list(out.values())


def _desired_view(socket, rebase=False, intents=None, intents_truncated=False):
    """desired 로스터의 관측 병합(A-S1 replace · 스냅샷 · topology · live · ephemeral · C3 판정)만 한다 —
    intent 재동기 RPC·C3 이벤트·영속(write)은 하지 않는다(0.14.56 plan 과 restore 가 공유하는 한 경로).
    반환 (roster, tombstones, meta). meta: replace(replaced|regress_kept|error_kept|merged_legacy) ·
    topo_tombs(데몬 묘비 집합) · snapshot_skipped(파싱 실패 세대) · topology_status(ok|missing|error) ·
    _persist(restore 의 영속 전용 값). restore 는 _persist 만 읽고 나머지 meta 를 쓰지 않는다."""
    roster, tombstones = load_desired_roster(socket)
    # 이전에 본 rev/epoch(desired_roster.json) — A-S1 조건부 replace 판정 기준.
    prev = {}
    try:
        _dp = desired_roster_path(socket)
        if os.path.exists(_dp):
            prev = json.load(open(_dp, encoding="utf-8"))
        elif _roster_file_status(_dp + ".bak") == "valid":
            # 0156-ROSTER: the copy may be older than the last closing of a seat, so the mark of a recovered file goes with it:
            #   seats are held until a healthy topology settles the closed ones (as after a torn file), and the next write puts the file back.
            with open(_dp + ".bak", encoding="utf-8") as f:
                prev = dict(json.load(f), recovered_from={"source": "bak", "ts": _now()})
            log("★C2 폴백: desired_roster.json 부재 — 직전 유효본 %s 을 쓴다(역할 %d개)." % (_dp + ".bak", len(prev.get("roster") or {})))
        else:
            _left = sorted(os.path.basename(f) for f in glob.glob(glob.escape(_dp) + ".*"))
            if _left:
                log("★C2 경고: desired_roster.json 부재 · 쓸 수 있는 .bak 없음 — 이전 파일의 흔적 %s. 대장을 topology·세대 스냅샷·"
                    "생존 좌석으로만 다시 세운다: 그 파일에만 있던 역할은 복원되지 않는다." % _left)
    except Exception:
        prev = {}
    last_seen_rev = prev.get("tombstones_rev")
    last_seen_epoch = prev.get("daemon_epoch")
    cur_epoch = _ACTIVE_EPOCH if _ACTIVE_EPOCH is not None else get_boot_epoch(socket)
    # ★A-S2: 태그 = 가변 소켓 경로가 아니라 canonical state dir(실경로) — 하네스 임시 소켓의 태그 불일치 DoS 회피
    #   (gemini R2). desired 파일이 다른 state dir 에서 복사/이동돼 온 이물(태그 불일치)이면 write 를 거부해
    #   교차오염을 막는다(파일은 늘 state_dir_for(socket) 하위이므로 정상 경로는 항상 일치·edge 방어).
    cur_tag = os.path.realpath(state_dir_for(socket))
    _foreign = bool(prev.get("state_dir_tag")) and prev.get("state_dir_tag") != cur_tag
    if _foreign:
        log("★A-S2: desired_roster 의 state_dir_tag(%s)가 현재 canonical(%s)과 불일치 — 이물 파일, write 거부(교차오염 차단)."
            % (prev.get("state_dir_tag"), cur_tag))

    topo = read_topology(socket)
    has_marker = "schema_version" in topo               # A-S1 마커(신 데몬)
    topo_rev = topo.get("tombstones_rev")
    topo_tombs = set(t for t in topo.get("tombstones", []) if isinstance(t, str))
    new_rev = last_seen_rev
    _replace = None

    # ★codex W3 BLOCKING(2): degraded provenance 해제 판정 — 검증된-건강 topology replace(rev 마커 확정)가
    #   묘비 집합을 확정하는 시점에만 True. 그때 복구본의 recovered_from 을 제거(부활 보류 자동 해제).
    _healthy_replace = False
    # ★버그 수정: A-S1 rev-rollback rebase 는 함수 파라미터 rebase(운영자 --rebase)와 **별개 개념**이다 —
    #   지역명을 _rev_rebase 로 분리한다(과거 동명 재대입이 has_marker 경로에서 운영자 rebase 를 무력화했음).
    if "_error" in topo:
        _replace = "error_kept"
        # 손상 topology → replace 금지(desired 보존). 전체 폴백 체인(.bak·스냅샷·degraded)은 W3/governance(P0-3).
        log("★A-S1: topology 손상(%s) — 묘비 replace 생략, desired 보존." % topo.get("_error"))
    elif has_marker and topo_rev is not None:
        _rev_rebase = False
        if last_seen_rev is not None and topo_rev < last_seen_rev:
            # 역행 — gemini R3: epoch 변경 또는 rev=0(리셋/fresh install/.bak) 만 정당한 rebase.
            if topo_rev == 0 or (cur_epoch is not None and cur_epoch != last_seen_epoch):
                _rev_rebase = True
        if last_seen_rev is None or topo_rev >= last_seen_rev or _rev_rebase:
            # ★옵션A 조건부 replace: 데몬 topology 묘비를 desired 에 **그대로 대입**(add-merge 아님).
            #   데몬 해제가 자동 반영 → 제3겹 소멸. rebase 시엔 정당한 역행을 손상으로 오판하지 않는다.
            tombstones = set(topo_tombs)
            new_rev = topo_rev
            _replace = "replaced"
            _healthy_replace = True  # 건강 데몬이 묘비 집합 확정 → degraded provenance 해제 근거
            if _rev_rebase:
                log("★A-S1 rebase: topology rev 정당 역행(%s<%s·epoch변경/rev0) — 강제 rebase 후 replace."
                    % (topo_rev, last_seen_rev))
        else:
            _replace = "regress_kept"
            log("★A-S1: topology rev 역행(%s<%s·정당근거 없음) — replace 생략, desired 보존(부분절단/조작 의심)."
                % (topo_rev, last_seen_rev))
    else:
        # legacy topology(마커 부재)=손상 아님 → 조건부 replace 생략·add-merge 하위호환·경고·부활 정상 진행.
        _replace = "merged_legacy"
        for t in topo_tombs:
            tombstones.add(t)
        log("★A-S1: legacy topology(schema_version 부재) — 조건부 replace 생략, add-merge 유지·부활 정상 진행.")

    # ★A-S3: 미절단(=데몬이 아직 소화 못한) intent 를 replace 결과에 멱등 재적용 — 다운타임 CLI 폐역/해제가
    #   데몬 복귀·영속 확인 전에도 즉시 반영되게(절단됐으면 topology 에 이미 반영돼 재적용 무해).
    if intents and not intents_truncated:
        _apply_intents_to_tombstones(intents, tombstones)

    # 우선순위: 기존 desired < 세대 스냅샷 < 현재 topology (최신 관측이 메타를 갱신). ★P2-1: ephemeral 제외(미래 유입 차단).
    _skipped = []
    if _snapshot_roster_entries is _SNAPSHOT_ROSTER_ENTRIES:
        _snap = _snapshot_roster_entries(socket, _skipped)  # 출하 함수: P7 의 파싱 실패 세대 목록을 함께 받는다
    else:
        # 검체가 심은 대역(lambda s: …)은 쓰인 그대로의 1-인자 호출 꼴을 유지한다(r1 §13: 패치되는 이름은 이름·
        # 시그니처·호출 자리를 그대로 둔다). 대역 아래에서는 세대 목록이 비어 P7(generation)이 발화하지 않는다.
        _snap = _snapshot_roster_entries(socket)
    for role, e in _snap.items():
        if not _is_ephemeral_role(role, e):
            roster[role] = e
    for e in one_record_per_role(topo.get("entries", []), socket):   # A4578 S2 (and S1 H5: a held record only if no other is left)
        if not _is_ephemeral_role(e["role"], e):
            roster[e["role"]] = e
    # ★Phase 7: 라이브 role 직접 병합 — claim-role 즉시 자동 등재(topology 영속 지연/침식 무관).
    for role, _surfs in live_role_surfaces(socket).items():
        if role and role != "-" and not _is_ephemeral_role(role):
            roster.setdefault(role, {"role": role})
    # ★P2-1 legacy 마이그레이션 결정표(codex W2): ephemeral=quarantine(엔트리 제거·일회성) · ambiguous=부활 보류+
    #   escalation(엔트리 보존·tombstones 로 target 제외해 사람 판단까지 부활 안 함·untomb 로 재편입 가능).
    for role in list(roster.keys()):
        v = _ephemeral_verdict(role, roster.get(role))
        if v == "ephemeral":
            roster.pop(role, None)
        elif v == "ambiguous":
            tombstones.add(role)  # 부활 보류(엔트리 보존·target 제외)
            log("★P2-1 escalation: 비표준 ephemeral 변형(%s) 판정 애매 — 부활 보류(사람 판단·untomb 로 재편입)." % role)
    # A4578 S1 1d + H5: a role is held here (kept, not started) only if every record of it is held - its login folder is
    #   unknown and no decided record is left (the daemon holds the same set and refuses the rest).
    _decided = {e.get("role") for e in topo.get("entries", []) if e.get("unknown_kept") is not True}
    tombstones.update(e["role"] for e in topo.get("entries", [])
                      if e.get("role") and e.get("unknown_kept") is True and e["role"] not in _decided)
    # ★codex W2 BLOCKING: 묘비 역할의 **roster 엔트리는 보존**한다(pop 금지). 배제는 부활 target 산정 시점에
    #   tombstones 대조로 수행(run_restore·cmd_reconcile). 엔트리·메타(session/cwd/agent)가 남아 있어야 데몬이
    #   묘비를 해제(untomb)하면 즉시 부활 가능하다 — 과거 pop 은 untomb 를 무의미하게 만드는 함정(false-green).
    #   ※ 기존 desired 파일에 이미 pop 된 역할은 세대 스냅샷·live 병합이 자연 치유한다(신규 의미론은 전향 적용).
    # ★C3 설명-가능-축소 불변식(W3): desired 는 관측으로만 늘고 묘비(OwnerClose)·ephemeral 로만 준다. 직전
    #   영속본 대비 '설명되지 않는 축소'(사라진 역할이 tombstone 도 ephemeral 도 아님)는 손상/조작/버그 신호다 —
    #   영구 교착 대신 이 write 1회 거부(직전 상태 보존)+log/journal record (no event is delivered) → 다음 관측 사이클이 재평가한다
    #   (gemini R2 TOCTOU: 데몬의 엔트리 제거↔묘비 등록 지연이 만든 오판은 1사이클 유예로 자연 해소). 정당한 축소는
    #   운영자 `phoenix roster --rebase`(rebase=True)로 강제 수용.
    _prev_roster = prev.get("roster") or {}
    _lost = set(_prev_roster.keys()) - set(roster.keys())
    _unexplained = sorted(r for r in _lost
                          if r not in tombstones
                          and _ephemeral_verdict(r, _prev_roster.get(r)) != "ephemeral")
    meta = {"replace": _replace,
            "topo_tombs": sorted(topo_tombs),
            "snapshot_skipped": list(_skipped),
            "topology_status": ("error" if "_error" in topo else "missing" if topo.get("_missing") else "ok"),
            # 영속(restore) 전용 — _observe_and_persist_roster_locked 가 예전에 함수 안에서 쓰던 값 그대로.
            "_persist": {"new_rev": new_rev, "cur_epoch": cur_epoch, "cur_tag": cur_tag, "foreign": _foreign,
                         "healthy_replace": _healthy_replace, "prev": prev, "c3_refused": []}}
    if _unexplained and not rebase and not _foreign:
        log("★C3 설명불가 축소 거부: 직전 대비 사라진 역할 %s 이 묘비·ephemeral 로 설명 안 됨 — 이 write 1회 "
            "거부(직전 상태 보존·다음 사이클 재평가). 정당하면 `phoenix roster --rebase`." % _unexplained)
        meta["_persist"]["c3_refused"] = list(_unexplained)
        # 직전 영속본을 그대로 반환(축소를 확정하지 않음) — 다운스트림(target 산정)이 좋은 이전 상태를 쓴다.
        return dict(_prev_roster), set(t for t in (prev.get("tombstones") or []) if isinstance(t, str)), meta
    return roster, tombstones, meta



def _observe_and_persist_roster_locked(socket, rebase=False):
    """현재 관측(topology + 세대 스냅샷)을 desired 로스터에 영속하고 (roster, tombstones) 반환.
    ★C3(W3): rebase=True 면 '설명-가능-축소 불변식'을 1회 우회해 현재 관측을 강제 수용한다(운영자 `phoenix
    roster --rebase` 전용 — 정당한 축소로 판단한 사람이 교착을 푸는 경로).
    ★W2 옵션A(A-S1): 데몬 topology.json = 묘비 유일 진실. desired 묘비 = 미러(조건부 replace). 데몬의
    claim/create 해제(topology 묘비 감소)가 자동으로 desired 에 흘러 제3겹(수동 tombstone --remove 불요)이 소멸한다.
    replace 게이트: 파싱 성공 + schema_version 마커 실존 + tombstones_rev ≥ 마지막으로 본 rev. 역행은 gemini R3
    rebase(epoch 변경/rev=0)로만 허용하고, 정당근거 없는 역행(부분절단·조작)은 replace 생략+desired 보존. legacy
    (마커 부재)는 add-merge 유지+경고+부활 정상 진행. 손상(파싱 실패)은 replace 생략(전체 폴백은 W3/governance)."""
    # ★A-S3: 데몬 복귀 시 미소화 intent 를 RPC 재동기·topology 디스크 영속 확인 후에만 절단(gemini R3 TOCTOU).
    #   재동기 전에 intent 를 읽어둔다 — 절단됐으면 이후 replace 는 topology(이미 반영)만 보면 되고,
    #   절단 보류면 _desired_view 가 replace 결과에 intent 를 멱등 재적용(다운타임 CLI 폐역이 즉시 반영되게).
    _intents = _read_tombstone_intents(socket)
    _intents_truncated = _resync_intents_if_daemon_up(socket, _intents)
    roster, tombstones, meta = _desired_view(socket, rebase, _intents, _intents_truncated)
    p = meta["_persist"]
    if p["c3_refused"]:
        return roster, tombstones
    # ★A-S2: 이물(state_dir_tag 불일치) 파일이면 write 거부 — 교차오염 차단. 정상 경로는 태그를 기록해 영속.
    #   ★C2(W3): keep_bak=True 로 직전 유효본을 .bak 에 보존(손상 폴백 소스). 쓰기 실패는 침묵(except:pass) 금지 →
    #   log line(P2-8: 영속 실패 무보고 차단).
    if not p["foreign"]:
        _out = {"roster": roster, "tombstones": sorted(tombstones),
                "tombstones_rev": p["new_rev"], "daemon_epoch": p["cur_epoch"],
                "state_dir_tag": p["cur_tag"], "updated_at": _now()}
        # ★codex W3 BLOCKING(1): degraded provenance 영속 — 복구본의 recovered_from 을 다음 write 로 이월해
        #   부활 보류가 auto-retry 전반에 지속되게 한다. 해제 조건: 검증된-건강 topology replace(_healthy_replace)
        #   또는 운영자 --rebase(rebase) — 그때만 provenance 를 떨궈 정상 복귀. 그 외에는 계속 보류(fail-safe).
        _prev_prov = p["prev"].get("recovered_from")
        if isinstance(_prev_prov, dict) and not p["healthy_replace"] and not rebase:
            _out["recovered_from"] = _prev_prov
        try:
            _atomic_write_json(desired_roster_path(socket), _out, keep_bak=True)
        except Exception as _e:
            log("★C3/P2-8: desired_roster 원자쓰기 실패(%s: %s) — 침묵 삼킴 금지(log line)." % (type(_e).__name__, _e))
    return roster, tombstones


# ---------------- 부서 dept-roster (Phase 7 · 자동 보호 상속 — 부서판) ----------------
# 원리(§12 R3 선행조건): 부서(dept)도 노드 role 과 동일하게 '태어날 때부터 보호집합'에 자동 편입돼야 한다.
#   실측 갭: 실 depts.json 은 stale(dept-1 만 등록)인데 디스크엔 dept-1~5 존재 → registry 만 믿으면 누락.
#   수리: 부서를 glob(state_root/cys-dept-*) ∪ depts.json 으로 동적 발견(파일시스템 truth)해 phoenix 소유
#   dept_roster.json 에 단조 등재. ★실 depts.json 은 읽기 전용(무접촉) · 부서명 하드코딩 0(모든 사용자 동일).
#   격리: 하네스는 PHOENIX_DEPT_STATE_ROOT/PHOENIX_DEPTS_JSON env 로 합성 부서를 주입(라이브 무접촉).

def _dept_discovery_roots():
    state_root = os.environ.get("PHOENIX_DEPT_STATE_ROOT") or os.path.join(HOME, ".local", "state")
    depts_json = os.environ.get("PHOENIX_DEPTS_JSON") or os.path.join(HOME, ".cys", "depts.json")
    return state_root, depts_json


def discover_depts():
    """현재 존재하는 부서를 동적 발견 — glob(state_root/cys-dept-*) ∪ depts.json 레지스트리.
    registry stale 면역(파일시스템 truth). {deptname: {state_dir, socket?, pack_dir?}} 반환. 읽기 전용."""
    state_root, depts_json = _dept_discovery_roots()
    found = {}
    try:
        for name in os.listdir(state_root):
            if name.startswith("cys-dept-"):
                p = os.path.join(state_root, name)
                if os.path.isdir(p):
                    found[name[len("cys-dept-"):]] = {"state_dir": os.path.realpath(p)}
    except OSError:
        pass
    if os.path.isfile(depts_json):
        try:
            reg = json.load(open(depts_json, encoding="utf-8-sig"))
            for dept, meta in (reg.get("depts") or {}).items():
                info = found.setdefault(dept, {})
                sock = (meta or {}).get("socket")
                if sock:
                    info["socket"] = sock
                    info.setdefault("state_dir", os.path.realpath(os.path.dirname(sock)))
                if (meta or {}).get("pack_dir"):
                    info["pack_dir"] = meta["pack_dir"]
        except Exception:
            pass
    return found


def dept_roster_path(socket):
    return os.path.join(phoenix_home_path(socket), "dept_roster.json")


def load_dept_roster(socket):
    p = dept_roster_path(socket)
    if os.path.exists(p):
        try:
            d = json.load(open(p, encoding="utf-8"))
            return d.get("roster", {}), set(d.get("tombstones", []))
        except Exception:
            pass
    return {}, set()


def observe_and_persist_depts(socket, rebase=False):
    """발견된 부서를 dept_roster 에 단조 병합·영속(침식 면역). (roster, tombstones) 반환.
    ★phoenix 소유 dept_roster.json 에만 쓴다 — 실 depts.json 무접촉. tombstone 된 부서는 제외(의도적 폐역).
    ★P1-7(W3): dept RMW 도 dept.lock flock 으로 직렬화(lost update 차단·role 경로와 대칭).
    ★C2(W3): rebase=True 면 degraded provenance(recovered_from) 를 제거해 부활 보류를 해제(운영자 --rebase)."""
    _lock = _acquire_roster_lock(socket, "dept")
    try:
        return _observe_and_persist_depts_locked(socket, rebase)
    finally:
        _release_lease(_lock)


def _observe_and_persist_depts_locked(socket, rebase=False):
    roster, tombstones = load_dept_roster(socket)
    # ★codex W3 BLOCKING(1): dept degraded provenance 이월 — 손상 복구 후 부활 보류가 auto-retry 전반 지속.
    #   dept 는 topology 건강-replace 경로가 없으므로(glob 재발견) 해제=운영자 --rebase 만(fail-safe 기본).
    _prev_prov = None
    try:
        _dp = dept_roster_path(socket)
        if os.path.exists(_dp):
            _prev_prov = json.load(open(_dp, encoding="utf-8")).get("recovered_from")
    except Exception:
        _prev_prov = None
    for dept, info in discover_depts().items():
        cur = roster.get(dept, {})
        cur.update(info)
        roster[dept] = cur
    # ★codex W2 BLOCKING(dept 동형): 묘비 부서의 roster 엔트리 보존(pop 금지) — untomb 즉시 부활. 배제는
    #   소비 시점(target 산정)에 tombstones 대조로 수행한다(role 경로와 대칭).
    _out = {"roster": roster, "tombstones": sorted(tombstones), "updated_at": _now()}
    if isinstance(_prev_prov, dict) and not rebase:
        _out["recovered_from"] = _prev_prov  # 보류 지속(해제=--rebase)
    try:
        _atomic_write_json(dept_roster_path(socket), _out, keep_bak=True)  # ★C2(W3): .bak 유지(손상 폴백 소스)
    except Exception as _e:
        log("★P2-8: dept_roster 원자쓰기 실패(%s: %s) — 침묵 삼킴 금지(log line)." % (type(_e).__name__, _e))
    return roster, tombstones


def _status_json(socket):
    """★C5(W3): `cys status --json` 파싱 결과(dict) — 구조화 liveness/readiness 단일 소스. 실패=None."""
    r = cys("status", "--json", socket=socket, timeout=12)
    if getattr(r, "returncode", 1) != 0:
        return None
    try:
        return json.loads(r.stdout or "{}")
    except Exception:
        return None


def _live_role_surfaces_from_list(socket):
    """폴백: `cys list` 화면 정규식 파싱(status --json 미도달 시). 반환 (dict, known:bool).
    ★codex W3 BLOCKING(3): 이 폴백이 P1-6(정규식 취약)을 되살리지 않도록 **구조 유효성**을 판정한다 — list 가
    rc≠0 이거나, stdout 이 비어있지 않은데 파싱 0건이거나, `surface:` 로 시작하는 행 중 4필드 정규식 미매칭이
    하나라도 있으면 known=False(구조 드리프트). known=False 는 '전원 사망' 추정 금지 신호로, 호출측이 부활을
    보류한다(대량 오스폰 방지 fail-safe). 구조 유효(빈 출력=surface 0, 또는 surface 행 전부 매칭)일 때만 known=True."""
    r = cys("list", socket=socket, timeout=12)
    txt = r.stdout or ""
    out = {}
    lines = [ln for ln in txt.splitlines() if ln.strip()]
    surface_lines = [ln for ln in lines if ln.strip().startswith("surface:")]
    matched = 0
    for line in lines:
        m = re.match(r"(surface:\d+)\s+role=(\S+)\s+pid=(\d+)\s+exited=(\S+)", line)
        if m:
            matched += 1
            ref, role, pid, exited = m.group(1), m.group(2), int(m.group(3)), m.group(4)
            out.setdefault(role, []).append({"surface": ref, "pid": pid, "exited": exited == "true"})
    # ★codex W3(3) 정밀: known=False 는 **구조 드리프트**(데몬이 살아 데이터를 주는데 형식이 바뀐 오파싱)로 한정한다
    #   — 즉 stdout 이 비어있지 않은데 파싱 0건, 또는 `surface:` 행 일부 미매칭. rc≠0·빈 출력(데몬 미도달/콜드부트)은
    #   '살아있는 surface 0'이 정당한 관측이므로 known=True(그 경우 부활은 정상 진행 = phoenix 본연). 형식 드리프트만
    #   전원 사망 오판 → 대량 스폰 위험이라 보류시킨다.
    known = True
    if lines and matched == 0:
        known = False                                   # 비어있지 않은데 0건 = 구조 드리프트
    if surface_lines and matched < len(surface_lines):
        known = False                                   # surface: 행 일부 미매칭 = 부분 드리프트
    return out, known


# ★codex W3(3): 직전 liveness 관측의 신뢰도(구조 유효성). live_role_surfaces 가 실제 소스를 파싱할 때 갱신되고,
#   테스트가 live_role_surfaces 를 통째로 몽키패치하면(=실 소스 우회) 직전값(기본 True=신뢰)을 유지한다.
_LAST_LIVENESS_KNOWN = True
# ★D1(defect 1 · HEAD-RULING-R3-FINAL 조건1): 직전 liveness 관측의 **출처**와 **열거 여부**.
#   `known` 만으로는 모자란다 — rc≠0·빈 출력은 `cys list` 폴백이 **빈 맵 + known=True** 로 돌려주고(:1840),
#   rc 0 + 빈 stdout 은 `json.loads("{}")` 라 구조화 경로가 **surfaces 키를 한 번도 열거하지 않은** 채
#   known=True 가 된다. 둘 다 '관측된 부재'가 아니라 '부재한 관측'이므로 재개 판정의 증거가 될 수 없다.
_LAST_LIVENESS_SOURCE = "status_json"      # "status_json" | "list_fallback"
_LAST_LIVENESS_ENUMERATED = False          # status --json 응답에 "surfaces" 키가 실재했는가
# 0.14.56 plan 의 observed.status_samples — 실 liveness 판독(_live_surfaces_raw) 횟수. plan 이 시작할 때 0 으로 둔다.
_LIVENESS_SAMPLES = 0


def _last_liveness_provenance():
    """직전 `_live_surfaces_raw` 파싱의 출처·신뢰도·열거 여부(순수 조회 · 재개 판정의 입력)."""
    return {"source": _LAST_LIVENESS_SOURCE, "known": _LAST_LIVENESS_KNOWN,
            "enumerated": _LAST_LIVENESS_ENUMERATED}


def _live_surfaces_raw(socket):
    """실 liveness 파싱 — status --json(구조화) 우선·실패 시 list 폴백. _LAST_LIVENESS_KNOWN 을 갱신하고 dict 반환."""
    global _LAST_LIVENESS_KNOWN, _LAST_LIVENESS_SOURCE, _LAST_LIVENESS_ENUMERATED, _LIVENESS_SAMPLES
    _LIVENESS_SAMPLES += 1
    st = _status_json(socket)
    if st is None:
        out, known = _live_role_surfaces_from_list(socket)
        _LAST_LIVENESS_KNOWN = known
        _LAST_LIVENESS_SOURCE, _LAST_LIVENESS_ENUMERATED = "list_fallback", False
        return out
    # ★D1 조건1: 키의 실재를 **먼저** 기록한다 — rc 0 이어도 빈 stdout 은 `{}` 이고 그 응답은 아무것도
    #   열거하지 않았다. `st.get("surfaces", [])` 의 기본값은 그 차이를 지운다.
    _LAST_LIVENESS_SOURCE = "status_json"
    _LAST_LIVENESS_ENUMERATED = isinstance(st, dict) and "surfaces" in st
    out = {}
    for s in st.get("surfaces", []):
        # 미claim surface 는 status --json 에서 role=null — 구 `cys list` 규약(미claim="-")과 일치시켜 보존한다.
        #   role 무관 잔재(C6 exited 회수 등)를 놓치지 않기 위함(role=null skip 은 P1-6 회귀).
        role = s.get("role") or "-"
        out.setdefault(role, []).append({
            "surface": s.get("surface_ref"),
            "pid": None,  # OS pid 는 status --json 미노출(보고 전용 필드 — liveness 판정엔 exited 사용)
            "exited": bool(s.get("exited")),
            "agent_alive": s.get("agent_alive"),  # ★C5 구조화 readiness ack 신호(P1-10)
            # ★SEAT: 데몬이 커널 사실(자손 프로세스 유무)로 판정한 좌석 점유 — occupied|empty|unknown.
            #   **소비만 한다**(판정 재구현 금지 — phoenix 가 자기 규칙을 따로 두면 데몬과 이원화돼
            #   오늘의 결함[빈 좌석을 생존으로 오인]이 다른 얼굴로 재발한다). 구 데몬은 이 키가 없어
            #   None → _alive() 가 종전(exited 만) 규칙으로 degrade 한다(하위호환·악화 0).
            "seat": s.get("seat"),
        })
    _LAST_LIVENESS_KNOWN = True
    return out


def live_role_surfaces(socket):
    """현재 살아있는 surface들의 role→[{surface, pid, exited, agent_alive}] 실측(dict만).
    ★C5/P1-6(W3): liveness 근원을 화면 정규식(`cys list`)에서 **구조화 소스**(`cys status --json`.surfaces)로
    전환. 보고/관측·부활 target 산정 공통 진입점(몽키패치 지점)."""
    return _live_surfaces_raw(socket)


def _live_role_surfaces_checked(socket):
    """부활 target 산정용 liveness (dict, known:bool). live_role_surfaces 를 경유해(몽키패치 존중) dict 를 얻고,
    직전 파싱의 구조 신뢰도(_LAST_LIVENESS_KNOWN)를 함께 반환한다 — known=False 면 호출측이 부활 보류(fail-safe)."""
    d = live_role_surfaces(socket)
    return d, _LAST_LIVENESS_KNOWN


# ------------------------------------------------------------------ 저널

def journal_path(socket, ticket_id):
    return os.path.join(phoenix_home_path(socket), "journal-%s.json" % _slug(ticket_id))


def _slug(s):
    return re.sub(r"[^A-Za-z0-9_.-]", "_", str(s))[:64] or "default"


def load_journal(socket, ticket_id):
    p = journal_path(socket, ticket_id)
    if os.path.exists(p):
        try:
            return json.load(open(p, encoding="utf-8"))
        except Exception as _e:
            # ★C2 2단계 보조상태(W3): 저널은 retention-critical 이 아니다(단계 진행 캐시 — 소실 시 재수행). 손상 시
            #   hard-fail 하지 않고 격리(.corrupt-<ts>·최근3)+경고 후 fresh 로 시작한다. 단 '침묵 삼킴'(try:pass)은
            #   금지 — 재개가 불가능해졌음을 log line 으로 가시화(gemini W1-gate3: resolve 저널 침묵 제거).
            isolated = _isolate_corrupt(p)
            log("★C2 보조상태: journal(%s) 손상 — 격리(%s) 후 fresh 시작(단계 재수행). 침묵 아님."
                % (ticket_id, isolated))
    return {"ticket_id": ticket_id, "roles": {}, "events": [], "created": _now()}


def save_journal(socket, ticket_id, j):
    _atomic_write_json(journal_path(socket, ticket_id), j)


def _now():
    return int(time.time())


def jevent(j, role, stage, status, msg=""):
    j["events"].append({"ts": _now(), "role": role, "stage": stage, "status": status, "msg": msg[:300]})


def stage_done(j, role, stage, epoch=None):
    """단계 완료 여부. ★Phase 6: EPOCH_GATE 가 켜져 있으면 '완료 마킹의 epoch == 현재 epoch'일 때만
    완료로 인정한다(재부팅을 넘긴 stale 마킹 무효화 — DRILL_LIVE_2 worker 잘못-skip 수리).
    현재 epoch 미상이거나 마킹에 epoch가 없거나 상이하면 보수적으로 미완료(=재spawn 대상)로 본다
    — fail 방향 = 재spawn(가용성)이지 잘못 skip 이 아니다(대상역할은 이미 죽은 역할로 선별됨)."""
    s = j["roles"].get(role, {}).get("stages", {}).get(stage, {})
    if not s.get("done"):
        return False
    if not EPOCH_GATE:
        return True  # 레거시(드릴 A/B 재현 전용) — 세대 무시
    cur = epoch if epoch is not None else _ACTIVE_EPOCH
    if cur is None:
        return False  # 현재 세대 미상 → 안전하게 stale 취급(재spawn)
    return s.get("epoch") == cur  # 마킹 epoch 부재(None)/상이 → stale → False


def mark_stage(j, role, stage, done, evidence="", epoch=None):
    rr = j["roles"].setdefault(role, {"stages": {}})
    ent = {"done": done, "ts": _now(), "evidence": str(evidence)[:400]}
    ep = epoch if epoch is not None else _ACTIVE_EPOCH  # ★Phase6: 완료 당시 세대 태그 첨부
    if ep is not None:
        ent["epoch"] = ep
    rr["stages"][stage] = ent


# ------------------------------------------------------------------ M5 회로차단기

def breaker_file(socket):
    return os.path.join(phoenix_home(socket), "breaker.json")


def breaker_check_and_record(socket):
    """이번 restore 시도를 기록하고, T초 내 N회 이상이면 (open=True, 최근 시도 리스트) 반환.
    ★C2/P2-6(W3): 보조상태(breaker)는 retention-critical 이 아니므로 손상 시 hard-fail 하지 않고 격리+경고 후
    빈 카운트로 재시작한다 — 단 '침묵 리셋'은 금지(크래시루프 감지 무력화 위험)이므로 log line 으로 가시화한다."""
    p = breaker_file(socket)
    now = _now()
    attempts = []
    if os.path.exists(p):
        try:
            attempts = json.load(open(p, encoding="utf-8")).get("attempts", [])
        except Exception:
            isolated = _isolate_corrupt(p)  # 손상 격리(.corrupt-<ts>·최근3 prune)
            log("★P2-6: breaker.json 손상 — 격리(%s) 후 빈 카운트 재시작(침묵 리셋 아님·경고). "
                "크래시루프 감지가 이번 창에서 리셋될 수 있음." % isolated)
            attempts = []
    attempts = [t for t in attempts if now - t <= BREAKER_T]  # 창 밖 제거
    attempts.append(now)
    _atomic_write_json(p, {"attempts": attempts, "N": BREAKER_N, "T": BREAKER_T})
    return (len(attempts) >= BREAKER_N, attempts)


def breaker_reset(socket):
    p = breaker_file(socket)
    if os.path.exists(p):
        _atomic_write_json(p, {"attempts": [], "N": BREAKER_N, "T": BREAKER_T})


def rollback_proposal(socket):
    """직전 GREEN 세대로의 롤백 제안(제안만 — 실행 금지). javis_state_snapshot list 재사용."""
    snap = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_state_snapshot.py")
    prop = {"snapshot_tool": snap, "generations": [], "note": "실행하지 않는다 — 사람 승인 후 --at 롤백"}
    if os.path.exists(snap):
        # ★C4/P1-5: raw subprocess 가드 — TimeoutExpired→정직 강등(rc 124 상당), 인터프리터/도구 부재→명시 실패.
        #   무가드 시 스냅샷 도구가 15초 초과하면 traceback→이유 없는 exit 1(P1-5). 롤백 '제안'은 부가정보이므로
        #   실패해도 restore 판정을 죽이지 않고 note 로 정직히 남긴다.
        try:
            r = _run_decoded([sys.executable, snap, "list"], _dec_any, timeout=15)
            prop["generations_raw"] = (r.stdout or r.stderr or "").strip()[:600]
            gens = re.findall(r"(\d{8}T\d{6}Z)", r.stdout or "")
            prop["generations"] = gens
            if gens:
                prop["suggested_rollback_to"] = gens[-1]  # 목록상 직전 세대(도구 정렬 규약 따름)
        except subprocess.TimeoutExpired:
            prop["error"] = "스냅샷 도구 list 15s TIMEOUT(rc 124 상당) — 롤백 제안 생략(정직 강등)"
        except (FileNotFoundError, OSError) as e:
            prop["error"] = "스냅샷 도구 실행 불가(%s: %s) — 롤백 제안 생략" % (type(e).__name__, e)
    return prop


# ------------------------------------------------------------------ spawn 백엔드

# ★R3-2(0.14.42 · S27b H5 4/8 유실): `cys restore` 외부 상한을 **기동 단위 수 비례**로 파생한다.
#   `cys restore`(cys.rs run_restore)는 죽은 역할을 **순차**로 세운다. 종전 고정 90s 는 로스터 크기를 모르는
#   외부 상한(javis_budget 가 없애 온 '외부 < 내부 최악치' 역전의 마지막 사본)이라, 좌석 8 · 기동 15s 에서
#   역할당 ~23s × 8 ≈ 184s 인 일을 90s 에 잘랐다(5번째 역할은 부트 도중 SIGKILL — 반쪽 좌석). 잘린 역할은
#   뒤의 완결성 재시도가 되살리지 못하고(재시도의 `cys restore` 는 이미 침식된 topology 를 읽는다) 독약
#   강등(fresh)으로 대화를 잃었다. 값의 소유자는 javis_budget.cys_restore_outer_s(단위) 다.
_BUDGET_MOD = None
RESTORE_TIMEOUT_FLOOR_S = 90        # 종전 고정 상한 = 하한 · 결손/행 의심/롤백의 귀착점(산식 사본 없음)
RESTORE_TIMEOUT_KNOB_ENV = "PHOENIX_RESTORE_TIMEOUT_S"
RESTORE_TIMEOUT_KNOB_FILE = "phoenix-restore-timeout-s"     # ~/.cys/ 아래 · 정수 초 한 줄
SPAWN_HEARTBEAT_FALLBACK_S = 20     # javis_budget HEARTBEAT_INTERVAL_S 결손 시


def _budget_mod():
    """형제 javis_budget 로드·캐시(★R3-2). _snap_mod 와 같은 경로 가드. 실패(팩 결손·스큐)는 None —
    새 크래시 지점 금지(호출부는 종전 90 으로 귀착). 제품 경로에서는 결손이 없다: cysd 는 PACK_ALL 의 bin/
    전체를 임베드 추출하고, 디스크 폴백은 그 closure 전체의 해시를 검증한다(main.rs disk_fallback_verify)."""
    global _BUDGET_MOD
    if _BUDGET_MOD is None:
        try:
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import javis_budget as _b
            _BUDGET_MOD = _b
        except Exception:
            _BUDGET_MOD = False
    return _BUDGET_MOD or None


def _restore_timeout_knob():
    """롤백 노브 판독 → (값|None, 출처|None). env(비어 있지 않으면 env 만) → 없으면 파일 ~/.cys/<KNOB_FILE>.
    ★파일을 두는 이유: cysd 가 띄우는 phoenix 는 데몬 env 를 상속하는데, 데몬 env 를 바꾸는 길이 기동
      경로마다 다르고(launchd plist 는 cys 가 stale 판정 시 PATH 만 담아 통째로 다시 쓴다 · 앱 직접 기동 ·
      Windows 작업 스케줄러는 작업별 env 가 없다) 전부 **데몬 재기동**(= 전 pane 사망 · 치명위험 ④)을 요구한다.
      파일은 다음 phoenix 실행이 곧바로 읽는다 — 재기동 0 · 기동 경로 무관 · Windows 동일.
    유효 = 유한 양수. 비수치·inf·nan·0·음수는 (None, 출처) — 노브 없음으로 접는다(크래시 0)."""
    raw = os.environ.get(RESTORE_TIMEOUT_KNOB_ENV)
    src = "env " + RESTORE_TIMEOUT_KNOB_ENV
    if raw is None or not str(raw).strip():
        path = os.path.join(HOME, ".cys", RESTORE_TIMEOUT_KNOB_FILE)
        try:
            with open(path, "r", encoding="utf-8", errors="replace") as f:
                raw = f.read(64)
        except (OSError, ValueError):
            return None, None
        src = "file " + path
    try:
        v = float(str(raw).strip())
    except (TypeError, ValueError, OverflowError):
        return None, src
    if not math.isfinite(v) or v <= 0:
        return None, src
    return v, src


def restore_spawn_timeout_s(units, hang_suspected=False):
    """`cys restore` 서브프로세스 상한(초)과 사유 → (초, 사유). 우선순위:
    ① 행 의심(이번 실행의 앞선 `cys restore` 가 상한에 걸려 rc=124) → 종전 90. 파생 상한은 단위 최악치 합 +
       마진이라 그것을 넘겼다는 것은 정상 진행이 아니라 멈춤이다(cys `request()` 는 읽기 상한이 없어 데몬
       핸들러가 멈추면 끝없이 기다린다). 같은 상한을 재시도마다 다시 주면 멈춤 꼬리만 몇 배가 된다.
    ② 노브(env > 파일) → [90, 파생] 로 clamp. 노브는 **종전 쪽으로 당기기만** 한다(90 = 정확히 종전 거동 ·
       90 미만은 부트 도중 SIGKILL = 반쪽 좌석을 되들이므로 받지 않는다 · 늘리기는 CYS_BUDGET_* leaf 가 맡는다).
    ③ 파생 javis_budget.cys_restore_outer_s(단위) — 하한 90. 모듈 결손·스큐·비유한 값이면 종전 90."""
    floor = RESTORE_TIMEOUT_FLOOR_S
    derived, why = floor, "javis_budget 결손·스큐 — 종전 %ds" % floor
    b = _budget_mod()
    if b is not None:
        try:
            d = float(b.cys_restore_outer_s(max(1, int(units or 0))))
            if math.isfinite(d):
                derived, why = max(floor, int(math.ceil(d))), "파생(javis_budget.cys_restore_outer_s)"
        except Exception:
            pass
    if hang_suspected:
        return floor, "행 의심(앞선 회차 rc=124) — 종전 %ds" % floor
    knob, src = _restore_timeout_knob()
    if knob is not None:
        v = max(floor, min(int(knob), derived))
        return v, "노브(%s=%g → [%d, %d] clamp)" % (src, knob, floor, derived)
    return derived, why


def restore_stall_window_s():
    """★리뷰 F1·W4(0.14.42): `cys restore` **무출력 상한**(초)과 사유 → (초, 사유). 값의 소유자는
    javis_budget.cys_restore_stall_s(= max(종전 90, 기동 1단위 최악치 + 마진) · 근거는 그 doc). 첫 회차 상한이 단위 수에
    선형이라(절대 캡 없음) `cys restore` 가 멈추면 공유 restore.lease 를 쥔 채 그 전액을 기다렸다 — 이 창 동안 cysd
    role.reclaim_auto 는 하드 Defer 다. 이제 무출력이 이 값을 넘으면 첫 회차라도 끊고(rc 124) 이후 회차는 종전 90 이다.
    모듈 결손·스큐·비유한 값이면 종전 90(= 상한 하한과 같아 1단위에서는 무발동)."""
    floor = RESTORE_TIMEOUT_FLOOR_S
    b = _budget_mod()
    if b is not None:
        try:
            v = float(b.cys_restore_stall_s())
            if math.isfinite(v):
                return max(floor, int(math.ceil(v))), "파생(javis_budget.cys_restore_stall_s)"
        except Exception:
            pass
    return floor, "javis_budget 결손·스큐 — 종전 %ds" % floor


def restore_workload_units(topo, live_view, include_master=False):
    """`cys restore` 1회가 실제로 치를 **기동 단위** 수(★R3-2) — cys.rs run_restore 의 선별을 같은 재료로 센다.
    재료: topology.json entries(= system.topology.saved 의 원천 · handlers.rs load_topology 가 이 파일을 읽는다)
    + 현재 생존 관측(role → 좌석 행). 건너뜀(Rust 와 같은 판정): 묘비 · master(비 include) · 생존(비어 있지 않은
    좌석) · agent 미상. 남은 항목마다 1단위, 그 역할에 빈 좌석이 있으면 +1(좌석 내 재연결 실패 → fresh 폴백 =
    락·기동 2회). ★phoenix 의 target_roles 로 세지 않는 이유: `cys restore` 에는 --roles 필터가 없다(명시
    `phoenix restore --roles X` 여도 죽은 역할 전부를 세운다) · 저널 dedup 도 모른다 · ephemeral 필터도 없다.
    과대 방향(안전)만 남긴다 — Windows 의 env 미주입 빈 좌석(in-seat 생략)도 +1 로 센다."""
    tombs = set(t for t in (topo.get("tombstones") or []) if isinstance(t, str))
    units = 0
    for e in one_record_per_role(topo.get("entries")):   # A4578 S2: one start per role
        role = e["role"]
        if role in tombs:
            continue
        if role == "master" and not include_master:
            continue
        rows = [s for s in (live_view.get(role) or []) if isinstance(s, dict) and not s.get("exited")]
        if any(s.get("seat") != "empty" for s in rows):
            continue                      # Rust live = seat != "empty"(키 부재 포함) — 이미 가동 중
        if not isinstance(e.get("agent"), str):
            continue                      # Rust: agent 미상 — 건너뜀
        units += 1
        if any(s.get("seat") == "empty" for s in rows):
            units += 1                    # in-seat 시도 + fresh 폴백
    return units


def _restore_units_now(socket, live_view, include_master=False, roster=None, tombstones=None):
    """지금 `cys restore` 를 부르면 치를 단위 수. topology.json 판독이 예외로 실패하면 desired 로스터로 센다
    (desired ⊇ saved 라 과대 방향). 부재·손상은 Rust 도 빈 목록으로 읽으므로 그대로 0 이다(= 하한 90)."""
    topo = None
    try:
        topo = read_topology(socket)
    except Exception:
        topo = None
    if not isinstance(topo, dict) or not isinstance(topo.get("entries"), list):
        topo = {"entries": [dict(e if isinstance(e, dict) else {}, role=r) for r, e in (roster or {}).items()],
                "tombstones": sorted(t for t in (tombstones or []) if isinstance(t, str))}
    try:
        return restore_workload_units(topo, live_view or {}, include_master)
    except Exception:
        return len(topo.get("entries") or [])


def _spawn_heartbeat(budget_s, what):
    """`cys restore` 대기 중 진행 하트비트(★R3-2 · javis_budget 불변식 3). 상한을 단위 수에 비례해 늘리면
    phoenix-restore.log 의 무출력 창도 같이 늘어난다(`cys()` 는 출력을 끝나고서야 돌려준다). 그 창을 주기 1줄로
    상쇄한다 — 로그 전용 · 판정·스폰 경로 무접촉. 시작 실패는 무시(하트비트 없이 종전처럼 기다린다). 반환 = stop()."""
    b = _budget_mod()
    interval = SPAWN_HEARTBEAT_FALLBACK_S
    if b is not None:
        try:
            interval = max(1.0, float(b.leaf("HEARTBEAT_INTERVAL_S")))
        except Exception:
            interval = SPAWN_HEARTBEAT_FALLBACK_S
    ev = threading.Event()
    t0 = time.monotonic()

    def _beat():
        while not ev.wait(interval):
            try:
                log("spawn 진행 중: %s 경과 %ds / 상한 %ds" % (what, int(time.monotonic() - t0), budget_s))
            except Exception:
                return

    th = threading.Thread(target=_beat, name="phoenix-spawn-heartbeat", daemon=True)
    try:
        th.start()
    except Exception:
        return lambda: None

    def stop():
        ev.set()
        try:
            th.join(timeout=2.0)
        except Exception:
            pass
    return stop


def spawn_production(socket, pending_roles, include_master=False, units=None, hang_suspected=False):
    """실 프리미티브 재사용: cys restore 로 죽은 역할 일괄 재기동(세션핀 resume 경로).
    ★R3-2: `units` = 이 `cys restore` 가 치를 기동 단위 수(호출부가 restore_workload_units 로 센다 · None 이면
    pending 길이). 상한은 restore_spawn_timeout_s 가 정한다."""
    args = ["restore"]
    if include_master:
        args.append("--include-master")
    n = len(pending_roles) if units is None else units
    budget, why = restore_spawn_timeout_s(n, hang_suspected=hang_suspected)
    # ★리뷰 F1·W4: 진행 기반 행 판정 — 무출력이 이 값을 넘으면 첫 회차라도 끊는다(상한 < 이 값이면 무발동 = 종전).
    stall, stall_why = restore_stall_window_s()
    log("spawn 예산: cys restore %d단위 → 상한 %ds · %s (종전 고정 %ds) · 무출력 상한 %ds(%s)"
        % (int(n or 0), budget, why, RESTORE_TIMEOUT_FLOOR_S, stall, stall_why))
    global _CYS_STALL_S
    prev_stall = _CYS_STALL_S
    _CYS_STALL_S = stall
    stop_beat = _spawn_heartbeat(budget, "cys restore")
    try:
        r = cys(*args, socket=socket, timeout=budget)
    finally:
        _CYS_STALL_S = prev_stall
        stop_beat()
    stalled = bool(getattr(r, "stalled", False))
    if stalled:
        log("spawn: cys restore 무출력 %ds — 행 의심으로 끊음(rc 124 · 이후 회차 종전 %ds) · 공유 lease 보유 창을 줄인다"
            % (stall, RESTORE_TIMEOUT_FLOOR_S))
    # ★F-1(리뷰 R3 · codex major): **실제 기동 모드가 phoenix 에 닿는 유일한 채널.** `out` 은 800자로 잘리므로
    #   자르기 **전** 세 스트림 전량에서 관측 줄을 뽑는다(예상 mirror 가 틀려도 관측이 승격한다 · 새 배선 0).
    #   ★리뷰 R3b: 세 번째가 `stderr_raw` 다 — 타임아웃이면 `stderr` 는 "TIMEOUT %ss" 로 대체되므로 그 자리에만
    #   기대면 관측이 조용히 사라진다(codex 재현). 분류기는 종전대로 `stderr` 만 본다(타임아웃≠ACK).
    streams = "%s\n%s\n%s" % (r.stdout or "", getattr(r, "stderr", "") or "",
                               getattr(r, "stderr_raw", "") or "")
    return {"backend": "production(cys restore)", "rc": r.returncode,
            "timeout_s": budget, "units": n, "stall_s": stall, "stalled": stalled,
            "out": (r.stdout or r.stderr or "").strip()[:800],
            "fresh_observed": sorted(cli_fresh_roles(streams)), "outcomes": restore_outcomes(streams),
            "resumes": {r: [sid, d] for r, sid, d in _RESTORE_RESUME_RE.findall(streams)}}


def spawn_fresh_production(socket, role, agent, cwd=None, config_dir=None):
    """★Phase11 독약세션 fresh-fallback(prod): 무 resume 로 새 세션 기동(cys launch-agent).
    cys restore 는 topology 의 session_id 를 resume 하므로 독약 세션이면 계속 실패한다 → 세션핀을 버리고
    launch-agent 로 fresh 기동한다. launch-agent 는 역할 디렉티브를 자동 주입한다(각성). 세션 보존은 포기하지만
    (원 세션이 독약이므로 불가피) 노드는 부활한다. 원장(SESSION_STATE/TODO) 재주입은 후행 reinject 단계가 담당."""
    # A4578 M1-k: the fresh seat starts in its saved cwd, on its recorded claude folder (one effective folder).
    extra = (["--cwd", cwd] if cwd else []) + (["--config-dir", config_dir] if config_dir else [])
    r = cys("launch-agent", "--role", role, "--agent", agent or "claude", "--fresh", *extra, socket=socket, timeout=60)
    return {"rc": r.returncode, "out": (r.stdout or r.stderr or "").strip()[:400]}


def spawn_surrogate(socket, role, observed_sid, attempt=0, mode="resume"):
    """하네스 전용: 실 에이전트 없이 경량 stub surface 하나를 띄운다.
    stub은 ready 마커 + SESSION=<observed_sid> 를 출력하고 생존한다(watch·read-screen·M9 검증용).
    ★Phase10 fault 주입: PHOENIX_SPAWN_FAIL_ONCE=<role,...> 에 든 역할은 attempt0에서 스폰 실패를
    시뮬레이션한다(대량 스폰 경합 재현 — 완결성 재시도가 이를 회복하는지 실증하는 테스트 훅).
    ★Phase11 mode: 'resume'(세션핀 재개) vs 'fresh'(무 resume 재기동). PHOENIX_POISON_SESSION=<role,...> 에
    든 역할은 resume 모드에서 항상 실패(독약 세션 = 재개 불가 모델)하고, fresh 모드에서는 성공한다(무 resume
    launch-agent 로 즉시 복구되는 §15 실측 재현). fresh 는 원 세션핀이 아니라 새 세션으로 뜬다(정직: 세션 보존 아님)."""
    _fail_once = [x.strip() for x in os.environ.get("PHOENIX_SPAWN_FAIL_ONCE", "").split(",") if x.strip()]
    if role in _fail_once and attempt == 0:
        return None, "★주입된 스폰 실패(attempt0·완결성 재시도 테스트 — DRILL_LIVE_3 경합 재현)"
    _fail_always = [x.strip() for x in os.environ.get("PHOENIX_SPAWN_FAIL_ALWAYS", "").split(",") if x.strip()]
    if role in _fail_always:
        return None, "★주입된 영구 스폰 실패(재시도 소진→INCOMPLETE escalation 테스트)"
    # ★Phase11: 독약 세션 — resume 모드에서만 실패(재개 불가), fresh 모드는 새 세션으로 성공.
    _poison = [x.strip() for x in os.environ.get("PHOENIX_POISON_SESSION", "").split(",") if x.strip()]
    if role in _poison and mode == "resume":
        return None, "★독약 세션(resume 불가·attempt %d) — fresh 강등 필요(DRILL_LIVE_4 §15)" % attempt
    r = cys("new-surface", socket=socket, timeout=15)
    m = re.search(r"(surface:\d+)", r.stdout or "")
    ref = m.group(1) if m else None
    if not ref:
        return None, (r.stderr or r.stdout or "new-surface 실패")
    # stub 명령 주입: (watch가 이길 시간을 주려 지연) → ready 마커 + 세션 표식 → 생존.
    # ※ printf %s / Python %s 충돌 회피 위해 문자열 결합으로 값 삽입(포맷 지정자 미사용).
    # ★Windows(S6): surface 셸이 PowerShell 이라 bash 문법(exec) 불가 → PowerShell 형(Start-Sleep·Write-Output)으로 분기.
    #   ready 마커 substring·SESSION= 추출은 양 셸 렌더가 동일하게 만족(마지막 Start-Sleep/exec 로 surface 생존 유지).
    if IS_WINDOWS:
        cmdline = ("Start-Sleep 1; Write-Output 'PHOENIX_STUB_READY role=" + role +
                   " SESSION=" + observed_sid + " SPAWNMODE=" + mode + " ENDMARK'; Start-Sleep 3600")
    else:
        cmdline = ("sleep 1.2; echo PHOENIX_STUB_READY role=" + role +
                   " SESSION=" + observed_sid + " SPAWNMODE=" + mode + " ENDMARK; exec sleep 3600")
    cys("send", "--surface", ref, cmdline, socket=socket, timeout=10)
    cys("send-key", "--surface", ref, "Return", socket=socket, timeout=10)
    return ref, "surrogate stub on %s (SESSION=%s mode=%s)" % (ref, observed_sid, mode)


# ------------------------------------------------------------------ 단계 실행기

def _surface_agent_alive(socket, surface):
    """★C5/P1-10(W3): 특정 surface 의 agent_alive(구조화 readiness ack) — status --json 에서 surface_ref 대조.
    반환 True/False/None(미도달·미관측). 배너 리터럴 대신 구조화 신호로 readiness 를 판정하는 근거."""
    st = _status_json(socket)
    if st is None:
        return None
    for s in st.get("surfaces", []):
        if s.get("surface_ref") == surface:
            return s.get("agent_alive")
    return None


def stage_ready(socket, role, surface, stub):
    """기동 완료(ready) 판정 — 실 응답 신호(ready_marker) 확인. ★Phase10: 대량 부활에서 스폰이 스태거되면
    watch(신규 출력)가 이미 emit된 marker를 놓쳐 ready 타임아웃 → 부분부활. 먼저 현재 화면(read-screen)에
    marker 존재를 확인해 '지금 응답 가능한가'를 판정하고, 없을 때만 watch(신규 출력)로 대기한다.
    ★C5/P1-10(W3): prod 는 배너 리터럴 이전에 **구조화 ack**(status --json agent_alive)를 우선 확인한다 —
    배너 문자열 파싱의 취약성(포맷 변경 시 오판)을 줄이는 근원 신호. 구조화 미확정 시 배너 폴백(가용성)."""
    if not stub:
        alive = _surface_agent_alive(socket, surface)
        if alive is True:
            return True, "structured ack: agent_alive=true (status --json)"
    marker = "PHOENIX_STUB_READY" if stub else "bypass permissions on"
    r0 = cys("read-screen", "--surface", surface, socket=socket, timeout=10)
    if marker in (r0.stdout or ""):
        return True, "ready marker present on screen (read-screen)"
    r = cys("watch", "--surface", surface, "--until", marker, "--timeout", "12",
            socket=socket, timeout=16)
    return r.returncode == 0, "watch rc=%s until=%r" % (r.returncode, marker)


# ★Phase 5 ③: 세션 핀 grace 윈도우(골격). grace 값은 placeholder — 다음 라이브 drill에서
# master가 실 에이전트 재핀 타이밍을 실측해 캘리브레이션한다(usage 수집기가 transcript 발견 후
# agent_session_id를 topology에 재기록하기까지의 지연). 정직성 불변: grace 소진 후에도 미관측이면 unverified.
PHOENIX_SESSION_GRACE_TRIES = int(os.environ.get("PHOENIX_SESSION_GRACE_TRIES", "3"))  # placeholder
PHOENIX_SESSION_GRACE_SLEEP = float(os.environ.get("PHOENIX_SESSION_GRACE_SLEEP", "1.5"))  # placeholder


def _topology_session_for(socket, role):
    """prod 재핀 경로: topology.json에 usage 수집기가 재기록한 role의 session_id를 읽는다."""
    for e in read_topology(socket).get("entries", []):
        if e.get("role") == role:
            return e.get("session_id")
    return None


def stage_observe_session(socket, surface, stub, role=None):
    """resume된 세션의 실제 session_id 관측(grace 폴링). stub=스크린 SESSION= / prod=topology 재핀.
    grace 내 미관측(재핀 전)은 None으로 반환해 verify가 transient로 다룬다(정직: 불확실=unverified)."""
    last_txt = ""
    tries = 1 if stub else max(1, PHOENIX_SESSION_GRACE_TRIES)
    for attempt in range(tries):
        r = cys("read-screen", "--surface", surface, socket=socket, timeout=12)
        txt = r.stdout or ""
        last_txt = txt
        # stub: 렌더된 'PHOENIX_STUB_READY role=.. SESSION=<sid> ENDMARK' 라인에서만 추출(에코 꼬리 배제)
        ms = re.findall(r"PHOENIX_STUB_READY\s+role=\S+\s+SESSION=([A-Za-z0-9._-]+)\s+ENDMARK", txt)
        if ms:
            return ms[-1], txt.strip()[-200:]
        # prod: topology 재핀(usage 수집기) 우선 — grace 동안 재핀을 기다린다
        if not stub and role:
            sid = _topology_session_for(socket, role)
            if sid:
                return sid, "topology re-pin(grace attempt %d)" % (attempt + 1)
        # 스크린 폴백(prod 재핀 전 임시 신호)
        m = re.search(r"SESSION=([A-Za-z0-9._-]+)", txt)
        if m:
            return m.group(1), txt.strip()[-200:]
        if attempt < tries - 1:
            time.sleep(PHOENIX_SESSION_GRACE_SLEEP)
    return None, last_txt.strip()[-200:]  # grace 소진·미관측 → transient(verify가 unverified 처리)


def stage_observe_registered_session(socket, surface, tries=None, pre_sids=None):
    """★F-1(리뷰 R1b): **좌석 결속** 세션 신원만 관측한다 — `cys status --json`.surfaces[].registered_session_id
    (SessionStart 훅이 자기 pane 에서 `usage.register` 로 등록한 transcript stem · 등록마다 갱신 · 소유 게이트 통과).
    topology 의 `session_id`(usage 수집기 mtime 휴리스틱 1회 stash · 같은 좌석 재기동은 stale 유지)와 화면 정규식은
    공유 cwd 에서 타 좌석의 세션을 이 좌석에 귀속시킬 수 있어 fresh(세션에 대한 주장)의 증거로 쓰지 않는다.
    grace 안에 등록이 없으면 (None, 사유) — verify 가 transient(unverified)로 다룬다. 구 데몬(키 부재)도 None.
    ★리뷰 R2(minor-11): 데몬은 agent 종료에 등록을 지우지 않으므로 **같은 pane 의 이전 점유자** stem 이 새 훅이 갱신할
    때까지 남는다(in-seat 재연결). `pre_sids`(스폰 전 재고)에 있는 stem 은 stale 등록 의심으로 보고 grace 를 계속 쓴다 —
    grace 끝까지 그대로면 그 값을 돌려주고 verify 가 pre_existing(fork 의심 · 재관측 대상)으로 라벨한다. 재고 자체는
    바꾸지 않는다(스폰 후 스냅샷으로 대체 금지 — 새 세션이 재고에 들어가면 fresh 를 영영 확정 못 한다)."""
    tries = max(1, F1_REGISTERED_GRACE_TRIES if tries is None else tries)
    last = "status 행 부재"
    stale = None   # (sid, attempt) — 스폰 전 재고에 있는 stem(이전 점유자 stale 등록 의심)
    for attempt in range(tries):
        row = _surface_status_row(socket, surface)
        if isinstance(row, dict):
            if "registered_session_id" not in row:
                last = "registered_session_id 키 부재(구 데몬 · 좌석 결속 신원 관측 불가)"
            else:
                sid = row.get("registered_session_id")
                if isinstance(sid, str) and F1_SID_RE.match(sid):
                    if isinstance(pre_sids, list) and sid in pre_sids:
                        stale = (sid, attempt + 1)
                        last = "registered_session_id=%r 는 스폰 전 재고에 있음(이전 점유자 stale 등록 의심 · 갱신 대기)" % (sid,)
                    else:
                        return sid, "registered(status.registered_session_id · attempt %d)" % (attempt + 1)
                else:
                    last = "registered_session_id=%r(등록 전 또는 형식 이탈)" % (sid,)
        if attempt < tries - 1:
            time.sleep(PHOENIX_SESSION_GRACE_SLEEP)
    if stale is not None:
        return stale[0], ("registered(status.registered_session_id · attempt %d · 스폰 전 재고에 있는 stem 이 grace %d회 "
                          "내내 유지 — 이전 점유자 stale 등록이거나 기존 대화 재개 의심)" % (stale[1], tries))
    return None, "좌석 결속 세션 미관측(%d회 · %s)" % (tries, last)


def _surface_agent_present(socket, surface):
    """★WP-11 각성핑 agent-gate: 대상 surface에 배정된 에이전트가 있는지 조회.
    True=agent 배정됨(재주입 대상)·False=agent=None 빈 셸(각성 핑 skip)·None=조회불가(보수적=진행).
    빈 zsh 셸(role=master·agent=None)에 reinject --check 핑을 쏘면 셸이 glob/pipe로 오해석해
    zsh 에러(감사 에러①)가 난다. 실 크래시 master(agent 있던)는 계속 복구하므로 agent=None만 skip한다."""
    try:
        r = cys("status", "--json", socket=socket, timeout=8)
        if r.returncode != 0:
            return None
        surfaces = (json.loads(r.stdout or "{}") or {}).get("surfaces", [])
    except Exception:
        return None
    for s in surfaces:
        if s.get("surface_ref") == surface or ("surface:%s" % s.get("surface_id")) == surface:
            return s.get("agent") is not None
    return None


def stage_reinject(socket, role, surface, stub):
    """디렉티브 재주입 — reinject --check 재사용(각성 핑 후 필요 시 주입).
    ★WP-11 agent-gate: agent=None 빈 셸엔 각성 핑을 쏘지 않는다(zsh 오해석 에러 차단)."""
    if _surface_agent_present(socket, surface) is False:
        return True, "reinject skip kind=skip: agent 없음(빈 셸) — 각성 핑 미발사(WP-11 agent-gate)"
    r = cys("reinject", "--check", "--role", role, "--surface", surface, "--timeout", "6",
            socket=socket, timeout=12)
    # ★F-1(리뷰 R1): 구조화 증거 종류를 증거 문자열에 박는다(`kind=`) — F-1 verify 가 ack|injected 만 인정한다.
    kind = classify_reinject_result(r.returncode, r.stdout, getattr(r, "stderr", ""))
    return r.returncode == 0, "reinject rc=%s kind=%s %s" % (r.returncode, kind, (r.stdout or r.stderr or "").strip()[:120])


def stage_g2_ack(socket, role, surface, stub):
    """G2 핸드셰이크 ack — 부활 노드가 원장 대조 핑에 응답하는지(M7). 응답 없으면
    타임아웃 → unverified 격하 모드로 전진(무한 보류 금지). stub은 응답자가 없으므로
    best-effort 로 시도만 하고 결과를 저널에 남긴다.
    ★WP-11 agent-gate: agent=None 빈 셸엔 각성 핑을 쏘지 않는다(빈 셸은 ack 주체 없음).
    ★U8 P0-M2(0.14.41): **ACK 확인 전용**(`--ack-only`) — 어떤 결과에서도 전문을 재주입하지 않는다. 종전에는
      stage_reinject 와 **같은 명령**이라, 핑이 Claude 큐에 회색 대기하면 두 단계가 각각 58KB 전문을 넣었다
      (09-23 실측: 핑→전문→핑→전문 · 워커 +2회 · CEO +3회 → ctx 64% 강제 clear). 재주입 자격은 stage_reinject
      한 곳뿐이고, 그것도 CLI 가 좌석·세션당 1회로 묶는다.
      ACK 판정은 분류기의 줄 단위 `ack` 다 — 종전 `"각성" in stdout` 은 실제 ACK 줄("디렉티브 생존 확인 (ACK 수신)")을
      인정하지 못해 G2 가 늘 degraded 였고 매 restore 마다 핑을 다시 쐈다. 구 cys(플래그 미지원 → clap rc 2)는
      fail = ACK 아님으로 접히고 그 호출은 아무것도 주입하지 않는다(버전 스큐 안전)."""
    if _surface_agent_present(socket, surface) is False:
        return False, "g2 skip: agent 없음(빈 셸) — 각성 핑 미발사(WP-11 agent-gate)"
    r = cys("reinject", "--check", "--role", role, "--surface", surface, "--timeout", "4", "--ack-only",
            socket=socket, timeout=10)
    acked = classify_reinject_result(r.returncode, r.stdout, getattr(r, "stderr", "")) == "ack"
    return acked, "g2 ack=%s (%s)" % (acked, (r.stdout or r.stderr or "").strip()[:120])


# ------------------------------------------------------------------ restore 상태머신

# ★성찰 P10(major · 2026-09-10): 락이 **두 겹**이다. 하나로 겸하던 것이 결함의 축이었다.
#   · `restore.run.lock`(신설) = restore ↔ restore 배타. 저널을 읽고 쓰는 전 구간을 직렬화한다 —
#     이중 스폰뿐 아니라 **이전 실행의 후행 쓰기 경합**(A 가 ④에서 관측·재주입하는 동안 B 가 다른
#     티켓으로 같은 역할을 다시 target 으로 잡는 것)까지 이 락이 막는다.
#   · `restore.lease`(기존 · **cysd 가 읽는 축**) = `src/bin/cysd/reclaim.rs` 의 `try_hold_restore_lease`
#     가 잡아 보는 바로 그 파일이고, 잡히면 `role.reclaim_auto` 는 후보 계산 **앞에서** 하드 Defer 다.
#     그 근거("부활이 도는 중이면 무엇을 고르든 그 결정은 낡았다")가 실제로 성립하는 구간은 **스폰**이다 —
#     ④ 역할별 하위 단계(관측 폴링·재주입·재검증)는 토폴로지를 바꾸지 않는데, F-1 이 그 구간을 역할당
#     6회×1.5s(재관측이면 2 pass)로 늘리면서 lease 보유가 역할 수에 비례해 커졌다(8역할이면 sleep 만
#     5×1.5×2×8=120초). 그 창에서 시작한 좌석은 결합 0 = `external:N`(감사 §2 에러 2 의 결과).
#     그래서 이 lease 는 **④ 진입 직전에 놓는다**(스폰 구간만 배타 · restore 끼리의 배타는 run.lock 이 잇는다).
#   고지(닫지 못한 것): ②③ 도중에 이미 Defer 로 끝난 훅은 **조기 해제 뒤에도 스스로 재결합하지 않는다** —
#   그것은 reclaim 쪽 유계 재시도(fix-plan P10 ⓑ · `src/bin/cysd/reclaim.rs`)의 몫이고 이 파일 밖이다.
#   구버전 phoenix 와의 혼재도 run.lock 으로는 못 막는다 — 그래서 lease 자체의 획득 검사는 그대로 남긴다.
_RESTORE_LEASE_HANDLE = None      # 공유(cysd 가독) lease 핸들 — ④ 직전 조기 해제의 단일 소유자


def _acquire_lock_file(socket, name):
    """`<phoenix_home>/<name>` 을 비블로킹 파일락으로 잡는다 → (ok, handle).
    ok=False 는 '다른 실행이 보유 중 → 중복 skip'. handle=None 은 락 기구 미가용(fail-open)."""
    try:
        lease_path = os.path.join(phoenix_home(socket), name)
        f = open(lease_path, "a+")  # 무truncate·생성·byte0 락 대상(Windows msvcrt 영역 일치)
    except Exception:
        return True, None  # 락 파일 생성 실패 = 게이트 없이 진행(가용성 우선 fail-open)
    # ★(0.14.31 · WP-4 R2 · 리뷰 minor) **유계 재시도** — 종전에는 한 번 실패하면 그 회차를
    #   통째로 건너뛰었다. 종전에 이 lease 를 다투는 것은 restore 프로세스뿐이었지만(회차 skip
    #   이 곧 '다른 restore 가 하고 있다' 였다), 0.14.31 부터는 **일상적인 SessionStart 훅**의
    #   역할 재결합(`role.reclaim_auto`)이 커밋 동안 같은 lease 를 수십 ms 잡는다. 그 짧은 창에
    #   콜드부트 자가치유가 걸리면 부활 한 회차가 통째로 사라진다(치명위험 ③ 축의 새 진입점).
    #   그래서 **짧게 몇 번 더 본다**: 총 대기 상한이 있고(1.5초) 그 뒤에는 종전과 똑같이
    #   skip 한다 — 가용성 방향으로만 넓히고 배타 자체는 그대로다.
    for _attempt in range(4):
        r = _try_lock_nb(f)
        if r is not False:
            return True, f  # True(획득) 또는 None(락 기구 미가용=fail-open) → 핸들 보유하고 진행
        if _attempt < 3:
            time.sleep(0.5)
    f.close()
    return False, None      # 다른 restore 가 계속 보유 중 — 중복 인지 skip(종전 계약)


def _acquire_restore_lease(socket):
    """★W2 restore lease(공유 축 · **cysd 가독**): 콜드부트 auto-restore와 deploy 오케스트레이션이
    동시에 restore를 돌려 같은 역할을 이중 스폰하는 TOCTOU를 차단한다. `reclaim.rs` 도 이 파일을
    잡아 보고, 잡히면 SessionStart 의 `role.reclaim_auto` 가 하드 Defer 한다(위 P10 주석).
    반환 (ok, handle): ok=False 는 '다른 restore가 진행 중 → 중복 skip'. ok=True 면 진행하되
    handle(열린 파일객체)를 **스폰 구간 끝까지** 살려 락을 유지해야 한다(fail-open 시 handle=None).
    ★D2(W5): unix flock·Windows msvcrt 통합(_try_lock_nb) — 과거 Windows 전면 fail-open(P1-8: auto+수동
    restore 이중 스폰)을 제거. 락 기구 미가용만 fail-open."""
    return _acquire_lock_file(socket, "restore.lease")


def _acquire_restore_run_lock(socket):
    """★성찰 P10: restore ↔ restore **전 구간** 배타(cysd 는 이 파일을 모른다 — 그래서 reclaim 을 막지 않는다).
    `restore.lease` 를 ④ 직전에 놓아도 두 restore 가 겹치지 않는 것은 이 락이 보증한다."""
    return _acquire_lock_file(socket, "restore.run.lock")


def _release_shared_restore_lease(why=""):
    """공유 lease(`restore.lease`)를 **한 번만** 놓는다(멱등 · 이미 놓았으면 무동작).
    ★성찰 P10: 스폰 구간이 끝나면 cysd 가독 축을 즉시 비운다 — 그래야 그 뒤에 시작하는 좌석의
    `role.reclaim_auto` 가 Defer 로 끝나지 않는다. restore 끼리의 배타는 `restore.run.lock` 이 잇는다."""
    global _RESTORE_LEASE_HANDLE
    h, _RESTORE_LEASE_HANDLE = _RESTORE_LEASE_HANDLE, None
    if h is None:
        return False
    _release_lease(h)
    log("★restore lease(공유 축) 조기 해제 — 스폰 구간 종료%s. 이후 구간은 restore.run.lock 으로만 배타한다"
        % ((" · " + why) if why else ""))
    return True


def _release_lease(handle):
    """restore lease 핸들 해제(atexit 등록 대상). flock 은 close 로 자동 해제된다. best-effort(이중 해제 무해)."""
    try:
        handle.close()
    except Exception:
        pass


def c6_detect_stale_surfaces(socket):
    """★C6 S0: exited=true surface 잔재를 열거한다. 라이브(exited=false)는 어떤 경우에도 비대상."""
    stale = []
    for role, surfs in live_role_surfaces(socket).items():
        for s in surfs:
            if s.get("exited"):
                stale.append({"surface": s.get("surface"), "role": role, "pid": s.get("pid")})
    return stale


def c6_reap_stale_surfaces(socket):
    """Request the daemon's due-only automatic cleanup, once per exited target.
    Deferred/gone are distinct from reaped. Legacy Reap close is attempted once
    only on explicit capability absence; a modern denial never enables fallback.
    """
    detected = c6_detect_stale_surfaces(socket)
    reaped, deferred, gone, failed = [], [], [], []
    for item in detected:
        ref = item.get("surface")
        if not ref:
            continue
        r = cys("reap-due", ref, socket=socket, timeout=12)
        rc = getattr(r, "returncode", 1)
        err = getattr(r, "stderr", "") or ""
        if ((rc == 1 and "method_not_found" in err)
                or (rc == 2 and "unrecognized subcommand" in err)):
            legacy = cys("close-surface", ref, "--reap", socket=socket, timeout=12)
            if getattr(legacy, "returncode", 1) == 0:
                reaped.append(ref)
            else:
                failed.append({"surface": ref, "err": (getattr(legacy, "stderr", "") or getattr(legacy, "stdout", "") or "legacy close failed")[:120]})
            continue
        if rc != 0:
            failed.append({"surface": ref, "err": (err or getattr(r, "stdout", "") or "reap-due failed")[:120]})
            continue
        try:
            result = json.loads(getattr(r, "stdout", "") or "")
            if not isinstance(result, dict):
                raise ValueError("reap-due response is not an object")
            requested_id = int(ref.removeprefix("surface:"))
            if type(result.get("surface_id")) is not int or result["surface_id"] != requested_id:
                raise ValueError("reap-due response target mismatch")
            outcome = result.get("outcome")
            if outcome == "reaped":
                reaped.append(ref)
            elif outcome == "gone":
                gone.append(ref)
            elif outcome == "deferred" and isinstance(result.get("reason"), str) and result["reason"]:
                deferred.append({"surface": ref, "reason": result["reason"]})
            else:
                raise ValueError("invalid reap-due outcome")
        except (ValueError, TypeError) as exc:
            failed.append({"surface": ref, "err": str(exc)[:120]})
    return {"detected": detected, "reaped": reaped, "reap_deferred": deferred,
            "gone": gone, "reap_failed": failed}


def _c6_result_fields(c6):
    """Shared final/early-return and structured journal observations."""
    return {"c6_stale_surfaces": c6.get("detected", []),
            "c6_reaped": c6.get("reaped", []),
            "c6_reap_deferred": c6.get("reap_deferred", []),
            "c6_reap_gone": c6.get("gone", []),
            "c6_reap_failed": c6.get("reap_failed", [])}


def _lease_held_out(print_result, which):
    """LEASE_HELD 결과 dict(두 락의 공용 문안 — 소비자 계약은 `phoenix_restore` 하나다)."""
    out = {"phoenix_restore": "LEASE_HELD",
           "note": "다른 restore가 진행 중 — 이중 스폰 방지 위해 이번 호출은 skip(멱등)."}
    log("★restore %s 보유 중(다른 restore 진행) — 중복 skip." % which)
    if print_result:
        print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


def run_restore(socket, ticket="default", stub=False, no_breaker=False, roles=None,
                include_master=False, stub_sids=None, print_result=True):
    """부활 저널 상태머신 본체(재사용 가능한 함수). cmd_restore(CLI)와 cmd_deploy(restore 단계)가 이 하나를
    공유한다 — P2 재사용 제1원칙(신규 부활 엔진을 만들지 않는다·코드 복제 금지). print_result=False 면 결과
    dict 만 반환하고 stdout 에 출력하지 않는다(deploy 가 단일 JSON 레코드로 감싸 출력할 때 사용).

    ★성찰 P10(major): 이 껍데기는 **restore ↔ restore 전 구간 배타**(`restore.run.lock`)만 담당한다 —
    본체(`_run_restore_locked`)는 그 안에서 돌고, `finally` 가 두 락을 **함수 반환 시점에** 놓는다
    (종전엔 atexit 뿐이라 같은 프로세스의 두 번째 restore 가 자기 락에 막혔다). cysd 가 읽는 축
    (`restore.lease`)은 본체가 스폰 구간 끝에서 먼저 놓는다."""
    _run_ok, _run_handle = _acquire_restore_run_lock(socket)
    if not _run_ok:
        return _lease_held_out(print_result, "run.lock")
    if _run_handle is not None:
        atexit.register(lambda h=_run_handle: _release_lease(h))   # 예외·sys.exit 경로의 2차 방어
    try:
        return _run_restore_locked(socket, ticket=ticket, stub=stub, no_breaker=no_breaker, roles=roles,
                                   include_master=include_master, stub_sids=stub_sids, print_result=print_result)
    finally:
        # 본체가 ④ 앞에서 접혔으면 공유 lease 가 아직 남아 있다 — 여기서 확실히 놓는다(멱등).
        _release_shared_restore_lease("run_restore 종료")
        if _run_handle is not None:
            _release_lease(_run_handle)


def _role_alive(live, role):
    """역할이 살아 있는가 — exited 가 아니고 좌석이 비어 있지 않은 surface 가 하나라도 있으면 True.
    (★SEAT 2026-07-17: seat=='empty' 는 산 것이 아니라 부활 대상 · seat 키 없는 구 데몬은 None 이라 종전 규칙)"""
    for s in live.get(role, []):
        if s["exited"]:
            continue
        if s.get("seat") == "empty":
            continue  # 좌석은 있으나 아무도 앉아 있지 않다 — 부활시킨다(in-seat 연결은 cys restore 담당)
        return True
    return False


def _compute_targets(entries, tombstones, live, roles=None):
    """부활 대상 산정 — restore 와 plan 이 함께 부르는 한 경로(0.14.56). 반환 (requested, tomb_skipped, targets).
    묘비 제외는 산정 시점에 tombstones 대조로 하고, 명시 roles 도 묘비 필터를 통과한다(codex W2)."""
    requested = roles if roles is not None else [r for r in entries if not _role_alive(live, r)]
    tomb_skipped = [r for r in requested if r in tombstones]
    targets = [r for r in requested if not _role_alive(live, r) and r not in tombstones]
    return requested, tomb_skipped, targets


def _run_restore_locked(socket, ticket="default", stub=False, no_breaker=False, roles=None,
                        include_master=False, stub_sids=None, print_result=True):
    """`run_restore` 본체 — `restore.run.lock` 을 보유한 상태에서만 불린다(그 껍데기가 유일 호출자)."""
    global _ACTIVE_EPOCH, _RESTORE_LEASE_HANDLE
    # ★W2 restore lease(공유 축 · cysd 가독): 동시 restore 이중 스폰 차단 + reclaim 의 Defer 근거.
    #   구버전 phoenix 는 run.lock 을 모르고 이 파일만 잡는다 — 그 혼재를 막는 것은 이 검사뿐이므로 남긴다.
    _lease_ok, _lease_handle = _acquire_restore_lease(socket)
    if not _lease_ok:
        out = {"phoenix_restore": "LEASE_HELD",
               "note": "다른 restore가 진행 중 — 이중 스폰 방지 위해 이번 호출은 skip(멱등)."}
        log("★restore lease 보유 중(다른 restore 진행) — 중복 skip.")
        if print_result:
            print(json.dumps(out, ensure_ascii=False, indent=2))
        return out
    # ★P2-7/W1: lease 핸들을 atexit 로 확실히 해제 등록(예외·sys.exit 경로에서도 flock 이 남지 않게).
    #   flock 은 fd close 시 자동 해제되지만, 프로세스가 살아있는 채 다음 restore 를 부르는 경로(deploy 중첩)
    #   에서 GC 타이밍에 의존하지 않도록 명시 해제한다. handle=None(fail-open)이면 등록 불요.
    _RESTORE_LEASE_HANDLE = _lease_handle      # ★성찰 P10: 조기 해제의 단일 소유자(멱등 해제)
    if _lease_handle is not None:
        atexit.register(lambda h=_lease_handle: _release_lease(h))
    # ★Phase 6: 이 부팅 세대(재시작마다 변경)를 취득 — 저널 완료 마킹의 유효성 기준.
    _ACTIVE_EPOCH = get_boot_epoch(socket)
    _notice_requalified_corrupt(socket)  # ★(0.14.48 · A) 앞선 판이 오판으로 치운 격리본 알림(읽기만 · 되돌리지 않는다)

    # ★C2 손상 대응 — 2단계 계층화(W4 sentinel + W3 폴백 체인). missing(부재)=fresh install 정상 진행.
    #   corrupt(파싱 실패)=격리(.corrupt-<ts>·최근3 prune) 후 폴백 체인(.bak → 세대 스냅샷 → dept 재발견):
    #     · 폴백 복원 성공 = degraded(묘비 불확실 → 부활 보류 + log, fail-safe · exit 3)
    #     · 전 폴백 실패 = unrecoverable(부활 중단 + log · exit 6)
    #   빈 상태(fresh) 위장 통과는 어느 경우도 없다(silent-empty 차단).
    #     · 폴백 복원(신규 손상)=recovered_from provenance 를 파일에 영속 → degraded(부활 보류·전 auto-retry 지속).
    #   ★codex W3 BLOCKING: degraded 최종 판정은 observe **후** 파일의 recovered_from 으로 한다(휘발 방지 — 아래).
    for _p, _kind in ((desired_roster_path(socket), "desired_roster"),
                      (dept_roster_path(socket), "dept_roster")):
        _rec = _recover_retention_file(socket, _p, _kind)
        if _rec["status"] == "unrecoverable":
            log("★C2 손상 감지: %s 파싱 실패·전 폴백(.bak/스냅샷) 불가 — 부활 중단(exit 6). 격리=%s"
                % (_kind, _rec.get("isolated")))
            out = {"phoenix_restore": "CORRUPT", "corruption": True, "corrupt_file": _kind,
                   "corrupt_path": _p, "isolated": _rec.get("isolated"),
                   "note": ("손상된 %s — .bak·세대 스냅샷 전 폴백 불가. 빈 상태(fresh)로 진행하지 않는다"
                            "(missing≠corrupt). 사람 개입(phoenix roster --rebase 또는 복원) 필요." % _kind)}
            if print_result:
                print(json.dumps(out, ensure_ascii=False, indent=2))
            return out
        if _rec["status"] == "degraded" and not _rec.get("pending"):
            # 이번 실행에서 새로 손상→복구(fresh) — log line 1회. pending(전 auto-retry 이월)은 다시 쓰지 않음.
            log("★C2 폴백 복원: %s 손상 → %s 로 복원(degraded·provenance 영속). 묘비 불확실 → 부활 보류(fail-safe)."
                % (_kind, _rec.get("source")))

    j = load_journal(socket, ticket)
    # C6 does not wait for grace. It CAN change which roles are targets in one corner (0.14.56 CENSUS W2,
    # measured): a role known only through an exited surface is a target when its reap is deferred and is not
    # a target when the reap succeeds first. The read-only `plan` omits this reap, so its target set is a
    # superset of this function's (the safe direction: a forced run, never a skipped one).
    c6 = c6_reap_stale_surfaces(socket)
    c6_stale = c6.get("detected", [])
    j.update(_c6_result_fields(c6))
    if c6_stale:
        counts = "reaped=%d deferred=%d gone=%d failed=%d" % tuple(
            len(c6.get(key, [])) for key in ("reaped", "reap_deferred", "gone", "reap_failed"))
        jevent(j, "*", "s0_c6", "observed", counts)
        log("★C6 S0: exited 잔재 %d개 · %s" % (len(c6_stale), counts))
    save_journal(socket, ticket, j)
    # ★Phase 4: 대상 판정 근거 = actual-state(topology)가 아니라 desired 로스터.
    # 관측을 조기·단조 영속해 topology 침식(부분 부활 후 미부활 역할 삭제)에 면역시킨다(§12).
    entries, _tombstones = observe_and_persist_roster(socket)
    # ★codex W3 BLOCKING(1): degraded 최종 판정 = observe **후** 영속된 recovered_from(진실은 파일 상태).
    #   observe 의 검증된-건강 topology replace 가 provenance 를 떨궜으면 해제(부활 진행), 남아있으면 hold —
    #   따라서 복구본이 유효 JSON 이 된 뒤 도는 cysd auto-retry 2차 실행도 동일하게 보류가 유지된다(휘발 방지).
    _c2_degraded = []
    for _p, _kind in ((desired_roster_path(socket), "desired_roster"),
                      (dept_roster_path(socket), "dept_roster")):
        _prov = _recovered_provenance(_p)
        if _prov:
            _c2_degraded.append({"file": _kind, "source": _prov.get("source"), "ts": _prov.get("ts")})
    live, _live_known = _live_role_surfaces_checked(socket)

    # 대상 = desired 로스터에 있으나 살아있지 않은(또는 exited) 역할
    # ★SEAT(2026-07-17 실사고 수리): '살아있다'를 exited 만으로 판정하면, role=master 를 쥔 채
    #   agent 가 없는 **빈 셸**이 生으로 잡혀 master 가 부활 대상에서 통째로 빠졌다(09:35 dept-2 실측:
    #   대상역할에 master 부재 → 아래 completeness 가 master 를 검증조차 않고 COMPLETE 선언 = 침묵 성공).
    #   좌석이 비었으면(seat=='empty') 그 역할은 살아있는 게 아니라 **부활 대상**이다.
    #   seat 키가 없는 구 데몬에선 None → 종전 규칙으로 degrade(하위호환).
    def _alive(role):
        return _role_alive(live, role)

    # ★SEAT: 빈 좌석으로 판정돼 부활 대상이 된 역할(정직 보고용) — completeness 의 manual_seats 근거.
    def _empty_seat_roles():
        out = []
        for role, ss in live.items():
            if role == "-":
                continue
            if any((not s["exited"]) and s.get("seat") == "empty" for s in ss):
                out.append(role)
        return sorted(out)

    # ★codex W2 BLOCKING: 묘비 제외는 target 산정 **시점**에 tombstones 대조로 수행(roster 엔트리는 보존됨).
    #   entries 에 묘비 역할이 남아 있어도 부활 대상에서만 빠진다 — untomb 시 엔트리·메타가 있어 즉시 부활 가능.
    # ★codex W2 재판정: 명시 --roles 경로도 tombstone 필터를 반드시 통과시킨다(과거 `roles or [...]` 는 명시
    #   경로가 필터를 우회 — 의도삭제된 역할을 강제 부활시키는 구멍). '의도삭제>강제부활' 1급 원칙상 우회 스위치
    #   (--ignore-tombstones 류)는 추가하지 않는다 — 정당한 재편입은 untomb RPC(cys tombstone --remove)가 정도(正道)다.
    _requested, _tomb_skipped, target_roles = _compute_targets(entries, _tombstones, live, roles)
    if _tomb_skipped:
        log("★묘비 필터: 요청 역할 중 폐역(tombstone) %s 은 부활 대상에서 제외(의도삭제>강제부활). untomb 로만 재편입." % _tomb_skipped)
        for _r in _tomb_skipped:
            jevent(j, _r, "target", "skip_tombstoned",
                   "명시 요청됐으나 폐역(tombstone) — 부활 제외(의도삭제>강제부활). 재편입=untomb RPC.")
        save_journal(socket, ticket, j)
    # ★C5 unknown-liveness 부활 보류(codex W3 BLOCKING(3)·fail-safe): status --json 실패 + list 폴백 구조
    #   드리프트로 liveness 를 신뢰할 수 없으면(_live_known=False) 전 역할을 '죽음'으로 오판해 대량 스폰하지 않고
    #   보류+escalation 한다(P1-6 재도입 차단). 복귀 = liveness 소스 회복(status --json 정상 또는 list 형식 복구).
    if not _live_known:
        log("★C5 unknown-liveness: status --json 실패 + list 폴백 구조 무효 — 전원 사망 추정 금지, 부활 보류(fail-safe).")
        jevent(j, "*", "c5_unknown_liveness", "hold", "liveness 불신 — 부활 보류(대량 오스폰 방지)")
        save_journal(socket, ticket, j)
        out = {"phoenix_restore": "DEGRADED", "degraded_reason": "unknown_liveness",
               **_c6_result_fields(c6),
               "note": ("liveness 소스(status --json/list) 불신 — 전원 사망 추정 금지, 부활 보류(fail-safe). "
                        "복귀: liveness 소스 회복.")}
        if print_result:
            print(json.dumps(out, ensure_ascii=False, indent=2))
        return out
    # ★C2 degraded 부활 보류(fail-safe): retention 파일에 recovered_from provenance 가 영속돼 있으면(손상 폴백
    #   복원으로 묘비 불확실) 전 대상 부활을 보류하고 DEGRADED(exit 3)로 종료한다. ★codex W3 BLOCKING(1): 이
    #   판정은 observe 후 파일 상태(recovered_from)로 하므로, 복구본이 유효 JSON 이 된 뒤 도는 auto-retry 2차
    #   실행도 동일하게 보류가 유지된다. 복귀 = 검증된-건강 topology replace(provenance 자동 제거) 또는 `--rebase`.
    if _c2_degraded:
        for _d in _c2_degraded:
            jevent(j, "*", "c2_degraded", "hold",
                   "손상 폴백 복원(%s src=%s·provenance 영속) — 묘비 불확실, 부활 보류(fail-safe)" % (_d["file"], _d["source"]))
        jevent(j, "*", "c2_degraded", "held_roles", "부활 보류 역할: %s" % target_roles)
        save_journal(socket, ticket, j)
        out = {"phoenix_restore": "DEGRADED", "degraded_reason": "c2_corrupt_fallback",
               **_c6_result_fields(c6),
               "degraded": _c2_degraded, "held_roles": target_roles,
               "note": ("retention 파일 손상→폴백 복원(recovered_from 영속)으로 묘비 불확실 — 부활 보류(fail-safe). "
                        "복귀: 검증된-건강 topology replace 또는 `phoenix roster --rebase`.")}
        if print_result:
            print(json.dumps(out, ensure_ascii=False, indent=2))
        return out
    # ★M5/P1-3 회로차단기: '실제 부활 시도(죽은 역할 존재)'에만 기록한다. NOOP(대상 0)은 스폰 시도가
    #   아니므로 카운트하지 않고 오히려 창을 리셋한다 — NOOP 반복이 차단기를 OPEN 시켜 진짜 부활을 막는
    #   오검출(P1-3)을 차단. target 산출 이후로 이동해 "spawn 시도가 있을 때만 기록"(설계 축C4)을 만족.
    if not target_roles:
        log("부활 대상 죽은 역할 0 — restore 무작업(멱등).")
        if not no_breaker:
            breaker_reset(socket)
    elif not no_breaker:
        opened, attempts = breaker_check_and_record(socket)
        if opened:
            log("★M5 회로차단기 OPEN — %ss 내 %d회 부활 시도(임계 %d). 자동 부활 정지." % (
                BREAKER_T, len(attempts), BREAKER_N))
            prop = rollback_proposal(socket)
            out = {"phoenix_restore": "BREAKER_OPEN", "attempts_in_window": len(attempts),
                   **_c6_result_fields(c6),
                   "threshold": BREAKER_N, "window_secs": BREAKER_T,
                   "rollback_proposal": prop,
                   "alert": "정지 후 사람 승인 필요 — 자동 롤백/재부활을 실행하지 않는다."}
            print(json.dumps(out, ensure_ascii=False, indent=2))
            return out
    # ★F-1(리뷰 R1): 구판(미배포 HEAD) 저널의 fresh 예상 레코드를 예상 필드로 이관하고 증거 없는 verify done 을
    #   해제한다 — 이관하지 않으면 종전의 거짓 성공(fresh_fallback+no_session*)이 dedup 을 통해 살아남는다.
    for _r in migrate_f1_journal(j):
        jevent(j, _r, "verify", "revalidate",
               "★F-1 리뷰 R1: 구판 저널의 fresh 예상(fresh_fallback+no_session*)을 fresh_expected 로 이관 — 증거 없는 verify done 해제(재검증)")
    # ★D3: 낡은 fresh 표지 범위 한정 — **migrate 뒤**(이관이 세대 없는 표지를 만들 수 있으므로) ·
    #   dedup(pending) 과 spawn 단계가 이번 부팅 표지를 다시 쓰기 **전**. 이 순서가 이 수리의 핵심이다.
    _fresh_scope_stripped = dict(scope_fresh_markers(j, _ACTIVE_EPOCH))
    for _r, _why in _fresh_scope_stripped.items():
        jevent(j, _r, "verify", "fresh_scope_stripped",
               "★D3: 이번 부팅의 것이 아닌 fresh 표지를 걷어냈다(%s) — 이번 부팅은 이 역할의 판정 재료가 "
               "없다(재검증)" % _why)
    # dedup(P4): 이 티켓 저널에서 이미 verify까지 done 인 역할은 skip
    pending = [r for r in target_roles if not stage_done(j, r, "verify")]
    log("티켓=%s · 대상역할=%s · 이번 진행=%s (완료 skip=%s)" % (
        ticket, target_roles, pending, [r for r in target_roles if r not in pending]))

    # ── spawn 단계(공유): production=cys restore 1회 / surrogate=역할별 stub ──
    role_surface = {}
    fresh_pre = {}   # ★F-1(리뷰 R1b·R3): role → (reason, project_dir, pre_sids | None, predicted) — 스폰 전 세션 재고
    fresh_observed = set()  # ★F-1(리뷰 R3): CLI 가 무 resume 로 띄웠다고 **관측**된 역할(예상 승격 전용)
    resume_mode = {}        # ★F-1(리뷰 R3b): role → 어댑터 resume 효력 판정("effective"|"no_effect"|"unknown")
    forced_sids = {}
    if stub_sids:
        try:
            forced_sids = json.loads(stub_sids)
        except Exception:
            forced_sids = {}
    # 이미 완료(재개)된 역할 먼저 매핑
    for role in pending:
        if stage_done(j, role, "spawn"):
            role_surface[role] = j["roles"][role].get("surface")
            jevent(j, role, "spawn", "skip", "이미 완료 — 재개")

    # ── ★Phase 10: 스폰 완결성(retry-until-full) — 미스폰 역할을 백오프로 재시도한다(DRILL_LIVE_3 cso 3/4 수리).
    #    prod: cys restore 는 idempotent(죽은 역할만 재스폰)이라 재호출로 미스폰 역할만 다시 시도된다.
    #    stub: 역할별 재시도. 스폰 후 settle·회차별 backoff 증가로 동시 경합(부활 폭풍)을 완화한다. ──
    need = [r for r in pending if not stage_done(j, r, "spawn") and r not in role_surface]
    attempt = 0
    # ★R3-2: `cys restore` 상한의 재료 — 회차마다 직전 생존 관측으로 단위 수를 다시 센다(재시도 회차는 침식된
    #   topology 를 읽으므로 단위가 준다). 한 번이라도 상한에 걸리면(rc=124) 이후 회차는 종전 90s(행 의심).
    _units_view = live
    _restore_hang = False
    held_now = set()   # A4578 S1 D2: roles the daemon held at spawn (launch-agent exit 92)
    held_off, said_all = {}, {}   # A4578 S2 r2: role -> the word of `cys restore` that left it alone this run; every word it printed
    resumes = {}   # A5816: role -> [conversation, project folder] `cys restore` said it resumes (not its record's)
    # ★D1: 스폰 **전** 자료는 재시도 회차가 아니라 **이 실행**에 한 번만 찍는다(회차 스냅샷이 덮으면
    #   귀속 판정이 중간 상태를 보고 '새 pane' 을 선언한다). 출처·신뢰·열거는 같은 파싱의 것이다(:1856-1878).
    _d1_pre_prov = _last_liveness_provenance()
    _d1_pre_refs = sorted(_flat_surface_refs(live) or [])
    _d1_pre_reg = {}          # role → (measured, sid, surface_ref) — 스폰 전 좌석 결속 신원 1회 판독
    for _role in need:
        _e = entries.get(_role, {})
        if _e.get("agent") not in RESUME_SEAT_BOUND_AGENTS:
            continue
        _refs = [x["surface"] for x in (live.get(_role) or []) if x.get("surface")]
        if not _refs:
            _d1_pre_reg[_role] = (False, None, None)      # pane 자체가 없었다 — 판독 없음(=증거 없음)
            continue
        _row_before = _surface_status_row(socket, _refs[0])
        _d1_pre_reg[_role] = (isinstance(_row_before, dict) and "registered_session_id" in _row_before,
                              _registered_sid(_row_before), _refs[0])
    while need and attempt <= SPAWN_RETRIES:
        if stub:
            still = []
            for role in need:
                exp = entries.get(role, {}).get("session_id", "")
                observed = forced_sids.get(role, exp)
                ref, msg = spawn_surrogate(socket, role, observed, attempt=attempt)
                if ref:
                    role_surface[role] = ref
                    j["roles"].setdefault(role, {"stages": {}})["surface"] = ref
                    j["roles"][role]["expected_sid"] = exp
                    mark_stage(j, role, "spawn", True, "%s (attempt %d)" % (msg, attempt))
                    jevent(j, role, "spawn", "ok", "%s (attempt %d)" % (msg, attempt))
                else:
                    still.append(role)
                    jevent(j, role, "spawn", "retry" if attempt < SPAWN_RETRIES else "fail",
                           "%s (attempt %d)" % (msg, attempt))
        else:
            # ★F-1(리뷰 R1b): fresh 가 예상되는 역할은 **스폰 전** 세션 재고를 찍는다(재시도 회차에 걸쳐 1회 —
            #   앞 회차가 만든 세션은 관측 대상(살아 있는 좌석)이 아니므로 첫 회차 재고가 기준이다).
            # ★리뷰 R3(codex major): 재고는 **claude 역할 전부**에 찍는다(예상이 False 라도). 실제 기동 모드는
            #   스폰 **뒤**에 CLI 관측 줄로 들어오는데, 그때는 스폰 전 재고를 찍을 수 없기 때문이다(codex 지적).
            #   비용은 역할당 `os.listdir` 1회이고, 재고는 fresh 로 확정된 역할의 저널에만 실린다.
            for role in need:
                if role in fresh_pre:
                    continue
                e = entries.get(role, {})
                if e.get("agent") != "claude":
                    continue          # F-1 범위는 claude 어댑터만(예상·관측 둘 다)
                fe, why = fresh_expected(e)
                pre_dir, pre_sids = session_inventory(e)
                fresh_pre[role] = (why, pre_dir, pre_sids, bool(fe))
                # ★리뷰 R3b(codex major): 어댑터 선언을 **읽었는가**(effective/no_effect) vs **못 읽었는가**
                #   (unknown). 미상은 뒤의 topology 축이 verified 를 내지 못하게 하는 제약이다 —
                #   결측은 값이 아니다(미상을 '재개했다' 로 읽으면 거짓 verified 가 된다).
                resume_mode[role] = resume_arg_effect("claude")[0]
            # ★R3-2: 상한 = `cys restore` 가 **실제로** 세울 단위 수(topology.json + 생존 관측 · run_restore 와 같은
            #   선별) — phoenix 의 need/target 이 아니다(`cys restore` 에는 --roles 필터가 없다).
            _units = _restore_units_now(socket, _units_view, include_master, entries, _tombstones)
            res = spawn_production(socket, need, include_master=include_master,
                                   units=_units, hang_suspected=_restore_hang)
            _restore_hang = _restore_hang or res.get("rc") == 124
            # 관측은 회차를 넘어 누적한다 — 1회차에 fresh 로 뜬 역할이 2회차에야 살아 있는 것으로 관측될 수 있다.
            fresh_observed.update(res.get("fresh_observed") or [])
            jevent(j, "*", "spawn", "ok" if res["rc"] == 0 else "fail",
                   "attempt %d · %s" % (attempt, json.dumps(res, ensure_ascii=False)))
            # A4578 S2 r2 (codex M4, M5): left alone (busy, unreadable, closed; exit 75 without a line = an older cys) = no retry, no fresh start
            said = res.get("outcomes") or {}; said_all.update(said); resumes.update(res.get("resumes") or {})
            held_off.update({r: said.get(r, "busy") for r in need if said.get(r) in ("busy", "unreadable", "closed", "waiting", "held") or (res["rc"] == CYS_RESTORE_EXIT_BUSY and not said)})
            time.sleep(SPAWN_SETTLE)  # surface 등장 정착 대기(readiness 경합 완화)
            live2 = live_role_surfaces(socket)
            _units_view = live2
            still = []
            for role in need:
                if role in held_off:
                    continue   # A4578 S2 M1 (codex r3): left alone, nothing typed - no spawn mark; the next restore of this ticket tries it again
                alive = [s for s in live2.get(role, []) if not s["exited"]]
                if alive:
                    ref = alive[0]["surface"]
                    role_surface[role] = ref
                    j["roles"].setdefault(role, {"stages": {}})["surface"] = ref
                    j["roles"][role]["expected_sid"] = resumes[role][0] if role in resumes else entries.get(role, {}).get("session_id", "")
                    # ★D1: 재개 판정의 입력 — 스폰 전 스냅샷(출처·신뢰·열거·ref 집합) · 스폰 후 ref 집합 ·
                    #   스폰 전 좌석 결속 신원(실측 여부까지) · 프로젝트 디렉터리(F-1 전용 게이트 밖에서).
                    _rr = j["roles"][role]
                    _rr["pre_spawn_snapshot_source"] = _d1_pre_prov["source"]
                    _rr["pre_spawn_snapshot_known"] = _d1_pre_prov["known"]
                    _rr["pre_spawn_snapshot_enumerated"] = _d1_pre_prov["enumerated"]
                    _rr["pre_spawn_surface_refs"] = _d1_pre_refs
                    _rr["post_spawn_surface_refs"] = sorted(_flat_surface_refs(live2) or [])
                    _m, _sid_b, _ref_b = _d1_pre_reg.get(role, (False, None, None))
                    _rr["registered_before_measured"] = bool(_m)
                    _rr["registered_before"] = _sid_b
                    _rr["registered_before_surface"] = _ref_b
                    _rr["surface_ref"] = ref
                    if entries.get(role, {}).get("agent") in RESUME_SEAT_BOUND_AGENTS:
                        _rr["resume_project_dir"] = (resumes[role][1] if role in resumes else fresh_pre[role][1] if role in fresh_pre
                                                      else _session_project_dir(entries.get(role, {})))
                    if role in resume_mode:
                        j["roles"][role]["resume_mode"] = resume_mode[role]
                    # ★F-1(0.14.31 · 리뷰 R1): cys restore 입력상 fresh **예상** — 결과 플래그(fresh_fallback)가 아니라
                    #   `fresh_expected` 에만 기록한다. 성공(outcome 'fresh')은 verify 가 각성 증거로 확정한다.
                    if role in fresh_pre and ((fresh_pre[role][3] and role not in resumes) or role in fresh_observed):
                        why, pre_dir, pre_sids, predicted = fresh_pre[role]
                        if not predicted:
                            # 예상은 '재개' 였는데 CLI 가 무 resume 로 띄웠다 — **관측이 이긴다**(승격 전용).
                            why = "cli_fresh"
                        j["roles"][role]["fresh_expected"] = True
                        j["roles"][role]["fresh_reason"] = why
                        # ★D3: 이 표지가 **어느 부팅의 것인지** 함께 적는다 — 이것이 없으면 다음 실행(같은
                        #   부팅의 재시도 포함)이 자기 표지를 「지난 부팅의 것」으로 걷어낸다. 값은 stage 마킹과
                        #   같은 `_ACTIVE_EPOCH`(이 함수 선두 :2756 에서 확정) — 한 파일에 '이 부팅' 정의를 둘로
                        #   두지 않는다.
                        j["roles"][role]["fresh_epoch"] = _ACTIVE_EPOCH
                        # ★리뷰 R1b: 스폰 전 재고 — verify 의 세션 소유·신선 증거 재료(None = 재고 판정 불가 → 미확정).
                        j["roles"][role]["fresh_pre_dir"] = pre_dir
                        j["roles"][role]["fresh_pre_sids"] = pre_sids
                        jevent(j, role, "spawn", "fresh_expected",
                               "★fresh 각성 예상(F-1·%s): 이어받을 세션 없음 → cys restore 는 무 resume·전문 디렉티브+[RESTORE] 로 기동 — 각성 확정은 verify 의 증거(관문 통과 ∧ 이 기동의 주입 ∧ 좌석 결속 새 세션)로만 · 스폰 전 재고=%s" % (why, "판정불가" if pre_sids is None else len(pre_sids)))
                        log("★F-1 fresh 예상(expected · 결과 아님): role=%s reason=%s → %s" % (role, why, ref))
                    mark_stage(j, role, "spawn", True, "cys restore → %s (attempt %d)" % (ref, attempt))
                else:
                    still.append(role)
        if not still:
            need = []
            break
        attempt += 1
        need = still
        if attempt <= SPAWN_RETRIES:
            backoff = SPAWN_BACKOFF * attempt  # 회차마다 증가(경합 완화)
            log("★완결성 재시도: 미스폰 역할=%s → %d회차(backoff %.1fs)" % (still, attempt, backoff))
            time.sleep(backoff)

    # ── ★Phase 11: 독약 세션 fresh-spawn fallback(§15 · DRILL_LIVE_4 수리) ──
    #    resume(세션핀) 재시도가 소진됐는데도 미스폰인 역할 = 세션이 독약(resume 불가)일 개연. 무한 재시도로
    #    roster 를 막지 않고, 세션핀을 버리고 fresh(무 resume) 재기동으로 '강등'해 부활을 마무리한다.
    #    fresh 는 원 세션 보존이 아니라 새 세션 + 디렉티브/원장 재주입이다(정직: resumed→fresh 전환을 저널에 명시).
    #    fresh 는 최후수단 — resume 성공/재시도 회복은 이 지점에 오지 않는다.
    if need and POISON_FRESH_FALLBACK:
        fresh_still = []
        for role in need:
            exp = entries.get(role, {}).get("session_id", "")
            if stub:
                # fresh stub = 새 세션(원 poison sid 아님)으로 뜬다 — observed≠expected 로 정직 반영.
                fresh_sid = "FRESH-" + _slug(role)
                ref, msg = spawn_surrogate(socket, role, fresh_sid, attempt=attempt, mode="fresh")
            else:
                agent = entries.get(role, {}).get("agent", "claude")
                res = spawn_fresh_production(socket, role, agent, cwd=entries.get(role, {}).get("cwd") or None,
                                             config_dir=entries.get(role, {}).get("claude_config_dir") or None)
                time.sleep(SPAWN_SETTLE)
                alive = [s for s in live_role_surfaces(socket).get(role, []) if not s["exited"]]
                ref = alive[0]["surface"] if alive else None
                msg = "cys launch-agent(fresh·rc=%s) → %s" % (res["rc"], ref or res["out"])
                if res["rc"] == 92:   # A4578 S1 R1: held_login_folder - the seat is held, not failed
                    jevent(j, role, "spawn", "held", "login folder unknown - not started: %s" % res["out"])
                    held_now.add(role)
                    continue
            if ref:
                role_surface[role] = ref
                rr = j["roles"].setdefault(role, {"stages": {}})
                rr["surface"] = ref
                rr["expected_sid"] = exp            # 원 세션핀(독약) 보존 기록 — verify 에서 '보존 실패'로 정직 대조
                rr["fresh_fallback"] = True          # ★정직: resumed→fresh 강등(세션 보존 포기·의도적 전환)
                # ★F-1(0.14.31): 세션 부재 예상과 독약 강등을 구분한다.
                rr["fresh_reason"] = "poison"
                rr["fresh_epoch"] = _ACTIVE_EPOCH    # ★D3: 이 표지를 쓴 부팅(상단 F-1 블록과 같은 규약)
                mark_stage(j, role, "spawn", True, "★fresh 강등(독약 세션): " + msg)
                jevent(j, role, "spawn", "fresh_fallback",
                       "resume %d회 소진→fresh 강등(무 resume 재기동): %s" % (SPAWN_RETRIES, msg))
                log("★독약 세션 fresh 강등: role=%s → %s (resume 불가 → 무 resume 부활)" % (role, ref))
            else:
                fresh_still.append(role)
                jevent(j, role, "spawn", "fail", "fresh 강등도 실패: %s" % msg)
        need = fresh_still

    # 재시도(resume) + fresh 강등 모두 소진 후에도 미스폰인 역할 = 정직 마킹(완결성 판정에서 INCOMPLETE 로 escalation)
    for role in need:
        mark_stage(j, role, "spawn", False, "재시도 %d회 + fresh 강등 소진 후에도 surface 미발견" % SPAWN_RETRIES)
        jevent(j, role, "spawn", "fail", "재시도 %d회 + fresh 강등 소진 — 부활 실패(INCOMPLETE)" % SPAWN_RETRIES)
    save_journal(socket, ticket, j)

    # ── 역할별 하위 단계: ready → resume → reinject → g2_ack → verify ──
    # ★성찰 P10(major): 여기부터는 **토폴로지를 만들지 않는다**(관측 폴링·재주입·재검증뿐) — 그런데 F-1 이
    #   이 구간을 역할당 6회×1.5s(재관측이면 2 pass)로 늘리면서, cysd 가 읽는 `restore.lease` 보유가 역할
    #   수에 비례해 커졌고 그 창에서 시작한 좌석은 `role.reclaim_auto` 가 후보 계산 앞에서 하드 Defer 로
    #   끝나 역할 결합 0(= `external:N` · 감사 §2 에러 2 의 결과)이 됐다. 스폰이 끝났으므로 공유 축을 놓는다.
    #   restore 끼리의 배타는 `restore.run.lock` 이 이 함수 끝까지 잇는다(이중 스폰·후행 쓰기 경합 0).
    #   고지: ②③ 도중에 **이미 Defer 로 끝난** 훅은 이 해제로 되살아나지 않는다 — reclaim 쪽 유계 재시도의 몫.
    _release_shared_restore_lease("spawn 완료 · 이후는 관측/재주입/재검증")
    # A4578 S1 D2 (head S1-R2 final, codex M1): a role the daemon held leaves pending and the judged roles - it neither fails
    #   the run nor gets the later stages; the journal keeps its "held" event and the result lists it.
    pending = [r for r in pending if r not in held_now]
    target_roles = [r for r in target_roles if r not in held_now]
    pending = [r for r in pending if r not in held_off]   # A4578 S2 r2: roles `cys restore` left alone (busy, unreadable, closed)
    target_roles = [r for r in target_roles if r not in held_off]
    for role in pending:
        surface = role_surface.get(role)
        if not surface:
            jevent(j, role, "ready", "fail", "surface 없음 — 하위 단계 skip")
            continue
        # ★리뷰 R2: F-1 fresh 예상 역할은 좌석 결속 신원이 관측 뒤 바뀌었거나(changed) 증거가 귀속되지 않았거나
        #   (evidence_unbound) 재고에 있던 stem(pre_existing · 이전 점유자 stale 등록)이면 되돌린 단계를 같은 실행에서
        #   1회 다시 돈다 — 살아 있는 역할은 다음 restore 의 target 이 아니라 재실행이 재검증 기회가 아니기 때문이다.
        for f1_pass in range(F1_REVERIFY_PASSES):
            f1_retry = None
            # ready
            if not stage_done(j, role, "ready"):
                ok, ev = stage_ready(socket, role, surface, stub)
                mark_stage(j, role, "ready", ok, ev); jevent(j, role, "ready", "ok" if ok else "fail", ev)
                save_journal(socket, ticket, j)
            # resume(observe session · ③ grace 폴링)
            if not stage_done(j, role, "resume"):
                if (not stub) and j["roles"][role].get("fresh_expected"):
                    # ★F-1(리뷰 R1b): fresh 예상 역할은 **좌석 결속** 신원(registered_session_id)만 관측한다 — topology
                    #   재핀(휴리스틱 1회 stash)은 같은 좌석 재기동에서 죽은 세션의 id 를 그대로 돌려줘(stale) grace 를
                    #   즉시 끝내고, 공유 cwd 에서는 타 좌석 세션을 귀속시킬 수 있다(둘 다 fresh 의 증거가 아니다).
                    sid, ev = stage_observe_registered_session(socket, surface,
                                                               pre_sids=j["roles"][role].get("fresh_pre_sids"))
                    j["roles"][role]["observed_sid_source"] = "registered" if sid else None
                elif (not stub) and entries.get(role, {}).get("agent") in RESUME_SEAT_BOUND_AGENTS:
                    # ★D1: 재개 역할도 **좌석 결속** 신원만 관측한다(topology 재핀은 기대값의 출처라 증거가
                    #   아니다). 스폰 전 실측 신원이 핀과 **다를** 때만 그 stem 을 pre_sids 로 넘겨 관측기가
                    #   grace 를 끝까지 쓰게 한다(:2382) — 새 pane 이면 훅이 이미 등록해 첫 시도에 잡힌다.
                    _m, _sid_b, _ref_b = _d1_pre_reg.get(role, (False, None, None))
                    _exp_now = j["roles"][role].get("expected_sid")
                    _pre = ([_sid_b] if (_m and isinstance(_sid_b, str) and _sid_b and _sid_b != _exp_now)
                            else None)
                    sid, ev = stage_observe_registered_session(socket, surface, pre_sids=_pre)
                    # ★D1xD3(헤드 룰링1 BC1): `observed_sid_source` 는 **결함3 표지군**(FRESH_MARKER_KEYS)의
                    #   키이고 그 범위 패스는 **키 존재**만 본다 — F-1 표지 작성기 밖에서 쓰면 fresh_epoch 스탬프가
                    #   없어, 다음 실행의 범위 패스가 걷어내고 D3 가드가 이 판정을 선점한다(모든 재개 역할이
                    #   영구 unverified). 그래서 재개 경로는 **결함1 소유 키**에 적는다(표지군 밖 · 스탬프 불요).
                    j["roles"][role]["resume_observed_source"] = "registered" if sid else None
                elif (not stub) and entries.get(role, {}).get("agent"):
                    # 좌석 결속 채널이 없는 어댑터(codex/gemini) — 있지도 않은 신원을 폴링하지 않는다.
                    sid, ev = None, ("좌석 결속 신원 채널 없음(agent=%s · 데몬 계약) — 관측 생략"
                                     % entries.get(role, {}).get("agent"))
                    j["roles"][role]["resume_observed_source"] = None   # ★D1xD3 BC1: 표지군 밖의 결함1 키
                else:
                    sid, ev = stage_observe_session(socket, surface, stub, role=role)
                j["roles"][role]["observed_sid"] = sid
                mark_stage(j, role, "resume", sid is not None, "observed_sid=%s | %s" % (sid, ev))
                jevent(j, role, "resume", "ok" if sid else "fail", "observed_sid=%s" % sid)
                save_journal(socket, ticket, j)
            # reinject
            if not stage_done(j, role, "reinject") and said_all.get(role) == "unknown":   # A4578 S2 r2 (head D3): 91 is observed, never replayed
                mark_stage(j, role, "reinject", True, "skip: cys restore said its write's outcome is unknown (91), it may still land - observe it: cys read-screen")
            if not stage_done(j, role, "reinject"):
                # ★리뷰 R2(codex): 주입 증거를 **그 순간 좌석에 결속된 세션**에 귀속시킨다 — verify 는 관측 세션·지금 결속·
                #   주입 직후 결속 셋이 같을 때만 fresh 다(세션이 바뀌면 이전 세션의 ACK 로 새 세션을 확정하지 않는다).
                # ★리뷰 R3(codex major): 그래서 주입 **직전** 신원도 읽는다(읽기 전용 status 1왕복). 직전이 미관측이면
                #   그 ACK 는 어느 세션의 것도 아니다 — 등록 전 세션 A 가 답하고 그 사이 B 가 등록하면 직후 읽기는 B 를
                #   주고, 다음 pass 가 A 의 ACK 를 B 의 증거로 채택했다(codex 재현). 직전=직후=관측일 때만 귀속한다.
                f1_bind = (not stub) and bool(j["roles"][role].get("fresh_expected"))
                sid_before = _registered_sid(_surface_status_row(socket, surface)) if f1_bind else None
                ok, ev = stage_reinject(socket, role, surface, stub)
                mark_stage(j, role, "reinject", ok, ev); jevent(j, role, "reinject", "ok" if ok else "warn", ev)
                if f1_bind:
                    sid_after = _registered_sid(_surface_status_row(socket, surface))
                    j["roles"][role]["reinject_sid_before"] = sid_before
                    j["roles"][role]["reinject_sid"] = (sid_before if (sid_before is not None and sid_before == sid_after)
                                                        else None)
                save_journal(socket, ticket, j)
            # g2_ack (best-effort; 실패해도 전진하되 verify에서 정직 라벨)
            if not stage_done(j, role, "g2_ack"):
                ok, ev = stage_g2_ack(socket, role, surface, stub)
                mark_stage(j, role, "g2_ack", ok, ev); jevent(j, role, "g2_ack", "ok" if ok else "degraded", ev)
                save_journal(socket, ticket, j)
            # verify (M9 핵심): observed_sid == expected_sid 이며 비어있지 않아야 VERIFIED
            exp = j["roles"][role].get("expected_sid", "")
            obs = j["roles"][role].get("observed_sid", None)
            fresh_fb = j["roles"][role].get("fresh_fallback", False)
            fresh_exp = j["roles"][role].get("fresh_expected", False)
            # ★Phase 11: fresh 강등(독약 세션)은 fork(오복원)가 아니라 '의도적 세션 폐기 후 재기동'이다.
            # 세션 보존 실패는 정직히 밝히되(verified 아님) 실패(unverified/failed)로 오분류하지 않는다 —
            # 별도 outcome 'fresh' 로 라벨링(원 세션 독약 → 무 resume 부활·디렉티브/원장 재주입).
            if fresh_fb:
                # ★D3: 이번 부팅의 표지라도 **좌석 증거**가 있어야 'fresh' 다(관문에 갇힌 좌석을 성공으로
                #   세지 않는다). 행은 이 분지가 **스스로** 읽는다(아래 elif 의 `row` 는 그 분지 안에서 계산된다).
                #   stub 은 관측할 좌석이 없으므로 종전대로다(아래 elif 와 같은 꼴 · 출하 P11 드릴이 --stub 이다).
                _p11_row = None if stub else _surface_status_row(socket, surface)
                _p11_ok, _p11_why = (True, None) if stub else p11_seat_evidence(_p11_row)
                if not _p11_ok:
                    outcome = "unverified"
                    reason = ("★D3: 이번 부팅의 독약 강등 표지이지만 좌석 증거 미충족(%s) — 'fresh' 로 세지 않는다"
                              "(자기채점 금지). 확인: `cys status --json`(gate_pending·agent_alive·exited)." % _p11_why)
                else:
                    outcome = "fresh"
                    reason = ("★독약 세션 fresh 강등(원 세션 %r unresumable → 무 resume 새 세션 %r·디렉티브/원장 재주입). "
                              "정직: 세션 보존 아님·의도적 전환(fork/오복원 아님·roster 부활 완료)" % (exp, obs))
            elif fresh_exp:
                # ★F-1(0.14.31 · 리뷰 R1 · codex BLOCK): 예상은 결과가 아니다 — 'fresh' 는 **이 기동의 각성 증거**
                #   (관문 통과 gate_pending=null ∧ agent_alive ∧ reinject ack|injected)가 전부 있을 때만. 관문에 갇힌
                #   좌석(주입 0)·주입 실패·큐 전환·구 데몬(gate_pending 키 부재)은 unverified(verify done=False)다.
                why = j["roles"][role].get("fresh_reason", "no_session")
                row = None if stub else _surface_status_row(socket, surface)
                outcome, missing, fev = f1_fresh_verify(j["roles"][role], row)
                j["roles"][role]["fresh_evidence"] = fev
                if outcome == "fresh":
                    reason = ("★fresh 각성 확정(F-1·%s: 이어받을 세션 없음 → 무 resume 새 세션 · 전문 디렉티브+[RESTORE]). "
                              "증거: gate_pending=null ∧ agent_alive ∧ 이 기동의 주입 %s%s ∧ 좌석 결속 새 세션 %r(스폰 전 재고 %d개에 없음·파일 실재). "
                              "정직: 세션 보존 대상 자체가 없었다(fork/오복원 아님 · roster 부활 완료)"
                              % (why, fev["reinject_kind"], "+g2 ack" if fev["g2_ack"] else "", obs,
                                 len(j["roles"][role].get("fresh_pre_sids") or [])))
                else:
                    label = "fork 의심" if fev.get("provenance") == "pre_existing" else "transient"
                    reason = ("★F-1 fresh 예상(%s)이나 증거 미충족(%s · 정직 unverified): %s · 관측 세션=%r. "
                              "자기채점 금지 — `cys status --json`(gate_pending·agent_alive·registered_session_id)·`cys read-screen` 으로 확인"
                              % (why, label, missing, obs))
                    # 관측 전(transient)이면 resume 단계를 되돌려 재실행 시 좌석 결속 신원을 다시 기다린다(게이트 완화 아님).
                    # ★리뷰 R2(codex): 신원이 바뀌었거나(changed) 증거가 귀속되지 않았거나(evidence_unbound) 재고에 있던 stem
                    #   (pre_existing · 이전 점유자 stale 가능)이면 resume 뿐 아니라 reinject·g2_ack 도 되돌린다 — 이전 세션의
                    #   ACK 가 다음 실행에서 새 세션의 증거로 재사용되지 않게. spawn 완료·스폰 전 재고는 보존한다.
                    prov = fev.get("provenance")
                    if prov in F1_REOBSERVABLE and not stub:
                        mark_stage(j, role, "resume", False, "F-1 재관측 대상: %s" % prov)
                    #   주입 시점에 결속 신원이 없었으면(reinject_sid None) 증거는 어느 세션에도 귀속되지 않은 것이라 함께 되돌린다.
                    if (prov in ("changed", "evidence_unbound", "pre_existing")
                            or (prov in F1_REOBSERVABLE and j["roles"][role].get("reinject_sid") is None)) and not stub:
                        for st in ("reinject", "g2_ack"):
                            mark_stage(j, role, st, False, "F-1 증거 무효화(%s · 이전 세션 귀속 증거 재사용 금지)" % prov)
                        j["roles"][role].pop("reinject_sid", None)
                        j["roles"][role].pop("reinject_sid_before", None)
                    # ★리뷰 R2: 살아 있는 역할은 다음 restore 의 target 이 아니므로(선재 의미론) 재관측 기회는 **이 실행 안**에
                    #   있어야 한다 — 되돌린 단계를 같은 실행에서 1회(F1_REVERIFY_PASSES) 다시 돈다(무한 루프 0 · 게이트 완화 0).
                    if prov in F1_REOBSERVABLE and not stub:
                        f1_retry = prov
            elif fresh_scope_guard_fires(j["roles"][role], _ACTIVE_EPOCH):
                # ★D3 가드 — 이 분지의 **첫 조건**이어야 한다(아래 판정 함수보다 먼저). 낡은 표지를 걷어낸
                #   역할은 이번 부팅의 판정 재료가 없으므로, 두 변이 같은 topology 필드를 읽는 핀 비교로
                #   내려보내지 **않는다**(내려보내면 'verified' 가 나와 거짓 VERIFIED 가 된다).
                #   ⛔결함1(핀 동어반복) 수리가 이 가지 위에 쌓인다 — 그 판정 함수는 이 가드 **뒤**에 온다.
                outcome = "unverified"
                reason = ("★D3: 이번 부팅의 것이 아닌 fresh 표지를 걷어냈다(%s) — 이번 부팅은 이 역할의 판정 "
                          "재료가 없다(핀 비교로 성공을 만들지 않는다). 재검증 대상."
                          % j["roles"][role].get("fresh_scope_stripped"))
            else:
                # ★공유 블록 규약(통합 규칙): 결함 3(worker-16)의 가드가 이 else 의 **첫 문장**이고,
                #   결함 1 의 판정은 그 뒤에 온다. 아래 한 줄 호출이 결함 1 의 전부다(가드 삽입이 기계적).
                outcome, reason = _d1_resume_verdict(socket, j, role, surface, exp, obs, stub,
                                                      entries.get(role, {}))
                if (not stub) and outcome == "unverified":
                    _leg = (j["roles"][role].get("resume_evidence") or {}).get("leg")
                    if _leg in RESUME_REOBSERVABLE:
                        # ★gemini r3 minor: 관측 뒤에 들어온 등록을 저널에 반영하고, resume 단계를 **되돌린
                        #   뒤**(:3004 가 non-None sid 로 done 을 찍는다) 재관측 플래그를 세운다(:3066 과 같은 순서).
                        _reg_now = (j["roles"][role].get("resume_evidence") or {}).get("registered_now")
                        if _reg_now:
                            obs = _reg_now
                            j["roles"][role]["observed_sid"] = obs
                        mark_stage(j, role, "resume", False, "D1 재관측 대상: %s" % _leg)
                        f1_retry = _leg
            j["roles"][role]["outcome"] = outcome
            j["roles"][role]["verify_reason"] = reason
            # ★P2-3: verify done 은 outcome 이 verified/fresh(성공 부활)일 때만 True. unverified(transient/fork)는
            #   done=False 로 남겨 다음 restore 사이클이 재검증한다 — 과거처럼 unconditional done=True 로 마킹하면
            #   같은 부트 세대 내내 UNVERIFIED 가 고착(재검증 영구 skip)됐다. dedup(pending)이 이 done 을 본다.
            verify_done = outcome in ("verified", "fresh", "seat_only")   # ★D1: seat_only 도 확정 — 재검증 무한 반복 방지
            mark_stage(j, role, "verify", verify_done,
                       "M9: expected=%r observed=%r → %s (%s)" % (exp, obs, outcome, reason))
            jevent(j, role, "verify", outcome, "expected=%r observed=%r [%s]" % (exp, obs, reason))
            save_journal(socket, ticket, j)
            if f1_retry and f1_pass + 1 < F1_REVERIFY_PASSES:
                jevent(j, role, "verify", "reobserve",
                       "★F-1 리뷰 R2: 좌석 결속 신원 변경/미귀속/stale(%s) — 같은 실행 안에서 1회 재관측·재주입·재검증(pass %d→%d)"
                       % (f1_retry, f1_pass + 1, f1_pass + 2))
                save_journal(socket, ticket, j)
                continue
            break

    # ── M9 정직한 최종 enum ──
    outcomes = {r: j["roles"].get(r, {}).get("outcome", "failed") for r in target_roles}
    # ★리뷰 R2(minor-3): 결과 분할(순수 함수 `f1_result_partition`) — `fresh_roles`(outcome fresh 전부) ⊃
    #   `fresh_fallback_roles`(독약 강등 · Phase11 의 본래 뜻 · 하네스 `poison_downgraded_to_fresh` 가 poison 집합과 등식 대조)
    #   ∪ `f1_roles`(F-1 세션 부재 fresh). unverified 역할은 어느 성공 목록에도 들지 않는다.
    fresh_roles, fresh_reasons, fresh_fallback_roles, f1_roles = f1_result_partition(target_roles, outcomes, j["roles"])
    # ★D1: 최종 enum 은 순수 함수 하나로 — 끝단 순서(종전 all_verified/all_revived/any_unver 3분기) 그대로에
    #   seat_only 한 칸을 더하고 FAILED 팔을 보존한다. Phase11 의 뜻(전원 verified∪fresh 면 roster 는 부활했고,
    #   일부 세션을 보존 못 했으므로 VERIFIED 로 뭉개지 않고 VERIFIED_FRESH 로 구분)은 그 함수가 지킨다.
    final = restore_final_enum({r: outcomes.get(r, "failed") for r in target_roles})
    if final in ("VERIFIED", "VERIFIED_FRESH", "VERIFIED_SEAT_ONLY"):
        breaker_reset(socket)       # 성공 부활(세션 보존 실패·미측정 포함)은 차단기 창 리셋
    if any(word != "waiting" for word in held_off.values()) and final in ("VERIFIED", "VERIFIED_FRESH", "VERIFIED_SEAT_ONLY", "NOOP"):
        final = "LEASE_HELD"   # A4578 S2 r2: a role was left alone - the daemon's one re-check (cysd main.rs lease_recheck) tries it again
    seat_only_roles = sorted(r for r in target_roles if outcomes.get(r) == "seat_only")

    # ── ★Phase 10: readiness 기반 완결성 판정 (프로세스 존재 아닌 실 ready_marker + surface 생존) ──
    #    phoenix_restore(세션 검증 enum)와 직교하는 차원 — '전원 부활했는가'를 정직하게 답한다.
    live_end = live_role_surfaces(socket)
    alive_refs = {s["surface"] for ss in live_end.values() for s in ss if not s["exited"]}

    def _revived_complete(role):
        if not stage_done(j, role, "ready"):  # 실 ready_marker 관측(실응답)만 인정
            return False
        surf = j["roles"].get(role, {}).get("surface")
        return bool(surf) and surf in alive_refs

    incomplete_roles = [r for r in target_roles if not _revived_complete(r)]
    ready_roles = [r for r in target_roles if r not in incomplete_roles]
    # ★SEAT 정직 보고(침묵 성공 금지): 부활을 마쳤는데도 **여전히 빈 좌석**인 역할을 명시한다.
    #   종전엔 '살아있는 것으로 보이는' 역할은 target 에서 빠져 검증조차 안 됐고(09:35 실측), 그 결과
    #   role=master 를 쥔 빈 셸이 있는데도 COMPLETE 가 선언됐다 — 시스템이 자기 실패를 몰랐다.
    #   이제 좌석 사실을 다시 읽어, 비어 있는 역할이 남았으면 그 사실을 verdict 에 싣는다.
    #   (구 데몬은 seat 키가 없어 항상 빈 목록 → 종전 동작과 동일하게 degrade.)
    manual_seats = sorted({
        role for role, ss in live_end.items()
        if role != "-" and any((not s["exited"]) and s.get("seat") == "empty" for s in ss)
    })
    if not target_roles:
        completeness = "NOOP"
    elif not incomplete_roles:
        completeness = "COMPLETE"
    else:
        completeness = "INCOMPLETE"

    honesty = ("★M9: phoenix_restore 값만 신뢰하라. UNVERIFIED/FAILED 는 정상 완료가 아니다 "
               "(자기채점 금지·무출력을 정상으로 해석 금지). 세션 대조가 일치할 때만 VERIFIED. "
               "★완결성: COMPLETE 는 roster 전원이 실 ready_marker 로 응답 가능함을 뜻한다.")
    if completeness == "INCOMPLETE":
        honesty += (" ★INCOMPLETE — 재시도 소진 후에도 미부활 역할=%s. 침묵 성공 금지: "
                    "이 역할들은 실제로 부활하지 않았다(escalation 필요·master/사람 개입)." % incomplete_roles)
    if manual_seats:
        honesty += (" ★빈 좌석 잔존=%s: 이 역할들은 surface(좌석)는 있으나 **에이전트가 앉아 있지 않다**"
                    "(자손 프로세스 0 — 커널 사실). 부활이 아니라 '사람이 그 pane 에서 직접 agent 를 "
                    "실행'해야 채워지는 상태이거나, agent 미상(claim-role 등록 pane)이라 무엇을 띄울지 "
                    "결정론으로 알 수 없는 상태다. 좌석 앞 큐 메시지는 배달 보류(보존)된다 — 침묵 성공 "
                    "아님." % manual_seats)
    # ★F-1(0.14.31): fresh 역할별 사유 공개 — 독약 강등과 보존 대상 부재를 따로 설명한다.
    poison_roles = fresh_fallback_roles
    if poison_roles:
        honesty += (" ★fresh 강등 역할=%s: 원 세션이 독약(resume 불가)이라 무 resume 로 새 세션을 기동하고 "
                    "디렉티브/원장을 재주입했다(세션 보존 실패를 정직히 밝힘 — roster 는 부활 완료). "
                    "독약 세션이 무한 재시도로 roster 를 막지 않게 유한 강등했다(§15·DRILL_LIVE_4)." % poison_roles)
    # ★F-1(0.14.31): 세션 부재로 예상된 fresh 각성은 세션 보존 실패가 아니다.
    if f1_roles:
        honesty += (" ★F-1 fresh 각성 역할=%s: 세션이 없어 fresh 로 각성했다(전문 디렉티브+[RESTORE] · 관문 통과·"
                    "이 기동의 주입 증거 확인) — 세션 보존 실패가 아니라 보존 대상 없음." % f1_roles)
    # ★F-1(리뷰 R1): 예상됐으나 증거로 확정하지 못한 역할은 성공으로 세지 않는다(정직 · UNVERIFIED 방향).
    fresh_expected_roles = [r for r in target_roles if j["roles"].get(r, {}).get("fresh_expected")]
    fresh_unverified_roles = [r for r in fresh_expected_roles if outcomes.get(r) != "fresh"]
    # ★리뷰 R1b: 좌석 결속 세션이 스폰 전 재고에 있던 역할 — 기존 대화 재개(타 역할 세션·stale 신원) 의심. 증명된
    #   타 세션이라 주장하지 않되 fresh 로도 세지 않는다.
    fresh_fork_suspect_roles = [r for r in fresh_unverified_roles
                                if (j["roles"].get(r, {}).get("fresh_evidence") or {}).get("provenance") == "pre_existing"]
    if fresh_unverified_roles:
        honesty += (" ★F-1 fresh 예상이나 **미확정** 역할=%s: 관문 보류·주입 증거 부재·좌석 결속 새 세션 미확인 등으로 "
                    "각성을 확정하지 못했다(unverified · 침묵 성공 금지). `cys status --json` 의 gate_pending·agent_alive·"
                    "registered_session_id 와 `cys read-screen` 으로 확인하라." % fresh_unverified_roles)
    if seat_only_roles:
        honesty += (" ★좌석만 확인된 역할=%s: 이 어댑터는 좌석이 자기 대화 신원을 등록하지 않는다(데몬 "
                    "계약상 registered_session_id=null) — 좌석은 살아 있으나 **같은 대화가 이어졌다는 증거는 "
                    "없다**. 세션 연속성은 미측정이다(통과 아님)." % seat_only_roles)
    if fresh_fork_suspect_roles:
        honesty += (" ★fork 의심 역할=%s: 관측된 좌석 결속 세션이 스폰 전에 이미 있던 파일이다 — fresh 가 아니라 기존 "
                    "대화 재개(타 역할 세션이거나 stale 신원)일 수 있다. 그 좌석의 대화를 확인하고 필요하면 재기동하라."
                    % fresh_fork_suspect_roles)

    result = {
        "phoenix_restore": final,
        "completeness": completeness,          # ★Phase10: readiness 기반 전원 부활 판정
        "incomplete_roles": incomplete_roles,  # ★Phase10: 미부활 역할 정직 명시(침묵 성공 금지)
        "manual_seats": manual_seats,          # ★SEAT: 좌석은 있으나 에이전트 부재(사람 개입 필요) — 정직 명시
        "fresh_fallback_roles": fresh_fallback_roles,  # ★Phase11: 독약 세션→fresh 강등 역할 정직 명시(독약만 · 리뷰 R2)
        # ★F-1(0.14.31): fresh 사유를 역할별로 공개(기존 enum 유지). `fresh_roles` = outcome fresh 전부(독약 ∪ F-1).
        "fresh_roles": fresh_roles,
        "fresh_reasons": fresh_reasons,
        # ★F-1(리뷰 R1): 예상(입력)과 확정(증거)을 따로 공개 — 미확정은 per_role_outcome 에서 unverified 다.
        "fresh_expected_roles": fresh_expected_roles,
        "fresh_unverified_roles": fresh_unverified_roles,
        "fresh_fork_suspect_roles": fresh_fork_suspect_roles,   # ★리뷰 R1b: 스폰 전 재고에 있던 세션(fork 의심)
        # ★D3: 이번 부팅에 걷어낸 낡은 fresh 표지(역할→사유) — 저널 이벤트만으로는 드릴·지원 전사에서 안 보인다.
        "fresh_scope_stripped": _fresh_scope_stripped,
        "seat_only_roles": seat_only_roles,     # ★D1: 좌석은 살았으나 대화 연속성은 미측정(채널 없음)
        "resume_evidence": {r: (j["roles"].get(r, {}).get("resume_evidence") or {})
                            for r in target_roles if j["roles"].get(r, {}).get("resume_evidence")},
        "ready_roles": ready_roles,
        "ticket": ticket,
        "boot_epoch": _ACTIVE_EPOCH,      # ★Phase6: 이 부활이 판정 기준으로 쓴 세대
        "epoch_gate": EPOCH_GATE,
        "backend": "surrogate(stub)" if stub else "production(cys restore)",
        "target_roles": target_roles,
        "held_roles": sorted(held_now),   # A4578 S1 D2
        "held_off": held_off,   # A4578 S2 r2: roles `cys restore` left alone this run, with its word
        "per_role_outcome": outcomes,
        **_c6_result_fields(c6),
        "cys_identity": _CYS_IDENTITY,     # ★gate2: 해석된 cys 의 3중 identity 검증 상태(verified|degraded-unverified|None)
        "journal": journal_path(socket, ticket),
        "honesty_note": honesty,
    }
    # ★M9 계약: 미검증 결과에는 정상완료 주장 문자열을 절대 넣지 않는다(위 dict에도 없음)
    if print_result:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    return result


def cmd_restore(args):
    """CLI 래퍼 — argparse 값을 run_restore 로 전달(본체는 run_restore·deploy 와 공유)."""
    # ★W2 --auto(콜드부트): master 포함 강제. master가 묘비면 observe_and_persist_roster의
    #   tombstone 병합이 roster에서 배제하므로 include_master여도 부활 대상이 되지 않는다
    #   (1급 원칙: 의도삭제>강제부활). raw `cys restore --include-master`도 묘비를 skip(심층방어).
    include_master = args.include_master or getattr(args, "auto", False)
    result = run_restore(
        args.socket, ticket=args.ticket or "default", stub=args.stub,
        no_breaker=args.no_breaker, roles=args.roles,
        include_master=include_master, stub_sids=args.stub_sids,
        print_result=True,
    )
    # ★W1/C1: CLI 진입점에서만 exit 를 방출한다(deploy 의 내부 run_restore 호출은 반환값을 쓰고
    #   자체 _finish 로 exit — 이 경로는 print_result=False 라 여기 오지 않는다). 판정→결정론 exit.
    code = restore_exit_code(result)
    _write_result_file(result, code)
    sys.exit(code)


# main() 이 환경에서 꺼내 둔 결과 채널(없으면 None — 프로세스 안에서 cmd_restore 를 직접 부르는 시험은 환경을 읽는다).
_RESULT_FILE = None


def _write_result_file(result, code):
    """★0.14.56 D3: 데몬이 고른 `PHOENIX_RESULT_FILE` 이 설정됐을 때만 `{"phoenix_restore": <판정>, "exit": <코드>}`
    를 원자적으로 남긴다 — exit 0 하나로는 VERIFIED·NOOP 와 LEASE_HELD(다른 복원이 진행 중이라 물러남)를 데몬이
    가를 수 없기 때문이다. 변수가 없으면(CLI·deploy·사용자 스크립트) 아무것도 하지 않는다. 기록 실패는 exit 를
    바꾸지 않는다 — 데몬은 결과 없음을 '판독 불가'로 읽고 한 번 재확인한다(안전한 쪽)."""
    path = _RESULT_FILE if _RESULT_FILE is not None else os.environ.get("PHOENIX_RESULT_FILE")
    if not path:
        return
    verdict = result.get("phoenix_restore") if isinstance(result, dict) else None
    try:
        _atomic_write_json(path, {"phoenix_restore": verdict, "exit": code})
    except Exception as _e:
        log("결과 파일(PHOENIX_RESULT_FILE=%s) 기록 실패(%s: %s) — 데몬은 결과 없음으로 읽고 재확인한다."
            % (path, type(_e).__name__, _e))


# ------------------------------------------------------------------ plan (0.14.56 · 읽기 전용 계획)
# 데몬이 부팅마다 "지금 복원하면 누구를 띄우는가"를 **아무것도 쓰지 않고** 묻는 진입점. 계산은 restore 와
# 같은 함수(_desired_view · _compute_targets)를 부르고, restore 가 계산 앞에서 하는 효과(락·저널·intent
# 재동기·C6 회수·손상 복구·영속·이벤트)는 하지 않는다. 그 효과가 대상 집합을 줄일 수 있는 상태(W3 intent ·
# W4 손상)와, 입력이 읽히지 않았거나 phoenix 스스로 의심하는 상태(P6–P8)는 'uncertified' 로 올린다 —
# 데몬은 certified 'empty' 에서만 복원을 건너뛴다. 출력은 stdout 의 **정확히 한 줄** `phoenix-plan/1 <JSON>`.

PLAN_FRAME_PREFIX = "phoenix-plan/1 "
PLAN_PROTOCOL = 1
PLAN_OUTCOMES = ("empty", "targets", "uncertified")
PLAN_BASELINE_MAX_BYTES = 64 * 1024      # 데몬의 계획 출력 판독 상한과 같다(r1 §5-2)


def _plan_emit(obj):
    """계획 한 줄 — ensure_ascii 라 줄바꿈·비ASCII 가 이스케이프돼 언제나 한 줄이다."""
    sys.stdout.write(PLAN_FRAME_PREFIX + json.dumps(obj, ensure_ascii=True, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def _plan_read_baseline(path):
    """`--compare-plan F`(훅 앞의 계획 출력) 판독 → (B, reason). B = F.view_roles − F.view_tombstones.
    F 는 정확히 한 개의 유효한 계획 줄(protocol 1 · outcome 세 값 · view_roles/view_tombstones 문자열 목록 ·
    reasons 문자열 목록)을 담아야 한다. 아니면 (None, "compare_baseline_unreadable") — 비교하지 못한 것은 아무것도
    증명하지 않는다. F 자신이 uncertified 사유를 가졌으면(입력이 손상돼 view 가 불완전할 수 있다) (None,
    "compare_baseline_uncertified:<사유>") — 불완전한 기준선으로는 축소를 잡지 못한다(r2 리뷰 gemini1 · CEO 반영)."""
    unreadable = (None, "compare_baseline_unreadable")
    try:
        with open(path, "rb") as f:
            raw = f.read(PLAN_BASELINE_MAX_BYTES + 1)
    except (OSError, TypeError, ValueError):
        return unreadable
    if len(raw) > PLAN_BASELINE_MAX_BYTES:
        return unreadable
    lines = [ln[:-1] if ln.endswith("\r") else ln for ln in raw.decode("utf-8", "replace").split("\n")]
    framed = [ln for ln in lines if ln.startswith(PLAN_FRAME_PREFIX)]
    if len(framed) != 1:
        return unreadable
    try:
        d = json.loads(framed[0][len(PLAN_FRAME_PREFIX):])
    except ValueError:
        return unreadable
    if not isinstance(d, dict):
        return unreadable
    proto = d.get("phoenix_plan")
    if type(proto) is not int or proto != PLAN_PROTOCOL or d.get("outcome") not in PLAN_OUTCOMES:
        return unreadable
    obs = d.get("observed")
    if not isinstance(obs, dict):
        return unreadable

    def _strs(v):
        return isinstance(v, list) and all(isinstance(x, str) for x in v)

    roles, tombs, reasons = obs.get("view_roles"), obs.get("view_tombstones"), d.get("reasons")
    if not (_strs(roles) and _strs(tombs) and _strs(reasons)):
        return unreadable
    if reasons:
        return None, "compare_baseline_uncertified:" + ",".join(reasons)
    return set(roles) - set(tombs), None


def _plan_restore_budget(units):
    """이 view 를 authority 의 `cys restore` 가 치를 예산(D4 · D4-prime 입력) → (outer_s, unit_s, source).
    outer = restore_spawn_timeout_s 의 파생값과 같은 식(max(90, ceil(javis_budget.cys_restore_outer_s(U)))).
    unit = 같은 함수로 잰 U+1 단위와 U 단위의 차 — 호출 시점의 javis_budget 에서 파생한다(리터럴 68.4 아님).
    모듈 결손·스큐면 (90, None, "fallback") — 단위를 모르면 모른다고 적는다(결측은 값이 아니다)."""
    floor = RESTORE_TIMEOUT_FLOOR_S
    u = max(1, int(units or 0))
    b = _budget_mod()
    if b is not None:
        try:
            lo = float(b.cys_restore_outer_s(u))
            hi = float(b.cys_restore_outer_s(u + 1))
            if math.isfinite(lo) and math.isfinite(hi):
                outer = max(floor, int(math.ceil(lo)))
                return outer, max(floor, int(math.ceil(hi))) - outer, "javis_budget"
        except Exception:
            pass
    return floor, None, "fallback"


def _plan_compute(socket, compare_plan=None):
    """계획 본체 — 쓰기 0. 반환 = 계획 JSON(dict). 판정 규칙은 DESIGN-r2 §4-3(P1–P8)."""
    global _LIVENESS_SAMPLES
    _LIVENESS_SAMPLES = 0
    intents = _read_tombstone_intents(socket)
    # restore 와 같은 한 경로. intent 재동기(효과)는 하지 않으므로 절단되지 않은 것으로 보고 멱등 재적용한다.
    roster, tombstones, meta = _desired_view(socket, False, intents, False)
    live, live_known = _live_role_surfaces_checked(socket)
    _requested, _tomb_skipped, targets = _compute_targets(roster, tombstones, live, None)

    reasons = []
    if intents:                                                           # P2 (W3)
        reasons.append("pending_tombstone_intents")
    for _p, _kind in ((desired_roster_path(socket), "desired_roster"),   # P3 (W4)
                      (dept_roster_path(socket), "dept_roster")):
        _st = _roster_file_status(_p)
        if _st == "corrupt":
            reasons.append("retention_corrupt:" + _kind)
        elif _st == "missing" and _kind == "desired_roster" and glob.glob(glob.escape(_p) + ".*"):
            reasons.append("retention_missing:" + _kind)   # 0156-ROSTER: gone, but not a fresh install - the restore must run and say it
        elif _st == "valid" and _recovered_provenance(_p):
            reasons.append("retention_degraded:" + _kind)
    if not live_known:                                                    # P4 (W9)
        reasons.append("liveness_unknown")
    if compare_plan is not None:                                          # P6
        base, why = _plan_read_baseline(compare_plan)
        if why:
            reasons.append(why)
        else:
            shrunk = sorted(r for r in base if r not in roster)
            if shrunk:
                reasons.append("roster_shrunk_across_hook:" + ",".join(shrunk))
            topo_tombs = set(meta["topo_tombs"])
            unproven = sorted(r for r in base if r in tombstones
                              and not (meta["replace"] == "replaced" and r in topo_tombs))
            if unproven:
                reasons.append("tombstoned_across_hook_unproven:" + ",".join(unproven))
    if meta["topology_status"] == "error":                                # P7
        reasons.append("topology_unreadable:state")
    for _g in meta["snapshot_skipped"]:
        reasons.append("topology_unreadable:generation:" + _g)
    if _snapshot_roster_entries is not _SNAPSHOT_ROSTER_ENTRIES:
        # 세대 판독기가 대역이면 파싱 실패 세대 목록을 받지 못한다 — 빈 목록을 '실패 없음'으로 믿지 않는다.
        reasons.append("snapshot_reader_substituted")
    if meta["replace"] == "regress_kept":                                 # P8
        reasons.append("tombstone_rev_regress")
    if meta["_persist"]["c3_refused"]:
        # 한 번의 계획 안에서는 발화할 수 없다(r2 §4-3 C3 행) — 그래도 발화하면 반환 view 가 직전 영속본이라
        # meta 의 replace·topo_tombs 와 어긋난다. 그 논증에 기대지 않고 닫는다.
        reasons.append("c3_refused:" + ",".join(meta["_persist"]["c3_refused"]))

    units = _restore_units_now(socket, live, True, roster, tombstones)
    outer_s, unit_s, budget_src = _plan_restore_budget(units)
    outcome = "targets" if targets else ("uncertified" if reasons else "empty")
    return {"phoenix_plan": PLAN_PROTOCOL, "outcome": outcome, "targets": list(targets), "reasons": reasons,
            "identity": "verified" if _CYS_IDENTITY == "verified" else "degraded-unverified",
            "observed": {"entries": len(roster), "tombstones": len(tombstones), "live_known": bool(live_known),
                         "c6_exited_surfaces": sum(1 for ss in live.values() for s in ss if s.get("exited")),
                         "status_samples": _LIVENESS_SAMPLES,
                         "view_roles": sorted(roster), "view_tombstones": sorted(tombstones),
                         "replace": meta["replace"], "snapshot_skipped": list(meta["snapshot_skipped"]),
                         "restore_units": units, "restore_outer_s": outer_s, "restore_unit_s": unit_s,
                         "restore_budget_source": budget_src}}


def cmd_plan(args):
    """`plan [--compare-plan F]` — exit 0 = 계획을 계산했다(세 outcome 중 하나) · 내부 예외 = 오류 줄 + exit 1.
    identity 계약 거부(exit 6)는 main 의 _resolve_cys(record=False) 에서 이미 났다. 데몬은 0 이 아닌 exit 를
    줄 내용과 무관하게 '계획 없음'으로 읽는다."""
    try:
        plan = _plan_compute(args.socket, getattr(args, "compare_plan", None))
    except Exception as _e:
        _plan_emit({"phoenix_plan": PLAN_PROTOCOL, "outcome": "error", "error": repr(_e)[:300]})
        sys.exit(1)
    _plan_emit(plan)
    sys.exit(0)


# ------------------------------------------------------------------ B1 조정 패스

def cmd_reconcile(args):
    """재기동 시 위임 대장(topology) vs 실측(surface·WORKER_TODO) 대조 → 불일치 보고.
    부활 직후 첫 행동은 '작업 계속'이 아니라 '원장 대조'(§10.4)."""
    socket = args.socket
    # ★Phase 4: 대장 = actual topology 대신 desired 로스터(침식 면역·§12). 관측을 조기 영속.
    roster, tombstones = observe_and_persist_roster(socket)
    live = live_role_surfaces(socket)
    todo = _read_worker_todo()

    # ★codex W2 BLOCKING: 묘비 역할은 roster 엔트리가 보존되므로 여기서 tombstones 대조로 제외 —
    #   의도적 폐역을 'MISSING(부활 필요)'로 오판하지 않는다(엔트리는 untomb 시 부활용으로 보존).
    expected_roles = sorted(r for r in roster.keys() if r not in tombstones)
    alive_roles = [role for role, ss in live.items() if role != "-" and any(not s["exited"] for s in ss)]

    missing = [r for r in expected_roles if r not in alive_roles]           # 대장엔 있는데 죽음
    extra = [r for r in alive_roles if r not in expected_roles]             # 대장에 없는 생존
    # 세션 불일치: 살아있으나 session_id 대조 불가(재기동 후 미검증)
    sid_map = {r: roster[r].get("session_id") for r in expected_roles}

    report = {
        "reconcile": "B1",
        "desired_roster_path": desired_roster_path(socket),
        "tombstones(의도적 폐역)": sorted(tombstones),
        "expected_roles(desired 대장)": expected_roles,
        "alive_roles(실측)": alive_roles,
        "MISSING(대장O/실측X=부활필요)": missing,
        "EXTRA(대장X/실측O=미등록생존)": extra,
        "worker_todo_inflight": todo,
        "expected_session_ids": sid_map,
        "verdict": ("CONVERGED(대장=실측 일치)" if not missing and not extra
                    else "DIVERGED(불일치 — 위 MISSING/EXTRA 처리 필요)"),
        "next_action_note": "MISSING 있으면 phoenix restore, EXTRA 있으면 등록/정리 — 자동 진행 아님(사람/master 판단).",
    }
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return report


def cmd_tombstone(args):
    """의도적 폐역(roster에서 영구 제외) — 상태를 '줄이는' 유일 경로(§12 원칙2). transient 사망과 명시
    폐역을 구분해, 폐역된 대상은 부활/보호 집합에서 빠진다. --dept 면 부서 dept_roster 에 적용(Phase7 대칭)."""
    socket = args.socket
    is_dept = getattr(args, "dept", False)
    name = args.role
    if is_dept:
        # 부서(dept)는 phoenix 소유 dept_roster.json 이 진실(데몬 topology 무관) — 기존 파일 경로 유지.
        roster, tombstones = load_dept_roster(socket)
        path = dept_roster_path(socket)
        if args.remove:
            tombstones.discard(name); action = "폐역 해제(재편입 가능)"
        else:
            # ★codex W2 BLOCKING(dept): 엔트리 보존(pop 금지) — 배제는 소비 시점 tombstones 대조. untomb 즉시 부활.
            tombstones.add(name); action = "폐역(보호집합에서 제외 — 엔트리 보존·untomb 시 부활)"
        _atomic_write_json(path, {"roster": roster, "tombstones": sorted(tombstones), "updated_at": _now()})
        out = {"tombstone": name, "kind": "dept", "action": action, "via": "dept_roster",
               "tombstones": sorted(tombstones),
               "remaining": sorted(r for r in roster.keys() if r not in tombstones)}
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return out
    # ★A-S3: role 폐역은 desired 직접 쓰기 대신 **데몬 RPC 경유**(옵션A 단일 작성자=데몬). RPC 성공=topology 묘비.
    #   실패(데몬 다운타임)=intent 저널 폴백 → observe 가 replace 이전 멱등 적용·데몬 복귀 후 재동기+영속 확인 후 절단.
    rpc_args = ["tombstone", name] + (["--remove"] if args.remove else [])
    r = cys(*rpc_args, socket=socket, timeout=12)
    if getattr(r, "returncode", 1) == 0:
        action = ("폐역 해제(RPC·데몬 topology)" if args.remove else "폐역(RPC·데몬 topology 묘비)")
        out = {"tombstone": name, "kind": "role", "action": action, "via": "daemon-rpc",
               "rpc_out": (getattr(r, "stdout", "") or "").strip()[:200]}
    else:
        _append_tombstone_intent(socket, name, args.remove)
        action = ("폐역 해제(intent 저널·데몬 down)" if args.remove else "폐역(intent 저널·데몬 down)")
        out = {"tombstone": name, "kind": "role", "action": action, "via": "intent-journal",
               "note": "데몬 미도달 — intent 저널 기록. observe 가 replace 이전 멱등 적용·데몬 복귀 후 재동기·영속 확인 후 절단."}
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


def cmd_roster(args):
    """desired 로스터(대장) 현황 — actual topology와 분리된 선언 상태를 노출(§12).
    ★C3: --rebase 면 설명-가능-축소 불변식을 1회 우회해 현재 관측을 강제 수용한다(운영자 명시 재기반)."""
    socket = args.socket
    _rebase = getattr(args, "rebase", False)
    roster, tombstones = observe_and_persist_roster(socket, rebase=_rebase)
    live = live_role_surfaces(socket)
    alive = {r for r, ss in live.items() if r != "-" and any(not s["exited"] for s in ss)}
    topo_roles = sorted(e.get("role") for e in read_topology(socket).get("entries", []) if e.get("role"))
    # ★C2(W3): --rebase 는 dept degraded provenance 도 해제(운영자 명시 재기반).
    dept_roster, dept_tomb = observe_and_persist_depts(socket, rebase=_rebase)  # ★Phase7: 부서도 보호집합에 노출
    out = {
        "desired_roster(선언·침식 면역)": sorted(roster.keys()),
        "tombstones(의도적 폐역)": sorted(tombstones),
        "actual_topology(라이브·침식됨)": topo_roles,
        "alive_now": sorted(alive),
        "dead_by_desired(부활 대상)": sorted(r for r in roster if r not in alive),
        "dept_roster(부서 보호집합·자동 상속)": sorted(dept_roster.keys()),
        "dept_tombstones": sorted(dept_tomb),
        "note": "desired−alive 로 죽은 역할을 판정한다 — topology(actual)가 침식돼도 NOOP 오판이 없다. "
                "부서는 glob∪registry 로 자동 발견돼 dept_roster 에 단조 등재된다(손 배선 0).",
    }
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


def cmd_inherit(args):
    """★Phase 7 자동 보호 상속 primitive: 현재 라이브 노드 role + 발견 부서를 보호집합(rosters)에 능동 포착한다.
    '태어날 때부터 보호' = 노드/부서 창조 시점 또는 주기 reconciler 가 이 명령을 호출하면 손 배선 없이 편입된다.
    단조(관측→박제)·크래시 잔존·명시 tombstone 만 제거. 실 depts.json 무접촉(읽기 전용).
    ※구현 계층 권고: cysd 무변경. 이 primitive 를 (a)launch-agent 후행 훅 또는 (b)`cys schedule` 주기 reconciler 로
      배선하면 창조시점 자동 상속이 완성된다(1회 배선·부서/노드당 손 배선 0)."""
    socket = args.socket
    node_roster, node_tomb = observe_and_persist_roster(socket)
    dept_roster, dept_tomb = observe_and_persist_depts(socket)
    live = live_role_surfaces(socket)
    alive = sorted(r for r, ss in live.items() if r != "-" and any(not s["exited"] for s in ss))
    out = {
        "inherit": "OK",
        "node_roster(보호집합)": sorted(node_roster.keys()),
        "node_tombstones": sorted(node_tomb),
        "alive_nodes_now": alive,
        "dept_roster(보호집합)": sorted(dept_roster.keys()),
        "dept_tombstones": sorted(dept_tomb),
        "note": "노드·부서가 발견 시점에 자동 편입(손 배선 0). 크래시는 roster 잔존=부활 대상. "
                "명시 close-surface/kill→tombstone 만 제거. 실 depts.json 읽기 전용(무접촉).",
    }
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


def _read_worker_todo():
    """워커 todo 미완(- [ ]) 집계(실측 요약). ★복수 워커 정합(2026-07-16): cys todo-path 가
    worker-2 등 역할별 고유 파일(WORKER*_TODO.md)을 만들므로 WORKER_TODO.md 단일 하드코딩을
    글롭 집계로 교체 — 다중 워커 환경에서 잘못된/일부 todo 만 읽는 결함 봉합."""
    rdir = os.path.join(os.environ.get("CYS_PACK_DIR", os.path.join(HOME, ".cys", "pack")),
                        "round")
    files = sorted(glob.glob(os.path.join(rdir, "WORKER*_TODO.md")))
    if not files:
        return {"path": os.path.join(rdir, "WORKER*_TODO.md"), "exists": False}
    open_items = done_items = 0
    per_file, last_section = [], None
    for cand in files:
        try:
            txt = open(cand, encoding="utf-8", errors="replace").read()
        except OSError:
            continue
        o, d = txt.count("- [ ]"), txt.count("- [x]")
        open_items += o
        done_items += d
        secs = re.findall(r"^#\s*(.+)$", txt, re.M)
        if secs:
            last_section = secs[-1][:80]
        per_file.append({"path": cand, "open_items": o, "done_items": d})
    return {"path": files[0] if len(files) == 1 else rdir, "exists": True,
            "open_items": open_items, "done_items": done_items,
            "last_section": last_section, "files": per_file}


# ------------------------------------------------------------------ status

def _protection_grade():
    """★Phase 8: 정직한 보호등급(GREEN/AMBER/RED)을 javis_backup 에서 가져온다(앵커 불요·RED 기본).
    백업 도구가 없거나 실패해도 status 는 죽지 않는다 — 보호 미상은 정직하게 RED 로 보고."""
    try:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import javis_backup
        return javis_backup.protection_status()
    except Exception as e:
        return {"grade": "RED", "reasons": ["보호 상태 산출 불가(%s) — 정직 기본 RED" % type(e).__name__]}


def cmd_status(args):
    socket = args.socket
    home = phoenix_home(socket)
    journals = [f for f in os.listdir(home) if f.startswith("journal-")] if os.path.isdir(home) else []
    bp = breaker_file(socket)
    breaker = json.load(open(bp, encoding="utf-8")) if os.path.exists(bp) else {"attempts": []}
    now = _now()
    recent = [t for t in breaker.get("attempts", []) if now - t <= BREAKER_T]
    st = {
        "phoenix_home": home,
        "boot_epoch": get_boot_epoch(socket),   # ★Phase6: 현재 데몬 세대(하네스가 동일 문자열 취득에 사용)
        "epoch_gate": EPOCH_GATE,
        "journals": journals,
        "breaker_recent_attempts": len(recent),
        "breaker_threshold": "%d회 / %ds" % (BREAKER_N, BREAKER_T),
        "breaker_state": "OPEN(정지)" if len(recent) >= BREAKER_N else "CLOSED(정상)",
        "protection": _protection_grade(),  # ★Phase8: 정직한 백업 보호등급(M2·§11.5)
        "honesty": "이 상태는 자기채점이 아니다 — 부활 라벨은 restore의 M9 verify(세션 대조)로만 VERIFIED. "
                   "protection 등급은 백업/암호화/오프사이트 앵커의 진실만 말한다(무방비=RED, 숨김 없음).",
    }
    print(json.dumps(st, ensure_ascii=False, indent=2))
    return st


# ------------------------------------------------------------------ ⑥ 독립 수동 복원 스크립트

MANUAL_RESTORE_TEMPLATE = r'''#!/bin/bash
# manual_restore.sh — 불사조 '독립 수동 복원' 경로 (M1 출하 조건 · 데몬/hook 비의존 자기완결 평문)
# 자동 부활(cys phoenix/restore)이 불능일 때, 사람이 이 세대 스냅샷 안에서 직접 조직을 재건한다.
# 의존: cys 바이너리 + 같은 폴더의 topology.json 사본. 그 외 어떤 데몬 상태·hook·팩 로직에도 의존하지 않는다.
# ★이 스크립트는 참석(attended) 경로다 — 사람이 읽고 한 줄씩 확인하며 실행한다(§11.1 하한1: 유인 복구는 잠기지 않는다).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
TOPO="$HERE/topology.json"
echo "== 불사조 수동 복원 (세대: $HERE) =="
if [ ! -f "$TOPO" ]; then echo "!! topology.json 없음 — 복원 불가"; exit 1; fi
echo "재건 대상 역할:"; python3 -c "import json,sys;sys.stdout.reconfigure(errors='backslashreplace');[print(' -',e['role'],'/',e.get('agent'),'/ sid',e.get('session_id')) for e in json.load(open('$TOPO', encoding='utf-8'))['entries']]"
echo ""
echo "아래 명령을 한 줄씩 확인 후 실행하라(순차 기동 — 동시 resume 폭주 방지 §10.4):"
python3 - "$TOPO" <<'PY'
import json,sys
sys.stdout.reconfigure(errors='backslashreplace')
t=json.load(open(sys.argv[1], encoding='utf-8'))
for e in t.get('entries',[]):
    role=e['role']; agent=e.get('agent','claude')
    print("cys launch-agent --role %s --agent %s   # 기동 후 각성 확인, 필요시 cys reinject --role %s" % (role, agent, role))
PY
echo ""
echo "★기동 후 첫 행동 = 원장 대조(G2), 작업 재개 아님. 각 노드가 SESSION_STATE/자기 TODO를 읽고 정합 후 대기."
'''


def cmd_gen_manual(args):
    """세대 스냅샷 디렉터리(또는 하네스 지정 위치)에 manual_restore.sh + topology.json 사본 동봉."""
    socket = args.socket
    dest = args.dest or os.path.join(phoenix_home(socket), "generation-manual")
    os.makedirs(dest, exist_ok=True)
    topo = read_topology(socket)
    # topology 사본(수동 경로의 유일 의존물)
    _atomic_write_json(os.path.join(dest, "topology.json"),
                       {"entries": topo.get("entries", []), "updated_at": topo.get("updated_at", 0)})
    sp = os.path.join(dest, "manual_restore.sh")
    with open(sp, "w", encoding="utf-8", newline="\n") as f:  # ★(0.14.48) bash 가 읽는 파일 — 윈도우 텍스트 모드의 \n→\r\n 변환을 끈다(CRLF 면 실행이 깨질 수 있다)
        f.write(MANUAL_RESTORE_TEMPLATE)
    os.chmod(sp, 0o755)
    out = {"manual_restore_script": sp, "topology_copy": os.path.join(dest, "topology.json"),
           "self_contained": True,
           "note": "데몬/hook 비의존 — cys 바이너리 + 이 폴더의 topology.json 만 있으면 사람이 재건 가능(§11.1 하한2 독립성)."}
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


# ------------------------------------------------------------------ M4 쓰기 보호(생성만·적용 금지)

def protected_paths():
    """M4 보호 대상 목록 — ★전부 HOME/config 파생(개인 경로/계정 리터럴 하드코딩 0·모든 사용자 동일 적용).
    사용자 config soul 은 env(CYS_SOUL_PATH 우선, 없으면 CLAUDE_CONFIG_DIR/soul.md)에서 파생한다 — 없으면
    pack soul 만 보호(누구의 개인 config 경로도 소스에 박지 않는다). Phase9 하드코딩 감사 수리."""
    hp = "$HOME/.cys/pack"
    paths = [
        hp + "/agents.json",
        hp + "/bin/javis_phoenix.py",
        hp + "/bin/javis_state_snapshot.py",
        hp + "/bin/javis_backup.py",
        hp + "/directives",
        hp + "/soul.md",
    ]
    soul = os.environ.get("CYS_SOUL_PATH")
    if not soul:
        ccd = os.environ.get("CLAUDE_CONFIG_DIR")
        if ccd:
            soul = os.path.join(ccd, "soul.md")
    if soul and soul not in paths:
        paths.append(soul)  # 사용자 자신의 env 로 해소된 경로(런타임 사용자 데이터·소스 리터럴 아님)
    return paths


def cmd_gen_protect(args):
    """M4 역할기반 쓰기 보호 스크립트 생성. ★기본 DRY-RUN — 라이브 파일에 chflags 를 적용하지 않는다.
    실제 적용은 master 검증 + 소유자(owner) 승인 게이트(§10.3 자기수정 금지) 후 별도 --apply 로만."""
    socket = args.socket
    dest = args.dest or os.path.join(phoenix_home(socket), "phoenix_protect.sh")
    protected = protected_paths()
    body = "#!/bin/bash\n"
    body += "# phoenix_protect.sh — M4 부활 파일 쓰기보호 (워커/리뷰어 쓰기 차단)\n"
    body += "# ★기본 DRY-RUN. 실제 잠금은 반드시 master 검증 + 소유자(owner) 승인 후 './phoenix_protect.sh --apply'.\n"
    body += "# 해제(uchg 제거)는 GUI+sudo 물리 참석 경로에서만, 즉시 기록·RED(§11.1 하한2 참석성).\n"
    body += "set -u\nMODE=\"${1:-dry-run}\"\n"
    body += "FILES=(\n" + "\n".join('  "%s"' % p for p in protected) + "\n)\n"
    body += '''for f in "${FILES[@]}"; do
  ff=$(eval echo "$f")
  if [ "$MODE" = "--apply" ]; then
    echo "[apply] chflags uchg $ff"; chflags uchg "$ff" 2>/dev/null || echo "  (실패/부재: $ff)"
  else
    echo "[dry-run] would: chflags uchg $ff  (PreToolUse hook + uchg — 지금은 적용 안 함)"
  fi
done
echo "※ hook 사망=조용한 해제 방향이므로 hook 생존을 신뢰 원장의 감시 항목에 포함할 것(§11.2 meta-drill)."
'''
    with open(dest, "w", encoding="utf-8") as f:
        f.write(body)
    os.chmod(dest, 0o755)
    out = {"protect_script": dest, "applied": False, "mode": "dry-run",
           "note": "라이브 파일에 잠금을 적용하지 않았다(이 티켓=적용 금지). master 검증 후 별도 --apply."}
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


# ------------------------------------------------------------------ ③ launchd 관리 무결성 (Phase 11)
# 재부팅 자동기동(KeepAlive·RunAtLoad)의 토대 = launchd 등록이 intact 여야 한다. 드릴/복원 절차가 데몬을
# unload(bootout) 하면 '복원까지' 보장해야 하는데, 지금은 관리 상태(등록됨 vs 고아)를 점검·assert 할
# primitive 가 없다. 이 절이 그 primitive 를 더한다:
#   · launchd_status(label): managed(로드+KeepAlive/RunAtLoad intact) / orphan(프로세스는 살아있으나 관리 밖·
#     재부팅 자동기동 안 됨) / unmanaged(로드 자체 없음) 를 분류. ★읽기 전용(launchctl list/print)만 —
#     라이브 데몬을 재시작·변경하지 않는다.
#   · launchd_ensure(label, plist): 미관리/고아면 bootstrap 으로 재등록해 관리 상태를 '복원까지 보장'.
# 격리·결정론: PHOENIX_LAUNCHCTL 로 fake launchctl 을 주입하면 실 launchctl 무접촉으로 드릴이 돈다.

def _launchctl_bin():
    return os.environ.get("PHOENIX_LAUNCHCTL") or "launchctl"


def _launchctl(*args, timeout=10):
    try:
        return _run_decoded([_launchctl_bin()] + [str(a) for a in args], _dec_any, timeout=timeout)
    except Exception as e:
        class _R:
            returncode = 127
            stdout = ""
            stderr = str(e)
        return _R()


def launchd_status(label, running_pid=None):
    """label 의 launchd 관리 상태를 분류한다(읽기 전용). running_pid 가 주어지면 '프로세스는 사는데 관리 밖'
    (orphan)을 구분한다. 반환: {label, loaded, keepalive, runatload, state, evidence}.
      state = managed   : launchctl list 에 존재(로드됨) — 재부팅 자동기동 가능(KeepAlive/RunAtLoad 확인)
              orphan    : 로드 안 됨 + 프로세스는 살아있음(running_pid) — 재부팅되면 안 뜸(관리 이탈)
              unmanaged : 로드 안 됨 + 프로세스도 없음(등록 자체 부재)."""
    r = _launchctl("list", label, timeout=8)
    loaded = (r.returncode == 0)
    out = (r.stdout or "")
    # print 로 KeepAlive/RunAtLoad intact 여부 확인(가능한 경우 — 재부팅 자동기동 토대 키). 부재 시 None.
    keepalive = runatload = None
    if loaded:
        pr = _launchctl("print", "gui/%d/%s" % (os.getuid(), label), timeout=8)
        blob = (pr.stdout or "") + out
        if "KeepAlive" in blob:
            keepalive = "KeepAlive" in blob      # 로드된 plist 에 키 존재 = intact(값 형식은 launchctl 버전차)
        if "RunAtLoad" in blob:
            runatload = "RunAtLoad" in blob
    if loaded:
        state = "managed"
    elif running_pid:
        state = "orphan"
    else:
        state = "unmanaged"
    return {"label": label, "loaded": loaded, "keepalive": keepalive, "runatload": runatload,
            "state": state, "evidence": ("launchctl list rc=%s" % r.returncode)}


def launchd_ensure(label, plist, running_pid=None):
    """관리 무결성 '복원까지 보장': 미관리/고아면 bootstrap(재등록)해 managed 로 되돌린다.
    ★이미 managed 면 무작업(멱등). plist 미존재면 재등록 불가 → 정직히 실패 사유 반환(침묵 성공 금지)."""
    before = launchd_status(label, running_pid=running_pid)
    if before["state"] == "managed":
        return {"ensured": True, "action": "noop(이미 managed)", "before": before, "after": before}
    if not plist or not os.path.exists(plist):
        return {"ensured": False, "action": "재등록 불가(plist 부재)", "plist": plist,
                "before": before, "after": before,
                "note": "복원 실패를 숨기지 않는다 — plist 경로 없이는 launchd 재등록 불가."}
    dom = "gui/%d" % os.getuid()
    r = _launchctl("bootstrap", dom, plist, timeout=12)
    after = launchd_status(label, running_pid=running_pid)
    return {"ensured": after["state"] == "managed", "action": "bootstrap %s %s (rc=%s)" % (dom, plist, r.returncode),
            "before": before, "after": after}


def cmd_launchd_status(args):
    out = supervisor_status(args.label, running_pid=args.pid)
    out["honesty"] = ("managed=재부팅/로그온 자동기동 토대 intact · orphan=프로세스는 살아있으나 관리 이탈(재부팅되면 안 뜸) · "
                      "unmanaged=등록 부재. 읽기 전용(mac launchctl list/print · win schtasks /Query) — 데몬을 재시작·변경하지 않는다.")
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


def cmd_launchd_ensure(args):
    out = supervisor_ensure(args.label, args.plist, running_pid=args.pid)
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return out


# ------------------------------------------------------------------ supervisor 추상화(플랫폼 감독자)
# S1(Windows 패리티): 재부팅/로그온 자동기동 토대의 '관리 상태'와 '재시작'을 플랫폼 중립으로 얇게 감싼다.
#   · macOS: 기존 launchd_* 함수를 그대로 위임(무변경 동작 보장 — launchctl 경로·fake launchctl drill 불변).
#   · Windows: schtasks(작업 스케줄러) 기반. supervisor_status=schtasks /Query, supervisor_ensure=`cys daemon install`
#     (기존 Rust 로직 재사용 — schtasks 직접 조립 금지), 재시작=identify→taskkill /T /F→파이프 해제 폴링→재기동 유발.
# ★Windows 작업은 RestartOnFailure(PT1M×10 · cys.rs cysd_task_xml)로 사망 시 다시 뜬다(구버전 등록은 없음). 재기동 유발은
#   managed 면 `schtasks /Run`, 비관리/실패면 `cys daemon start`(A4578 A5: 클라이언트 명령은 데몬을 띄우지 않는다).

def _schtasks(*args, timeout=10):
    try:
        return _run_decoded(["schtasks"] + [str(a) for a in args], _dec_any, timeout=timeout)
    except Exception as e:
        class _R:
            returncode = 127
            stdout = ""
            stderr = str(e)
        return _R()


def _schtasks_has_restart_on_failure(task):
    """schtasks /Query /XML 에 RestartOnFailure 존재 여부(=진짜 KeepAlive 켜짐 · Rust cys daemon install 이 심는 XML).
    ★null 바이트 제거로 UTF-16/UTF-8 출력 모두에서 ASCII 태그를 안정 검출(UTF-16LE 는 ASCII 사이에 0x00 이 낀다)."""
    try:
        r = subprocess.run(["schtasks", "/Query", "/TN", task, "/XML"], capture_output=True, timeout=8)
        raw = (r.stdout or b"").replace(b"\x00", b"")
        return b"RestartOnFailure" in raw
    except (subprocess.TimeoutExpired, FileNotFoundError, OSError):
        # ★C4: 타임아웃/도구부재는 '검출 실패' = 보수적으로 False(KeepAlive 미확인 → 경고 경로). 정직 강등.
        return False
    except Exception:
        return False


def _schtasks_status(task, running_pid=None):
    """schtasks 등록 상태 분류(읽기 전용) — launchd_status 의 Windows 대응.
      managed   : `schtasks /Query /TN <task>` 존재(등록됨) — 로그온 자동기동 토대 intact
      orphan    : 미등록 + 프로세스는 살아있음(running_pid) — 로그온 시 자동기동 안 됨(관리 이탈)
      unmanaged : 미등록 + 프로세스도 없음(등록 자체 부재).
    ★keepalive: 등록됐고 XML 에 RestartOnFailure(진짜 KeepAlive·사망 시 자동 재기동)가 있으면 True, 없으면 False
      (구버전 install=ONLOGON 만·재기동 없음). launchd_status(keepalive) 계약과 대칭."""
    r = _schtasks("/Query", "/TN", task, timeout=8)
    registered = (getattr(r, "returncode", 1) == 0)
    if registered:
        state = "managed"
    elif running_pid:
        state = "orphan"
    else:
        state = "unmanaged"
    keepalive = _schtasks_has_restart_on_failure(task) if registered else False
    return {"label": task, "loaded": registered, "keepalive": keepalive, "runatload": registered,
            "state": state, "supervisor": "schtasks",
            "evidence": "schtasks /Query /TN %s rc=%s restart_on_failure=%s" % (task, getattr(r, "returncode", None), keepalive)}


def _schtasks_ensure(task, running_pid=None):
    """미관리/고아면 `cys daemon install`(기존 Rust schtasks 등록 로직 재사용)로 managed 복원. 멱등(이미 managed=noop).
    ★schtasks XML 직접 조립 금지 — Rust 단일 소스(cys daemon install)만 사용."""
    before = _schtasks_status(task, running_pid=running_pid)
    if before["state"] == "managed":
        return {"ensured": True, "action": "noop(이미 등록)", "before": before, "after": before}
    r = cys("daemon", "install", socket=None, timeout=30)
    after = _schtasks_status(task, running_pid=running_pid)
    return {"ensured": after["state"] == "managed",
            "action": "cys daemon install rc=%s" % getattr(r, "returncode", None),
            "out": (getattr(r, "stdout", "") or getattr(r, "stderr", "") or "").strip()[:300],
            "before": before, "after": after}


def _win_identify_daemon_pid(socket):
    """cys identify 결과 최상위 daemon_pid(handlers.rs system.identify) 획득 — taskkill 대상 pid.
    ★데몬 생존 중에만 호출한다(kill 전). 획득 실패 시 None(호출측이 kill 생략하고 재기동만 시도)."""
    r = cys("identify", socket=socket, timeout=8)
    txt = getattr(r, "stdout", "") or ""
    i = txt.find("{")
    if i < 0:
        return None
    try:
        d = json.loads(txt[i:])
    except Exception:
        return None
    pid = d.get("daemon_pid")
    if isinstance(pid, int):
        return pid
    for k in ("result", "caller"):  # 버전차 방어(감쌈 가능성)
        v = d.get(k)
        if isinstance(v, dict) and isinstance(v.get("daemon_pid"), int):
            return v["daemon_pid"]
    return None


def _win_restart_daemon(socket, timeout):
    """Windows 재시작 프리미티브(launchd kill 대역): identify→taskkill /T /F→★파이프 해제 폴링→재기동 유발.
    공통 pong+boot-epoch delta 확증은 호출자(_deploy_restart)가 담당(플랫폼 무관). 반환 dict 는 res 에 병합된다.
    ★파이프 해제 폴링(socket_death): named pipe first_pipe_instance(true) 단일인스턴스 경합 회피 —
      새 cysd 가 bind 하기 전에 기존 데몬이 파이프를 놓을 때(ping 무응답)까지 기다린 뒤 재기동을 유발한다
      (즉시 respawn vs 파이프 해제 race). taskkill /F 는 프로세스를 강제 종료하고 OS 가 종료 시 파이프 인스턴스를 파괴한다."""
    sdst = _schtasks_status(SUPERVISOR_LABEL)
    res = {"label": SUPERVISOR_LABEL, "supervisor_before": sdst}
    pid = _win_identify_daemon_pid(socket)
    res["daemon_pid"] = pid
    if pid:
        try:
            kr = _run_decoded(["taskkill", "/PID", str(pid), "/T", "/F"], _dec_any, timeout=15)
            res["taskkill_rc"] = kr.returncode
            res["taskkill_out"] = ((kr.stdout or "") + (kr.stderr or "")).strip()[:200]
        except Exception as e:
            res["taskkill_rc"] = 127
            res["taskkill_out"] = str(e)[:200]
    else:
        res["taskkill_rc"] = None
        res["taskkill_out"] = "cys identify 로 daemon_pid 미획득 — kill 생략(재기동만 시도)"
    # ★파이프 해제(소켓 소멸) 폴링 — 재기동 유발 전 필수(단일인스턴스 경합 회피). ping 은 autostart 안 함(안전 프로브).
    death = False
    t0 = time.time()
    while time.time() - t0 < min(8, timeout):
        pr = cys("ping", socket=socket, timeout=4)
        if not (getattr(pr, "returncode", 1) == 0 and "pong" in (getattr(pr, "stdout", "") or "")):
            death = True
            break
        time.sleep(0.3)
    res["socket_death_observed"] = death
    # ★재기동 유발: managed=schtasks /Run(등록 태스크 기동) · 비관리/실패=`cys daemon start` (A4578 A5: no other client
    #   starts a daemon; it registers the task if missing, runs it, or makes the one direct start, and waits).
    if sdst.get("state") == "managed":
        rr = _schtasks("/Run", "/TN", SUPERVISOR_LABEL, timeout=10)
        res["retrigger"] = "schtasks /Run /TN %s rc=%s" % (SUPERVISOR_LABEL, getattr(rr, "returncode", None))
        if getattr(rr, "returncode", 1) != 0:  # /Run 실패 시 폴백
            lr = cys("daemon", "start", socket=socket, timeout=30)
            res["retrigger"] += " → 폴백 cys daemon start rc=%s" % getattr(lr, "returncode", None)
    else:
        lr = cys("daemon", "start", socket=socket, timeout=30)
        res["retrigger"] = "cys daemon start rc=%s" % getattr(lr, "returncode", None)
    return res


def supervisor_status(label, running_pid=None):
    """플랫폼 감독자 관리 상태(재부팅/로그온 자동기동 토대). mac=launchd_status · win=_schtasks_status.
    반환 dict 의 state(managed/orphan/unmanaged) 계약은 양 플랫폼 동일(deploy 게이트가 이 필드만 본다)."""
    if IS_WINDOWS:
        return _schtasks_status(label, running_pid=running_pid)
    return launchd_status(label, running_pid=running_pid)


def supervisor_ensure(label, plist=None, running_pid=None):
    """미관리/고아면 managed 복원(멱등). mac=launchd_ensure(bootstrap) · win=_schtasks_ensure(cys daemon install)."""
    if IS_WINDOWS:
        return _schtasks_ensure(label, running_pid=running_pid)
    return launchd_ensure(label, plist, running_pid=running_pid)


# ------------------------------------------------------------------ deploy (Phase 3)
# 설계 §9.4-3 · §10.1 전환 절차 · §11.3 M1(단일 게이트·quiescent→스냅샷→적용→재시작→부활→drill 기록 일체형·
#   생략 불가) · §11.1 하한2①(독립 수동 경로 동봉) · §14~16(DRILL_LIVE_3~5 교훈).
# deploy 자체가 데몬 재시작 = 전멸·부활 이벤트다(§10.1). 그 재시작을 첫 실전 drill 로 기록하고, 자동 부활
#   실패 대비 독립 수동 runbook 을 세대 스냅샷에 동봉한다(집행 계층 비의존). 단계는 P4 저널 상태머신으로
#   기록·재개하며(restore 와 동일 프리미티브 재사용·코드 복제 금지), 판정은 M9 정직 enum + 결정론 exit code.

# launchd 계열(라이브 재시작 경로) — src/launchd.rs 단일 소스(LAUNCHD_LABEL·plist 경로)와 정합.
LAUNCHD_LABEL = "com.cysjavis.cysd"
# supervisor 레이블 — mac=launchd label · win=schtasks 태스크명 'cysd'(Rust cys.rs DaemonAction TASK 와 정합).
#   PHOENIX_SUPERVISOR_LABEL 오버라이드: 격리 스모크가 글로벌 'cysd' 태스크와 분리(예: 존재하지 않는 테스트 태스크명
#   → schtasks 미등록=unmanaged → 재기동 유발이 커스텀 파이프의 cys list lazy-spawn 경로를 타게 함·교차오염 0).
SUPERVISOR_LABEL = os.environ.get("PHOENIX_SUPERVISOR_LABEL") or ("cysd" if IS_WINDOWS else LAUNCHD_LABEL)


def _launchd_plist_path():
    """~/Library/LaunchAgents/com.cysjavis.cysd.plist — src/launchd.rs plist_path() 와 동일 규약.
    launchd 재등록(launchd_ensure)의 소스. 부재하면 재등록 불가(정직 실패)."""
    return os.path.join(HOME, "Library", "LaunchAgents", LAUNCHD_LABEL + ".plist")

# deploy 단계(P4 저널) — 순서 고정. quiescent→스냅샷→적용→재시작→부활→판정(M1 일체형·생략 불가).
DEPLOY_STAGES = ["preflight", "quiescent", "snapshot", "apply", "restart", "restore", "verdict"]


def deploy_journal_path(socket, ticket):
    return os.path.join(phoenix_home(socket), "deploy-journal-%s.json" % _slug(ticket))


def load_deploy_journal(socket, ticket):
    p = deploy_journal_path(socket, ticket)
    if os.path.exists(p):
        try:
            return json.load(open(p, encoding="utf-8"))
        except Exception:
            # ★C2 2단계 보조상태(W3): deploy 저널도 재개 캐시(비 retention) — 손상 시 격리+경고 후 fresh.
            isolated = _isolate_corrupt(p)
            log("★C2 보조상태: deploy journal(%s) 손상 — 격리(%s) 후 fresh 시작." % (ticket, isolated))
    return {"ticket": ticket, "stages": {}, "events": [], "created": _now()}


def save_deploy_journal(socket, ticket, j):
    _atomic_write_json(deploy_journal_path(socket, ticket), j)


def _dmark(j, stage, status, evidence="", **extra):
    """deploy 저널 단계 마킹(P4). epoch(재개 세대 기준)·runbook 등 재개에 필요한 최소 필드를 extra 로 첨부."""
    ent = {"status": status, "ts": _now(), "evidence": str(evidence)[:800]}
    ent.update(extra)
    j["stages"][stage] = ent
    j["events"].append({"ts": _now(), "stage": stage, "status": status, "msg": str(evidence)[:300]})


def _render_deploy_runbook(roster):
    """★하한2① 독립 수동 복원 runbook(MANUAL_RESTORE.sh) — 집행 계층(phoenix/데몬/hook) 비의존 자기완결 평문.
    cys 바이너리 + launchctl 만으로 사람이 그대로 복사-실행. 현재 로스터를 반영해 launchd 재기동 토대 복원 +
    역할별 순차 launch-agent + reinject 를 나열(§11.1 하한2 독립성 · §10.4 첫 행동=원장 대조)."""
    lines = [
        "#!/bin/bash",
        "# MANUAL_RESTORE.sh — 불사조 deploy '독립 수동 복원' 경로 (M1 출하 조건 · §11.1 하한2 독립성)",
        "# 자동 부활(cys phoenix)이 불능일 때, 사람이 이 스냅샷 세대 안에서 직접 조직을 재건한다.",
        "# 의존: cys 바이너리 + launchctl 만 — phoenix/데몬/hook 등 집행 계층 로직에 의존하지 않는다(자기완결 평문).",
        "# ★참석(attended) 경로 — 사람이 한 줄씩 확인하며 실행(§11.1 하한1: 유인 복구는 어떤 상태에서도 잠기지 않는다).",
        "set -u",
        'HERE="$(cd "$(dirname "$0")" && pwd)"',
        'U="$(id -u)"',
        'LABEL="%s"' % LAUNCHD_LABEL,
        'PLIST="$HOME/Library/LaunchAgents/%s.plist"' % LAUNCHD_LABEL,
        'echo "== 불사조 수동 복원 (deploy runbook · 세대 $HERE) =="',
        "",
        "# 1) 데몬 launchd 관리·재부팅 자동기동 토대 복원(KeepAlive/RunAtLoad — §15 발견3 관리 무결):",
        'if [ -f "$PLIST" ]; then',
        '  launchctl bootstrap "gui/$U" "$PLIST" 2>/dev/null || echo "  (이미 로드됐거나 bootstrap 실패 — launchctl print gui/$U/$LABEL 로 확인)"',
        '  launchctl kickstart -k "gui/$U/$LABEL" 2>/dev/null || true',
        "else",
        '  echo "  !! plist 부재($PLIST) — cys daemon install 로 재생성 후 재시도"',
        "fi",
        'echo "데몬 소켓 응답 대기..."; for i in $(seq 1 120); do cys ping 2>/dev/null | grep -q pong && { echo "  pong OK"; break; }; sleep 0.5; [ "$i" = 120 ] && echo "  60초 동안 응답 없음 — cys daemon start 로 다시 기동하라"; done',
        "",
        "# 2) 역할별 노드 순차 재기동(동시 resume 폭주 방지 §10.4 — 한 줄씩 확인 후 실행):",
    ]
    for role in sorted(roster.keys()):
        agent = (roster.get(role) or {}).get("agent") or "claude"
        lines.append('cys launch-agent --role %s --agent %s   # 각성 확인 후: cys reinject --role %s'
                     % (role, agent, role))
    lines += [
        "",
        'echo "★기동 후 첫 행동 = 원장 대조(G2), 작업 재개 아님(§10.4). 각 노드가 SESSION_STATE/자기 TODO 정합 후 대기."',
        'echo "※ 이 폴더의 topology.json(세대 스냅샷 사본)에 역할·세션 상세가 있다 — 참조용."',
        "",
    ]
    return "\n".join(lines) + "\n"


def _render_deploy_runbook_ps1(roster):
    """★Windows 독립 수동 복원 runbook(MANUAL_RESTORE.ps1) — 집행 계층(phoenix/데몬/hook) 비의존 자기완결 평문 PowerShell.
    cys.exe + schtasks(작업 스케줄러)만으로 사람이 그대로 실행: 로그온 자동기동 토대 재등록 → cys daemon start 로 데몬 기동
    → cys ping 대기 → 역할별 순차 launch-agent + reinject 나열(§11.1 하한2 독립성 · §10.4 첫 행동=원장 대조).
    A4578 A5: 클라이언트 명령(cys list 등)은 데몬을 띄우지 않는다(exit 69) — 기동은 `cys daemon start` 하나다
    (작업이 없으면 등록·실행, 안 되면 직접 기동 1회, 응답 대기)."""
    lines = [
        "# MANUAL_RESTORE.ps1 — 불사조 deploy '독립 수동 복원' 경로 (Windows · M1 출하 조건 · §11.1 하한2 독립성)",
        "# 자동 부활(cys phoenix)이 불능일 때, 사람이 이 스냅샷 세대 안에서 직접 조직을 재건한다.",
        "# 의존: cys.exe + schtasks 만 — phoenix/데몬/hook 등 집행 계층 로직에 의존하지 않는다(자기완결 평문).",
        "# ★참석(attended) 경로 — 사람이 한 줄씩 확인하며 실행(§11.1 하한1: 유인 복구는 어떤 상태에서도 잠기지 않는다).",
        "$ErrorActionPreference = 'Continue'",
        "$Here = Split-Path -Parent $MyInvocation.MyCommand.Path",
        "$Task = '%s'" % SUPERVISOR_LABEL,
        'Write-Host "== 불사조 수동 복원 (deploy runbook · Windows · 세대 $Here) =="',
        "",
        "# 1) 데몬 로그온 자동기동 토대(작업 스케줄러) 재등록(§15 발견3):",
        "schtasks /Query /TN $Task 2>$null | Out-Null",
        "if ($LASTEXITCODE -ne 0) {",
        '  Write-Host "  작업 스케줄러 미등록 → cys daemon install"; cys daemon install',
        "} else {",
        '  Write-Host "  (이미 등록됨) schtasks /Run 으로 기동 시도"; schtasks /Run /TN $Task 2>$null | Out-Null',
        "}",
        "",
        "# 2) 데몬 기동(cys daemon start — 이미 응답하면 그대로 둔다; cys list 는 데몬을 띄우지 않는다) + named pipe 응답 대기:",
        "cys daemon start",
        'Write-Host "데몬 named pipe 응답 대기..."',
        "for ($i = 0; $i -lt 40; $i++) { if ((cys ping 2>$null) -match 'pong') { Write-Host '  pong OK'; break }; Start-Sleep -Milliseconds 500 }",
        "",
        "# 3) 역할별 노드 순차 재기동(동시 resume 폭주 방지 §10.4 — 한 줄씩 확인 후 실행):",
    ]
    for role in sorted(roster.keys()):
        agent = (roster.get(role) or {}).get("agent") or "claude"
        lines.append("cys launch-agent --role %s --agent %s   # 각성 확인 후: cys reinject --role %s"
                     % (role, agent, role))
    lines += [
        "",
        "Write-Host '★기동 후 첫 행동 = 원장 대조(G2), 작업 재개 아님(§10.4). 각 노드가 SESSION_STATE/자기 TODO 정합 후 대기.'",
        "Write-Host '※ 이 폴더의 topology.json(세대 스냅샷 사본)에 역할·세션 상세가 있다 — 참조용.'",
        "",
    ]
    return "\n".join(lines) + "\n"


def _deploy_snapshot(socket, roster):
    """세대 스냅샷 + ★하한2① 독립 수동 runbook 동봉. 라이브=~/.cys/state-generations + default_sources(전 L1 선언상태),
    격리(--socket 하네스)=<phoenix_home>/state-generations + 소켓 상태 디렉터리의 L1 파일(자동 격리·hermetic)."""
    import io
    import contextlib
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    try:
        import javis_state_snapshot as _snap
    except Exception as e:
        return {"ok": False, "error": "javis_state_snapshot import 실패: %s" % e}
    sd = state_dir_for(socket)
    if sd == LIVE_STATE:
        gen_root = os.path.join(HOME, ".cys", "state-generations")
        sources = None  # default_sources() — 전 L1 선언상태(topology/schedule/autopilot/부서/원장/기억)
    else:
        gen_root = os.path.join(phoenix_home(socket), "state-generations")
        cand = [os.path.join(sd, b) for b in ("topology.json", "schedule_state.json", "autopilot.json", "event.seq")]
        sources = [s for s in cand if os.path.isfile(s)]
    buf = io.StringIO()
    gen_name = None
    try:
        with contextlib.redirect_stdout(buf):
            gen_name = _snap.do_snapshot(sources=sources, gen_root=gen_root)
    except Exception as e:
        return {"ok": False, "error": "do_snapshot 실패: %s" % e, "gen_root": gen_root}
    # 세대 디렉터리 안에 독립 runbook 동봉(자동 부활 불능 시 사람이 이 폴더에서 재건 — 하한2 독립성)
    gen_dir = os.path.join(gen_root, gen_name) if gen_name else os.path.join(phoenix_home(socket), "deploy-manual-fallback")
    os.makedirs(gen_dir, exist_ok=True)
    if IS_WINDOWS:
        # Windows 독립 수동 복원 = PowerShell(.ps1). utf-8-sig(BOM)로 써서 Windows PowerShell 5.1도 한글을 utf-8로 읽게 한다.
        runbook = os.path.join(gen_dir, "MANUAL_RESTORE.ps1")
        with open(runbook, "w", encoding="utf-8-sig") as f:
            f.write(_render_deploy_runbook_ps1(roster))
        # ★.ps1 은 PowerShell 로 실행 — 실행권한 비트(chmod) 개념 없음(생략).
    else:
        runbook = os.path.join(gen_dir, "MANUAL_RESTORE.sh")
        with open(runbook, "w", encoding="utf-8") as f:
            f.write(_render_deploy_runbook(roster))
        os.chmod(runbook, 0o755)
    return {"ok": bool(gen_name), "gen_root": gen_root, "gen": gen_name, "gen_dir": gen_dir,
            "runbook": runbook, "snapshot_log": buf.getvalue().strip()[:400]}


def _deploy_restart(socket, restart_hook, timeout):
    """재시작 단계 — launchd(라이브) 또는 hook(격리·injected). boot-epoch delta 로 '실제 재시작'을 확증한다
    (타이밍 무관·§15 발견2 realpath/launchctl 기반 kill). hard fail = timeout 내 pong 미복귀(부활 실패)."""
    epoch_before = get_boot_epoch(socket)
    res = {"epoch_before": epoch_before, "timeout": timeout}
    if restart_hook:
        res["path"] = "hook(격리·injected)"
        res["hook"] = restart_hook
        try:
            r = _run_decoded(restart_hook, _dec_any, shell=True, timeout=max(timeout, 30))
            res["hook_rc"] = r.returncode
            res["hook_out"] = (r.stdout or r.stderr or "").strip()[-500:]
        except subprocess.TimeoutExpired:
            res["hook_rc"] = 124
            res["hook_out"] = "TIMEOUT"
        except (FileNotFoundError, OSError) as e:
            res["hook_rc"] = 127
            res["hook_out"] = "hook 실행 불가(%s: %s)" % (type(e).__name__, e)
    elif IS_WINDOWS:
        # Windows 라이브 재시작(schtasks/taskkill) — launchd kill 대역. 공통 pong+epoch delta 확증은 아래 그대로.
        res["path"] = "schtasks/taskkill(라이브)"
        res.update(_win_restart_daemon(socket, timeout))
    else:
        res["path"] = "launchd(라이브)"
        res["label"] = LAUNCHD_LABEL
        res["launchd_before"] = launchd_status(LAUNCHD_LABEL)
        # SIGKILL 은 launchctl service-target 기반(pkill 심링크 빗나감 회피 §15 발견2). KeepAlive 가 자동 respawn.
        kr = _launchctl("kill", "SIGKILL", "gui/%d/%s" % (os.getuid(), LAUNCHD_LABEL), timeout=10)
        res["launchctl_kill_rc"] = getattr(kr, "returncode", None)
        res["launchctl_kill_err"] = (getattr(kr, "stderr", "") or "").strip()[:200]
        # 소켓 소멸 관측(best-effort — KeepAlive 가 빠르게 respawn 하면 창을 못 볼 수 있다·hard 판정은 epoch/pong)
        death = False
        t0 = time.time()
        while time.time() - t0 < min(8, timeout):
            pr = cys("ping", socket=socket, timeout=4)
            if not (pr.returncode == 0 and "pong" in (pr.stdout or "")):
                death = True
                break
            time.sleep(0.3)
        res["socket_death_observed"] = death
    # 부활 폴링(pong) — timeout 내 미복귀면 hard fail
    revived = False
    t0 = time.time()
    while time.time() - t0 < timeout:
        pr = cys("ping", socket=socket, timeout=4)
        if pr.returncode == 0 and "pong" in (pr.stdout or ""):
            revived = True
            break
        time.sleep(0.4)
    res["revived"] = revived
    epoch_after = get_boot_epoch(socket)
    res["epoch_after"] = epoch_after
    res["boot_epoch_changed"] = (epoch_before is not None and epoch_after is not None and epoch_after != epoch_before)
    if not restart_hook:
        # 관리 무결(자동기동 토대 intact) 확인 — orphan(관리 이탈)이면 재부팅/로그온 자동기동 토대가 약화됨(§15 발견3).
        # ★Windows 는 launchd_status(os.getuid 사용) 대신 supervisor_status(schtasks) — win 에서 os.getuid 미존재 크래시 회피.
        res["launchd_after"] = supervisor_status(SUPERVISOR_LABEL)
        res["launchd_managed_intact"] = (res["launchd_after"].get("state") == "managed")
    return res


def cmd_deploy(args):
    """M1 단일 게이트 deploy — quiescent→스냅샷→적용→재시작→부활→판정 일체형(생략 불가).
    단계별 저널 상태머신(P4 재개 가능)·M9 정직 enum·결정론 exit code(COMPLETE=0·그 외 비0)."""
    socket = args.socket
    ticket = args.ticket or "default"
    stub = args.stub
    apply_cmd = args.apply_cmd
    restart_hook = args.restart_hook
    include_master = args.include_master
    timeout = args.restart_timeout
    ts = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())

    # ── --plan: 단계 계획만 출력(무실행) ──
    if args.plan:
        plan = {
            "deploy": "PLAN",
            "stages": DEPLOY_STAGES,
            "ticket": ticket,
            "backend": "surrogate(stub)" if stub else "production(cys restore)",
            "apply_cmd": apply_cmd or "(없음 · 재시작 전용 deploy)",
            "restart_path": "hook(injected·격리)" if restart_hook else "launchd(%s)" % LAUNCHD_LABEL,
            "include_master": include_master,
            "restart_timeout": timeout,
            "note": "계획만 출력(무실행). 실 배포는 --plan 없이 실행하라(exit 0).",
        }
        print(json.dumps(plan, ensure_ascii=False, indent=2))
        sys.exit(0)

    j = load_deploy_journal(socket, ticket)
    cur_epoch = get_boot_epoch(socket)
    if "pre_restart_epoch" not in j:
        j["pre_restart_epoch"] = cur_epoch

    def _ok(stage):
        return j["stages"].get(stage, {}).get("status") == "ok"

    def _same_gen(stage):
        return _ok(stage) and j["stages"][stage].get("epoch") == cur_epoch

    record = {"deploy": None, "ticket": ticket, "ts": ts,
              "backend": "surrogate(stub)" if stub else "production(cys restore)",
              "pre_restart_epoch": j.get("pre_restart_epoch")}

    def _finish(verdict, exit_code, extra=None):
        record["deploy"] = verdict
        record["exit_code"] = exit_code
        if extra:
            record.update(extra)
        record["stages"] = j["stages"]
        record["honesty_note"] = (
            "★deploy 값만 신뢰하라(자기채점 금지·무출력=성공 해석 금지). COMPLETE=roster 전원 부활+세션 검증. "
            "DEGRADED=전원 부활했으나 일부 세션 미검증(escalation). 그 외(FAILED/APPLY_FAILED/RESTART_FAILED/"
            "SNAPSHOT_FAILED/BREAKER_OPEN/NO_DAEMON/SUPERVISOR_UNMANAGED)=정상 완료 아님(사람/master 개입).")
        try:
            _atomic_write_json(os.path.join(phoenix_home(socket), "deploy-%s.json" % ts), record)
        except Exception:
            pass
        save_deploy_journal(socket, ticket, j)
        print(json.dumps(record, ensure_ascii=False, indent=2))
        sys.exit(exit_code)

    # ── 재개 판정: 이 deploy 에서 이미 재시작이 일어났는가(post-restart resume) ──
    # 데몬 세대가 pre_restart_epoch 와 달라졌다 = 재시작이 이미 발생 → 재시작·apply 를 재실행하지 않는다
    # (비멱등 apply 중복 방지·§요구B 재개 신중성). restart 단계 완료 마킹의 epoch_after == 현재 세대여도 동일.
    rst = j["stages"].get("restart", {})
    post_restart = (
        rst.get("status") == "ok" and cur_epoch is not None and rst.get("epoch_after") == cur_epoch
    ) or (
        _ok("snapshot") and j.get("pre_restart_epoch") is not None
        and cur_epoch is not None and cur_epoch != j.get("pre_restart_epoch")
    )

    if not post_restart:
        # ── preflight (항상 실행 — 읽기전용 게이트) ──
        if not args.no_breaker:
            opened, attempts = breaker_check_and_record(socket)
            if opened:
                _dmark(j, "preflight", "breaker_open", "M5 OPEN(%d회/%ds)" % (len(attempts), BREAKER_T), epoch=cur_epoch)
                _finish("BREAKER_OPEN", 5, {"rollback_proposal": rollback_proposal(socket),
                        "alert": "%ss 내 %d회 배포 시도(임계 %d) — 자동 배포 정지. 사람 승인 필요."
                                 % (BREAKER_T, len(attempts), BREAKER_N)})
        pong = cys("ping", socket=socket, timeout=8)
        if not (pong.returncode == 0 and "pong" in (pong.stdout or "")):
            _dmark(j, "preflight", "no_daemon", "데몬 pong 실패 — 배포 착수 거부", epoch=cur_epoch)
            _finish("NO_DAEMON", 6, {"alert": "대상 데몬이 응답하지 않는다(ping 실패). 데몬 기동 후 재시도."})
        # ★supervisor 관리 게이트(라이브 경로만·§15 발견3 고아 재발 방어): 데몬이 감독자(mac=launchd·win=schtasks)
        #   비관리(orphan/unmanaged)면 재시작 자동기동 토대가 약화된다. 미관리면 supervisor_ensure 로 재등록 시도
        #   (mac=launchd bootstrap · win=`cys daemon install` — 기존 로직 재사용·코드 복제 금지), 여전히 비관리면
        #   SUPERVISOR_UNMANAGED(exit 8 계약 유지)로 거부. win 도 이제 진짜 KeepAlive(RestartOnFailure) 지원 —
        #   로그온 자동기동 토대(schtasks)의 관리 무결은 동일하게 게이트하고, KeepAlive 부재는 경고만(구버전 install 호환).
        if not restart_hook:  # hook 경로(격리)는 supervisor 무관 — 라이브 경로에만 적용
            sdst = supervisor_status(SUPERVISOR_LABEL)
            if sdst.get("state") != "managed":
                plist = None if IS_WINDOWS else _launchd_plist_path()
                ens = supervisor_ensure(SUPERVISOR_LABEL, plist)  # ★기존 ensure 본체 재사용(플랫폼 디스패치)
                if not ens.get("ensured"):
                    _dmark(j, "preflight", "supervisor_unmanaged",
                           "supervisor 비관리(state=%s)·재등록 실패" % sdst.get("state"),
                           epoch=cur_epoch, supervisor_before=sdst, ensure=ens)
                    _finish("SUPERVISOR_UNMANAGED", 8, {"supervisor_status": sdst, "ensure_attempt": ens,
                            "alert": "대상 데몬이 감독자 관리 밖(state=%s)이라 재시작 자동기동 토대가 없다. "
                                     "재등록 실패 — mac: `launchctl bootstrap gui/$(id -u) %s` · win: `cys daemon install` "
                                     "후 재시도(§15 발견3 재부팅/로그온 자동기동 토대)."
                                     % (sdst.get("state"), plist)})
            elif sdst.get("keepalive") is not True:
                # ★managed 지만 KeepAlive(win=RestartOnFailure·mac=KeepAlive) 부재 — 구버전 install 호환. hard fail 금지·경고만.
                #   사망 시 감시자 자동 재기동이 없어 `cys daemon start`/사람 개입에 의존. `cys daemon install` 재실행 권장.
                _dmark(j, "preflight", "keepalive_warn",
                       "supervisor managed 이나 KeepAlive(자동 재기동) 부재(구버전 install 의심). 배포는 계속(경고) — "
                       "`cys daemon install` 재실행으로 RestartOnFailure 갱신 권장.",
                       epoch=cur_epoch, supervisor=sdst)
        # ★roster 조기·단조 영속 — restart 가 topology 를 소거해도 desired 로스터로 restore 가능(§12 침식 면역)
        roster, _tomb = observe_and_persist_roster(socket)
        restore_targets = sorted(r for r in roster if (include_master or r != "master"))
        _dmark(j, "preflight", "ok", "roster=%s · restore대상=%s" % (sorted(roster.keys()), restore_targets),
               epoch=cur_epoch, roster=sorted(roster.keys()), restore_targets=restore_targets)
        save_deploy_journal(socket, ticket, j)

        # ── quiescent (cys drain · best-effort · 성공 단정 금지) ──
        if not _same_gen("quiescent"):
            dr = cys("drain", socket=socket, timeout=30)
            _dmark(j, "quiescent", "ok",
                   "cys drain rc=%s · %s" % (getattr(dr, "returncode", None),
                                             (dr.stdout or dr.stderr or "").strip()[:200]),
                   epoch=cur_epoch, best_effort=True,
                   note="best-effort(노드 LLM 협조·자체 watchdog 12s 의존) — 저장 성공을 단정하지 않는다")
            save_deploy_journal(socket, ticket, j)

        # ── snapshot (+ 하한2① 독립 수동 runbook) ──
        if not _same_gen("snapshot"):
            snap = _deploy_snapshot(socket, roster)
            if not snap.get("ok"):
                _dmark(j, "snapshot", "fail", "스냅샷 실패: %s" % snap.get("error"),
                       epoch=cur_epoch, gen_root=snap.get("gen_root"))
                _finish("SNAPSHOT_FAILED", 7, {"snapshot": snap,
                        "alert": "세대 스냅샷 생성 실패 — 롤백 안전망 없이 재시작 진입 금지."})
            _dmark(j, "snapshot", "ok", "gen=%s runbook=%s" % (snap.get("gen"), snap.get("runbook")),
                   epoch=cur_epoch, gen=snap.get("gen"), gen_dir=snap.get("gen_dir"),
                   runbook=snap.get("runbook"), gen_root=snap.get("gen_root"))
            record["snapshot"] = snap
            save_deploy_journal(socket, ticket, j)

        # ── apply (선택) — 실패 시 재시작 진입 금지(부작용 확산 차단) ──
        if apply_cmd and not _same_gen("apply"):
            try:
                ar = _run_decoded(apply_cmd, _dec_any, shell=True, timeout=600)
                arc, aout, aerr = ar.returncode, (ar.stdout or "")[-600:], (ar.stderr or "")[-400:]
            except subprocess.TimeoutExpired:
                arc, aout, aerr = 124, "", "TIMEOUT"
            except (FileNotFoundError, OSError) as e:
                arc, aout, aerr = 127, "", "apply 실행 불가(%s: %s)" % (type(e).__name__, e)
            if arc != 0:
                _dmark(j, "apply", "fail", "apply rc=%s" % arc, epoch=cur_epoch, cmd=apply_cmd)
                _finish("APPLY_FAILED", 2, {"apply": {"cmd": apply_cmd, "rc": arc, "out": aout, "err": aerr},
                        "alert": "apply 실패 — 재시작 진입 중단(부작용 확산 차단). 원인 교정 후 재실행."})
            _dmark(j, "apply", "ok", "apply rc=0", epoch=cur_epoch, cmd=apply_cmd)
            record["apply"] = {"cmd": apply_cmd, "rc": 0, "out": aout}
            save_deploy_journal(socket, ticket, j)
        elif not apply_cmd:
            _dmark(j, "apply", "skip", "재시작 전용 deploy(--apply-cmd 미지정)", epoch=cur_epoch)
            save_deploy_journal(socket, ticket, j)

        # ── restart (launchd / hook) — ★재시작 확증을 hard 조건으로 ──
        #   revived(pong 복귀)만으로는 부족하다: launchd 비관리 데몬은 launchctl kill 이 빗나가도(rc≠0) 계속
        #   살아있어 pong 이 즉시 True → '재시작 안 됐는데 성공' 조용한 오복원(§10.2). 그래서 boot-epoch delta로
        #   '실제로 새 세대가 떴는가'를 확증한다. epoch 불변/미관측이면 재시작 미확증 → RESTART_FAILED(정직).
        rr = _deploy_restart(socket, restart_hook, timeout)
        record["restart"] = rr
        restart_confirmed = bool(rr.get("revived")) and bool(rr.get("boot_epoch_changed"))
        if not restart_confirmed:
            if not rr.get("revived"):
                reason = "재시작 후 pong 미복귀(timeout %ss)" % timeout
            else:
                reason = ("재시작 미확증 — boot-epoch %s→%s 불변/미관측(launchctl kill 빗나감·launchd 비관리(고아) 의심)"
                          % (rr.get("epoch_before"), rr.get("epoch_after")))
            _dmark(j, "restart", "fail", reason, epoch=cur_epoch, epoch_after=rr.get("epoch_after"),
                   boot_epoch_changed=rr.get("boot_epoch_changed"))
            runbook = j["stages"].get("snapshot", {}).get("runbook")
            _finish("RESTART_FAILED", 4, {
                "runbook_path": runbook, "restart_reason": reason,
                "alert": "데몬 재시작 실패/미확증(%s). 독립 수동 복원 runbook 을 실행하라: %s (§11.1 하한2 독립 경로). "
                         "launchd 비관리(고아) 의심 시 `javis_phoenix.py --socket <s> launchd-ensure --label %s "
                         "--plist %s` 로 관리 복원 후 재시도. launchd 진단: launchctl print gui/$(id -u)/%s"
                         % (reason, runbook, LAUNCHD_LABEL, _launchd_plist_path(), LAUNCHD_LABEL)})
        _dmark(j, "restart", "ok",
               "재시작 확증(path=%s epoch %s→%s changed=%s)"
               % (rr.get("path"), rr.get("epoch_before"), rr.get("epoch_after"), rr.get("boot_epoch_changed")),
               epoch=cur_epoch, epoch_after=rr.get("epoch_after"), revived=True,
               boot_epoch_changed=rr.get("boot_epoch_changed"),
               launchd_managed_intact=rr.get("launchd_managed_intact"))
        save_deploy_journal(socket, ticket, j)
    else:
        record["restart"] = {"skipped": True, "epoch": cur_epoch,
                             "reason": "재개(post-restart) — 이 deploy 의 재시작이 이미 완료됨(세대 일치). "
                                       "비멱등 apply/재시작을 재실행하지 않는다."}

    # ── restore (run_restore 재사용 — 코드 복제 금지·P2). deploy 가 crash-loop 단위이므로 내부 차단기는 끈다. ──
    restore_res = run_restore(socket, ticket="deploy-" + ticket, stub=stub, no_breaker=True,
                              roles=None, include_master=include_master, stub_sids=None, print_result=False)
    # ★P2-7/W1: deploy 내부 restore 가 다른 restore(콜드부트 auto)의 lease 에 막혀 LEASE_HELD 를 받으면,
    #   과거엔 아래 verdict 분기가 else 로 떨어져 FAILED(허위)로 강등됐다. lease 는 짧게 잡히므로 backoff 재시도로
    #   회복을 노리고, 2회 재시도 후에도 여전히 held 면 LEASE_HELD 를 정직히 보고한다(FAILED 아님 — 다른 restore 가
    #   부활을 담당). 진짜 죽은(stale) lease 는 flock 이 프로세스 사망 시 자동 해제하므로 여기 오지 않는다.
    _lease_retry = 0
    while restore_res.get("phoenix_restore") == "LEASE_HELD" and _lease_retry < 2:
        _lease_retry += 1
        # ★gemini minor: 재시도 대기를 deploy 저널에 이벤트로 기록(대기 이력 관측 · 반복 run_restore 로 인한 이력 꼬임 방지).
        _dmark(j, "restore", "lease_retry",
               "다른 restore lease 보유 — %d/2회차 재시도 대기(backoff %.1fs)" % (_lease_retry, SPAWN_BACKOFF * _lease_retry),
               epoch=get_boot_epoch(socket), lease_retry=_lease_retry)
        save_deploy_journal(socket, ticket, j)
        time.sleep(SPAWN_BACKOFF * _lease_retry)
        restore_res = run_restore(socket, ticket="deploy-" + ticket, stub=stub, no_breaker=True,
                                  roles=None, include_master=include_master, stub_sids=None, print_result=False)
    record["restore"] = restore_res
    _dmark(j, "restore", "ok", "phoenix_restore=%s completeness=%s"
           % (restore_res.get("phoenix_restore"), restore_res.get("completeness")),
           epoch=get_boot_epoch(socket), phoenix_restore=restore_res.get("phoenix_restore"),
           completeness=restore_res.get("completeness"))
    save_deploy_journal(socket, ticket, j)

    # ── verdict (M9 정직 enum → 결정론 exit code) ──
    final = restore_res.get("phoenix_restore")
    completeness = restore_res.get("completeness")
    incomplete = restore_res.get("incomplete_roles") or []
    # ★D1: 판정 매퍼는 순수 함수 하나(`deploy_verdict_for`) — LEASE_HELD(3) · NOOP/COMPLETE(0) ·
    #   VERIFIED/VERIFIED_FRESH/VERIFIED_SEAT_ONLY(0) · COMPLETE 인데 세션 미검증(DEGRADED 3) · 그 밖(FAILED 1).
    verdict, code = deploy_verdict_for(final, completeness)
    if verdict == "COMPLETE" and not args.no_breaker:
        breaker_reset(socket)                # 성공 배포는 차단기 창 리셋
    _dmark(j, "verdict", "ok", "%s (exit %d)" % (verdict, code), epoch=get_boot_epoch(socket))
    unver = [r for r, o in (restore_res.get("per_role_outcome") or {}).items() if o == "unverified"]
    runbook = j["stages"].get("snapshot", {}).get("runbook")
    esc = None
    if verdict != "COMPLETE":
        esc = ("★%s — 정상 완료 아님. incomplete_roles=%s · 세션미검증=%s. 독립 수동 복원 runbook: %s (§11.1 하한2). "
               "재개는 같은 ticket 으로 재실행(완료 단계 skip)." % (verdict, incomplete, unver, runbook))
    _finish(verdict, code, {"completeness": completeness, "phoenix_restore": final,
            "incomplete_roles": incomplete, "fresh_fallback_roles": restore_res.get("fresh_fallback_roles"),
            "runbook_path": runbook, "escalation": esc})


# ------------------------------------------------------------------ main

def main():
    global CYS, _RESULT_FILE
    _force_utf8_stdio()  # ★(0.14.48 · A) selftest 판정보다 앞 — 이 프로세스의 모든 출력이 UTF-8 로 나간다
    # ★B1 self-test(임베드 추출 직후 cysd 가 호출): 추출된 phoenix 가 실행가능한지만 확인한다 — 데몬·cys 해석·
    #   상태파일 무접촉. argparse(서브커맨드 required)·_resolve_cys 이전에 조기 종료해 순수 실행성만 검증.
    #   설계 §2 B1③ 수용조건. --pack-version 은 별칭(설계 표기 정합).
    if "--selftest" in sys.argv or "--pack-version" in sys.argv:
        sys.stdout.write("phoenix selftest ok (proto=%s)\n" % PHOENIX_PROTOCOL_VERSION)
        sys.stdout.flush()
        sys.exit(0)
    # ★0.14.56 (S4 R1-3): 데몬이 준 결과 채널은 이 프로세스 것이다 — 맨 앞에서 환경에서 꺼내 둔다. 그래야 phoenix 가
    #   띄우는 자손(cys CLI·신원 탐침·앞으로 생길 수 있는 중첩 restore)이 그 경로를 물려받아 데몬의 판정 자리에 쓰지 않는다.
    _RESULT_FILE = os.environ.pop("PHOENIX_RESULT_FILE", None)
    # ★Windows 패리티(S1~S5): 재부팅 자동기동 토대는 mac=launchd·win=schtasks 로 플랫폼 디스패치하고, 경로/소켓은
    # named pipe→state_dir 매핑으로 해소한다. 과거 os.name=="nt" hard-gate 는 제거됐다 — 전 서브커맨드 Windows 동작.
    ap = argparse.ArgumentParser(description="불사조 부활 저널 상태머신 MVP (M1 게이트)")
    ap.add_argument("--socket", help="대상 데몬 소켓(격리 하네스 소켓 권장 — 라이브 무접촉)")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("restore"); p.add_argument("--ticket"); p.add_argument("--stub", action="store_true")
    p.add_argument("--stub-sids", help='role→observed session_id JSON(오복원 시뮬레이션용)')
    p.add_argument("--roles", nargs="*"); p.add_argument("--include-master", action="store_true")
    p.add_argument("--no-breaker", action="store_true")
    # ★W2 콜드부트: cysd가 소켓 바인드 직후 detached 스폰. master 포함 강제(부활할 상위가 없으므로)
    #   — 단 master가 묘비면 부활 금지(1급 원칙이 include-master보다 상위, tombstone 병합으로 자동 배제).
    p.add_argument("--auto", action="store_true", help="콜드부트 자동 복원(master 포함·묘비는 배제)")
    # ★0.14.56: 읽기 전용 계획 — restore 의 플래그가 아니라 서브커맨드다(플래그는 회귀로 무시되면 실제 복원이
    #   돈다 · 모르는 서브커맨드는 argparse exit 2 라 데몬이 '계획 없음'으로 읽는다). deploy --plan 과 무관.
    pl = sub.add_parser("plan")
    pl.add_argument("--compare-plan", help="훅 앞에서 낸 계획 출력 파일(P6 기준선)")
    sub.add_parser("reconcile")
    sub.add_parser("status")
    rp = sub.add_parser("roster")  # Phase 4: desired 로스터 현황(침식 면역) + Phase7 부서
    rp.add_argument("--rebase", action="store_true",
                    help="★C3: 설명-가능-축소 불변식을 1회 우회해 현재 관측을 강제 수용(운영자 명시 재기반)")
    sub.add_parser("inherit")  # ★Phase 7: 자동 보호 상속 — 노드+부서 능동 포착
    tb = sub.add_parser("tombstone")  # Phase 4/7: 의도적 폐역(roster 축소 유일 경로)
    tb.add_argument("role"); tb.add_argument("--remove", action="store_true")
    tb.add_argument("--dept", action="store_true")  # Phase7: 부서 dept_roster 대상
    gm = sub.add_parser("gen-manual"); gm.add_argument("--dest")
    gp = sub.add_parser("gen-protect"); gp.add_argument("--dest")
    ls = sub.add_parser("launchd-status")  # ★Phase11: launchd 관리 무결성 점검(managed/orphan/unmanaged)
    ls.add_argument("--label", required=True); ls.add_argument("--pid", type=int)
    le = sub.add_parser("launchd-ensure")  # ★Phase11: 미관리/고아 시 재등록(복원까지 보장)
    le.add_argument("--label", required=True); le.add_argument("--plist"); le.add_argument("--pid", type=int)
    dp = sub.add_parser("deploy")  # ★Phase3: quiescent→스냅샷→적용→재시작→부활→판정 일체형(M1)
    dp.add_argument("--ticket")
    dp.add_argument("--stub", action="store_true")                 # 격리 하네스 surrogate 백엔드
    dp.add_argument("--plan", action="store_true")                 # 단계 계획만 출력(무실행)
    dp.add_argument("--apply-cmd")                                 # 적용 셸 명령(미지정=재시작 전용)
    dp.add_argument("--restart-hook")                              # 격리 재시작 프리미티브 주입(미지정=launchd)
    dp.add_argument("--restart-timeout", type=int, default=60)     # 재시작 후 부활(pong) 대기 상한
    dp.add_argument("--include-master", action="store_true")       # 기본 master 제외(실행자)
    dp.add_argument("--no-breaker", action="store_true")

    args = ap.parse_args()
    # ★W1/B3·§5-1: cys 실행 경로를 여기서(소켓 인지 후) 해석한다 — PHOENIX_CYS > which('cys') > 표준경로
    #   폴백(identity-check·STRICT/하네스 금지). 리터럴 'cys' 최종 폴백 제거로 FileNotFoundError 침묵사를 차단.
    #   미해석/불일치는 _resolve_cys 내부에서 die(exit 6)로 정직 정지한다(라이브 실증 2026-07-06 근원 수리).
    # ★W5(⑥ 수리·CI run 28778120380 실증): `deploy --plan` 은 계획만 출력하고 sys.exit(0) 하는 **무실행** 경로라
    #   cys 를 전혀 호출하지 않는다. 그런데 _resolve_cys 는 identity 프로브(subprocess `cys status/phoenix-identity`)를
    #   돌리는데, 데몬이 없는 환경(스모크 ⑥)에서 Windows 는 이 프로브가 12s×재시도로 지연돼 --plan 이 30s 타임아웃
    #   (exit 124)됐다. 무실행 서브커맨드는 CYS 해석을 lazy 로 건너뛴다(실 subprocess 필요 경로는 모두 CYS 해석 후에
    #   실행되므로 무영향). die 경로(cys 부재)도 --plan 에선 부적절(계획 출력에 cys 불요)이라 함께 해소된다.
    _no_exec_plan = args.cmd == "deploy" and getattr(args, "plan", False)
    # plan 은 같은 identity 계약(같은 exit 6)을 거치되 resolve 저널(journal-resolve.json)을 쓰지 않는다.
    CYS = None if _no_exec_plan else _resolve_cys(args.socket, record=(args.cmd != "plan"))
    {
        "plan": cmd_plan,
        "restore": cmd_restore, "reconcile": cmd_reconcile, "status": cmd_status,
        "roster": cmd_roster, "inherit": cmd_inherit, "tombstone": cmd_tombstone,
        "gen-manual": cmd_gen_manual, "gen-protect": cmd_gen_protect, "deploy": cmd_deploy,
        "launchd-status": cmd_launchd_status, "launchd-ensure": cmd_launchd_ensure,
    }[args.cmd](args)


if __name__ == "__main__":
    main()
