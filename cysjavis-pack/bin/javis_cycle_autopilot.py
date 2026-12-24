#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_cycle_autopilot.py — 컨텍스트 사이클 개시·집행·사후검증 결정론 상태기계 (컴포넌트 1).

설계 정본: 프로젝트 _round/fullauto-cycle/DESIGN_full-auto-cycle.md · 운영 가이드: docs/GUIDE-fullauto-cycle-KR.md (v2 §2 컴포넌트 1).
선례 스타일: ~/.cys/pack/bin/javis_reap_exited.py (결정론 집행), javis_wakeup.py (멱등 큐).

이 스크립트가 하는 일 (happy path LLM 판단 0회):
  tick      — 판단만·짧게. 게이트 6종 전부 통과하면 집행자를 setsid detach 로 스폰하고 즉시 종료.
              in-flight 사이클이 있으면 감독(죽은 집행자 인계 포함), phase=cleared 면 사후검증.
  execute   — 집행자(detach 자식). 선통보 → cys cycle-agent 를 **자식으로** 실행하며 3초 간격
              kill-switch 폴링(감지 즉시 자식 SIGTERM) → settle → 사후검증 → 종결.
  audit     — S0 shadow 오탐 oracle 집계(설계 §5). would_fire ↔ 직후 관측 레코드 대조.
  reset     — lockout 해제(운영자 수동·사유 원장 기록).
  bootstrap-verifier — 검증자 전용 pane 신설 + 워처 기동(게이트6의 전제 생성).
  status    — 부수효과 0. 현재 모드·lease·게이트 판정을 JSON 으로.
  self-test — 데몬 없이 픽스처로 핵심 로직 검증(게이트 판정표·phase 전이·동시성 append).

★안전 불변식 (코드 강제):
  - 자동 clear 의 유일 경로는 `cys cycle-agent --verifier` 다. 이 스크립트는 clear 를 직접 타이핑하지 않는다.
  - **`--force-no-verify` 는 어떤 경로로도 argv 에 실리지 않는다** (아래 build_cycle_agent_argv 참조·self-test 가 박제).
  - kill-switch 는 4중: ①데몬 pause(스케줄 동결) ②cys gate-check ③PAUSED 파일 절대경로 2중
    ④in-flight 3초 폴링 + 자식 SIGTERM.
  - 게이트 실패·측정 모호·원장 미완결 = 무집행(fail-closed). 오탐보다 미집행이 안전측.
  - 기본 모드는 shadow: would_fire 를 원장에 기록만 하고 아무것도 발화하지 않는다.

exit: 0=정상 / 1=오류 / 2=게이트 미통과(정상 skip) / 4=kill-switch / 5=원장 미완결 fail-closed
※ cys schedule 의 action:"command" 는 exit!=0 을 schedule.error 로 승격한다. 잡 등록 시
   command 문자열 끝에 `; exit 0` 을 붙여 정상 skip(2)이 매분 에러로 보이지 않게 한다(IMPL_NOTES_A §5).
"""
import argparse
import functools
import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time

# SAFEIO (integration-0.15.2): the pack's checked file helper, used by the CONTRACT BLOCK's sha256_file / read_json_file /
#   log_append. It is this file's first sibling import, so the bytecode cache is switched off first (no __pycache__ in the
#   pack's bin - SEAL-1 layer 4, as javis_cycle_verifier.py does).
sys.dont_write_bytecode = True
if os.path.dirname(os.path.abspath(__file__)) not in sys.path:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javis_safe_io  # noqa: E402

# ★Windows 즉사 차단(P0): top-level `import fcntl` 은 Windows 에 그 모듈이 없어
#   ModuleNotFoundError 로 이 스크립트 **전체**를 불능화한다 — javis_org.py:9-22 가 같은
#   사고를 먼저 겪고 msvcrt 폴백으로 지혈한 선례가 있다.
#   여기서는 **이름 `fcntl` 을 그대로 유지하는 shim** 을 바인딩한다. 아래 사용처의
#   `fcntl.flock(fd, fcntl.LOCK_EX)` 호출을 한 글자도 바꾸지 않으므로
#     · posix: 진짜 fcntl 모듈이 그대로 바인딩되어 동작이 **바이트 단위로 보존**된다.
#     · Windows: msvcrt 바이트락으로만 접힌다.
#   ★이 형태를 고른 결정적 이유: 사용처 4곳 중 2곳이 아래 CONTRACT BLOCK v1 **안**에 있고
#     그 블록은 javis_cycle_verifier.py 와 **바이트 동일**해야 한다(self-test contract-parity).
#     사용처를 건드리는 어떤 수리도 즉시 parity 를 깨뜨린다 — import 층에서만 접는
#     이 shim 만이 두 계약을 동시에 만족한다(javis_cycle_verifier.py 와 동일 형태).
try:
    import fcntl
except ImportError:  # Windows
    import msvcrt as _msvcrt

    class _FcntlShim(object):
        LOCK_EX = 2      # 값은 posix fcntl 과 동일 — 호출부가 이 상수만 쓰므로 자기정합
        LOCK_UN = 8

        @staticmethod
        def flock(fd, op):
            # msvcrt.locking 은 '현재 위치의 1바이트' 영역락이라 잠글 때와 풀 때의 위치가
            # 같아야 짝이 맞는다 → 위치를 0으로 고정해 걸고 원복한다(중간 lseek 와 무관).
            pos = os.lseek(fd, 0, os.SEEK_CUR)
            try:
                os.lseek(fd, 0, os.SEEK_SET)
                try:
                    _msvcrt.locking(
                        fd, _msvcrt.LK_LOCK if op == _FcntlShim.LOCK_EX else _msvcrt.LK_UNLCK, 1)
                except OSError:
                    pass          # best-effort — 락 실패가 기록 자체를 막지는 않는다
            finally:
                os.lseek(fd, pos, os.SEEK_SET)

    fcntl = _FcntlShim()

# ★U5(0.14.41 · 윈도우 "1분마다 검은 창") — 1분 사슬 **캡처 전용** 호출의 창 정책.
#   이 스크립트는 cysd 의 1분 builtin 잡(`cycle-autopilot-tick`: cysd → bash → python → cys.exe)으로
#   pane 밖에서 돈다. 저장소의 유일한 실기 관측(737af2a7 · 2026-07-11 오너)이 가리킨 고리가
#   숨긴 python → cys.exe 라, 그 캡처 호출(run · run_wakeup = stdout·stderr 파이프)에만
#   CREATE_NO_WINDOW 를 건다(설계 §3 U5 · 반박 D1 · 선례 javis_hud_bridge.py NOWIN). 출력은 파이프로
#   받으므로 소실이 없다.
#   ⚠전역 적용 금지: stdio 를 지정하지 않은 호출(훅·부트 출력)에 걸면 자식이 새 숨은 콘솔에 붙어
#     출력을 잃는다(②③④). pane(ConPTY) 자식에도 걸지 않는다(검은 pane).
#   ⚠이 이름은 아래 CONTRACT BLOCK 의 run() 이 쓴다 — javis_cycle_verifier.py 도 **반드시** 같은 이름을
#     블록 밖에 정의해야 한다(verifier 는 pane 거주라 빈 dict). 한쪽이 빠지면 run() 이 NameError →
#     rc 127 → kill_switch fail-closed 로 사이클이 조용히 멈춘다(② 무clear). 값·존재·범위·실스폰은
#     run_bootstrap_health.py H-WIN-13 이 잰다.
_CAPTURE_SPAWN_KW = {"creationflags": 0x08000000} if os.name == "nt" else {}

# ═══════════════════════ CONTRACT BLOCK v1 START ═══════════════════════
# ★이 블록은 javis_cycle_autopilot.py / javis_cycle_verifier.py 에 **바이트 동일**하게 존재한다.
# 한쪽만 고치면 양쪽 self-test 의 contract-parity 검사가 즉시 실패한다(이음매 드리프트 차단).
# 고정 계약(발주 브리프 · 설계 v2 §2) — 임의 변경 금지.

# SAFEIO HOTPATH (integration-0.15.2, ticket INTEG-SAFEIO-HOTPATH): the hot-path reads of this pair (the ACTIVE_PROJECT
#   pointer at import, the CYCLE_LOG ledger, the ctx override, the knob files, state.json, the session transcript) open
#   through javis_safe_io: a regular file only (a FIFO or a device never holds an open), no link at the leaf, no linked
#   folder below the stable root, O_NONBLOCK, at most cap bytes by fstat. A refusal is an OSError, so each site gives its
#   old "unreadable" answer, plus one stderr line per site per process. RULING-SAFEIO-S3 B (ticket ADDENDUM): where the
#   helper reports the platform unsupported (Windows writes, a POSIX without dir_fd) a site keeps its accepted-tip method -
#   _safeio_unsupported() is the one check and _legacy_open() the one raw open - so the autopilot and the verifier keep
#   running there (no clear = owner fatal risk 2); a refusal on a supported platform is never retried raw.
POINTER_READ_CAP = 64 * 1024                  # ACTIVE_PROJECT and the STATE_DIR knob files: one short line
LEDGER_READ_CAP = 1024 * 1024 * 1024          # CYCLE_LOG: 11,851,691 B after 65.5 days on the dev host 2026-11-25 (~63 MiB/y)
TRANSCRIPT_READ_CAP = 4 * 1024 * 1024 * 1024  # session .jsonl: largest of 1,851 on the dev host 2026-11-25 = 294,535,319 B
_SAFEIO_NOTED = set()


def _safeio_unsupported(err):
    """RULING-SAFEIO-S3 B: javis_safe_io's one platform check (is_platform_unsupported) - True only for
    Refused("unsupported"), never for a refused file (link, FIFO, hard link, linked folder) on a supported platform."""
    return javis_safe_io.is_platform_unsupported(err)


def _safeio_note(what, err):
    """One stderr line per site per process for a file javis_safe_io refused; the caller then gives its old answer."""
    if what in _SAFEIO_NOTED:
        return
    _SAFEIO_NOTED.add(what)
    try:
        sys.stderr.write("[cycle-safeio] safe-io refused %s: %s\n" % (what, err))
    except Exception:  # noqa: BLE001 - a note never breaks its caller
        pass


def _legacy_open(path, mode, what, **kw):
    """RULING-SAFEIO-S3 B: the pre-0.15.2 raw open(), called ONLY after _safeio_unsupported() was True for this file.
    The notice is javis_safe_io.warn_unsupported_once: one line per process, shared with log_append's legacy write."""
    try:
        javis_safe_io.warn_unsupported_once("cycle autopilot/verifier files (first: %s)" % what)
    except Exception:  # noqa: BLE001 - a notice never breaks its caller
        pass
    return open(path, mode, **kw)


def _safeio_text(path, owned_dir, what, cap, encoding="utf-8", errors="strict"):
    """A text file for reading path, as open(path, "r", encoding=, errors=) gave it, after javis_safe_io's checks under
    owned_dir. FileNotFoundError and other OSErrors reach the caller as open()'s did; a refusal is an OSError + one note."""
    try:
        fd = javis_safe_io.open_regular(path, owned_dir=owned_dir)
    except javis_safe_io.Refused as e:
        if _safeio_unsupported(e):
            return _legacy_open(path, "r", what, encoding=encoding, errors=errors)
        _safeio_note(what, e)
        raise
    try:
        size = os.fstat(fd).st_size
        if size > cap:
            raise javis_safe_io.Refused("too-big", path, "%d bytes > %d" % (size, cap))
        return os.fdopen(fd, "r", encoding=encoding, errors=errors)
    except BaseException as e:
        os.close(fd)
        if isinstance(e, javis_safe_io.Refused):
            _safeio_note(what, e)
        raise


def _resolve_project_root():
    """프로젝트 루트 결정론 해석 — 배포 이식성(개인 경로 하드코딩 금지).

    우선순위: env CYS_PROJECT_ROOT → cwd 상향탐색(_round/ 보유 디렉토리) →
    $HOME/_round/ACTIVE_PROJECT 포인터(save-state.sh 동형 관행) → $HOME 폴백.
    스케줄 스폰(cwd 비보장) 운영은 잡 command 에 CYS_PROJECT_ROOT 명시를 권장한다.
    """
    env = os.environ.get("CYS_PROJECT_ROOT", "").strip()
    if env and os.path.isdir(os.path.join(env, "_round")):
        return env
    d = os.getcwd()
    prev = None
    while d and d != prev:
        if os.path.isdir(os.path.join(d, "_round")):
            return d
        prev, d = d, os.path.dirname(d)
    home = os.path.expanduser("~")
    try:
        # SAFEIO HOTPATH site 1/2: under the home root - a FIFO, a link or a linked _round reads as absent; a pointer that
        #   is not UTF-8 falls back to $HOME too instead of failing the import (it raised ValueError out of the import).
        with _safeio_text(os.path.join(home, "_round", "ACTIVE_PROJECT"), home, "ACTIVE_PROJECT", POINTER_READ_CAP) as f:
            cand = f.readline().strip()
        if cand and os.path.isdir(os.path.join(cand, "_round")):
            return cand
    except (OSError, ValueError):
        pass
    return home


PROJECT = _resolve_project_root()
CYCLE_LOG = os.path.join(PROJECT, "_round", "cycle_autopilot_log.jsonl")
# SAFEIO FIX1 (integration-0.15.2, codex M1): the stable root CYCLE_LOG is appended under = the project dir, never the
#   log's own folder. javis_safe_io opens it no-follow and walks _round below it no-follow: a linked _round is refused.
CYCLE_LOG_ROOT = PROJECT
STATE_DIR = os.path.join(os.path.expanduser("~"), ".local", "state", "cys", "cycle_autopilot")
STATE_JSON = os.path.join(STATE_DIR, "state.json")
HEARTBEAT = os.path.join(STATE_DIR, "verifier.heartbeat")
BASELINE_DIR = os.path.join(STATE_DIR, "baselines")   # [v2.1] 사이클별 baseline 원장

EXIT_OK = 0       # 정상
EXIT_ERR = 1      # 오류
EXIT_GATE = 2     # 게이트 미통과(정상 skip) — ※tick 은 이 코드를 밖으로 내보내지 않는다(§tick 계약)
EXIT_KILL = 4     # kill-switch
EXIT_LEDGER = 5   # 원장 미완결 fail-closed

# [v2.1 ④] phase 의미론 교정: 자식 종료는 clear 성공을 뜻하지 않는다.
#   fired → executor_exited(자식 종료·exit 기록) → 사후검증이 셋 중 하나로 종결:
#     cleared_verified  실효 확인(신규 세션·상대 급락·nonce·복구파일)
#     failed_preclear   clear 미실행이 **확인**됨(측정 유효한데 세션 그대로)
#     indeterminate     판정 불능(측정 무효·조회 실패) — 성공으로도 실패로도 세지 않는다
#   failed 는 집행 자체가 깨진 경우(kill-switch 중단·집행자 사망·선통보 실패).
PHASES = ("armed", "prenotified", "fired", "executor_exited",
          "cleared_verified", "failed_preclear", "indeterminate", "failed")
TERMINAL_PHASES = ("cleared_verified", "failed_preclear", "indeterminate", "failed")
SUCCESS_PHASE = "cleared_verified"
PHASE_NEXT = {
    "armed": ("prenotified", "failed"),
    "prenotified": ("fired", "failed"),
    "fired": ("executor_exited", "failed"),
    "executor_exited": ("cleared_verified", "failed_preclear", "indeterminate", "failed"),
    "cleared_verified": (),
    "failed_preclear": (),
    "indeterminate": (),
    "failed": (),
}
LOG_KEYS = ("ts", "cycle_id", "phase", "role", "surface", "detail")
LOG_MAX_BYTES = 4096

HEARTBEAT_MAX_AGE = 90.0      # 게이트6 — 검증자 워처 생존 판정 창
HEARTBEAT_TOUCH_SECS = 30.0   # 워처 touch 주기
STAGE2_WINDOW = 120.0         # cys cycle-agent --timeout 기본값 = 검증자 신선도 기준선 폭
CYCLE_AGENT_TIMEOUT = 120     # --timeout (단계당 · 1콜 전체는 단일 전체 시한 570s 로 잘림 — 점유 대기 포함 · 데몬 응답 가정 · cys.rs CycleBudget)
#   ★사전 턴 확인이 --timeout 한 벌, 재주입 직전 유휴 대기가 CLEAR_VERIFY_SECS(75) 한 벌을 더 쓴다.
#   재주입 직전 유휴 대기로 quiescing 유지 구간도 길어진다.
#   LEASE_TTL(900) 안이며, 인계는 'lease 갱신 없음 + pid 사망' 둘 다일 때만이라 산 실행은 뺏기지 않는다.
VERIFIER_ROLE = "cycle-verifier"
CYS = "cys"
RUN_TIMEOUT = 25.0
PAUSED_BASENAME = "AUTOPILOT_PAUSED"


def pack_dir():
    """$CYS_PACK_DIR 우선, 없으면 ~/.cys/pack (팩 스크립트 관행과 동일)."""
    return os.environ.get("CYS_PACK_DIR", "").strip() or os.path.join(
        os.path.expanduser("~"), ".cys", "pack")


def paused_paths():
    """kill-switch 파일 경로 2중(절대경로 핀). 하나라도 존재하면 무집행."""
    return [os.path.join(pack_dir(), PAUSED_BASENAME),
            os.path.join(PROJECT, "_round", PAUSED_BASENAME)]


def state_socket_dir():
    """cys 소켓 부모 디렉터리 = 데몬 상태 디렉터리(feed.jsonl 이 사는 곳)."""
    sock = (os.environ.get("AITERM_SOCKET", "").strip()
            or os.environ.get("CYS_SOCKET", "").strip())
    if sock:
        return os.path.dirname(os.path.abspath(sock))
    return os.path.join(os.path.expanduser("~"), ".local", "state", "cys")


def nonce_for(cycle_id):
    """사이클 nonce — --resume-text 에 실려 신규 세션 jsonl 에서 grep 된다."""
    return "cycle-%d" % int(cycle_id)


def new_cycle_id():
    return int(time.time())


def run(cmd, timeout=RUN_TIMEOUT, stdin_text=None):
    """subprocess 러너 — (rc, stdout, stderr). 예외도 rc!=0 로 정규화(fail-soft)."""
    try:
        # 창 정책은 블록 밖 `_CAPTURE_SPAWN_KW`(파일별 정의 — autopilot=nt NOWIN · verifier=빈 dict).
        p = subprocess.run(cmd, capture_output=True, text=True,
                           timeout=timeout, input=stdin_text, **_CAPTURE_SPAWN_KW)
        return p.returncode, p.stdout or "", p.stderr or ""
    except Exception as e:  # noqa: BLE001 — 러너는 절대 예외를 올리지 않는다
        return 127, "", "runner error: %s" % e


def no_send():
    """CYS_AUTOPILOT_NO_SEND=1 이면 모든 아웃바운드 주입을 봉인(테스트·개발 안전핀)."""
    return os.environ.get("CYS_AUTOPILOT_NO_SEND", "").strip() in ("1", "true", "yes")


def kill_switch(runner=run):
    """(killed:bool, reason:str). 판정 불능(데몬 무응답)도 killed=True — fail-closed."""
    for p in paused_paths():
        if os.path.exists(p):
            return True, "PAUSED 파일 존재: %s" % p
    rc, _out, err = runner([CYS, "gate-check"])
    if rc == 4:
        return True, "cys gate-check exit 4 (daemon paused)"
    if rc != 0:
        return True, "cys gate-check exit %d (판정 불능 → fail-closed): %s" % (rc, err.strip()[:120])
    return False, ""


def fetch_status(runner=run):
    """cys status --json → dict. 조회 불가 시 None(= 무집행 신호)."""
    rc, out, _err = runner([CYS, "status", "--json"])
    if rc != 0:
        return None
    try:
        d = json.loads(out)
    except ValueError:
        return None
    return d if isinstance(d, dict) else None


def surface_row(status, role):
    """role 로 살아있는 surface row 1건(동명 다수면 surface_id 최소 — 결정론)."""
    rows = []
    for s in (status or {}).get("surfaces") or []:
        if not isinstance(s, dict):
            continue
        if s.get("role") != role:
            continue
        if s.get("exited") is True:
            continue
        rows.append(s)
    if not rows:
        return None
    rows.sort(key=lambda r: r.get("surface_id") or 0)
    return rows[0]


# SAFEIO (integration-0.15.2): the hashed files are the seats' SESSION_STATE.md / <ROLE>_TODO.md. Largest measured on the
#   dev host 2026-11-25: 4,522,211 B (~/.cys/pack-dept-dept-5/round/SESSION_STATE.md, 287 files) -> cap >= 10x.
HASH_READ_CAP = 64 * 1024 * 1024


# SAFEIO FIX1-CLOSE (RULING-SAFEIO-FIX1-CLOSE item 2a): every read under a pack / project / lane-state root passes owned_dir.
def _safeio_owned_root(path, *extra):
    """The stable root a read of path is taken under: the DEEPEST of STATE_DIR, PROJECT, pack_dir() and extra that
    lexically holds path - javis_safe_io opens it no-follow and walks every folder below it no-follow, so a linked
    round / _round / tasks / baselines folder is refused. Deepest, not first: PROJECT falls back to $HOME. None for any
    other path: no stable root of ours, only the leaf is checked - a read with no owned root follows links the user
    placed. Lexical only: nothing is stat'ed or followed."""
    full = os.path.normcase(os.path.normpath(os.path.abspath(path)))
    best = None
    for root in (STATE_DIR, PROJECT, pack_dir()) + extra:
        r = os.path.normpath(os.path.abspath(root))
        if full.startswith(os.path.normcase(r.rstrip(os.sep) + os.sep)) and (best is None or len(r) > len(best)):
            best = r
    return best


def sha256_file(path):
    """파일 sha256 hex. 없거나 못 읽으면 None (cycle-agent handshake 본문과 동일 알고리즘)."""
    try:
        # SAFEIO: a regular file only, at most HASH_READ_CAP bytes - a FIFO, device, link or bigger file is unreadable (None).
        #   A linked folder under its root (_safeio_owned_root) is refused too.
        return hashlib.sha256(javis_safe_io.read_regular(path, HASH_READ_CAP, owned_dir=_safeio_owned_root(path))).hexdigest()
    except OSError:
        return None


def mtime_of(path):
    try:
        return os.stat(path).st_mtime
    except OSError:
        return None


def file_state(path):
    """[v2.1 ①] baseline 기록·검증자 심사 공용 파일 관측 — {exists, sha256, mtime}."""
    try:
        st = os.stat(path)
    except OSError:
        return {"exists": False, "sha256": None, "mtime": None}
    return {"exists": True, "sha256": sha256_file(path), "mtime": st.st_mtime}


def baseline_path(cycle_id):
    """[v2.1 ①] 사이클 baseline 레코드 경로. 검증자가 같은 규칙으로 찾아 읽는다."""
    return os.path.join(BASELINE_DIR, "cycle-%d.json" % int(cycle_id))


# SAFEIO (integration-0.15.2): read here are state.json, baselines/cycle-<n>.json, sweep.json, _round/tasks/*.json. Largest
#   measured on the dev host 2026-11-25: 25,581 B (cycle_autopilot/sweep.json; 272 files) -> cap >= 10x and >= 1 MiB, with
#   room for the sweep cursor, which grows with the task count.
JSON_READ_CAP = 4 * 1024 * 1024


def read_json_file(path):
    """JSON 객체 1건 읽기. 부재·손상은 None(호출자가 fail-closed 판정)."""
    try:
        # SAFEIO: a regular file only, at most JSON_READ_CAP bytes (a refusal is an OSError -> None, as before).
        #   A linked folder under its root (_safeio_owned_root) is refused too.
        d = json.loads(javis_safe_io.read_regular(path, JSON_READ_CAP, owned_dir=_safeio_owned_root(path)).decode("utf-8"))
    except (OSError, ValueError):
        return None
    return d if isinstance(d, dict) else None


def ledger_append(rtype, actor, fields, timeout=15):
    """[v2.1 ⑤] STATE_LEDGER(javis_state_ledger.py) 보조 기록. 실패해도 예외 없음.

    사이클의 진실원은 CYCLE_LOG 다. STATE_LEDGER 는 SessionStart 주입면(요약 표면)이라
    실패가 사이클 판정에 영향을 주면 안 된다 — 그래서 best-effort 다.
    """
    here = os.path.dirname(os.path.abspath(__file__))
    for cand in (os.path.join(here, "javis_state_ledger.py"),
                 os.path.join(pack_dir(), "bin", "javis_state_ledger.py")):
        if os.path.exists(cand):
            cmd = [sys.executable, cand, "append", "--type", rtype, "--actor", actor]
            for k in sorted((fields or {}).keys()):
                cmd += ["--field", "%s=%s" % (k, fields[k])]
            rc, _o, e = run(cmd, timeout=timeout)
            return rc == 0, ("" if rc == 0 else "rc=%d %s" % (rc, e.strip()[:120]))
    return False, "javis_state_ledger.py 부재"


def log_append(record, path=None, owned_dir=None):
    """CYCLE_LOG 1줄 append — O_APPEND + **단일 write**(인터리빙 0 · POSIX) · javis_safe_io.append_owned.

    레코드 키는 LOG_KEYS 고정. LOG_MAX_BYTES 초과 시 detail 만 축약해 라인 무결을 지킨다.
    SAFEIO FIX1: path is appended under owned_dir (default CYCLE_LOG_ROOT = the project dir); a path outside it is refused.
    """
    path = path or CYCLE_LOG
    rec = {}
    for k in LOG_KEYS:
        rec[k] = record.get(k)
    if rec.get("ts") is None:
        rec["ts"] = time.time()
    line = json.dumps(rec, ensure_ascii=False, sort_keys=True)
    data = (line + "\n").encode("utf-8")
    if len(data) > LOG_MAX_BYTES:
        keep = json.dumps(rec.get("detail"), ensure_ascii=False, sort_keys=True)
        rec["detail"] = {"truncated": True, "head": keep[:800]}
        data = (json.dumps(rec, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8")
        if len(data) > LOG_MAX_BYTES:
            rec["detail"] = {"truncated": True}
            data = (json.dumps(rec, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8")
    d = os.path.dirname(path)
    if d and not os.path.isdir(d):
        os.makedirs(d, exist_ok=True)
    # SAFEIO (integration-0.15.2): a link, hard link, FIFO or foreign-owned file at the name is refused (Refused is an OSError,
    #   raised to the caller as an os.open error was). The old flock is gone with the raw open: O_APPEND + one write keeps each
    #   line whole on POSIX. FIX1: appended under the stable root (codex M1 - never the log's own folder), every folder below
    #   it walked no-follow; mode 0o644 filtered by the umask, as the old os.open made it.
    try:
        javis_safe_io.append_owned(path, data, owned_dir or CYCLE_LOG_ROOT, mode=0o644)
    except OSError as e:
        # RULING-SAFEIO-S3 B: ONLY a platform the helper calls unsupported (Windows: no dir_fd) keeps the accepted tip's
        #   write, said once per process; every refusal on a supported platform (link, FIFO, hard link, linked folder) is
        #   raised as it is - never a raw retry.
        if not javis_safe_io.is_platform_unsupported(e):
            raise
        javis_safe_io.warn_unsupported_once("cycle log / card")
        _legacy_log_append(path, data)


def _legacy_log_append(path, data):
    """RULING-SAFEIO-S3 B: the accepted tip's (f5927b18) CYCLE_LOG write, verbatim - O_APPEND + flock + one os.write. Called
    ONLY by log_append when javis_safe_io reports the platform unsupported (Windows); no link / FIFO guard here."""
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o644)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        os.write(fd, data)
    finally:
        try:
            fcntl.flock(fd, fcntl.LOCK_UN)
        finally:
            os.close(fd)


def read_ledger(path=None, owned_dir=None):
    """(records, bad_lines). bad_lines>0 = 원장 손상 → 호출자가 fail-closed 판정.

    SAFEIO HOTPATH site 3: read under owned_dir (default CYCLE_LOG_ROOT, where log_append writes it) through javis_safe_io;
    a refused file (FIFO, link, linked _round, over LEDGER_READ_CAP) is unreadable = -1, fail-closed as before.
    """
    path = path or CYCLE_LOG
    records, bad = [], 0
    try:
        with _safeio_text(path, owned_dir or CYCLE_LOG_ROOT, "cycle log", LEDGER_READ_CAP) as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    r = json.loads(line)
                except ValueError:
                    bad += 1
                    continue
                if isinstance(r, dict):
                    records.append(r)
                else:
                    bad += 1
    except FileNotFoundError:
        return [], 0
    except OSError:
        return [], -1  # 읽기 불가 = 판정 불능
    return records, bad


def push_line(target_role, text, runner=run):
    """cys send + send-key Return 1세트. no_send() 이면 봉인(주입 0)."""
    if no_send():
        return False, "no_send"
    rc, _o, e = runner([CYS, "send", "--to", target_role, text])
    if rc != 0:
        return False, "send rc=%d %s" % (rc, e.strip()[:120])
    rc2, _o2, e2 = runner([CYS, "send-key", "--to", target_role, "Return"])
    if rc2 != 0:
        return False, "send-key rc=%d %s" % (rc2, e2.strip()[:120])
    return True, ""


def escalate(text, runner=run):
    """master 로 1줄 escalation push. 실패해도 원장 기록이 진실원이라 예외를 올리지 않는다."""
    ok, why = push_line("master", text, runner=runner)
    return ok, why
# ═══════════════════════ CONTRACT BLOCK v1 END ═══════════════════════


# ★WP-D: clear 송신 0건 보류는 사이클을 종결하되 레인의 자동 재시도를 잠그지 않는다.
#   검증자와 공유하는 v1 계약은 보존하고 autopilot 전용 전이만 확장한다.
HELD_PHASE = "held_noop"
HELD_RCS = (84, 85)
# 자동 경로는 84/85 를 held_noop 으로 종결하고 held_cooldown_secs 뒤 자동 재시도 · 구조적(구 데몬) 보류만 HELD_RETRY_MAX 상한.
# ★러스트 src/bin/cys.rs 의 EXIT_CYCLE_TARGET_BUSY/EXIT_CYCLE_HUMAN_DRAFT 와 같은 값이어야
#   한다 — clear 송신 0건 코드만. 86은 clear 가 이미 나갔으므로 반드시 사후검증한다.
PHASES = PHASES + (HELD_PHASE,)
TERMINAL_PHASES = TERMINAL_PHASES + (HELD_PHASE,)
PHASE_NEXT = dict(PHASE_NEXT, executor_exited=PHASE_NEXT["executor_exited"] + (HELD_PHASE,))
PHASE_NEXT[HELD_PHASE] = ()
# ★(0.14.42 · clear 가드 v3) cycle-agent rc 87 = 단일 비행 건너뜀(0단계 · 저장 지시·clear·quiescing 송신 0건) — 넘긴 --fire 통보 뒤
#   그 좌석의 사이클이 이미 끝났다(stale). 실패가 아니다: held_noop 으로 종결하되 통지·재집행 재촉을 하지 않는다(그 통보는 이미
#   처리됐다 — 새 통보가 오면 게이트 3 이 다시 연다).
#   ★러스트 src/bin/cys.rs 의 EXIT_CYCLE_SKIPPED 와 같은 값이어야 한다(cargo 검체가 파싱 대조).
SKIPPED_RC = 87
# ★(0.14.42 · RR1-ROLE-3) cycle-agent rc 88 = 다른 집행자(CSO·master)의 사이클이 진행 중(0단계 · 송신 0건) — 이미 처리됨이 **아니다**.
#   cycle-agent 는 --fire 가 있으면 단일 전체 시한(570초)이 남기는 만큼(기본 --timeout 120 에서 최대 30초 · 수정 4회차 RV3L-1)
#   점유자 종료를 기다렸다 다시 묻고(그 사이클이 clear 전에 실패했으면 진행 · 끝났으면 87), 그래도 진행 중일 때만 88 이다 — 1콜 최악
#   570초(LEASE_TTL 900 안 · 산 실행은 인계되지 않는다). held_noop(skipped)으로 종결한다: 그 통보가 아직 미해결(게이트 3 — phase awaiting)이면 보류 쿨다운 뒤 같은
#   fire_id 로 다시 집행한다(보류 종결은 '집행됨'이 아니다) · 끝났으면 게이트 3 이 닫혀 있다.
#   ★러스트 src/bin/cys.rs 의 EXIT_CYCLE_BUSY 와 같은 값이어야 한다(cargo 검체가 파싱 대조).
BUSY_RC = 88


# ── ★T-0147-2 층1 I3 — escalation 발행 경로를 javis_wakeup 큐로 수렴 ─────────────────
#
# 설계 정본: `_round/T-0147-2-DESIGN-wakeup-demotion.md` §2 층1(I3) · §8(R2-C2 수용).
# 종전 `escalate` 는 `cys send` + `send-key Return` 으로 master stdin 을 **직접** 두드리는
# 두 번째 발행자였다. 그 경로는 큐의 코얼레싱·멱등·zombie 가드·digest 를 전부 우회하므로
# 게이트 push 와 무관하게 홍수를 재생산한다. 설계의 불변식은 "trigger-namespace별 단일
# 발행자" — pack 측 wakeup 은 **레인당 javis_wakeup 큐 하나**로만 나간다. 여기서 수렴시킨다.
#
# ⚠이 재정의가 CONTRACT BLOCK v1 **밖**에 있는 것은 의도다(회피가 아니라 범위 준수):
#   그 블록은 `javis_cycle_verifier.py` 와 **바이트 동일**해야 하고 양쪽 self-test 의
#   contract-parity 검사가 그것을 박제한다. 설계 층1 표가 지목한 주입자는 autopilot 의 I3
#   하나뿐이라, 블록 안을 고치면 범위 밖 파일(verifier)까지 같은 변경에 끌려들어간다.
#   그래서 블록은 원형 그대로 두고 **모듈 수준에서 심볼만 덮어쓴다** — autopilot 안의 모든
#   escalate 호출부(:879·:1244·:1413)는 아래 정의를 본다. verifier 도 같은 수렴을 받게 될
#   때는 블록 자체를 옮기는 것이 옳고, 그때 두 파일을 함께 갱신하면 parity 가 유지된다.
#   (`push_line` 은 건드리지 않는다 — 선통보 주입 :1169 가 그대로 쓴다.)

WAKEUP_SCRIPT_BASENAME = "javis_wakeup.py"
ESCALATION_TASK_DEFAULT = "autopilot-escalation"


def wakeup_script():
    """javis_wakeup.py 경로 — 형제 파일 우선(레포·배포 팩 양쪽에서 성립), 없으면 팩 bin."""
    sib = os.path.join(os.path.dirname(os.path.abspath(__file__)), WAKEUP_SCRIPT_BASENAME)
    return sib if os.path.exists(sib) else os.path.join(pack_dir(), "bin", WAKEUP_SCRIPT_BASENAME)


def wakeup_env():
    """큐 루트를 **명시 고정**해서 javis_wakeup 을 스폰한다(cwd 의존 제거).

    javis_wakeup 의 큐 루트는 `JAVIS_ROOT or os.getcwd()` 다. autopilot 은 schedule/launchd 가
    스폰하므로 cwd 가 `/` 인 채로 도는 일이 실제로 있었고(cwd=/ 오염 사고 계열), 그러면 큐가
    엉뚱한 곳에 생겨 escalation 이 **조용히** 사라진다. env 를 넘기는 기법 자체는
    `javis_report_gate.Runner.wk_env` 와 같은 관례다.

    값의 우선순위: 이미 배선된 `JAVIS_ROOT`(레인 배선이 이긴다) → `PROJECT`(이 스크립트가
    cycle 원장을 쓰는 그 루트 · 상단 `CYCLE_LOG` 와 동일 관례).
    ⚠레인 정합 주의: 게이트는 자기 레인 state dir(`CYS_REPORT_GATE_DIR`)를 큐 루트로 쓴다.
      루트가 갈리면 master 는 '게이트 digest 1건 + autopilot digest 1건'을 받는다(종전 N건
      대비 급감이지만 완전한 1건은 아니다). 설계 불변식은 **trigger-namespace 비중첩**
      (`gate-*` vs `autopilot-*`)이라 정합성 자체는 성립한다. 한 큐로 완전히 합치려면 레인
      배선에서 `JAVIS_ROOT` 를 게이트 state dir 로 맞춰 주면 이 함수가 그대로 따른다.
    """
    return dict(os.environ, JAVIS_ROOT=(os.environ.get("JAVIS_ROOT") or PROJECT))


def run_wakeup(cmd, timeout=RUN_TIMEOUT, stdin_text=None):
    """`run` 과 동형이되 큐 루트(JAVIS_ROOT)를 고정해 스폰하는 러너.

    `run` 의 시그니처에는 env 자리가 없고(계약 블록 = 변경 금지), 프로세스 env 를 일시
    변조하면 kill-switch 폴링 스레드의 스폰과 경쟁한다. 그래서 **전용 러너**를 따로 둔다 —
    주입 가능성(runner=…)은 그대로다.
    """
    try:
        p = subprocess.run(cmd, capture_output=True, text=True,
                           timeout=timeout, input=stdin_text, env=wakeup_env(),
                           **_CAPTURE_SPAWN_KW)
        return p.returncode, p.stdout or "", p.stderr or ""
    except Exception as e:  # noqa: BLE001 — 러너는 절대 예외를 올리지 않는다
        return 127, "", "runner error: %s" % e


def escalate(text, runner=run_wakeup, task_key=None):
    """master 로 1줄 escalation — **javis_wakeup 큐 경유**(설계 층1 I3).

    반환 계약 `(ok, why)` 와 "실패해도 예외를 올리지 않는다"는 종전 그대로다(원장 = 진실원,
    escalation 은 그 원장의 부수 통지다).

    `task_key` = escalation 의 **종류** 식별자. 큐의 병합 단위가 (target, task_key) 라 이 값이
    없으면 성격이 다른 사건들이 한 덩어리로 접힌다. 호출부가 자기 사건을 명시한다(미지정 시
    `autopilot-escalation`).

    멱등키 = `task_key` + 본문 sha1 접미. task_key 만 쓰면 **다른 사건**(다른 cycle_id·다른
    사유)까지 통째로 억제되고, 본문 전체를 키로 쓰면 같은 사건의 반복도 매번 새 키가 되어
    억제가 무동작한다. 본문 해시가 그 사이의 유일한 안정점이다(같은 문구=같은 사건).

    ok 판정:
      enqueue 실패              → (False, "enqueue rc=..")   큐에 들어가지도 못했다
      enqueue 성공 · drain 실패 → (True,  "queued(배달 보류)") 큐에 남아 다음 drain 이 배달한다
                                  (수신자 파킹은 escalation **자체**의 실패가 아니다)
    """
    if no_send():
        return False, "no_send"
    key = task_key or ESCALATION_TASK_DEFAULT
    idem = "%s-%s" % (key, hashlib.sha1(text.encode("utf-8")).hexdigest()[:12])
    script = wakeup_script()
    rc, _o, err = runner([sys.executable, script, "enqueue", "--to", "master",
                          "--task", key, "--reason", text,
                          "--severity", "critical", "--idempotency-key", idem])
    if rc != 0:
        return False, "enqueue rc=%d %s" % (rc, (err or "").strip()[:120])
    rc2, _o2, err2 = runner([sys.executable, script, "drain", "--deliver", "--target", "master"])
    if rc2 == 5:
        # javis_wakeup EXIT_EMPTY — 그 사이 다른 drain(게이트 주기)이 가져갔거나 멱등 억제로
        # 새 pending 이 없었다. 둘 다 "이미 전달됐다"는 뜻이라 성공이다.
        return True, ""
    if rc2 != 0:
        return True, "queued(배달 보류) drain rc=%d %s" % (rc2, (err2 or "").strip()[:120])
    return True, ""


# ── 모드·역할 노브 ────────────────────────────────────────────────────
MODE_SHADOW, MODE_LIVE = "shadow", "live"
IDLE_MIN = {"master": 180.0}      # 그 외 역할 = 60s
IDLE_MIN_DEFAULT = 60.0
OWNER_ACTIVE_WINDOW = 600.0       # $PACK/round/OWNER_ACTIVE mtime 10분
COOLDOWN_SECS = 1200.0            # cleared_verified 후 20분
HELD_RETRY_COOLDOWN_SECS = 300.0   # 비파괴 보류 후 재시도 최소 간격
HELD_RETRY_MAX = 3      # 구조적 보류(구 데몬) 하드 상한 — 게이트5 차단 · 사람 개입 시점
HELD_NOTIFY_EVERY = 3   # 비구조 보류 digest 통지 주기(연속 1회째 + 이후 배수) — 큐 남발 방지 노브
QUIET_UNREPORTED_DIAG = "quiet_secs_unreported"
GATE_MODAL_DIAG = "gate_or_modal_foreground"
GUARD_RETRY_EXHAUSTED_DIAG = "guard_retry_exhausted"
# ★러스트 src/bin/cys.rs cycle_quiet_timeout_diagnostic 의 rc84 문면
#   [diag=quiet_secs_unreported] 와 같은 토큰 — cargo 검체가 QUIET_UNREPORTED_DIAG 리터럴을 파싱한다.
# GATE_MODAL_DIAG 는 러스트 CYCLE_GATE_MODAL_DIAG 와 같은 값 · 구조적 토큰과 달라야 한다.
# 관문은 사람이 통과하면 사라지는 일시 상태라 무제한 재시도가 옳다.
KEYS_SENT_MARKERS = ("C-u 1건은 선행 송신됨", "[cycle 5/7] 입력 버퍼 정리 + '")
# ★러스트 src/bin/cys.rs 의 rc85 거부 문면·5단계 문면 중 clear_cmd 에 의존하지 않는 부분 —
#   어댑터 clear_cmd('/clear'·'/new'…)가 무엇이든 C-u 선행 송신을 읽는다.
#   cargo 검체 d16_keys_sent_markers_are_clear_cmd_agnostic 가 위 줄의 리터럴을 파싱해 대조한다.
RESIDUAL_WINDOW_RE = re.compile(r"residual_window=(\d+\.\d+)s")
SETTLE_SECS = 75.0                # 자식 종료 후 안정화 대기
# ★[결재 7ⓑ] 러스트 src/bin/cys.rs 의 CLEAR_VERIFY_SECS(cycle-agent clear 실효 관측 창)와 같은 값이어야
#   한다 — 같은 증거(session_file 교체)를 같은 창에서 본다. 바꾸면 양쪽을 함께 바꿔라. 불일치는
#   cargo 검체 t2_clear_verify_window_matches_autopilot_settle 가 잡는다(이 줄의 리터럴을 파싱한다).
# [v2.1 ④] in-flight kill-switch 폴링 — 설계 v2 의 2~5s 를 **1s 로 격상**한다.
# handshake~clear 구간만 격상해도 되지만, 외곽에서 stage 경계를 결정론으로 관측할 방법이 없어
# (자식 stderr 문구 파싱 = 화면 오라클) 자식 수명 **전 구간**을 1s 로 돌린다(엄격측).
# ★잔여 창(정직 표기): allow→clear 는 사전 턴 확인 대기 포함 최대 CYCLE_AGENT_TIMEOUT 이다.
#   1s 폴링은 그 창을 줄일 뿐 없애지 못한다 — 원장 detail.residual_window_secs(자식 실측 파싱 · 미보고면 null) + residual_window_note 로 매 사이클 명기한다.
KILL_POLL_SECS = 1.0
RESIDUAL_WINDOW_NOTE = ("allow→clear 구간(사전 턴 확인 대기 포함 최대 CYCLE_AGENT_TIMEOUT=%ds)은 "
                        "kill-switch 회수 불가 — 1s 폴링이 줄일 뿐(수용된 안전 한계 · 설계 v2.1 C1)"
                        % CYCLE_AGENT_TIMEOUT)
RESET_COOLDOWN_SECS = 180.0       # 운영자 reset 후 재발화 최소 간격(무한 재시도 연타 방지)
# [C2-④] bootstrap-verifier 백오프 — 워처 즉사 반복 병리에서 pane 무한 누적 차단.
BOOTSTRAP_BACKOFF_WINDOW = 3600.0  # 시도 계수 창(60분)
BOOTSTRAP_BACKOFF_MAX = 3          # 창 내 시도 상한 — 도달 시 자동(--ensure) 기동 skip + escalate
LEASE_TTL = 900.0                 # lease 갱신 없음 + pid 사망 = 인계 대상
OBSERVE_WINDOW = 180.0            # audit 오탐 oracle 의 사후 관측 창
SWEEP_STATE = os.path.join(STATE_DIR, "sweep.json")   # [v2.1 ⑤] 틱 스윕 커서
SWEEP_MAX_EMIT = 20               # 1틱당 보충 기록 상한(폭주 차단)

PRENOTICE_TEXT = ("[CYCLE-PRE] 사이클 예정. **[CYCLE] 지시가 도착하면 그때** "
                  "대상 파일을 내용이 최신이어도 물리적으로 재기록하라")
RESUME_BASE = ("[RESUME] 컨텍스트 순환 완료. _round/SESSION_STATE.md와 자기 TODO를 읽고 "
               "직전 작업을 이어가라.")
# [결재 7ⓒ] 재개 포인터는 하드코딩 경로가 아니라 **lease 에 실제로 해소된 복구 파일**을 싣는다.
#   RESUME_BASE 는 파일 목록이 없을 때(구 호출자 호환)만 쓰는 폴백 문면이다.
RESUME_FMT = "[RESUME] 컨텍스트 순환 완료. %s 를 읽고 직전 작업을 이어가라."


def held_cooldown_secs(streak):
    """연속 비파괴 보류의 지수 쿨다운(순수) — 성공 쿨다운에서 포화한다."""
    # min(HELD_RETRY_COOLDOWN_SECS * 2 ** max(streak - 1, 0), COOLDOWN_SECS)
    # 과 동치. 포화 시 계산을 끝내 장기 보류에서도 거대 지수의 float overflow 를 막는다.
    cooldown = HELD_RETRY_COOLDOWN_SECS
    remaining = max(streak - 1, 0)
    while remaining > 0 and cooldown < COOLDOWN_SECS:
        cooldown *= 2
        remaining -= 1
    return min(cooldown, COOLDOWN_SECS)


def held_notify_due(streak):
    """비구조 보류 digest 통지 시점(순수) — 연속 1회째와 HELD_NOTIFY_EVERY 배수."""
    return streak == 1 or (streak > 0 and streak % HELD_NOTIFY_EVERY == 0)


def held_classify(rc, tail):
    """held 종료의 구조적 원인·생존 근거·키 송신을 분리한다(순수)."""
    structural = rc == 84 and "[diag=%s]" % QUIET_UNREPORTED_DIAG in (tail or "")
    alive_evidence = None
    keys_sent = "0건"
    if rc == 84 and not structural:
        if "[diag=%s]" % GATE_MODAL_DIAG in (tail or ""):
            alive_evidence = "rc84: 관문·모달 전경으로 보류(사람이 1회 통과해야 한다)"
        elif "[diag=%s]" % GUARD_RETRY_EXHAUSTED_DIAG in (tail or ""):
            alive_evidence = "rc84: 유휴 관측 뒤 쓰기 전 가드 3회 거부(clear 송신 0건; 지속 바쁨·현재 생존 근거 아님)"
        else:
            alive_evidence = "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)"
    elif rc == 85:
        alive_evidence = "rc85: 사람 초안·입력 감지"
        if any(marker in (tail or "") for marker in KEYS_SENT_MARKERS):
            keys_sent = "C-u 1건(타이핑 가드 거부 경로)"
    return {"structural": structural, "alive_evidence": alive_evidence, "keys_sent": keys_sent}


def parse_residual_window(text):
    """자식이 보고한 마지막 allow→clear 실측 초(float), 미보고면 None."""
    value = None
    for match in RESIDUAL_WINDOW_RE.finditer(text or ""):
        value = float(match.group(1))
    return value


def ctx_threshold(role, packdir=None):
    """역할 노브 context_clear_pct — $PACK/overrides/<base>.json (Rust overrides.rs:51-59 실측 대응).

    base 매핑: master / worker* / cso* / reviewer* / 그 외=worker. 범위 40-80 밖·손상은 60 폴백.
    """
    env = os.environ.get("CYS_AUTOPILOT_CTX_PCT", "").strip()
    if env.isdigit():
        return int(env)
    base = "worker"
    if role == "master":
        base = "master"
    elif role.startswith("worker"):
        base = "worker"
    elif role.startswith("cso"):
        base = "cso"
    elif role.startswith("reviewer"):
        base = "reviewer"
    root = packdir or pack_dir()
    p = os.path.join(root, "overrides", "%s.json" % base)
    try:
        # SAFEIO HOTPATH site 4 (completion-guard hook path): under the pack root - a FIFO, a link or a linked overrides/
        #   reads as absent (60).
        with _safeio_text(p, root, "ctx override", JSON_READ_CAP) as f:
            v = json.load(f).get("params", {}).get("context_clear_pct")
        if isinstance(v, int) and 40 <= v <= 80:
            return v
    except (OSError, ValueError, AttributeError):
        pass
    return 60


def _knob_file(name, state_dir=None):
    """STATE_DIR 노브 파일 첫 줄(strip) — 부재·빈 값=None (fail-safe 입력층).

    [b] BOM 내성: 기본 인코딩은 utf-8-sig(평문 utf-8 동작 불변 + UTF-8 BOM 흡수).
    Windows PowerShell 의 `>`·`Set-Content` 기본 인코딩이 UTF-16(LE·BOM)이라, 운영자가
    GUIDE 대로 live 승격 파일을 만들어도 utf-8 로 안 읽혀 **조용히 shadow 로 접히는** 함정이
    있었다 — utf-16 재시도(BOM 감지 codec)로 봉합한다(GUIDE §3-5 의 `-Encoding ascii` 권고와
    이중 방어). 그래도 실패면 LOUD 1줄 + None(기본값 = shadow — fail-safe 방향은 유지).
    """
    sd = state_dir or STATE_DIR
    p = os.path.join(sd, name)
    try:
        # SAFEIO HOTPATH sites 5/6 (every tick): both opens under the state root - a FIFO or a link reads as absent (None).
        with _safeio_text(p, sd, "knob file", POINTER_READ_CAP, encoding="utf-8-sig") as f:
            v = f.readline().strip()
        return v or None
    except UnicodeDecodeError:
        try:
            with _safeio_text(p, sd, "knob file", POINTER_READ_CAP, encoding="utf-16") as f:
                v = f.readline().strip()
            return v or None
        except (OSError, UnicodeDecodeError, ValueError):
            print("⚠ [cycle-autopilot] 노브 파일 %s 디코드 불가(utf-8/utf-16 모두 실패) — "
                  "무시하고 기본값(shadow 방향)으로 접는다" % p, file=sys.stderr)
            return None
    except (OSError, ValueError):
        return None


def mode(state_dir=None):
    """실행 모드 shadow|live — env 우선 → STATE_DIR/mode 파일(한 줄) → 부재·손상=shadow.

    ★live 승격이 **파일 채널**인 이유(크리틱 B3 — builtin 잡 무언 회귀 차단):
      틱 잡은 schedule.rs builtin_jobs 의 `_builtin` 마커 잡이다. 잡 command 문자열의
      env 접두(CYS_AUTOPILOT_MODE=live …)로 승격하면, BUILTIN_JOBS_VERSION 범프 때
      apply_builtin_jobs(schedule.rs:186-236 계약)가 그 잡을 **코드 정의로 통째 교체**해
      live 가 shadow 로 **무언 회귀**한다. STATE_DIR/mode 파일은 잡 문자열과 독립이라
      버전 범프에 살아남는다. 승격 = `echo live > STATE_DIR/mode` · 강등 = 파일 삭제.
      env 는 여전히 우선한다(테스트·수동 오버라이드 경로 보존).
    부재·손상 = shadow (오판이 나도 무발화 쪽으로 접히는 fail-safe).
    """
    m = os.environ.get("CYS_AUTOPILOT_MODE", "").strip().lower()
    if not m:
        m = (_knob_file("mode", state_dir) or "").lower()
    return m if m in (MODE_SHADOW, MODE_LIVE) else MODE_SHADOW


def roles(state_dir=None):
    """대상 역할 — env 우선 → STATE_DIR/roles 파일(한 줄·콤마 구분) → 부재·손상=worker.

    mode() 와 동일 패턴(크리틱 B3 — 잡 문자열 밖의 노브 채널). 전량 공백·손상은
    ["worker"] 로 접는다(빈 대상 목록 = 틱 무동작 침묵을 기본값으로 치유).
    """
    raw = os.environ.get("CYS_AUTOPILOT_ROLES", "").strip()
    if not raw:
        raw = _knob_file("roles", state_dir) or "worker"
    return [r.strip() for r in raw.split(",") if r.strip()] or ["worker"]


def idle_min(role):
    return IDLE_MIN.get(role, IDLE_MIN_DEFAULT)


# ── 저장/복구 파일 세트 — [R2-A] **대상 surface 기준** 파생 ───────────
#
# ★codex R2 BLOCK 의 정확한 처방: role 문자열 + 실행 프로세스의 전역 PROJECT 로 정하면
#   master 가 실제로 쓰는 정본과 갈린다. 실측(2026-07-29): master surface:198 의 cwd 는
#   홈($HOME)이라 정본이 $HOME/_round/SESSION_STATE.md 인데,
#   스케줄 잡은 CYS_PROJECT_ROOT=<프로젝트 절대경로> 를 주입한다.
#   그대로면 stage2 가 영영 통과하지 못한다(fail-closed 이라 손실은 없지만 S2 불능).
def role_todo_file(role, packdir=None):
    """$PACK/round/<ROLE>_TODO.md — 그 역할 **단독 소유** 파일."""
    pd = packdir or pack_dir()
    return os.path.join(pd, "round", "%s_TODO.md" % role.upper().replace("-", "_"))


def node_round_dir(cwd, home=None, cys_root=None):
    """대상 노드의 `_round` 정본 디렉터리(순수) — `hooks/save-state.sh:24-32` **동형**.

    ① cwd 상향탐색: `_round` 를 가진 첫 디렉터리 (`/` 는 검사하지 않는다 — 원본과 동일)
    ② 폴백: `$CYS_ROOT`(미설정 시 `$HOME`)`/_round/ACTIVE_PROJECT` 첫 줄이 가리키는 프로젝트
    ③ 없으면 None
    반환 (round_dir|None, how) — how ∈ {"cwd-ascend","active-project","none"}
    """
    if cwd and os.path.isabs(cwd):
        d, prev = cwd, None
        while d and d != "/" and d != prev:
            if os.path.isdir(os.path.join(d, "_round")):
                return os.path.join(d, "_round"), "cwd-ascend"
            prev, d = d, os.path.dirname(d)
    root = cys_root or os.environ.get("CYS_ROOT", "").strip() or (
        home or os.path.expanduser("~"))
    try:
        # SAFEIO HOTPATH site 7 (tick): under that root - a FIFO, a link or a linked _round reads as absent; a pointer that is
        #   not UTF-8 reads as absent too instead of raising ValueError out of the tick.
        with _safeio_text(os.path.join(root, "_round", "ACTIVE_PROJECT"), root, "ACTIVE_PROJECT", POINTER_READ_CAP) as f:
            ap = f.readline().strip()
        if ap and os.path.isdir(os.path.join(ap, "_round")):
            return os.path.join(ap, "_round"), "active-project"
    except (OSError, ValueError):
        pass
    return None, "none"


def parse_cys_list(text):
    """`cys list` 텍스트 파싱(순수) — status --json 에 cwd 가 없을 때의 폴백.

    실측 형식(탭 구분): `surface:198\\trole=master\\tpid=92636\\texited=false\\t<title>\\t<cwd>`
    """
    out = {}
    for line in (text or "").splitlines():
        parts = [p for p in line.rstrip("\n").split("\t")]
        if len(parts) < 6 or not parts[0].startswith("surface:"):
            continue
        try:
            sid = int(parts[0].split(":", 1)[1])
        except ValueError:
            continue
        cwd = parts[-1].strip()
        role = parts[1][5:].strip() if parts[1].startswith("role=") else None
        out[sid] = {"role": role, "cwd": cwd}
    return out


def surface_cwd(row, runner=run):
    """대상 surface 의 실제 작업 디렉터리 — (cwd|None, source).

    우선순위: status --json 의 `live_cwd`(프로세스 실시간) → `cwd`(생성 시점) →
    `cys list` 마지막 필드 파싱(스키마 부재 대비 폴백).
    """
    for key in ("live_cwd", "cwd"):
        v = (row or {}).get(key)
        if isinstance(v, str) and v.strip():
            return v.strip(), "status.%s" % key
    sid = (row or {}).get("surface_id")
    if sid is None:
        return None, "none"
    rc, out, _e = runner([CYS, "list"])
    if rc == 0:
        got = parse_cys_list(out).get(sid)
        if got and got.get("cwd"):
            return got["cwd"], "cys-list"
    return None, "none"


def resolve_save_files(role, row, packdir=None, runner=run):
    """[R2-A] 대상 surface 기준 save-file **절대 목록** 파생 — 단일 출처.

    이 함수 결과를 lease 에 **1회** 저장하고, baseline·cycle-agent argv·검증자 매핑·
    사후검증 ⓓ 가 전부 그 lease 목록만 소비한다(재계산 금지 = 갈림 원천 제거).
    반환: {files[], round_dir, how, cwd, cwd_source, fallback(bool)}
    """
    todo = role_todo_file(role, packdir)
    cwd, cwd_src = surface_cwd(row, runner)
    # [결재 7ⓐ·15] 팩 기준 우선 — `<pack>/round` 가 실재하면 그것이 1순위 정본이다.
    #   종전엔 cwd 상향탐색이 1순위라, 복원 정본이 없는 **미끼 `_round`**(예: 홈의 `~/_round` —
    #   save-state.sh 가 `.state_log` 만 쌓는 자리)가 하나라도 있으면 거기서 멈춰 SESSION_STATE
    #   부재 경로를 lease 에 넣었다(에러 0 · 조용한 빈손). role_todo_file() 이 이미 쓰는 같은
    #   `<pack>/round` 를 SESSION_STATE 해소에도 1순위로 써서 두 파일의 출처를 한 곳으로 모은다.
    #   cwd 상향탐색(node_round_dir)은 팩 round/ 가 없을 때의 **폴백**으로 강등.
    pack_round = os.path.join(packdir or pack_dir(), "round")
    if os.path.isdir(pack_round):
        rd, how = pack_round, "pack-round"
    else:
        rd, how = node_round_dir(cwd)
    fallback = rd is None
    if fallback:
        # [R2 유령 lease 수리·안A] 해석 실패 폴백 = 팩 정본(실존 출하 디렉터리) — 유령 경로 금지.
        #   구 폴백 PROJECT/_round 는 PROJECT 최종 폴백이 $HOME 인데 ~/_round 는 자동 생성이
        #   없어 '존재 불가능 경로'를 lease 에 넣었고, ALL-match 검증자(javis_cycle_verifier)가
        #   부재 파일 1건에 V_DENY_AMBIGUOUS → master 전자동 사이클이 OS 무관 매번 deny 됐다.
        rd = os.path.join(packdir or pack_dir(), "round")   # 해석 실패 시에만 — 원장에 fallback 기록
        # [c] 팩 round/ 실존 보증 — 신설·부분 설치 팩엔 round/ 가 없을 수 있고, 그러면 이
        #   폴백 자체가 다시 '존재 불가능 경로'(유령)가 된다(ALL-match 검증자가 부재 파일
        #   1건에 V_DENY_AMBIGUOUS — R2 재발 모양). 생성 대상은 팩 **내부** 디렉터리 하나뿐이라
        #   PROJECT/HOME 결박 부작용이 없다(R2 안A 의 '실존 출하 디렉터리' 취지를 기계로 보증).
        try:
            os.makedirs(rd, exist_ok=True)
        except OSError:
            pass  # 생성 불가면 반유령 핀·fallback 원장 기록이 표면화한다(무음 아님)
        how = "pack-fallback"
    files = ([os.path.join(rd, "SESSION_STATE.md"), todo] if role == "master" else [todo])
    return {"files": files, "round_dir": rd, "how": how, "cwd": cwd,
            "cwd_source": cwd_src, "fallback": fallback}


def resume_text(cycle_id, files=None):
    """재개 문면 — [결재 7ⓒ] `files`(lease 저장 목록)가 있으면 그 **실제 경로**를 싣는다.

    nonce 접미 `(nonce=...)` 형식은 불변(_count_nonce 의 정확 문양 대조가 소비한다).
    """
    head = (RESUME_FMT % " · ".join(files)) if files else RESUME_BASE
    return "%s (nonce=%s)" % (head, nonce_for(cycle_id))


def build_cycle_agent_argv(role, cycle_id, files, fire_id=None):
    """cys cycle-agent argv(순수) — self-test 가 이 함수 결과를 박제한다.

    ★(0.14.42 · clear 가드 v3) `fire_id` 는 게이트 3 이 연 **미해결 발화**의 번호다(`cys status --json` 의 `ctx_guard.fire_id`).
      `--fire` 로 넘기면 데몬이 그 통보 뒤 사이클이 이미 끝났을 때 rc 87 로 건너뛰고, 같은 좌석 사이클이 진행 중이면 끝나기를
      기다렸다 다시 묻는다(그래도 진행 중이면 rc 88) — CSO·master 의 같은 통보 집행과 중복되지 않는다.

    [R2-A] `files` 는 **반드시 lease 에 저장된 목록**을 그대로 넘긴다. 여기서 다시 파생하면
      baseline·argv·검증자·사후검증이 각자 계산해 갈릴 수 있다(단일 출처 원칙).

    ★`--force-no-verify` 는 **절대 금지**다. 저장 검증 없이 clear 하는 유일한 탈출구이고,
      전자동 개시자가 그것을 쥐는 순간 '미저장 clear'가 상시 경로가 된다. 어떤 인자·환경변수·
      실패 경로로도 이 리스트에 추가하지 말 것(self-test: force_no_verify_never_in_argv).
    """
    if not files:
        raise ValueError("save-file 목록이 비었다 — lease 저장 목록을 넘겨라(단일 출처)")
    fire = ["--fire", fire_id] if isinstance(fire_id, str) and fire_id else []
    return [CYS, "cycle-agent",
            "--role", role,
            "--verifier", VERIFIER_ROLE,
            "--timeout", str(CYCLE_AGENT_TIMEOUT),
            "--resume-text", resume_text(cycle_id, files)] + fire + \
        [x for f in files for x in ("--save-file", f)]


# ── 측정(신선도 = 무효화 이벤트 부재) ─────────────────────────────────
def measure(row, role, now_ts, packdir=None):
    """statusline 측정 판정(순수). 반환 dict 의 ok 가 False 면 판정 투입 금지.

    설계 §2: source=="statusline" 만 채택(transcript/rollout/agy-rpc 금지 — D2 200k 전과).
    신선도는 wall-clock TTL 이 아니라 **무효화 부재**다:
      updated_at 이후 session_file 이 더 써졌으면(= assistant 활동) 그 보고는 이미 낡았다.
      유휴 노드의 오래된 statusline 은 유효하다(유휴=컨텍스트 불변).
    """
    u = (row or {}).get("usage") or {}
    out = {"ok": False, "reason": "", "source": u.get("source"),
           "ctx_pct": u.get("ctx_pct"), "ctx_tokens": u.get("ctx_tokens"),
           "session_file": u.get("session_file"), "updated_at": u.get("updated_at"),
           "threshold": ctx_threshold(role, packdir)}
    if not u:
        out["reason"] = "usage 부재"
        return out
    if u.get("source") != "statusline":
        out["reason"] = "source=%r (statusline 아님 — 판정 금지)" % u.get("source")
        return out
    sf, upd = u.get("session_file"), u.get("updated_at")
    if not sf or not isinstance(upd, (int, float)):
        out["reason"] = "session_file/updated_at 부재"
        return out
    mt = mtime_of(sf)
    if mt is None:
        out["reason"] = "session_file 접근 불가: %s" % sf
        return out
    out["session_mtime"] = mt
    if mt > upd + STAGE2_WINDOW:
        out["reason"] = ("무효화 — 보고(%.0f) 이후 세션파일이 %.0fs 더 써짐(assistant 활동)"
                         % (upd, mt - upd))
        return out
    pct = u.get("ctx_pct")
    if not isinstance(pct, (int, float)):
        out["reason"] = "ctx_pct 부재"
        return out
    out["ok"] = True
    out["over_threshold"] = pct >= out["threshold"]
    return out


# ── 게이트 6종 (순수 판정표) ──────────────────────────────────────────
def evaluate_gates(role, ctx, now_ts):
    """개시 안전 게이트 ALL-pass 판정(순수·부수효과 0).

    ctx 키:
      killed(bool), kill_reason(str), row(dict|None), measure(dict),
      owner_active_mtime(float|None), heartbeat_mtime(float|None),
      cycle_agent_procs(int), ledger(dict: last_terminal_phase/last_terminal_ts/
                                        cycles/incomplete/corrupt/held_streak/
                                        held_structural_streak), lease_free(bool)
    반환: {"pass":bool, "exit":int, "gates":[{id,name,ok,detail}], "reason":str}
    """
    g = []

    def add(gid, name, ok, detail):
        g.append({"id": gid, "name": name, "ok": bool(ok), "detail": detail})

    # 1. kill-switch (2중 파일 + gate-check)
    add(1, "kill-switch", not ctx.get("killed"),
        ctx.get("kill_reason") or "clear")
    if ctx.get("killed"):
        return {"pass": False, "exit": EXIT_KILL, "gates": g,
                "reason": "kill-switch: %s" % (ctx.get("kill_reason") or "")}

    # 4-a. 원장 무결(짝짓기 fail-closed 의 전제) — 손상·미완결은 EXIT_LEDGER
    led = ctx.get("ledger") or {}
    if led.get("corrupt"):
        add(0, "원장 무결", False, "원장 손상(파싱 불가 라인 존재)")
        return {"pass": False, "exit": EXIT_LEDGER, "gates": g, "reason": "원장 손상"}
    if led.get("incomplete"):
        add(0, "원장 무결", False,
            "직전 사이클 미완결(terminal phase 부재): cycle_id=%s" % led.get("incomplete_cycle"))
        return {"pass": False, "exit": EXIT_LEDGER, "gates": g,
                "reason": "직전 사이클 미완결 — 발화 금지(fail-closed)"}

    # 2. 대상 유휴
    row = ctx.get("row")
    if not row:
        add(2, "대상 유휴", False, "role=%s surface 부재" % role)
    else:
        idle = row.get("idle_secs")
        qd = row.get("queue_depth")
        st = (row.get("status") or {}).get("state") if isinstance(row.get("status"), dict) else None
        need = idle_min(role)
        ok = (isinstance(idle, (int, float)) and idle >= need
              and qd == 0 and st != "working")
        add(2, "대상 유휴", ok,
            "idle=%s(>=%s) queue_depth=%s self_report=%s" % (idle, need, qd, st))

    # 2-b. ★(0.14.42 · clear 가드 v3) 미해결 발화 — 개시 판정은 데몬 clear 가드의 발화 하나다(자체 임계 비교 없음).
    #   `ctx_guard.phase == "awaiting"`(발화 뒤 사이클 표지 전) 이고 원장에 그 `fire_id` 의 집행 기록(비보류 종결)이 없을 때만.
    #   `ctx_guard` 부재(구 데몬)·형식 불명은 실패(fail-closed — 오탐보다 미집행). 자체 임계 비교(over_threshold)는 뺐다 — 가드의
    #   유휴 무발화·잰 수준 성장 조건을 우회해 RR3-R1-1 재주입 고리를 되살린다. 측정 **유효성**(statusline · 무효화 부재)은
    #   남긴다 — 사후검증(post_verify)의 선결 조건이라, 빼면 검증 불능 좌석(rollout·transcript)을 집행해 indeterminate 로 레인을
    #   잠근다(fail-closed · 가드를 우회하지 않는 추가 조건).
    m = ctx.get("measure") or {}
    cg = (row or {}).get("ctx_guard") if isinstance(row, dict) else None
    fid = cg.get("fire_id") if isinstance(cg, dict) else None
    executed = led.get("fires_executed") or ()
    open_fire = (isinstance(cg, dict) and cg.get("phase") == "awaiting"
                 and isinstance(fid, str) and bool(fid) and fid not in executed)
    add(3, "미해결 발화(clear 가드)·측정 유효", open_fire and bool(m.get("ok")),
        "phase=%s fire_id=%s executed=%s · 측정 ok=%s reason=%s ctx_pct=%s"
        % ((cg or {}).get("phase") if isinstance(cg, dict) else "부재(구 데몬 — fail-closed)", fid,
           isinstance(fid, str) and fid in executed, m.get("ok"), m.get("reason"), m.get("ctx_pct")))

    # 3. 오너 존재 신호
    oam = ctx.get("owner_active_mtime")
    owner_idle = oam is None or (now_ts - oam) > OWNER_ACTIVE_WINDOW
    add(4, "오너 부재(OWNER_ACTIVE 10분)", owner_idle,
        "mtime=%s age=%s" % (oam, None if oam is None else round(now_ts - oam, 1)))

    # 4-b. 쿨다운 + 짝짓기
    if led.get("cycles", 0) == 0:
        add(5, "쿨다운·짝짓기", True, "원장 0건 — 부트스트랩 통과")
    else:
        last_phase = led.get("last_terminal_phase")
        last_ts = led.get("last_terminal_ts") or 0.0
        reset_ts = led.get("last_reset_ts") or 0.0
        if last_phase != SUCCESS_PHASE and reset_ts > last_ts:
            elapsed = now_ts - reset_ts
            add(5, "쿨다운·짝짓기", elapsed >= RESET_COOLDOWN_SECS,
                "직전=%s 이나 운영자 reset(%.0fs 전)이 종결보다 최신 — reset 쿨다운 %.0fs 적용"
                % (last_phase, elapsed, RESET_COOLDOWN_SECS))
        elif last_phase == HELD_PHASE:
            streak = led.get("held_streak", 0)
            structural_streak = led.get("held_structural_streak", 0)
            if structural_streak >= HELD_RETRY_MAX:
                add(5, "쿨다운·짝짓기", False,
                    "구조적 보류 %d회 — 데몬이 quiet_secs 를 보고하지 않는다(구 데몬). 데몬 갱신 후 reset"
                    % structural_streak)
                g[-1]["held_limit"] = True   # 원장·report 사유 표식 — 통지는 execute 에서만.
            else:
                elapsed = now_ts - last_ts
                cooldown = held_cooldown_secs(streak)
                add(5, "쿨다운·짝짓기", elapsed >= cooldown,
                    "비파괴 보류 후 %.0fs (필요 %.0fs, 연속 %d회 · 구조 %d회) — reset 불필요"
                    % (elapsed, cooldown, streak, structural_streak))
        elif last_phase != SUCCESS_PHASE:
            add(5, "쿨다운·짝짓기", False,
                "직전 사이클 종결=%s (%s 아님 → 발화 금지)" % (last_phase, SUCCESS_PHASE))
        else:
            elapsed = now_ts - last_ts
            add(5, "쿨다운·짝짓기", elapsed >= COOLDOWN_SECS,
                "verified 후 %.0fs (필요 %.0fs)" % (elapsed, COOLDOWN_SECS))

    # 5. single-flight
    procs = ctx.get("cycle_agent_procs", 0)
    add(6, "single-flight", ctx.get("lease_free", False) and procs == 0,
        "lease_free=%s procs(cycle-agent)=%d" % (ctx.get("lease_free"), procs))

    # 6. 검증자 워처 생존
    hb = ctx.get("heartbeat_mtime")
    hb_ok = hb is not None and (now_ts - hb) <= HEARTBEAT_MAX_AGE
    add(7, "검증자 heartbeat", hb_ok,
        "mtime=%s age=%s (<= %.0fs)" % (hb, None if hb is None else round(now_ts - hb, 1),
                                        HEARTBEAT_MAX_AGE))

    failed = [x for x in g if not x["ok"]]
    if failed:
        return {"pass": False, "exit": EXIT_GATE, "gates": g,
                "reason": "; ".join("%s: %s" % (x["name"], x["detail"]) for x in failed)}
    return {"pass": True, "exit": EXIT_OK, "gates": g, "reason": "all gates pass"}


# ── phase 전이 ────────────────────────────────────────────────────────
def phase_transition_ok(cur, nxt):
    """상태기계 전이 합법성(순수). cur=None 은 armed 로만 진입 가능."""
    if cur is None:
        return nxt == "armed"
    if cur not in PHASE_NEXT:
        return False
    return nxt in PHASE_NEXT[cur]


# ── state.json (lease) ────────────────────────────────────────────────
def _ensure_state_dir():
    os.makedirs(STATE_DIR, exist_ok=True)


class _StateLock(object):
    """state.json 읽기-수정-쓰기 직렬화 — lease 획득의 상호배제(O_EXCL 대체·인계 가능)."""

    def __init__(self):
        self.fd = None

    def __enter__(self):
        _ensure_state_dir()
        self.fd = os.open(STATE_JSON + ".lock", os.O_RDWR | os.O_CREAT, 0o644)
        fcntl.flock(self.fd, fcntl.LOCK_EX)
        return self

    def __exit__(self, *a):
        try:
            fcntl.flock(self.fd, fcntl.LOCK_UN)
        finally:
            os.close(self.fd)
        return False


class StateUnreadable(Exception):
    """SAFEIO HOTPATH FIX1 (codex-2 r1 M1): state.json exists but was refused or could not be opened. NOT absence - it may
    hold a live lease, so no caller may initialise over it. Deliberately not an OSError (no `except OSError` swallows it)."""


def load_state():
    """state.json under the state root (site 8). Missing -> {"version": 1}; corrupt JSON -> {"version": 1} as before
    (it is only ever written whole, by replace). Refused (a FIFO, a link, a linked state root) or otherwise unopenable ->
    StateUnreadable: the tick turns it into a stated fail-closed result before it replaces state, arms or spawns."""
    try:
        with _safeio_text(STATE_JSON, STATE_DIR, "state.json", JSON_READ_CAP) as f:
            d = json.load(f)
        return d if isinstance(d, dict) else {"version": 1}
    except FileNotFoundError:
        return {"version": 1}
    except ValueError:
        return {"version": 1}
    except OSError as e:
        raise StateUnreadable(str(e))


def _state_fail_closed(fn):
    """HOTPATH FIX1 M1: a tick whose state.json read raised StateUnreadable - at the first read, the locked recheck or a
    takeover step - stops there with a stated blocked result (rc 0, as every gate skip), never acting on a lost lease."""
    @functools.wraps(fn)
    def tick(args):
        try:
            return fn(args)
        except StateUnreadable as e:
            try:
                log_append({"ts": time.time(), "cycle_id": None, "phase": "skip", "role": None, "surface": None,
                            "detail": {"gate": "state-unreadable", "reason": str(e)[:300]}})
            except OSError:
                pass
            print(json.dumps({"result": "blocked", "gate": "state-unreadable", "reason": str(e),
                              "gate_exit": EXIT_LEDGER}, ensure_ascii=False))
            return EXIT_OK
    return tick


def save_state(st):
    """SAFEIO HOTPATH site 9 (tick): javis_safe_io.write_atomic under the state root - a random exclusive temp name (a
    planted state.json.tmp is never opened), fsync, replace; mode 0o666 minus the umask as open("w") made it. A refusal on a
    supported platform raises as the old open() error did (main() prints one line; the tick does not act on a lease it
    could not record). RULING-SAFEIO-S3 B: unsupported platform -> the pre-0.15.2 write below."""
    _ensure_state_dir()
    data = json.dumps(st, ensure_ascii=False, indent=2, sort_keys=True)
    try:
        javis_safe_io.write_atomic(STATE_JSON, data, STATE_DIR, mode=0o666)
        return
    except javis_safe_io.Refused as e:
        if not _safeio_unsupported(e):
            raise
    tmp = STATE_JSON + ".tmp"
    with _legacy_open(tmp, "w", "state.json", encoding="utf-8") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, STATE_JSON)


def _pid_alive_windows(pid, kernel32=None):
    """[R3] Windows 비파괴 생존확인 — OpenProcess(QUERY_LIMITED)+GetExitCodeProcess.

    ★os.kill(pid, 0) 금지: Windows CPython 의 os.kill 은 시그널 0 도 OpenProcess+
      TerminateProcess 계열로 접힌다 — "생존확인이 대상을 죽일 개연성"(CPython 문서에
      sig 0 이 예외적으로 무해하다는 보장이 없다). 표준 라이브러리(ctypes)만 사용.
    판정 계약: 핸들 획득 → GetExitCodeProcess == STILL_ACTIVE(259) 만 생존.
      OpenProcess 실패 중 ERROR_ACCESS_DENIED(5) = '존재하는데 접근 불가' → True(보수적).
      그 외 실패·예외 = False. kernel32 인자는 테스트 주입점(posix 에서 분기 직접 검증).
    """
    PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
    STILL_ACTIVE = 259
    ERROR_ACCESS_DENIED = 5
    try:
        import ctypes
        injected = kernel32 is not None           # 테스트 페이크 주입 경로(GetLastError 보존)
        if kernel32 is None:
            # [a] windll.kernel32(전역 공유 캐시)의 GetLastError() 직접 호출은 그 사이 끼어드는
            #   ctypes 내부 호출이 LastError 를 덮을 수 있어 판독이 오염될 수 있다 —
            #   WinDLL(use_last_error=True) 는 각 외부 호출 직후 오류코드를 스레드 로컬로
            #   포획하고 ctypes.get_last_error() 가 그 포획본을 읽는다(정석 경로).
            kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, int(pid))
        if not h:
            # 페이크 주입(self-test [13-c])은 GetLastError 인터페이스 그대로 — 실경로만
            # get_last_error() 판독으로 갈린다(주입 인터페이스 비파괴).
            err = kernel32.GetLastError() if injected else ctypes.get_last_error()
            return err == ERROR_ACCESS_DENIED
        try:
            code = ctypes.c_ulong(0)
            ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
            return bool(ok) and code.value == STILL_ACTIVE
        finally:
            kernel32.CloseHandle(h)
    except Exception:
        return False


def pid_alive(pid, os_name=os.name):
    if not isinstance(pid, int) or pid <= 0:
        return False
    if os_name != "posix":
        return _pid_alive_windows(pid)
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False


def lease_state(st, now_ts):
    """(lease|None, status) — status ∈ {none, live, dead, stale, terminal}."""
    lease = st.get("lease")
    if not isinstance(lease, dict):
        return None, "none"
    if lease.get("phase") in TERMINAL_PHASES:
        return lease, "terminal"
    if not pid_alive(lease.get("pid")):
        return lease, "dead"
    if now_ts - (lease.get("updated_at") or 0) > LEASE_TTL:
        return lease, "stale"
    return lease, "live"


# [R3] Windows single-flight 계수 명령 — 함정 2종 회피가 이 문자열의 계약이다:
#   (a) 질의 프로세스 자기매칭: powershell 자신의 CommandLine 에 'cycle-agent' 리터럴이
#       실리므로 Name='cys.exe'/'cys' 필터 + ProcessId -ne $PID 자기제외를 겹친다.
#   (b) 절대경로·따옴표 기동("C:\...\cys.exe" cycle-agent)은 'cys cycle-agent' 부분문자열이
#       불성립 → 패턴은 'cycle-agent' 단독 + Name 필터로 좁힌다.
_WIN_COUNT_PS = (
    "Get-CimInstance Win32_Process -Filter \"Name='cys.exe' OR Name='cys'\" | "
    "Where-Object { $_.CommandLine -match 'cycle-agent' -and $_.ProcessId -ne $PID } | "
    "Measure-Object | Select-Object -ExpandProperty Count")


def _count_cycle_agent_windows(runner):
    """[R3] Windows: PowerShell CIM 계수. PS 실패(rc≠0·타임아웃·비숫자)=보수적 1(fail-closed).

    출력 파싱은 방어적으로 마지막 비공백 줄의 숫자만 신뢰한다 — run() 은 text 모드라
    cp1252 콘솔 이력(MEMORY cys-01411 #4)상 잡음 섞임·디코드 실패(→rc 127) 모두 1 로 접힌다.
    """
    rc, out, _e = runner(["powershell", "-NoProfile", "-NonInteractive",
                          "-Command", _WIN_COUNT_PS])
    if rc != 0:
        return 1
    lines = [ln.strip() for ln in (out or "").splitlines() if ln.strip()]
    if not lines or not lines[-1].isdigit():
        return 1
    return int(lines[-1])


def count_cycle_agent(runner=run, os_name=os.name):
    """cycle-agent 프로세스 건수. 판정 불능이면 보수적으로 1(=발화 금지).

    [R3] 분기 조건은 os_name(기본 os.name) 뿐이다 — rc==127 로 Windows 를 추정하는
    판정은 금지: run() 이 **모든** 예외(POSIX pgrep 타임아웃 포함)를 127 로 정규화하므로
    127 분기는 POSIX 판정불능을 Windows 경로로 fail-open 반전시킨다.
    POSIX 경로(pgrep)는 종전과 동일(바이트 불변).
    """
    if os_name != "posix":
        return _count_cycle_agent_windows(runner)
    rc, out, _e = runner(["pgrep", "-f", "cys cycle-agent"])
    if rc == 1:
        return 0
    if rc != 0:
        return 1
    return len([x for x in out.split() if x.strip().isdigit()])


# ── 원장 뷰 (짝짓기·쿨다운 판정 입력) ─────────────────────────────────
def ledger_view(records, role, bad_lines):
    """role 기준 원장 요약(순수).

    - cycles: 그 role 의 서로 다른 cycle_id 수(would_fire·observe·reset 은 사이클로 세지 않는다)
    - last_terminal_phase/ts: 가장 최근 cycle_id 의 종결 phase
    - incomplete: 가장 최근 cycle_id 에 종결 phase 가 없다 = 미완결(fail-closed)
    - corrupt: 파싱 불가 라인 존재 또는 원장 읽기 불가
    - held_streak: 최신 cycle 부터 연속 held 종결 수(reset 이전 종결은 제외)
    - held_structural_streak: 현재 held 구간에서 detail.structural is True 인 종결 수
    """
    view = {"cycles": 0, "last_terminal_phase": None, "last_terminal_ts": None,
            "last_reset_ts": None, "held_streak": 0, "held_structural_streak": 0,
            "incomplete": False, "incomplete_cycle": None, "fires_executed": set(),
            "corrupt": bool(bad_lines) and bad_lines != 0}
    if bad_lines and bad_lines != 0:
        view["corrupt"] = True
        return view
    by_cycle = {}
    for r in records:
        if r.get("role") != role:
            continue
        cid = r.get("cycle_id")
        ph = r.get("phase")
        if ph == "reset":
            ts = r.get("ts") or 0
            if ts > (view.get("last_reset_ts") or 0):
                view["last_reset_ts"] = ts
            continue
        if ph in ("would_fire", "observe", "verify", "bootstrap"):
            continue
        if not isinstance(cid, int):
            continue
        by_cycle.setdefault(cid, []).append(r)
    if not by_cycle:
        return view
    # ★(0.14.42 · clear 가드 v3) 집행된 발화 — 그 사이클이 보류(held_noop — 송신 0건·건너뜀) 아닌 종결을 가졌거나 아직 미완결인
    #   fire_id(게이트 3 은 같은 통보를 두 번 집행하지 않는다 · 보류는 같은 통보의 재시도를 허용한다).
    for recs in by_cycle.values():
        fid = next((r.get("detail", {}).get("fire_id") for r in recs
                    if isinstance(r.get("detail"), dict) and r.get("detail", {}).get("fire_id")), None)
        if not isinstance(fid, str):
            continue
        terms = sorted((r for r in recs if r.get("phase") in TERMINAL_PHASES), key=lambda r: r.get("ts") or 0)
        if not terms or terms[-1].get("phase") != HELD_PHASE:
            view["fires_executed"].add(fid)
    view["cycles"] = len(by_cycle)
    last_cid = max(by_cycle)
    terminal = [r for r in by_cycle[last_cid] if r.get("phase") in TERMINAL_PHASES]
    if not terminal:
        view["incomplete"] = True
        view["incomplete_cycle"] = last_cid
        return view
    terminal.sort(key=lambda r: r.get("ts") or 0)
    view["last_terminal_phase"] = terminal[-1].get("phase")
    view["last_terminal_ts"] = terminal[-1].get("ts")
    for cid in sorted(by_cycle, reverse=True):
        terminal = [r for r in by_cycle[cid] if r.get("phase") in TERMINAL_PHASES]
        if not terminal:
            break
        terminal.sort(key=lambda r: r.get("ts") or 0)
        last = terminal[-1]
        if (last.get("phase") != HELD_PHASE
                or (last.get("ts") or 0) < (view["last_reset_ts"] or 0)):
            break
        view["held_streak"] += 1
        detail = last.get("detail")
        if isinstance(detail, dict) and detail.get("structural") is True:
            view["held_structural_streak"] += 1
    return view


# ── tick ──────────────────────────────────────────────────────────────
def collect_ctx(role, now_ts, status, killed, kill_reason, records, bad, lease_free,
                runner=run):
    row = surface_row(status, role)
    return {
        "killed": killed, "kill_reason": kill_reason,
        "row": row,
        "measure": measure(row, role, now_ts),
        "owner_active_mtime": mtime_of(os.path.join(pack_dir(), "round", "OWNER_ACTIVE")),
        "heartbeat_mtime": mtime_of(HEARTBEAT),
        "cycle_agent_procs": count_cycle_agent(runner),
        "ledger": ledger_view(records, role, bad),
        "lease_free": lease_free,
    }


@_state_fail_closed
def cmd_tick(args):
    """[v2.1 ③] **정상 skip·게이트 미통과는 전부 exit 0** 이다.

    schedule action:"command" 는 exit≠0 을 매 발화마다 schedule.error 로 표면화한다
    (schedule.rs:938-953 실측 · W-B 확인). 게이트 skip 은 정상 동작이므로 에러가 아니다 —
    사유는 CYCLE_LOG 와 stdout JSON 의 `gate_exit` 필드에 남긴다. 비0 은 진짜 내부 오류만.
    """
    now_ts = time.time()
    killed, kreason = kill_switch()
    if killed:
        log_append({"ts": now_ts, "cycle_id": None, "phase": "skip", "role": None,
                    "surface": None, "detail": {"gate": "kill-switch", "reason": kreason}})
        print(json.dumps({"result": "kill-switch", "reason": kreason, "gate_exit": EXIT_KILL},
                         ensure_ascii=False))
        return EXIT_OK

    with _StateLock():
        st = load_state()
        lease, lstatus = lease_state(st, now_ts)

    # ── in-flight 감독 / 죽은 집행자 인계 ──
    if lease and lstatus in ("live", "dead", "stale"):
        role = lease.get("role")
        cid = lease.get("cycle_id")
        if lstatus == "live":
            print(json.dumps({"result": "in-flight", "cycle_id": cid, "role": role,
                              "phase": lease.get("phase"), "pid": lease.get("pid")},
                             ensure_ascii=False))
            return EXIT_OK
        # 집행자 사망 — phase 로 인계 판정 [v2.1 ④]
        ph = lease.get("phase")
        # [C5] takeover quiesce 해제 가드 — 고아 cycle-agent 생존 시 해제 유보.
        #   집행자(부모)가 죽어도 자식 cycle-agent 는 고아로 살아 handshake~clear 를 계속할
        #   수 있다. 그 도중 외부에서 quiesce --off 를 치면 '채널 inbox 주입 보류' 보호가
        #   clear 직전 창에서 걷혀 오염 주입이 열린다 — 살아있는 고아의 off 는 정상 소유자인
        #   자기 자신이 친다(cys.rs set_surface_quiescing: resume 후 실패해도 off).
        #   해제·인계 전체를 다음 틱으로 유보(원장 1줄): 고아는 --timeout(120s) 상한의 유한
        #   수명이라 수 분 내 풀린다. 판정 불능(count_cycle_agent=보수적 1)도 유보(fail-closed).
        #   ★abort 경로(cmd_execute — SIGTERM/SIGKILL 직후 release)는 현행 유지: 그 경로는
        #   자식을 방금 직접 죽였으므로 '살아있는 고아' 창이 구조적으로 없다.
        orphans = count_cycle_agent()
        if orphans > 0:
            log_append({"ts": now_ts, "cycle_id": cid, "phase": "skip", "role": role,
                        "surface": lease.get("surface"),
                        "detail": {"warn": "orphan alive, release deferred",
                                   "orphans": orphans, "dead_phase": ph,
                                   "lease_status": lstatus}})
            print(json.dumps({"result": "takeover-deferred", "cycle_id": cid, "role": role,
                              "orphans": orphans, "phase": ph}, ensure_ascii=False))
            return EXIT_OK
        # [P0-2] 집행자가 죽었으면 그 자식 cycle-agent 의 quiesce-off 도 보장이 없다 —
        #   인계 종결 전에 잔존 해제(멱등·fail-soft — 위 [C5] 가드로 이 시점엔 고아 0 확인됨).
        release_quiesce(lease.get("surface"), cid, role, "takeover(dead executor, phase=%s)" % ph)
        if ph in ("executor_exited", "fired"):
            # fired 상태에서 집행자가 죽었어도 clear 가 났는지는 사후검증만이 안다 → 인계.
            verdict = post_verify(role, cid, lease, takeover=True)
            print(json.dumps({"result": "takeover-postverify", "cycle_id": cid,
                              "verdict": verdict["verdict"]}, ensure_ascii=False))
            return EXIT_OK
        _finalize(cid, role, lease.get("surface"), "failed",
                  {"takeover": True, "dead_phase": ph, "lease_status": lstatus})
        escalate("[CYCLE-AUTOPILOT] cycle-%s %s 집행자 사망(phase=%s) — failed 종결. "
                 "재개는 reset --role %s 후." % (cid, role, ph, role),
                 task_key="autopilot-executor-death")   # ★I3: 사건 종류별 병합 단위
        print(json.dumps({"result": "takeover-failed", "cycle_id": cid, "phase": ph},
                         ensure_ascii=False))
        return EXIT_OK

    sweep = sweep_ledger()   # [v2.1 ⑤] 훅 미경유 생산 경로 보충 기록

    status = fetch_status()
    if status is None:
        log_append({"ts": now_ts, "cycle_id": None, "phase": "skip", "role": None,
                    "surface": None, "detail": {"gate": "status", "reason": "cys status --json 조회 불가"}})
        print(json.dumps({"result": "skip", "reason": "status 조회 불가", "sweep": sweep,
                          "gate_exit": EXIT_GATE}, ensure_ascii=False))
        return EXIT_OK

    records, bad = read_ledger()
    _emit_observations(records, status, now_ts)

    report = []
    for role in roles():
        ctx = collect_ctx(role, now_ts, status, False, "", records, bad, True)
        verdict = evaluate_gates(role, ctx, now_ts)
        report.append({"role": role, "pass": verdict["pass"], "reason": verdict["reason"]})
        if not verdict["pass"]:
            # held_limit 은 사유 표식만 유지한다. 멱등키가 배달 후 소멸하므로
            # tick 재통지는 매분 홍수다 — cmd_execute 가 streak 당 유한 회만 통지한다.
            if verdict["exit"] in (EXIT_KILL, EXIT_LEDGER):
                if verdict["exit"] == EXIT_LEDGER and bad < 0:
                    # HOTPATH FIX1 M2: the ledger itself is unreadable (refused, e.g. a FIFO) - its blocked record is
                    #   NOT appended to it (that append is refused too and would abort the tick). One stderr line:
                    #   the read's own refusal note, or this one when the read failed without a note.
                    if "cycle log" not in _SAFEIO_NOTED:
                        sys.stderr.write("[cycle-safeio] cycle log unreadable - tick blocked, record not appended\n")
                else:
                    log_append({"ts": now_ts, "cycle_id": None, "phase": "skip", "role": role,
                                "surface": (ctx.get("row") or {}).get("surface_ref"),
                                "detail": {"gate_exit": verdict["exit"], "reason": verdict["reason"]}})
                print(json.dumps({"result": "blocked", "role": role, "sweep": sweep,
                                  "reason": verdict["reason"], "gate_exit": verdict["exit"]},
                                 ensure_ascii=False))
                return EXIT_OK
            continue

        cid = new_cycle_id()
        surface = (ctx.get("row") or {}).get("surface_ref")
        m = ctx["measure"]
        fire_id = ((ctx.get("row") or {}).get("ctx_guard") or {}).get("fire_id")
        # [R2-A] save-file 목록은 여기서 **대상 surface 기준으로 1회** 파생한다.
        #   이후 baseline·argv·검증자 매핑·사후검증 ⓓ 는 전부 lease 의 이 목록만 소비한다.
        sfr = resolve_save_files(role, ctx.get("row"))
        detail = {"mode": mode(), "ctx_pct": m.get("ctx_pct"), "ctx_tokens": m.get("ctx_tokens"),
                  "threshold": m.get("threshold"), "session_file": m.get("session_file"),
                  "updated_at": m.get("updated_at"), "idle_secs": (ctx["row"] or {}).get("idle_secs"),
                  "queue_depth": (ctx["row"] or {}).get("queue_depth"),
                  "fire_id": fire_id,
                  "save_files": sfr["files"], "save_files_origin": {
                      "cwd": sfr["cwd"], "cwd_source": sfr["cwd_source"],
                      "round_dir": sfr["round_dir"], "how": sfr["how"],
                      "fallback": sfr["fallback"]},
                  "gates": [{"n": x["id"], "ok": x["ok"]} for x in verdict["gates"]]}
        if sfr["fallback"]:
            # 해석 실패 = 팩 정본(pack/round) 폴백. 조용히 넘어가면 R2 BLOCK 이 재발하므로 원장에 못 박는다.
            log_append({"ts": now_ts, "cycle_id": cid, "phase": "skip", "role": role,
                        "surface": surface,
                        "detail": {"warn": "save-file 경로 해석 실패 — pack 폴백 사용(pack/round 정본)",
                                   "save_files_origin": detail["save_files_origin"]}})
        if mode() == MODE_SHADOW:
            # [R2-A] shadow 증거: 실제로 넘어갈 argv 를 그대로 원장에 남긴다(음성대조용).
            detail["cycle_agent_argv"] = build_cycle_agent_argv(role, cid, sfr["files"], fire_id)
            log_append({"ts": now_ts, "cycle_id": cid, "phase": "would_fire", "role": role,
                        "surface": surface, "detail": detail})
            print(json.dumps({"result": "would_fire(shadow)", "role": role, "cycle_id": cid,
                              "save_files": sfr["files"], "sweep": sweep}, ensure_ascii=False))
            return EXIT_OK

        # live — lease 획득 후 집행자 detach 스폰
        with _StateLock():
            st = load_state()
            lease2, lstatus2 = lease_state(st, now_ts)
            if lease2 and lstatus2 == "live":
                print(json.dumps({"result": "race-lost", "role": role,
                                  "gate_exit": EXIT_GATE}, ensure_ascii=False))
                return EXIT_OK
            st["lease"] = {"cycle_id": cid, "role": role, "surface": surface,
                           "phase": "armed", "pid": None,
                           "started_at": now_ts, "updated_at": now_ts,
                           "pre": {"session_file": m.get("session_file"),
                                   "ctx_tokens": m.get("ctx_tokens"),
                                   "ctx_pct": m.get("ctx_pct"),
                                   "updated_at": m.get("updated_at")},
                           "save_files": sfr["files"],
                           "fire_id": fire_id,
                           "save_files_origin": detail["save_files_origin"]}
            save_state(st)
        log_append({"ts": now_ts, "cycle_id": cid, "phase": "armed", "role": role,
                    "surface": surface, "detail": detail})
        pid = _spawn_executor(cid, role)
        with _StateLock():
            st = load_state()
            if isinstance(st.get("lease"), dict) and st["lease"].get("cycle_id") == cid:
                st["lease"]["pid"] = pid
                st["lease"]["updated_at"] = time.time()
                save_state(st)
        print(json.dumps({"result": "fired", "role": role, "cycle_id": cid, "executor_pid": pid,
                          "sweep": sweep}, ensure_ascii=False))
        return EXIT_OK

    print(json.dumps({"result": "skip", "roles": report, "sweep": sweep,
                      "gate_exit": EXIT_GATE}, ensure_ascii=False))
    return EXIT_OK


def _emit_observations(records, status, now_ts):
    """audit 오탐 oracle 용 사후 관측 — 최근 would_fire 에 대해 관측 레코드 1건을 남긴다.

    would_fire 시점 직후 창(OBSERVE_WINDOW) 안에서 대상이 busy 로 전환됐는지를 사후에
    결정론으로 판정할 수 있게 하는 유일한 근거다(설계 §5 오탐 oracle (b)).
    """
    seen = set()
    for r in records:
        if r.get("phase") == "observe" and isinstance(r.get("cycle_id"), int):
            seen.add(r["cycle_id"])
    for r in records:
        if r.get("phase") != "would_fire":
            continue
        cid, ts = r.get("cycle_id"), r.get("ts") or 0
        if not isinstance(cid, int) or cid in seen:
            continue
        if not (0 < now_ts - ts <= OBSERVE_WINDOW):
            continue
        role = r.get("role")
        row = surface_row(status, role) or {}
        killed_now = any(os.path.exists(p) for p in paused_paths())
        log_append({"ts": now_ts, "cycle_id": cid, "phase": "observe", "role": role,
                    "surface": row.get("surface_ref"),
                    "detail": {"since_would_fire": round(now_ts - ts, 1),
                               "idle_secs": row.get("idle_secs"),
                               "queue_depth": row.get("queue_depth"),
                               "usage_source": ((row.get("usage") or {}).get("source")),
                               "session_file": ((row.get("usage") or {}).get("session_file")),
                               "usage_updated_at": ((row.get("usage") or {}).get("updated_at")),
                               "paused_file": killed_now}})
        seen.add(cid)


# ── [v2.1 ⑤] STATE_LEDGER 틱 스윕 ────────────────────────────────────
def sweep_scan(handoff_dir, tasks_dir):
    """현재 상태 관측(순수 I/O) — 훅을 경유하지 않은 생산 경로를 독립 관측한다.

    handoffs: 파일 목록(신규 출현만 본다)  /  tasks: id → status·owner (변화만 본다)
    """
    cur = {"handoffs": {}, "tasks": {}}
    try:
        for name in sorted(os.listdir(handoff_dir)):
            if not name.endswith(".md"):
                continue
            p = os.path.join(handoff_dir, name)
            cur["handoffs"][p] = mtime_of(p)
    except OSError:
        pass
    try:
        for name in sorted(os.listdir(tasks_dir)):
            if not name.endswith(".json"):
                continue
            d = read_json_file(os.path.join(tasks_dir, name)) or {}
            tid = d.get("id") or name[:-5]
            cur["tasks"][tid] = {"status": d.get("status"), "owner": d.get("owner"),
                                 "updated_at": d.get("updated_at")}
    except OSError:
        pass
    return cur


def sweep_plan(prev, cur, max_emit=SWEEP_MAX_EMIT):
    """(emits, seeded, truncated) — 순수.

    ★첫 스윕은 **seed** 다: 기록 0건으로 커서만 세운다. 그러지 않으면 과거 handoff 수십 건과
      완료 task 수십 건이 한꺼번에 원장에 쏟아져 SessionStart 주입 요약을 오염시킨다.
    커서는 emit 상한과 무관하게 항상 전진한다(상한 초과분은 truncated 로 계상 — 무한 재발화 금지).
    """
    if not prev or not isinstance(prev, dict) or not prev.get("seeded"):
        return [], True, 0
    emits = []
    old_h = prev.get("handoffs") or {}
    for p in sorted(cur.get("handoffs") or {}):
        if p in old_h:
            continue
        name = os.path.basename(p)
        emits.append({"type": "handoff", "fields": {"name": name[:-3] if name.endswith(".md")
                                                    else name, "path": p}})
    old_t = prev.get("tasks") or {}
    for tid in sorted(cur.get("tasks") or {}):
        new = (cur["tasks"][tid] or {}).get("status")
        old = (old_t.get(tid) or {}).get("status") if tid in old_t else None
        if tid in old_t and old == new:
            continue
        if new == "done":
            emits.append({"type": "task_done",
                          "fields": {"id": tid,
                                     "owner": (cur["tasks"][tid] or {}).get("owner") or "?"}})
        elif tid in old_t:
            emits.append({"type": "note",
                          "fields": {"text": "task %s status %s→%s" % (tid, old, new)}})
    truncated = max(0, len(emits) - max_emit)
    return emits[:max_emit], False, truncated


def sweep_ledger():
    """틱 스윕 집행 — 관측 → 계획 → STATE_LEDGER append → 커서 저장. best-effort."""
    handoff_dir = os.path.join(PROJECT, "_round", "handoffs")
    tasks_dir = os.path.join(PROJECT, "_round", "tasks")
    cur = sweep_scan(handoff_dir, tasks_dir)
    prev = read_json_file(SWEEP_STATE)
    emits, seeded, truncated = sweep_plan(prev, cur)
    wrote, failed = 0, 0
    for e in emits:
        ok, _why = ledger_append(e["type"], "cycle-autopilot-sweep", e["fields"])
        if ok:
            wrote += 1
        else:
            failed += 1
    cur["seeded"] = True
    cur["last_sweep"] = time.time()
    try:
        _ensure_state_dir()
        # SAFEIO HOTPATH site 10 (tick): write_atomic under the state root (random exclusive temp + replace); a refusal is
        #   swallowed as every OSError here was (one note). RULING-SAFEIO-S3 B: unsupported -> the pre-0.15.2 write.
        data = json.dumps(cur, ensure_ascii=False, sort_keys=True)
        try:
            javis_safe_io.write_atomic(SWEEP_STATE, data, STATE_DIR, mode=0o666)
        except javis_safe_io.Refused as e:
            if not _safeio_unsupported(e):
                _safeio_note("sweep.json", e)
                raise
            tmp = SWEEP_STATE + ".tmp"
            with _legacy_open(tmp, "w", "sweep.json", encoding="utf-8") as f:
                f.write(data)
            os.replace(tmp, SWEEP_STATE)
    except OSError:
        pass
    return {"seeded": seeded, "emitted": wrote, "failed": failed, "truncated": truncated}


def _spawn_executor(cycle_id, role):
    """execute 를 setsid detach 로 스폰(틱은 즉시 종료 — 600s 예산 비점유)."""
    _ensure_state_dir()
    logdir = os.path.join(STATE_DIR, "exec_log")
    logp = os.path.join(logdir, "execute-%d.log" % cycle_id)
    # SAFEIO HOTPATH site 11 (tick): the executor's log fd comes from javis_safe_io.open_append under the state root (no
    #   link, no FIFO, one name only). HOTPATH FIX1 M3: the folder preparation is inside the same boundary - a refused or
    #   unavailable log path (a FIFO or file at the exec_log name, a refused leaf, a failed legacy open) is noted once and
    #   the executor still starts, its output to /dev/null (the lease is already armed - the tick goes on). A failure of
    #   Popen itself stays outside and is not mistaken for a log problem. RULING-SAFEIO-S3 B: unsupported -> the
    #   pre-0.15.2 open("ab"); a POSIX refusal is never retried raw.
    try:
        os.makedirs(logdir, exist_ok=True)
        try:
            logf = javis_safe_io.open_append(logp, STATE_DIR, mode=0o666)
        except javis_safe_io.Refused as e:
            if not _safeio_unsupported(e):
                raise
            logf = _legacy_open(logp, "ab", "exec log")
    except OSError as e:
        _safeio_note("exec log", e)
        logf = subprocess.DEVNULL
    try:
        p = subprocess.Popen(
            [sys.executable, os.path.abspath(__file__), "execute",
             "--cycle-id", str(cycle_id), "--role", role],
            stdin=subprocess.DEVNULL, stdout=logf, stderr=subprocess.STDOUT,
            start_new_session=True, close_fds=True, cwd=PROJECT,
            env=dict(os.environ))
    finally:
        if isinstance(logf, int) and logf >= 0:
            os.close(logf)   # the child holds its own copy
    return p.pid


# ── execute (집행자) ──────────────────────────────────────────────────
def _set_phase(cycle_id, role, surface, phase, detail):
    with _StateLock():
        st = load_state()
        lease = st.get("lease")
        if isinstance(lease, dict) and lease.get("cycle_id") == cycle_id:
            cur = lease.get("phase")
            if not phase_transition_ok(cur, phase):
                detail = dict(detail or {})
                detail["illegal_transition_from"] = cur
            lease["phase"] = phase
            lease["updated_at"] = time.time()
            st["lease"] = lease
            save_state(st)
    log_append({"ts": time.time(), "cycle_id": cycle_id, "phase": phase, "role": role,
                "surface": surface, "detail": detail})


def _finalize(cycle_id, role, surface, phase, detail):
    _set_phase(cycle_id, role, surface, phase, detail)
    with _StateLock():
        st = load_state()
        lease = st.get("lease")
        if isinstance(lease, dict) and lease.get("cycle_id") == cycle_id:
            st.setdefault("history", [])
            st["history"] = (st["history"] + [{"cycle_id": cycle_id, "role": role,
                                               "phase": phase, "ts": time.time()}])[-20:]
            st.pop("lease", None)
            save_state(st)


def release_quiesce(surface, cycle_id, role, reason, runner=run, log_path=None):
    """[P0-2] abort/takeover 로 사이클이 접힐 때 대상 surface 의 quiescing 잔존을 해제한다.

    quiesce on/off 의 정상 소유자는 `cys cycle-agent` 다(cys.rs set_surface_quiescing —
    clear 직전 on · resume 후 **실패해도** off). 그 프로세스가 in-flight kill-switch 의
    SIGTERM 이나 집행자 사망(takeover)으로 중간에 접히면 off 가 영영 오지 않아 대상
    surface 가 quiescing(채널 inbox 주입 보류)으로 남는 잔존 창이 열린다 — 여기서 봉합한다.

    ·이중 해제는 무해(멱등): `cys quiesce --off` = surface.quiesce {on:false} 재기록뿐이다
      (cys.rs:2224 실측 — 상태 플래그 셋이지 토글이 아니다). cycle-agent 가 이미 off 를
      쳤어도, 애초에 on 을 못 쳤어도 같은 종착 상태다.
    ·fail-soft: 해제 실패가 사이클 종결(_finalize)을 막지 않는다 — 원장 1줄만 남긴다.
    반환 (ok, why) — 호출부는 결과로 분기하지 않는다(기록용).
    """
    if not surface:
        return False, "surface 미상"
    rc, _o, err = runner([CYS, "quiesce", "--surface", str(surface), "--off"])
    ok = rc == 0
    log_append({"ts": time.time(), "cycle_id": cycle_id, "phase": "quiesce_release",
                "role": role, "surface": surface,
                "detail": {"ok": ok, "reason": reason,
                           "err": (err or "").strip()[:160] if not ok else ""}},
               path=log_path)
    return ok, "" if ok else "quiesce --off rc=%d" % rc


def _sid_int(v):
    """surface 식별자 정규화(순수) — int · "surface:N" · "N" → int. 그 밖은 None."""
    if isinstance(v, bool):
        return None
    if isinstance(v, int):
        return v
    if isinstance(v, str):
        t = v.strip()
        if t.startswith("surface:"):
            t = t[len("surface:"):]
        if t.isdigit():
            return int(t)
    return None


def verifier_collision(caller_env, verifier_sid, target_sid):
    """[결재 6 ⓑ] 호출자==검증자 / 대상==검증자 사전검사(순수) → (refuse, reason).

    교착 기제(2026-09-17 1회차 실측): cycle-agent 는 **동기**로 검증자의 feed reply 를
    기다린다. 호출자 pane 이 곧 검증자면 호출자는 그 대기 속에 블록돼 자기 inbox 의
    handshake 에 답할 시점이 없다 → timeout. 대상이 검증자면 산출자가 자기 저장을
    판정한다(§11 producer≠evaluator 위반).
    ★fail-closed — 호출자가 pane 인데(CYS_SURFACE_ID 존재) 검증자 좌석을 해소하지 못하면
      '겹치지 않는다'를 증명할 수 없으므로 거부한다. 호출자가 pane 이 아니면(데몬 스케줄 잡)
      호출자 교착은 성립하지 않는다 — 검증자 부재는 cycle-agent 가 스스로 거부한다.
    ★쓰기 동사(execute)에만 건다. 읽기 동사(status·audit·self-test)는 막지 않는다.
    """
    nxt = (" 다음 행동: execute 를 검증자 좌석이 아닌 곳(데몬 스케줄 잡·다른 pane)에서 실행하고, "
           "검증자 좌석이 없으면 bootstrap-verifier --ensure 로 세워라")
    raw = (caller_env or "").strip()
    caller = _sid_int(raw) if raw else None
    if raw and caller is None:
        return True, "호출자 CYS_SURFACE_ID=%r 판독 불가 — 검증자와의 비중복을 증명할 수 없다.%s" % (raw, nxt)
    vs = _sid_int(verifier_sid)
    ts = _sid_int(target_sid)
    if caller is not None and vs is None:
        return True, ("호출자 surface:%d 는 pane 인데 검증자(%s) 좌석 해소 불가 — "
                      "비중복 증명 불가.%s" % (caller, VERIFIER_ROLE, nxt))
    if caller is not None and caller == vs:
        return True, ("호출자 surface:%d == 검증자 surface:%d — 동기 대기 중 자기 handshake 에 "
                      "답할 수 없다(교착).%s" % (caller, vs, nxt))
    if vs is not None and ts is not None and ts == vs:
        return True, "대상 surface:%d == 검증자 — 산출자가 자기 저장을 판정한다(§11 위반).%s" % (ts, nxt)
    return False, ""


def cmd_execute(args):
    cid, role = args.cycle_id, args.role
    with _StateLock():
        st = load_state()
        lease = st.get("lease")
    if not isinstance(lease, dict) or lease.get("cycle_id") != cid:
        print("lease 불일치 — 집행 중단 (cycle_id=%s)" % cid, file=sys.stderr)
        return EXIT_ERR
    if not role:
        role = lease.get("role")
    surface = lease.get("surface")
    if mode() != MODE_LIVE:
        _finalize(cid, role, surface, "failed", {"reason": "execute 는 live 모드에서만 — 중단"})
        return EXIT_GATE

    killed, kreason = kill_switch()
    if killed:
        _finalize(cid, role, surface, "failed", {"reason": "집행 직전 kill-switch: %s" % kreason})
        return EXIT_KILL

    # 0-b) [결재 6 ⓑ] 호출자==검증자 · 대상==검증자 사전검사 — 선통보(첫 쓰기) **앞**에서 거부.
    vrow = surface_row(fetch_status(), VERIFIER_ROLE)
    refuse, why = verifier_collision(os.environ.get("CYS_SURFACE_ID"),
                                     (vrow or {}).get("surface_id"), surface)
    if refuse:
        _finalize(cid, role, surface, "failed",
                  {"reason": "검증자 충돌 사전검사 거부(fail-closed): %s" % why})
        return EXIT_GATE

    # 1) 선통보 (설계 v2 문안 고정 — 사전 저장 유발 금지)
    ok, why = push_line(role, PRENOTICE_TEXT)
    if not ok:
        _finalize(cid, role, surface, "failed", {"reason": "선통보 주입 실패: %s" % why})
        return EXIT_ERR
    _set_phase(cid, role, surface, "prenotified", {"prenotice": PRENOTICE_TEXT})

    # 2) [v2.1 ①] baseline 원장 기록 — **cycle-agent 실행 직전**. 검증자의 유일한 진실 기준.
    # [R2-A] 파일 목록은 lease 에 저장된 것만 쓴다. 여기서 재파생하면 tick 이 본 대상과
    #        execute 가 보는 대상이 갈릴 수 있다(단일 출처). 부재면 fail-closed.
    files = lease.get("save_files")
    if not files:
        _finalize(cid, role, surface, "failed",
                  {"reason": "lease 에 save_files 목록 없음 — 단일 출처 위반, 집행 중단"})
        return EXIT_ERR
    start_ts = time.time()
    bl = write_baseline(cid, role, surface, files, start_ts)
    with _StateLock():
        st = load_state()
        if isinstance(st.get("lease"), dict) and st["lease"].get("cycle_id") == cid:
            st["lease"]["baseline_path"] = bl["path"]
            st["lease"]["fired_at"] = start_ts
            save_state(st)

    # 3) cycle-agent 를 자식으로 — 1s 간격 kill-switch 폴링, 감지 즉시 SIGTERM
    argv = build_cycle_agent_argv(role, cid, files, lease.get("fire_id"))
    _set_phase(cid, role, surface, "fired",
               {"argv": argv, "baseline": bl["path"], "file_set": bl["file_set"],
                "save_files_origin": lease.get("save_files_origin"),
                "started_at": start_ts, "poll_secs": KILL_POLL_SECS,
                "residual_window_note": RESIDUAL_WINDOW_NOTE})
    ledger_append("cycle", "cycle-autopilot",
                  {"phase": "fired", "id": nonce_for(cid), "role": role})
    child = subprocess.Popen(argv, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    # 자식 출력은 별도 스레드로 계속 빨아낸다 — 1s 폴링 루프가 PIPE 를 안 읽어 자식이
    # 블로킹되면 kill-switch 감시 자체가 무의미해진다.
    sink = {"buf": [], "residual": None}

    def _drain():
        try:
            for line in child.stdout:
                residual = parse_residual_window(line)
                if residual is not None:
                    sink["residual"] = residual
                sink["buf"].append(line)
                if len(sink["buf"]) > 400:
                    del sink["buf"][:200]
        except Exception:                  # noqa: BLE001
            pass
    dr = threading.Thread(target=_drain, daemon=True)
    dr.start()

    aborted = None
    while True:
        rc = child.poll()
        if rc is not None:
            break
        k, kr = kill_switch()
        if k:
            aborted = kr
            try:
                child.terminate()          # SIGTERM — stage3 allow 이전 kill = clear 불가능
                child.wait(timeout=10)
            except Exception:              # noqa: BLE001
                try:
                    child.kill()
                except Exception:          # noqa: BLE001
                    pass
            break
        time.sleep(KILL_POLL_SECS)
    dr.join(timeout=5)
    tail = ("".join(sink["buf"]))[-1200:]
    rc = child.poll()

    if aborted is not None:
        # [P0-2] SIGTERM 으로 접힌 cycle-agent 는 자기 quiesce-off 를 못 쳤을 수 있다 — 봉합.
        release_quiesce(surface, cid, role, "in-flight kill-switch abort")
        _finalize(cid, role, surface, "failed",
                  {"reason": "in-flight kill-switch: %s" % aborted, "child_rc": rc,
                   "tail": tail[-400:], "residual_window_note": RESIDUAL_WINDOW_NOTE})
        escalate("[CYCLE-AUTOPILOT] cycle-%d %s in-flight kill-switch 로 중단(%s)."
                 % (cid, role, aborted),
                 task_key="autopilot-killswitch")       # ★I3: 사건 종류별 병합 단위
        return EXIT_KILL

    # 4) 자식 종료 = executor_exited (clear 성공을 뜻하지 않는다). clear 송신 0건 보류만 별도 종결.
    _set_phase(cid, role, surface, "executor_exited",
               {"child_rc": rc, "tail": tail[-800:], "started_at": start_ts,
                "residual_window_secs": sink["residual"]})
    if rc in (SKIPPED_RC, BUSY_RC):
        # ★(0.14.42 · clear 가드 v3) 단일 비행 건너뜀 — 0단계라 저장 지시·clear·quiescing 모두 0건이다(quiesce 해제 불필요).
        #   실패가 아니고 통지하지 않는다. held_noop 으로 종결해 레인을 잠그지 않는다 — 87(그 통보 뒤 사이클이 이미 끝남)이면 다음
        #   통보는 데몬 가드의 새 발화(새 fire_id)가 게이트 3 을 다시 연다 · 88(다른 집행자의 사이클 진행 중)이면 그 통보가 아직
        #   미해결일 때 보류 쿨다운 뒤 같은 fire_id 로 다시 집행한다(보류 종결은 '집행됨'이 아니다 — RR1-ROLE-3).
        _finalize(cid, role, surface, HELD_PHASE,
                  {"child_rc": rc, "tail": tail[-800:], "skipped": True,
                   "reason": ("단일 비행 건너뜀(송신 0건 · 그 통보 뒤 사이클이 이미 끝남)" if rc == SKIPPED_RC else
                              "단일 비행 진행 중(송신 0건 · 다른 집행자의 사이클 진행 중 — 통보가 미해결이면 쿨다운 뒤 재집행)"),
                   "clear_sent": False, "structural": False, "fire_id": lease.get("fire_id"),
                   "residual_window_secs": sink["residual"]})
        ledger_append("cycle", "cycle-autopilot",
                      {"phase": HELD_PHASE, "id": nonce_for(cid), "role": role})
        return EXIT_OK
    if rc in HELD_RCS:
        # ★84는 quiesce-on 전, 85는 자식이 off 했지만 abort 와 같은 멱등 안전망을 둔다.
        release_quiesce(surface, cid, role, "held noop child rc=%d" % rc)
        classification = held_classify(rc, tail)
        structural, keys_sent = classification["structural"], classification["keys_sent"]
        records, bad = read_ledger()
        # 이번 cycle 은 executor_exited 까지만 있어 미완결이다. 예측할 때만 제외하고,
        # 종결 뒤에는 원장 전체를 재조회하여 이번 held 를 포함한 실값을 쓴다.
        prev = ledger_view([r for r in records if r.get("cycle_id") != cid], role, bad)
        continuing = (prev["last_terminal_phase"] == HELD_PHASE
                      and (prev["last_reset_ts"] or 0) <= (prev["last_terminal_ts"] or 0))
        streak = prev["held_streak"] + 1 if continuing else 1
        structural_streak = ((prev["held_structural_streak"] if streak > 1 else 0)
                             + (1 if structural else 0))
        cooldown = held_cooldown_secs(streak)
        retry_after_ts = time.time() + cooldown
        _finalize(cid, role, surface, HELD_PHASE,
                  {"child_rc": rc, "tail": tail[-800:],
                   "reason": "비파괴 보류(clear 송신 0건 · 키 송신 %s)" % keys_sent,
                   "clear_sent": False, "structural": structural,
                   "alive_evidence": classification["alive_evidence"], "keys_sent": keys_sent,
                   "residual_window_secs": sink["residual"],
                   "held_streak": streak, "held_structural_streak": structural_streak,
                   "cooldown_secs": cooldown,
                   "retry_after_ts": retry_after_ts})
        records, bad = read_ledger()
        current = ledger_view(records, role, bad)
        actual = (current["held_streak"], current["held_structural_streak"])
        predicted = (streak, structural_streak)
        mismatch = predicted != actual
        if mismatch:
            # 원장 재조회가 예측과 어긋나면(경합 · corrupt 원장 → streak 0) 이 보류가 통지 없이
            # 조용히 지나간다. 큰 쪽을 쓰고 아래 `or mismatch` 로 통지를 최소 1회 보장한다.
            # (예측 streak 는 prev+1 또는 1 이라 항상 ≥1 이므로 별도 하한은 두지 않는다.)
            # cooldown·retry_after_ts 는 detail 에 이미 실린 예측값을 유지한다(원장 뷰 불신).
            print("⚠ [cycle-autopilot] cycle-%d held 예측(%d,%d) != 원장(%d,%d) — 큰 쪽으로 통지 보장"
                  % (cid, streak, structural_streak, actual[0], actual[1]), file=sys.stderr)
            streak = max(streak, actual[0])
            structural_streak = max(structural_streak, actual[1])
        else:
            streak, structural_streak = actual
            cooldown = held_cooldown_secs(streak)
            retry_after_ts = (current["last_terminal_ts"] or 0) + cooldown
        ledger_append("cycle", "cycle-autopilot",
                      {"phase": HELD_PHASE, "id": nonce_for(cid), "role": role})
        if structural_streak == HELD_RETRY_MAX:
            escalate("[CYCLE-AUTOPILOT] cycle-%d %s 구조적 보류 %d회 — 데몬이 quiet_secs 를 보고하지 않는다. "
                     "데몬 갱신 후 reset --role %s. 자동 재시도 중지"
                     % (cid, role, structural_streak, role), task_key="autopilot-held-limit")
        elif held_notify_due(streak) or mismatch:
            escalate(("[CYCLE-AUTOPILOT] cycle-%d %s 비파괴 보류(clear 송신 0건 · 키 송신 %s, rc=%d) "
                      "연속 %d회 · %.0fs 뒤 자동 재시도(최소 시각=%.3f) · reset 불필요"
                      % (cid, role, keys_sent, rc, streak, cooldown, retry_after_ts))
                     + (" · 원장 재조회 불일치(예측 %d != 원장 %d) — 통지 보장"
                        % (predicted[0], actual[0]) if mismatch else ""),
                     task_key="autopilot-held")
        return EXIT_ERR
    time.sleep(SETTLE_SECS)
    with _StateLock():
        st = load_state()
        lease = st.get("lease") or {}
    v = post_verify(role, cid, lease)
    return EXIT_OK if v["verdict"] == SUCCESS_PHASE else EXIT_ERR


def write_baseline(cycle_id, role, surface, files, started_at):
    """[v2.1 ①] 사이클 baseline 레코드 — cycle-agent 실행 **직전** 상태를 박제한다.

    검증자는 이 레코드 없이는 어떤 요청도 allow 하지 않는다. body 의 해시는 cycle-agent 가
    저장 검증 통과 **후** 계산한 값이라, 그것만으로는 '무엇에 대비해 바뀌었나'를 말할 수 없다
    (codex R1 BLOCK — 저장 전/후 대비 없이 '재기록됨'을 주장할 수 없다).
    """
    os.makedirs(BASELINE_DIR, exist_ok=True)
    file_set = sorted(set(files))
    rec = {"cycle_id": int(cycle_id), "role": role, "surface": surface,
           "nonce": nonce_for(cycle_id), "started_at": float(started_at),
           "file_set": file_set,
           "files": dict((f, file_state(f)) for f in file_set)}
    p = baseline_path(cycle_id)
    # SAFEIO HOTPATH site 12 (execute): write_atomic under the state root (baselines/ walked no-follow; random exclusive
    #   temp + fsync + replace). A refusal raises as the old open() error did. RULING-SAFEIO-S3 B: unsupported -> below.
    data = json.dumps(rec, ensure_ascii=False, sort_keys=True, indent=1)
    try:
        javis_safe_io.write_atomic(p, data, STATE_DIR, mode=0o666)
    except javis_safe_io.Refused as e:
        if not _safeio_unsupported(e):
            raise
        tmp = p + ".tmp"
        with _legacy_open(tmp, "w", "baseline", encoding="utf-8") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, p)
    _prune_baselines()
    rec["path"] = p
    return rec


def _prune_baselines(keep=50):
    try:
        names = sorted(n for n in os.listdir(BASELINE_DIR)
                       if n.startswith("cycle-") and n.endswith(".json"))
    except OSError:
        return
    for n in names[:-keep] if len(names) > keep else []:
        try:
            os.remove(os.path.join(BASELINE_DIR, n))
        except OSError:
            pass


# ── 사후검증 ──────────────────────────────────────────────────────────
def postverify_decide(pre, row, nonce_hits, save_mtimes, start_ts):
    """[v2.1 ④] 사후검증 3분기(순수) — 실효 확인 / clear 미실행 확인 / 불명.

    선결 조건 = **측정 유효성**: source=="statusline" AND updated_at > 개시시각.
      그게 아니면 세션 교체 여부 자체를 말할 수 없다 → indeterminate. (성공으로도 실패로도
      세지 않는다. 자식 exit code 를 성공 신호로 쓰던 종전 오류의 정확한 처방이다.)
    usage.session_file 은 source=="statusline" 일 때만 **세션 식별**로 읽는다. rollout(codex)·transcript 등은
      clear 뒤에도 옛 thread 를 가리킬 수 있어(신규 thread 는 나중에 열린다) 그 경로를 신규 세션으로 기록하거나 nonce 를 세는 근거로
      쓰지 않는다 — 판정 불능(indeterminate)이고, 읽은 경로는 detail.new_session_file_untrusted 로만 남긴다.
    실효 확인(cleared_verified) = ⓐ 신규 session_file + ctx_tokens **상대 급락**
      (절대 하한 금지 — 복원 재주입 baseline 이 노드마다 다르다)
      AND ⓑ **신규** 세션 jsonl 에 nonce 도착 AND ⓓ 복구 읽기 파일 **전건** 재기록.
    [R2-B] ⓑ 는 session_file 이 교체됐을 때만 참이 될 수 있다. 세션이 그대로면 nonce_hits 가
      몇이든 False 다 — 구 세션에 남은 문양은 도착 증거가 아니다(실측 오염 cycle 1785338591).
    clear 미실행 확인(failed_preclear) = 측정은 유효한데 session_file 이 **그대로**.
    ⓓ 는 [v2.1 ①] baseline ALL-match 계약과 정합하도록 ALL 이다 — 검증자가 전 파일 재기록을
      이미 강제하므로 ALL 이 lockout 을 만들지 않는다(v2 의 ANY 편차는 철회).
    """
    u = (row or {}).get("usage") or {}
    res = {"measurement_valid": False, "a_effective": False, "b_nonce": False,
           "d_recovery": False, "queue_depth": (row or {}).get("queue_depth"),
           "stale_recovery": [], "detail": {}}
    raw_sf, new_upd = u.get("session_file"), u.get("updated_at")
    new_sf = raw_sf if u.get("source") == "statusline" else None       # 출처가 statusline 일 때만 세션 식별
    new_tok = u.get("ctx_tokens")
    old_sf, old_tok = (pre or {}).get("session_file"), (pre or {}).get("ctx_tokens")
    res["detail"] = {"old_session_file": old_sf, "new_session_file": new_sf,
                     "old_ctx_tokens": old_tok, "new_ctx_tokens": new_tok,
                     "usage_source": u.get("source"), "usage_updated_at": new_upd}
    if raw_sf and new_sf is None:
        res["detail"]["new_session_file_untrusted"] = raw_sf
    res["measurement_valid"] = bool(
        u.get("source") == "statusline" and isinstance(new_upd, (int, float))
        and new_upd > start_ts)
    session_changed = bool(new_sf and old_sf and new_sf != old_sf)
    res["session_changed"] = session_changed
    res["a_effective"] = bool(
        res["measurement_valid"] and session_changed
        and isinstance(new_tok, (int, float)) and isinstance(old_tok, (int, float))
        and new_tok < old_tok)
    # [R2-B] 세션 파일이 그대로면 그 파일의 nonce 문양은 stage5 **도착** 증거가 아니다
    #   (구 세션의 argv·로그 열람 흔적). 신규 세션에서만 유효 — 오염 차단을 여기서도 강제한다
    #   (post_verify 가 이미 0 을 넘기지만, 순수 함수 단독 호출자도 같은 계약을 받도록 이중 방어).
    res["b_nonce"] = bool(session_changed and nonce_hits and nonce_hits > 0)
    stale = [f for f, mt in (save_mtimes or {}).items()
             if mt is None or mt <= start_ts]
    res["stale_recovery"] = sorted(stale)
    res["d_recovery"] = bool(save_mtimes) and not stale

    if not res["measurement_valid"]:
        res["verdict"] = "indeterminate"
        if u.get("source") != "statusline":
            res["reason"] = ("측정 무효(source=%s: session_file 은 statusline 출처만 세션 식별로 쓴다 — 이 출처는 clear 뒤에도 옛 thread 를 "
                             "가리킬 수 있어 교체 여부를 말할 수 없다) — 판정 불능" % u.get("source"))
        else:
            res["reason"] = "측정 무효(source=%s, updated_at 이 개시 이후 아님) — 판정 불능" % u.get("source")
    elif res["a_effective"] and res["b_nonce"] and res["d_recovery"]:
        res["verdict"] = SUCCESS_PHASE
        res["reason"] = "실효 확인(ⓐⓑⓓ 전건)"
    elif new_sf and old_sf and new_sf == old_sf:
        res["verdict"] = "failed_preclear"
        res["reason"] = "측정 유효한데 session_file 불변 — clear 미실행 확인"
    else:
        miss = [k for k, ok in (("ⓐ실효", res["a_effective"]), ("ⓑnonce", res["b_nonce"]),
                                ("ⓓ복구파일", res["d_recovery"])) if not ok]
        res["verdict"] = "indeterminate"
        res["reason"] = "증거 불충분(%s) — 성공·실패 어느 쪽으로도 확정 불가" % ",".join(miss)
    return res


def _session_root(session_file):
    """SAFEIO HOTPATH site 13: (path, stable root) of a session transcript, decided lexically first. The shape cysd reports
    (<profile>/projects/<slug>/<id>.jsonl - accounts.rs refuses others as session_file_outside_profiles) gets the profile,
    resolved once as the trusted root (a profile that is itself a link, e.g. a dotfile-managed ~/.claude, keeps working);
    below it nothing is followed. Any other shape gets no root: the leaf is still checked (no link, no FIFO, regular)."""
    parts = os.path.normpath(os.path.abspath(session_file)).split(os.sep)
    if len(parts) < 5 or parts[-3] != "projects":
        return session_file, None
    root = os.path.realpath(os.sep.join(parts[:-3]) or os.sep)
    return os.path.join(root, *parts[-3:]), root


def _count_nonce(session_file, cycle_id):
    if not session_file:
        return 0
    pat = "(nonce=%s)" % nonce_for(cycle_id)  # 정확 문양 — lease/baseline 경로의 cycle-<id> 오염 차단(S1 실측)
    try:
        n = 0
        # SAFEIO HOTPATH site 13 (tick post-verify): a FIFO, a link or a linked folder below the profile counts 0 hits
        #   (indeterminate, never success).
        path, root = _session_root(session_file)
        with _safeio_text(path, root, "session transcript", TRANSCRIPT_READ_CAP, errors="replace") as f:
            for line in f:
                n += line.count(pat)
        return n
    except OSError:
        return 0


def post_verify(role, cycle_id, lease, takeover=False):
    start_ts = (lease or {}).get("fired_at") or (lease or {}).get("started_at") or 0.0
    pre = (lease or {}).get("pre") or {}
    files = (lease or {}).get("save_files") or []   # [R2-A] 단일 출처 — 재파생 금지
    status = fetch_status()
    row = surface_row(status, role)
    _u = (row or {}).get("usage") or {}
    new_sf = _u.get("session_file") if _u.get("source") == "statusline" else None       # 출처 필터
    old_sf = pre.get("session_file")
    # [R2-B] nonce 는 **신규 세션 파일에서만** 센다. 세션이 그대로면 그 파일에 찍힌 문양은
    #   stage5 도착 증거가 아니라 구 세션의 로그 열람 흔적(argv·도구 출력)일 뿐이다
    #   — 실패 cycle 1785338591 에서 session_file 불변인데 hits=3 이 나온 실측 오염.
    hits_raw = _count_nonce(new_sf, cycle_id)
    session_changed = bool(new_sf and old_sf and new_sf != old_sf)
    hits = hits_raw if session_changed else 0
    mtimes = {f: mtime_of(f) for f in files}
    v = postverify_decide(pre, row, hits, mtimes, start_ts)
    v["takeover"] = takeover
    v["nonce_hits"] = hits
    v["nonce_hits_raw"] = hits_raw            # 오염 관측용(판정 미투입)
    v["nonce_counted_from"] = new_sf if session_changed else None
    v["session_file_source"] = _u.get("source")
    if _u.get("session_file") and new_sf is None:
        v["session_file_untrusted"] = _u.get("session_file")          # 읽은 경로는 보고용으로만 — 세션 식별·nonce 근거 아님
    if not files:
        v["save_files_missing"] = True
    v["save_mtimes"] = {os.path.basename(f): mtimes[f] for f in mtimes}

    # ⓒ /clear 큐 걸림 — 재집행 금지, 복원 포인터만 멱등 선적재
    if not v["a_effective"] and (v.get("queue_depth") or 0) > 0:
        rc, _o, e = run([sys.executable, os.path.join(pack_dir(), "bin", "javis_wakeup.py"), "enqueue",
                         "--to", role, "--task", "cycle-resume",
                         "--reason", "cycle-%d clear 큐 걸림 — 복원 포인터 선적재" % cycle_id,
                         "--idempotency-key", nonce_for(cycle_id)])
        v["wakeup_enqueued"] = (rc == 0)
        v["wakeup_err"] = e.strip()[:160] if rc != 0 else ""

    surface = (row or {}).get("surface_ref") or (lease or {}).get("surface")
    _finalize(cycle_id, role, surface, v["verdict"], v)
    ledger_append("cycle", "cycle-autopilot",
                  {"phase": v["verdict"], "id": nonce_for(cycle_id), "role": role})
    if v["verdict"] != SUCCESS_PHASE:
        reasons = [v.get("reason") or v["verdict"]]
        if v["stale_recovery"]:
            reasons.append("stale=%s" % ",".join(os.path.basename(x) for x in v["stale_recovery"]))
        escalate("[CYCLE-AUTOPILOT] cycle-%d %s 사후검증 %s(%s). 해제: "
                 "javis_cycle_autopilot.py reset --role %s --reason '<사유>'"
                 % (cycle_id, role, v["verdict"], " ".join(reasons), role),
                 task_key="autopilot-postverify")       # ★I3: 사건 종류별 병합 단위
    return v


# ── audit (S0 오탐 oracle) ────────────────────────────────────────────
def audit_records(records):
    """would_fire ↔ observe 대조로 오탐 판정(순수·설계 §5).

    오탐 성립 조건(하나라도):
      (a) 측정 무효화 위반 — would_fire 시점의 session_file mtime 이 보고 이후로 밀려 있었다
          (틱이 기록한 measure 무효 사유가 남아 있으면 그것으로 판정)
      (b) 직후 OBSERVE_WINDOW 안에서 대상 busy 전환(idle 리셋 = idle_secs 감소, 또는 queue>0)
      (c) 발화 시점에 PAUSED 파일 존재
    """
    obs = {}
    for r in records:
        if r.get("phase") == "observe" and isinstance(r.get("cycle_id"), int):
            obs.setdefault(r["cycle_id"], []).append(r)
    out = {"would_fire": 0, "observed": 0, "false_positive": 0, "unpaired": 0, "items": []}
    for r in records:
        if r.get("phase") != "would_fire":
            continue
        out["would_fire"] += 1
        cid = r.get("cycle_id")
        d = r.get("detail") or {}
        reasons = []
        if d.get("paused_file"):
            reasons.append("c:PAUSED 존재 중 발화")
        pairs = obs.get(cid) or []
        if not pairs:
            out["unpaired"] += 1
        else:
            out["observed"] += 1
            pairs.sort(key=lambda x: x.get("ts") or 0)
            o = (pairs[0].get("detail") or {})
            if o.get("paused_file"):
                reasons.append("c:직후 PAUSED 존재")
            oi, od = d.get("idle_secs"), o.get("idle_secs")
            if isinstance(oi, (int, float)) and isinstance(od, (int, float)) and od < oi:
                reasons.append("b:직후 idle 리셋(%s→%s)" % (oi, od))
            if isinstance(o.get("queue_depth"), int) and o["queue_depth"] > 0:
                reasons.append("b:직후 queue_depth=%d" % o["queue_depth"])
            if o.get("usage_source") == "statusline" and o.get("session_file") \
                    and d.get("session_file") and o["session_file"] != d["session_file"]:
                reasons.append("a:측정 무효화(직후 session_file 교체)")
        if reasons:
            out["false_positive"] += 1
        out["items"].append({"cycle_id": cid, "role": r.get("role"),
                             "ts": r.get("ts"), "false_positive": bool(reasons),
                             "reasons": reasons})
    return out


def cmd_audit(args):
    records, bad = read_ledger()
    if bad:
        print(json.dumps({"error": "원장 손상 라인 %s건" % bad}, ensure_ascii=False))
        return EXIT_LEDGER
    res = audit_records(records)
    res["mode"] = mode()
    print(json.dumps(res, ensure_ascii=False, indent=2))
    return EXIT_OK


# ── reset / status / bootstrap-verifier ───────────────────────────────
def cmd_reset(args):
    now_ts = time.time()
    with _StateLock():
        st = load_state()
        lease = st.get("lease")
        cleared = None
        if isinstance(lease, dict) and (args.role is None or lease.get("role") == args.role):
            cleared = lease
            st.pop("lease", None)
            save_state(st)
    log_append({"ts": now_ts, "cycle_id": (cleared or {}).get("cycle_id"), "phase": "reset",
                "role": args.role, "surface": (cleared or {}).get("surface"),
                "detail": {"reason": args.reason, "cleared_lease": bool(cleared),
                           "cleared_phase": (cleared or {}).get("phase"),
                           "by": os.environ.get("USER") or "?"}})
    print(json.dumps({"result": "reset", "role": args.role, "cleared_lease": bool(cleared),
                      "reason": args.reason}, ensure_ascii=False))
    return EXIT_OK


def cmd_status(args):
    now_ts = time.time()
    killed, kreason = kill_switch()
    status = fetch_status()
    records, bad = read_ledger()
    with _StateLock():
        st = load_state()
    lease, lstatus = lease_state(st, now_ts)
    out = {"mode": mode(), "roles": roles(), "no_send": no_send(),
           "kill_switch": {"killed": killed, "reason": kreason},
           "paused_paths": {p: os.path.exists(p) for p in paused_paths()},
           "lease": lease, "lease_status": lstatus,
           "heartbeat_age": (None if mtime_of(HEARTBEAT) is None
                             else round(now_ts - mtime_of(HEARTBEAT), 1)),
           "ledger": {"records": len(records), "bad_lines": bad, "path": CYCLE_LOG},
           "gates": {}}
    for role in roles():
        ctx = collect_ctx(role, now_ts, status or {}, killed, kreason, records, bad,
                          lease is None or lstatus in ("none", "terminal"))
        v = evaluate_gates(role, ctx, now_ts)
        sfr = resolve_save_files(role, ctx.get("row"))   # [R2-A] 대상 surface 기준 dry 파생
        out["gates"][role] = {"pass": v["pass"], "exit": v["exit"], "reason": v["reason"],
                              "detail": v["gates"],
                              "measure": ctx["measure"],
                              "save_files": sfr["files"],
                              "save_files_origin": {k: sfr[k] for k in
                                                    ("cwd", "cwd_source", "round_dir",
                                                     "how", "fallback")},
                              "cycle_agent_argv": build_cycle_agent_argv(role, 0, sfr["files"])}
    print(json.dumps(out, ensure_ascii=False, indent=2, default=str))
    return EXIT_OK


def ensure_verifier_noop(status, heartbeat_mtime, now_ts):
    """[P0-1][C2-③] bootstrap-verifier --ensure 판정(순수·조회 주입식) — (noop, why).

    noop 충분조건 = **heartbeat 신선(HEARTBEAT_MAX_AGE 이내) 하나**다. heartbeat 는 워처
    자신이 30초마다 touch 하는 생존의 직접 증거라, status 조회 실패(None)·row 부재 판독과
    **무관하게** 그것만으로 '워처 살아있음 = 기동 불요'가 성립한다.
    ★[C2-③ 순서 교정] 종전엔 [surface 실재 AND heartbeat 신선]이라 status 일시 불능·파싱
    실패가 '기동 필요'로 오판돼 **살아있는 워처 옆에 중복 pane** 을 만들 수 있었다.
    heartbeat 부재·노화 = 기동 필요(row 가 살아있어도 — 죽은 워처의 살아있는 pane 은
    cmd_bootstrap_verifier 의 재주입 경로[C2-⑤]가 재사용한다). status 는 사유 문자열
    보강(관측)에만 쓴다. 판정 불능(heartbeat 부재)은 종전대로 '기동 필요' 쪽 — 중복 pane
    위험은 [C2-⑤] 재사용+락과 [C2-④] 백오프가 각각 차단한다.
    """
    if heartbeat_mtime is not None:
        age = now_ts - heartbeat_mtime
        if age <= HEARTBEAT_MAX_AGE:
            return True, "heartbeat %.1fs 신선(독립 충분조건 — status 조회와 무관)" % age
        row = surface_row(status, VERIFIER_ROLE)
        return False, "heartbeat 노화(%.1fs > %.0fs · row=%s)" % (
            age, HEARTBEAT_MAX_AGE, (row or {}).get("surface_ref") or "부재")
    row = surface_row(status, VERIFIER_ROLE)
    return False, "heartbeat 부재(row=%s)" % ((row or {}).get("surface_ref") or "부재")


def _watch_cmdline(watcher, os_name=os.name, executable=None):
    """검증자 워처 기동 명령 문자열(순수) — pane 셸 **방언별**로 조립한다.

    [C1 · BLOCKER 수리 — 채택안 ① `cys new-surface --cmd` 직결 · 실측 근거 2026-08-20]
      · CLI: `cys new-surface --help` 에 `--cmd <CMD>` 실재(설치본 0.14 계열 실측) —
        src/bin/cys.rs:41-55 NewSurface{cmd} → :1705 surface.create {"cmd"} RPC.
      · 데몬: src/bin/cysd/state.rs:1753-1779 spawn — posix 는 `<shell> -lc <cmd>`,
        Windows 는 `builder.args([windows_exec_flag(&shell), cmd])`(:2615 —
        cmd.exe→`/C` · powershell/pwsh→`-Command`). launch-agent 와 동일한 spawn 경로다.
      · 귀속: --cmd 로 뜬 워처는 pane PTY 의 루트 자식이라 조상추적으로 surface 에
        귀속된다(state.rs:1124-1152 is_self_approval — '외부 프로세스+미귀속'만 fail-closed).
        타이핑 주입(send+send-key Return)의 파스·레이스 자체가 신규 생성 경로에서 사라진다.
    ★다만 windows_exec_flag 는 셸별 **플래그**만 고르지, 명령 문자열의 **방언**은 호출자
      몫이다: PowerShell 은 선두 따옴표 토큰을 표현식(문자열 리터럴)으로 파스해 실행하지
      않는다 — 호출 연산자 `&` 가 필요하다(채택안 ② 문법을 ① 의 문자열에 적용).
      한계 명기: `CYS_SHELL` 로 cmd.exe 를 지정한 비표준 구성에서는 `&` 가 명령 구분자로
      파스돼 깨진다 — Windows 기본 pane 셸 = powershell.exe(state.rs default_shell) 전제.
      posix(-lc: sh/zsh/bash)는 선두 따옴표 토큰이 정상 명령이라 현행 형태 유지.
    [R3] python3 리터럴 금지(sys.executable) + 경로 따옴표(공백 내성)는 종전 그대로.
    """
    exe = executable or sys.executable
    if os_name != "posix":
        return '& "%s" "%s" watch' % (exe, watcher)
    return '"%s" "%s" watch' % (exe, watcher)


def bootstrap_attempts_within(records, now_ts, window=BOOTSTRAP_BACKOFF_WINDOW):
    """[C2-④] CYCLE_LOG 의 bootstrap **실기동 시도** 레코드 계수(순수).

    시도 = phase=="bootstrap" AND detail 에 "ok" 키 존재(신규 생성·재주입의 결과 레코드).
    ensure-noop/shadow-noop/kill-switch/backoff 레코드는 "ok" 키가 없어 계수에서 제외된다.
    워처가 즉사를 반복하는 병리(C1류 파스 불능 포함)에서 워치독(10분 주기)이 pane·재주입을
    무한 누적하는 것을 상한(BOOTSTRAP_BACKOFF_MAX회/창)으로 차단하는 판정 입력이다.
    """
    n = 0
    for r in records or []:
        if r.get("phase") != "bootstrap":
            continue
        d = r.get("detail")
        if not isinstance(d, dict) or "ok" not in d:
            continue
        ts = r.get("ts") or 0
        if 0 <= now_ts - ts <= window:
            n += 1
    return n


class _BootstrapLock(object):
    """[C2-⑤] bootstrap 판정→생성 구간 직렬화 — preflight --fix × watchdog 동시 기동 경합 차단.

    _StateLock 동형(flock — Windows 는 상단 shim 의 msvcrt 바이트락으로 접힘) · 락 파일만
    분리한다(STATE_DIR/bootstrap.lock): bootstrap 은 status 조회~pane 생성까지 수 초를
    점유하므로 state.json 락을 쓰면 tick 의 lease 경로를 그 시간만큼 막는다.
    """

    def __init__(self):
        self.fd = None

    def __enter__(self):
        _ensure_state_dir()
        self.fd = os.open(os.path.join(STATE_DIR, "bootstrap.lock"),
                          os.O_RDWR | os.O_CREAT, 0o644)
        fcntl.flock(self.fd, fcntl.LOCK_EX)
        return self

    def __exit__(self, *a):
        try:
            fcntl.flock(self.fd, fcntl.LOCK_UN)
        finally:
            os.close(self.fd)
        return False


def cmd_bootstrap_verifier(args):
    """검증자 전용 pane 확보 + 워처 포그라운드 기동 (게이트6 전제).

    ★pane 안에서 포그라운드로 돌아야 한다 — detach/데몬 spawn 은 feed.reply 가
      self_approval_denied 로 fail-closed 된다(cysd state.rs:1046-1074 실측: 외부 프로세스인데
      어떤 surface 에도 귀속되지 않으면 자기승인으로 간주).
    [C1] 신규 생성은 `new-surface --cmd` 직결 — 워처가 pane 루트 자식(포그라운드)으로 떠
      귀속 계약을 그대로 만족하며, pane 셸 타이핑 주입의 파스 의존(PowerShell 선두 따옴표
      토큰 파스 불능)이 신규 경로에서 사라진다(_watch_cmdline 채택 근거 참조).
      재주입(살아있는 pane 재사용 [C2-⑤])만 send+send-key Return 을 유지한다 — 그 pane 이
      맨 셸 프롬프트(레거시 기동 잔재)일 수 있어 방언 문자열(_watch_cmdline)이 그대로 쓰인다.

    가드 5종(순서 고정):
      [C2-①] kill-switch 선확인(tick 선두와 대칭) → EXIT_KILL no-op(원장 1줄).
      [C2-②] --ensure(자동=워치독 잡) 는 mode()==live 에서만 실기동 — shadow 는
        'shadow-noop' exit 0(원장 1줄·pane 생성 0). 근거: 검증자 **자동** 상주는 live 승격
        후에만 필요하다(S0 shadow 틱은 would_fire 기록뿐 — 발화 0). shadow 관측에 검증자가
        필요하면 GUIDE §3-3 의 **수동 호출(--ensure 없음)** 로 띄운다 — 그 경로는 운영자
        명시 기동이라 현행 유지. 이 게이트가 b218f43 의 'shadow=행동 변화 0' 주장을 사실로
        만든다(종전엔 shadow 에서도 워치독이 pane 을 만들었다).
      [P0-1·C2-③] --ensure 멱등 게이트 — heartbeat 신선 = 독립 noop 충분조건
        (ensure_verifier_noop 참조 · 원장 ensure-noop 1줄).
      [C2-④] 백오프 — 최근 60분 실기동 시도 ≥BOOTSTRAP_BACKOFF_MAX 이면 자동(--ensure)
        기동 skip + escalate 1회(멱등 task_key) + 원장 'bootstrap-backoff' 1줄.
        수동 호출은 백오프 비적용(운영자 명시 복구를 막지 않는다 — 누적 병리의 원천은
        10분 주기 워치독이다).
      [C2-⑤] 살아있는 verifier row 재사용 + 기동 락 — row(exited=false)가 있으면
        new-surface 대신 그 pane 에 재주입. 판정→생성 구간은 _BootstrapLock 으로 원자화.
        중복 재주입은 무해하다(워처 상주 pane 의 주입 텍스트는 stdin sink 가 흡수).
    """
    now_ts = time.time()
    # [C2-①] kill-switch 선확인 — pause 중 pane 생성·주입은 상태 변화라 no-op 가 맞다.
    #   (PAUSED 파일 kill-switch 중엔 워치독 잡이 계속 돌므로 exit 4 가 schedule.error 로
    #   보인다 — pause 는 운영자 개입 상태라 가청이 의도다. `cys pause` 경로는 스케줄 자체가
    #   동결이라 잡이 돌지 않는다.)
    killed, kreason = kill_switch()
    if killed:
        log_append({"ts": now_ts, "cycle_id": None, "phase": "bootstrap",
                    "role": VERIFIER_ROLE, "surface": None,
                    "detail": {"noop": "kill-switch", "reason": kreason}})
        print(json.dumps({"result": "kill-switch", "reason": kreason}, ensure_ascii=False))
        return EXIT_KILL
    ensure = bool(getattr(args, "ensure", False))
    # [C2-②] shadow 에서 --ensure 는 무집행 noop(자동 경로 한정 — 수동 호출은 §3-3 보존).
    if ensure and mode() != MODE_LIVE:
        log_append({"ts": now_ts, "cycle_id": None, "phase": "bootstrap",
                    "role": VERIFIER_ROLE, "surface": None,
                    "detail": {"noop": "shadow", "mode": mode()}})
        print(json.dumps({"result": "shadow-noop", "mode": mode()}, ensure_ascii=False))
        return EXIT_OK
    ensure_why = None
    if ensure:
        noop, why = ensure_verifier_noop(fetch_status(), mtime_of(HEARTBEAT), now_ts)
        if noop:
            log_append({"ts": now_ts, "cycle_id": None, "phase": "bootstrap",
                        "role": VERIFIER_ROLE, "surface": None,
                        "detail": {"ensure_noop": True, "reason": why}})
            print(json.dumps({"result": "ensure-noop", "reason": why}, ensure_ascii=False))
            return EXIT_OK
        ensure_why = why
    watcher = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_cycle_verifier.py")
    if not os.path.exists(watcher):
        print("검증자 스크립트 부재: %s" % watcher, file=sys.stderr)
        return EXIT_ERR
    cmdline = _watch_cmdline(watcher)
    plan = {"new_surface": [CYS, "new-surface", "--role", VERIFIER_ROLE,
                            "--title", "cycle-verifier", "--cwd", PROJECT,
                            "--cmd", cmdline],
            "send": cmdline}
    if args.dry_run:
        print(json.dumps({"result": "dry-run", "plan": plan}, ensure_ascii=False, indent=2))
        return EXIT_OK
    if no_send():
        print(json.dumps({"result": "blocked", "reason": "CYS_AUTOPILOT_NO_SEND=1"},
                         ensure_ascii=False))
        return EXIT_GATE
    with _BootstrapLock():
        # [C2-④] 백오프 — 자동(--ensure) 경로 한정.
        if ensure:
            records, _bad = read_ledger()
            n = bootstrap_attempts_within(records, now_ts)
            if n >= BOOTSTRAP_BACKOFF_MAX:
                log_append({"ts": now_ts, "cycle_id": None, "phase": "bootstrap",
                            "role": VERIFIER_ROLE, "surface": None,
                            "detail": {"noop": "bootstrap-backoff", "attempts_window": n,
                                       "window_secs": BOOTSTRAP_BACKOFF_WINDOW,
                                       "ensure_reason": ensure_why}})
                escalate("[CYCLE-AUTOPILOT] bootstrap-verifier 백오프 — 최근 60분 실기동 "
                         "시도 %d회 이상, 자동 재기동 중단. 워처 즉사 병리 점검 필요"
                         "(CYCLE_LOG phase=bootstrap 레코드·검증자 pane 화면)."
                         % BOOTSTRAP_BACKOFF_MAX,
                         task_key="autopilot-bootstrap-backoff")  # ★I3: 사건 종류별 병합 단위
                print(json.dumps({"result": "bootstrap-backoff", "attempts": n},
                                 ensure_ascii=False))
                return EXIT_GATE
        # [C2-⑤] 살아있는 row 재사용 — 락 획득 **후** 재조회(대기 중 타 경로 생성분 반영).
        row = surface_row(fetch_status(), VERIFIER_ROLE)
        if row is not None:
            ref = row.get("surface_ref")
            rc1, _o, e1 = run([CYS, "send", "--surface", str(ref), cmdline])
            rc2, _o2, e2 = run([CYS, "send-key", "--surface", str(ref), "Return"])
            ok = rc1 == 0 and rc2 == 0
            log_append({"ts": time.time(), "cycle_id": None, "phase": "bootstrap",
                        "role": VERIFIER_ROLE, "surface": ref,
                        "detail": {"ok": ok, "cmd": cmdline, "reused_surface": True,
                                   "ensure_reason": ensure_why,
                                   "err": (e1 + e2).strip()[:200]}})
            print(json.dumps({"result": "bootstrap", "surface": ref, "ok": ok,
                              "reused": True}, ensure_ascii=False))
            return EXIT_OK if ok else EXIT_ERR
        # [C1] 신규 생성 — --cmd 직결(타이핑 주입 없음 · 워처=pane 루트 포그라운드 자식).
        rc, out, err = run(plan["new_surface"])
        if rc != 0:
            log_append({"ts": time.time(), "cycle_id": None, "phase": "bootstrap",
                        "role": VERIFIER_ROLE, "surface": None,
                        "detail": {"ok": False, "cmd": cmdline, "via": "new-surface --cmd",
                                   "ensure_reason": ensure_why, "err": err.strip()[:200]}})
            print("new-surface 실패: %s" % err.strip()[:200], file=sys.stderr)
            return EXIT_ERR
        ref = (out or "").strip().split()[-1] if out.strip() else ""
        if not ref.startswith("surface:"):
            # 파싱 실패여도 pane 은 생성됐을 수 있다 — 시도 레코드("ok" 키)를 남겨 [C2-④]
            # 백오프가 이 병리(생성은 되는데 ref 회수 불능 반복)도 계수하게 한다.
            log_append({"ts": time.time(), "cycle_id": None, "phase": "bootstrap",
                        "role": VERIFIER_ROLE, "surface": None,
                        "detail": {"ok": False, "cmd": cmdline, "via": "new-surface --cmd",
                                   "ensure_reason": ensure_why,
                                   "err": "surface ref 파싱 실패: %r" % (out or "")[:160]}})
            print("surface ref 파싱 실패: %r" % out, file=sys.stderr)
            return EXIT_ERR
        log_append({"ts": time.time(), "cycle_id": None, "phase": "bootstrap",
                    "role": VERIFIER_ROLE, "surface": ref,
                    "detail": {"ok": True, "cmd": cmdline, "via": "new-surface --cmd",
                               "ensure_reason": ensure_why, "err": ""}})
        print(json.dumps({"result": "bootstrap", "surface": ref, "ok": True},
                         ensure_ascii=False))
        return EXIT_OK


# ── self-test ─────────────────────────────────────────────────────────
_MARK = "CONTRACT" + " BLOCK" + " v1 "


def extract_contract_block(path):
    """두 스크립트의 공유 계약 블록 텍스트를 추출(이음매 드리프트 검사용)."""
    start, end = _MARK + "START", _MARK + "END"
    lines, on, buf = open(path, "r", encoding="utf-8").read().splitlines(), False, []
    for ln in lines:
        if not on and start in ln:
            on = True
            continue
        if on and end in ln:
            return "\n".join(buf)
        if on:
            buf.append(ln)
    return None


def _raises(fn):
    """호출이 예외를 올리면 True (계약 위반이 조용히 통과하지 않는지 확인용)."""
    try:
        fn()
    except Exception:  # noqa: BLE001
        return True
    return False


class _T(object):
    def __init__(self):
        self.ok = 0
        self.fail = []

    def check(self, name, cond, extra=""):
        if cond:
            self.ok += 1
            print("  PASS  %s" % name)
        else:
            self.fail.append(name)
            print("  FAIL  %s %s" % (name, extra))


def cmd_self_test(args):
    import tempfile
    t = _T()
    print("== javis_cycle_autopilot.py self-test ==")

    # 1) 동시성 append
    print("[1] 원장 동시 append (O_APPEND + flock + 단일 write)")
    tmpd = tempfile.mkdtemp(prefix="cycautotest-")
    logp = os.path.join(tmpd, "cycle_autopilot_log.jsonl")
    # ★Windows(R3): os.fork 는 POSIX 전용 → 이 케이스만 [SKIP](PASS 아님·나머지 배터리는
    #   전부 실행). 동시성 계약 자체는 POSIX drill(mac CI)이 확증한다 —
    #   javis_state_snapshot T2 선례 동형(블랜킷 skip 금지). hasattr 겹은 fork **부재**가
    #   판정 실체이기 때문(winsim 재현 포함 — nt 에서는 hasattr 이 항상 False 라 동치).
    if os.name == "nt" or not hasattr(os, "fork"):
        print("  [SKIP] 동시 append 는 os.fork(POSIX) 필요 — Windows 미지원(mac CI 가 확증). "
              "나머지 케이스는 실행.")
    else:
        kids, NPROC, NLINE = [], 8, 60
        for i in range(NPROC):
            pid = os.fork()
            if pid == 0:
                try:
                    for j in range(NLINE):
                        log_append({"ts": time.time(), "cycle_id": i * 1000 + j,
                                    "phase": "would_fire",
                                    "role": "w%d" % i, "surface": "surface:%d" % i,
                                    "detail": {"x": "y" * 200}}, path=logp, owned_dir=tmpd)
                finally:
                    os._exit(0)
            kids.append(pid)
        for pid in kids:
            os.waitpid(pid, 0)
        lines = [l for l in open(logp, encoding="utf-8").read().splitlines() if l.strip()]
        parsed, badk = 0, 0
        for l in lines:
            try:
                r = json.loads(l)
            except ValueError:
                continue
            parsed += 1
            if set(r.keys()) != set(LOG_KEYS):
                badk += 1
        t.check("append 라인수 == %d" % (NPROC * NLINE), len(lines) == NPROC * NLINE,
                "실제 %d" % len(lines))
        t.check("전 라인 JSON 파싱", parsed == len(lines), "%d/%d" % (parsed, len(lines)))
        t.check("전 라인 키 == LOG_KEYS", badk == 0, "위반 %d" % badk)

    # 2) 로그 절단
    print("[2] LOG_MAX_BYTES 절단")
    big = os.path.join(tmpd, "big.jsonl")
    log_append({"ts": 1.0, "cycle_id": 1, "phase": "armed", "role": "worker",
                "surface": "surface:1", "detail": {"blob": "z" * 20000}}, path=big, owned_dir=tmpd)
    raw = open(big, "rb").read()
    t.check("4KB 이하 단일 라인", len(raw) <= LOG_MAX_BYTES and raw.count(b"\n") == 1,
            "len=%d" % len(raw))

    # 3) phase 전이 [v2.1 ④]
    print("[3] phase 전이표 (v2.1 의미론)")
    t.check("None→armed 합법", phase_transition_ok(None, "armed"))
    t.check("armed→prenotified 합법", phase_transition_ok("armed", "prenotified"))
    t.check("prenotified→fired 합법", phase_transition_ok("prenotified", "fired"))
    t.check("fired→executor_exited 합법", phase_transition_ok("fired", "executor_exited"))
    t.check("executor_exited→cleared_verified 합법",
            phase_transition_ok("executor_exited", "cleared_verified"))
    t.check("executor_exited→failed_preclear 합법",
            phase_transition_ok("executor_exited", "failed_preclear"))
    t.check("executor_exited→indeterminate 합법",
            phase_transition_ok("executor_exited", "indeterminate"))
    t.check("executor_exited→held_noop 합법", phase_transition_ok("executor_exited", HELD_PHASE))
    t.check("held_noop→armed 불법(종결 재개)", not phase_transition_ok(HELD_PHASE, "armed"))
    t.check("held_noop 진입은 executor_exited 에서만",
            HELD_PHASE in PHASES and PHASE_NEXT[HELD_PHASE] == ()
            and all(not phase_transition_ok(p, HELD_PHASE) for p in PHASES
                    if p != "executor_exited"))
    t.check("HELD_RCS = 송신 0건 84/85", HELD_RCS == (84, 85))
    t.check("HELD_RCS 에 86 없음(clear 후 사후검증 필수)", 86 not in HELD_RCS)
    t.check("모든 비종결 phase→failed 합법",
            all(phase_transition_ok(p, "failed") for p in
                ("armed", "prenotified", "fired", "executor_exited")))
    t.check("fired→cleared_verified 불법(사후검증 건너뛰기)",
            not phase_transition_ok("fired", "cleared_verified"))
    t.check("'cleared' 는 더 이상 phase 가 아니다",
            "cleared" not in PHASES and not phase_transition_ok("fired", "cleared"))
    t.check("cleared_verified→armed 불법(종결 재개)",
            not phase_transition_ok("cleared_verified", "armed"))
    t.check("None→fired 불법", not phase_transition_ok(None, "fired"))
    t.check("SUCCESS_PHASE 만 성공 종결",
            SUCCESS_PHASE == "cleared_verified" and SUCCESS_PHASE in TERMINAL_PHASES
            and HELD_PHASE != SUCCESS_PHASE
            and set(TERMINAL_PHASES) == {"cleared_verified", "failed_preclear",
                                         "indeterminate", "failed", "held_noop"})

    # 4) 측정 — 무효화 부재 규칙
    print("[4] 측정 신선도 = 무효화 부재")
    sess = os.path.join(tmpd, "sess.jsonl")
    open(sess, "w").write("x")
    now_ts = time.time()
    os.utime(sess, (now_ts - 1000, now_ts - 1000))

    def row_of(source, pct, upd, sf=sess, tok=700000):
        return {"role": "worker", "idle_secs": 300, "queue_depth": 0, "status": None,
                "surface_ref": "surface:9",
                "usage": {"source": source, "ctx_pct": pct, "ctx_tokens": tok,
                          "session_file": sf, "updated_at": upd}}
    m = measure(row_of("statusline", 70, now_ts - 900), "worker", now_ts)
    t.check("유휴 노드의 오래된 statusline 은 유효", m["ok"], m.get("reason"))
    t.check("임계 초과 판정", m.get("over_threshold") is True)
    m2 = measure(row_of("transcript", 70, now_ts - 10), "worker", now_ts)
    t.check("source!=statusline → 판정 금지", not m2["ok"], m2.get("reason"))
    m3 = measure(row_of("statusline", 70, now_ts - 5000), "worker", now_ts)
    t.check("보고 이후 세션파일 활동 → 무효화", not m3["ok"], m3.get("reason"))
    m4 = measure(row_of("statusline", 30, now_ts - 900), "worker", now_ts)
    t.check("임계 미만 → over_threshold False", m4["ok"] and not m4["over_threshold"])
    m5 = measure(row_of("statusline", 70, now_ts - 900, sf="/nonexistent/x.jsonl"),
                 "worker", now_ts)
    t.check("session_file 접근 불가 → 판정 금지", not m5["ok"], m5.get("reason"))

    # 5) 게이트 판정표
    print("[5] 개시 안전 게이트 판정표")
    base_row = {"role": "worker", "idle_secs": 300, "queue_depth": 0, "status": None,
                "surface_ref": "surface:9",
                "usage": {"source": "statusline", "ctx_pct": 70, "ctx_tokens": 700000,
                          "session_file": sess, "updated_at": now_ts - 900},
                "ctx_guard": {"phase": "awaiting", "fire_id": "1759112345:9:1"}}

    def ctx_of(**kw):
        c = {"killed": False, "kill_reason": "", "row": dict(base_row),
             "owner_active_mtime": None, "heartbeat_mtime": now_ts - 10,
             "cycle_agent_procs": 0,
             "ledger": {"cycles": 0, "last_terminal_phase": None, "last_terminal_ts": None,
                        "incomplete": False, "corrupt": False},
             "lease_free": True}
        c["measure"] = measure(c["row"], "worker", now_ts)
        for k, v in kw.items():
            if k == "row_patch":
                c["row"].update(v)
                c["measure"] = measure(c["row"], "worker", now_ts)
            else:
                c[k] = v
        return c

    v = evaluate_gates("worker", ctx_of(), now_ts)
    t.check("기준선(부트스트랩): 전 게이트 통과", v["pass"], v["reason"])
    v = evaluate_gates("worker", ctx_of(killed=True, kill_reason="PAUSED"), now_ts)
    t.check("kill-switch → exit 4", (not v["pass"]) and v["exit"] == EXIT_KILL)
    v = evaluate_gates("worker", ctx_of(row_patch={"idle_secs": 30}), now_ts)
    t.check("worker idle 30s(<60) → skip", not v["pass"])
    v = evaluate_gates("master", ctx_of(row_patch={"idle_secs": 100, "role": "master"}), now_ts)
    t.check("master idle 100s(<180) → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(row_patch={"idle_secs": 300, "queue_depth": 3}), now_ts)
    t.check("queue_depth>0 → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(row_patch={"status": {"state": "working"}}), now_ts)
    t.check("자기보고 working → 보수적 skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(owner_active_mtime=now_ts - 60), now_ts)
    t.check("OWNER_ACTIVE 1분 전 → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(owner_active_mtime=now_ts - 1200), now_ts)
    t.check("OWNER_ACTIVE 20분 전 → 통과", v["pass"], v["reason"])
    v = evaluate_gates("worker", ctx_of(heartbeat_mtime=now_ts - 200), now_ts)
    t.check("verifier heartbeat 200s → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(heartbeat_mtime=None), now_ts)
    t.check("verifier heartbeat 부재 → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(cycle_agent_procs=1), now_ts)
    t.check("procs cycle-agent 1건 → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(lease_free=False), now_ts)
    t.check("lease 점유 → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(ledger={"cycles": 2, "last_terminal_phase": SUCCESS_PHASE,
                                                "last_terminal_ts": now_ts - 100,
                                                "incomplete": False, "corrupt": False}), now_ts)
    t.check("쿨다운 100s(<1200) → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(ledger={"cycles": 2, "last_terminal_phase": SUCCESS_PHASE,
                                                "last_terminal_ts": now_ts - 1500,
                                                "incomplete": False, "corrupt": False}), now_ts)
    t.check("쿨다운 1500s → 통과", v["pass"], v["reason"])
    for bad_phase in ("failed", "failed_preclear", "indeterminate"):
        v = evaluate_gates("worker", ctx_of(ledger={"cycles": 2,
                                                    "last_terminal_phase": bad_phase,
                                                    "last_terminal_ts": now_ts - 9999,
                                                    "incomplete": False, "corrupt": False}), now_ts)
        t.check("직전 %s → 발화 금지(짝짓기)" % bad_phase, not v["pass"])

    # 5-b) [R2-C] reset 해제 분기 직접 회귀 4검체
    print("[5-b] reset 짝짓기 해제 분기 (RESET_COOLDOWN_SECS=%.0f)" % RESET_COOLDOWN_SECS)
    FAIL_TS = now_ts - 9999

    def led_reset(reset_ts, last_ts=FAIL_TS, phase="failed_preclear"):
        d = {"cycles": 2, "last_terminal_phase": phase, "last_terminal_ts": last_ts,
             "incomplete": False, "corrupt": False}
        if reset_ts is not None:
            d["last_reset_ts"] = reset_ts
        return d
    v = evaluate_gates("worker", ctx_of(ledger=led_reset(None)), now_ts)
    t.check("① reset 전(실패 종결만) → 발화 금지", not v["pass"], v["reason"])
    v = evaluate_gates("worker", ctx_of(ledger=led_reset(now_ts - 179)), now_ts)
    t.check("② reset + 179s → 아직 금지(쿨다운 미충족)", not v["pass"], v["reason"])
    v = evaluate_gates("worker", ctx_of(ledger=led_reset(now_ts - 180)), now_ts)
    t.check("③ reset + 180s → 통과", v["pass"], v["reason"])
    v = evaluate_gates("worker",
                       ctx_of(ledger=led_reset(now_ts - 600, last_ts=now_ts - 300)), now_ts)
    t.check("④ reset 후 다음 실패 terminal 기록 → 재잠금(자동 재시도 루프 없음)",
            not v["pass"], v["reason"])
    v = evaluate_gates("worker",
                       ctx_of(ledger=led_reset(FAIL_TS - 1, last_ts=FAIL_TS)), now_ts)
    t.check("  reset 이 종결보다 **과거**면 해제 아님", not v["pass"], v["reason"])
    v = evaluate_gates("worker",
                       ctx_of(ledger=led_reset(now_ts - 10, last_ts=now_ts - 1500,
                                               phase=SUCCESS_PHASE)), now_ts)
    t.check("  성공 종결에는 reset 분기가 개입하지 않음(정상 쿨다운 경로)", v["pass"], v["reason"])
    lvr = ledger_view([{"ts": 100, "cycle_id": 1, "phase": "failed_preclear", "role": "worker"},
                       {"ts": 300, "cycle_id": None, "phase": "reset", "role": "worker"}],
                      "worker", 0)
    t.check("  원장의 reset 레코드가 last_reset_ts 로 집계(사이클로는 미계상)",
            lvr["last_reset_ts"] == 300 and lvr["cycles"] == 1 and not lvr["incomplete"])
    v = evaluate_gates("worker", ctx_of(ledger={"cycles": 1, "incomplete": True,
                                                "incomplete_cycle": 7, "corrupt": False}), now_ts)
    t.check("원장 미완결 → exit 5", (not v["pass"]) and v["exit"] == EXIT_LEDGER)
    v = evaluate_gates("worker", ctx_of(ledger={"cycles": 1, "corrupt": True}), now_ts)
    t.check("원장 손상 → exit 5", (not v["pass"]) and v["exit"] == EXIT_LEDGER)
    v = evaluate_gates("worker", ctx_of(row=None), now_ts)
    t.check("대상 surface 부재 → skip", not v["pass"])
    # ★(0.14.42 · clear 가드 v3) 게이트 3 = 미해결 발화(데몬 가드) — 자체 임계 비교 없음 · 부재는 fail-closed.
    g3 = lambda v: next(x for x in v["gates"] if x["id"] == 3)
    v = evaluate_gates("worker", ctx_of(row_patch={"ctx_guard": None}), now_ts)
    t.check("★[가드 v3] ctx_guard 부재(구 데몬) → 게이트 3 실패(fail-closed)", not v["pass"] and not g3(v)["ok"], v["reason"])
    v = evaluate_gates("worker", ctx_of(row_patch={"ctx_guard": {"phase": "free", "fire_id": "1759112345:9:1"}}), now_ts)
    t.check("★[가드 v3] 발화 없음(phase=free) → skip — 자체 임계 70≥60 이어도 개시하지 않는다", not v["pass"] and not g3(v)["ok"])
    v = evaluate_gates("worker", ctx_of(row_patch={"ctx_guard": {"phase": "measuring", "fire_id": "1759112345:9:1"}}), now_ts)
    t.check("★[가드 v3] 사이클 뒤 재는 창(phase=measuring) → skip", not v["pass"])
    v = evaluate_gates("worker", ctx_of(row_patch={"ctx_guard": {"phase": "awaiting", "fire_id": None}}), now_ts)
    t.check("★[가드 v3] fire_id 결측 → skip(결측은 값이 아니다)", not v["pass"])
    v = evaluate_gates("worker", ctx_of(row_patch={"usage": {"source": "statusline", "ctx_pct": 30, "ctx_tokens": 1,
                                                             "session_file": sess, "updated_at": now_ts - 900}}), now_ts)
    t.check("★[가드 v3] 관측 30%(자체 임계 미만)여도 가드 발화면 개시 — 자체 임계는 게이트 입력이 아니다", v["pass"], v["reason"])
    v = evaluate_gates("worker", ctx_of(ledger={"cycles": 2, "last_terminal_phase": SUCCESS_PHASE,
                                                "last_terminal_ts": now_ts - 1500, "incomplete": False, "corrupt": False,
                                                "fires_executed": {"1759112345:9:1"}}), now_ts)
    t.check("★[가드 v3] 같은 fire_id 가 이미 집행됨 → skip(같은 통보 이중 집행 금지)", not v["pass"] and not g3(v)["ok"])
    fx_recs = [
        {"ts": 1.0, "cycle_id": 11, "phase": "armed", "role": "worker", "detail": {"fire_id": "G:9:1"}},
        {"ts": 2.0, "cycle_id": 11, "phase": SUCCESS_PHASE, "role": "worker", "detail": {}},
        {"ts": 3.0, "cycle_id": 12, "phase": "armed", "role": "worker", "detail": {"fire_id": "G:9:2"}},
        {"ts": 4.0, "cycle_id": 12, "phase": HELD_PHASE, "role": "worker", "detail": {"child_rc": 84}},
        {"ts": 5.0, "cycle_id": 13, "phase": "armed", "role": "worker", "detail": {"fire_id": "G:9:3"}},
        {"ts": 6.0, "cycle_id": 13, "phase": "failed", "role": "worker", "detail": {}},
        # ★(RR1-ROLE-3) rc 88(다른 집행자 진행 중)도 보류 종결 — 그 통보가 미해결이면 같은 fire_id 를 다시 집행한다.
        {"ts": 7.0, "cycle_id": 14, "phase": "armed", "role": "worker", "detail": {"fire_id": "G:9:4"}},
        {"ts": 8.0, "cycle_id": 14, "phase": HELD_PHASE, "role": "worker", "detail": {"child_rc": 88, "skipped": True}},
    ]
    fx_view = ledger_view(fx_recs, "worker", 0)
    t.check("★[가드 v3] 원장 집행 발화 = 비보류 종결 사이클의 fire_id(보류·rc 88 진행 중은 같은 통보 재시도 허용)",
            fx_view["fires_executed"] == {"G:9:1", "G:9:3"}, str(fx_view["fires_executed"]))
    v = evaluate_gates("worker", ctx_of(row_patch={"usage": {"source": "rollout:heuristic",
                                                             "ctx_pct": 90, "ctx_tokens": 1,
                                                             "session_file": sess,
                                                             "updated_at": now_ts}}), now_ts)
    t.check("비-statusline 측정 → skip", not v["pass"])

    # 5-c) 비파괴 보류는 감쇠 재시도 — reset 우선·지수 쿨다운·구조적 보류만 상한.
    print("[5-c] held_noop 재시도 게이트")
    t.check("held 재시도 상수: 300s·구조 하드 상한 3회·비구조 통지 주기 3회·최대 1200s",
            HELD_RETRY_COOLDOWN_SECS == 300.0 and HELD_RETRY_MAX == 3
            and globals().get("HELD_NOTIFY_EVERY") == 3
            and COOLDOWN_SECS == 1200)
    held_notify_fn = globals().get("held_notify_due")
    for streak, expected in ((1, True), (2, False), (3, True), (4, False),
                             (6, True), (0, False), (-1, False), (9, True)):
        actual = held_notify_fn(streak) if callable(held_notify_fn) else None
        t.check("held_notify_due(%d) → %s" % (streak, expected),
                callable(held_notify_fn) and actual is expected,
                "실제 %r (심볼 부재도 FAIL)" % actual)
    from unittest.mock import patch
    notify_split_name = "HELD_NOTIFY_EVERY=2: held_notify_due(2)=True·(3)=False"
    gate_split_name = "HELD_NOTIFY_EVERY=2: 구조 보류 3회는 게이트5 차단 유지"
    retry_split_name = "HELD_RETRY_MAX=5: held_notify_due(3)=True 유지"
    if callable(held_notify_fn) and globals().get("HELD_NOTIFY_EVERY") is not None:
        with patch.dict(globals(), {"HELD_NOTIFY_EVERY": 2}):
            t.check(notify_split_name,
                    held_notify_fn(2) is True and held_notify_fn(3) is False)
            split_led = {"cycles": 3, "last_terminal_phase": HELD_PHASE, "held_streak": 3,
                         "held_structural_streak": 3, "last_terminal_ts": now_ts - 1200,
                         "incomplete": False, "corrupt": False}
            v = evaluate_gates("worker", ctx_of(ledger=split_led), now_ts)
            gate5 = next(g for g in v["gates"] if g["id"] == 5)
            t.check(gate_split_name,
                    not v["pass"] and not gate5["ok"] and gate5.get("held_limit") is True,
                    gate5["detail"])
        with patch.dict(globals(), {"HELD_RETRY_MAX": 5}):
            t.check(retry_split_name, held_notify_fn(3) is True)
    else:
        for name in (notify_split_name, gate_split_name, retry_split_name):
            t.check(name, False, "심볼 부재")
    held_cooldown_fn = globals().get("held_cooldown_secs")
    for streak, expected in ((1, 300), (2, 600), (3, 1200), (4, 1200),
                             (0, 300), (-1, 300)):
        actual = held_cooldown_fn(streak) if callable(held_cooldown_fn) else None
        t.check("held_cooldown_secs(%d) → %ds" % (streak, expected),
                callable(held_cooldown_fn) and actual == expected,
                "실제 %r (심볼 부재도 FAIL)" % actual)
    held_led = {"cycles": 1, "last_terminal_phase": HELD_PHASE, "held_streak": 1,
                "held_structural_streak": 0,
                "last_terminal_ts": now_ts - HELD_RETRY_COOLDOWN_SECS + 1,
                "incomplete": False, "corrupt": False}
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("held + 299s → 게이트5 차단",
            not v["pass"] and not next(g for g in v["gates"] if g["id"] == 5)["ok"])
    held_led["last_terminal_ts"] = now_ts - HELD_RETRY_COOLDOWN_SECS
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("held + 300s → 게이트5 통과", v["pass"], v["reason"])
    held_led.update({"cycles": 3, "held_streak": 3,
                     "last_terminal_ts": now_ts - 1200})
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("비구조 연속 보류 3회 + 1200s → 통과(reset 불필요)",
            v["pass"] and not any(g.get("held_limit") for g in v["gates"]),
            v["reason"])
    for streak, elapsed, expected_ok, cooldown in ((2, 599, False, 600),
                                                  (2, 600, True, 600),
                                                  (5, 1199, False, 1200),
                                                  (5, 1200, True, 1200)):
        held_led.update({"cycles": streak, "held_streak": streak,
                         "last_terminal_ts": now_ts - elapsed})
        v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
        gate5 = next(g for g in v["gates"] if g["id"] == 5)
        t.check("held 연속 %d회 + %ds → 게이트5 %s(필요 %ds)"
                % (streak, elapsed, "통과" if expected_ok else "차단", cooldown),
                v["pass"] is expected_ok and gate5["ok"] is expected_ok
                and not gate5.get("held_limit")
                and "필요 %ds" % cooldown in gate5["detail"]
                and "연속 %d회" % streak in gate5["detail"], gate5["detail"])
    held_led.update({"cycles": 10, "held_streak": 10,
                     "last_terminal_ts": now_ts - 1200})
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("비구조 연속 보류 10회 + 1200s → 통과(하드 정지 없음)",
            v["pass"] and not any(g.get("held_limit") for g in v["gates"]),
            v["reason"])
    held_led.update({"cycles": 3, "held_streak": 3, "held_structural_streak": 3})
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    gate5 = next(g for g in v["gates"] if g["id"] == 5)
    t.check("구조적 보류 3회 → 게이트5 차단 + held_limit + 데몬/reset 진단",
            not v["pass"] and not gate5["ok"] and gate5.get("held_limit") is True
            and all(word in gate5["detail"] for word in ("구조적 보류", "데몬", "reset")),
            gate5["detail"])
    held_led["last_reset_ts"] = now_ts - RESET_COOLDOWN_SECS + 1
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("held 상한 뒤 reset + 179s → reset 쿨다운 차단",
            not v["pass"] and not any(g.get("held_limit") for g in v["gates"]))
    held_led["last_reset_ts"] = now_ts - RESET_COOLDOWN_SECS
    v = evaluate_gates("worker", ctx_of(ledger=held_led), now_ts)
    t.check("held 상한 뒤 reset + 180s → 통과", v["pass"], v["reason"])

    # 5-d) 순수 분류·실측 파서 — 새 심볼이 없어도 이 검체만 FAIL, 뒤 검체는 계속 실행.
    print("[5-d] held 분류·residual_window 실측 파싱")
    t.check("QUIET_UNREPORTED_DIAG 기계 토큰 고정",
            globals().get("QUIET_UNREPORTED_DIAG") == "quiet_secs_unreported")
    t.check("GATE_MODAL_DIAG 기계 토큰 고정 · 구조적 토큰과 다름",
            globals().get("GATE_MODAL_DIAG") == "gate_or_modal_foreground"
            and globals().get("GATE_MODAL_DIAG") != globals().get("QUIET_UNREPORTED_DIAG"))
    keys_sent_markers = globals().get("KEYS_SENT_MARKERS")
    t.check("KEYS_SENT_MARKERS: clear_cmd 무관 튜플·선행 C-u/입력 버퍼 문면",
            isinstance(keys_sent_markers, tuple)
            and "C-u 1건은 선행 송신됨" in keys_sent_markers
            and "[cycle 5/7] 입력 버퍼 정리 + '" in keys_sent_markers
            and all(isinstance(marker, str) and "/clear" not in marker and "/new" not in marker
                    for marker in keys_sent_markers),
            "실제 %r (심볼 부재도 FAIL)" % (keys_sent_markers,))
    held_classify_fn = globals().get("held_classify")
    for label, rc, tail, expected in (
            ("rc84 구조", 84, "[diag=quiet_secs_unreported]",
             {"structural": True, "alive_evidence": None, "keys_sent": "0건"}),
            ("rc84 비구조", 84, "대상이 유휴 대기 창 내내 턴 중",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 guard retry exhausted", 84, "cycle_clear_guard_retry_exhausted [diag=guard_retry_exhausted]",
             {"structural": False,
              "alive_evidence": "rc84: 유휴 관측 뒤 쓰기 전 가드 3회 거부(clear 송신 0건; 지속 바쁨·현재 생존 근거 아님)",
              "keys_sent": "0건"}),
            ("rc84 guard marker suffix is not exact", 84, "[diag=guard_retry_exhausted_x]",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 guard marker prefix is not exact", 84, "[diag=x_guard_retry_exhausted]",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 structural still wins over guard marker", 84, "[diag=quiet_secs_unreported] [diag=guard_retry_exhausted]",
             {"structural": True, "alive_evidence": None, "keys_sent": "0건"}),
            ("rc85 does not consume guard marker", 85, "[diag=guard_retry_exhausted]",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지", "keys_sent": "0건"}),
            ("rc84 관문·모달 전경", 84, "…[diag=gate_or_modal_foreground]…",
             {"structural": False,
              "alive_evidence": "rc84: 관문·모달 전경으로 보류(사람이 1회 통과해야 한다)",
              "keys_sent": "0건"}),
            ("rc84 관문·모달 접미 변형", 84, "[diag=gate_or_modal_foreground_x]",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 두 토큰 동시", 84,
             "[diag=quiet_secs_unreported] [diag=gate_or_modal_foreground]",
             {"structural": True, "alive_evidence": None, "keys_sent": "0건"}),
            ("rc85 키 송신 없음", 85, "[diag=quiet_secs_unreported] 사람 초안 감지",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지",
              "keys_sent": "0건"}),
            ("rc85 타이핑 가드", 85, "[cycle 5/7] 입력 버퍼 정리 + '/clear'\n",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지",
              "keys_sent": "C-u 1건(타이핑 가드 거부 경로)"}),
            ("rc84 대괄호 없음", 84, "quiet_secs_unreported",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 접미 변형", 84, "[diag=quiet_secs_unreported_x]",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc84 접두 변형", 84, "[diag=x_quiet_secs_unreported]",
             {"structural": False,
              "alive_evidence": "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)",
              "keys_sent": "0건"}),
            ("rc85 타이핑 가드 /new", 85, "[cycle 5/7] 입력 버퍼 정리 + '/new'\n",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지",
              "keys_sent": "C-u 1건(타이핑 가드 거부 경로)"}),
            ("rc85 러스트 거부 문면", 85,
             "error: cycle-human-draft: clear 송신 거부(C-u 1건은 선행 송신됨): 데몬이 사람 입력을 감지했다",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지",
              "keys_sent": "C-u 1건(타이핑 가드 거부 경로)"}),
            ("rc85 키 송신 없음(문면 무관)", 85, "사람 초안 감지",
             {"structural": False, "alive_evidence": "rc85: 사람 초안·입력 감지",
              "keys_sent": "0건"})):
        actual = held_classify_fn(rc, tail) if callable(held_classify_fn) else None
        t.check("held_classify: %s" % label,
                callable(held_classify_fn) and isinstance(actual, dict)
                and actual == expected and actual.get("structural") is expected["structural"],
                "실제 %r (심볼 부재도 FAIL)" % actual)
    residual_re = globals().get("RESIDUAL_WINDOW_RE")
    t.check("RESIDUAL_WINDOW_RE: 소수 초 기계 토큰 정규식",
            getattr(residual_re, "pattern", None) == r"residual_window=(\d+\.\d+)s"
            and callable(getattr(residual_re, "finditer", None)))
    residual_parse_fn = globals().get("parse_residual_window")
    for label, text, expected in (
            ("여러 줄의 마지막 매치 → 12.3",
             "앞 residual_window=3.4s 뒤\n앞 residual_window=12.3s 뒤", 12.3),
            ("실측 없음 → None", "[cycle] 실측 없음\n", None)):
        actual = residual_parse_fn(text) if callable(residual_parse_fn) else None
        t.check("parse_residual_window: %s" % label,
                callable(residual_parse_fn) and actual == expected
                and (expected is None or isinstance(actual, float)),
                "실제 %r (심볼 부재도 FAIL)" % actual)

    # 6) 원장 뷰
    print("[6] 원장 뷰(짝짓기 입력)")
    recs = [{"ts": 100, "cycle_id": 1, "phase": "armed", "role": "worker"},
            {"ts": 200, "cycle_id": 1, "phase": SUCCESS_PHASE, "role": "worker"},
            {"ts": 300, "cycle_id": 2, "phase": "armed", "role": "worker"}]
    lv = ledger_view(recs, "worker", 0)
    t.check("최근 사이클 미완결 감지", lv["incomplete"] and lv["incomplete_cycle"] == 2)
    lv2 = ledger_view(recs[:2], "worker", 0)
    t.check("완결 사이클 → last_terminal=cleared_verified",
            lv2["last_terminal_phase"] == SUCCESS_PHASE and lv2["last_terminal_ts"] == 200)
    lv2b = ledger_view([{"ts": 10, "cycle_id": 3, "phase": "fired", "role": "worker"},
                        {"ts": 20, "cycle_id": 3, "phase": "executor_exited", "role": "worker"}],
                       "worker", 0)
    t.check("executor_exited 는 종결이 아니다 → incomplete", lv2b["incomplete"])
    lv3 = ledger_view([{"ts": 1, "cycle_id": 9, "phase": "would_fire", "role": "worker"}],
                      "worker", 0)
    t.check("would_fire 는 사이클로 세지 않음", lv3["cycles"] == 0 and not lv3["incomplete"])
    lv4 = ledger_view(recs, "master", 0)
    t.check("타 역할 레코드는 무관", lv4["cycles"] == 0)
    lv5 = ledger_view([], "worker", 3)
    t.check("bad_lines>0 → corrupt", lv5["corrupt"])
    held_recs = [{"ts": 100, "cycle_id": 1, "phase": HELD_PHASE, "role": "worker"},
                 {"ts": 190, "cycle_id": 2, "phase": "executor_exited", "role": "worker"},
                 {"ts": 200, "cycle_id": 2, "phase": HELD_PHASE, "role": "worker"},
                 {"ts": 201, "cycle_id": 2, "phase": "quiesce_release", "role": "worker"},
                 {"ts": 300, "cycle_id": 3, "phase": SUCCESS_PHASE, "role": "master"}]
    lvh = ledger_view(held_recs, "worker", 0)
    t.check("held_streak: 보류 2회(보조 phase·타 역할 제외)",
            lvh["held_streak"] == 2 and not lvh["incomplete"]
            and lvh["last_terminal_phase"] == HELD_PHASE)
    held_recs.append({"ts": 400, "cycle_id": 4, "phase": SUCCESS_PHASE, "role": "worker"})
    t.check("held_streak: 보류 2회 뒤 cleared_verified → 0",
            ledger_view(held_recs, "worker", 0)["held_streak"] == 0)
    held_recs.append({"ts": 500, "cycle_id": 5, "phase": HELD_PHASE, "role": "worker"})
    t.check("held_streak: 성공 뒤 보류는 새 연속 1회",
            ledger_view(held_recs, "worker", 0)["held_streak"] == 1)
    for reset_ts, expected in ((150, 1), (200, 1), (250, 0)):
        reset_recs = held_recs[:5] + [{"ts": reset_ts, "cycle_id": None,
                                      "phase": "reset", "role": "worker"}]
        t.check("held_streak: reset ts=%d 경계 → %d" % (reset_ts, expected),
                ledger_view(reset_recs, "worker", 0)["held_streak"] == expected)
    incomplete_held = held_recs[:5] + [{"ts": 400, "cycle_id": 4,
                                       "phase": "armed", "role": "worker"}]
    lvh = ledger_view(incomplete_held, "worker", 0)
    t.check("held_streak: 최신 미완결은 보류로 세지 않음",
            lvh["incomplete"] and lvh["held_streak"] == 0)
    latest_terminal = held_recs[:5] + [{"ts": 202, "cycle_id": 2,
                                       "phase": "failed", "role": "worker"}]
    t.check("held_streak: 같은 cycle 의 최신 종결만 채택",
            ledger_view(list(reversed(latest_terminal)), "worker", 0)["held_streak"] == 0)
    latest_terminal[-1]["ts"] = 200
    lvh = ledger_view(latest_terminal, "worker", 0)
    t.check("held_streak: 종결 ts 동률은 원장 뒤쪽 기록 우선",
            lvh["last_terminal_phase"] == "failed" and lvh["held_streak"] == 0)
    structural_recs = [
        {"ts": 100, "cycle_id": 1, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 84, "structural": True}},
        {"ts": 200, "cycle_id": 2, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 85, "structural": False}},
        {"ts": 300, "cycle_id": 3, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 84, "structural": True}}]
    lvs = ledger_view(structural_recs, "worker", 0)
    t.check("held_structural_streak: [84 구조][85][84 구조] → (3,2)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (3, 2))
    success_recs = structural_recs + [
        {"ts": 400, "cycle_id": 4, "phase": SUCCESS_PHASE, "role": "worker"}]
    lvs = ledger_view(success_recs, "worker", 0)
    t.check("held_structural_streak: 성공으로 보류 구간 단절 → (0,0)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (0, 0))
    success_recs.append(
        {"ts": 500, "cycle_id": 5, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 84, "structural": True}})
    lvs = ledger_view(success_recs, "worker", 0)
    t.check("held_structural_streak: 성공 뒤 구조 보류 1회 → (1,1)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (1, 1))
    lvs = ledger_view(structural_recs + [
        {"ts": 400, "cycle_id": 4, "phase": "failed", "role": "worker"}], "worker", 0)
    t.check("held_structural_streak: failed 로 보류 구간 단절 → (0,0)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (0, 0))
    lvs = ledger_view(structural_recs + [
        {"ts": 400, "cycle_id": None, "phase": "reset", "role": "worker"}], "worker", 0)
    t.check("held_structural_streak: reset 뒤 → (0,0)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (0, 0))
    lvs = ledger_view(structural_recs[:1] + [
        {"ts": 200, "cycle_id": 2, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 84, "structural": 1}},
        {"ts": 300, "cycle_id": 3, "phase": "held_noop", "role": "worker",
         "detail": {"rc": 84, "structural": "true"}}], "worker", 0)
    t.check("held_structural_streak: structural is True 만 집계(1·문자열 제외)",
            (lvs.get("held_streak"), lvs.get("held_structural_streak")) == (3, 1))

    # 7) argv·저장세트 계약 — [R2-A] 대상 surface 기준 파생
    print("[7] save-file 대상 surface 파생 + argv 계약")

    def norow(role, cwd, sid=9):
        return {"role": role, "surface_id": sid, "live_cwd": cwd, "cwd": cwd,
                "surface_ref": "surface:%d" % sid}

    # 7-a) node_round_dir — save-state.sh 동형 상향탐색 (tmpdir 픽스처 실디렉터리 대조)
    #   [픽스처] 실HOME(~/_round 존재 여부)에 걸면 기계마다 PASS/FAIL 이 갈린다(환경 의존
    #   FAIL 2건의 원천) — tmpd 안에 가짜 홈·프로젝트를 만들어 결정론화한다. 로직 무변경.
    FHOME = os.path.join(tmpd, "home")
    FPROJ = os.path.join(FHOME, "Desktop", "CYSjavis")
    os.makedirs(os.path.join(FHOME, "_round"))
    os.makedirs(os.path.join(FPROJ, "_round"))
    rd, how = node_round_dir(FHOME)
    t.check("cwd=홈 → 홈 _round 정본 (save-state.sh 동형)",
            rd == os.path.join(FHOME, "_round") and how == "cwd-ascend", "%s/%s" % (rd, how))
    rd2, how2 = node_round_dir(FPROJ)
    t.check("cwd=프로젝트 → 프로젝트 _round",
            rd2 == os.path.join(FPROJ, "_round") and how2 == "cwd-ascend",
            str(rd2))
    deep = os.path.join(tmpd, "a", "b", "c")
    os.makedirs(os.path.join(tmpd, "a", "_round"))
    os.makedirs(deep)
    rd3, _h3 = node_round_dir(deep)
    t.check("깊은 하위에서 상향탐색으로 조상 _round 발견",
            rd3 == os.path.join(tmpd, "a", "_round"), str(rd3))
    rd4, how4 = node_round_dir("relative/not/abs")
    t.check("상대경로는 상향탐색 안 함(무한루프 방지)", how4 != "cwd-ascend")
    rd5, how5 = node_round_dir("/nonexistent-xyz", cys_root=tmpd)
    t.check("_round 도 ACTIVE_PROJECT 도 없으면 None", rd5 is None and how5 == "none")
    ap_root = os.path.join(tmpd, "aproot")
    os.makedirs(os.path.join(ap_root, "_round"))
    open(os.path.join(ap_root, "_round", "ACTIVE_PROJECT"), "w").write(
        os.path.join(tmpd, "a") + "\n")
    rd6, how6 = node_round_dir("/nonexistent-xyz", cys_root=ap_root)
    t.check("ACTIVE_PROJECT 폴백 동작",
            rd6 == os.path.join(tmpd, "a", "_round") and how6 == "active-project", str(rd6))

    # 7-b) R2 핀 — **팩 round/ 가 없을 때의 폴백 계층**: master cwd=홈이면 홈 _round 가 나온다.
    #   [결재 7ⓐ·15 이후] packdir="/PK" 는 round/ 가 실재하지 않는 경로라 팩 1순위를 건너뛰고
    #   cwd-ascend 폴백을 탄다 — 이 핀은 이제 '폴백 계층이 살아 있다'를 고정한다(1순위는 7-b2).
    sfr_m = resolve_save_files("master", norow("master", FHOME, 198), packdir="/PK")
    t.check("★[R2-A] master(cwd=홈) save-file = 홈 _round 정본",
            sfr_m["files"] == [os.path.join(FHOME, "_round", "SESSION_STATE.md"),
                               "/PK/round/MASTER_TODO.md"], str(sfr_m["files"]))
    t.check("★[R2-A] 전역 PROJECT 에 결박되지 않음",
            os.path.join(PROJECT, "_round", "SESSION_STATE.md") not in sfr_m["files"],
            str(sfr_m["files"]))
    t.check("파생 출처가 기록됨(cwd·round_dir·how·fallback)",
            sfr_m["cwd"] == FHOME and sfr_m["how"] == "cwd-ascend"
            and sfr_m["fallback"] is False and sfr_m["cwd_source"] == "status.live_cwd")
    sfr_mp = resolve_save_files("master", norow("master", FPROJ, 198), packdir="/PK")
    t.check("master(cwd=프로젝트) 는 프로젝트 정본",
            sfr_mp["files"][0] == os.path.join(FPROJ, "_round", "SESSION_STATE.md"),
            str(sfr_mp["files"]))
    sfr_w = resolve_save_files("worker", norow("worker", FPROJ), packdir="/PK")
    t.check("worker save-file 단독 WORKER_TODO.md(round_dir 무관)",
            sfr_w["files"] == ["/PK/round/WORKER_TODO.md"], str(sfr_w["files"]))
    t.check("reviewer-codex → REVIEWER_CODEX_TODO.md",
            resolve_save_files("reviewer-codex", norow("reviewer-codex", FHOME),
                               packdir="/PK")["files"] == ["/PK/round/REVIEWER_CODEX_TODO.md"])

    # 7-b2) ★[결재 7ⓐ·15] 미끼 `_round` 존재 회귀 — 이 버그가 오래 산 이유는 위 핀들이
    #   전부 '팩 round/ 부재' 픽스처였기 때문이다. 실기 형상을 그대로 재현한다: cwd(홈)에
    #   SESSION_STATE.md 가 **없는** `_round`(미끼 — .state_log 만 있음)가 있고, 팩 round/ 는 실재.
    BAITHOME = os.path.join(tmpd, "baithome")
    os.makedirs(os.path.join(BAITHOME, "_round"))
    open(os.path.join(BAITHOME, "_round", ".state_log"), "w").write("bait\n")
    BAITPACK = os.path.join(tmpd, "baitpack")
    os.makedirs(os.path.join(BAITPACK, "round"))
    sfr_bait = resolve_save_files("master", norow("master", BAITHOME, 198), packdir=BAITPACK)
    t.check("★[7ⓐ] 미끼 _round 가 있어도 master SESSION_STATE = 팩 round 정본",
            sfr_bait["files"] == [os.path.join(BAITPACK, "round", "SESSION_STATE.md"),
                                  os.path.join(BAITPACK, "round", "MASTER_TODO.md")]
            and sfr_bait["how"] == "pack-round" and sfr_bait["fallback"] is False,
            str(sfr_bait))
    t.check("★[7ⓐ] 미끼 경로는 lease 에 들어가지 않는다",
            os.path.join(BAITHOME, "_round", "SESSION_STATE.md") not in sfr_bait["files"],
            str(sfr_bait["files"]))
    t.check("★[7ⓐ] 음성 대조: node_round_dir 단독은 여전히 미끼를 고른다(폴백 계층 거동 불변)",
            node_round_dir(BAITHOME)[0] == os.path.join(BAITHOME, "_round"))
    # 7-b3) ★[결재 7ⓒ] 재개 문면 = lease 실제 경로(하드코딩 `_round/SESSION_STATE.md` 아님)
    argv_bait = build_cycle_agent_argv("master", 7654321, sfr_bait["files"])
    rt_bait = argv_bait[argv_bait.index("--resume-text") + 1]
    t.check("★[7ⓒ] resume-text 가 해소된 SESSION_STATE 절대경로를 싣는다",
            os.path.join(BAITPACK, "round", "SESSION_STATE.md") in rt_bait, rt_bait)
    t.check("★[7ⓒ] resume-text 에 하드코딩 '_round/SESSION_STATE.md' 없음",
            "_round/SESSION_STATE.md" not in rt_bait, rt_bait)
    t.check("★[7ⓒ] nonce 접미 형식 불변((nonce=...) 정확 문양)",
            rt_bait.endswith("(nonce=%s)" % nonce_for(7654321)), rt_bait)

    # 7-c) cwd 해석 실패 → 팩 정본(pack/round) 폴백 + fallback 플래그 [R2 유령 lease 수리·안A]
    #   [픽스처] CYS_ROOT 를 _round 없는 tmpdir 로 못 박아 실HOME ACTIVE_PROJECT 폴백을
    #   차단(해석 실패 분기의 결정론화). [c] 팩의 round/ 는 **일부러 만들지 않는다** —
    #   폴백이 스스로 makedirs 로 실존을 보증하는지(반유령 핀 강화)를 여기서 박제한다.
    _old_cys_root = os.environ.get("CYS_ROOT")
    os.environ["CYS_ROOT"] = os.path.join(tmpd, "no-such-root")
    PACKFIX = os.path.join(tmpd, "packfix")
    os.makedirs(PACKFIX)   # round/ 미생성 — 신설·부분 설치 팩 재현
    try:
        sfr_fb = resolve_save_files("master", {"role": "master", "surface_id": None},
                                    packdir=PACKFIX, runner=lambda *a, **k: (1, "", "no daemon"))
    finally:
        if _old_cys_root is None:
            os.environ.pop("CYS_ROOT", None)
        else:
            os.environ["CYS_ROOT"] = _old_cys_root
    t.check("cwd 해석 실패 → 팩 정본 폴백 + fallback=True + how=pack-fallback",
            sfr_fb["fallback"] is True and sfr_fb["how"] == "pack-fallback"
            and sfr_fb["files"] == [os.path.join(PACKFIX, "round", "SESSION_STATE.md"),
                                    os.path.join(PACKFIX, "round", "MASTER_TODO.md")],
            str(sfr_fb))
    # ★반유령 핀 — 폴백 files 에 '존재 불가능 경로'($HOME/_round 류 유령) 0건.
    #   ALL-match 검증자는 부재 파일 1건이면 V_DENY_AMBIGUOUS 라, 폴백이 유령 경로를 lease 에
    #   넣는 순간 master 전자동 사이클이 매번 deny 된다 — 전 경로의 부모 디렉터리 실존을 단정.
    #   [c] 강화: 픽스처가 round/ 를 만들지 않았으므로 이 핀의 성립 = 폴백 분기의 makedirs
    #   가 실제로 디렉터리를 보증했다는 증명이다(존재 전제 → 존재 보증으로 계약 격상).
    t.check("★반유령: 폴백 files 전 경로의 부모 디렉터리 실존(유령 0건)",
            all(os.path.isdir(os.path.dirname(f)) for f in sfr_fb["files"]),
            str(sfr_fb["files"]))
    t.check("★[c] 폴백이 팩 round/ 를 스스로 생성(픽스처 미생성 → 호출 후 실존)",
            os.path.isdir(os.path.join(PACKFIX, "round")))
    t.check("★반유령: 구 유령 폴백($HOME/_round·PROJECT/_round) 미등장",
            os.path.join(os.path.expanduser("~"), "_round", "SESSION_STATE.md")
            not in sfr_fb["files"]
            and os.path.join(PROJECT, "_round", "SESSION_STATE.md") not in sfr_fb["files"],
            str(sfr_fb["files"]))

    # 7-d) cys list 폴백 파싱
    listing = ("surface:198\trole=master\tpid=92636\texited=false\tmaster-claude · testhost\t"
               "/Users/x/h\n"
               "surface:200\trole=worker\tpid=6352\texited=false\tworker · CYSjavis\t"
               "/Users/x/proj\n"
               "쓰레기 줄\n")
    parsed = parse_cys_list(listing)
    t.check("cys list 파싱 — surface_id·role·cwd",
            parsed[198]["cwd"] == "/Users/x/h" and parsed[198]["role"] == "master"
            and parsed[200]["cwd"] == "/Users/x/proj", str(parsed))
    t.check("cys list 형식 위반 줄 무시", len(parsed) == 2)
    cwd_fb, src_fb = surface_cwd({"surface_id": 198},
                                 runner=lambda *a, **k: (0, listing, ""))
    t.check("status 에 cwd 없으면 cys list 폴백",
            cwd_fb == "/Users/x/h" and src_fb == "cys-list")

    # 7-e) argv 는 넘겨받은 목록만 소비 (단일 출처)
    argv_w = build_cycle_agent_argv("worker", 1234567, sfr_w["files"])
    argv_m = build_cycle_agent_argv("master", 1234567, sfr_m["files"])
    t.check("force_no_verify_never_in_argv(worker)", "--force-no-verify" not in argv_w)
    t.check("force_no_verify_never_in_argv(master)", "--force-no-verify" not in argv_m)
    t.check("--verifier cycle-verifier 고정",
            argv_w[argv_w.index("--verifier") + 1] == VERIFIER_ROLE)
    t.check("resume-text 에 nonce 포함",
            ("nonce=%s" % nonce_for(1234567)) in argv_w[argv_w.index("--resume-text") + 1])
    t.check("argv 에 lease 목록 전량 동봉", all(f in argv_m for f in sfr_m["files"]))
    argv_f = build_cycle_agent_argv("master", 1234567, sfr_m["files"], "1759112345:4:7")
    t.check("★[가드 v3] --fire <fire_id> 동봉(단일 비행 · 같은 통보 중복 집행 → rc 87 건너뜀)",
            argv_f[argv_f.index("--fire") + 1] == "1759112345:4:7" and "--fire" not in argv_m
            and "--fire" not in build_cycle_agent_argv("master", 1, sfr_m["files"], ""))
    t.check("★argv 가 자체 파생하지 않음(빈 목록이면 거부)",
            _raises(lambda: build_cycle_agent_argv("master", 1, [])))
    import inspect as _insp
    t.check("build_cycle_agent_argv 안에서 재파생 호출 없음",
            "resolve_save_files" not in _insp.getsource(build_cycle_agent_argv))
    t.check("execute 가 lease 목록만 소비(재파생 금지)",
            'lease.get("save_files")' in _insp.getsource(cmd_execute)
            and "resolve_save_files" not in _insp.getsource(cmd_execute))
    t.check("post_verify 가 lease 목록만 소비",
            "resolve_save_files" not in _insp.getsource(post_verify))

    # 8) 사후검증 3분기 [v2.1 ④]
    print("[8] 사후검증 판정표 (cleared_verified / failed_preclear / indeterminate)")
    pre = {"session_file": "/a/old.jsonl", "ctx_tokens": 700000, "ctx_pct": 70}
    st0 = 1000.0

    def prow(sf, tok, upd, q=0, src="statusline"):
        return {"queue_depth": q, "usage": {"session_file": sf, "ctx_tokens": tok,
                                            "updated_at": upd, "source": src}}
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("정상 사이클 → cleared_verified", r["verdict"] == SUCCESS_PHASE, str(r))
    r = postverify_decide(pre, prow("/a/old.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("session_file 불변(측정 유효) → failed_preclear",
            r["verdict"] == "failed_preclear", str(r))
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0, src="transcript"), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("source=transcript → indeterminate(측정 무효)",
            r["verdict"] == "indeterminate" and not r["measurement_valid"])
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 900.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("statusline 이 개시 이전 → indeterminate", r["verdict"] == "indeterminate")
    r = postverify_decide(pre, prow("/a/new.jsonl", 900000, 1200.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("신규 세션인데 ctx 급락 없음 → indeterminate",
            r["verdict"] == "indeterminate" and not r["a_effective"])
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 0,
                          {"/f/a": 1100.0}, st0)
    t.check("nonce 미도착 → indeterminate", r["verdict"] == "indeterminate" and not r["b_nonce"])
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 900.0}, st0)
    t.check("복구파일 mtime 과거 → indeterminate + stale 보고",
            r["verdict"] == "indeterminate" and r["stale_recovery"] == ["/f/a"])
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 1100.0, "/f/b": 900.0}, st0)
    t.check("일부만 신선 → ⓓ ALL 실패(v2.1 계약)",
            not r["d_recovery"] and r["stale_recovery"] == ["/f/b"])
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 1100.0, "/f/b": 1100.0}, st0)
    t.check("전건 신선 → ⓓ 통과", r["d_recovery"] and r["verdict"] == SUCCESS_PHASE)
    r = postverify_decide(pre, prow("/a/old.jsonl", 700000, 1200.0, q=2), 0,
                          {"/f/a": 900.0}, st0)
    t.check("큐 걸림 시나리오 → failed_preclear + queue_depth 보존",
            r["verdict"] == "failed_preclear" and r["queue_depth"] == 2)
    t.check("어떤 분기도 자식 exit code 를 입력으로 쓰지 않는다",
            "child_rc" not in json.dumps(r, default=str))

    # 8-a2) [R2-B] nonce 오라클 오염 차단 — 실패 cycle 1785338591 재현형
    print("[8-a2] nonce 오라클 (신규 세션에서만 유효)")
    r = postverify_decide(pre, prow("/a/old.jsonl", 431710, 1200.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("★[R2-B] 구세션 hits=3 인데 session_file 동일 → b_nonce False",
            r["b_nonce"] is False and r["session_changed"] is False, str(r))
    t.check("  그 경우 판정은 failed_preclear(성공으로 새지 않음)",
            r["verdict"] == "failed_preclear")
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3,
                          {"/f/a": 1100.0}, st0)
    t.check("신규 세션 + hits>0 → b_nonce True", r["b_nonce"] is True and r["session_changed"])
    r = postverify_decide({"session_file": None, "ctx_tokens": 700000},
                          prow("/a/new.jsonl", 20000, 1200.0), 3, {"/f/a": 1100.0}, st0)
    t.check("pre.session_file 부재 → 교체 판정 불가 → b_nonce False(보수)",
            r["b_nonce"] is False)
    src_pv = _insp.getsource(post_verify)
    t.check("post_verify 도 신규 세션에서만 카운트(원시값은 관측용 보존)",
            "session_changed" in src_pv and "nonce_hits_raw" in src_pv)
    # 8-a3) session_file 은 source==statusline 일 때만 세션 식별이다
    print("[8-a3] session_file 출처 필터 (codex·rollout 좌석)")
    for lab, sf in (("옛 thread 를 그대로 가리킴", "/a/old.jsonl"), ("새 thread 를 가리킴", "/a/new.jsonl")):
        r = postverify_decide(pre, prow(sf, 20000, 1200.0, src="rollout"), 3, {"/f/a": 1100.0}, st0)
        t.check("source=rollout, session_file %s → 세션 식별로 쓰지 않는다" % lab,
                r["detail"]["new_session_file"] is None and r["detail"].get("new_session_file_untrusted") == sf
                and r["session_changed"] is False and r["b_nonce"] is False, str(r))
        t.check("  판정은 indeterminate · 사유가 source 와 session_file 을 말한다",
                r["verdict"] == "indeterminate" and "source=rollout" in r["reason"] and "session_file" in r["reason"], r.get("reason", ""))
    r = postverify_decide(pre, prow("/a/new.jsonl", 20000, 1200.0), 3, {"/f/a": 1100.0}, st0)
    t.check("statusline(claude) 좌석은 종전과 같다: 신규 세션 → cleared_verified · 불신 경로 없음",
            r["verdict"] == SUCCESS_PHASE and r["detail"]["new_session_file"] == "/a/new.jsonl"
            and "new_session_file_untrusted" not in r["detail"], str(r))
    from unittest.mock import patch as _patch
    nonce_f = os.path.join(tmpd, "rollout_new_thread.jsonl")
    open(nonce_f, "w", encoding="utf-8").write("[RESUME] (nonce=%s)\n" % nonce_for(4242))
    pvl = {"fired_at": 1000.0, "pre": {"session_file": "/a/old.jsonl", "ctx_tokens": 700000}, "save_files": [], "surface": "surface:9"}
    for lab, sf, src_ in (("codex rollout, 옛 thread", "/a/old.jsonl", "rollout"), ("codex rollout, 새 thread(문양 있음)", nonce_f, "rollout"),
                          ("claude statusline, 새 세션(문양 있음)", nonce_f, "statusline")):
        seen = {}
        deps = {"fetch_status": (lambda sf=sf, src_=src_: {"surfaces": [{"role": "rr", "surface_ref": "surface:9", "queue_depth": 0,
                                                                          "usage": {"source": src_, "session_file": sf, "ctx_tokens": 20000, "updated_at": 1200.0}}]}),
                "_finalize": (lambda cid, role, surface, verdict, detail: seen.update(verdict=verdict)),
                "ledger_append": (lambda *a, **k: None), "escalate": (lambda *a, **k: None)}
        with _patch.dict(globals(), deps):
            v = post_verify("rr", 4242, pvl)
        if src_ == "rollout":
            t.check("post_verify %s: 문양을 세지 않고 경로를 세션으로 기록하지 않는다 · 판정 불능" % lab,
                    v["nonce_hits"] == 0 and v["nonce_counted_from"] is None and v.get("session_file_source") == "rollout"
                    and v.get("session_file_untrusted") == sf and v["verdict"] == "indeterminate" and seen.get("verdict") == "indeterminate", str(v))
        else:
            t.check("post_verify %s: 종전과 같다(문양 1 · 신규 세션 기록 · 불신 경로 없음)" % lab,
                    v["nonce_hits"] == 1 and v["nonce_counted_from"] == sf and "session_file_untrusted" not in v, str(v))
    # 정확 문양 계약(구 cycle-<id> 부분일치 오염 차단)
    nf = os.path.join(tmpd, "sess_nonce.jsonl")
    open(nf, "w", encoding="utf-8").write(
        "라인1 baseline path /baselines/cycle-777.json\n"
        "라인2 [RESUME] ... (nonce=cycle-777)\n")
    t.check("정확 문양 '(nonce=cycle-N)' 만 카운트", _count_nonce(nf, 777) == 1,
            str(_count_nonce(nf, 777)))
    t.check("세션 파일 부재 → 0", _count_nonce(None, 777) == 0)

    # 8-b) baseline 기록 계약 [v2.1 ①]
    print("[8-b] baseline 레코드 계약")
    bdir = os.path.join(tmpd, "bl")
    f1 = os.path.join(tmpd, "SS.md")
    open(f1, "w").write("v1")
    _sd8b = STATE_DIR
    globals()["STATE_DIR"] = tmpd   # SAFEIO HOTPATH site 12: write_baseline writes under the state root - move it with bl/
    globals()["BASELINE_DIR"] = bdir
    rec = write_baseline(4242, "worker", "surface:9", [f1, "/nope/absent.md"], 5000.0)
    t.check("baseline 파일 생성", os.path.exists(rec["path"]))
    saved = read_json_file(rec["path"])
    t.check("file_set 정렬·중복제거", saved["file_set"] == sorted({f1, "/nope/absent.md"}))
    t.check("존재 파일 해시 기록", saved["files"][f1]["sha256"] == sha256_file(f1))
    t.check("미존재 파일은 exists=False·sha256=None",
            saved["files"]["/nope/absent.md"]["exists"] is False
            and saved["files"]["/nope/absent.md"]["sha256"] is None)
    t.check("started_at·nonce·role 각인",
            saved["started_at"] == 5000.0 and saved["nonce"] == "cycle-4242"
            and saved["role"] == "worker")
    t.check("baseline_path 규칙 일치", rec["path"] == baseline_path(4242))
    globals()["STATE_DIR"] = _sd8b
    globals()["BASELINE_DIR"] = os.path.join(STATE_DIR, "baselines")

    # 8-c) STATE_LEDGER 틱 스윕 [v2.1 ⑤]
    print("[8-c] STATE_LEDGER 틱 스윕 계획")
    hd, td = os.path.join(tmpd, "handoffs"), os.path.join(tmpd, "tasks")
    os.makedirs(hd)
    os.makedirs(td)
    open(os.path.join(hd, "old-stage.md"), "w").write("x")
    json.dump({"id": "T-1", "status": "doing", "owner": "worker"},
              open(os.path.join(td, "T-1.json"), "w"))
    cur1 = sweep_scan(hd, td)
    emits, seeded, trunc = sweep_plan(None, cur1)
    t.check("첫 스윕은 seed — 기록 0건", seeded and emits == [] and trunc == 0)
    cur1["seeded"] = True
    open(os.path.join(hd, "new-stage.md"), "w").write("y")
    json.dump({"id": "T-1", "status": "done", "owner": "worker"},
              open(os.path.join(td, "T-1.json"), "w"))
    json.dump({"id": "T-2", "status": "todo", "owner": None},
              open(os.path.join(td, "T-2.json"), "w"))
    cur2 = sweep_scan(hd, td)
    emits, seeded, trunc = sweep_plan(cur1, cur2)
    kinds = sorted((e["type"], e["fields"].get("name") or e["fields"].get("id") or "")
                   for e in emits)
    t.check("신규 handoff 1건만 emit",
            ("handoff", "new-stage") in kinds and ("handoff", "old-stage") not in kinds, str(kinds))
    t.check("status→done 은 task_done", ("task_done", "T-1") in kinds, str(kinds))
    t.check("신규 미완료 task 는 emit 안 함(seed 이후 신규는 note 아님)",
            all(not (e["type"] == "task_done" and e["fields"].get("id") == "T-2")
                for e in emits))
    emits3, _s3, _t3 = sweep_plan(cur2, cur2)
    t.check("변화 없으면 0건(무한 재발화 금지)", emits3 == [])
    many = {"seeded": True, "handoffs": {}, "tasks": {}}
    cur3 = {"handoffs": dict((("/h/%03d.md" % i), 1.0) for i in range(40)), "tasks": {}}
    e4, _s4, tr4 = sweep_plan(many, cur3, max_emit=20)
    t.check("emit 상한 20 + truncated 계상", len(e4) == 20 and tr4 == 20)

    # 9) audit 오탐 oracle
    print("[9] audit 오탐 oracle")
    ar = audit_records([
        {"ts": 10, "cycle_id": 1, "phase": "would_fire", "role": "worker",
         "detail": {"idle_secs": 300, "session_file": "/s/a"}},
        {"ts": 60, "cycle_id": 1, "phase": "observe", "role": "worker",
         "detail": {"idle_secs": 400, "queue_depth": 0, "usage_source": "statusline",
                    "session_file": "/s/a"}},
        {"ts": 10, "cycle_id": 2, "phase": "would_fire", "role": "worker",
         "detail": {"idle_secs": 300, "session_file": "/s/a"}},
        {"ts": 60, "cycle_id": 2, "phase": "observe", "role": "worker",
         "detail": {"idle_secs": 5, "queue_depth": 0}},
        {"ts": 10, "cycle_id": 3, "phase": "would_fire", "role": "worker",
         "detail": {"idle_secs": 300, "paused_file": True}},
        {"ts": 60, "cycle_id": 3, "phase": "observe", "role": "worker", "detail": {}},
        {"ts": 10, "cycle_id": 4, "phase": "would_fire", "role": "worker",
         "detail": {"idle_secs": 300, "session_file": "/s/a"}},
        {"ts": 60, "cycle_id": 4, "phase": "observe", "role": "worker",
         "detail": {"idle_secs": 400, "queue_depth": 2}},
    ])
    t.check("would_fire 4건 집계", ar["would_fire"] == 4, str(ar))
    t.check("오탐 3건(idle 리셋·PAUSED·queue)", ar["false_positive"] == 3, str(ar))
    t.check("정상 1건은 오탐 아님",
            [i for i in ar["items"] if i["cycle_id"] == 1][0]["false_positive"] is False)
    ar2 = audit_records([{"ts": 10, "cycle_id": 5, "phase": "would_fire", "role": "w",
                          "detail": {}}])
    t.check("관측 미짝 → unpaired 계상", ar2["unpaired"] == 1)

    # 9-b) ★[결재 6 ⓑ · T3] 호출자==검증자 · 대상==검증자 사전검사(쓰기 동사 execute 전용)
    print("[9-b] 검증자 충돌 사전검사")
    r, w = verifier_collision("26", 26, "surface:35")
    t.check("★[6ⓑ] 호출자 == 검증자 → 거부(교착)", r and "교착" in w and "다음 행동" in w, w)
    r, w = verifier_collision("41", 26, "surface:26")
    t.check("★[6ⓑ] 대상 == 검증자 → 거부(producer≠evaluator)", r and "§11" in w, w)
    r, w = verifier_collision("41", None, "surface:35")
    t.check("★[6ⓑ] 호출자 pane + 검증자 해소 불능 → 거부(fail-closed)", r and "해소 불가" in w, w)
    r, w = verifier_collision("x9", 26, "surface:35")
    t.check("★[6ⓑ] 호출자 식별자 판독 불가 → 거부(fail-closed)", r, w)
    t.check("★[6ⓑ] 정상(호출자·대상·검증자 상이) → 통과",
            verifier_collision("41", 26, "surface:35") == (False, ""))
    t.check("★[6ⓑ] 호출자 pane 아님(스케줄 잡) + 검증자 부재 → 통과(교착 불성립 · 범위 불확대)",
            verifier_collision(None, None, "surface:35") == (False, "")
            and verifier_collision("", None, "surface:35") == (False, ""))
    _ex_src = _insp.getsource(cmd_execute)
    t.check("★[6ⓑ] execute 에서 사전검사가 선통보(첫 쓰기) 앞",
            0 <= _ex_src.find("verifier_collision(") < _ex_src.find("push_line(role, PRENOTICE_TEXT)"))
    t.check("★[6ⓑ] 읽기 동사(status·audit)에는 사전검사 미배선(fail-closed 는 쓰기 동사만)",
            "verifier_collision" not in _insp.getsource(cmd_status)
            and "verifier_collision" not in _insp.getsource(cmd_audit))

    # 10) 계약 블록 동일성 (이음매 드리프트)
    print("[10] 두 스크립트 계약 블록 동일성")
    mine = extract_contract_block(os.path.abspath(__file__))
    sib = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_cycle_verifier.py")
    t.check("자기 계약 블록 추출", bool(mine))
    if os.path.exists(sib):
        other = extract_contract_block(sib)
        # ★예외를 두지 않는다 — 한쪽만 고치면 즉시 빨개지는 것이 이 검사의 존재 이유다.
        #   (수정 라운드 1: 예산 주석을 autopilot 만 고치고 여기에 replace() 면제를 넣은
        #    변형이 있었다. 그 면제는 verifier 자기 검사를 빨갛게 만들었고, 실제 해법은
        #    양쪽 주석을 같은 문면으로 맞추는 것이다.)
        t.check("javis_cycle_verifier.py 와 바이트 동일",
                mine == other, "" if mine == other else "블록 불일치 — 양쪽을 함께 고쳐라")
    else:
        t.check("sibling 부재(SKIP 처리)", True, "(verifier 미배치)")

    # 11) ctx_threshold 노브
    print("[11] context_clear_pct 노브")
    pk = os.path.join(tmpd, "pack")
    os.makedirs(os.path.join(pk, "overrides"))
    open(os.path.join(pk, "overrides", "worker.json"), "w").write(
        '{"params":{"context_clear_pct":75}}')
    t.check("overrides 반영", ctx_threshold("worker-2", packdir=pk) == 75)
    t.check("파일 없는 역할 → 60 폴백", ctx_threshold("master", packdir=pk) == 60)
    open(os.path.join(pk, "overrides", "cso.json"), "w").write(
        '{"params":{"context_clear_pct":999}}')
    t.check("범위 밖 → 60 폴백", ctx_threshold("cso", packdir=pk) == 60)

    # 12) 틱 exit 계약 [v2.1 ③] — 정적 회귀 핀
    print("[12] 틱 exit 계약 (게이트 skip 은 exit 0)")
    import inspect
    tick_src = inspect.getsource(cmd_tick)
    leaks = [tok for tok in ("return EXIT_GATE", "return EXIT_KILL", "return EXIT_LEDGER",
                             'return verdict["exit"]') if tok in tick_src]
    t.check("cmd_tick 이 비0 게이트 코드를 반환하지 않음", not leaks, str(leaks))
    t.check("cmd_tick 이 gate_exit 필드로 사유를 노출", "gate_exit" in tick_src)
    t.check("cmd_tick 이 스윕을 호출", "sweep_ledger()" in tick_src)
    exec_src = inspect.getsource(cmd_execute)
    t.check("execute 가 baseline 을 cycle-agent **이전**에 기록",
            exec_src.index("write_baseline(") < exec_src.index("subprocess.Popen(argv"))
    t.check("execute 가 executor_exited 로 종료 phase 기록",
            '"executor_exited"' in exec_src and '"cleared"' not in exec_src)
    t.check("in-flight 폴링 1s", KILL_POLL_SECS == 1.0)

    # 13) [R3] Windows single-flight 개통 — 분기표(runner 주입)·pid_alive 비파괴
    print("[13] R3 — count_cycle_agent 분기표 + pid_alive 비파괴(주입식)")
    # 13-a) posix 분기 — pgrep rc 계약(바이트 불변 경로)
    t.check("posix: pgrep rc=1(0건) → 0",
            count_cycle_agent(lambda cmd: (1, "", ""), os_name="posix") == 0)
    t.check("posix: rc=0 + pid 목록 → N",
            count_cycle_agent(lambda cmd: (0, "123\n456\n", ""), os_name="posix") == 2)
    t.check("posix: rc=127(러너 예외 정규화) → 보수적 1",
            count_cycle_agent(lambda cmd: (127, "", "runner error"), os_name="posix") == 1)
    # 13-b) nt 분기 — PS count 파싱·fail-closed (os.name 몽키패치 대신 os_name 인자 주입)
    seen_argv = {}

    def _ps_ok(cmd):
        seen_argv["cmd"] = cmd
        return 0, "2\r\n", ""
    t.check("nt: PS 성공 count=2 파싱", count_cycle_agent(_ps_ok, os_name="nt") == 2)
    ps_cmd = " ".join(seen_argv.get("cmd") or [])
    t.check("nt: powershell -NoProfile 경유", seen_argv["cmd"][0] == "powershell"
            and "-NoProfile" in seen_argv["cmd"], str(seen_argv.get("cmd"))[:120])
    t.check("nt: 자기매칭 함정 회피(ProcessId 자기제외 + Name 필터)",
            "$PID" in ps_cmd and "Name='cys.exe'" in ps_cmd, ps_cmd[:160])
    t.check("nt: 패턴은 'cycle-agent'(절대경로·따옴표 기동 포섭 — 'cys cycle-agent' 아님)",
            "'cycle-agent'" in ps_cmd and "'cys cycle-agent'" not in ps_cmd)
    t.check("nt: PS rc≠0 → 보수적 1",
            count_cycle_agent(lambda cmd: (1, "", "err"), os_name="nt") == 1)
    t.check("nt: rc=127(타임아웃 정규화) → 보수적 1",
            count_cycle_agent(lambda cmd: (127, "", ""), os_name="nt") == 1)
    t.check("nt: 비숫자 출력 → 보수적 1",
            count_cycle_agent(lambda cmd: (0, "Get-CimInstance : error\n", ""), os_name="nt") == 1)
    t.check("nt: 공백·잡음 줄 뒤 마지막 숫자 줄만 신뢰",
            count_cycle_agent(lambda cmd: (0, "\n 0 \n", ""), os_name="nt") == 0)
    # 13-c) pid_alive — 실 pid 핀(현 플랫폼 dispatch) + nt 분기 주입식·비파괴 구조
    t.check("pid_alive: 자기 pid → True", pid_alive(os.getpid()) is True)
    t.check("pid_alive: 불가능 pid(2**22+9999) → False", pid_alive(2 ** 22 + 9999) is False)

    class _FakeK32(object):
        """kernel32 주입 페이크 — OpenProcess/GetExitCodeProcess/CloseHandle/GetLastError."""

        def __init__(self, handle, exit_code=259, last_error=0, ok=1):
            self.handle, self.exit_code, self.last_error, self.ok = \
                handle, exit_code, last_error, ok
            self.closed = 0

        def OpenProcess(self, access, inherit, pid):
            return self.handle

        def GetLastError(self):
            return self.last_error

        def GetExitCodeProcess(self, h, ref):
            ref._obj.value = self.exit_code
            return self.ok

        def CloseHandle(self, h):
            self.closed += 1
            return 1

    k = _FakeK32(handle=1234, exit_code=259)
    t.check("nt 주입: 핸들 획득 + STILL_ACTIVE(259) → True",
            _pid_alive_windows(42, kernel32=k) is True)
    t.check("nt 주입: 핸들은 반드시 CloseHandle", k.closed == 1)
    t.check("nt 주입: 핸들 획득 + exit code 0(종료됨) → False",
            _pid_alive_windows(42, kernel32=_FakeK32(handle=1234, exit_code=0)) is False)
    t.check("nt 주입: OpenProcess 실패 + ERROR_ACCESS_DENIED(5) → True(보수적)",
            _pid_alive_windows(42, kernel32=_FakeK32(handle=0, last_error=5)) is True)
    t.check("nt 주입: OpenProcess 실패 + 그 외(87) → False",
            _pid_alive_windows(42, kernel32=_FakeK32(handle=0, last_error=87)) is False)
    # docstring 은 금지어(os.kill)를 설명 용도로 담으므로 코드 본문만 검사한다.
    src_win = _insp.getsource(_pid_alive_windows).split('"""')[2]
    t.check("nt 분기 비파괴 구조 — os.kill 0회 + OpenProcess/GetExitCodeProcess 사용",
            "os.kill" not in src_win and "OpenProcess" in src_win
            and "GetExitCodeProcess" in src_win and "TerminateProcess" not in src_win)
    t.check("★[a] 실경로 kernel32 = WinDLL(use_last_error=True) + get_last_error() 판독"
            "(windll 공유 캐시·GetLastError 직접 판독 금지 — 페이크 주입 경로는 보존)",
            'ctypes.WinDLL("kernel32", use_last_error=True)' in src_win
            and "ctypes.get_last_error()" in src_win
            and "ctypes.windll" not in src_win)
    t.check("dispatch: rc==127 로 플랫폼을 추정하지 않음(os_name 단일 분기)",
            "127" not in _insp.getsource(count_cycle_agent).split('"""')[2])

    # 14) [P0-1·C2] bootstrap-verifier --ensure 멱등 게이트 + 가드 5종 (조회 주입식 — 데몬 0)
    print("[14] [P0-1·C2] bootstrap-verifier --ensure 멱등 게이트 + 가드 5종")
    now3 = time.time()
    vrow = {"role": VERIFIER_ROLE, "surface_id": 3, "exited": False, "surface_ref": "surface:3"}
    stt = {"surfaces": [vrow]}
    noop, why = ensure_verifier_noop(stt, now3 - 10, now3)
    t.check("surface 실재 + heartbeat 신선 → no-op(중복 pane 0 계약)", noop is True, why)
    # [C2-③] heartbeat 신선 = 독립 noop 충분조건 — status 상태와 무관(핀 갱신: 종전엔
    #   아래 세 케이스가 '기동 필요'였고 그 오판이 살아있는 워처 옆 중복 pane 의 원천이었다).
    t.check("★[C2-③] status 조회 불능(None) + heartbeat 신선 → no-op(중복 pane 차단)",
            ensure_verifier_noop(None, now3 - 10, now3)[0] is True)
    t.check("★[C2-③] surface 부재 판독 + heartbeat 신선 → no-op(heartbeat=생존 직접 증거)",
            ensure_verifier_noop({"surfaces": []}, now3 - 10, now3)[0] is True)
    t.check("★[C2-③] exited row + heartbeat 신선 → no-op",
            ensure_verifier_noop({"surfaces": [dict(vrow, exited=True)]},
                                 now3 - 10, now3)[0] is True)
    t.check("heartbeat 부재 → 기동 필요(row 실재해도)",
            ensure_verifier_noop(stt, None, now3)[0] is False)
    t.check("heartbeat 노화(>HEARTBEAT_MAX_AGE) → 기동 필요(row 실재해도 — 재사용은 [C2-⑤])",
            ensure_verifier_noop(stt, now3 - HEARTBEAT_MAX_AGE - 1, now3)[0] is False)
    t.check("경계 age==HEARTBEAT_MAX_AGE 는 신선(게이트6과 동일 부등호 <=)",
            ensure_verifier_noop(stt, now3 - HEARTBEAT_MAX_AGE, now3)[0] is True)
    bv_src = _insp.getsource(cmd_bootstrap_verifier)
    t.check("--ensure 게이트가 new-surface 보다 선행(소스 순서 핀)",
            bv_src.index("ensure_verifier_noop(") < bv_src.index("new_surface"))
    t.check("★[C2-①] kill-switch 선확인이 최선두(--ensure 게이트보다 선행 · EXIT_KILL)",
            bv_src.index("kill_switch()") < bv_src.index("ensure_verifier_noop(")
            and "return EXIT_KILL" in bv_src)
    t.check("★[C2-②] shadow-noop 게이트가 --ensure 실기동보다 선행(live 승격 전 pane 0)",
            '"shadow-noop"' in bv_src
            and bv_src.index("MODE_LIVE") < bv_src.index("ensure_verifier_noop("))
    t.check("★[C2-④] 백오프 판정이 pane 생성보다 선행 + 원장 bootstrap-backoff",
            bv_src.index("bootstrap_attempts_within(") < bv_src.index('run(plan["new_surface"])')
            and '"bootstrap-backoff"' in bv_src)
    t.check("★[C2-⑤] 살아있는 row 재사용이 신규 생성보다 선행 + _BootstrapLock 원자화",
            bv_src.index("surface_row(") < bv_src.index('run(plan["new_surface"])')
            and "_BootstrapLock()" in bv_src
            and bv_src.index("_BootstrapLock()") < bv_src.index("surface_row("))
    t.check("★[C1] 신규 생성은 new-surface --cmd 직결 · 재주입(재사용) 경로만 send+Return 보존",
            '"--cmd"' in bv_src and "send-key" in bv_src and '"Return"' in bv_src)

    # 15) [P0-2] quiesce 잔존 봉합 — abort/takeover 해제(멱등·fail-soft)
    print("[15] [P0-2] quiesce 잔존 봉합")
    qlog = os.path.join(tmpd, "qlog.jsonl")
    qcalls = []
    from unittest.mock import patch as _patch15
    _root15 = _patch15.dict(globals(), {"CYCLE_LOG_ROOT": tmpd})   # SAFEIO FIX1: qlog's stable root is tmpd
    _root15.start()

    def _qr_ok(cmd, timeout=RUN_TIMEOUT, stdin_text=None):
        qcalls.append(cmd)
        return 0, "surface:9 quiescing=off", ""
    okq, whyq = release_quiesce("surface:9", 42, "worker", "test-abort",
                                runner=_qr_ok, log_path=qlog)
    t.check("해제 성공 → (True, '')", okq is True and whyq == "")
    t.check("argv = cys quiesce --surface <ref> --off (on 재마킹 아님)",
            qcalls[0] == [CYS, "quiesce", "--surface", "surface:9", "--off"], str(qcalls))
    okq2, whyq2 = release_quiesce("surface:9", 42, "worker", "test-fail",
                                  runner=lambda *a, **k: (1, "", "boom"), log_path=qlog)
    t.check("해제 실패 → fail-soft(False·예외 없음·사유 보존)",
            okq2 is False and "rc=1" in whyq2)
    okq3, _w3 = release_quiesce(None, 42, "worker", "no-surface",
                                runner=_qr_ok, log_path=qlog)
    _root15.stop()
    t.check("surface 미상 → 호출 0회 + False", okq3 is False and len(qcalls) == 1)
    qrecs = [json.loads(l) for l in open(qlog, encoding="utf-8").read().splitlines() if l.strip()]
    t.check("호출당 원장 1줄 + phase=quiesce_release(실패도 기록)",
            len(qrecs) == 2 and all(r["phase"] == "quiesce_release" for r in qrecs)
            and qrecs[1]["detail"]["ok"] is False)
    lvq = ledger_view([{"ts": 1, "cycle_id": 8, "phase": "armed", "role": "worker"},
                       {"ts": 2, "cycle_id": 8, "phase": "quiesce_release", "role": "worker"},
                       {"ts": 3, "cycle_id": 8, "phase": "failed", "role": "worker"}],
                      "worker", 0)
    t.check("quiesce_release 는 종결 판정을 오염하지 않음(terminal=failed 공존)",
            not lvq["incomplete"] and lvq["last_terminal_phase"] == "failed")
    exec_src2 = _insp.getsource(cmd_execute)
    t.check("execute abort 경로에 release 배선(종결 레코드보다 선행)",
            "release_quiesce(" in exec_src2
            and exec_src2.index("release_quiesce(") < exec_src2.index('"in-flight kill-switch: %s"'))
    tick_src2 = _insp.getsource(cmd_tick)
    t.check("tick takeover 경로에 release 배선(사후검증 인계보다 선행)",
            "release_quiesce(" in tick_src2
            and tick_src2.index("release_quiesce(") < tick_src2.index("post_verify("))
    # [C5] takeover quiesce 해제 가드 — 고아 cycle-agent 0 확인이 해제보다 선행하고,
    #   생존 시 유보 원장(warn)과 함께 인계 자체를 다음 틱으로 미룬다.
    t.check("★[C5] takeover: count_cycle_agent 확인이 release_quiesce 보다 선행",
            "count_cycle_agent()" in tick_src2
            and tick_src2.index("count_cycle_agent()") < tick_src2.index("release_quiesce("))
    t.check("★[C5] 고아 생존 → 'orphan alive, release deferred' 원장 + 유보 반환",
            '"orphan alive, release deferred"' in tick_src2
            and '"takeover-deferred"' in tick_src2
            and tick_src2.index('"takeover-deferred"') < tick_src2.index("release_quiesce("))

    # 16) [크리틱 B3] mode/roles 파일 채널 — env 우선·부재 시 STATE_DIR 파일·손상=기본값
    print("[16] mode/roles 노브 — STATE_DIR 파일 채널(버전 범프 무언 회귀 차단)")
    kd = os.path.join(tmpd, "knobs")
    os.makedirs(kd)
    _envs = {k: os.environ.pop(k, None)
             for k in ("CYS_AUTOPILOT_MODE", "CYS_AUTOPILOT_ROLES")}
    try:
        t.check("env·파일 둘 다 부재 → shadow", mode(state_dir=kd) == MODE_SHADOW)
        t.check("roles: env·파일 둘 다 부재 → [worker]", roles(state_dir=kd) == ["worker"])
        open(os.path.join(kd, "mode"), "w", encoding="utf-8").write("live\n")
        t.check("파일 live → live(승격 채널)", mode(state_dir=kd) == MODE_LIVE)
        open(os.path.join(kd, "mode"), "w", encoding="utf-8").write("  LIVE \n둘째줄무시\n")
        t.check("첫 줄 strip+소문자 정규화", mode(state_dir=kd) == MODE_LIVE)
        open(os.path.join(kd, "mode"), "w", encoding="utf-8").write("banana\n")
        t.check("미지 값 → shadow(fail-safe)", mode(state_dir=kd) == MODE_SHADOW)
        open(os.path.join(kd, "mode"), "wb").write(b"\xff\xfe\x00live")
        t.check("비UTF8 손상 → shadow(fail-safe)", mode(state_dir=kd) == MODE_SHADOW)
        # [b] BOM 내성 — PowerShell `>`/Set-Content 기본(UTF-16 LE·BOM)과 UTF-8 BOM.
        open(os.path.join(kd, "mode"), "wb").write(
            b"\xff\xfe" + "live\n".encode("utf-16-le"))
        t.check("★[b] UTF-16LE(BOM) 'live' → live(PowerShell 기본 인코딩 내성)",
                mode(state_dir=kd) == MODE_LIVE)
        open(os.path.join(kd, "mode"), "wb").write(b"\xef\xbb\xbflive\n")
        t.check("★[b] UTF-8 BOM 'live' → live(utf-8-sig 흡수)", mode(state_dir=kd) == MODE_LIVE)
        open(os.path.join(kd, "mode"), "w", encoding="utf-8").write("live\n")
        os.environ["CYS_AUTOPILOT_MODE"] = "shadow"
        t.check("env 우선(파일 live 여도 env shadow 가 이김)", mode(state_dir=kd) == MODE_SHADOW)
        os.environ.pop("CYS_AUTOPILOT_MODE", None)
        open(os.path.join(kd, "roles"), "w", encoding="utf-8").write("worker, master\n")
        t.check("roles 파일 콤마 구분 파싱", roles(state_dir=kd) == ["worker", "master"])
        os.environ["CYS_AUTOPILOT_ROLES"] = "cso"
        t.check("roles env 우선", roles(state_dir=kd) == ["cso"])
        os.environ.pop("CYS_AUTOPILOT_ROLES", None)
        open(os.path.join(kd, "roles"), "w", encoding="utf-8").write(",, ,\n")
        t.check("roles 전량 공백 손상 → [worker] 폴백", roles(state_dir=kd) == ["worker"])
        mode_src = _insp.getsource(mode)
        t.check("mode() 이유 주석 — builtin 잡 문자열 채널 금지(B3) 명기",
                "무언 회귀" in mode_src and "apply_builtin_jobs" in mode_src)
    finally:
        for k, v in _envs.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    # 17) [C1·C2-④] 워처 기동 명령 방언 + 백오프 계수(순수)
    print("[17] [C1] _watch_cmdline 셸 방언 + [C2-④] bootstrap_attempts_within")
    wl = _watch_cmdline("/W S/javis_cycle_verifier.py", os_name="posix",
                        executable="/P Y/python3")
    t.check("posix: 선두 따옴표 경로 인용(공백 내성 · -lc POSIX 셸 방언)",
            wl == '"/P Y/python3" "/W S/javis_cycle_verifier.py" watch', wl)
    wn = _watch_cmdline("C:\\W S\\v.py", os_name="nt", executable="C:\\P\\python.exe")
    t.check("★[C1] nt: PowerShell 호출 연산자 & 선행(선두 따옴표 토큰=표현식 파스 불능 봉합)",
            wn == '& "C:\\P\\python.exe" "C:\\W S\\v.py" watch', wn)
    t.check("기본 executable = sys.executable(python3 리터럴 금지 관례 유지)",
            _watch_cmdline("/w.py", os_name="posix").startswith('"%s" ' % sys.executable))
    recsB = [
        {"ts": 100.0, "phase": "bootstrap", "detail": {"ok": True}},
        {"ts": 200.0, "phase": "bootstrap", "detail": {"ok": False}},
        {"ts": 300.0, "phase": "bootstrap", "detail": {"ensure_noop": True, "reason": "x"}},
        {"ts": 350.0, "phase": "bootstrap", "detail": {"noop": "shadow", "mode": "shadow"}},
        {"ts": 320.0, "phase": "verify", "detail": {"ok": True}},
        {"ts": 1.0, "phase": "bootstrap", "detail": {"ok": True}},
    ]
    t.check("시도 계수 = 'ok' 키 보유 bootstrap 레코드만(noop·타 phase·창 밖 제외)",
            bootstrap_attempts_within(recsB, 400.0, window=350.0) == 2)
    t.check("창 밖 전건 → 0(백오프는 창이 지나면 자연 해제)",
            bootstrap_attempts_within(recsB, 4000.0, window=100.0) == 0)
    t.check("상한 계약 — %d회/%.0f초" % (BOOTSTRAP_BACKOFF_MAX, BOOTSTRAP_BACKOFF_WINDOW),
            BOOTSTRAP_BACKOFF_MAX == 3 and BOOTSTRAP_BACKOFF_WINDOW == 3600.0)
    t.check("_BootstrapLock 은 전용 락 파일(bootstrap.lock — state.json 락과 분리·lease 경로 비점유)",
            'os.path.join(STATE_DIR, "bootstrap.lock")' in _insp.getsource(_BootstrapLock)
            and "STATE_JSON" not in _insp.getsource(_BootstrapLock))

    # 18) ★보류 종료 경로 — 실제 임시 lease/원장 + 자식·데몬 호출만 페이크.
    print("[18] held 자식 종료·감쇠 재시도·유한 통지 (데몬 없이 주입식)")
    import io
    from unittest.mock import Mock, patch
    held_dir = os.path.join(tmpd, "held-execute")
    os.makedirs(held_dir)
    release_real = release_quiesce
    finalize_real, read_real, view_real = _finalize, read_ledger, ledger_view
    fixture_ids = iter(range(8084, 8184))
    residual_line = "[cycle] residual_window=12.3s (검증자 allow→clear)\n"
    typing_line = "[cycle 5/7] 입력 버퍼 정리 + '/clear'\n"
    busy_evidence = "rc84: 대상이 유휴 대기 창 내내 턴 중(살아 있음)"
    draft_evidence = "rc85: 사람 초안·입력 감지"
    typing_keys = "C-u 1건(타이핑 가드 거부 경로)"

    def execute_fixture(child_rc, prior=(), output=None, abort=False, bad_after=0):
        cid = next(fixture_ids)
        fixture_ts = now_ts + cid
        if output is None:
            output = ("held-fixture rc=%d\n" % child_rc) + residual_line
            if child_rc == 85:
                output += typing_line
        child = Mock(stdout=io.StringIO(output))
        if abort:
            child.poll.side_effect = [None, child_rc]
        else:
            child.poll.return_value = child_rc
        sleeper, notifier, appender = Mock(), Mock(), Mock()
        post = Mock(return_value={"verdict": "failed_preclear"})
        qrunner = Mock(return_value=(0, "", ""))
        events = []

        def finalized(*a, **kw):
            result = finalize_real(*a, **kw)
            events.append("finalized")
            return result

        def reread(*a, **kw):
            events.append("read_ledger")
            records, bad = read_real(*a, **kw)
            return records, bad_after if "finalized" in events else bad

        def reviewed(*a, **kw):
            events.append("ledger_view")
            return view_real(*a, **kw)

        notifier.side_effect = lambda *a, **kw: events.append("notify")
        paths = {"STATE_DIR": held_dir, "STATE_JSON": os.path.join(held_dir, "state.json"),
                 "BASELINE_DIR": os.path.join(held_dir, "baselines"),
                 "CYCLE_LOG": os.path.join(held_dir, "cycle-%d.jsonl" % cid),
                 "CYCLE_LOG_ROOT": held_dir}   # SAFEIO FIX1: the fixture log's stable root
        killed = (Mock(side_effect=[(False, ""), (True, "fixture pause")])
                  if abort else lambda: (False, ""))
        deps = dict(paths, mode=lambda: MODE_LIVE, kill_switch=killed,
                    fetch_status=lambda: {"surfaces": [{"role": VERIFIER_ROLE, "surface_id": 3}]},
                    verifier_collision=lambda *a: (False, ""),
                    push_line=lambda *a: (True, ""), escalate=notifier, ledger_append=appender,
                    post_verify=post, _finalize=finalized, read_ledger=reread, ledger_view=reviewed,
                    release_quiesce=lambda *a: release_real(*a, runner=qrunner))
        with patch.dict(globals(), deps), patch.object(subprocess, "Popen", return_value=child), \
                patch.object(time, "sleep", sleeper), \
                patch.object(time, "time", return_value=fixture_ts):
            # 서로 다른 cycle 종결을 실제 CYCLE_LOG 에 심는다(뷰·streak 자체는 모킹 금지).
            for i, structural in enumerate(prior):
                log_append({"ts": fixture_ts - 10000 + i,
                            "cycle_id": cid - len(prior) + i, "phase": "held_noop",
                            "role": "worker", "surface": "surface:9",
                            "detail": {"child_rc": 84 if structural else 85,
                                       "structural": structural}}, path=paths["CYCLE_LOG"])
            save_state({"lease": {"cycle_id": cid, "role": "worker", "surface": "surface:9",
                                  "phase": "armed", "save_files": [sess]}})
            result = cmd_execute(argparse.Namespace(cycle_id=cid, role="worker"))
            # 검체의 조회를 execute 의 종결 후 재조회로 오인하지 않게 실제 함수를 직접 호출.
            observed, bad = read_real()
            final_state = load_state()
        current = [r for r in observed if r.get("cycle_id") == cid]
        terminal = next((r for r in reversed(current)
                         if r.get("phase") in TERMINAL_PHASES), {})
        exited = next((r.get("detail", {}) for r in current
                       if r.get("phase") == "executor_exited"), {})
        fired = next((r.get("detail", {}) for r in current if r.get("phase") == "fired"), {})
        return {"cid": cid, "result": result, "observed": current, "bad": bad,
                "terminal": terminal, "detail": terminal.get("detail", {}),
                "exited": exited, "fired": fired, "state": final_state, "events": events,
                "sleeper": sleeper, "notifier": notifier, "appender": appender,
                "post": post, "qrunner": qrunner, "paths": paths}

    def check_held_counts(name, fixture, streak, structural_streak, cooldown):
        detail, terminal = fixture["detail"], fixture["terminal"]
        t.check("%s: 이번 포함 streak=%d·구조=%d·쿨다운=%ds·재시도 시각" %
                (name, streak, structural_streak, cooldown),
                type(detail.get("held_streak")) is int and detail.get("held_streak") == streak
                and type(detail.get("held_structural_streak")) is int
                and detail.get("held_structural_streak") == structural_streak
                and detail.get("cooldown_secs") == cooldown
                and detail.get("retry_after_ts") == terminal.get("ts", 0) + cooldown)

    def check_held_notice(name, fixture, expected_count, task_key="autopilot-held",
                          streak=1, cooldown=300):
        notifier = fixture["notifier"]
        terms = (("구조적 보류", "데몬", "reset") if task_key == "autopilot-held-limit"
                 else ("비파괴 보류", "자동 재시도", "reset 불필요"))
        t.check("%s: %s 통지 %d회" % (name, task_key, expected_count),
                notifier.call_count == expected_count
                and (expected_count == 0 or
                     (notifier.call_args.kwargs == {"task_key": task_key}
                      and all(s in notifier.call_args.args[0] for s in terms)
                      and (task_key == "autopilot-held-limit" or
                           all(re.search(r"(?<![\d.])%d(?:\.0)?(?![\d.])" % value,
                                         notifier.call_args.args[0])
                               for value in (streak, cooldown))))))

    # 상수 뮤테이션이 검체의 분기까지 바꾸지 못하도록 84/85 와 86 을 리터럴로 분리한다.
    for child_rc in (84, 85):
        fixture = execute_fixture(child_rc)
        terminal, detail = fixture["terminal"], fixture["detail"]
        notifier, appender = fixture["notifier"], fixture["appender"]
        t.check("rc%d: held 종결·lease 해제·합법 전이" % child_rc,
                not fixture["bad"] and terminal.get("phase") == HELD_PHASE
                and "lease" not in fixture["state"]
                and all("illegal_transition_from" not in r["detail"] for r in fixture["observed"]))
        t.check("rc%d: settle/post_verify 0회 + EXIT_ERR" % child_rc,
                fixture["result"] == EXIT_ERR and not fixture["sleeper"].called
                and not fixture["post"].called)
        t.check("rc%d: 송신 0건·tail·재시도 시각·종결 원장·전용 통지" % child_rc,
                detail.get("child_rc") == child_rc and detail.get("clear_sent") is False
                and "송신 0건" in detail.get("reason", "") and "held-fixture" in detail.get("tail", "")
                and abs(detail.get("retry_after_ts", 0) - terminal.get("ts", 0) - 300) < 1
                and appender.call_args is not None
                and appender.call_args.args == ("cycle", "cycle-autopilot",
                    {"phase": HELD_PHASE, "id": nonce_for(fixture["cid"]), "role": "worker"})
                and notifier.call_count == 1
                and notifier.call_args.kwargs == {"task_key": "autopilot-held"}
                and all(s in notifier.call_args.args[0]
                        for s in ("비파괴 보류", "자동 재시도", "reset 불필요")))
        t.check("rc%d: 기존 quiesce-off 멱등 안전망" % child_rc,
                fixture["qrunner"].call_args is not None
                and fixture["qrunner"].call_args.args[0] ==
                [CYS, "quiesce", "--surface", "surface:9", "--off"])
        keys = "0건" if child_rc == 84 else typing_keys
        t.check("rc%d: 비구조·생존 근거·키 송신·정확한 보류 사유" % child_rc,
                detail.get("structural") is False
                and detail.get("alive_evidence") == (busy_evidence if child_rc == 84 else draft_evidence)
                and detail.get("keys_sent") == keys
                and detail.get("reason") == "비파괴 보류(clear 송신 0건 · 키 송신 %s)" % keys)
        check_held_counts("rc%d" % child_rc, fixture, 1, 0, 300)
        check_held_notice("rc%d 첫 보류" % child_rc, fixture, 1)
        t.check("rc%d: held·executor_exited 실측 residual_window_secs=12.3" % child_rc,
                type(detail.get("residual_window_secs")) is float
                and detail.get("residual_window_secs") == 12.3
                and type(fixture["exited"].get("residual_window_secs")) is float
                and fixture["exited"].get("residual_window_secs") == 12.3)
        t.check("rc%d: fired 정적 문면은 residual_window_note" % child_rc,
                fixture["fired"].get("residual_window_note") == RESIDUAL_WINDOW_NOTE
                and "residual_window" not in fixture["fired"])
        events = fixture["events"]
        after = events[events.index("finalized") + 1:] if "finalized" in events else []
        t.check("rc%d: _finalize 뒤 read_ledger→ledger_view 재조회 후 통지" % child_rc,
                "read_ledger" in after and "ledger_view" in after and "notify" in after
                and after.index("read_ledger") < after.index("ledger_view") < after.index("notify"))

    fixture = execute_fixture(85, output=("held-fixture rc=85\n" + residual_line
                                         + "[cycle 5/7] 입력 버퍼 정리 + '/new'\n"))
    t.check("rc85 clear_cmd='/new': keys_sent 는 어댑터 무관",
            fixture["detail"].get("keys_sent") == typing_keys
            and fixture["detail"].get("reason") == "비파괴 보류(clear 송신 0건 · 키 송신 %s)" % typing_keys)
    fixture = execute_fixture(85, bad_after=1)
    t.check("원장 재조회 불일치(corrupt→streak 0): 통지 최소 1회 보장",
            fixture["notifier"].call_count == 1
            and fixture["notifier"].call_args.kwargs == {"task_key": "autopilot-held"}
            and "불일치" in fixture["notifier"].call_args.args[0]
            and "연속 1회" in fixture["notifier"].call_args.args[0]
            and "(예측 1 != 원장 0)" in fixture["notifier"].call_args.args[0]
            and all(s in fixture["notifier"].call_args.args[0]
                    for s in ("비파괴 보류", "자동 재시도", "reset 불필요")))
    # 통지 주기에 걸리지 않는 streak(4회째)에서의 불일치 — 'or mismatch' 가 없으면 통지 0건이다.
    fixture = execute_fixture(85, prior=(False,) * 3, bad_after=1)
    t.check("원장 재조회 불일치 + 비통지 주기(4회째): 그래도 통지 1회",
            fixture["notifier"].call_count == 1
            and fixture["notifier"].call_args.kwargs == {"task_key": "autopilot-held"}
            and "연속 4회" in fixture["notifier"].call_args.args[0]
            and "(예측 4 != 원장 0)" in fixture["notifier"].call_args.args[0])

    # ★(0.14.39 라운드3 · D-cli 적대 minor 잔여) 불일치 분기의 **쿨다운 결정** 박제 —
    # detail 에 이미 실린 예측 cooldown·retry_after_ts 를 유지하고(원장 뷰 불신),
    # 통지 문면도 그 예측값을 말한다. 원장 실값(streak 0)으로 재계산하면 쿨다운이 300s 로
    # 떨어져 보류 중인 좌석이 정상 cadence 보다 잦게 재시도된다(①큐 남발 인접).
    for prior_len, predicted, cooldown in ((0, 1, 300), (1, 2, 600), (3, 4, 1200)):
        fixture = execute_fixture(85, prior=(False,) * prior_len, bad_after=1)
        detail, terminal = fixture["detail"], fixture["terminal"]
        args = fixture["notifier"].call_args.args[0] if fixture["notifier"].call_args else ""
        t.check("원장 불일치 %d회째: 쿨다운은 예측값 %ds 유지(재계산 금지)"
                % (predicted, cooldown),
                detail.get("held_streak") == predicted
                and detail.get("cooldown_secs") == cooldown
                and detail.get("retry_after_ts") == terminal.get("ts", 0) + cooldown
                and "(예측 %d != 원장 0)" % predicted in args
                and re.search(r"(?<![\d.])%d(?:\.0)?(?![\d.])" % cooldown, args) is not None,
                "detail=%r args=%r" % (detail, args))

    child_rc = 86
    fixture = execute_fixture(child_rc)
    t.check("rc86: settle + post_verify 유지(held 우회 금지)",
            fixture["result"] == EXIT_ERR and fixture["sleeper"].call_count == 1
            and fixture["sleeper"].call_args.args == (SETTLE_SECS,)
            and fixture["post"].call_count == 1 and not fixture["notifier"].called
            and not fixture["qrunner"].called
            and all(r["phase"] != "held_noop" for r in fixture["observed"]))
    t.check("rc86: executor_exited 실측 residual_window_secs=12.3",
            fixture["exited"].get("residual_window_secs") == 12.3)

    # ★(0.14.42 · clear 가드 v3) rc 87 = 단일 비행 건너뜀 — 송신 0건 · 실패 아님 · 통지·settle·사후검증·quiesce 해제 0회.
    fixture = execute_fixture(SKIPPED_RC)
    t.check("rc87: held_noop 종결(skipped) · EXIT_OK · 통지·settle·post_verify·quiesce 해제 0회",
            fixture["terminal"].get("phase") == HELD_PHASE and fixture["detail"].get("skipped") is True
            and fixture["detail"].get("clear_sent") is False and fixture["result"] == EXIT_OK
            and not fixture["notifier"].called and not fixture["sleeper"].called
            and not fixture["post"].called and not fixture["qrunner"].called
            and "lease" not in fixture["state"], str(fixture["detail"]))
    t.check("rc87 은 86(재주입 보류)과 다르다 — 86 은 clear 가 이미 나갔다",
            SKIPPED_RC == 87 and SKIPPED_RC not in HELD_RCS)
    # ★(0.14.42 · RR1-ROLE-3) rc 88 = 다른 집행자의 사이클 진행 중 — 송신 0건 · 실패 아님 · 통지·settle·사후검증·quiesce 해제 0회 ·
    #   보류 종결(held_noop)이라 '집행됨'이 아니다(그 통보가 미해결이면 쿨다운 뒤 게이트 3 이 같은 fire_id 를 다시 연다).
    fixture = execute_fixture(BUSY_RC)
    t.check("rc88: held_noop 종결(skipped · 진행 중) · EXIT_OK · 통지·settle·post_verify·quiesce 해제 0회",
            fixture["terminal"].get("phase") == HELD_PHASE and fixture["detail"].get("skipped") is True
            and fixture["detail"].get("clear_sent") is False and fixture["result"] == EXIT_OK
            and "진행 중" in (fixture["detail"].get("reason") or "")
            and not fixture["notifier"].called and not fixture["sleeper"].called
            and not fixture["post"].called and not fixture["qrunner"].called
            and "lease" not in fixture["state"], str(fixture["detail"]))
    t.check("rc88 은 87·86·보류 코드와 다르다", BUSY_RC == 88 and BUSY_RC not in HELD_RCS + (SKIPPED_RC, 86))

    held_notify_every = globals().get("HELD_NOTIFY_EVERY")
    for streak in (2, 3, 4, 5, 6, 7):
        fixture = execute_fixture(85, prior=(False,) * (streak - 1))
        cooldown = 600 if streak == 2 else 1200
        name = "비구조 보류 %d회째" % streak
        check_held_counts(name, fixture, streak, 0, cooldown)
        if type(held_notify_every) is int and held_notify_every > 0:
            check_held_notice(name, fixture, 1 if streak % held_notify_every == 0 else 0,
                              streak=streak, cooldown=cooldown)
        else:
            t.check("%s: HELD_NOTIFY_EVERY 통지 주기" % name, False,
                    "심볼 부재" if held_notify_every is None else "통지 주기는 양의 정수여야 한다")

    structural_output = "held-fixture rc=84 [diag=quiet_secs_unreported]\n" + residual_line
    fixture = execute_fixture(84, output=structural_output)
    detail = fixture["detail"]
    t.check("구조 rc84: structural=True·alive_evidence=None·키 0건·사유",
            detail.get("structural") is True and "alive_evidence" in detail
            and detail.get("alive_evidence") is None and detail.get("keys_sent") == "0건"
            and detail.get("reason") == "비파괴 보류(clear 송신 0건 · 키 송신 0건)")
    check_held_counts("구조 보류 첫 회", fixture, 1, 1, 300)
    check_held_notice("구조 보류 첫 회", fixture, 1)
    for name, prior, structural_streak, notify_count in (
            ("구조 보류 3회째", (True, True), 3, 1),
            ("구조 보류 4회째(상한 통지 반복 금지)", (True, True, True), 4, 0),
            ("혼합 held 4회째·구조 3회 도달", (True, False, True), 3, 1)):
        fixture = execute_fixture(84, prior=prior, output=structural_output)
        check_held_counts(name, fixture, len(prior) + 1, structural_streak, 1200)
        check_held_notice(name, fixture, notify_count, task_key="autopilot-held-limit")

    # 줄 단위 수치 보관: 최신 매치도 400줄 sink 절단과 최종 tail 절단에서 사라진다.
    fixture = execute_fixture(84, output=("[cycle] residual_window=3.4s\n" + residual_line
                              + "held-fixture padding\n" * 450))
    t.check("held·executor_exited: 450줄 뒤 sink 절단에도 마지막 실측 12.3 보존",
            "residual_window=" not in fixture["detail"].get("tail", "")
            and fixture["detail"].get("residual_window_secs") == 12.3
            and fixture["exited"].get("residual_window_secs") == 12.3)
    fixture = execute_fixture(84, output="held-fixture 실측 없음\n")
    t.check("held·executor_exited: 실측 없으면 수치 키 존재·None",
            all("residual_window_secs" in d and d["residual_window_secs"] is None
                for d in (fixture["detail"], fixture["exited"])))
    fixture = execute_fixture(-15, abort=True)
    t.check("in-flight abort: EXIT_KILL·정적 문면은 residual_window_note",
            fixture["result"] == EXIT_KILL and fixture["terminal"].get("phase") == "failed"
            and fixture["detail"].get("residual_window_note") == RESIDUAL_WINDOW_NOTE
            and "residual_window" not in fixture["detail"])

    cap_ctx = ctx_of(ledger={"cycles": 3, "last_terminal_phase": HELD_PHASE,
                            "last_terminal_ts": now_ts - 1000, "held_streak": 3,
                            "held_structural_streak": 3})
    notifier, spawner = Mock(), Mock()
    tick_output = io.StringIO()
    with patch.dict(globals(), dict(fixture["paths"], kill_switch=lambda: (False, ""),
                    sweep_ledger=lambda: {}, fetch_status=lambda: {}, roles=lambda: ["worker"],
                    read_ledger=lambda: ([], 0), _emit_observations=lambda *a: None,
                    collect_ctx=lambda *a: cap_ctx, escalate=notifier, _spawn_executor=spawner)), \
            patch.object(sys, "stdout", tick_output):
        save_state({})
        cap_result = cmd_tick(argparse.Namespace())
        cap_result2 = cmd_tick(argparse.Namespace())
    t.check("held 구조 상한 tick 2회: 스폰 0회·escalate 0회",
            cap_result == cap_result2 == EXIT_OK and spawner.call_count == 0
            and notifier.call_count == 0)
    cap_reports = [json.loads(line) for line in tick_output.getvalue().splitlines()]
    t.check("held 구조 상한 tick 2회: skip report 에 사유 보존",
            len(cap_reports) == 2 and all(r.get("result") == "skip"
                and r.get("roles") and r["roles"][0].get("pass") is False
                and r["roles"][0].get("reason") for r in cap_reports))

    # 18-b) ★홍수 전제 핀: 실제 wakeup 은 배달 후 pending 과 그 멱등키를 함께 지운다.
    print("[18-b] 실제 wakeup 배달 후 멱등키 소멸 (cys 셸 스텁)")
    wake_dir = os.path.join(tmpd, "wakeup-delivered-idempotency")
    stub_bin = os.path.join(wake_dir, "bin")
    wake_root = os.path.join(wake_dir, "root")
    for dirname in (stub_bin, wake_root, os.path.join(wake_dir, "home"),
                    os.path.join(wake_dir, "pack"), os.path.join(wake_dir, "state")):
        os.makedirs(dirname)
    stub_cys = os.path.join(stub_bin, "cys")
    stub_log = os.path.join(wake_dir, "cys-stub.log")
    with open(stub_cys, "w", encoding="utf-8") as f:
        f.write('#!/bin/sh\nprintf \'%s\\n\' "$*" >> "$CYS_STUB_LOG"\nexit 0\n')
    os.chmod(stub_cys, 0o755)
    wake_env = {"HOME": os.path.join(wake_dir, "home"),
                "CYS_PACK_DIR": os.path.join(wake_dir, "pack"),
                "CYS_STATE_DIR": os.path.join(wake_dir, "state"), "JAVIS_ROOT": wake_root,
                "JAVIS_WAKEUP_LIVENESS": "alive", "CYS_AUTOPILOT_NO_SEND": "0",
                "CYS_STUB_LOG": stub_log, "PYTHONDONTWRITEBYTECODE": "1",
                # wakeup 은 argv 의 literal cys 를 실행한다 — PATH 선두도 스텁에 고정.
                "PATH": stub_bin + os.pathsep + os.environ.get("PATH", "")}
    deliveries, pending_removed = [], []
    pending_path = os.path.join(wake_root, "_round", "wakeups", "pending",
                                "master__autopilot-held-limit.json")
    with patch.dict(globals(), {"CYS": stub_cys}), patch.dict(os.environ, wake_env):
        for _ in range(2):
            deliveries.append(escalate("동일 본문", task_key="autopilot-held-limit"))
            pending_removed.append(not os.path.exists(pending_path))
    stub_calls = []
    if os.path.exists(stub_log):
        with open(stub_log, encoding="utf-8") as f:
            stub_calls = [line.split()[0] for line in f if line.strip()]
    send_count, send_key_count = stub_calls.count("send"), stub_calls.count("send-key")
    wake_records = []
    wake_log = os.path.join(wake_root, "_round", "wakeups", "queue.jsonl")
    if os.path.exists(wake_log):
        with open(wake_log, encoding="utf-8") as f:
            wake_records = [json.loads(line) for line in f if line.strip()]
    t.check("동일 held-limit 본문 2회: 실제 wakeup 배달 뒤 멱등키 소멸 → send 2회",
            send_count == 2 and deliveries == [(True, ""), (True, "")]
            and pending_removed == [True, True]
            and [r.get("event") for r in wake_records] == ["queued", "delivered", "queued", "delivered"],
            "send=%d send-key=%d deliveries=%r pending_removed=%r" %
            (send_count, send_key_count, deliveries, pending_removed))

    print("\n결과: PASS %d / FAIL %d" % (t.ok, len(t.fail)))
    if t.fail:
        for n in t.fail:
            print("  - %s" % n)
        return EXIT_ERR
    return EXIT_OK


# ── main ──────────────────────────────────────────────────────────────
def main(argv=None):
    ap = argparse.ArgumentParser(description="컨텍스트 사이클 전자동 상태기계 (컴포넌트 1)")
    sub = ap.add_subparsers(dest="cmd")
    sub.add_parser("tick", help="개시 판정 1틱(짧게·집행은 detach)")
    ex = sub.add_parser("execute", help="집행자(내부용 — tick 이 detach 스폰)")
    ex.add_argument("--cycle-id", type=int, required=True)
    ex.add_argument("--role")
    sub.add_parser("audit", help="S0 shadow 오탐 oracle 집계")
    rs = sub.add_parser("reset", help="lockout 해제(사유 원장 기록)")
    rs.add_argument("--role", required=True)
    rs.add_argument("--reason", required=True)
    bv = sub.add_parser("bootstrap-verifier", help="검증자 pane 신설 + 워처 기동")
    bv.add_argument("--dry-run", action="store_true")
    bv.add_argument("--ensure", action="store_true",
                    help="[P0-1] 멱등 게이트: surface 실재+heartbeat 신선이면 no-op exit 0 "
                         "(워치독 잡용 — 중복 pane 0)")
    sub.add_parser("status", help="현재 모드·lease·게이트 판정(부수효과 0)")
    sub.add_parser("self-test", help="데몬 없이 픽스처 검증")
    args = ap.parse_args(argv)
    table = {"tick": cmd_tick, "execute": cmd_execute, "audit": cmd_audit, "reset": cmd_reset,
             "bootstrap-verifier": cmd_bootstrap_verifier, "status": cmd_status,
             "self-test": cmd_self_test}
    if args.cmd not in table:
        ap.print_help()
        return EXIT_ERR
    try:
        return table[args.cmd](args)
    except Exception as e:  # noqa: BLE001 — 최상위는 항상 코드로 답한다
        print("error: %s" % e, file=sys.stderr)
        return EXIT_ERR


if __name__ == "__main__":
    sys.exit(main())
