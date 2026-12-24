#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_formation.py — DD-3 조건화 상비 편성 상태 기계.

부서 생성·"너는 마스터다" 수동 경로가 **동일한 ensure 로 수렴**(C3 동등성의 구조적 보장) —
설치된 CLI 기준 즉시 최대 편성 + 편성 대기(pending) + CLI 설치 시 자동 완결.

상태(FormationState): complete / partial:{missing_clis} / pending-cli:{roles} /
                      pending-resource / failed:{cause}.
  complete = master + 4종 의무(cso·worker·reviewer-gemini·reviewer-codex) 전부 기동일 때만
             (리뷰어 없는 부서는 라운드 루프 불능 → complete 오판 금지·Sim S2-5).
  partial  = 설치된 부분만 기동 + 부족 CLI 목록(설치 시 자동 승급).
  pending-cli = CLI 전무 → 빈 셸 유지(온보딩 보존·기능1).
  pending-resource = 자원 게이트 hard(servers/nodes/fleet_cpu_ratio/context_pct/formation_budget 중
             하나 — hard 로 판정된 축이 detail·상태파일 gate 키에 그대로 남는다) — 대기·자동 재시도.
             ★0.14.31: `load_ratio` 는 **soft 전용**이라 이 목록에 없다(호스트 부하로 착수를 거부하지
             않는다). CPU 로 착수를 막는 축은 `fleet_cpu_ratio` 하나다.

ensure(socket): ①cys gate-check(**fail-closed** — exit 0 에서만 진행 · paused·판정 불능 모두
    편성 보류 종료) ②소켓키 싱글플라이트 락
  ③probe_cli(로그인셸 우산) 역할별 CLI 판정 ③′라이브 로스터 관측·분류 — **이미 complete 면 자원
    게이트를 보지 않고 즉시 complete 기록·표면화**(신규 스폰 0 = 자원 소비 0. 구 순서는 complete 레인을
    pending-resource 로 조기 반환해 배너 소멸 신호를 영구 차단했다)
  ④complete 가 아닐 때만 javis_resource_gate.py check(hard→pending-resource)
  ⑤master 자리: 죽었으면 new-surface --role master 재생성 / 빈 셸이면 javis_boot_node 입양경로로
    claude 부착 / 이미 각성이면 no-op ⑥나머지 역할 javis_boot_node 재사용(CSO 먼저) ⑦상태 파일
    갱신 + feed 표면화(침묵 금지) ⑧멱등(이미 기동된 역할 재기동 금지 — boot_node already_up).
  모든 실패는 graceful(비0 exit 이되 예외 스택 아닌 명시 메시지).

외부 역할 제외(env CYS_FORMATION_EXTERNAL_ROLES · 2026-08-01): 콤마 구분 역할 목록에 든 역할은
  **cys 밖 외부 세션이 담당** 한다고 보고 (a)필요 로스터에서 빼고(결원으로 세지 않음)
  (b)좌석 생성·부착을 하지 않는다. 기본 빈값 = 현행 동작 완전 보존(제외 0).
  배경: 실제 master 가 cys 밖 외부 세션인 레인에서 formation 이 master 를 결원으로 오판해
  빈 zsh 좌석을 만들면, 그 유령 좌석이 `--to master` 트래픽을 삼킨다(유령 마스터).
  ★REQUIRED_ROLES 상수 자체는 무수정 — 제외는 호출 시점 파생값이라 env 를 지우면 즉시 원복된다.

저장: <state>/formation/<socket-key>.json  (state = CYS_STATE_DIR or ~/.cys/state — 기존 관례).
  선택 키(비어 있으면 생략 = 종전 레인 바이트 동일 규약): external_roles · attempts(시도 원장) ·
  gate(pending-resource 때 게이트 JSON 축약 verdict/trips/warnings/measured) · held(시도 원장 보류 목록).
  심박 흔적 키(선택 · dcfc728 `_touch_state` 전용 · **판정 키 아님**): last_tick · last_tick_epoch ·
  last_tick_note — 싱글플라이트 락 실패(partial:inflight)·`_cmd_ensure` 최후 예외 때만 **기존** 파일에
  덧쓴다(파일 부재면 생성 안 함 · state/kind/updated_* 불변). 소멸 규칙(코드 확인): 정상 `_write_state` 는
  이전 파일을 읽지 않고 새 dict 를 통째 교체(_replace_state_obj)하므로 다음 정상 판정 기록에서 세 키는
  **지워진다**(보존 안 함). 세 키가 남아 있다 = 마지막 판정 이후 심박은 닿았으나 새 판정은 기록되지 않았다.

CLI:
  python3 javis_formation.py ensure --socket <S> [--cwd D] [--json] [--force-surface]
    --force-surface = 전이 없어도 현재 상태 1회 표면화(앱 부트 레인 전용 · 주기 잡 금지)
    --onboard-dept <부서> --onboard-spec-b64 <명세> = ⑧ 편성 결판 알림 무장(cys-dept allocate --team-spec-b64 성공
      꼬리 전용 · 부서장 각성 지시·대표 알림을 대상·단계당 1회 · 부서장 빈 자리면 유계 지켜보기)
  python3 javis_formation.py classify --installed claude,agy --live master,cso [--no-resource]
  python3 javis_formation.py self-test
"""
import contextlib
import errno
import json
import os
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
import time

SELF_DIR = os.path.dirname(os.path.abspath(__file__))
# ★형제 모듈 경로 가드 — **모듈 레벨**이어야 한다(2026-08-01 적대검증 A3 수리).
#   종전에는 이 가드가 _installed_clis() 안, 그것도 `import javis_cli_probe` 실패 뒤
#   ImportError 핸들러에 있었다 → **첫 해소 시도가 무방비**라 cwd·타 팩의 동명 모듈이
#   먼저 바인딩될 수 있었다(가드는 그 뒤에야 걸리므로 이미 늦다). 가드를 sibling import
#   **앞**으로 올려 첫 시도부터 우리 폴더가 우선하게 만든다.
#   ※형태는 기존 줄(`insert(0, SELF_DIR)`)의 **순수 호이스트**다 — 연산은 그대로 두고
#     실행 시점만 옮긴다. test_import_guard.py §가드 형태 규약은 신규 작성분에 append 를
#     권장하되 기존 insert(0) 선례는 강제 교정하지 않는다(같은 파일 :91).
#   unix/mac 은 스크립트 폴더가 이미 sys.path[0] 이라 이 블록은 무동작(멱등).
if SELF_DIR not in sys.path:
    sys.path.insert(0, SELF_DIR)

# ★로케일 비의존 I/O(W-A4 · 선례 javis_bootstrap.py R3/D-IMPL-3 · javis_detect.py G9): ANSI
#   코드페이지가 UTF-8 이 아닌 Windows(한국어 cp949·서구 cp1252·일본 cp932)에서 stdout 이
#   파이프로 캡처되면 `✓`·`—`·`↳` 류 특수문자나 한글 출력이 UnicodeEncodeError 로 즉사한다 —
#   편성은 멀쩡한데 ensure/classify 의 상태 **보고**가 크래시가 되는 허위 실패("graceful 비0
#   exit·명시 메시지" 계약 자체가 출력 단계에서 깨진다). 출력 인코딩만 고정 — 상태 기계·판정
#   무접촉. try/except 는 reconfigure 부재(구형 파이썬·비 TextIOWrapper) 허용 — 선례와 자구 동일.
for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

PACK_DIR = os.environ.get("CYS_PACK_DIR") or os.path.join(
    os.path.expanduser("~"), ".cys", "pack")

# ── 상태 enum(test_formation #1) ──
STATES = ["complete", "partial", "pending-cli", "pending-resource", "failed"]

# 의무 편성 로스터 + 역할→CLI 바이너리 매핑(probe_cli 대상 = claude/agy/codex).
# ★이 상수는 불변이다 — 외부 세션이 맡는 역할의 제외는 env 파생값(effective_required_roles) 이다.
REQUIRED_ROLES = ("master", "cso", "worker", "reviewer-gemini", "reviewer-codex")
ROLE_CLI = {
    "master": "claude", "cso": "claude", "worker": "claude",
    "reviewer-gemini": "agy", "reviewer-codex": "codex",
}
# 노드 부착 시 javis_boot_node 에 넘길 --agent 이름(gemini 리뷰어의 CLI 바이너리는 agy).
ROLE_AGENT = {
    "master": "claude", "cso": "claude", "worker": "claude",
    "reviewer-gemini": "gemini", "reviewer-codex": "codex",
}
REQUIRED_CLIS = {"claude", "agy", "codex"}

# kill-switch(paused) 존중 훅 표식(test_formation #7 fallback).
PAUSE_HONORED = True


def _state_root():
    """편성 상태·락 저장 루트: <CYS_STATE_DIR or ~/.cys/state>/formation.
    ★불변식(리뷰어1 권고): 소켓키 싱글플라이트 상호배제는 **모든 트리거(cys-dept·bootstrap·schedule
    심박)가 동일한 CYS_STATE_DIR을 볼 때만** 성립한다 — 락 파일 경로가 여기서 파생되므로. 따라서 이
    env를 트리거별로 명시 재설정하지 마라(데몬이 자식 pane에 전파하는 값을 상속만 한다). 테스트는
    CYS_STATE_DIR을 temp로 고정해 격리하되, 프로덕션 트리거는 env를 건드리지 않는다."""
    return os.path.join(
        os.environ.get("CYS_STATE_DIR") or os.path.join(
            os.path.expanduser("~"), ".cys", "state"),
        "formation")


def _sanitize_key(socket):
    """소켓 경로 → 파일명 안전 키(부서 basename 동일 충돌 회피 — 전체 경로 기반)."""
    import hashlib
    s = socket or "base"
    safe = "".join(c if (c.isalnum() or c in "-._") else "_" for c in s)
    if len(safe) > 120:
        safe = safe[:100] + "-" + hashlib.sha256(s.encode("utf-8")).hexdigest()[:16]
    return safe or "base"


def _run(argv, timeout=30, env=None):
    """자식 실행 → (rc, stdout, stderr). 실패는 예외가 아니라 127 버킷.

    ★env(0.14.31 R2): 지정하면 그 환경으로 스폰한다(미지정 = 상속 · 종전 동작 그대로).
    ★S9 N1: 어느 쪽이든 CYS_NO_AUTOSTART=1 을 싣는다 — 편성의 자식은 데몬을 띄우지 않는다."""
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout,
                           env=dict(os.environ if env is None else env, CYS_NO_AUTOSTART="1"))
        return r.returncode, (r.stdout or ""), (r.stderr or "")
    except Exception as e:
        return 127, "", str(e)


# ── ① kill-switch(gate-check) — ★fail-closed 봉인(2026-08-01 F1 · 제품 불변식) ──
PAUSED_BASENAME = "AUTOPILOT_PAUSED"
# 판정 불능일 때만 유효한 **명시 opt-in** 우회 스위치(기본 미설정 = fail-closed).
GATE_BYPASS_ENV = "CYS_FORMATION_IGNORE_GATE"


class _GateVerdict(int):
    """gate_check() 반환값 — bool 처럼 쓰이면서 **보류 사유**를 함께 나른다.

    종전 계약(bool)과 완전 호환이다: 진릿값이 1/0 이라 `if not gate_check():` 가 그대로 돌고,
    True/False 를 돌려주는 기존 스텁(test_formation._ensure_harness)도 무수정 동작한다.
    호출부는 사유를 `getattr(v, "reason", "")` 로 **선택적으로** 읽는다 — 평범한 bool 이 와도
    빈 문자열로 안전하게 흐른다(스텁 호환의 근거).
    ※사유를 반환값에 실은 이유: ensure 가 소비하는 seam 을 gate_check() 하나로 유지하기 위해서다.
      별도 조회 함수를 ensure 가 직접 부르면 gate_check 스텁이 무력화돼 테스트가 라이브 데몬을
      건드리게 된다(밀폐 파괴).
    """

    def __new__(cls, allowed, code=None, reason=""):
        o = int.__new__(cls, 1 if allowed else 0)
        o.allowed = bool(allowed)
        o.code = code
        o.reason = reason
        return o

    def __repr__(self):
        return "<GateVerdict allowed=%r code=%r reason=%r>" % (
            self.allowed, self.code, self.reason)


def _truthy_env(name):
    return (os.environ.get(name) or "").strip().lower() in ("1", "true", "yes", "on")


def paused_paths():
    """kill-switch 파일 2경로(§9-4 2중 기록 규약 — javis_wakeup·javis_cycle_autopilot 와 동일 식).
    하나라도 존재하면 paused 다 — 데몬이 죽어 gate-check 가 응답 못 해도 정지가 관철된다."""
    root = os.environ.get("JAVIS_ROOT") or os.getcwd()
    return [os.path.join(PACK_DIR, PAUSED_BASENAME),
            os.path.join(root, "_round", PAUSED_BASENAME)]


def _paused_file_hit():
    """PAUSED 파일 적중 경로(문자열) 또는 None. 확인 불능(OSError)도 적중으로 본다(fail-closed)."""
    for p in paused_paths():
        try:
            if os.path.exists(p):
                return p
        except OSError as e:
            return "%s (확인 불능: %s)" % (p, e)
    return None


def _gate_verdict(code, err="", paused_file=None, bypass=False):
    """gate 판정 **순수 함수**(subprocess·파일 접촉 0 · self-test 핀 대상).

    계약(2026-08-01 F1 신):
      PAUSED 파일 적중            → False (gate-check 결과와 무관 · 우회 불가)
      exit 0(running)             → True  (**진행은 살아있는 허가가 있을 때만**)
      exit 4(paused)              → False (kill-switch 존중 · 우회 불가)
      그 외(비0·비4·타임아웃·바이너리 부재 127) → False = fail-closed
                                    단 CYS_FORMATION_IGNORE_GATE=1 이면 True(명시 opt-in 우회)

    구(폐기) 계약은 'exit 4 만 False, 그 외 전부 True(보수적 진행)' 였다 — 데몬 부재·조회 실패
    한 번에 **일시정지 여부를 모르는 채** 노드를 기동시켰다(격리 실측: exit 3 → launch-agent 5건).
    측정 불능은 어떤 게이트에서도 통과가 아니다.

    ★우회가 '판정 불능'에만 적용되는 이유: 명시적 kill-switch(exit 4·PAUSED 파일)까지 env 로
      풀어주면 봉인이 아니라 뒷문이 된다. 자기잠금 방지는 '모르는 상태'에서만 필요하다."""
    if paused_file:
        return _GateVerdict(False, 4, "kill-switch(paused) — 편성 보류(PAUSED 파일: %s)"
                            % paused_file)
    if code == 0:
        return _GateVerdict(True, 0, "")
    if code == 4:
        return _GateVerdict(False, 4, "kill-switch(paused) — 편성 보류(gate-check 존중 · exit 4)")
    base = "gate-check 판정 불능(exit %s)" % code
    tail = (err or "").strip().replace("\n", " ")[:120]
    if tail:
        base += " · stderr=%s" % tail
    if bypass:
        return _GateVerdict(True, code, base + " — %s=1 명시 우회로 진행(fail-closed 해제)"
                            % GATE_BYPASS_ENV)
    return _GateVerdict(False, code, base + " — 안전상 편성 보류. 데몬 확인 후 재시도"
                        "(강제 진행: %s=1)" % GATE_BYPASS_ENV)


def gate_check():
    """cys gate-check → 편성 진행 허용 여부(_GateVerdict · bool 호환). 판정식은 _gate_verdict 참조.
    PAUSED 파일이 적중하면 데몬을 조회하지 않는다(파일 존재 = paused · 데몬 무응답에도 정지 관철)."""
    hit = _paused_file_hit()
    if hit:
        return _gate_verdict(4, "", hit, False)
    code, _out, err = _run(["cys", "gate-check"], timeout=10)
    return _gate_verdict(code, err, None, _truthy_env(GATE_BYPASS_ENV))


# ── ② 소켓키 싱글플라이트 락(fcntl/msvcrt — cys-dept reg_upsert 패턴 재사용·Sim S2-3/S2-6) ──
# ★_lk 실패 방향 — 두 플랫폼이 **다르다**(WP6 리뷰 동시성 항목 · 2026-09-15):
#   · POSIX fcntl.flock — blocking=False: 보유자 있으면 즉시 BlockingIOError(errno EAGAIN=EWOULDBLOCK).
#     blocking=True: **무기한 대기**(보유자가 해제·fd 닫기·프로세스 사망할 때까지 — 멈춘 보유자 = 영원한 정지).
#   · Windows msvcrt.locking — LK_NBLCK: 즉시 OSError(errno EACCES). LK_LOCK: 1초 간격 10회 재시도 뒤
#     OSError(EDEADLOCK) = **≈10s 유한**. 즉 같은 blocking=True 가 POSIX 는 무기한, Windows 는 ≈10s 다.
#   · 둘 다 부재(폴백): 무잠금 no-op — 항상 즉시 획득(직렬화 없음 · 실패 없음).
#   따라서 대기가 필요한 호출부는 blocking=True 를 쓰지 말고 **비블로킹 + 유계 재시도**로 상한을 스스로
#   정한다(_state_write_lock · STATE_WRITE_LOCK_WAIT_SEC). 현재 blocking=True 를 넘기는 호출부는 0 이다.
try:
    import fcntl

    def _lk(f, blocking=False):  # blocking=True 는 무기한(위 실패 방향 참조) — 호출부 0
        fcntl.flock(f, fcntl.LOCK_EX | (0 if blocking else fcntl.LOCK_NB))

    def _ulk(f):
        try:
            fcntl.flock(f, fcntl.LOCK_UN)
        except OSError:
            pass
except ImportError:  # Windows: fcntl 부재 → msvcrt 바이트락(파일 닫힘 시 해제)
    try:
        import msvcrt

        def _lk(f, blocking=False):  # LK_LOCK 은 ≈10s 유한(위 실패 방향 참조) — 호출부 0
            msvcrt.locking(f.fileno(), msvcrt.LK_LOCK if blocking else msvcrt.LK_NBLCK, 1)

        def _ulk(f):
            try:
                f.seek(0)
                msvcrt.locking(f.fileno(), msvcrt.LK_UNLCK, 1)
            except OSError:
                pass
    except ImportError:
        def _lk(f, blocking=False):
            pass

        def _ulk(f):
            pass


class _singleflight(object):
    """소켓키별 싱글플라이트 락 컨텍스트 — 동시 2회(연타+심박) 진입 시 1회만 편성.
    획득 실패(이미 진행 중) → acquired=False (호출부는 no-op 종료)."""

    def __init__(self, socket):
        root = _state_root()
        os.makedirs(root, exist_ok=True)
        self.path = os.path.join(root, ".lock-" + _sanitize_key(socket))
        self._f = None
        self.acquired = False

    def __enter__(self):
        try:
            self._f = open(self.path, "a+")
            _lk(self._f)
            self.acquired = True
        except (OSError, IOError):
            self.acquired = False
            if self._f:
                try:
                    self._f.close()
                except OSError:
                    pass
                self._f = None
        return self

    def __exit__(self, *exc):
        if self._f:
            _ulk(self._f)
            try:
                self._f.close()
            except OSError:
                pass
            self._f = None
        return False


# 하위호환 별칭(계약 테스트가 acquire_lock 도 허용).
def acquire_lock(socket):
    return _singleflight(socket)


# ── ③ 상태 판정(순수 함수 · test_formation #2~#5) ──
def classify(installed=None, live=None, resource_ok=True, external_roles=None):
    """설치 CLI 집합 · 라이브 역할 집합 · 자원 여유 → 상태 문자열.
      resource_ok False               → pending-resource
      installed 공집합(CLI 전무)        → pending-cli:{roles}
      의무 5역할 전부 live ∧ 필수 CLI 전부 → complete
      그 외(일부 설치·부팅 중)          → partial:{missing_clis|booting}
    complete 는 master+4종 전부일 때만(Sim S2-5).

    external_roles=None → env CYS_FORMATION_EXTERNAL_ROLES 반영(미설정=공집합=현행 동작 동일).
    제외된 역할은 **결원으로 세지 않는다** — 외부 세션이 담당하므로 그 부재가 complete 를 막지 않는다.
    ★REQUIRED_CLIS 는 파생시키지 않는다(무수정): master 제외 시에도 남은 cso·worker 가 claude 를
      쓰므로 필수 CLI 집합은 동일하고, 정적으로 두는 편이 부분 설치 오판(Sim S2-5) 차단에 보수적이다."""
    installed = set(installed or [])
    live = set(live or [])
    if not resource_ok:
        return "pending-resource"
    required = set(effective_required_roles(external_roles))
    missing_clis = sorted(REQUIRED_CLIS - installed)
    if not installed:
        return "pending-cli:" + ",".join(sorted(required))
    if required.issubset(live) and not missing_clis:
        return "complete"
    if missing_clis:
        return "partial:" + ",".join(missing_clis)
    # 필수 CLI 전부 설치·자원 여유이나 아직 전 역할 미기동 → 편성 진행 중.
    return "partial:booting"


def state_kind(state):
    """상태 문자열 → 접두(complete/partial/pending-cli/pending-resource/failed)."""
    return state.split(":", 1)[0]


# ── W3(T3): 배너 수명 신호 매핑 — feed --kind(UI 배너 판정) · EVT 타입(음성/HUD 트랙) ──
# UI 배너 소멸/갱신은 데몬 feed 버스(feed.item.created, payload.kind)가 담당하고(ui bootbanner.ts),
# EVT 는 별개 층(음성·HUD, javis_event.py 계약)이다 — handlers.rs:2814 층 분리 주석과 정합.
# ★기지 한계 명문(T9 오너 고지): 현 앱 리비전의 ui/src 에는 formation-* kind 의 소비자
# (bootbanner.ts)가 부재하다 — formation-complete 가 boot-warning 배너를 지우는 배선은 별도
# 앱 릴리스 게이트다. 그래도 feed 발행은 **전이 시에만**(기존 스팸 억제 관례) 유지한다:
# 소비자가 실리는 순간 이 신호가 그대로 배너 수명이 된다(발행측 무수정).
_STATE_FEED_KIND = {"complete": "formation-complete", "partial": "formation-partial",
                    "pending-cli": "formation-pending", "pending-resource": "formation-pending",
                    "failed": "formation-failed"}
_STATE_EVT = {"complete": "boot.formation.complete", "partial": "boot.formation.partial",
              "pending-cli": "boot.formation.pending", "pending-resource": "boot.formation.pending",
              "failed": "boot.formation.failed"}


def feed_kind_for_state(state):
    """상태 → cys feed --kind. complete=배너 소멸·partial=배너 갱신·그 외=정보성(순수·테스트 대상)."""
    return _STATE_FEED_KIND.get(state_kind(state), "formation")


def evt_type_for_state(state):
    """상태 → EVT v2 타입(boot.formation.*) 또는 None(순수·테스트 대상)."""
    return _STATE_EVT.get(state_kind(state))


# ── 라이브 로스터 관측(cys status --json · agent 생존 인지) ──
def _canonical_role(role):
    """변형 역할(cso-1·worker-2·reviewer-gemini-x)을 의무 역할 기준으로 귀속(순수·self-test 핀)."""
    if role == "master":
        return "master"
    if role == "cso" or role.startswith("cso-"):
        return "cso"
    if role == "worker" or role.startswith("worker-"):
        return "worker"
    if role.startswith("reviewer-gemini"):
        return "reviewer-gemini"
    if role.startswith("reviewer-codex"):
        return "reviewer-codex"
    return role


# ── 외부(cys 밖) 역할 제외 — env CYS_FORMATION_EXTERNAL_ROLES (2026-08-01) ──
def _external_roles():
    """env CYS_FORMATION_EXTERNAL_ROLES → 편성에서 제외할 역할 집합(콤마 구분·공백 허용).

    미설정/빈값 = 공집합 = **현행 동작 완전 보존**(어떤 판정·생성 경로도 달라지지 않는다).
    값은 `_canonical_role` 로 정규화하므로 `worker-2` 같은 변형 표기도 의무 역할로 귀속된다.
    미지 역할 문자열은 아무것에도 매칭되지 않아 무해(하드 실패 없음 — 편성이 env 오타로 멈추면 안 된다)."""
    raw = os.environ.get("CYS_FORMATION_EXTERNAL_ROLES") or ""
    return frozenset(_canonical_role(x.strip()) for x in raw.split(",") if x.strip())


def effective_required_roles(external=None):
    """제외 후 실제 편성 대상 역할(REQUIRED_ROLES 순서 보존 튜플).

    external=None → env 조회(운영 기본) / external=() → 제외 없음(순수 호출·테스트용)."""
    ext = _external_roles() if external is None else set(external)
    return tuple(r for r in REQUIRED_ROLES if r not in ext)


def _external_note():
    """detail·상태파일용 제외 표기(관측 가능성). 미설정이면 **빈 문자열** = detail 바이트 동일."""
    ext = sorted(_external_roles())
    return (" · external-roles 제외: %s" % ",".join(ext)) if ext else ""


def _roster_from_status(obj, require_live_agent=True):
    """`cys status --json`(org.status) surfaces → 역할 집합(순수·self-test 핀).

    ★agent 사망 인지(2026-07-27 hotfix): 종전 판정은 'pane 에 role 이 있으면 생존'이라, agent 가
      전부 죽고 셸만 남은 부서(라이브 실측: 8노드 agent_alive=false)를 **complete 로 오판**해
      편성 복구가 영영 발화하지 않았다. agent_alive is False = 그 좌석의 agent 사망 → 역할 부재로
      본다(재기동 대상). agent_alive is None 은 '등록된 agent 없음'(수동 new-surface 빈 셸)이라
      종전 의미(좌석 점유=생존)를 그대로 둔다 — 온보딩·입양 경로(boot_node)가 그 위에 서 있다.
    require_live_agent=False 는 좌석 존재만 묻는 관측(=구 동작) — master 좌석 재생성 판단 전용."""
    roles = set()
    for s in (obj or {}).get("surfaces") or []:
        if s.get("exited"):
            continue
        role = s.get("role") or ""
        if not role:
            continue
        # 0156-DEADSHELL (A57): `bare_shell` = the daemon says that only a plain shell is left here (or that none ever sat down).
        if require_live_agent and (s.get("agent_alive") is False or s.get("bare_shell") is True):
            continue
        roles.add(_canonical_role(role))
    return roles


def _roster_from_list_tsv(text):
    """`cys list` TSV → 역할 집합(순수·구 폴백 경로). agent 생존은 이 출력에 없다(=agent 맹목)."""
    roles = set()
    for line in (text or "").splitlines():
        f = line.rstrip("\n").split("\t")
        if len(f) < 4:
            continue
        role = f[1][5:] if f[1].startswith("role=") else ""
        if f[3].strip().endswith("true"):  # exited 무시
            continue
        if not role:
            continue
        roles.add(_canonical_role(role))
    return roles


_LANE_PAUSED = {}   # 0156-DEADSHELL-2: socket -> the lane's own pause, out of the same status answer as its roster


def _live_roles(socket, require_live_agent=True):
    """라이브 역할 집합. 파싱 불가/데몬 부재 → None.

    1차 `cys status --json`(agent_alive 노출 = agent 사망 인지) · 실패 시 `cys list` TSV 폴백
    (구 동작 = agent 맹목). 폴백은 새 결함을 만들지 않는다 — 종전과 같은 판정으로 되돌아갈 뿐이다.
    ★S9 N1: 빈·깨진 본문 = 모름(None · 빈 팀 set() 은 surfaces 목록이 있는 대답뿐) · 대답한 데몬의 신원을 대조한다."""
    env = dict(os.environ, CYS_NO_AUTOSTART="1")
    if socket:
        env["CYS_SOCKET"] = socket
    _LANE_PAUSED.pop(socket, None)   # not readable = not known = no new hold
    try:
        r = subprocess.run(["cys", "status", "--json"], capture_output=True, text=True,
                           timeout=15, env=env)
        obj = json.loads(r.stdout) if r.returncode == 0 else None
        if isinstance(obj, dict) and isinstance(obj.get("surfaces"), list):
            _LANE_PAUSED[socket] = obj.get("paused") is True
            rows = obj["surfaces"]   # ★S9 F3·R2: 빈 목록만 '확인된 빈 팀' · 유효 행(role 이 null·문자열인 dict) 없는 목록 = 모름
            ok = _from_lane(socket, obj, env) and (not rows or any(
                isinstance(s, dict) and "role" in s and (s["role"] is None or isinstance(s["role"], str)) for s in rows))
            return _roster_from_status(obj, require_live_agent) if ok else None
    except Exception:
        pass
    try:
        r = subprocess.run(["cys", "list"], capture_output=True, text=True,
                           timeout=15, env=env)
    except Exception:
        return None
    rows = [x.split("\t") for x in (r.stdout or "").splitlines()]   # ★S9 F3·R2: 유효 행(4칸·surface:N·role=) 없는 폴백 = 모름
    if r.returncode != 0 or not any(len(f) >= 4 and f[0][:8] == "surface:" and f[0][8:].isdigit()
                                    and f[1].startswith("role=") for f in rows) or not _from_lane(socket, None, env):
        return None
    return _roster_from_list_tsv(r.stdout or "")


def _from_lane(socket, obj, env):
    """★S9 N1: 대답한 데몬이 그 레인인가 — status 의 socket_path(없으면 `cys identify`, rc 0 만) 대조 · base 는 무대조 ·
    판독 불가 = 아니다. ★F2: POSIX 는 실제 경로(~ 확장·심링크 해소)로 · Windows 이름 있는 파이프는 normcase(normpath)."""
    if not socket:
        return True
    sp = obj.get("socket_path") or (obj.get("daemon") or {}).get("socket_path") if isinstance(obj, dict) else None
    if not sp:
        try:
            r = subprocess.run(["cys", "identify"], capture_output=True, text=True, timeout=15, env=env)
            sp = json.loads(r.stdout).get("socket_path") if r.returncode == 0 else None
        except Exception:
            sp = None
    if not (isinstance(sp, str) and sp):
        return False
    key = (lambda p: os.path.normcase(os.path.normpath(p))) if os.name == "nt" else \
        (lambda p: os.path.realpath(os.path.expanduser(p)))
    return key(sp) == key(socket)


def _installed_clis():
    """probe_cli(로그인셸 우산) 로 claude/agy/codex 설치 여부 판정 → 설치된 CLI 집합.
    ★경로 가드는 모듈 최상단(SELF_DIR 직후)에 있다 — 재시도 사다리를 두지 않는다.
      사다리는 '첫 시도는 무방비'를 구조적으로 내포했다(A3). 부재는 그냥 set()."""
    try:
        import javis_cli_probe
    except ImportError:
        return set()
    return {c for c in REQUIRED_CLIS if javis_cli_probe.probe_cli(c)}


# ── ④ 자원 게이트(javis_resource_gate.py check — hard=pending-resource · hard 축 servers/nodes/
#      fleet_cpu_ratio/context_pct + opt-in formation_budget(W6 접점 · env CYS_FORMATION_BUDGET 없으면
#      무발화) · `load_ratio` 는 soft 전용이라 hard 축이 아니다(0.14.31)) ──
# 재시도(무플래그) 호출 timeout — 본 호출(30s)보다 짧게(R3-P03-1 권고 15s).
RESOURCE_RETRY_TIMEOUT_S = 15


def _gate_path():
    """자원 게이트 경로 seam(테스트 치환점) — 부재면 None."""
    gate = os.path.join(PACK_DIR, "bin", "javis_resource_gate.py")
    return gate if os.path.isfile(gate) else None


def _resource_branch(code):
    """게이트 exit → 분기(순수·self-test 핀 — ★T9 재명세·R3-P03-1):
      2        → 'block'     hard 차단(자원 hard 또는 W6 예산 초과)
      64·70    → 'retry'     스큐(사용오류)/게이트 내부오류 — loud 후 **무플래그 1회 재시도**
      127      → 'exec-fail' 실행실패 단일 버킷(부재·타임아웃은 _run 이 127 하나로 접는다 —
                              stderr 로만 구분) — loud·무재시도·진행
      그 외     → 'proceed'   0 allow·1 soft 등 = 진행"""
    if code == 2:
        return "block"
    if code in (64, 70):
        return "retry"
    if code == 127:
        return "exec-fail"
    return "proceed"


def _gate_json(out):
    """게이트 stdout → JSON dict 또는 None(빈·파손·비dict — 라벨은 '축 미상' 으로 접힌다). 순수."""
    try:
        obj = json.loads(out or "")
    except ValueError:
        return None
    return obj if isinstance(obj, dict) else None


def _nodes_only_hard(gate_json):
    """★오너 직접 지시 2026-10-22 「부서 만들기 무한으로 하고, 제약을 해제해. 내가 자원보고 조절할 것이다.」
    부서 편성은 노드 '개수' 대리지표로 막지 않는다 — hard 원인이 nodes 하나뿐이면 가청(loud) 진행한다.
    실자원 축(servers·fleet_cpu_ratio·context_pct·formation_budget)이 hard 면 종전대로 막는다.
    오너가 CYS_FORMATION_NODES_HARD=1 을 주면 종전대로 nodes 로도 막는다."""
    if os.environ.get("CYS_FORMATION_NODES_HARD") == "1":
        return False
    if not isinstance(gate_json, dict):
        return False
    hard = [t for t in (gate_json.get("trips") or []) if isinstance(t, dict) and t.get("level") == "hard"]
    if not hard or any(t.get("metric") != "nodes" for t in hard):
        return False
    sys.stderr.write("[formation] 자원 게이트 hard 원인 = nodes %s/%s 하나뿐 — 노드 수 단독 hard 는 편성을 막지 않는다(부서 수 무제한 규칙) · 편성 진행"
                     "(실자원 축은 그대로 차단 · 되돌리려면 CYS_FORMATION_NODES_HARD=1)\n"
                     % (hard[0].get("value"), hard[0].get("hard")))
    return True


def _resource_verdict(socket):
    """javis_resource_gate.py check → (ok, gate). ok=False 는 pending-resource(hard) · gate 는 그 판정을
    낸 호출의 stdout JSON dict(파싱 불가·게이트 부재·실행 실패면 None).

    ★A2(SURVEY B2 · 2026-09-03): 종전 `_resource_ok` 는 `code, _out, err = _run(...)` 로 게이트 stdout
    (JSON `trips` = 어느 metric 이 hard 인지)을 **버려서**, ensure ④ 가 고정 문구 "곱셈 자원 예산 hard"
    를 상태파일·피드에 찍었다 — 곱셈 축은 env CYS_FORMATION_BUDGET 없이는 무발화라 기본 설치에서는
    servers/nodes/fleet_cpu_ratio/context_pct 중 하나가 원인이고 그 문구는 항상 거짓 라벨이었다.
    (0.14.31 부터 `load_ratio` 는 soft 전용 — hard 원인 후보가 아니다.) 이 함수는
    호출 형상·재시도·127 분기를 **한 줄도 바꾸지 않고** stdout 만 살려 돌려준다 — 판정(ok)은 종전과
    동일하다(self-test 의 `_resource_ok` 핀 ①~⑤ 무수정 통과가 그 증거).

    ★W6 곱셈 편성 예산: --formation-size 로 이 레인 편성 크기를 전달 → 게이트가 투영
    (측정 노드+부서수×편성크기)을 CYS_FORMATION_BUDGET 과 대조해 초과 시 hard(exit 2).
    (T9 에서 게이트 쪽 --formation-size 가 실제로 구현됐다 — 종전에는 매 호출이 exit 64 로
    접혀 이 게이트가 아무것도 재지 않는 사문이었다. R3-P03-1 실측.)

    ★분기 재명세(T9): '측정 불능=통과' 를 침묵으로 남기지 않되(전 실패 경로 loud), 게이트
    자체 결함이 편성을 영구 봉쇄하지도 않게 한다(문서화된 절충 — 봉쇄 축 유계는 시도 원장이
    담당). 64/70 재시도가 무플래그인 이유: 64 는 버전 스큐(구 게이트가 --formation-size 를
    모름)가 최빈 원인이고 70 도 신축(예산 축) 크래시 가능성이 있어, 축소 호출 1회가 스큐를
    해소한다. 127 재시도는 원인(실행환경)이 동일해 무의미 — 무재시도."""
    gate = _gate_path()
    if gate is None:
        return True, None
    py = sys.executable or "python3"
    # ★R2(리뷰 major): 게이트의 **레인 종속 판정**(부트 유예 300s · hard 보류 래치)은 이 호출이
    #   어느 레인을 위한 것인지 알아야 한다. 종전엔 받은 `socket` 을 자식에 전혀 알리지 않아,
    #   실제 호출자(base 데몬 builtin `formation-heartbeat` 가 전 부서 소켓을 순회하는 셸 루프)의
    #   자식이 **항상 base 의 boot-epoch·래치**를 봤다 — 부서 데몬 재시작 직후(= 좌석 전멸 부서의
    #   자동 복구 구간)에 신설 hard 축의 유예가 0 이었다(실측: base env → boot_elapsed=158781.6 ·
    #   hard_block / 부서 env → boot_elapsed=8.9 · boot_grace → soft_warn).
    #   ★`CYS_SOCKET` 이 아니라 전용 변수로 나른다: 그 이름은 `cys` CLI 가 읽어서 게이트 안의
    #     원장 조회(`cys ps`) 대상까지 바꾸고, 그러면 base 원장이 servers 집계에서 빠진다.
    #   ★플래그가 아니라 env 인 이유: 구 게이트는 미지 플래그에 EX_USAGE(64)를 내고 이 함수는 그것을
    #     '스큐' 로 읽어 축소 재시도를 한다 — 버전 스큐 창에서 판정이 흔들린다. env 는 무시될 뿐이다.
    kw = {"timeout": 30}
    if socket:
        kw["env"] = dict(os.environ, CYS_GATE_LANE_SOCKET=str(socket))
    code, out, err = _run(
        [py, gate, "check", "--json", "--formation-size", str(len(REQUIRED_ROLES))], **kw)
    branch = _resource_branch(code)
    if branch == "block":
        gj = _gate_json(out)
        if _nodes_only_hard(gj):
            return True, gj
        return False, gj
    if branch == "retry":
        sys.stderr.write("[formation] 자원 게이트 측정 실패(exit %s — 스큐/내부오류) — "
                         "무플래그 1회 재시도\n" % code)
        # ★재시도도 **같은 레인**이어야 한다(codex R2 A1) — 축소 재시도는 플래그만 줄인다.
        kw2 = {"timeout": RESOURCE_RETRY_TIMEOUT_S}
        if socket:
            kw2["env"] = dict(os.environ, CYS_GATE_LANE_SOCKET=str(socket))
        code2, o2, _e2 = _run([py, gate, "check", "--json"], **kw2)
        if code2 == 2:
            gj2 = _gate_json(o2)
            if _nodes_only_hard(gj2):
                return True, gj2
            return False, gj2
        if code2 not in (0, 1):
            sys.stderr.write("[formation] 재시도도 측정 실패(exit %s) — loud 진행"
                             "(측정불능≠통과 원칙의 문서화된 절충: 게이트 결함이 편성을 "
                             "영구 봉쇄하지 않게)\n" % code2)
        return True, _gate_json(o2)
    if branch == "exec-fail":
        sys.stderr.write("[formation] 자원 게이트 실행 실패(exit 127 — 부재/타임아웃 단일 "
                         "버킷: %s) — 무재시도·loud 진행\n"
                         % ((err or "").strip().replace("\n", " ")[:120]))
        return True, None
    return True, _gate_json(out)


# ensure ④ 라벨용 마지막 게이트 JSON(소켓키별 · 같은 프로세스 · 파생) — _resource_ok 가 쓰고 ensure 가 읽고 비운다.
_RESOURCE_GATE_LAST = {}


def _resource_ok(socket):
    """편성 착수 자원 여유(bool · False=pending-resource) — ensure ④ 가 소비하는 **유일한** 자원 seam.

    ★반환형은 bool 그대로다(self-test `is False/True` 핀 · test_formation._ensure_harness 의
      `_resource_ok` 스텁 호환). 게이트 JSON 은 반환값이 아니라 _RESOURCE_GATE_LAST 슬롯으로 나른다 —
      ensure 가 _resource_verdict 를 **직접** 부르면 harness 스텁이 무력화돼 테스트가 실 게이트
      (ps·부서 소켓 glob·`cys status --socket`)를 두드린다(밀폐 파괴 — gate_check 의 _GateVerdict
      주석 "ensure 가 소비하는 seam 을 하나로 유지" 와 같은 이유). bool 만 돌려주는 스텁 레인에서는
      슬롯이 비어 라벨이 '축 미상(JSON 없음)' 으로 접힌다(측정 불능을 특정 축으로 위장하지 않음)."""
    ok, gate = _resource_verdict(socket)
    _RESOURCE_GATE_LAST[_sanitize_key(socket)] = gate
    return ok


def _resource_gate_last(socket):
    """직전 _resource_ok(socket) 이 받은 게이트 JSON(없으면 None) — ensure ④ 라벨 전용 · 읽고 비운다
    (stale 라벨 방지: 다음 호출이 스텁이어도 이전 실측 JSON 이 재사용되지 않는다)."""
    return _RESOURCE_GATE_LAST.pop(_sanitize_key(socket), None)


# ── ★A2 라벨 순수 함수(self-test·test_formation_gate_label 핀) — 게이트 JSON → detail/피드/상태파일 ──
def _hard_trips(gate):
    """게이트 JSON → level=='hard' 인 trips(순수 · 파손 항목 무시 · 게이트 순서 보존)."""
    if not isinstance(gate, dict):
        return []
    trips = gate.get("trips")
    if not isinstance(trips, list):
        return []
    return [t for t in trips
            if isinstance(t, dict) and t.get("level") == "hard" and t.get("metric")]


def _axes_text(gate):
    """hard 축 표기 "nodes 44/42[ · servers 3/3]"(value/hard 는 게이트 값 그대로) — 없으면 ""."""
    return " · ".join("%s %s/%s" % (t["metric"], t.get("value"), t.get("hard"))
                      for t in _hard_trips(gate))


def _resource_detail(gate):
    """ensure ④ 상태파일 detail(순수) — 게이트가 hard 로 판정한 **실제 축**을 적는다:
      "자원 게이트 hard — nodes 44/42 · 편성 대기"(복수 축은 " · " 연결)
    JSON 부재(None)면 "축 미상(JSON 없음)", JSON 은 있으나 hard 트립이 없으면 "축 미상(hard trips 없음)"
    — 측정 불능을 특정 축(종전 '곱셈')으로 위장하지 않는다(SURVEY B2 거짓 라벨의 정정)."""
    axes = _axes_text(gate)
    if axes:
        return "자원 게이트 hard — %s · 편성 대기" % axes
    return "자원 게이트 hard — 축 미상(%s) · 편성 대기" % (
        "JSON 없음" if gate is None else "hard trips 없음")


def _resource_feed_body(gate):
    """pending-resource 피드 본문(순수) — detail 과 같은 축 표기. 축 미상이면 축 괄호 없이(종전 고정
    문구 '곱셈 자원 예산 초과' 폐기)."""
    axes = _axes_text(gate)
    if axes:
        return "자원 게이트 hard(%s) — 자원 정리 후 자동 재시도됩니다." % axes
    return "자원 게이트 hard — 자원 정리 후 자동 재시도됩니다."


def _gate_compact(gate):
    """상태파일 `gate` 키용 축약(verdict·trips·warnings·measured — checks 는 trips 상위집합이라 제외).
    dict 가 아니거나 네 키가 전부 없으면 None(= 키 생략 · 바이트 동일 규약)."""
    if not isinstance(gate, dict):
        return None
    out = {k: gate[k] for k in ("verdict", "trips", "warnings", "measured") if k in gate}
    return out or None


# ── ★T9(P3-1): 역할별 시도 원장 — boot_supervisor 4중 유계 계약의 pack 측 동형 이식 ──
# 폭주 앵커 ①의 직접 방어: ensure 에 시도 상한·쿨다운이 전무하면 주기 틱(10분)+크래시루프
# 조합에서 5좌석×8부서×6회/시 스폰이 무기한 지속된다(P3-1 치명위험 판정). boot_supervisor.rs
# 의 MAX_ATTEMPTS=3·선형 백오프 쿨다운(RETRY_COOLDOWN_SECS×시도수)을 동형으로 옮긴다
# (바이너리 무접촉 — 감독자 유계는 P2 인텐트 경로 전용이라 formation 직스폰 경로 비적용).
# 저장은 formation 상태파일의 "attempts" 키(역할당 1항목 — carry-forward·수명 만료 회수로 유계).
# 소진(=MAX 도달)은 loud 후 보류하되 **영구 봉쇄는 아니다**: (a)역할 생존 관측 시 리셋
# (b)FORMATION_ATTEMPT_RESET_S 경과 시 원장 만료 — 유계율(역할당 3회/윈도)로 폭주와
# 자가치유(편성이 agent 전멸 부서의 유일 복구 경로 — 치명 ③)를 양립시킨다.
FORMATION_MAX_ATTEMPTS = 3            # boot_supervisor MAX_ATTEMPTS 동형
FORMATION_RETRY_COOLDOWN_S = 30.0     # boot_supervisor RETRY_COOLDOWN_SECS 동형(선형 백오프)
FORMATION_ATTEMPT_RESET_S = 21600.0   # 소진 래치 수명(6h) — 만료 후 재시도 재개(영구 봉쇄 방지)
FORMATION_PROVEN_S = 3600.0           # 0156-DEADSHELL: a seat seen living clears its ledger only this long after its last start
# ★A2(SURVEY B3 Q2-①) 시도 원장 보류 feed 의 제목 — **유일 등재소**.
#   이 축(원장 보류)은 상태 kind 전이 축(_feed_for_state)과 **다른 축**이다: 같은 kind 안에서도
#   보류 목록이 바뀌면 발화하고, kind 가 바뀌어도 보류가 같으면 침묵한다. 두 축을 한 리스트로
#   세는 소비자(테스트 하네스)는 이 제목으로 축을 가른다 — 문자열 사본을 만들면 드리프트한다.
HELD_FEED_TITLE = "부서 팀 편성 보류(시도 원장)"
# A4578 S1 R1: javis_boot_node exit 3 = the daemon holds this seat (login folder unknown; it noticed it once).
HELD_LOGIN_FOLDER = "held_login_folder"


def _attempts_carry(prev_obj, live, now=None):
    """이전 상태파일의 attempts 원장 → 이월본(순수·self-test 핀).

    회수 규칙(유계 보장): ①생존 관측 역할 = 완주 → 항목 리셋(제거) ②수명 만료
    (now-last_at ≥ FORMATION_ATTEMPT_RESET_S) → 회수 ③파손 항목 → 폐기(원장이 편성을
    영구 봉쇄하지 않게 — 파손은 재시도 1회 추가로 접힌다·유계 1회·수용)."""
    now = time.time() if now is None else now
    out = {}
    for role, e in (prev_obj.get("attempts") or {}).items():
        if role in (live or set()):
            continue
        try:
            cnt, last = int(e.get("count", 0)), float(e.get("last_at", 0))
        except (TypeError, ValueError, AttributeError):
            continue
        if cnt <= 0 or now - last >= FORMATION_ATTEMPT_RESET_S:
            continue
        out[role] = {"count": cnt, "last_at": last}
    return out


def _attempt_gate(attempts, role, now=None):
    """역할 스폰 시도 허용 판정(순수·self-test 핀) → (verdict, why).
    verdict ∈ 'go'(허용) / 'cooldown'(백오프 중 — 이번 틱 skip) / 'exhausted'(소진 — 보류)."""
    now = time.time() if now is None else now
    e = attempts.get(role)
    if not e:
        return "go", ""
    cnt, last = e["count"], e["last_at"]
    if cnt >= FORMATION_MAX_ATTEMPTS:
        return "exhausted", ("역할 %s 시도 %d/%d 소진 — 보류(리셋: 역할 생존 관측 또는 %.0fs 경과)"
                             % (role, cnt, FORMATION_MAX_ATTEMPTS, FORMATION_ATTEMPT_RESET_S))
    wait = FORMATION_RETRY_COOLDOWN_S * max(cnt, 1)   # 선형 백오프(감독자 동형)
    if now - last < wait:
        return "cooldown", ("역할 %s 쿨다운(%.0fs 필요·%.0fs 경과) — 이번 틱 skip"
                            % (role, wait, now - last))
    return "go", ""


def _attempt_record(attempts, role, now=None):
    """실제 스폰 시도 1회를 원장에 기록(카운트+타임스탬프 — in-place)."""
    now = time.time() if now is None else now
    e = attempts.get(role) or {}
    try:
        cnt = int(e.get("count", 0))
    except (TypeError, ValueError):
        cnt = 0
    attempts[role] = {"count": cnt + 1, "last_at": now}


# ── ⑤⑥ 노드 부착(전부 javis_boot_node 재사용 — 신규 spawn 로직 0) ──
def _boot_node(role, socket, cwd=None, timeout=200):
    """javis_boot_node 재사용 — 입양 경로(점유만·미각성 seat 에 claude 부착)·already_up 멱등.
    반환: (ok bool, detail)."""
    # ★외부 역할 방어선(2026-08-01): 외부 세션이 담당하는 역할에는 좌석을 만들지도 붙이지도 않는다.
    #   ensure 의 order 필터가 1차 차단이고 이건 다른 호출자까지 덮는 2차 방어선이다(env 미설정=무영향).
    if role in _external_roles():
        return False, "external-role(%s) — 좌석 생성·부착 skip(외부 세션 담당)" % role
    node = os.path.join(PACK_DIR, "bin", "javis_boot_node.py")
    if not os.path.isfile(node):
        return False, "javis_boot_node.py 부재"
    py = sys.executable or "python3"
    argv = [py, node, "--role", role, "--agent", ROLE_AGENT.get(role, "claude"), "--json"]
    if cwd:
        argv += ["--cwd", cwd]
    env = dict(os.environ, CYS_NO_AUTOSTART="1")   # ★S9 N1: boot_node 와 그 자식 `cys` 도 데몬을 띄우지 않는다
    if socket:
        env["CYS_SOCKET"] = socket
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout, env=env)
        if r.returncode == 3:
            return False, HELD_LOGIN_FOLDER
        return r.returncode == 0, (r.stdout or r.stderr or "").strip()[:200]
    except Exception as e:
        return False, "boot_node 예외: %s" % e


def _ensure_master_seat(socket, cwd):
    """master 자리 확보: seat 닫힘 → new-surface --role master 재생성(node-recover·Sim S2-7).
    빈 셸/미각성 → boot_node 입양 경로가 claude 부착. 이미 각성 → no-op(already_up)."""
    # ★외부 역할 방어선(2026-08-01): master 가 cys 밖 외부 세션이면 **좌석을 만들지 않는다**.
    #   빈 zsh 좌석은 `--to master` 트래픽을 삼키는 유령이 된다(이 잡의 존재 이유). env 미설정=무영향.
    if "master" in _external_roles():
        return False, "external-role(master) — new-surface·입양 skip(외부 세션 담당)"
    # ★좌석 존재만 묻는다(require_live_agent=False): agent 가 죽은 master 좌석은 **재생성 대상이
    # 아니라 입양 대상**이다 — 살아있는 좌석에 new-surface --role master 를 또 쏘면 role 점유 충돌·
    # litter surface 가 된다. 죽은 agent 의 복구는 아래 _boot_node(입양 경로)가 담당한다.
    roles = _live_roles(socket, require_live_agent=False)
    if roles is None:
        return None, "lane-down"   # ★S9 F5: 부서장 자리 재확인 모름 = new-surface·기동 0(호출자는 이 틱의 기동을 멈춘다)
    env = dict(os.environ)
    if socket:
        env["CYS_SOCKET"] = socket
    if "master" not in roles:
        # seat 부재로 판단 → 재생성(빈 셸). 이후 boot_node 입양이 claude 부착.
        argv = ["cys", "new-surface"]
        if socket:
            argv += ["--socket", socket]
        argv += ["--role", "master"]
        if cwd:
            argv += ["--cwd", cwd]
        _run(argv, timeout=20)  # 실패해도 boot_node 가 후속 판정 — graceful
    # 입양/각성은 boot_node 가 담당(입양 경로: 점유만 됐고 미각성이면 입양→주입).
    return _boot_node("master", socket, cwd)


# ── ⑦ 상태 파일 + feed 표면화(침묵 금지 C6) ──
# ★WP6 리뷰(동시성 · 2026-09-15): 정상 기록의 write-lock 대기는 **유계**여야 한다. 종전 `_lk(blocking=True)`
#   는 POSIX 에서 무기한 대기였고, 그 대기는 ensure 의 싱글플라이트 락을 **쥔 채** 일어나므로(③′·④·pending-cli·
#   ⑦ 기록 4곳) 보유자 하나가 멈추면 그 소켓의 편성 자가치유가 영원히 선다(Windows 는 LK_LOCK ≈10s 뒤 예외라
#   실패 방향이 갈렸다). 상한 = STATE_WRITE_LOCK_POLL_SEC × 40 = 2.0s — 정당한 보유는 JSON 수백 바이트의
#   tmp+replace 또는 read→replace(ms 단위)뿐이고, 심박 주기(10분) ≫ 2s ≪ Windows ≈10s 라 두 플랫폼이 같은
#   상한으로 수렴한다. 초과 = 이 판정 1회 미영속(loud WARN · 다음 ensure/심박이 재기록) — 침묵 드롭 아님.
STATE_WRITE_LOCK_POLL_SEC = 0.05
STATE_WRITE_LOCK_WAIT_SEC = 2.0
# 비블로킹 획득의 "보유자 있음" errno — POSIX flock LOCK_NB: EAGAIN(=EWOULDBLOCK) · Windows LK_NBLCK: EACCES.
# 그 외 errno(EBADF·EIO …)는 경합이 아니라 I/O 장애라 재시도 없이 즉시 던진다(호출부 WARN 경로).
_LOCK_BUSY_ERRNOS = frozenset((errno.EAGAIN, getattr(errno, "EWOULDBLOCK", errno.EAGAIN), errno.EACCES))


class _StateWriteLockTimeout(OSError):
    """write-lock 유계 대기 상한 초과(보유자 미해제) — _write_state 가 loud WARN 후 return 하는 신호."""


@contextlib.contextmanager
def _state_write_lock(path, blocking=True):
    """JSON 쓰기 구간만 직렬화한다 — 편성 싱글플라이트와 별개인 짧은 잠금.

    os.replace만으로는 read→replace 사이 최신 판정 덮어쓰기를 막을 수 없다.
    심박(blocking=False)은 획득 실패 시 즉시 포기(예외 → 호출부가 기록 생략)하고, 정상 기록(blocking=True)은
    **유계 대기**(비블로킹 재시도 STATE_WRITE_LOCK_POLL_SEC 간격 · 상한 STATE_WRITE_LOCK_WAIT_SEC) 뒤에 쓴다 —
    상한 초과면 _StateWriteLockTimeout(OSError) 을 던진다. 플랫폼 블로킹 락(_lk blocking=True)은 여기서 쓰지
    않는다(POSIX 무기한 · Windows ≈10s 로 상한이 갈린다 — ② _lk 실패 방향 주석).
    """
    with open(path + ".write-lock", "a+") as f:
        f.seek(0)  # Windows 바이트락도 모든 writer가 같은 위치를 잠근다.
        deadline = time.monotonic() + (STATE_WRITE_LOCK_WAIT_SEC if blocking else 0.0)
        while True:
            try:
                _lk(f, blocking=False)
                break
            except OSError as e:
                busy = e.errno in _LOCK_BUSY_ERRNOS
                if busy and blocking and time.monotonic() < deadline:
                    time.sleep(STATE_WRITE_LOCK_POLL_SEC)
                    continue
                if busy and blocking:
                    raise _StateWriteLockTimeout(
                        e.errno, "write-lock 대기 상한 %.1fs 초과(보유자 미해제)" % STATE_WRITE_LOCK_WAIT_SEC)
                raise  # 비블로킹 호출(심박) 즉시 포기 · 경합 아닌 I/O 장애는 재시도 없이 그대로
        try:
            yield
        finally:
            _ulk(f)


def _replace_state_obj(path, obj):
    """상태 JSON의 tmp+os.replace 원자 교체 — 정상 기록·심박 기록 공용."""
    import uuid
    # 락 미획득 심박도 쓰므로 임시파일을 공유하면 다른 writer의 JSON을 바꿀 수 있다.
    tmp = path + "." + uuid.uuid4().hex + ".tmp"
    try:
        with open(tmp, "w", encoding="utf-8", newline="\n") as f:
            json.dump(obj, f, ensure_ascii=False, indent=1)
            f.write("\n")
        os.replace(tmp, path)
    finally:
        try:
            os.unlink(tmp)
        except OSError:
            pass


def _write_state(socket, state, detail, roles_booted, attempts=None, gate=None, held=None, announced=None):
    root = _state_root()
    try:
        os.makedirs(root, exist_ok=True)
    except OSError as e:
        # ★SF-4(P3 수정 라운드): 원장 영속 실패 무음 금지 — 상태 dir 불가면 싱글플라이트 락
        #   makedirs 가 먼저 죽어 스폰 폭주는 불가(리뷰어 실측)하나, 침묵 return 은 '측정 불능
        #   침묵 금지' 위반이라 stderr 1줄 남긴다.
        sys.stderr.write("[formation] WARN: 상태 dir 생성 실패(%s) — 상태·시도 원장 미영속\n" % e)
        return None
    path = os.path.join(root, _sanitize_key(socket) + ".json")
    # ★P3-3(T10): "_doc" = 두-갈래 오인 차단의 기계 표기 — 이 파일은 전이 감지·시도 원장용
    #   **파생 캐시**이지 복원 정본이 아니다(정본=depts.json · 복원 리바이버 결박처). 소비자
    #   (org-audit 등)는 라이브 관측을 우선하고 이 파일은 updated_epoch 붙은 참고로만 쓴다.
    obj = {"_doc": "파생 캐시 — 복원 정본 아님(정본=depts.json)",
           "state": state, "kind": state_kind(state), "socket": socket or "",
           "detail": detail, "roles_booted": sorted(roles_booted),
           "updated_at": time.strftime("%Y-%m-%dT%H:%M:%S"),
           "updated_epoch": time.time()}
    # 외부 역할 제외의 기계 판독 표기(관측 가능성). ★비어 있으면 키를 넣지 않는다 —
    # env 미설정 레인의 상태파일이 종전과 **바이트 동일** 해야 회귀 판정이 가능하다.
    _ext = sorted(_external_roles())
    if _ext:
        obj["external_roles"] = _ext
    # ★T9 시도 원장(P3-1) — 비어 있으면 키를 넣지 않는다(위 external_roles 와 같은 규약:
    # 원장 무사용 레인의 상태파일 바이트 동일 보존).
    if attempts:
        obj["attempts"] = attempts
    # ★A2(SURVEY B2·B3): pending-resource 의 게이트 JSON 축약(gate) · 시도 원장 보류 목록(held) — 같은
    #   규약(비어 있으면 키 없음 = 종전 레인 바이트 동일). 게이트 JSON 이 파일에 남아야 "어느 축이 hard
    #   였나"를 사후에 알 수 있고(종전엔 미영속 — 게이트를 손으로 재실행하는 것이 유일한 경로였다),
    #   held 가 남아야 소진 보류가 stderr 1줄 밖으로 나온다 — 심박 명령 꼬리는 dcfc728 이후 `|| rc=1 …
    #   exit $rc`(부서별 rc 누적)이지만 `_cmd_ensure` 는 failed 만 exit 1 이고 스케줄러(schedule.rs
    #   fire_command)는 exit 0 이면 stderr 를 버리므로(schedule.error 는 비0 에서만) held(exit 0) 의
    #   stderr 1줄은 지금도 어디에도 남지 않는다 → 상태파일 held 키가 유일한 흔적.
    if gate:
        obj["gate"] = gate
    if held:
        obj["held"] = list(held)
    if announced is not None and state_kind(announced) != state_kind(state):
        obj["announced"] = announced   # ★S9 N2: 마지막으로 알린 판정 — kind 가 state 와 같으면 키 없음(바이트 동일)
    try:
        with _state_write_lock(path):
            _replace_state_obj(path, obj)
    except _StateWriteLockTimeout as e:
        # ★WP6 리뷰(동시성): 유계 대기 초과 = 이 판정 1회 미영속. 침묵 드롭 금지 — 무엇을 버렸는지(state)
        #   까지 loud 로 남기고 return 한다(싱글플라이트는 호출부 반환으로 즉시 풀려 다음 틱이 재기록).
        sys.stderr.write("[formation] WARN: 상태파일 write-lock 대기 상한 초과(%s) — 판정 %s 미영속"
                         "(시도 원장 리셋 가능성)\n" % (e, state))
        return None
    except OSError as e:
        # ★SF-4(P3 수정 라운드): 영속 실패가 침묵이면 다음 실행에서 원장 리셋(역할당 최대 3회
        #   추가 시도)이 무언 발생한다 — loud 1줄로 가시화(폭주 아님·유계는 락이 보장).
        sys.stderr.write("[formation] WARN: 상태파일 영속 실패(%s) — 시도 원장 리셋 가능성\n" % e)
        return None
    return path


def _touch_state(socket, note):
    """심박 도달만 기록한다 — 읽은 판정 키와 updated_at/updated_epoch는 불변.

    last_tick만 움직이면 심박은 도달했으나 새 판정은 기록되지 않은 것이다.
    상태파일이 없으면 생성하지 않고, 정상 기록 경로에는 last_tick 키를 넣지 않는다.
    """
    try:
        if not _read_state_obj(socket):
            return None
        path = os.path.join(_state_root(), _sanitize_key(socket) + ".json")
        with _state_write_lock(path, blocking=False):
            obj = _read_state_obj(socket)
            if not obj:
                return None
            obj["last_tick"] = time.strftime("%Y-%m-%dT%H:%M:%S")
            obj["last_tick_epoch"] = time.time()
            obj["last_tick_note"] = note
            _replace_state_obj(path, obj)
        return path
    except Exception:
        # 실패 방향: 관측 기록 실패는 조용히 무시한다(fail-open).
        # 관측 보강이 유일한 자동 복구 경로의 반환·다음 심박을 막으면 안 된다.
        return None


def _feed(title, body, kind="formation"):
    """편성 상태 표면화(데몬 feed 버스 → UI onDaemonEvent). kind=formation-*(배너 수명 신호).
    데몬 부재 등 실패는 무시(best-effort·부트 무해). ★S9 N2: 종료 코드를 돌려준다(0 일 때만 '알렸다')."""
    return _run(["cys", "feed", "push", "--kind", kind, "--title", title, "--body", body],
                timeout=10)[0]


def _install_hint():
    """claude CLI 설치 안내(순수·플랫폼 분기 — ★INST-4/P4-5). cys.rs install_hint 와 동문 계약:
    win32 → `irm https://claude.ai/install.ps1 | iex` / 그 외 → curl|bash. 하드코딩 curl|bash
    단일 문안은 Windows 사용자에게 실행 불능 명령을 안내했다(2차 성찰 실측)."""
    if os.name == "nt" or sys.platform == "win32":
        return "PowerShell: `irm https://claude.ai/install.ps1 | iex`"
    return "`curl -fsSL https://claude.ai/install.sh | bash`"


def _feed_for_state(state, detail=None):
    kind = state_kind(state)
    fk = feed_kind_for_state(state)   # UI 배너 판정용 --kind(complete=소멸·partial=갱신)
    if kind == "pending-cli":
        # ★INST-4(P4-5): '설치하면 자동으로 편성이 완결됩니다' 약속을 중립 문구로 강등 —
        #   자동 완결의 정확한 보장 범위(생성 직후 배선 + 주기 심박)는 배선 의미론이 실측으로
        #   확정된 뒤에만 약속으로 복원한다(거짓 약속 금지 — 2커밋 계약).
        return _feed("부서 팀 편성 대기(CLI 미설치)",
              "claude CLI 미설치 — 빈 셸 master 자리는 유지됩니다(팀 없이도 마스터 단독 사용 "
              "가능). %s 로 설치한 뒤 앱 재시작 또는 부서 재기동 시 편성이 이어집니다."
              % _install_hint(), fk)
    elif kind == "partial":
        # ★SF-1(P3 수정 라운드) 정합 판단 — 이 분기의 '자동 완결' 약속은 유지한다: T9 배선
        #   (생성 꼬리 ensure + base 스케줄 formation-heartbeat 10분 틱)이 같은 커밋에 실재해,
        #   partial(일부 노드 이미 기동=데몬 생존) 상태에선 나머지 CLI 설치 후 다음 틱이 ensure
        #   를 재시도하는 기계 경로가 있다(전제: base 데몬 생존). pending-cli 분기의 중립 강등은
        #   INST-4 계약 좌표(그 분기 한정)이며 그쪽 약속 복원은 2커밋 계약(위 주석)을 따른다.
        return _feed("부서 팀 부분 편성", "설치된 CLI 로 가능한 노드만 기동했습니다(%s). 나머지 CLI "
              "설치 시 자동으로 편성이 완결됩니다." % state, fk)
    elif kind == "pending-resource":
        # ★A2(SURVEY B2): 종전 고정 문구 "곱셈 자원 예산 초과" 는 거짓 라벨(곱셈 축은 env 없이 무발화) —
        #   ensure ④ 가 게이트 축으로 만든 본문(detail)을 쓰고, 미제공(JSON 부재)이면 축 없는 일반 문구.
        return _feed("부서 팀 편성 대기(자원)", detail or _resource_feed_body(None), fk)
    elif kind == "complete":
        return _feed("부서 팀 편성 완결", "master + 4종 의무 노드(cso·worker·reviewer-gemini·"
              "reviewer-codex) 전부 기동 완료.", fk)
    elif kind == "failed":
        return _feed("부서 팀 편성 실패", "편성에 실패했습니다(%s) — boot-last.json·formation 상태 "
              "파일에서 원인을 확인하세요." % state, fk)


def _read_state_obj(socket):
    """저장된 상태파일 전체 dict(전이 감지 + 시도 원장 carry-forward용) — 없으면 {}. best-effort."""
    path = os.path.join(_state_root(), _sanitize_key(socket) + ".json")
    try:
        with open(path, encoding="utf-8") as f:
            obj = json.load(f)
            return obj if isinstance(obj, dict) else {}
    except (OSError, ValueError):
        return {}


def _read_state(socket):
    """저장된 이전 상태 문자열(전이 감지용) — 없으면 None. best-effort."""
    return _read_state_obj(socket).get("state")


def _announced(obj):
    """★S9 N2: 마지막으로 알린 판정 — `announced` 키(kind 가 state 와 다를 때만 있다) · 없으면 state · 기록 없음 None."""
    return obj.get("announced", obj.get("state"))


def _emit_evt(evt_type, fields):
    """javis_event.py emit(EVT v2 · 음성/HUD 트랙 — UI 배너와 별개 층). best-effort·부트 무해(R10)."""
    ev = os.path.join(SELF_DIR, "javis_event.py")
    if not os.path.isfile(ev):
        ev = os.path.join(PACK_DIR, "bin", "javis_event.py")
        if not os.path.isfile(ev):
            return
    py = sys.executable or "python3"
    argv = [py, ev, "emit", evt_type, "--spool"]
    for k, v in fields.items():
        argv += ["--field", "%s=%s" % (k, v)]
    _run(argv, timeout=10)


# ── ⑧ 편성 결판 알림(0.14.42 RE-R3-01 · RV-ROLE-1 · RV-ROLE-2) — 이벤트 구동 · 단계별 1회 ──
# 왜: 대표(CEO)가 턴 안에서 편성을 기다리지 않게 바꾸자(50c6fc33) 편성 뒤의 일 — 부서장 '전원 지침 하달·각성' 지시
#   (오너 ABSOLUTE ANCHOR) · 첫 과제 · 오너 1줄 보고 — 이 대표의 기억과 '다음 깨어남'의 우연에 매달렸다. 편성은 이 도구가
#   판정하므로 결판(완결·부분·보류·실패)이 나는 **그 자리에서** ⓐ 새 팀 부서장 좌석에 오너 문언 각성 지시를 ⓑ 본부 대표
#   좌석에 편성 알림을 `cys send --queued` 로 보낸다. 대표는 알림을 받아 결정·보고만 한다(각성 ACK 수집은 부서장 몫).
# 무장(arm): `cys-dept allocate --team-spec-b64`(오너 확인 창 [만들기] · 대화 승인 토큰 생성 공통) 성공 꼬리가 ensure 에
#   `--onboard-dept`·`--onboard-spec-b64` 를 넘긴다 → <상태 루트>/onboard/<소켓키>.json. 무장 없는 레인(기존 부서·launch·
#   rotate·카탈로그 create·제안 없는 allocate)은 알림 0 — 업그레이드 뒤 기존 부서 전부에 알림이 쏟아지는 폭주(①)가 없다.
# 1회성: 키 = 무장(부서·제안 id) × 대상(master·ceo) × 단계(complete·partial·pending·failed · 부서장 착석 뒤 ready). 보내기
#   **전에** 선점을 기록(claim)하고 결과를 확정한다 — 데몬·앱 재기동 뒤의 ensure(심박 10분 · 부트 --force-surface)는 기록을
#   보고 보내지 않는다. 전송 실패는 키당 ONBOARD_MAX_TRIES 회(다음 ensure = 심박)까지 · 선점 뒤 크래시는 미발송으로 남는다
#   (최대 1회 — 중복보다 안전) · 시간 초과(미확정)도 재시도하지 않는다. 완결 알림까지 끝나면 무장을 닫는다(done) · TTL 지난
#   무장과 팀 명부(depts.json)의 제안 id 와 어긋난 무장(지워진 뒤 같은 번호로 되살아난 팀)은 알림 없이 닫는다.
# 첫 과제 1회(R1-F1): 대표 알림이 첫 과제를 싣는다는 표지(task)는 **선점과 같은 잠금 안에서** 그 키에 싣는다 — 확정(settle)
#   뒤에만 적으면, 선점만 된 채 발송 중(다른 호출과 겹침)이거나 확정 기록이 빠진(Windows 백신 잠금 · 쓰기 잠금 초과 · 발송 뒤
#   종료) 동안 [편성 알림](ceo:ready)이 첫 과제를 한 번 더 지시한다. 표지는 보내지 못해 선점을 풀 때만 함께 지워진다.
#   부서장 키가 **다른 호출에 선점돼 발송 중**(선점 뒤 ONBOARD_CLAIM_STALE_S 안)이면 이번 호출은 대표 알림을 보내지 않고
#   물러난다 — 선점한 호출이 이어서 보낸다('팀장 자리가 비어 있다' 오안내 0). 그 창이 지나도 확정이 없으면(보내던 호출이
#   끝났다) 미확정(unconfirmed)과 같이 '나갔을 수 있다'로 보고 대표 알림을 잇는다(영구 침묵 0 · 부서장 키는 다시 보내지 않는다).
# 순서(§2 지침 주입이 작업 티켓보다 선행): 부서장 좌석에 에이전트가 **앉아 있을 때만**(seat=occupied · agent 사망 아님)
#   각성 지시를 넣는다 — 편성의 부트 주입(boot_node INJECT · 같은 큐)이 이미 앞에 있으므로 FIFO 가 지침 → 각성 지시를 보장하고,
#   대표의 첫 과제는 이 알림 **뒤**에 오므로 그다음이다. 빈 셸이면 보류하고 대표 알림에 보류를 적는다(빈 셸 타이핑 금지).
# 폭주 방지: 좌석별 큐(병합·상한·최소 간격·빈 좌석 보류)를 그대로 쓴다 — 대상·단계당 1건만 넣는다. kill-switch(paused)·
#   싱글플라이트 미획득(inflight)은 ensure 가 이 함수에 닿기 전에 끝난다. 보낼 것이 남지 않은 무장은 좌석 관측(cys status)
#   없이 바로 돌아간다(심박마다 부서당 RPC 1회도 늘리지 않는다).
# 부서장 빈 셸(제품 기본 — 부서 생성은 팀장 자리를 빈 셸로 띄우고 claude 는 사람이 켠다): 결판 때 대표에게 보류와 오너 안내
#   (팀장 창에서 claude 실행)를 알리고, **무장한 생성 꼬리 호출만** 부서장이 앉을 때까지 유계(ONBOARD_WATCH_S · 기본 600s =
#   심박 주기)로 지켜보다 앉으면 곧바로 각성 지시 + 대표 [편성 알림](첫 과제)을 1회 보낸다. 창을 넘기면 심박이 이어받는다
#   (같은 키라 중복 0). 심박·부트 호출은 기다리지 않는다(부서 순차 루프 · 600s 상한 보호).
# 대표 주소: 본부 기본 소켓(env 에서 소켓 변수를 뺀다) — cys-dept 의 `env -u CYS_SOCKET` 대표 대상 호출(ceo_reinject_*)과 같은 규약.
ONBOARD_TTL_S = 86400.0
ONBOARD_MAX_TRIES = 3
ONBOARD_WATCH_S = 600.0
ONBOARD_WATCH_POLL_S = 10.0
# 선점(claimed) 뒤 '아직 보내는 중일 수 있는' 창(초). 선점한 호출의 발송 1건은 `cys send` 15s 상한 + 확정 쓰기(잠금 2s ·
# 교체 재시도 0.4s)로 끝나므로 넉넉히 잡는다. 이 창 안의 부서장 선점은 '발송 중'(다른 호출은 물러난다) · 창 밖은 '미확정'.
# 창을 잘못 짚어도(시계 역행 등) 첫 과제 중복은 생기지 않는다 — 첫 과제 1회는 task 표지가 지킨다.
ONBOARD_CLAIM_STALE_S = 120.0
# 오너 원문(ABSOLUTE ANCHOR) — 글자 그대로. MASTER_DIRECTIVE §4-A-2 ③ 도 같은 글자다(test_teamtoken D12 대조).
AWAKEN_ORDER = "CSO, Worker, 리뷰어 등 모든 노드 전원에게 각자의 지침을 하달하고, 전원 각성 절차를 진행하라."
# §10 원문 — javis_teamtoken.OWNER_MESSAGES["formation_partial"] 과 같은 글자(test_formation 14a1 대조).
FORMATION_PARTIAL_MSG = "팀은 만들었지만 자리 {n}개가 아직 뜨지 않았습니다 — 다시 채울까요?"
LEADER_EMPTY_MSG = ("팀장 자리가 아직 비어 있습니다 — 새 팀의 팀장 창에서 claude 를 실행해 주시면 전원 각성과 첫 과제를 "
                    "이어서 진행하겠습니다.")
_ONBOARD_LABEL = {"complete": "완료", "partial": "부분", "pending": "보류", "failed": "실패", "ready": "알림"}
_ONBOARD_SENT = ("sent", "unconfirmed")   # 미확정(시간 초과)은 들어갔을 수 있다 — 보낸 것으로 친다(중복·정체 둘 다 막는다)


def _onboard_path(socket):
    return os.path.join(_state_root(), "onboard", _sanitize_key(socket) + ".json")


def _onboard_read(path):
    try:
        with open(path, encoding="utf-8") as f:
            obj = json.load(f)
        return obj if isinstance(obj, dict) else None
    except (OSError, ValueError):
        return None


def _onboard_clean(s, cap):
    s = "".join(" " if (ord(c) < 32 or ord(c) == 127) else c for c in str(s or "")).strip()
    return s if len(s) <= cap else s[:cap - 1] + "…"


def onboard_arm(socket, dept, spec_b64, now=None):
    """새 팀 편성 알림 무장 → 기록 경로(실패 None · 예외 없음). 같은 제안이면 기존 기록을 그대로 둔다(재실행이 1회성을
    되돌리지 않는다). 명세는 cys-dept 가 넘긴 URL-safe b64 JSON(v·id·display·purpose — 데몬·cys-dept 가 이미 검증)."""
    import base64
    import re as _re
    now = time.time() if now is None else now
    try:
        spec = json.loads(base64.urlsafe_b64decode(str(spec_b64).encode("ascii")).decode("utf-8"))
        pid, disp = spec["id"], spec["display"]
        if not (isinstance(pid, str) and isinstance(disp, str) and pid and disp):
            raise ValueError("id·display")
        if not _re.fullmatch(r"[A-Za-z0-9._-]{1,64}", str(dept or "")):
            raise ValueError("부서명 형식")
    except Exception as e:  # noqa: BLE001 — 무장 실패는 알림 0(생성·편성 불파괴)
        sys.stderr.write("[formation] 편성 알림 무장 생략(명세 판독 실패: %s)\n" % e)
        return None
    path = _onboard_path(socket)
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with _state_write_lock(path):
            cur = _onboard_read(path)
            if cur and cur.get("proposal_id") == pid:
                return path
            _replace_state_obj(path, {
                "_doc": "편성 결판 알림 무장(javis_formation ⑧) — 대상·단계당 1회 기록",
                "v": 1, "dept": dept, "proposal_id": pid, "display": _onboard_clean(disp, 40),
                "socket": socket or "", "armed_epoch": now, "sent": {}, "tries": {}, "task": False})
        return path
    except OSError as e:
        sys.stderr.write("[formation] 편성 알림 무장 실패(%s) — 알림 0\n" % e)
        return None


def _onboard_update(path, fn):
    """무장 기록 read-modify-write(짧은 쓰기 잠금 · 유계 2s). fn(rec) 가 반환한 값을 돌려준다 · 잠금·IO 실패는 None.
    ★교체(os.replace)는 3회까지 다시 시도한다 — Windows 는 다른 프로세스(백신 검사 등)가 파일을 잠깐 열어 두면 교체가
    PermissionError 로 실패한다. 발송 결과 확정(settle)이 그 한 번에 빠지면 '보냈는데 안 보낸 것'으로 남아 대표에게 틀린
    안내가 간다."""
    try:
        with _state_write_lock(path):
            rec = _onboard_read(path)
            if not rec:
                return None
            out = fn(rec)
            for i in range(3):
                try:
                    _replace_state_obj(path, rec)
                    break
                except OSError:
                    if i == 2:
                        raise
                    time.sleep(0.2)
            return out
    except OSError:
        return None


def _onboard_claim(path, key, task=False):
    """보내기 전 선점 — 이미 선점·발송·포기한 키는 False(1회성의 단일 근거).
    task=True(첫 과제를 싣는 대표 알림)면 표지를 **선점과 같은 잠금 안에서** 그 키에 싣는다(R1-F1 — 확정 전·확정 유실에도
    다른 호출이 첫 과제를 다시 지시하지 않게)."""
    def fn(rec):
        sent = rec.setdefault("sent", {})
        if rec.get("done") or key in sent:
            return False
        sent[key] = {"at": time.time(), "st": "claimed"}
        if task:
            sent[key]["task"] = True
        return True
    return _onboard_update(path, fn) is True


def _onboard_settle(path, key, ok, task=False):
    """발송 결과 확정 — True=sent · None=unconfirmed(시간 초과 — 큐에 들어갔을 수 있어 **다시 보내지 않는다**: 중복 배달
    방지) · False=보내지 못함(시도 수를 올리고 한도 전이면 선점을 풀어 다음 ensure 가 다시 시도한다).
    첫 과제 표지(task)는 보낸 것·미확정이면 그 키에 남기고, 보내지 못했으면 선점과 함께 지운다(포기도 '안 보냄')."""
    def fn(rec):
        sent, tries = rec.setdefault("sent", {}), rec.setdefault("tries", {})
        if ok is None:
            sent[key] = {"at": time.time(), "st": "unconfirmed"}
            if task:
                sent[key]["task"] = True
                rec["task"] = True   # 미확정도 '보낸 것'으로 친다 — 첫 과제 지시를 두 번 내지 않는다
            sys.stderr.write("[formation] 편성 알림 %s 배달 미확정(시간 초과) — 중복 방지로 재시도하지 않는다\n" % key)
            return None
        if ok:
            sent[key] = {"at": time.time(), "st": "sent"}
            if task:
                sent[key]["task"] = True
                rec["task"] = True
            return True
        tries[key] = int(tries.get(key, 0) or 0) + 1
        if tries[key] < ONBOARD_MAX_TRIES:
            sent.pop(key, None)
        else:
            sent[key] = {"at": time.time(), "st": "abandoned"}
            sys.stderr.write("[formation] 편성 알림 %s 전송 %d회 실패 — 포기(폭주 방지)\n" % (key, tries[key]))
        return False
    return _onboard_update(path, fn)


def _cys_bytes(argv, env, timeout=15):
    """`cys` 자식 실행 → (rc, stdout 문자열) · 시간 초과 None · 실행 불가 (127, "").
    ★출력은 **바이트로 받아 UTF-8(replace)로** 푼다 — `_run` 의 text 모드는 로케일 코덱(한국어 Windows cp949)으로 풀어
    한글 한 바이트에 UnicodeDecodeError → rc 127 로 접힌다. 알림 경로에서 그것은 '보내지 못함' 오판 → 재시도 → 중복 배달이다."""
    try:
        r = subprocess.run(argv, capture_output=True, timeout=timeout, env=env)
    except subprocess.TimeoutExpired:
        return None
    except OSError:
        return 127, ""
    return r.returncode, (r.stdout or b"").decode("utf-8", "replace")


def _onboard_status(socket):
    """부서 레인 `cys status --json`(좌석·에이전트 관측) — 실패 None. 테스트 seam."""
    env = dict(os.environ, CYS_NO_AUTOSTART="1")
    if socket:
        env["CYS_SOCKET"] = socket
    r = _cys_bytes(["cys", "status", "--json"], env)
    if not r or r[0] != 0:
        return None
    try:
        obj = json.loads(r[1] or "{}")
        return obj if isinstance(obj, dict) and _from_lane(socket, obj, env) else None   # ★S9 F4: 그 레인의 대답만
    except ValueError:
        return None


def _queue_push(socket, text):
    """`cys send --queued --to master` 1건 → True(큐 수락) · False(보내지 못함 — 재시도 가능) · None(시간 초과 — 미확정).
    socket=None 이면 본부 대표(기본 소켓). 테스트 seam.
    발신 좌석 신원 env 는 뺀다(이 도구는 어느 좌석도 아니다) · 데몬을 새로 띄우지 않는다(CYS_NO_AUTOSTART)."""
    env = dict(os.environ, CYS_NO_AUTOSTART="1")
    for k in ("CYS_SOCKET", "JAVIS_SOCKET", "AITERM_SOCKET", "CYS_SURFACE_ID", "CYS_SURFACE_REF",
              "CYS_SEAT_TOKEN", "CYS_ROLE"):
        env.pop(k, None)
    if socket:
        env["CYS_SOCKET"] = socket
    r = _cys_bytes(["cys", "send", "--queued", "--to", "master", text], env)
    if r is None:
        return None
    if r[0] != 0:
        sys.stderr.write("[formation] 편성 알림 큐 배달 실패(rc=%s)\n" % r[0])
    return r[0] == 0


def _onboard_registered(rec):
    """무장이 아직 **그 팀**의 것인가 — 팀 명부(depts.json · cys-dept 와 같은 경로 규약)의 그 부서가 같은 제안 id 를 달고
    있는가. True/False · 판독 불가 None(이번엔 보내지 않고 닫지도 않는다). 테스트 seam.
    왜: 알림 전에 팀이 지워지고 같은 번호가 제안 없이 다시 만들어지면(또는 launch 로 되살아나면) 옛 팀 이름의 알림이 대표에게
    간다(③ '이해 안 되는 말'). 제안 id 가 다르면 그 무장은 낡았다 — 알림 없이 닫는다.
    ★경로: 쓰는 쪽(cys-dept `REG="${CYS_DEPTS_JSON:-$HOME/.cys/depts.json}"`)과 같은 `$HOME` 을 먼저 본다 — Windows
    파이썬의 `~` 는 USERPROFILE 이라 Git Bash `HOME` 과 갈리는 기계에서는 명부를 영영 못 읽어 알림이 0 이 된다(③)."""
    env_reg = os.environ.get("CYS_DEPTS_JSON")
    if env_reg:
        cands = [env_reg]
    else:
        cands = [os.path.join(h, ".cys", "depts.json") for h in (os.environ.get("HOME"), os.path.expanduser("~")) if h]
    d = None
    for reg in dict.fromkeys(cands):
        try:
            with open(reg, encoding="utf-8-sig") as f:
                d = json.load(f)
            break
        except (OSError, ValueError):
            continue
    if d is None:
        return None
    e = ((d or {}).get("depts") or {}).get(rec.get("dept")) if isinstance(d, dict) else None
    return isinstance(e, dict) and e.get("team_proposal_id") == rec.get("proposal_id")


def _onboard_stage(state):
    """상태 → 알림 단계(결판만). inflight·paused·gate-unknown 은 결판이 아니다(None)."""
    kind = state_kind(state or "")
    sub = state.split(":", 1)[1] if ":" in (state or "") else ""
    if kind == "complete":
        return "complete"
    if kind == "partial":
        return None if sub in ("inflight", "paused", "gate-unknown", "lane-down") else "partial"
    if kind in ("pending-cli", "pending-resource"):
        return "pending"
    if kind == "failed":
        return "failed"
    return None


def _master_ready(status):
    """부서장 좌석에 에이전트가 앉아 있는가 — **데몬이 에이전트를 관측했을 때만** True(보류가 기본).

    agent 사망이면 False · seat=empty(빈 셸)면 False · 그 밖은 `agent_alive is True`(launch-agent 등록 에이전트의 생존 관측)
    ∨ `seat_agent is True`(등록 없는 좌석의 기지 에이전트 엄격 관측 — 수동으로 띄운 claude) 일 때만 True.
    ★(0.14.42 · ROLE-A) `seat:"occupied"` 단독으로는 True 가 아니다 — 데몬의 occupied 는 '셸 이외 자손이 하나라도 있다'
    (스크립트·sleep·빌드·`claude update`)라서, 팀장 빈 셸이 비에이전트 명령을 도는 순간 오너 원문 각성 지시가 셸에 타이핑돼
    오류로 버려지고(bash syntax error · zsh bad pattern) 1회성 키로 영구 소실됐다(샌드박스 실측). 보류된 지시는 감시 루프·
    심박 ensure 가 잇는다. `seat_agent` 필드가 없는 구 데몬은 agent_alive 만 본다(보류 쪽)."""
    for s in (status or {}).get("surfaces") or []:
        if s.get("role") == "master" and not s.get("exited"):
            if s.get("agent_alive") is False:
                return False
            if s.get("seat") == "empty":
                return False
            return s.get("agent_alive") is True or s.get("seat_agent") is True
    return False


def _onboard_sock_arg(socket, dept):
    # 부서 소켓 경로를 그대로 싣는다 — Windows pane PATH 에 cys-dept 가 없어도 동작(WIN-1 선례) · 따옴표 든 경로만 해소형.
    if socket and "'" not in socket:
        return "'%s'" % socket
    return '"$(cys-dept sock %s)"' % dept


def _onboard_ceo_text(rec, stage, master_sent, task_done, missing, detail, socket):
    """대표 알림 본문 — 이 알림 하나만 보고도 할 일(첫 과제 명령 · 오너 1줄)이 정해지게 쓴다(편성 재조회 불요)."""
    head = "[편성 %s — 팀 %s(%s)] " % (_ONBOARD_LABEL.get(stage, stage), rec.get("display") or "?", rec.get("dept"))
    task = ("첫 과제 1회 — cys --socket %s send --queued --to master \"[CEO 지시] <오너가 말한 첫 과제 · 없으면 팀 소개"
            "(TEAM.md)·설계 SOT 정독 후 대기>\"" % _onboard_sock_arg(socket, rec.get("dept")))
    tail = " 편성을 다시 조회하거나 기다리지 않는다(§4-A-2 ③)."
    n = str(len(missing)) if missing is not None else "N"
    if stage == "ready":
        return (head + "부서장 자리에 에이전트가 앉아 편성 도구가 전원 각성 지시를 1회 보냈다(각성 ACK 수집은 부서장 몫). "
                "이 알림에 1회만: ⓐ %s ⓑ 오너에게 1줄 보고.%s" % (task, tail))
    if stage in ("pending", "failed"):
        why = _onboard_clean(detail, 160) or "사유 미상"
        if stage == "pending":
            say = "오너에게 1줄로 보류 사유를 알린다(완료라 하지 않는다)"
        elif missing == []:
            say = "자리는 모두 있다 — 오너 보고는 다음 결과 알림 때 1회"
        else:
            cnt = "" if missing is not None else ("(N = `cys --socket %s list` 역할 열의 빈 자리 수 — 1회만 센다)"
                                                  % _onboard_sock_arg(socket, rec.get("dept")))
            say = "오너에게 1줄 「%s」%s" % (FORMATION_PARTIAL_MSG.replace("{n}", n), cnt)
        return (head + "%s. 이 알림에 1회만: %s · 첫 과제는 아직 보내지 않는다(편성이 이어지면 결과 알림이 "
                "1회 더 온다).%s" % (why, say, tail))
    says = []
    if stage == "partial":
        seats = ("자리 %d개가 뜨지 않았다(%s). " % (len(missing), ", ".join(missing))) if missing is not None \
            else "뜨지 않은 자리가 있다(좌석 관측 불가). "
        says.append("「%s」" % FORMATION_PARTIAL_MSG.replace("{n}", n))
    elif not master_sent:
        seats = "팀원 자리는 모두 떴다. "
    else:
        seats = "5자리가 모두 떴다. " if not task_done else "남은 자리까지 모두 떴다. "
    if not master_sent:
        says.append("「%s」" % LEADER_EMPTY_MSG)
        return (head + seats + "부서장 자리에 에이전트가 아직 없어 각성 지시·첫 과제는 보류했다(빈 셸에는 보내지 않는다 · "
                "앉으면 편성 도구가 보내고 [편성 알림]이 1회 더 온다). 이 알림에 1회만: 오너에게 1줄 %s(완료라 하지 않는다).%s"
                % (" ".join(says), tail))
    say = ("오너에게 1줄 %s(완료라 하지 않는다)" % " ".join(says)) if says else "오너에게 1줄 보고"
    if task_done:
        return (head + seats + "편성 도구가 부서장에게 전원 각성 지시를 1회 더 보냈다. 첫 과제는 앞선 편성 알림에서 이미 "
                "지시했다 — 다시 보내지 않는다. 이 알림에 1회만: %s.%s" % (say, tail))
    return (head + seats + "편성 도구가 부서장에게 전원 각성 지시를 1회 보냈다(각성 ACK 수집·미각성 보고는 부서장 몫). "
            "이 알림에 1회만: ⓐ %s ⓑ %s.%s" % (task, say, tail))


def _onboard_awaken_text(stage):
    # 오너 원문은 글자 그대로 한 덩어리로 싣고, 받는 법은 괄호 뒤에 따로 붙인다(원문을 고쳐 쓰지 않는다).
    # ★(0.14.42 · ROLE-C · ROLE-D) 받는 법에 좌석당 대기 상한(6초)과 '빈 자리는 기동하지 않는다'를 함께 싣는다 — 기본 30초
    #   전경 대기가 좌석마다 직렬로 쌓여 부서장 턴을 묶었고(회신 큐 적체), check 종합 줄의 `cys boot` 처방을 따르면 §0-A 가 금한
    #   부트 재실행이 되며 오너가 정할 재충원을 건너뛴다.
    return ("[CEO 지시 · 편성 %s] %s (편성 도구가 CEO 대신 1회 보낸 지시 · 받는 법: MASTER_DIRECTIVE §4-A-2 ③ — "
            "미각성 좌석만 cys reinject --check --role <역할> --timeout 6 · 빈 자리는 깨우거나 기동하지 않고 이름만 · "
            "결과는 CEO 에게 1회 보고)"
            % ("완료" if stage == "complete" else "부분", AWAKEN_ORDER))


def _onboard_send(path, key, socket, text, task=False):
    """선점 → 큐 1건 → 확정. 반환 = "sent" · "unconfirmed"(시간 초과) · "failed"(보내지 못함) · "skip"(이미 선점·발송·포기 —
    이번 호출은 보내지 않았다)."""
    if not _onboard_claim(path, key, task=task):
        return "skip"
    ok = _queue_push(socket, text)
    _onboard_settle(path, key, ok, task=task)
    return "sent" if ok else ("unconfirmed" if ok is None else "failed")


def _onboard_st(rec, key):
    return ((rec.get("sent") or {}).get(key) or {}).get("st")


def _onboard_task_given(rec):
    """첫 과제를 이미 지시했(거나 지시하는 중이)는가 — 확정 표지(rec.task) 또는 첫 과제 표지를 단 대표 키가 선점·발송·미확정.
    선점(claimed)도 친다: 다른 호출이 보내는 중이거나, 보냈는데 확정 기록이 빠졌거나, 보내다 끝났다(최대 1회 — 중복보다 안전)."""
    if rec.get("task"):
        return True
    for k, v in (rec.get("sent") or {}).items():
        if k.startswith("ceo:") and isinstance(v, dict) and v.get("task") \
                and v.get("st") in ("claimed",) + _ONBOARD_SENT:
            return True
    return False


def _onboard_inflight(rec, key, now=None):
    """그 키가 선점(claimed)된 지 ONBOARD_CLAIM_STALE_S 안인가 = 선점한 호출이 아직 보내는 중일 수 있다."""
    ent = (rec.get("sent") or {}).get(key) or {}
    if not isinstance(ent, dict) or ent.get("st") != "claimed":
        return False
    try:
        age = (time.time() if now is None else now) - float(ent.get("at") or 0)
    except (TypeError, ValueError):
        return False
    return 0 <= age < ONBOARD_CLAIM_STALE_S


def _onboard_master_out(rec, key, now=None):
    """부서장 각성 지시가 나갔(을 수 있)는가 — 발송·미확정, 또는 발송 창이 지나도 확정이 없는 선점(보내던 호출이 끝났다 —
    미확정과 같이 친다). 발송 중인 선점은 아니다(선점한 호출이 이어서 대표에게 알린다)."""
    st = _onboard_st(rec, key)
    return st in _ONBOARD_SENT or (st == "claimed" and not _onboard_inflight(rec, key, now))


def _onboard_left(rec, stage, ext_master):
    """이 단계에서 아직 보낼 것이 있는가 — 없으면 좌석 관측(cys status) 없이 끝낸다. 선점(claimed)·포기도 '끝난 것'이다."""
    sent = rec.get("sent") or {}
    if "ceo:" + stage not in sent:
        return True
    if stage not in ("complete", "partial"):
        return False
    if not ext_master and "master:" + stage not in sent:
        return True
    if _onboard_task_given(rec) or "ceo:ready" in sent:
        return False
    # 남은 것은 [편성 알림](첫 과제) 하나 — 각성 지시가 실제로 나갔을 때만 보낼 수 있다.
    return ext_master or any(_onboard_master_out(rec, k) for k in ("master:complete", "master:partial"))


def _onboard_notify(socket, state, detail=""):
    """편성 결판 알림 — 무장된 새 팀만 · 대상·단계당 1회. 어떤 실패도 예외로 올리지 않는다(편성 불파괴).
    반환: "wait_master" = 이 단계의 부서장 각성 지시가 부서장 빈 자리로 보류 중(무장 호출의 지켜보기 대상) · 그 밖 None."""
    try:
        path = _onboard_path(socket)
        rec = _onboard_read(path)
        if not rec or rec.get("done"):
            return None
        now = time.time()
        if now - float(rec.get("armed_epoch") or 0) > ONBOARD_TTL_S:
            # ★S9 N2: 꺼진 레인에서도 무장 유지 · 24h 뒤 제안을 밝힌 '만료' 1건(편성 피드 · 대표 큐 0 그대로) · 못 보내면 다음 점검이
            arm = (rec.get("proposal_id"), rec.get("armed_epoch"))   # ★S9 F1: 읽은 그 무장만 닫는다 — 새 무장은 그대로
            mine = lambda r: (r.get("proposal_id"), r.get("armed_epoch")) == arm   # noqa: E731
            # ★S9 R2: 먼저 닫고 알린다 — 잠금 안에서 닫은 한 호출만 보낸다(겹친 지켜보기·심박의 두 번 발송 0)
            if not _onboard_update(path, lambda r: mine(r) and not r.get("done") and (r.__setitem__("done", "expired") or True)):
                return None
            if _onboard_registered(rec):   # ★S9 F1: 명부로 그 팀임을 확인했을 때만 알린다 · 판독 불가는 알림 없이 닫는다(14u)
                rc = _feed("부서 팀 편성 알림 만료", "팀 %s(%s) · 제안 %s — 24시간 안에 편성 결과가 나오지 않아 알림 대기를 "
                           "닫았습니다(완료 아님)." % (rec.get("display") or "?", rec.get("dept"), rec.get("proposal_id")))
                if isinstance(rc, int) and rc != 0:   # ★S9 R2: 거절된 발송 = 그 무장의 닫힘을 되돌린다(다음 점검이 다시)
                    _onboard_update(path, lambda r: r.pop("done", None) if mine(r) and r.get("done") == "expired" else None)
                    return None
            sys.stderr.write("[formation] 편성 알림 무장 만료(%s · %s) — 늦은 알림 없이 닫음\n"
                             % (rec.get("dept"), rec.get("proposal_id")))
            return None
        stage = _onboard_stage(state)
        if stage is None:
            return None
        required = effective_required_roles()
        ext_master = "master" not in required
        if not _onboard_left(rec, stage, ext_master):
            return None
        owned = _onboard_registered(rec)
        if owned is None:
            return None   # 팀 명부 판독 불가 — 이번엔 보류(다음 ensure 가 다시 본다)
        if owned is False:
            _onboard_update(path, lambda r: r.__setitem__("done", "stale"))
            sys.stderr.write("[formation] 편성 알림 무장이 팀 명부와 어긋남(%s · %s) — 알림 없이 닫음\n"
                             % (rec.get("dept"), rec.get("proposal_id")))
            return None
        status = _onboard_status(socket)
        if status is None and stage in ("complete", "partial"):
            # 좌석을 못 보면 부서장이 앉았는지 모른다 — '빈 자리' 로 알리면 틀린 안내다. 이번엔 보내지 않는다(다음 ensure).
            sys.stderr.write("[formation] 편성 알림 보류 — 부서 좌석 관측 불가(cys status) · 다음 점검에서 다시 본다\n")
            return None
        missing = None
        if status is not None:
            live = _roster_from_status(status)
            missing = [r for r in required if r not in live]
        if stage == "complete" and missing:
            return "wait_master"   # ★S9 E-R3: 기록은 complete 인데 이 호출의 로스터엔 결원 — 옛 기록으로 알리지 않는다
        mkey = "master:" + stage
        m_res = None
        if stage in ("complete", "partial") and not ext_master and _master_ready(status):
            m_res = _onboard_send(path, mkey, socket, _onboard_awaken_text(stage))
        rec = _onboard_read(path) or rec
        if stage in ("complete", "partial") and not ext_master and m_res in (None, "skip"):
            if _onboard_inflight(rec, mkey):
                # 부서장 각성 지시를 다른 호출이 선점해 보내는 중 — 여기서 대표에게 알리면 '팀장 자리가 비어 있다'(오안내)가
                # 나간다. 선점한 호출이 확정 뒤 대표 알림을 이어서 보낸다(끝나 버렸으면 창이 지난 뒤 다음 ensure 가 잇는다).
                sys.stderr.write("[formation] 편성 알림 — 부서장 각성 지시를 다른 호출이 보내는 중 · 대표 알림은 그쪽이 잇는다\n")
                return None
            if m_res == "skip" and mkey not in (rec.get("sent") or {}) and not rec.get("done"):
                # 부서장이 앉아 있는데 선점 기록을 못 남겼다(쓰기 잠금 초과 · Windows 교체 잠금) — 대표에게 '빈 자리'로 알리지
                # 않고 이번엔 보내지 않는다(지켜보기는 다음 간격에 · 그 밖은 다음 ensure 가 다시 본다 — 키가 비어 있어 보낼 수 있다).
                sys.stderr.write("[formation] 편성 알림 보류 — 선점 기록 실패 · 다음 점검에서 다시 본다\n")
                return "wait_master"
        # 이번 호출의 결과를 먼저 믿는다(확정 기록이 교체 실패로 빠져도 대표 안내가 틀리지 않게) · 없으면 기록.
        m_now = ext_master or m_res in _ONBOARD_SENT or _onboard_master_out(rec, mkey)
        m_any = m_now or any(_onboard_master_out(rec, k) for k in ("master:complete", "master:partial"))
        task_done = _onboard_task_given(rec)
        sent = rec.get("sent") or {}
        ckey = "ceo:" + stage
        if ckey not in sent:
            text = _onboard_ceo_text(rec, stage, m_now, task_done, missing, detail, socket)
            gives_task = stage in ("complete", "partial") and m_now and not task_done
            _onboard_send(path, ckey, None, text, task=gives_task)
        elif stage in ("complete", "partial") and m_any and not task_done and "ceo:ready" not in sent:
            _onboard_send(path, "ceo:ready", None,
                          _onboard_ceo_text(rec, "ready", True, False, missing, detail, socket), task=True)
        rec = _onboard_read(path) or {}
        settled = lambda k: _onboard_st(rec, k) in ("sent", "unconfirmed", "abandoned")   # noqa: E731
        if stage == "complete" and settled("ceo:complete") and (ext_master or settled("master:complete")) \
                and (rec.get("task") or settled("ceo:ready") or ext_master):
            _onboard_update(path, lambda r: r.__setitem__("done", now))
            return None
        if stage in ("complete", "partial") and not ext_master and mkey not in (rec.get("sent") or {}) \
                and not rec.get("done"):
            return "wait_master"   # 이 단계의 각성 지시를 아직 보낼 수 있다(부서장 빈 자리로 보류 중)
        return None
    except Exception as e:  # noqa: BLE001 — 알림 실패가 편성 판정·기록을 깨지 않는다
        sys.stderr.write("[formation] 편성 알림 처리 예외(무시): %s\n" % e)
        return None


def _onboard_wait_pending(socket, state):
    """무장 기록상 이 단계의 부서장 각성 지시가 아직 보낼 수 있는 채로 남았는가(= 부서장 빈 자리로 보류) — 순수 판독."""
    stage = _onboard_stage(state)
    lane_down = (state or "").endswith(":lane-down")   # ★S9 N2: 레인이 대답하지 않아도 대기는 무장된 채로 남는다
    if (stage not in ("complete", "partial") and not lane_down) or "master" not in effective_required_roles():
        return False
    rec = _onboard_read(_onboard_path(socket))
    return bool(rec) and not rec.get("done") and (lane_down or "master:" + stage not in (rec.get("sent") or {}))


def _onboard_watch_limits():
    """지켜보기 창·간격(초) — env 로 줄이거나 끌 수 있다(0 = 끔 · 상한 3600 · 간격 1~60)."""
    def num(name, dflt, lo, hi):
        try:
            v = float(os.environ.get(name, "") or dflt)
        except ValueError:
            v = dflt
        return max(lo, min(hi, v))
    return (num("CYS_ONBOARD_WATCH_S", ONBOARD_WATCH_S, 0.0, 3600.0),
            num("CYS_ONBOARD_WATCH_POLL_S", ONBOARD_WATCH_POLL_S, 1.0, 60.0))


def _onboard_watch(socket, state, cwd=None):
    """무장한 생성 꼬리 호출 전용 — 결판 때 부서장 자리가 비어 각성 지시를 보류했으면, 부서장이 앉을 때까지 유계로 지켜보다
    앉으면 그 자리에서 1회 보낸다(각성 지시 → 대표 [편성 알림]). 반환 = "sent" · "closed" · "paused" · "timeout" · "off".
    폭주 방지: 간격마다 좌석 관측(cys status) 1회뿐 · 보내는 것은 _onboard_notify(선점 원장)라 심박과 겹쳐도 키당 1회 ·
    kill-switch 가 서 있으면 보내지 않고 끝낸다(심박이 해제 뒤 이어받는다)."""
    window, poll = _onboard_watch_limits()
    if window <= 0:
        return "off"
    deadline = time.monotonic() + window
    stage_state = state
    while time.monotonic() + poll <= deadline:
        time.sleep(poll)
        rec = _onboard_read(_onboard_path(socket))
        if not rec or rec.get("done"):
            return "closed"
        if not _master_ready(_onboard_status(socket)):
            continue
        if not gate_check():
            return "paused"
        stage_state = _read_state(socket) or stage_state
        if stage_state.endswith(":lane-down"):   # ★S9 N2: 레인이 다시 대답한다 — 옛 기록이 아니라 이 호출의 판정으로 알린다
            stage_state = ensure(socket=socket, cwd=cwd)[0]
        # ★(ROLE-B) 기록된 상태가 결판이 아니면(보류·진행 중 — 해제 뒤 심박 ensure 가 아직 새로 적지 않았다) 옛 결판으로
        #   알리지 않고 다음 간격에 다시 본다(유계 창 안). 종전엔 여기서 옛 값으로 알림을 보냈다.
        if _onboard_stage(stage_state) is None:
            continue
        if _onboard_notify(socket, stage_state) != "wait_master":
            return "sent"
    return "timeout"


def _surface(socket, prev_state, state, force=False, detail=None):
    """상태 표면화 — (1) UI 배너 수명 신호(feed --kind) (2) 음성/HUD EVT. kind 전이 또는 최초
    관측 시에만 발화(심박 스팸 억제·'전이 시' 계약). 전부 best-effort·부트 무해(R10).

    ★force=True(앱 부트 레인 전용·2026-07-26): 전이 여부와 무관하게 현재 상태를 1회 표면화한다.
    UI 의 배너 중복 억제(bootbanner.ts lastFormationKind)는 **인메모리**라 앱 재시작 시 소실되는데,
    상태 파일이 이미 complete 인 레인은 전이가 없어 formation-complete 를 다시 발행하지 않는다 →
    새 앱 세션에서 boot-warning 배너가 뜨면 소멸 신호가 영영 오지 않았다. 부트 1회만 강제 재발행해
    그 갭을 닫는다. ⚠주기 스케줄 잡(10분)에는 절대 붙이지 마라 — 매 틱 토스트 스팸이 되살아난다.
    INV-1 불변: 강제 표면화는 상태를 계산·변경하지 않는다(발행 kind 는 호출자가 준 state 그대로).
    detail=피드 본문 override(A2 · pending-resource 의 게이트 축 문구) — None 이면 상태별 기본 본문."""
    if not force and prev_state is not None and state_kind(prev_state) == state_kind(state):
        return False  # 상태 kind 무변화 → 재표면화 생략(배너 dismiss 는 멱등이나 스팸 억제)
    rc = _feed_for_state(state, detail)
    ok = not isinstance(rc, int) or rc == 0   # ★S9 N2: 0 이 아닌 종료 코드로 끝난 발송은 '알렸다'가 아니다
    evt = evt_type_for_state(state)
    if evt and ok:   # ★S9 F6: 이벤트는 받아들여진 피드와만(한 판정 · 한 이벤트)
        _emit_evt(evt, {"socket": socket or "", "state": state, "kind": state_kind(state)})
    return ok


def _record_state(socket, prev, state, detail, live, force=False, feed_detail=None, **kw):
    """★S9 N2: 기록(announced = 마지막으로 알린 판정 · 없으면 "") → 표면화 → 발송 0 일 때만 announced 를 지금 판정으로(키 빠짐).
    ★F6: 발송과 두 번째 기록 사이에 죽으면 다음 틱이 같은 판정을 한 번 더 알린다 — 안 알리는 것보다 두 번이 낫다(수용)."""
    _write_state(socket, state, detail, live, announced=prev or "", **kw)
    if _surface(socket, prev, state, force=force, detail=feed_detail):
        _write_state(socket, state, detail, live, **kw)


def _lane_down(socket, attempts, held):
    """★S9 N1·N2(E-R1)·F5: 무응답·로스터 모름 = 기다린다 — 판정·HELD 알림 0 · 원장(이 틱에 실제로 한 시도 포함)·held 이월 ·
    announced="" · 알림은 24h 만료만."""
    state, detail = "partial:lane-down", "레인 무응답 또는 로스터 모름 — 다음 유효 로스터에서 결원 기동"
    _write_state(socket, state, detail, set(), attempts=attempts, held=held, announced="")
    _onboard_notify(socket, state, detail)
    return state, detail


# ── ensure: 상태 기계 전이 주체 ──
def ensure(socket=None, cwd=None, force_surface=False):
    """편성 전이(멱등·싱글플라이트). 반환: (state, detail). 모든 실패 graceful.

    force_surface=True 면 kind 전이가 없어도 현재 상태를 1회 표면화한다(_surface 주석 참조 —
    앱 부트 레인 전용. 주기 잡은 기본값 False 로 스팸 억제 계약을 유지한다). 상태 판정·기록에는
    아무 영향이 없다(INV-1: complete 는 여전히 classify()==complete 일 때만)."""
    # ① kill-switch — ★fail-closed(2026-08-01 F1): 허용은 exit 0 에서만, 판정 불능도 보류다.
    gate = gate_check()
    if not gate:
        # 보류: 현 관측 기준 상태를 계산해 기록만(신규 기동 0 — 관측·저장·보고는 pause 중 허용 범위).
        installed = _installed_clis()
        live = _live_roles(socket) or set()
        state = classify(installed=installed, live=live, resource_ok=True)
        # exit 4·PAUSED 파일 = 확정 정지(paused) / 그 외 = 판정 불능(gate-unknown) — 상태 문자열로 구분.
        hold = "paused" if getattr(gate, "code", 4) == 4 else "gate-unknown"
        # ★(0.14.42 · ROLE-B) 보류 갈래는 classify 결과와 **무관하게** `partial:<hold>` 로 적는다. 종전엔 complete 만 바꿔
        #   `partial:booting` 같은 관측값이 그대로 남았고, 편성 알림 무장(`_onboard_wait_pending`)과 지켜보기가 그것을 '부분 결판'
        #   으로 읽어 — 편성을 한 번도 돌리지 않았는데 — 해제 뒤 '[편성 부분] 자리 N개가 뜨지 않았다 · 다시 채울까요?' 를
        #   대표·오너에게 보냈다(샌드박스 실측 · formation.log 에 paused 한 줄뿐). 보류는 결판이 아니다(`_onboard_stage` → None).
        state = "partial:" + hold
        # ★자기잠금 방지: 무엇에 막혔는지를 상태파일 detail 과 stdout(_cmd_ensure JSON)에 남긴다.
        detail = (getattr(gate, "reason", "")
                  or "kill-switch(paused) — 편성 보류(gate-check 존중)") + _external_note()
        # 원장은 이월만(보류 경로 = 스폰 0 = 기록 0 — pause 가 래치를 지우면 안 된다)
        # ★S9 E-R2: 기록은 락 안에서 읽고 쓴다 · 다른 ensure 가 쥐었으면 건너뛴다 · 보류는 알리지 않으니 announced 유지
        with _singleflight(socket) as lock:
            if lock.acquired:
                prev_obj = _read_state_obj(socket)
                _write_state(socket, state, detail, live, attempts=_attempts_carry(prev_obj, None),
                             announced=_announced(prev_obj) or "")
        return state, detail

    # ② 싱글플라이트 락
    with _singleflight(socket) as lock:
        if not lock.acquired:
            _touch_state(socket, "inflight: 다른 편성 진행 중(싱글플라이트) — no-op")
            return "partial:inflight", "다른 편성 진행 중(싱글플라이트) — no-op"
        prev_obj = _read_state_obj(socket)   # 전이 감지 + ★T9 시도 원장 carry-forward — ★S9 E-R2: 락 안에서 읽는다
        prev = _announced(prev_obj)          # 배너 수명 신호는 '마지막으로 알린 판정'과 kind 가 다를 때만 표면화

        # ③ CLI 가용성(로그인셸 우산 프로브 — 이 ensure 에서 1회만 수행하고 이하 전 경로가 재사용)
        installed = _installed_clis()

        # ③′ ★로스터 우선 판정(자원 게이트보다 먼저 — 2026-07-26 배너 불멸 수리).
        #    이미 complete(5역할 전원 생존)면 **새로 뜰 노드가 0** 이므로 자원 게이트를 볼 이유가 없다.
        #    구 순서(자원 먼저)는 complete 인 레인을 pending-resource 로 조기 반환시켜 배너 소멸 신호
        #    (formation-complete)를 영원히 발행하지 못하게 했다(라이브 실측: classify=complete ∧
        #    _resource_ok=False → pending-resource 기록).
        #    ★불변식 INV-1: complete 는 **오직 classify()==complete** 일 때만 — 아래 어떤 경로도
        #    formation-complete 를 발행하지 않는다(pending-cli·partial 은 기존 kind 유지 = 기능1
        #    인앱 CLI 설치 온보딩 안내 보존).
        live_now = _live_roles(socket)
        if live_now is None:   # ★S9 N1·N2(E-R1): 기동·시도·판정 알림 0
            return _lane_down(socket, _attempts_carry(prev_obj, None), prev_obj.get("held"))
        # 0156-DEADSHELL-2: the heartbeat runs in the base lane, gate_check asked the BASE daemon. A department that is paused itself
        #   (`cys pause` there: somebody brings it back by hand) gets no start either; recorded like the pause above. A start that
        #   somebody orders goes through: `cys-dept` marks its own calls, and boot_node, launch-agent and cys boot do not come here.
        if _LANE_PAUSED.get(socket) and not os.environ.get("CYS_FORMATION_ORDERED"):
            state, detail = "partial:paused", _gate_verdict(4).reason + _external_note()
            _write_state(socket, state, detail, live_now, attempts=_attempts_carry(prev_obj, None), announced=_announced(prev_obj) or "")
            return state, detail
        # ★T9 시도 원장 이월(생존 관측 리셋·수명 만료 회수) — 이하 전 경로가 이 원장을 기록한다.
        #   0156-DEADSHELL: one good tick is no proof - a seat that dies again and again would be started for ever.
        attempts = {r: e for r, e in _attempts_carry(prev_obj, None).items()
                    if r not in live_now or time.time() - e["last_at"] < FORMATION_PROVEN_S}
        if classify(installed=installed, live=live_now, resource_ok=True) == "complete":
            state = "complete"
            detail = ("라이브 로스터 이미 완결(5역할 생존) — 신규 기동 0 · 자원 게이트 무관"
                      + _external_note())
            _record_state(socket, prev, state, detail, live_now, force_surface, attempts=attempts)
            _onboard_notify(socket, state, detail)   # ⑧ 편성 결판 알림(무장된 새 팀만 · 대상·단계당 1회 · 락 안)
            return state, detail

        # ④ 자원 게이트(complete 가 **아닐 때만** — 실제로 노드를 스폰하는 경로에서만 예산을 본다)
        if not _resource_ok(socket):
            gate_obj = _resource_gate_last(socket)   # ★A2: 게이트 JSON(축) — bool 스텁 레인이면 None
            live = live_now or set()   # ③′ 관측 재사용(cys list 중복 호출 0)
            state = "pending-resource"
            # ★A2(SURVEY B2): 종전 고정 문구 "곱셈 자원 예산 hard" 는 거짓 라벨(곱셈 축은 env 없이 무발화)
            #   — 게이트가 실제로 hard 로 판정한 축(nodes 44/42 …)을 detail·피드에 적고, JSON 축약을
            #   상태파일 gate 키로 영속한다(종전엔 축이 어디에도 남지 않아 사후 진단 불능 · F-a 5).
            detail = _resource_detail(gate_obj) + _external_note()
            _record_state(socket, prev, state, detail, live, force_surface, _resource_feed_body(gate_obj),
                          attempts=attempts, gate=_gate_compact(gate_obj))
            _onboard_notify(socket, state, detail)   # ⑧ 편성 결판 알림(무장된 새 팀만 · 대상·단계당 1회 · 락 안)
            return state, detail

        # CLI 전무 → pending-cli(빈 셸 유지·온보딩 보존)
        if not installed:
            live = live_now or set()   # ③′ 관측 재사용(cys list 중복 호출 0)
            state = classify(installed=installed, live=live, resource_ok=True)
            detail = "CLI 미설치 — 빈 셸 유지·편성 대기(설치 시 자동 완결)" + _external_note()
            _record_state(socket, prev, state, detail, live, force_surface, attempts=attempts)
            _onboard_notify(socket, state, detail)   # ⑧ 편성 결판 알림(무장된 새 팀만 · 대상·단계당 1회 · 락 안)
            return state, detail

        # ⑤⑥ 설치된 CLI 기준 최대 편성. master 먼저(입양 경로) → CSO → 나머지.
        booted = set()
        held = []
        # ★외부 역할은 order 에서 뺀다(2026-08-01) — 생성 자체를 하지 않는다. env 미설정이면
        #   effective_required_roles() == REQUIRED_ROLES 라 종전 순서·집합과 완전히 동일하다.
        order = list(effective_required_roles())
        for role in order:
            cli = ROLE_CLI[role]
            if cli not in installed:
                continue  # 해당 CLI 미설치 = 이 역할 skip(partial)
            # ★T9 시도 원장 게이트(P3-1) — **비생존 역할의 실스폰 시도**만 유계로 묶는다.
            #   생존 좌석(입양·already_up 멱등 경로)은 스폰이 아니므로 원장 무카운트·무게이트
            #   (원장이 입양·복구 경로를 갉아먹지 않게 — 리셋은 _attempts_carry 가 담당).
            before = attempts.get(role)
            if live_now is None or role not in live_now:
                verdict, why = _attempt_gate(attempts, role)
                if verdict != "go":
                    held.append("%s=%s" % (role, verdict))
                    if verdict == "exhausted":
                        sys.stderr.write("[formation] " + why + "\n")   # 소진 = loud 후 보류
                    continue
                _attempt_record(attempts, role)
            if role == "master":
                ok, _d = _ensure_master_seat(socket, cwd)
                if ok is None:   # ★S9 F5: 부서장 자리 재확인 모름 = 이 시도는 없었다 · 이 틱의 기동은 여기서 끝
                    attempts.pop(role, None)
                    attempts.update({role: before} if before else {})
                    break
            else:
                ok, _d = _boot_node(role, socket, cwd)
            if ok:
                booted.add(role)
            elif _d == HELD_LOGIN_FOLDER:
                attempts.pop(role, None)   # A4578 S1 R1: a held seat is no spawn attempt (no cooldown, no held feed)

        # ⑦ 상태 판정·기록·표면화(라이브 재관측 우선)
        live = _live_roles(socket)
        if live is None:   # ★S9 F5(E-R3b 대체): 최종 로스터 모름 = lane-down · 기동 결과로 판정하지 않는다 · 실제 시도는 남긴다
            return _lane_down(socket, attempts, prev_obj.get("held"))
        state = classify(installed=installed, live=live, resource_ok=True)
        detail = "편성 실행 — 기동=%s · 설치CLI=%s" % (
            ",".join(sorted(booted)) or "없음", ",".join(sorted(installed))) + _external_note()
        if held:
            detail += " · 시도원장 보류=%s" % ",".join(held)
        # ★주기 실행 스팸 차단(2026-07-26): 무조건 _feed_for_state 였던 자리를 _surface(전이 시에만
        # 표면화) 로 교체한다. 편성 ensure 가 스케줄 주기(10분)로 붙으면 매 틱마다 사용자에게 토스트가
        # 갔다. prev 는 ensure 진입부에서 읽은 직전 상태 — 동일 kind 면 _surface 계약대로 생략된다.
        # 0156-S05: a changed held list is written only after its notice was taken; until then the file keeps the list last told.
        tell = held and held != (prev_obj.get("held") or [])
        _record_state(socket, prev, state, detail, live, force_surface, attempts=attempts,
                      held=prev_obj.get("held") if tell else held)
        # ★A2(SURVEY B3 Q2-①): 소진/쿨다운 보류는 종전 stderr 1줄뿐이라 어디에도 남지 않았다 — 심박 명령
        #   꼬리는 dcfc728 이후 `|| rc=1 … exit $rc`(부서별 rc 누적)로 바뀌었지만 held 는 exit 0(failed 만
        #   1 · _cmd_ensure)이라 스케줄러가 stderr 를 버리는(schedule.error 는 비0 에서만) 사정은 지금도
        #   같다. 상태파일 held 키(위) + 보류 목록이 **직전 상태파일과 달라졌을 때만** feed 1건 — 같은
        #   보류가 유지되는 매 틱은 침묵(스팸 0) · 해소는 키 소멸로만 표기.
        if tell and _feed(HELD_FEED_TITLE,
                          "%s — 쿨다운/소진 원장에 따라 자동 재시도(소진 래치는 역할 생존 관측 또는 %.0fs 경과 시 "
                          "리셋) · 상태파일 held 키 참조" % (", ".join(held), FORMATION_ATTEMPT_RESET_S),
                          feed_kind_for_state(state)) in (0, None):
            _write_state(socket, state, detail, live, attempts=attempts, held=held,
                         announced=_announced(_read_state_obj(socket)))
        _onboard_notify(socket, state, detail)   # ⑧ 편성 결판 알림(무장된 새 팀만 · 대상·단계당 1회 · 락 안)
        return state, detail


# ── 두 경로 동등성 계획(plan_roster · test_parity_paths) ──
def _directives_dir():
    """계획용 디렉티브 디렉토리 — env/live 팩에 directives 가 있으면 그것, 없으면 모듈 동봉
    (cysjavis-pack/directives). 두 경로가 같은 소스를 읽으므로 해시가 구조적으로 동일."""
    for cand in (os.path.join(PACK_DIR, "directives"),
                 os.path.join(os.path.dirname(SELF_DIR), "directives")):
        if os.path.isdir(cand):
            return cand
    return os.path.join(PACK_DIR, "directives")


_ROLE_DIRECTIVE_FILE = {
    "master": "MASTER_DIRECTIVE.md", "cso": "CSO_DIRECTIVE.md",
    "worker": "WORKER_DIRECTIVE.md", "reviewer-gemini": "REVIEWER_DIRECTIVE.md",
    "reviewer-codex": "REVIEWER_DIRECTIVE.md",
}


def _sha256_file(path):
    import hashlib
    try:
        with open(path, "rb") as f:
            return hashlib.sha256(f.read()).hexdigest()
    except OSError:
        return None


def _plan_directive_hashes():
    d = _directives_dir()
    return {role: _sha256_file(os.path.join(d, fn))
            for role, fn in _ROLE_DIRECTIVE_FILE.items()}


def _c03_pass():
    """MASTER_DIRECTIVE 에 표준 핀 조항이 살아있는가(C03.pin.master 취지)."""
    p = os.path.join(_directives_dir(), "MASTER_DIRECTIVE.md")
    try:
        text = open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        return False
    import javis_preflight
    decision = javis_preflight.rules_check()
    if decision.get("state") in ("approved", "differs", "unreadable", "silent"):
        return decision["state"] == "approved"
    # 표준 핀 대표 마커(preflight CONTENT_PINS 부분집합 — 존재로 C03 취지 확인).
    return ("javis_preflight" in text) and ("4종 의무 노드" in text) and ("master" in text)


class RosterPlan(object):
    """두 경로(버튼·수동)가 산출하는 편성 계획 — 동일 ensure 로 수렴(ensure_fn 동일)."""

    def __init__(self, path):
        self.path = path
        self.ensure_fn = ensure  # 두 경로 동일 함수 → 구조적 수렴(C3)
        self.roles = set(REQUIRED_ROLES)
        self.directive_hashes = _plan_directive_hashes()
        self.c03_pass = _c03_pass()


def plan_roster(path="button"):
    """경로별(button/manual) 편성 계획 반환 — 두 경로가 동일 로스터·주입 디렉티브 해시·C03 을 냄.
    품질 앵커(R2-4): 판정 기준은 노드 수가 아니라 주입 지침의 온전함(해시 대조)."""
    return RosterPlan(path)


# ── self-test(순수 판정 회귀) ──
def self_test():
    fails = []

    def ck(cond, msg):
        if not cond:
            fails.append(msg)

    ck(classify(installed={"claude", "agy", "codex"}, live=set(REQUIRED_ROLES),
                resource_ok=True) == "complete", "complete 오판")
    ck(state_kind(classify(installed={"claude"}, live={"master", "cso"},
                           resource_ok=True)) == "partial", "partial 오판")
    ck(state_kind(classify(installed=set(), live=set(),
                           resource_ok=True)) == "pending-cli", "pending-cli 오판")
    ck(classify(installed={"claude", "agy", "codex"}, live={"master"},
                resource_ok=False) == "pending-resource", "pending-resource 오판")
    # 부분 설치를 complete 로 오판 금지(Sim S2-5)
    ck(classify(installed={"claude"}, live=set(REQUIRED_ROLES),
                resource_ok=True) != "complete", "부분 CLI 를 complete 로 오판")
    # 락 키 유일성(부서 basename 동일 → 전체 경로 유일화)
    ck(_sanitize_key("/s/cys-dept-dept-1/cys.sock") !=
       _sanitize_key("/s/cys-dept-dept-2/cys.sock"), "동일 basename 두 부서 키 충돌")
    ck(_sanitize_key("") == _sanitize_key(None) == "base", "미설정=base 키")
    # ★agent 사망 인지(2026-07-27 hotfix): 죽은 agent 좌석은 역할 부재 → 재기동 대상.
    dead = {"surfaces": [
        {"role": "master", "exited": False, "agent_alive": False},
        {"role": "cso", "exited": False, "agent_alive": True},
        {"role": "worker-2", "exited": False, "agent_alive": True},
        {"role": "reviewer-gemini", "exited": False, "agent_alive": None},   # 빈 셸(등록 agent 없음)
        {"role": "reviewer-codex", "exited": True, "agent_alive": True},     # 종료 surface
    ]}
    live = _roster_from_status(dead)
    ck("master" not in live, "agent 사망(agent_alive=false) 좌석을 생존으로 오판")
    ck("cso" in live and "worker" in live, "생존 agent 역할 누락(변형 role 귀속 포함)")
    ck("reviewer-gemini" in live, "빈 셸(agent_alive=None)은 종전대로 좌석 생존")
    ck("reviewer-codex" not in live, "exited surface 를 생존으로 오판")
    # 좌석 관측(require_live_agent=False)은 구 동작 그대로 — master 좌석 재생성 오폭 차단.
    seats = _roster_from_status(dead, require_live_agent=False)
    ck("master" in seats, "좌석 관측이 죽은 agent 좌석을 놓치면 master 를 중복 생성한다")
    ck(classify(installed={"claude", "agy", "codex"}, live=live,
                resource_ok=True) != "complete", "agent 전멸 부서를 complete 로 오판")
    # TSV 폴백 파서(구 경로)는 동일 역할 귀속을 유지한다.
    ck(_roster_from_list_tsv(
        "surface:1\trole=cso-1\tpid=1\texited=false\tt\t/\n"
        "surface:2\trole=worker\tpid=2\texited=true\tt\t/\n") == {"cso"},
       "TSV 폴백 파서 회귀(exited 무시·변형 role 귀속)")
    # ★외부 역할 제외(2026-08-01) — env 미설정 회귀 + 제외 시 로스터/생성 경로 이탈.
    #   env 를 직접 만지지 않고 external_roles 인자로 검증(테스트 격리 · 프로세스 env 오염 0).
    ck(effective_required_roles(external=()) == REQUIRED_ROLES, "제외 0 이면 로스터 불변")
    ck(effective_required_roles(external={"master"}) ==
       ("cso", "worker", "reviewer-gemini", "reviewer-codex"),
       "master 제외 시 의무 4종만 남아야(순서 보존)")
    # master 없는 로스터 + master 제외 → complete(외부 세션 담당이므로 결원 아님)
    ck(classify(installed={"claude", "agy", "codex"},
                live={"cso", "worker", "reviewer-gemini", "reviewer-codex"},
                resource_ok=True, external_roles={"master"}) == "complete",
       "master 외부 제외인데 complete 로 안 올라감")
    # 같은 입력에 제외가 없으면 complete 가 **아니어야** 한다(제외가 판정을 실제로 바꾼다는 증거)
    ck(classify(installed={"claude", "agy", "codex"},
                live={"cso", "worker", "reviewer-gemini", "reviewer-codex"},
                resource_ok=True, external_roles=()) != "complete",
       "제외 없이 master 결원을 complete 로 오판")
    # 의무 4종은 제외해도 결원이다(master 제외가 4종 계약을 갉아먹지 않음)
    ck(classify(installed={"claude", "agy", "codex"}, live={"cso", "worker"},
                resource_ok=True, external_roles={"master"}) != "complete",
       "master 제외가 의무 4종 결원까지 덮음")
    ck(classify(installed=set(), live=set(), resource_ok=True,
                external_roles={"master"}) == "pending-cli:cso,reviewer-codex,reviewer-gemini,worker",
       "pending-cli 역할 목록에서 외부 역할 미제외")
    # ★kill-switch fail-closed 봉인(2026-08-01 F1) — 판정은 순수 함수 _gate_verdict 로 핀한다
    #   (subprocess·파일 접촉 0 = 라이브 데몬 무접촉·환경 무관 결정론).
    ck(bool(_gate_verdict(0)) is True, "exit 0(running) 인데 편성 진행 불허")
    ck(bool(_gate_verdict(4)) is False, "exit 4(paused) 인데 편성 강행 — kill-switch 무력화")
    for bad in (1, 2, 3, 127):
        ck(bool(_gate_verdict(bad)) is False,
           "exit %d(판정 불능) 을 진행 허용으로 오판 — fail-open 회귀" % bad)
    ck(bool(_gate_verdict(3, bypass=True)) is True,
       "%s=1 명시 우회가 동작하지 않음(자기잠금)" % GATE_BYPASS_ENV)
    # 우회는 '판정 불능' 전용 — 확정 정지(exit 4·PAUSED 파일)를 env 로 풀면 봉인이 아니라 뒷문이다.
    ck(bool(_gate_verdict(4, bypass=True)) is False, "우회 env 가 exit 4(paused) 까지 무력화")
    ck(bool(_gate_verdict(0, paused_file="/x/AUTOPILOT_PAUSED", bypass=True)) is False,
       "PAUSED 파일 적중을 gate-check exit 0·우회 env 가 덮음")
    ck("판정 불능" in _gate_verdict(3).reason and "3" in _gate_verdict(3).reason,
       "보류 사유(exit 코드 포함)가 detail 로 노출되지 않음 — 자기잠금 진단 불가")
    ck(len(paused_paths()) == 2, "PAUSED kill-switch 파일 2경로 규약(§9-4) 이탈")
    # ── ★T9 자원 게이트 3분기 재명세(R3-P03-1) — 순수 분기 핀 + end-to-end 재시도 형상 ──
    ck(_resource_branch(2) == "block", "exit 2 가 block 아님")
    ck(_resource_branch(64) == "retry" and _resource_branch(70) == "retry",
       "64/70(스큐·내부오류)이 retry 아님 — 측정불능=통과 회귀")
    ck(_resource_branch(127) == "exec-fail", "127 이 exec-fail(무재시도 단일 버킷) 아님")
    ck(_resource_branch(0) == "proceed" and _resource_branch(1) == "proceed"
       and _resource_branch(3) == "proceed", "0/1/기타가 proceed 아님")
    g = globals()
    saved_run, saved_gp = g["_run"], g["_gate_path"]
    import io as _io
    import contextlib as _ctx
    try:
        g["_gate_path"] = lambda: "/fake/javis_resource_gate.py"
        # ① rc=2 → False · 재시도 없음(1회 호출)
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw)) or (2, "", ""))
        with _ctx.redirect_stderr(_io.StringIO()):
            ck(_resource_ok(None) is False and len(calls) == 1, "rc=2 즉시 차단 회귀")
        ck(any("--formation-size" in c for c in calls[0][0]), "본 호출에 --formation-size 부재")
        # ② rc=64 → 무플래그 1회 재시도(timeout 15) rc=0 → True
        calls = []

        def _r64(argv, timeout=30, **_kw):
            calls.append((list(argv), timeout, _kw))
            return (64, "", "") if len(calls) == 1 else (0, "", "")
        g["_run"] = _r64
        with _ctx.redirect_stderr(_io.StringIO()):
            ok64 = _resource_ok(None)
        ck(ok64 is True and len(calls) == 2, "64 재시도 1회 계약 위반: %d회" % len(calls))
        ck("--formation-size" not in calls[1][0], "재시도가 무플래그가 아님(스큐 미해소)")
        ck(calls[1][1] == RESOURCE_RETRY_TIMEOUT_S, "재시도 timeout 15s 계약 위반: %r" % (calls[1][1],))
        # ③ rc=70 → 재시도 rc=2 → False(재시도 hard 는 차단으로 접힘)
        calls = []

        def _r70(argv, timeout=30, **_kw):
            calls.append((list(argv), timeout, _kw))
            return (70, "", "") if len(calls) == 1 else (2, "", "")
        g["_run"] = _r70
        with _ctx.redirect_stderr(_io.StringIO()):
            ck(_resource_ok(None) is False and len(calls) == 2, "70→재시도 hard 가 False 아님")
        # ④ rc=127 → 무재시도(1회)·True(loud 진행)
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw)) or (127, "", "no such file"))
        with _ctx.redirect_stderr(_io.StringIO()):
            ck(_resource_ok(None) is True and len(calls) == 1, "127 무재시도·진행 계약 위반")
        # ⑤ rc=1(soft) → True·1회
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw)) or (1, "", ""))
        ck(_resource_ok(None) is True and len(calls) == 1, "soft(1) 진행 회귀")
        # ── ★A2(SURVEY B2) 게이트 JSON 보존 — _resource_verdict 는 판정은 그대로, stdout 만 살린다 ──
        gate_json = json.dumps({"verdict": "hard_block",
                                "trips": [{"metric": "servers", "value": 4, "soft": 2,
                                           "hard": 3, "level": "hard"}],
                                "warnings": [], "measured": {"servers": 4}})
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw)) or (2, gate_json, ""))
        ok2, gate2 = _resource_verdict(None)
        ck(ok2 is False and isinstance(gate2, dict) and gate2.get("verdict") == "hard_block"
           and len(calls) == 1, "rc=2 + JSON stdout 이 (False, dict) 아님 — 축 정보 유실")
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw)) or (2, "not json {", ""))
        ok3, gate3 = _resource_verdict(None)
        ck(ok3 is False and gate3 is None and len(calls) == 1, "rc=2 + 파손 stdout 이 (False, None) 아님")
        # 슬롯 경유(ensure ④ 소비 형상): _resource_ok 는 bool, JSON 은 _resource_gate_last 로 · 읽고 비움.
        g["_run"] = lambda argv, timeout=30, **_kw: (2, gate_json, "")
        ck(_resource_ok("/x/a.sock") is False
           and (_resource_gate_last("/x/a.sock") or {}).get("verdict") == "hard_block",
           "_resource_ok 슬롯이 게이트 JSON 을 나르지 않음")
        ck(_resource_gate_last("/x/a.sock") is None, "슬롯이 읽고 비워지지 않음(stale 라벨 위험)")
        # ★오너 2026-10-22 「부서 만들기 무한으로 하고, 제약을 해제해」: hard 원인이 nodes(개수) 하나뿐이면 편성 진행 ·
        #   CYS_FORMATION_NODES_HARD=1 이면 종전대로 차단 · nodes+실자원 축 혼합 hard 는 여전히 차단.
        nodes_json = json.dumps({"verdict": "hard_block",
                                 "trips": [{"metric": "nodes", "value": 68, "soft": 12, "hard": 62, "level": "hard"}],
                                 "warnings": [], "measured": {"nodes": 68}})
        g["_run"] = lambda argv, timeout=30, **_kw: (2, nodes_json, "")
        _prev_nh = os.environ.pop("CYS_FORMATION_NODES_HARD", None)
        try:
            with _ctx.redirect_stderr(_io.StringIO()):
                okn, gn = _resource_verdict(None)
            ck(okn is True and isinstance(gn, dict), "nodes 단독 hard 가 진행(True)이 아님 — 오너 2026-10-22 지시 회귀")
            os.environ["CYS_FORMATION_NODES_HARD"] = "1"
            okn2, _gn2 = _resource_verdict(None)
            ck(okn2 is False, "CYS_FORMATION_NODES_HARD=1 인데 nodes hard 가 차단되지 않음")
            os.environ.pop("CYS_FORMATION_NODES_HARD", None)
            mixed = json.dumps({"verdict": "hard_block", "trips": [
                {"metric": "nodes", "value": 68, "soft": 12, "hard": 62, "level": "hard"},
                {"metric": "servers", "value": 4, "soft": 2, "hard": 3, "level": "hard"}],
                "warnings": [], "measured": {}})
            g["_run"] = lambda argv, timeout=30, **_kw: (2, mixed, "")
            okm, _gm = _resource_verdict(None)
            ck(okm is False, "nodes+실자원 혼합 hard 인데 차단되지 않음")
        finally:
            os.environ.pop("CYS_FORMATION_NODES_HARD", None)
            if _prev_nh is not None:
                os.environ["CYS_FORMATION_NODES_HARD"] = _prev_nh
        # ── ★R2(리뷰 major) 레인 전달 — 게이트의 부트 유예·보류 래치는 레인 종속이다 ──
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw))
                                                     or (0, "{}", ""))
        _resource_verdict("/dept/cys.sock")
        env0 = (calls[0][2] or {}).get("env") or {}
        ck(env0.get("CYS_GATE_LANE_SOCKET") == "/dept/cys.sock",
           "게이트 자식 env 에 레인 소켓이 없다 — 부서 편성이 base 의 boot-epoch·래치를 본다: %r"
           % (sorted(k for k in env0 if k.startswith("CYS_")),))
        ck("CYS_SOCKET" not in (calls[0][2] or {}).get("env", {})
           or env0.get("CYS_SOCKET") == os.environ.get("CYS_SOCKET"),
           "레인 전달이 CYS_SOCKET 을 덮어써 게이트 안 `cys ps` 원장 대상까지 바꿨다(집계 모집단 변경)")
        # 재시도(64 스큐) 경로도 같은 레인이어야 한다
        calls = []

        def _r64b(argv, timeout=30, **_kw):
            calls.append((list(argv), timeout, _kw))
            return (64, "", "") if len(calls) == 1 else (0, "{}", "")
        g["_run"] = _r64b
        with _ctx.redirect_stderr(_io.StringIO()):
            _resource_verdict("/dept/cys.sock")
        ck(len(calls) == 2 and ((calls[1][2] or {}).get("env") or {})
           .get("CYS_GATE_LANE_SOCKET") == "/dept/cys.sock",
           "축소 재시도가 레인을 잃었다(다른 레인의 유예·래치로 판정): %r" % (calls[1][2],))
        # 음성 대조: socket 이 없으면 env 를 만들지 않는다(종전 호출 형상 보존)
        calls = []
        g["_run"] = lambda argv, timeout=30, **_kw: (calls.append((list(argv), timeout, _kw))
                                                     or (0, "{}", ""))
        _resource_verdict(None)
        ck("env" not in (calls[0][2] or {}),
           "socket 없는 호출이 env 를 만들었다(불필요한 환경 사본): %r" % (calls[0][2],))
    finally:
        g["_run"], g["_gate_path"] = saved_run, saved_gp
    # ── ★A2 라벨 순수 함수 핀 — hard 축만 · JSON 부재=축 미상 · 거짓 라벨(곱셈) 0 · gate 축약 규약 ──
    _g = {"verdict": "hard_block",
          "trips": [{"metric": "nodes", "value": 44, "soft": 15, "hard": 42, "level": "hard"},
                    {"metric": "servers", "value": 2, "soft": 2, "hard": 3, "level": "soft"}],
          "warnings": ["context_unmeasured"], "measured": {"nodes": 44}}
    ck("nodes 44/42" in _resource_detail(_g) and "servers" not in _resource_detail(_g),
       "hard 축(nodes 44/42)만 detail 에 적히지 않음")
    ck("축 미상" in _resource_detail(None) and "JSON 없음" in _resource_detail(None),
       "JSON 부재가 '축 미상(JSON 없음)' 아님")
    ck("곱셈" not in _resource_detail(None) and "곱셈" not in _resource_feed_body(None),
       "축 미상 문구에 거짓 라벨(곱셈) 잔존")
    ck("nodes 44/42" in _resource_feed_body(_g), "피드 본문에 hard 축 부재")
    ck(_gate_compact(_g) == {"verdict": "hard_block", "trips": _g["trips"],
                             "warnings": _g["warnings"], "measured": _g["measured"]}
       and _gate_compact(None) is None and _gate_compact({}) is None, "gate 축약 규약 위반")
    # ── ★T9 시도 원장 유계(P3-1 — boot_supervisor 동형) — 순수 함수 핀 ──
    at = {}
    t0 = 1000.0
    ck(_attempt_gate(at, "worker", now=t0)[0] == "go", "빈 원장이 go 아님")
    _attempt_record(at, "worker", now=t0)
    ck(_attempt_gate(at, "worker", now=t0 + 1)[0] == "cooldown",
       "쿨다운(30s) 내 재시도를 차단하지 않음")
    ck(_attempt_gate(at, "worker", now=t0 + 31)[0] == "go", "쿨다운 경과 후 go 아님")
    _attempt_record(at, "worker", now=t0 + 31)   # 2회
    ck(_attempt_gate(at, "worker", now=t0 + 32)[0] == "cooldown", "선형 백오프(2회=60s) 미적용")
    _attempt_record(at, "worker", now=t0 + 100)  # 3회 = MAX
    ck(_attempt_gate(at, "worker", now=t0 + 500)[0] == "exhausted",
       "MAX(3) 소진이 exhausted 아님 — 폭주 유계 붕괴")
    ck(_attempt_gate(at, "cso", now=t0)[0] == "go", "타 역할 원장 오염(역할별 독립 위반)")
    # carry: 생존 관측 리셋 · 수명 만료 회수 · 파손 폐기
    prev = {"attempts": {"worker": {"count": 3, "last_at": t0},
                         "cso": {"count": 2, "last_at": t0},
                         "reviewer-codex": {"count": "bogus"}}}
    carried = _attempts_carry(prev, live={"cso"}, now=t0 + 10)
    ck("cso" not in carried, "생존 관측 역할이 원장 리셋되지 않음")
    ck(carried.get("worker", {}).get("count") == 3, "비생존 역할 원장 이월 실패(래치 소실)")
    ck("reviewer-codex" not in carried, "파손 항목이 원장을 오염")
    carried2 = _attempts_carry(prev, live=set(), now=t0 + FORMATION_ATTEMPT_RESET_S + 1)
    ck(carried2 == {}, "수명 만료 회수 실패 — 소진 래치가 영구 봉쇄로 퇴화")
    # ── ★INST-4(P4-5) 설치 안내 플랫폼 분기 핀 ──
    hint = _install_hint()
    if os.name == "nt":
        ck("claude.ai/install.ps1" in hint and "irm" in hint, "Windows 설치 안내가 irm|iex 아님")
    else:
        ck("claude.ai/install.sh" in hint and "curl" in hint, "unix 설치 안내가 curl|bash 아님")
    # 두 경로 동등성(plan_roster)
    b, mn = plan_roster("button"), plan_roster("manual")
    ck(b.ensure_fn is mn.ensure_fn, "두 경로 ensure 수렴 실패")
    ck(b.roles == mn.roles, "두 경로 로스터 불일치")
    ck(b.directive_hashes == mn.directive_hashes, "두 경로 디렉티브 해시 불일치")
    if fails:
        print("javis_formation self-test FAIL: %s" % fails, file=sys.stderr)
        return 1
    print("javis_formation self-test OK (classify 5상태·락 키 유일성·plan_roster 동등성"
          "·external-roles 제외·gate fail-closed·T9 자원게이트 3분기+시도원장 유계"
          "·INST-4 설치안내 분기·A2 게이트 축 라벨(JSON 보존·gate 축약))")
    return 0


def _cmd_ensure(argv):
    """CLI `ensure` — stdout JSON 1줄 + exit 코드(심박 dcfc728 `|| rc=1 … exit $rc` 가 읽는 값).

    exit 0 = complete · partial:*(booting·missing_clis·inflight·paused·gate-unknown) · pending-cli:* ·
             pending-resource — held(시도 원장 보류)가 붙어 있어도 0.
    exit 1 = state_kind == "failed" 뿐. `classify()` 는 `failed` 를 돌려주지 않고(반환 집합: pending-resource /
             pending-cli:* / complete / partial:*), `ensure()` 의 모든 return 도 그 집합 안이다 — exit 1 에
             닿는 길은 아래 최후 예외(catch-all · state="failed:<예외명>")뿐이며, 인터프리터 사고
             (SystemExit·KeyboardInterrupt·구문 오류)는 이 return 에 닿지 않은 채 파이썬 자체 비0 으로 끝난다.
    실패 방향: 예외 경로는 stdout JSON(ok=false)·상태파일 last_tick_note 에 남고 exit 1 → 심박 rc 누적으로
      schedule.error 표면화. held·pending 은 exit 0 이라 rc 로는 보이지 않는다(상태파일 held/gate 키가 흔적).
    """
    socket, cwd, as_json, force_surface = None, None, False, False
    ob_dept, ob_b64 = None, None
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--socket" and i + 1 < len(argv):
            socket = argv[i + 1]; i += 2; continue
        # ★⑧ 편성 결판 알림 무장(0.14.42) — cys-dept allocate --team-spec-b64 성공 꼬리만 넘긴다(심박·부트는 안 넘긴다).
        if a == "--onboard-dept" and i + 1 < len(argv):
            ob_dept = argv[i + 1]; i += 2; continue
        if a == "--onboard-spec-b64" and i + 1 < len(argv):
            ob_b64 = argv[i + 1]; i += 2; continue
        if a == "--cwd" and i + 1 < len(argv):
            cwd = argv[i + 1]; i += 2; continue
        if a == "--json":
            as_json = True; i += 1; continue
        # ★앱 부트 레인 전용(2026-07-26): UI 배너 억제 상태(lastFormationKind)가 앱 재시작으로
        #   소실돼도 소멸 신호가 도달하도록 현재 상태를 1회 강제 표면화. 주기 잡은 붙이지 않는다.
        if a == "--force-surface":
            force_surface = True; i += 1; continue
        i += 1
    if ob_dept and ob_b64:
        onboard_arm(socket, ob_dept, ob_b64)   # 실패는 stderr 1줄 · 알림 0(편성은 그대로)
    try:
        state, detail = ensure(socket=socket, cwd=cwd, force_surface=force_surface)
    except Exception as e:  # 최후 graceful — 예외 스택 대신 명시 메시지
        state, detail = "failed:%s" % type(e).__name__, str(e)
        _touch_state(socket, "failed:%s — %s" % (type(e).__name__, str(e)[:200]))
        _onboard_notify(socket, state, detail)   # ⑧ 실패도 결판이다(무장된 새 팀만 · 1회)
    summary = {"ok": state_kind(state) in ("complete", "partial"),
               "state": state, "kind": state_kind(state), "detail": detail,
               "socket": socket or ""}
    print(json.dumps(summary, ensure_ascii=False))
    # ★⑧ 무장한 생성 꼬리 호출만: 부서장 빈 자리로 각성 지시를 보류했으면 앉을 때까지 유계로 지켜본다(심박·부트는 안 한다 —
    #   무장 인자가 없다). 판정·기록·stdout 은 위에서 이미 끝났다 — 지켜보기는 exit 코드를 바꾸지 않는다.
    if ob_dept and ob_b64:
        try:
            if _onboard_wait_pending(socket, state):
                sys.stdout.flush()
                sys.stderr.write("[formation] 부서장 자리 비어 각성 지시 보류 — 앉을 때까지 지켜본다(유계)\n")
                sys.stderr.write("[formation] 지켜보기 종료: %s\n" % _onboard_watch(socket, state, cwd))
        except Exception as e:  # noqa: BLE001 — 지켜보기 실패는 심박이 이어받는다
            sys.stderr.write("[formation] 지켜보기 예외(무시 · 심박이 이어받음): %s\n" % e)
    # complete=0 / partial·pending=0(부트 무해·비블록) / failed=1(graceful 비0)
    return 1 if state_kind(state) == "failed" else 0


def _cmd_classify(argv):
    installed, live, resource_ok = set(), set(), True
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--installed" and i + 1 < len(argv):
            installed = set(x for x in argv[i + 1].split(",") if x); i += 2; continue
        if a == "--live" and i + 1 < len(argv):
            live = set(x for x in argv[i + 1].split(",") if x); i += 2; continue
        if a == "--no-resource":
            resource_ok = False; i += 1; continue
        i += 1
    print(classify(installed=installed, live=live, resource_ok=resource_ok))
    return 0


def main(argv):
    cmd = argv[1] if len(argv) > 1 else "ensure"
    if cmd in ("self-test", "--self-test"):
        return self_test()
    if cmd == "classify":
        return _cmd_classify(argv[2:])
    if cmd == "ensure":
        return _cmd_ensure(argv[2:])
    sys.stderr.write("usage: javis_formation.py ensure --socket <S> [--cwd D] [--json] "
                     "[--force-surface] [--onboard-dept <부서> --onboard-spec-b64 <명세>] | "
                     "classify --installed a,b --live x,y [--no-resource] | self-test\n"
                     "env: CYS_FORMATION_EXTERNAL_ROLES=<role,role> "
                     "(외부 세션 담당 역할 — 로스터·좌석 생성에서 제외 · 기본 빈값=제외 0)\n"
                     "     CYS_FORMATION_IGNORE_GATE=1 "
                     "(gate-check **판정 불능**일 때만 fail-closed 해제 · 기본 미설정=보류 · "
                     "paused(exit 4)·PAUSED 파일은 우회 불가)\n"
                     "     CYS_ONBOARD_WATCH_S=<초> CYS_ONBOARD_WATCH_POLL_S=<초> "
                     "(--onboard-* 호출의 부서장 착석 지켜보기 창·간격 · 기본 600·10 · 0=끔)\n")
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
