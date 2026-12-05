#!/usr/bin/env python3
"""javis_hud_bridge.py — 메타버스 오피스 수집·정규화 브리지 (DESIGN.md §3)

cys 데몬의 이벤트 스트림(`cys events`)과 스냅샷(`cys fleet/status --json`)을
WorldState(§4)로 정규화해 127.0.0.1 전용 HTTP(+SSE)로 내보낸다.

원칙:
  · 파이썬 stdlib만 사용 (외부 의존 0)
  · 읽기 전용 — 쓰기 API 없음, cys에 대한 호출도 관측 명령만 (R4)
  · 소음 필터·코얼레싱 (§6.3) — watchdog 무시, fx 초당 상한, 알림류 중복 병합
  · 이벤트 유실 방어 — --cursor-file 로 시퀀스 영속, 재시작 시 gap 없이 재개

기동:  cys run -- python3 bin/javis_hud_bridge.py
접속:  http://127.0.0.1:8765
"""
import base64
import glob
import json
import os
import re
import secrets
import signal
import socketserver
import subprocess
import sys
import threading
import time
from collections import defaultdict, deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from queue import Empty, Full, Queue
sys.dont_write_bytecode = True  # (0.14.56) SEAL-1 layer 4: before the spool leaf loader below (check_seal4, DESIGN-r3 §1)
# R-14 s1-home (INTEG-CIROWS3): the bundled python runs this file with -I, so the script folder is NOT on sys.path and
#   the javis_home resolver below would never load (silent fallback to the old default). Pack convention
#   (javis_checklist.py, javis_boot_node.py); contract tests/test_import_guard.py: nothing touches sys.path between
#   this guard and the sibling import.
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)
try:
    from javis_registry import retired_in_pack  # noqa: E402  (0.15.4 U1: a retired stock skill is not offered)
except ImportError:  # an older javis_registry.py beside this file: nothing is hidden
    def retired_in_pack(pack_dir, skill_dir):
        return False

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WEB_DIR = os.path.join(ROOT, "web")
STATE_DIR = os.environ.get("HUD_STATE_DIR") or os.path.join(ROOT, "state")  # 팩 편입 시 외부 지정
BIND = "127.0.0.1"
PORT = int(os.environ.get("HUD_PORT", "8642"))  # 8765는 이 장비에서 선점 실측 → 회피
FLEET_POLL_SECS = float(os.environ.get("HUD_POLL", "2.0"))
CYS = os.environ.get("HUD_CYS_BIN", "cys")
# P2-1 부서 이벤트 멀티 구독 슈퍼바이저
SUB_CAP = int(os.environ.get("HUD_SUB_CAP", "12"))     # 동시 구독 상한(런어웨이 방지)
SUB_BACKOFF_SECS = 2.0                                   # 구독 재수립 백오프(바닥 — W2 지수의 시작값)
SUB_BACKOFF_CAP_SECS = 60.0                              # W2: 급속 재종료 지수 백오프 상한
SUB_STABLE_RESET_SECS = 30.0                             # W2: 이만큼 살았으면 정상 구독 — 백오프 초기화
SUB_REVIVE_STABLE_SECS = 600.0                           # (0.14.49) a reader THREAD must live this long before its restart pacing resets
SUBS_HEALTH_MAX = 16                                     # (0.14.49) /health lists at most this many subscriptions (dead/errored first)
SUB_BEHIND_NOTE_SECS = 120.0                             # (0.14.49) main reader this far behind the daemon with no line -> one log line (observe only)
SUB_RECONCILE_SECS = 2.0                                 # 타깃 reconcile 주기
# Windows: 이 브리지는 콘솔 없는 cysd가 NO_WINDOW로 띄운다 — 콘솔 자식(cys.exe)을 그냥
# 스폰하면 새 콘솔 창이 할당된다(상주 events 자식 = AppData 경로 제목의 검은 WT 탭 실사고
# 2026-07-11). 이 파일의 모든 subprocess 호출에 **NOWIN 을 전개해 숨긴다. 타 OS 무동작.
NOWIN = {"creationflags": 0x08000000} if os.name == "nt" else {}


# ---------------------------------------------------------------- 0.14.44 B4 — 윈도우 판별·로그·수명줄
# 이 파일은 두 운영체제가 같이 쓴다. 소켓·신호·프로세스 동작에 기대는 변경(B4 의 1·5·6)은 윈도우에서 종전대로 돈다 —
# `HUD_WIN_NEW=1` 일 때만 새 동작(CI 윈도우 레인·실기 확인 뒤의 판에서 기본으로 바꾼다). 유닉스 흉내 계열의 파이썬
# (cygwin·msys)도 윈도우로 친다. 호출 때마다 판정한다(시험이 운영체제 이름을 바꿔치기해 볼 수 있게).
def _is_windows():
    return os.name == "nt" or sys.platform.startswith(("win", "cygwin", "msys"))


def _legacy_win():
    """윈도우이고 HUD_WIN_NEW=1 이 아니면 True — 시간 제한·포트 먼저·신호/수명줄/자식 정리는 종전대로."""
    return _is_windows() and os.environ.get("HUD_WIN_NEW") != "1"


def _req_timeout():
    """B4-1 요청 처리 시간 제한(초). HUD_REQ_TIMEOUT=0 이면 끔(None). 윈도우 종전은 제한 없음."""
    if _legacy_win():
        return None
    try:
        v = float(os.environ.get("HUD_REQ_TIMEOUT", "30"))
    except ValueError:
        v = 30.0
    return v if v > 0 else None


def _nostdin():
    """자식에게 표준입력을 물려주지 않는다(수명줄 파이프가 자식에게 새지 않게). 윈도우 종전은 그대로."""
    return {} if _legacy_win() else {"stdin": subprocess.DEVNULL}


def _has_escape(s):
    """(0.14.49) True when text decoded with errors="surrogateescape" carries a byte that was not valid UTF-8."""
    return any("\udc80" <= c <= "\udcff" for c in s)


_SUPERVISOR = None   # (0.14.49) set once in main(); read by health_body()
_SPOOL = None        # (0.14.56) the SpoolReader - set once in main() before its thread starts; read by health_body()


def _log(msg):
    """B4-3 브리지가 스스로 찍는 줄 — 머리 `[hud-bridge] ` 뒤에 시각과 스레드 이름. 한 번의 write 로 한 줄."""
    try:
        sys.stderr.write("[hud-bridge] %s [%s] %s\n" % (
            time.strftime("%Y-%m-%dT%H:%M:%S"), threading.current_thread().name, msg))
        sys.stderr.flush()
    except Exception:
        pass


BOOT_ID = secrets.token_hex(8)        # B4-4 기동 식별자 — 프로세스가 뜰 때마다 새 값
_STATS = {"timeouts": 0}              # B4-1 시간 제한으로 끊은 접속 수(/health 로만 센다 — 접속마다 로그 금지)
_STATS_LOCK = threading.Lock()
_CHILDREN = set()                     # B4-6 정리 대상 자식(이벤트 구독 Popen)
_CHILDREN_LOCK = threading.Lock()
BACKLOG_FX_SECS = 90.0   # 이보다 오래된 이벤트는 상태만 반영, fx(연출) 억제 — 콜드스타트 폭주 방지
CMD_MAX_LEN = 2000       # 조작 지시 텍스트 상한

# 오피스 디테일 v1.1 (§DESIGN-office-detail-v11) — EVT spool·칸반·verdict·전광판 데이터
def _work_folder():
    """S1-HOME: the ONE resolver of the owner's work folder (recorded path, else Desktop/cysjavis or the existing one)."""
    # Missing, broken (a syntax error is not an ImportError), failing (prints, exits) or not-a-path-answering resolver
    # (S1-HOME FIX 1, gemini r1): this file keeps its output, its stderr and its exit, and uses the old default.
    import contextlib
    import io
    try:
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            import javis_home
            p = javis_home.work_folder()
        if isinstance(p, str) and os.path.isabs(p):
            return p
    except (Exception, SystemExit):
        pass
    return os.path.expanduser("~/Desktop/cysjavis")


JAVIS_ROOT = os.environ.get("JAVIS_ROOT") or _work_folder()
TASKS_DIR = os.path.join(JAVIS_ROOT, "_round", "tasks")
ROUND_DIR = os.path.join(JAVIS_ROOT, "_round")
TRANSCRIPTS_DB = os.path.expanduser("~/.cys/transcripts.db")
# (0.14.56 X-8 CARRIER) The spool is no longer under STATE_DIR: each lane's spool is spool_path_for_pack(<lane pack>)
# from the leaf javis_spool_path.py, and STATE_DIR keeps one meaning - this bridge's private state (offsets
# evt_spool-<lane>.offset live here). A pre-0.14.56 STATE_DIR/evt_spool.offset is left in place, never read or deleted.
PRESENCE_HEAT_PATH = os.path.join(STATE_DIR, "presence_heat.json")
SPOOL_POLL_SECS = 1.0
SPOOL_ROTATE_BYTES = 4 * 1024 * 1024   # spool 무제한 성장 봉인 — 드레인 상태에서만 로테이션 (0.14.56: 보관 이름으로 rename, 삭제 없음)
SPOOL_SCHEMA = 1                       # (0.14.56) /health `spool_schema` (PLAN contract 3)
SPOOL_FLEET_WAIT_SECS = 60.0           # (0.14.56) no non-null fleet this long after start -> `_fleet` fleet_unavailable (latched, K7)
SPOOL_RECHECK_SECS = 60.0              # (0.14.56) re-run the self-check of a lane in FAULT or unverified this often (DESIGN-r2 1-5)
SPOOL_CHECK_TIMEOUT_SECS = 5.0         # (0.14.56) bound on one lane's `javis_event.py spool-path` child (DESIGN 3(D))
SPOOL_LEAF_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_spool_path.py")
SPOOL_READ_STATES = ("ok", "absent", "unverified")   # lane states that are read; every other lane state is a FAULT
SPOOL_FAULT_STATES = frozenset(("unknown_pack", "pack_missing", "mismatch", "over_cap", "lane_key_collision",
                                "leaf_missing", "fleet_unavailable"))
_SPOOL_ARCHIVE_RE = re.compile(r"^evt_spool\.\d{8}T\d{6}Z(?:-\d{1,2})?\.jsonl$")
# (0.14.56 slice H · CEO E5 "never re-read as new") A lane's offset record keeps the first bytes it has already read; a file at
# the live name is judged by those bytes (a pack install's copy and a restore keep them; inode/dev/mtime do not survive a copy).
SPOOL_HEAD_BYTES = 4096
# (slice H · F1-C) no rotation while a pack install can be between its copy and its swap (pack.rs install_staged/atomic_swap):
ROTATE_START_GRACE_SECS = 300.0        # G-a: the update path runs init-pack right after cysd (and so this bridge) starts
STAGING_FRESH_SECS = 600.0             # G-b: a `.pack-staging-init-*` sibling younger than this is a live install; older = residue
# (slice J · CEO release blocker 97f1ea3b) the size trigger: over this, G-a does not hold a rotation (a bridge restarted more often
# than the grace still rotates); G-b still does. 2 x SPOOL_ROTATE_BYTES - it must stay above it, or G-a never holds anything.
SPOOL_FORCE_ROTATE_BYTES = 8 * 1024 * 1024
_STAGING_PREFIX = ".pack-staging-init-"
KANBAN_POLL_SECS = 5.0
VERDICT_POLL_SECS = 5.0
BOARD_PERSIST_SECS = 60.0   # 히트 영속·비용 캐시 갱신 주기
REVIEW_KEEP = 10            # world.review.items 최신 유지 건수

# ---------------------------------------------------------------- 판정 (§5)
HOOK_ACTIVE_WINDOW = 30.0      # 최근 30s 내 도구 훅 → active
SELF_REPORT_FRESH = 300.0      # 자기보고 신선 기준
# Rust cys.rs `CTX_SELF_REPORT_MAX_AGE_SECS` · TS ctxpick.ts · Py javis_report.py 와 같은 값 — 바꿀 때 네 자리 함께
CTX_SELF_REPORT_MAX_AGE_S = 300
IDLE_WAITING = 300
IDLE_DROWSY = 3600
STATE_MAP = {"working": "active", "waiting": "waiting", "quiescing": "quiescing"}


def judge_presence(node, now, last_hook_ts):
    """(presence, confidence) 판정 — DESIGN.md §5 우선순위 표 그대로.

    node: fleet surface dict. last_hook_ts: 해당 surface의 마지막 hook 시각(없으면 None).
    """
    if node.get("exited") or node.get("agent_alive") is False:
        return "dead", 1.0
    if last_hook_ts is not None and (now - last_hook_ts) <= HOOK_ACTIVE_WINDOW:
        return "active", 0.95
    st = node.get("status") or {}
    state = st.get("state")
    age = st.get("age_secs")
    if state in STATE_MAP and age is not None and age < SELF_REPORT_FRESH:
        return STATE_MAP[state], 0.9
    idle = node.get("idle_secs")
    stale_penalty = 0.15 if (state and age is not None and age >= SELF_REPORT_FRESH) else 0.0
    if idle is None:
        return "unknown", 0.3
    if idle < IDLE_WAITING:
        return "waiting", 0.7 - stale_penalty
    if idle < IDLE_DROWSY:
        return "drowsy", 0.7 - stale_penalty
    return "sleeping", 0.7 - stale_penalty


def compute_activity(hook_count_60s, lines_per_sec):
    """활동 강도 0..1 (§7-3): hook 빈도와 출력량 중 큰 쪽. 상한 정규화."""
    h = min(hook_count_60s / 20.0, 1.0)
    l = min(max(lines_per_sec, 0.0) / 15.0, 1.0)
    return round(max(h, l), 3)


def pick_ctx(node):
    """ctx% 선택: 사망 게이트 → 실측(usage.ctx_pct·statusline) > 신선한 자기보고(status.context_pct).

    ★실측 축의 낡음(0.14.31 감사 정정): 데몬(cysd usage.rs)이 낡은 실측을 None 으로 지우는 범위는
      **휴리스틱 매핑뿐**이다 — `mapping_is_fresh` 는 등록 매핑(SessionStart 등록 = 통상의 claude 경로)의
      나이를 보지 않고, `idle_stale_transition` 은 source=="statusline" 을 건드리지 않으며, `collect_tick`
      은 exited·agent_meta 없는 좌석을 건너뛴다 → 등록·statusline·종료 좌석의 ctx_pct 는 마지막 값에
      **동결**된 채 실린다. 실측에 300s 나이 게이트를 걸지 않는다(idle 이어도 산 좌석의 실측은 정확 ·
      master 결정).
    ★사망 게이트(성찰 2회 수정 · javis_report.pick_node_ctx / Rust ctx_cell / TS pickCtx 와 같은 규칙):
      `exited is True`(pane 종료 · state.rs reader EOF) 또는 `agent_alive is False`(워치독 관측 사망 확정)
      면 None(판정 불가) — 죽은 좌석의 동결 실측이 `ctx_critical`(_node_view · ctx >= 90)·"/clear 임박"
      (office3d) 을 올리지 않는다. judge_presence 의 dead 판정과 같은 두 축이라 presence=dead 인 노드의
      ctx 는 항상 None. None/부재(구버전 데몬 키 없음·미관측)·exited False·agent_alive True 는 게이트를
      **열지 않는다** — null 을 사망으로 접으면 미관측 좌석 전부가 판정 불가가 된다.
    ★실패 방향: 못 재면 None(HUD 는 빈 칸/`?` — 값으로 위장하지 않는다). 사망 게이트가 틀리면 '산 좌석의
      ctx 가 빈 칸'(경보 누락) 쪽으로 무너지지, 죽은 좌석이 경보를 울리는 쪽으로는 무너지지 않는다.
      잔여 한계: 한 번도 관측되지 않은 채(agent_alive None) 죽은 좌석과 사망 뒤 워치독 틱 전의 창은
      잡히지 않는다(의도).
    """
    # 사망 게이트 — 실패 방향: 산 좌석을 죽었다고 오판하면 ctx 빈 칸(경보 누락) 쪽으로 무너진다.
    if node.get("exited") is True or node.get("agent_alive") is False:
        return None
    u = node.get("usage") or {}
    if isinstance(u.get("ctx_pct"), (int, float)):
        return u["ctx_pct"]
    st = node.get("status") or {}
    age = st.get("age_secs")
    if (isinstance(st.get("context_pct"), (int, float)) and isinstance(age, int)
            and age <= CTX_SELF_REPORT_MAX_AGE_S):
        return st["context_pct"]
    # 실패 방향: 못 재면 None(HUD는 빈 칸/`?` — 값으로 위장하지 않음).
    return None


# ------------------------------------------------------------ 코얼레싱 (§6.3)
# watchdog.* 는 route_event 가 startswith 로 선차단·dog_fx 가 kill/alert 변환 — NOISE_NAMES 는
# 그 외 소음용(현재 비어 있음). "watchdog.proc_count" 는 실이벤트명이 proc_count_high 라 도달불가
# 死엔트리였으므로 제거(reviewer1 minor).
NOISE_NAMES = set()
ALERT_COALESCE = {  # (이벤트명 → 동일 surface 재발화 억제 윈도 s)
    "health.alert": 30.0,
    "master.deadman": 60.0,
    "master.idle": 120.0,     # G2 W3-B: 정보성 침묵 신호 — pane.idle 과 동률(120s) 코얼레스
    "pane.idle": 120.0,
    "schedule.fired": 10.0,
    "schedule.error": 30.0,
    "watchdog.dog.kill": 10.0,    # D4 강아지 fx kill ≤1건/10s (kind별 분리 — kill 이 alert 에 안 밀림)
    "watchdog.dog.alert": 10.0,   # D4 강아지 fx alert ≤1건/10s
}
FX_BUDGET_PER_SEC = 20


class Coalescer:
    """알림류 (name,surface) 윈도 병합 + fx 전역 초당 예산. 상태(patch)는 여기 안 거침."""

    def __init__(self, budget=FX_BUDGET_PER_SEC):
        self.last_seen = {}
        self.budget = budget
        self.bucket = budget
        self.bucket_ts = None  # 첫 allow의 now 기준으로 지연 초기화 (시간축 혼선 방지)
        self._lock = threading.Lock()   # events_loop·spool_loop 공유 → allow() 스레드 안전

    def allow(self, name, surface_id, now=None):
        now = time.monotonic() if now is None else now
        with self._lock:
            if self.bucket_ts is None:
                self.bucket_ts = now
            # 전역 예산 (초당 리필 · 음수 경과 가드)
            self.bucket = min(self.budget,
                              self.bucket + max(0.0, now - self.bucket_ts) * self.budget)
            self.bucket_ts = now
            if self.bucket < 1:
                return False
            win = ALERT_COALESCE.get(name)
            if win is not None:
                key = (name, surface_id)
                last = self.last_seen.get(key)
                if last is not None and (now - last) < win:
                    return False
                self.last_seen[key] = now
            self.bucket -= 1
            return True


# ------------------------------------------------------- 조작 게이트 (T3 · §R4 해제)
# 위협모델: 실경계 = 브라우저 안 원격 웹페이지의 localhost CSRF (로컬 프로세스는
#   이미 cys를 직접 호출 가능하므로 경계 밖 — 이 게이트의 목적이 아니다).
# 방어: 기동 시 랜덤 토큰(HTML 주입) + 커스텀 헤더 X-HUD-Token(=preflight 강제,
#   OPTIONS는 무조건 deny) + Origin allowlist + 대상 surface allowlist(실존만)
#   + 제어문자·개행 제거 + 길이 상한 + fail-closed + 감사 로그.
# 근본한계(명문화 · 원칙5):
#   ① 대상 surface가 shell 프롬프트 상태면 Return 주입 = 즉시 실행이다. 이는 기능
#      그 자체이며 신뢰 주체(오너)의 실수 방지를 위해 개행 제거·1줄 강제만 한다.
#   ② GET / 를 읽을 수 있는 로컬 주체는 토큰을 얻는다 — localhost 바인딩이 경계.
# v2 부서 한정 키(DESIGN-dept-qualified-keys-v2 §3·C2): 정식 노드 키는 <slug>@surface:N.
# 구분자 @ (v2.0의 # 교체 — # 은 URL fragment 라 /peek GET 에서 서버에 키가 잘려 도달).
CMD_KEY_RE = re.compile(r"^[a-z0-9_-]{1,32}@surface:\d{1,8}$")
CTRL_CHARS = re.compile(r"[\x00-\x1f\x7f]")


def allowed_origins(port):
    return {f"http://127.0.0.1:{port}", f"http://localhost:{port}",
            "tauri://localhost", "http://tauri.localhost"}


def cors_header_for(method, origin, origins):
    """GET 읽기 응답에 붙일 CORS 허용 origin 판정 (순수 함수 — 자기공격 테스트 대상).

    CC(tauri webview·교차출처)의 /world 프로브 fetch가 응답을 읽을 수 있게
    allowlist(조작 게이트와 동일 SOT=allowed_origins) 정확 일치 + GET 한정으로만
    Access-Control-Allow-Origin을 에코한다. 그 외(POST·미지 origin·"null"·부재)는
    전부 None(무헤더 = deny-by-default) — 원격 웹페이지의 localhost 읽기 차단 불변.
    POST /command 방어(커스텀 헤더=preflight 강제·OPTIONS 무조건 deny)도 불변.
    """
    if method == "GET" and origin is not None and origin in origins:
        return origin
    return None


def gate_command(body, token_header, expected_token, origin, origins, known_keys):
    """조작 요청 판정 (순수 함수 — 자기공격 테스트 대상).

    반환 (ok, err, cleaned): ok=False면 err=거부 사유. deny-by-default —
    모든 검사를 통과한 요청만 allow, 판정 불능은 전부 거부(fail-closed).
    """
    if not expected_token or not token_header or \
       not secrets.compare_digest(str(token_header), str(expected_token)):
        return False, "bad_token", None
    if origin is not None and origin not in origins:
        return False, "bad_origin", None            # 교차출처 브라우저 확정 신호
    if not isinstance(body, dict):
        return False, "bad_body", None
    key = body.get("key")
    if not isinstance(key, str) or not CMD_KEY_RE.match(key):
        return False, "bad_key_format", None
    if key not in known_keys:
        return False, "unknown_target", None        # 실존 fleet allowlist 밖 → deny
    text = body.get("text")
    if not isinstance(text, str):
        return False, "bad_text", None
    text = CTRL_CHARS.sub(" ", text).strip()        # 제어문자·개행 → 공백 (1줄 강제)
    if not text or len(text) > CMD_MAX_LEN:
        return False, "bad_text_len", None
    return True, None, {"key": key, "text": text}


# ---------------------------------------------- v2 부서 한정 키 (§3 · §4b)
SLUG_RE = re.compile(r"^[a-z0-9_-]{1,32}$")


def normalize_slug(raw):
    """레지스트리 키 → 계약 문자셋(^[a-z0-9_-]{1,32}$) 정규화. fail-open 금지.

    소문자화 → 허용 외 문자 '-' 치환 → 32자 절단. 충돌 해소(-N 서픽스)는 호출자(부서 루프) 몫.
    빈 결과는 'dept' 로 대체(정식 키 생성 보장).
    """
    s = re.sub(r"[^a-z0-9_-]", "-", (raw or "").strip().lower())[:32]
    return s or "dept"


def spool_lane_keys(rows):
    """(0.14.56 X-8 CARRIER · DESIGN-r3 §2 "Lane key (one rule)") [(lane_key, is_base)] per `cys fleet --json` row.

    The base row is the FIRST row whose `socket` is null (cys run_fleet emits the base first, socket null, dept "main");
    its key is "main". Every other row: normalize_slug(row.dept if not None else row.department) - the old-CLI
    fallback of _annotate_depts. No collision suffix here: a dept row keyed "main", or two rows with one key, is a
    lane_key_collision for the reader (the key names the offset file and is compared with an explicit key's prefix).
    """
    out, base_seen = [], False
    for r in rows:
        if not base_seen and r.get("socket") is None:
            base_seen = True
            out.append(("main", True))
            continue
        raw = r.get("dept")
        out.append((normalize_slug(raw if raw is not None else r.get("department")), False))
    return out


def full_key(slug, surface_ref):
    """정식 노드 키 <slug>@surface:N. surface_ref 부재 시 None (귀속 불능 노드)."""
    if not surface_ref:
        return None
    return "%s@%s" % (slug, surface_ref)


def node_key(s):
    """노드 정식 키 — merge_fleet 가 주석한 _full_key 우선.

    미주석(부트 전·구 테스트 fixture) 시 bare surface_ref 폴백 — 하위호환 경로(계약 §5).
    실운영에선 merge_fleet 가 매 스냅샷에서 _full_key 를 부여하므로 항상 정식 키가 반환된다.
    """
    return s.get("_full_key") or s.get("surface_ref")


_SEAT_NUM = re.compile(r"\+?[0-9]+")      # 좌석 번호 문자열 — ASCII 숫자만(파이썬 isdigit/int 의 유니코드 숫자 배제)
_U64_MAX = (1 << 64) - 1
_U64_MAX_DIGITS = len(str(_U64_MAX))      # 20 — 선행 0 을 뺀 자릿수가 이보다 길면 u64 를 넘는다(좌석 번호일 수 없다)


def injected_from_key(slug, raw):
    """`surface.input_injected` 의 `from` → 소스 좌석의 정식 노드 키. **좌석이 아니면 None**(= HUD 의 '외부').

    ★(0.14.43 · J3) 데몬은 pane 밖 CLI 의 발신 표기로 `from` 에 좌석 번호가 아닌 **표시용 라벨 문자열**
    (`cli:send`·`cli:inject`·`cli:drain`·`cli:<사용자값>`)을 싣는다. 종전 `f"{slug}@surface:{from}"` 은 `from`
    이 좌석 번호임을 전제해 `main@surface:cli:send` 라는 **없는 노드 키**를 만들었고, HUD 틱 문구가 '외부' 대신
    그 문자열이 됐다. 좌석 판별은 데몬(`cys::parse_surface_ref` — 앞뒤 공백 제거 · 선택적 `surface:` 접두 · u64)과
    같다: JSON 정수 · `"surface:N"` · `"N"` 만 좌석이다. 불리언(파이썬에서 int 의 하위형)·실수·음수·None·빈 문자열·
    그 밖의 문자열(라벨)은 전부 None 이다.

    ⚠스큐 안전(ADR-2): 구버전 데몬의 `from`(좌석 정수)은 종전과 **같은 키**를 낸다 — 라벨을 모르는 데몬도 무해하다.
    """
    if isinstance(raw, bool):
        return None
    if isinstance(raw, int):
        n = raw
    elif isinstance(raw, str):
        t = raw.strip()
        if t.startswith("surface:"):
            t = t[len("surface:"):]
        if not _SEAT_NUM.fullmatch(t):
            return None
        # ★(0.14.43 · R1F-PK · S3 minor 1) 숫자 문자열 하나가 구독 스레드를 죽이지 못한다 — 파이썬 `int()` 는 4300자리를 넘는 십진
        #   문자열에 `ValueError` 를 낸다(종전엔 이 예외가 `_reader` 밖으로 나가 이벤트 구독 스레드가 끝나고 다시 뜨지 않았다).
        #   선행 0 을 뺀 자릿수가 u64 최대값(20자리)을 넘으면 `int()` 를 부르기 전에 '좌석 아님' 으로 거른다 — 데몬(`parse_surface_ref`)도
        #   오버플로로 실패하는 값이다. 선행 0 은 값이 아니라 길이일 뿐이라 벗긴 뒤 변환한다(데몬의 u64 파싱은 `007` 도 7 로 받는다).
        #   `try` 는 그래도 남겨 둔 방어선이다 — 이 함수는 어떤 입력에도 예외를 내지 않는다.
        digits = t.lstrip("+").lstrip("0")
        if len(digits) > _U64_MAX_DIGITS:
            return None
        try:
            n = int(digits or "0")
        except ValueError:
            return None
    else:
        return None
    if not 0 <= n <= _U64_MAX:
        return None
    return "%s@surface:%d" % (slug, n)


# ------------------------------------------------------------------ 월드
# ★W14 S16 — 파일명 정규식이 **숫자·하이픈을 통째로 탈락**시켰다. 종전 `[A-Z_]+`는
# `WORKER_2_TODO.md`·`REVIEWER-GEMINI_TODO.md`를 아예 매치하지 못해 HUD에서 **표시 자체가
# 사라졌다**. 둘 다 실재 형태다 — `cys todo-path`가 role `worker-2`에 대해 실제로 만드는
# 이름이고, 하이픈판은 손기동 산출물로 실측된다. 문자집합을 role 라벨공간에 맞춘다.
TODO_ROLE = re.compile(r"(?:^|/)(?P<r>[A-Za-z0-9_-]+)_TODO\.md$")
# 파일명 → role 라벨 정규화는 **소문자화 + 언더스코어→하이픈** 한 규칙이다
# (`javis_report.node_label`·`javis_todo_stamp.owner_from_filename`과 **같은 규칙**).
# 종전의 하드코딩 dict는 이 규칙과 결과가 동일하면서 새 역할이 생길 때마다 조용히
# 누락되는 표면만 늘렸다 — 규칙 하나로 수렴시킨다.
TODO_ROLE_MAP = {"MASTER": "master", "WORKER": "worker", "CSO": "cso",
                 "REVIEWER_GEMINI": "reviewer-gemini", "REVIEWER_AGY": "reviewer-agy",
                 "REVIEWER_CODEX": "reviewer-codex"}


def normalize_role_label(raw):
    """role 라벨공간(소문자·하이픈)으로 수렴시킨다. 빈 값이면 None.

    ⚠라벨은 게이트·HUD의 **조인 키**다. 한 글자만 어긋나도 조인이 조용히 전패한다
    (`javis_report.decl_label`이 같은 이유로 같은 정규화를 한다).
    """
    s = (raw or "").strip().lower().replace("_", "-")
    return s or None


def todo_label(path, entry):
    """이 todo 항목의 라벨 — **선언 `owner`가 1순위**, 없으면 파일명 폴백(D3 해소).

    ★W14 S16 — 데몬은 `todo.updated`에 owner를 실으면서 `org.status`에는 싣지 않았고,
    브리지는 **어느 쪽도 읽지 않았다**. 그래서 선언이 소거하려던 파일명→역할 추론(D3)이
    HUD(C4)에 그대로 생존했다 — 실측: 선언 `owner=cso`인데 HUD 라벨은 `worker`.
    선언이 유일한 진실이라는 ADR-1이 마지막 소비자에서 지켜지지 않았다.

    ⚠스큐 안전(ADR-2): 구버전 데몬은 `owner`를 싣지 않는다 → 파일명 폴백 = 종전 동작 그대로.
    """
    owner = normalize_role_label((entry or {}).get("owner"))
    if owner:
        return owner
    m = TODO_ROLE.search(path or "")
    if not m:
        return None
    raw = m.group("r")
    return normalize_role_label(TODO_ROLE_MAP.get(raw, raw))

# C4: 데몬(C2)이 실은 선언 판정 → HUD 구분 표시 라벨.
# 집계에 남아 있는 비-counted 판정은 이 둘뿐이다 — retired·foreign-scope 는 데몬이 애초에
# 등재하지 않는다(설계 §4-5). `counted` 와 미지 판정은 라벨을 달지 않는다.
TODO_FLAG_BY_VERDICT = {
    "unclaimed": "미선언",      # 선언 없음·깨짐 — 주인을 기계가 확정하지 못한 파일
    "orphan-scope": "고아",     # 실재하지 않는 팩을 가리킴(부서 teardown·개명 흔적)
}


def todo_flag(entry):
    """todo 항목(또는 todo.updated payload)의 판정 라벨. 표시할 것이 없으면 None.

    ⚠**스큐 안전(ADR-2)**: 팩은 pack 채널로, 데몬은 앱 릴리스로 배송돼 **스큐가 정상 상태**다.
    구버전 데몬은 `verdict` 를 싣지 않으므로 `.get()` 기본값으로 None → 표시·프레임이 종전과
    완전히 동일하다. 양측은 서로를 전제하지 않는다.

    ⚠**온보딩 방어(설계 §6)**: 미선언은 **경고가 아니라 정보**다. 신규 사용자가 손으로 쓴 todo 에
    경고가 쏟아지면 첫 경험이 훼손된다 — 라벨만 달고 진행률(done/total)은 그대로 보여준다.
    """
    return TODO_FLAG_BY_VERDICT.get((entry or {}).get("verdict"))


def with_todo_flag(entry):
    """항목에 표시 라벨(`flag`)을 얹은 사본. 달 라벨이 없으면 **원본 그대로** 돌려준다
    (구버전 데몬·정상 파일에서 프레임이 한 바이트도 달라지지 않게 하는 스큐 안전 경로)."""
    flag = todo_flag(entry)
    if flag is None:
        return entry
    out = dict(entry)
    out["flag"] = flag
    return out


class World:
    """WorldState 보유·병합·직렬화 (계약 v1 · §4)."""

    def __init__(self):
        self.lock = threading.Lock()
        self.departments = []          # fleet 원본 (surfaces 포함)
        self.daemon = {}
        self.todo = {}                 # path → {done,total,age_secs}
        self.seq = 0
        # P2-3(잠복 결함 2호): 4맵을 sid 단독 키 → 정식 노드 키(<slug>@surface:N)로 전환.
        # sid 는 부서 데몬별이라 비유일 — sid 키 유지 시 동번호 부서가 hook·activity·flag 상호 오염.
        self.hooks = defaultdict(deque)      # node_key → 최근 hook ts deque
        self.line_hist = {}            # node_key → (line_count, ts)
        self.line_rate = {}            # node_key → lines/s
        self.flags = defaultdict(dict)  # node_key → {flag: expiry_ts}
        self.server_room = {}          # pid → {cmd, scoped}
        self.prev_nodes = {}           # key → 직전 노드 스냅샷 (diff용)
        # v2 부서 한정 키(§4b) — 소켓 캐리·지연 히트 마이그레이션
        self.sockets = {}              # full_key → socket 경로|None(본부) (M1 스냅샷 캐리)
        self.pending_heat = {}         # 부팅 시 보존한 bare 키 히트 (첫 merge 후 승격·M2)
        self.heat_migrated = False     # bare→정식 히트 승격 1회 게이트
        self._dept_fallback_warned = False  # dept 필드 부재 폴백 1회 경고
        # 오피스 디테일 v1.1 — 상단 필드·노드 확장 필드
        self.progress = {}             # node key → {task,stage,pct,detail,ts}  (기능 6)
        self.run = {}                  # node key → {queued,active,done_today,failed_today} (기능 7)
        self.run_date = None           # done/failed_today 로컬 날짜 롤오버 기준
        self.blocked = []              # [{task,blocked_by,key,ts}] (기능 8)
        self.kanban = {"ts": 0, "tasks": []}    # (기능 9)
        self.review = {"ts": 0, "items": []}    # (기능 10)
        self.heat_acc = {}             # node key → {"active":[24],"total":[24]} (기능 12)
        self.heat_hour = None          # 링 버킷 롤오버 기준 시각(hour)
        self.cost_cache = {"ts": 0.0, "value": {"usd": None, "tokens": None}}
        self.prev_top = {}             # patch_top 직전값 비교 (field → value)
        self.fleet_gen = 0             # (0.14.56) count of merge_fleet calls that carried a non-null fleet (spool startup gate)

    # --- 수집 반영 ---
    def note_hook(self, key, ts):
        dq = self.hooks[key]
        dq.append(ts)
        while dq and ts - dq[0] > 60.0:
            dq.popleft()

    def set_flag(self, key, flag, ttl):
        self.flags[key][flag] = time.time() + ttl

    def live_flags(self, key, now):
        f = self.flags.get(key) or {}
        return sorted(k for k, exp in f.items() if exp > now)

    def apply_usage(self, surface_id, payload, slug="main"):
        """usage.updated → 해당 노드 usage 즉시 갱신. 성공 시 노드 정식 key 반환.

        P2-2: 이벤트가 도착한 구독의 slug 스코프로 조회한다(C3 본부 한정을 일반화 — 각 부서
        구독은 자기 데몬 surface_id 만 발급하므로 slug 로 스코프해 동번호 부서 오귀속·순서 의존 소거).
        기본값 "main" 은 단일 구독(P1) 하위호환.
        """
        with self.lock:
            for d in self.departments:
                if d.get("_slug") != slug:
                    continue
                for s in d.get("surfaces", []):
                    if s.get("surface_id") == surface_id:
                        s["usage"] = payload
                        return node_key(s)
        return None

    def socket_for(self, full_key):
        """정식 키 → (found, socket|None). 스냅샷(M1)에 없으면 (False, None) = fail-closed.

        found=True·socket=None 은 본부 노드(기본 소켓 사용) — /command·/peek 가 --socket 을 생략한다.
        found=False 는 미지 키 → 조작 거부.
        """
        with self.lock:
            if full_key in self.sockets:
                return True, self.sockets[full_key]
        return False, None

    def has_full_key(self, full_key):
        """현재 fleet 스냅샷에 정식 키가 실존하는지 (귀속 사다리 ① 존재 검증)."""
        with self.lock:
            return any(node_key(s) == full_key for d in self.departments
                       for s in d.get("surfaces", []))

    def unique_full_key_for_ref(self, ref, lane=None):
        """bare surface_ref 가 fleet 에서 정확히 1개 surface 에만 있으면 그 정식 키 (귀속 사다리 ②).

        (0.14.56) lane 이 주어지면 그 레인(`_lane`)의 노드만 본다 — 스풀 레코드는 자기 레인 안에서만 귀속된다(DESIGN-r3 §2).
        """
        if not ref:
            return None
        with self.lock:
            hits = [node_key(s) for d in self.departments if lane is None or d.get("_lane") == lane
                    for s in d.get("surfaces", []) if s.get("surface_ref") == ref]
        return hits[0] if len(hits) == 1 else None

    def spool_rows(self):
        """(0.14.56) Copies of the fleet rows the spool reader needs. `pack_dir` is read here only - the world snapshot
        projects explicit department fields and never carries it to the office page."""
        with self.lock:
            return [{"dept": d.get("dept"), "department": d.get("department"), "socket": d.get("socket"),
                     "pack_dir": d.get("pack_dir")} for d in self.departments]

    def dept_targets(self):
        """현재 fleet 의 구독 타깃 {slug: socket|None} (P2-1 슈퍼바이저 reconcile 입력).

        각 부서의 socket 은 merge_fleet 가 주석한 dept["socket"](본부=None). 첫 등장 slug 만 채택.
        """
        with self.lock:
            out = {}
            for d in self.departments:
                slug = d.get("_slug")
                if slug and slug not in out:
                    out[slug] = d.get("socket")
            return out

    @staticmethod
    def _todo_rank(path, entry):
        """정본 선출 정렬 키(작을수록 우선). 상세 근거는 `snapshot`의 주석."""
        e = entry or {}
        done, total = e.get("done") or 0, e.get("total") or 0
        pending = total > 0 and done < total
        return (0 if e.get("owner") else 1,      # ① 선언 owner 보유
                0 if pending else 1,             # ② 미완 우선(완료가 미완을 덮지 않는다)
                e.get("age_secs") or 0,          # ③ 최신
                path or "")                      # ④ 결정론 tie-break

    def apply_todo(self, path, done, total, verdict=None, owner=None):
        with self.lock:
            ent = self.todo.setdefault(path, {})
            ent["done"], ent["total"], ent["age_secs"] = done, total, 0
            # owner 는 신버전 데몬만 싣는 선택 필드다(ADR-2 스큐 안전 — verdict 와 같은 규칙).
            # 부재면 기존 값을 **지우지 않는다**: 구버전 이벤트 한 건이 스냅샷의 라벨 진실을
            # 파일명 추론으로 되돌리면 안 된다.
            if owner:
                ent["owner"] = owner
            # verdict 는 신버전 데몬만 싣는 선택 필드다(ADR-2 스큐 안전). 부재면 기존 항목의
            # 판정을 지우지 않고 그대로 둔다 — 구버전 이벤트가 스냅샷의 라벨을 지워버리면
            # 미선언·고아가 무음으로 되돌아간다.
            if verdict is not None:
                ent["verdict"] = verdict
                flag = todo_flag(ent)
                if flag is None:
                    ent.pop("flag", None)   # counted 로 전이 = 라벨 해제
                else:
                    ent["flag"] = flag

    def apply_ledger(self, name, payload):
        if name == "ledger.registered":
            self.server_room[payload.get("pid")] = {
                "cmd": (payload.get("cmd") or "")[:80], "scoped": payload.get("scoped")}
        elif name == "ledger.killed":
            self.server_room.pop(payload.get("pid"), None)

    def _annotate_depts(self, new_deps):
        """부서별 slug 정규화(충돌 -N 서픽스)·정식 키·dept_label·socket 을 surface 에 주석.

        self.sockets 스냅샷(full_key → socket|None) 재구성(M1). (lock 보유 상태 호출 — 재진입 금지.)
        dept 필드 부재(구 cys 조합) 시 display_name 정규화 폴백 + 1회 경고(계약 §4b·§5).
        """
        used = set()
        sockets = {}
        for d in new_deps:
            raw_dept = d.get("dept")
            if raw_dept is None:   # 구 cys: dept 필드 없음 → display_name 정규화 폴백 + 1회 경고
                raw_dept = d.get("department")
                if not self._dept_fallback_warned:
                    sys.stderr.write(
                        "[hud-bridge] warn: fleet dept 필드 부재 — display_name 정규화 폴백\n")
                    self._dept_fallback_warned = True
            base = normalize_slug(raw_dept)
            slug = base
            n = 2
            while slug in used:   # 충돌 해소: base-2, base-3 … (32자 상한 유지)
                slug = "%s-%d" % (base[:29], n)
                n += 1
            used.add(slug)
            label = d.get("department") or slug
            socket = d.get("socket")   # 문자열 경로 또는 None(본부)
            d["_slug"] = slug
            d["_dept_label"] = label
            for s in d.get("surfaces", []):
                fk = full_key(slug, s.get("surface_ref"))
                s["_full_key"] = fk
                s["_dept_label"] = label
                s["_dept"] = slug
                if fk is not None:
                    sockets[fk] = socket
        for d, (lane, _base) in zip(new_deps, spool_lane_keys(new_deps)):
            d["_lane"] = lane   # (0.14.56) the spool lane this row's nodes belong to (lane-scoped attribution)
        self.sockets = sockets

    def _migrate_pending_heat(self):
        """부팅 시 보존한 bare 키 히트를 첫 fleet 기준 정식 키로 1회 승격 (M2 · lock 보유 호출).

        부팅 순서상 load_heat(main 1333) < 첫 merge_fleet(스레드 기동 후) 이라 즉시 승격 불가 —
        유일 매칭(bare surface_ref 가 정확히 1개 surface)만 정식 키로 승격, 실패분은 폐기한다.
        """
        for bare, v in self.pending_heat.items():
            hits = [node_key(s) for d in self.departments for s in d.get("surfaces", [])
                    if s.get("surface_ref") == bare]
            if len(hits) == 1 and hits[0] and hits[0] not in self.heat_acc:
                self.heat_acc[hits[0]] = v
        self.pending_heat = {}
        self.heat_migrated = True

    def merge_fleet(self, fleet, status):
        """스냅샷 병합 → (patch 프레임 목록, 구조변화 여부). 부재 시 이전 유지."""
        with self.lock:
            if status:
                self.daemon = status.get("daemon") or self.daemon
                self.daemon["paused"] = status.get("paused", False)
                for p, t in (status.get("todo") or {}).items():
                    # C4: 데몬이 실은 선언 판정을 표시 라벨로 승격(미선언/고아 구분).
                    # 플래그 부재(구버전 데몬)면 t를 그대로 둔다 — 종전과 동일 동작.
                    self.todo[p] = with_todo_flag(t)
                self.seq = self.daemon.get("latest_seq", self.seq)
            structural = False
            if fleet:
                self.fleet_gen += 1   # (0.14.56) a non-null fleet was merged - opens the spool startup gate (DESIGN-r3 §2)
                new_deps = fleet.get("departments") or []
                self._annotate_depts(new_deps)   # 정식 키·socket 주석 (구조 비교 전 선행)
                # 정식 키 기준 구조 비교 — 동번호 부서 surface_ref 충돌로 인한 오탐 제거
                old_keys = {node_key(s) for d in self.departments
                            for s in d.get("surfaces", [])}
                new_keys = {node_key(s) for d in new_deps
                            for s in d.get("surfaces", [])}
                # D5: (slug, label) 튜플 비교 — display_name 개명만 바뀌어도 structural=True
                # → 전체 재빌드 유발(층 라벨 재시작 없이 반영). 개명은 드문 이벤트, 재빌드 비용 수용.
                old_shape = [(d.get("_slug"), d.get("_dept_label")) for d in self.departments]
                new_shape = [(d.get("_slug"), d.get("_dept_label")) for d in new_deps]
                structural = (old_keys != new_keys) or (old_shape != new_shape)
                # 출력량 변화율 (line_count 델타)
                now = time.time()
                for d in new_deps:
                    for s in d.get("surfaces", []):
                        # P2-3: 정식 키로 line 이력 추적 — 동번호 부서 간 activity 오염 제거
                        nk = node_key(s)
                        lc = s.get("line_count") or 0
                        prev = self.line_hist.get(nk)
                        if prev and now > prev[1]:
                            self.line_rate[nk] = max(0.0, (lc - prev[0]) / (now - prev[1]))
                        self.line_hist[nk] = (lc, now)
                self.departments = new_deps
                if not self.heat_migrated:   # 첫 실 fleet 병합 시점에 히트 지연 승격(M2)
                    self._migrate_pending_heat()
            patches = self._diff_patches()
            return patches, structural

    def _node_view(self, s, now):
        """fleet surface → 계약 노드 뷰."""
        sid = s.get("surface_id")
        nkey = node_key(s)   # P2-3: hook·activity·flag 조회를 정식 키로 (sid 비유일 오염 제거)
        dq = self.hooks.get(nkey) or ()
        last_hook = dq[-1] if dq else None
        presence, conf = judge_presence(s, now, last_hook)
        st = s.get("status") or {}
        ctx = pick_ctx(s)
        u = s.get("usage") or {}
        flags = self.live_flags(nkey, now)
        if ctx is not None and ctx >= 90:
            flags = flags + ["ctx_critical"]
        return {
            "key": nkey, "surface_id": sid,
            "dept_label": s.get("_dept_label"),   # 표시 전용(패널 타이틀) — raw 키 노출 제거(§3)
            "role": s.get("role") or "무소속",
            "agent": s.get("agent") or u.get("agent"),
            "presence": presence, "presence_conf": round(conf, 2),
            "task": (st.get("task") or "")[:80],
            # 60s 버킷 양자화 — 매초 변하는 idle이 patch를 스팸하지 않도록 (§6.3)
            "idle_secs": (s.get("idle_secs") // 60) * 60
                         if isinstance(s.get("idle_secs"), int) else s.get("idle_secs"),
            "ctx": {"pct": ctx, "window": u.get("ctx_window")},
            "rate": [{"label": r.get("label"), "used_pct": r.get("used_pct"),
                      "resets_at": r.get("resets_at")}
                     for r in (u.get("rate") or [])],
            "activity": compute_activity(len(dq), self.line_rate.get(nkey, 0.0)),
            "flags": flags,
            # 오피스 디테일 v1.1 — spool 귀속 노드 상태 (없으면 null)
            "progress": self.progress.get(nkey),
            "run": self.run.get(nkey),
        }

    def _diff_patches(self):
        """노드 뷰 diff → patch 프레임 목록. (lock 보유 상태에서 호출)"""
        now = time.time()
        patches = []
        seen = {}
        for d in self.departments:
            for s in d.get("surfaces", []):
                v = self._node_view(s, now)
                seen[v["key"]] = v
                old = self.prev_nodes.get(v["key"])
                if old != v:
                    patches.append({"t": "patch", "key": v["key"], "node": v})
        self.prev_nodes = seen
        return patches

    def known_keys(self):
        """현재 fleet에 실존하는 정식 노드 키 집합 (조작 대상 allowlist)."""
        with self.lock:
            return {node_key(s) for d in self.departments
                    for s in d.get("surfaces", []) if node_key(s)}

    # --- 오피스 디테일 v1.1 ---
    def ref_count(self, key):
        """fleet에서 surface_ref == key 인 surface 수 (락 내 카운트).

        surface 번호는 부서 데몬별이라 전역 유일이 아니다(실측 다수 충돌) — 귀속 전 유일성 판정용.
        """
        if not key:
            return 0
        with self.lock:
            return sum(1 for d in self.departments for s in d.get("surfaces", [])
                       if s.get("surface_ref") == key)

    def role_key(self, role, lane=None):
        """role 문자열이 fleet에서 유일한 surface에 매칭되면 그 정식 키, 아니면 None (귀속 사다리 ③).

        (0.14.56) lane 이 주어지면 그 레인의 노드 안에서만 유일성을 본다 — dept-5 스풀의 `worker` 는 dept-5 의 worker 다.
        """
        if not role:
            return None
        with self.lock:
            hits = [node_key(s) for d in self.departments if lane is None or d.get("_lane") == lane
                    for s in d.get("surfaces", []) if s.get("role") == role]
        return hits[0] if len(hits) == 1 else None

    def roll_run_date(self, now):
        """로컬 날짜 롤오버 시 전 노드 done/failed_today 리셋 (queued/active는 라이브 카운터라 보존)."""
        today = time.strftime("%Y-%m-%d", time.localtime(now))
        if self.run_date != today:
            self.run_date = today
            for r in self.run.values():
                r["done_today"] = 0
                r["failed_today"] = 0

    def accumulate_heat(self, now):
        """스냅샷 틱마다 노드별 presence=='active' 시간을 로컬 24버킷 링에 누적 (기능 12)."""
        with self.lock:
            hour = time.localtime(now).tm_hour
            rolled = hour != self.heat_hour
            self.heat_hour = hour
            for d in self.departments:
                for s in d.get("surfaces", []):
                    key = node_key(s)
                    if not key:
                        continue
                    dq = self.hooks.get(key) or ()   # P2-3: 정식 키로 hook 조회
                    presence, _ = judge_presence(s, now, dq[-1] if dq else None)
                    acc = self.heat_acc.setdefault(
                        key, {"active": [0] * 24, "total": [0] * 24})
                    if rolled:  # 이 시각 버킷은 24h 전 값 → 링 재사용 위해 리셋
                        acc["active"][hour] = 0
                        acc["total"][hour] = 0
                    acc["total"][hour] += 1
                    if presence == "active":
                        acc["active"][hour] += 1

    def _board_value(self):
        """전광판 값 구성 — 호출자가 self.lock을 보유한 상태에서만 호출(락프리·재진입 방지)."""
        return {"heat": {k: [round(a / t, 3) if t else 0.0
                             for a, t in zip(v["active"], v["total"])]
                         for k, v in self.heat_acc.items()},
                "cost_today": dict(self.cost_cache["value"])}

    def board_snapshot(self, now=None):
        """전광판 데이터 (기능 12) — 24h 히트 비율 + 오늘 비용(캐시)."""
        with self.lock:
            return self._board_value()

    def top_frame(self, field, now=None):
        """상단 필드가 직전값과 다르면 patch_top 프레임, 같으면 None.

        값 구성·prev_top 비교·갱신을 **단일 self.lock 안**에서 수행한다 — "스레드별 상이 field"
        암묵 규약에 의존하지 않도록 불변식을 제거(동일 field 동시호출도 안전). board 값은 락 재획득
        없이 _board_value()로 인라인(RLock 미사용)해 이중 획득을 피한다.
        """
        with self.lock:
            if field == "blocked":
                val = [dict(b) for b in self.blocked]
            elif field == "kanban":
                val = json.loads(json.dumps(self.kanban))
            elif field == "review":
                val = json.loads(json.dumps(self.review))
            elif field == "board":
                val = self._board_value()
            else:
                return None
            if self.prev_top.get(field) == val:
                return None
            self.prev_top[field] = val
        return {"t": "patch_top", "field": field, "value": val}

    def snapshot(self):
        """전체 WorldState (계약 v1)."""
        with self.lock:
            now = time.time()
            deps = []
            unassigned = []
            for i, d in enumerate(self.departments):
                nodes = []
                for s in d.get("surfaces", []):
                    v = self._node_view(s, now)
                    if v["role"] == "무소속":
                        unassigned.append(v)
                    else:
                        nodes.append(v)
                deps.append({
                    "id": d.get("department"),
                    "floor": len(self.departments) - i,   # 첫 부서(본부)가 최상층
                    "nodes": nodes,
                })
            # ★W14 S16 — 라벨당 **정본 1개 선출**. 종전에는 dict 대입이라 나중에 순회된
            # 항목이 앞의 것을 조용히 덮었고, **완료 5/5가 미완 0/2를 덮는** 것이 실측으로
            # 재현됐다. 그 상태는 사람이 보는 화면에서 살아있는 작업을 지운다.
            # 정렬은 `javis_report`의 정본 선출 키에서 **미완 우선**을 이식한 것이다
            # (거기서는 `shadowed` 선출, 여기서는 표시 선출 — 같은 원리를 같은 순서로).
            #   ① 선언 owner 보유(= 기계가 주인을 확정한 파일)
            #   ② **미완 우선** — 살아있는 작업이 완료된 파일에 밀리지 않는다
            #   ③ 최신(age_secs 작은 쪽) ④ 경로순(결정론 tie-break)
            # ※ `javis_report`의 '정본위치(pack/round)' 키는 여기 대응물이 없다 — 브리지는
            #   팩 경로를 모른다. 경로 패턴으로 추측하는 것은 ADR-1이 없애려던 그 추론이므로
            #   넣지 않는다(누락이 아니라 의도적 부재다).
            todo_named = {}
            for p, t in sorted(self.todo.items(), key=lambda kv: self._todo_rank(*kv)):
                label = todo_label(p, t)
                if label and label not in todo_named:
                    todo_named[label] = t
            return {
                "v": 2, "ts": now, "seq": self.seq,   # v2: 정식 노드 키(<slug>@surface:N)·dept_label
                "daemon": {"version": self.daemon.get("version"),
                           "paused": bool(self.daemon.get("paused"))},
                "departments": deps,
                "todo": todo_named,
                "lobby": {"unassigned": unassigned},
                "server_room": [dict(pid=k, **v) for k, v in sorted(self.server_room.items())],
                # 오피스 디테일 v1.1 (전부 additive)
                "blocked": [dict(b) for b in self.blocked],
                "kanban": self.kanban,
                "review": self.review,
                "board": self._board_value(),   # snapshot은 이미 self.lock 보유
            }


# ------------------------------------------------------------- 브로드캐스트
class Hub:
    """SSE 클라이언트 큐 관리. 큐 포화 시 world 재동기화로 강등(상태 유실 방지)."""

    def __init__(self):
        self.lock = threading.Lock()
        self.clients = set()

    def attach(self):
        q = Queue(maxsize=500)
        with self.lock:
            self.clients.add(q)
        return q

    def detach(self, q):
        with self.lock:
            self.clients.discard(q)

    def publish(self, frame):
        data = json.dumps(frame, ensure_ascii=False)
        with self.lock:
            clients = list(self.clients)
        for q in clients:
            try:
                q.put_nowait(data)
            except Full:
                try:  # 밀린 클라이언트: 비우고 재동기화 표식
                    while True:
                        q.get_nowait()
                except Empty:
                    pass
                try:
                    q.put_nowait(json.dumps({"t": "resync"}))
                except Full:
                    pass


# ---------------------------------------------------------- 이벤트 → 프레임
TOOL_HOOKS = {"agent.hook.PreToolUse": "pre", "agent.hook.PostToolUse": "post",
              "agent.hook.PermissionRequest": "perm"}


def dog_fx(name, ev, coal, now):
    """watchdog kill/alert 이벤트 → 강아지 fx 프레임 (D4). 그 외 watchdog.* 는 차단(틱 피드 유지).

    · watchdog.duplicate_procs → {t:'dog', kind:'kill', pid:<pids 첫번째 or None>, count:N}
    · watchdog.proc_count_high → {t:'dog', kind:'alert', sid:<surface id>, count:N}
    코얼레싱: kind별 독립 10s 창(watchdog.dog.kill / watchdog.dog.alert) — 초과분 폐기.
    kill(실 프로세스 강제종료 사건)은 alert 창에 밀리지 않는다(각 kind 자기 창만 소비).
    백로그(BACKLOG_FX_SECS 초과 과거 이벤트)는 억제. t:'dog' 라 구 프론트는 무시(additive·v2 유지).
    """
    p = ev.get("payload") or {}
    if name == "watchdog.duplicate_procs":
        pids = p.get("pids") if isinstance(p.get("pids"), list) else []
        frame = {"t": "dog", "kind": "kill", "pid": pids[0] if pids else None,
                 "count": p.get("count")}
    elif name == "watchdog.proc_count_high":
        frame = {"t": "dog", "kind": "alert", "sid": ev.get("surface_id"),
                 "count": p.get("count")}
    else:
        return []   # tick_panic·load_high·duplicates_killed 등 그 외 watchdog.* 차단
    ts = ev.get("timestamp") or now
    if (now - ts) > BACKLOG_FX_SECS:
        return []   # 과거 이벤트: 연출 억제 (콜드스타트 폭주 방지) — 백로그 판정은 epoch(now vs ts)
    # coal.allow 는 now 를 넘기지 않는다: Coalescer 버킷·창은 monotonic 시계축이라 epoch now 를
    # 주입하면 (epoch-monotonic ≈ +1.78e9) 매 dog 이벤트가 전역 fx 예산을 풀리필해 flood 보호가
    # 무력화된다(reviewer1 실측). 나머지 9개 호출과 동일하게 monotonic 기본에 정렬한다.
    if not coal.allow("watchdog.dog." + frame["kind"], "dog"):
        return []   # kind별 코얼레싱 창 내 초과분 폐기
    return [frame]


def route_event(ev, world, coal, slug="main", now=None):
    """데몬 이벤트 1건 → 방출 프레임 목록 (+월드 반영). 순수 로직 (테스트 대상).

    P2-2: slug = 이 이벤트가 도착한 구독의 부서 slug. 노드 키·apply_usage·hook·flag·coalesce
    를 전부 f"{slug}@surface:{sid}" 정식 키로 스코프한다(main@ 고정 일반화). 기본값 "main" 은
    단일 구독(P1) 하위호환. coalesce·hook·flag 키를 정식 키로 둬 동번호 부서 상호 억제/오염 차단.
    반환: (frames, poke_fleet) — poke_fleet=True면 즉시 스냅샷 재폴링 필요.
    백로그 게이트(§7): 이벤트가 BACKLOG_FX_SECS보다 과거면 상태 반영만 하고
    fx 프레임은 억제한다 — "켜는 순간"의 과거 연출 폭주 방지, 상태는 손실 0.
    """
    name = ev.get("name") or ""
    now = time.time() if now is None else now
    if name.startswith("watchdog."):
        return dog_fx(name, ev, coal, now), False   # kill/alert 만 강아지 fx, 그 외 차단
    if name in NOISE_NAMES:
        return [], False
    ts = ev.get("timestamp") or now
    backlog = (now - ts) > BACKLOG_FX_SECS
    sid = ev.get("surface_id")
    p = ev.get("payload") or {}
    # P2-2: 구독 부서 slug 로 정식 노드 키 조립.
    key = f"{slug}@surface:{sid}" if sid is not None else None
    frames = []
    poke = False

    if name in TOOL_HOOKS:
        now = ev.get("timestamp") or time.time()
        if key is not None:
            world.note_hook(key, now)
        phase = TOOL_HOOKS[name]
        if phase == "perm" and not p.get("is_actionable"):
            phase = "pre"  # 비실행성 권한훅은 도구 연출로 강등
        if coal.allow(name, key):
            frames.append({"t": "fx", "kind": "tool", "key": key, "phase": phase,
                           "tool": p.get("tool_name"), "role": p.get("role"),
                           "ok": (p.get("exit_code") in (0, None))})
    elif name == "usage.updated":
        k = world.apply_usage(sid, p, slug)
        if k:
            frames.append({"t": "fx", "kind": "usage", "key": k, "pct": p.get("ctx_pct")})
    elif name == "todo.updated":
        # C4: verdict·owner 는 신버전 데몬만 싣는다(부재=구버전 → 종전 동작 · ADR-2 스큐 안전).
        world.apply_todo(p.get("path"), p.get("done"), p.get("total"),
                         p.get("verdict"), p.get("owner"))
        fx = {"t": "fx", "kind": "todo", "path": p.get("path"),
              "done": p.get("done"), "total": p.get("total")}
        flag = todo_flag(p)
        if flag is not None:
            fx["flag"] = flag   # 달 라벨이 없으면 키 자체를 만들지 않는다(구버전 프레임과 동형)
        frames.append(fx)
    elif name == "surface.input_injected":
        # from 은 동일 데몬 내 소스 surface → 같은 slug 로 정식화. ★(0.14.43 · J3) 좌석이 아닌 발신 라벨
        # (`cli:send` …)은 노드 키가 아니다 — None(= '외부') 으로 둔다(injected_from_key).
        frames.append({"t": "fx", "kind": "doc", "to": key,
                       "from": injected_from_key(slug, p.get("from")),
                       "bytes": p.get("bytes")})
    elif name == "queue.enqueued":
        frames.append({"t": "fx", "kind": "queue", "to": key, "depth": p.get("depth")})
    elif name == "queue.delivered":
        frames.append({"t": "fx", "kind": "doc", "to": key, "from": None,
                       "bytes": p.get("bytes")})
    elif name in ("surface.created", "surface.closed", "surface.exited"):
        poke = True
        # C4: sid 부재 시 payload.surface_ref 에서 번호 재조립 → 구독 slug 정식 키로 생성.
        frames.append({"t": "fx", "kind": "spawn" if name == "surface.created" else "despawn",
                       "key": key or f"{slug}@surface:{(p.get('surface_ref') or '').split(':')[-1]}"})
    elif name == "health.alert":
        rule = p.get("rule") or "alert"
        if key is not None and rule == "rate_limited":
            world.set_flag(key, "rate_limited", 90)
        if coal.allow(name, key):
            frames.append({"t": "fx", "kind": "alert", "key": key, "rule": rule,
                           "evidence_kind": p.get("evidence_kind") or "unknown",
                           "source": p.get("source") or "unknown",
                           "line": ("[terminal_pattern] masked terminal excerpt: " if p.get("evidence_kind") == "terminal_pattern" else "[unknown] masked excerpt: ") + (p.get("line") or "")[:120]})
    elif name == "master.deadman":
        if coal.allow(name, key):
            frames.append({"t": "fx", "kind": "deadman", "key": key,
                           "idle_secs": p.get("idle_secs")})
    elif name in ("schedule.fired", "schedule.error"):
        if coal.allow(name, p.get("job_id")):
            frames.append({"t": "fx", "kind": "bell", "job": p.get("job_id"),
                           "error": name.endswith("error")})
    elif name in ("ledger.registered", "ledger.killed"):
        world.apply_ledger(name, p)
        frames.append({"t": "fx", "kind": "rack", "on": name == "ledger.registered",
                       "pid": p.get("pid")})
    elif name == "pane.idle":
        if coal.allow(name, key):
            frames.append({"t": "fx", "kind": "idle", "key": key,
                           "idle_secs": p.get("idle_seconds")})
    elif name == "master.idle":
        # G2 W3-B: v2 데몬의 master 침묵(정보성·category=info) — fx kind 는 pane.idle 과 같은
        # "idle" 을 공유한다(겹침은 확인된 의도 — 같은 유휴 연출·확정 결정 MINOR). role 을
        # additive 로 실어 구분하고, 코얼레스 키는 (name,surface)라 pane.idle 과 상호 억제 없음.
        # payload 필드명 주의: 데몬은 idle_secs 를 싣는다(pane.idle 의 idle_seconds 와 다름).
        if coal.allow(name, key):
            frames.append({"t": "fx", "kind": "idle", "key": key,
                           "role": p.get("role"), "idle_secs": p.get("idle_secs")})
    if backlog:  # 과거 이벤트: 상태 반영은 위에서 완료, 연출만 억제
        frames = [fr for fr in frames if fr.get("t") != "fx"]
    return frames, poke


# --------------------------------------------------- EVT spool → 프레임 (§2·§3)
def spool_foreign(entry, lane):
    """(0.14.56 · DESIGN-r3 §2) True when the record names an explicit `<slug>@surface:N` key whose normalize_slug(prefix)
    is not `lane` - the lane of the file the record came from. Such a record is DROPPED (no state change, no fx) and
    counted per lane as foreign_key_dropped; it replaces the pin's demotion to the role ladder for the cross-lane case."""
    key = entry.get("key") if isinstance(entry, dict) else None
    return isinstance(key, str) and "@" in key and normalize_slug(key.split("@", 1)[0]) != lane


def attribute_spool(entry, world, lane=None):
    """spool 항목 노드 귀속 — v2 귀속 사다리 (계약 §4b).

    ① 정식 키(<slug>@surface:N) 명시 → 스냅샷 존재 검증 후 즉시 귀속.
    ② bare surface:N → 전역 유일 게이트(하위호환) → 그 surface 의 정식 키로 승격.
    ③ payload.agent==role 유일 일치 → 그 정식 키.
    ④ 미귀속(None). 틀린 귀속(오정보)보다 미귀속(정직한 공백)이 낫다.

    (0.14.56 X-8 CARRIER) lane = the lane whose spool file the record came from (the only lane attribution that exists,
    DESIGN 1-4). With a lane, ②·③ look at that lane's nodes only and an explicit key of another lane is never
    attributed (spool_foreign; the reader drops it before routing). lane None = the pre-0.14.56 whole-fleet ladder.
    """
    key = entry.get("key")
    if isinstance(key, str) and key:
        if "@" in key:                       # ① 정식 키 명시
            if lane is not None and spool_foreign(entry, lane):
                return None                  # 다른 레인의 정식 키 — 신뢰하지 않는다(강등도 없음)
            if world.has_full_key(key):
                return key
            # 스냅샷에 없는 (같은 레인의) 정식 키 → 신뢰하지 않고 role 폴백으로 강등(③)
        else:                                # ② bare surface:N (하위호환)
            fk = world.unique_full_key_for_ref(key, lane)
            if fk is not None:
                return fk
    return world.role_key((entry.get("payload") or {}).get("agent"), lane)


def route_spool(entry, world, coal, now=None, lane=None):
    """EVT spool 항목 1건 → 방출 프레임 목록 (+월드 반영). 순수 로직 (테스트 대상).

    route_event와 동형 시그니처. 반환 (frames, poke). 상태 반영은 항상 수행하고
    fx 프레임만 Coalescer 예산·백로그 게이트(BACKLOG_FX_SECS)로 억제한다(계약 §2).
    (0.14.56) lane = the record's lane (attribute_spool). A foreign-key record does nothing here; world.blocked
    entries carry `lane`, and task.blocked / task.unblocked act on the same (lane, task) only (DESIGN-r3 §2).
    """
    if lane is not None and spool_foreign(entry, lane):
        return [], False
    now = time.time() if now is None else now
    typ = entry.get("type")
    p = entry.get("payload") or {}
    ts = entry.get("ts") or now
    backlog = (now - ts) > BACKLOG_FX_SECS
    key = attribute_spool(entry, world, lane)
    frames = []

    if typ == "task_progress":
        task, stage = p.get("task"), p.get("stage")
        pct = p.get("pct")
        if key is not None:
            with world.lock:
                old = world.progress.get(key)
                # 동일 (task,stage) pct 미증가 재방출 무시 (계약 재방출 정책 미러)
                stale = (old and old.get("task") == task and old.get("stage") == stage
                         and isinstance(pct, (int, float))
                         and isinstance(old.get("pct"), (int, float))
                         and pct <= old["pct"])
                if not stale:
                    world.progress[key] = {"task": task, "stage": stage, "pct": pct,
                                           "detail": p.get("detail"), "ts": ts}
            if not stale and coal.allow(typ, key):
                frames.append({"t": "fx", "kind": "progress", "key": key,
                               "task": task, "stage": stage, "pct": pct})
    elif typ in ("run.queued", "run.started", "run.succeeded", "run.failed"):
        phase = typ.split(".", 1)[1]
        if key is not None:
            with world.lock:
                world.roll_run_date(now)
                r = world.run.setdefault(
                    key, {"queued": 0, "active": None, "done_today": 0, "failed_today": 0})
                if phase == "queued":
                    r["queued"] += 1
                elif phase == "started":
                    r["queued"] = max(0, r["queued"] - 1)
                    r["active"] = {"task": p.get("task"), "started": ts}
                elif phase == "succeeded":
                    r["active"] = None
                    r["done_today"] += 1
                elif phase == "failed":
                    r["active"] = None
                    r["failed_today"] += 1
        if coal.allow(typ, key):
            frames.append({"t": "fx", "kind": "runcard", "key": key, "phase": phase,
                           "task": p.get("task"), "summary": p.get("summary")})
    elif typ == "task.blocked":
        task = p.get("task")
        bb = p.get("blocked_by") if isinstance(p.get("blocked_by"), list) else []
        with world.lock:
            world.blocked = [b for b in world.blocked
                             if not (b.get("lane") == lane and b.get("task") == task)]
            world.blocked.append({"task": task, "blocked_by": bb, "key": key, "ts": ts, "lane": lane})
        if coal.allow(typ, key):
            frames.append({"t": "fx", "kind": "blocked", "task": task,
                           "blocked_by": bb, "key": key})
    elif typ == "task.unblocked":
        task = p.get("task")
        with world.lock:
            world.blocked = [b for b in world.blocked
                             if not (b.get("lane") == lane and b.get("task") == task)]
        if coal.allow(typ, key):
            frames.append({"t": "fx", "kind": "unblocked", "task": task, "key": key})

    if backlog:  # 과거 항목: 상태 반영은 위에서 완료, 연출만 억제
        frames = [fr for fr in frames if fr.get("t") != "fx"]
    return frames, False


def tail_spool(path, offset):
    """spool 파일에서 offset 이후 완결 줄만 파싱 → (entries, new_offset). 순수 로직.

    파일 축소/truncate 감지 시 0부터. 미완결 마지막 줄(쓰는 중)은 다음 폴에 넘긴다.
    깨진 JSON 줄은 skip (음성 케이스).
    (0.14.56 slice H) Only the archive leftover read (maybe_rotate_spool) uses this. The live spool is read by
    read_spool_lane: this function's "absent or shrunk -> 0" is exactly the replay that CEO E5 forbids on a live file.
    """
    try:
        size = os.path.getsize(path)
    except OSError:
        return [], 0
    if size < offset:          # truncate/축소 → 처음부터
        offset = 0
    if size <= offset:
        return [], offset
    try:
        with open(path, "rb") as f:
            f.seek(offset)
            data = f.read()
    except OSError:
        return [], offset
    nl = data.rfind(b"\n")
    if nl == -1:               # 아직 완결 줄 없음
        return [], offset
    chunk = data[:nl + 1]
    entries = []
    for raw in chunk.split(b"\n"):
        if not raw.strip():
            continue
        try:
            entries.append(json.loads(raw.decode("utf-8")))
        except (ValueError, UnicodeDecodeError):
            continue           # 깨진 줄 skip
    return entries, offset + len(chunk)


def _rename_no_overwrite(src, dst):
    """(0.14.56 · DESIGN-r2 3-3) Rename src to dst, never over an existing dst. POSIX: os.link (FileExistsError when dst
    exists) then os.unlink(src); in the link window both names hold one inode, so an append there lands in the archive
    and the leftover tail picks it up. Windows: os.rename (never overwrites there). If the unlink step fails, the second
    name this same call just made is taken back (the bytes stay under src - one inode, no byte removed) and the error
    is raised, so the caller skips this rotation and retries on the next drain."""
    if os.name == "nt":
        os.rename(src, dst)
        return
    os.link(src, dst)
    try:
        os.unlink(src)
    except OSError:
        # (0.14.56 head ruling 4b - a cleanup may never become a data loss) take back the second name ONLY while src still
        # names the same file. An unlink that removed src and still raised (a remove retried by a network filesystem) left
        # dst as the ONLY name: keep it - the rename is then complete.
        try:
            same = os.path.samefile(src, dst)
        except FileNotFoundError:
            return          # src is gone: dst is the only name - the rename is complete
        except OSError:
            raise           # state unknown: keep both names (one inode, no byte at risk) and skip - never reset the offset
        if not same:
            return          # a producer already made a NEW src: dst holds the old bytes - the rename is complete
        try:
            os.unlink(dst)
        except OSError:
            pass
        raise


def archive_spool(path, now=None):
    """(0.14.56 · ADDENDUM-1 Q5, DESIGN-r2 3-3) Rename a live spool to `evt_spool.<UTC YYYYmmddTHHMMSSZ>.jsonl` in its own
    directory - the only move this bridge ever makes of a spool (CEO E5 invariants: no delete, no truncate, keep every
    archive). Name taken -> `-2` .. `-99`, then skip; any other OSError (no hard links on that filesystem, a producer
    holding the file on Windows) -> skip. Returns the archive path, or None when nothing was renamed (K5)."""
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime(time.time() if now is None else now))
    d = os.path.dirname(path)
    for n in range(1, 100):
        dst = os.path.join(d, "evt_spool.%s%s.jsonl" % (stamp, "" if n == 1 else "-%d" % n))
        try:
            _rename_no_overwrite(path, dst)
            return dst
        except FileExistsError:
            continue
        except OSError as e:
            _rotation_skipped(path, type(e).__name__)
            return None
    _rotation_skipped(path, "every archive name of this second is taken")
    return None


_ROTATE_SKIP_LOGGED = set()   # (spool path, reason) already logged - a drain runs every second; cleared by a rotation


def _rotation_skipped(path, reason):
    """(0.14.56 head ruling 5) A skipped rotation is readable in the log, once per (spool, reason)."""
    if (path, reason) in _ROTATE_SKIP_LOGGED:
        return
    _ROTATE_SKIP_LOGGED.add((path, reason))
    _log("spool rotation skipped for %s (%s) - nothing changed, retried on the next drain" % (path, reason))


def spool_archives(state_dir):
    """(0.14.56 · Q5) (count, total bytes) of `evt_spool.<UTC>[-N].jsonl` archives in a lane's state dir (0, 0 if unreadable)."""
    n = total = 0
    try:
        names = os.listdir(state_dir)
    except OSError:
        return 0, 0
    seen = set()
    for fn in names:
        if _SPOOL_ARCHIVE_RE.match(fn):
            try:
                st = os.stat(os.path.join(state_dir, fn))
            except OSError:
                continue
            # (0.14.56 head ruling 3b) a crash between link and unlink leaves two names of ONE inode - one archive
            key = (st.st_dev, st.st_ino)
            if st.st_ino and key in seen:
                continue
            seen.add(key)
            total += st.st_size
            n += 1
    return n, total


def maybe_rotate_spool(path, offset, now=None):
    """드레인 상태에서 offset이 상한 초과 시 spool 로테이션. 순수 로직 (tmpdir 테스트 대상).

    반환 (rotated:bool, leftover_entries:list, new_offset:int). 호출자는 이번 폴에서 신규 항목
    0(드레인)일 때만 호출한다. 방출자(javis_event._spool_append)는 open→write(1줄 원자)→close
    **단발**이라 rename 이후의 append는 새 파일(O_CREAT)에 착지한다 — 이 가정 위에서
    교체 직전 창(마지막 tail~rename 사이)에 착지한 완결 줄은 보관본을 기존 offset부터 한 번 더
    tail해 회수한다(무유실).
    (0.14.56 X-8 CARRIER) 보관본은 지우지 않는다 — `evt_spool.<UTC>.jsonl` 로 남는다(archive_spool). 호출자는 회수분을
    라우팅한 **뒤에** offset 0 을 영속한다(DESIGN-r2 3-3).
    """
    if offset <= SPOOL_ROTATE_BYTES:
        return False, [], offset
    archive = archive_spool(path, now)
    if archive is None:
        return False, [], offset
    try:
        size = os.path.getsize(archive)
    except OSError:
        size = -1
    # (0.14.56 head ruling 5) every rotation is a readable log line - which spool, which archive, how many bytes
    _log("spool rotated: %s -> %s (%d B kept in the archive, nothing deleted)" % (path, os.path.basename(archive), size))
    for k in [k for k in _ROTATE_SKIP_LOGGED if k[0] == path]:
        _ROTATE_SKIP_LOGGED.discard(k)
    leftover, _ = tail_spool(archive, offset)   # rename 직전 착지분 회수
    return True, leftover, 0


# ---------------------------------------------------- 칸반 스캐너 (기능 9 · §2)
_KANBAN_STATUS = {
    "done": "done", "complete": "done", "completed": "done", "closed": "done",
    "in_progress": "doing", "in-progress": "doing", "doing": "doing",
    "active": "doing", "working": "doing", "running": "doing",
    "todo": "todo", "pending": "todo", "new": "todo", "open": "todo", "queued": "todo",
    "blocked": "blocked", "waiting": "blocked",
}


def normalize_status(raw, blocked_by):
    """실물 status 필드 → todo|doing|done|blocked 정규화. 미완료+선행 미해소는 blocked."""
    norm = _KANBAN_STATUS.get((raw or "").strip().lower(), "todo")
    if norm != "done" and blocked_by:
        return "blocked"
    return norm


def scan_kanban(tasks_dir, now=None):
    """`$JAVIS_ROOT/_round/tasks/*.json`을 읽어 칸반 뷰로 정규화 (읽기 전용)."""
    now = time.time() if now is None else now
    tasks = []
    try:
        names = sorted(os.listdir(tasks_dir))
    except OSError:
        return {"ts": now, "tasks": []}
    for fn in names:
        if not fn.endswith(".json"):
            continue
        try:
            with open(os.path.join(tasks_dir, fn)) as f:
                d = json.load(f)
        except (OSError, ValueError):
            continue
        if not isinstance(d, dict):
            continue
        bb = d.get("blocked_by") if isinstance(d.get("blocked_by"), list) else []
        tasks.append({
            "id": d.get("id") or fn[:-5],
            "title": (d.get("title") or "")[:120],
            "status": normalize_status(d.get("status"), bb),
            "owner": d.get("owner"),
            "blocked_by": bb,
        })
    return {"ts": now, "tasks": tasks}


def scan_dir_mtime(path, suffix):
    """디렉터리+매칭 파일들의 최대 mtime (스캔 게이트용). 부재/오류 시 0."""
    latest = 0.0
    try:
        latest = os.path.getmtime(path)
        for fn in os.listdir(path):
            if fn.endswith(suffix):
                try:
                    latest = max(latest, os.path.getmtime(os.path.join(path, fn)))
                except OSError:
                    pass
    except OSError:
        return 0.0
    return latest


# --------------------------------------------------- verdict 워처 (기능 10 · §2)
VERDICT_RE = re.compile(r'verdict"?\s*[:=]\s*"?(ACCEPT|REVISE|BLOCK|ESCALATE)', re.I)
REVIEWER_TOKENS = [("cso", "CSO"), ("agy", "agy"), ("codex", "codex"), ("gemini", "gemini")]


def parse_verdict(content, filename):
    """verdict md 파싱 → {reviewer,verdict,target} 또는 None. 두 실물 형식(`= X`·`: "X"`) 수용.

    reviewer는 파일명 우선·본문 보조에서 추출, target은 파일명에서 reviewer/verdict 토큰 제거 잔여.
    """
    m = VERDICT_RE.search(content or "")
    if not m:
        return None
    verdict = m.group(1).upper()
    low_name = (filename or "").lower()
    reviewer = None
    for tok, label in REVIEWER_TOKENS:
        if tok in low_name:
            reviewer = label
            break
    if reviewer is None:
        low_body = (content or "").lower()
        for tok, label in REVIEWER_TOKENS:
            if tok in low_body:
                reviewer = label
                break
    base = re.sub(r"\.(md|json)$", "", filename or "", flags=re.I)
    tgt = re.sub(r"(?i)reviewer|verdict|_?(cso|agy|codex|gemini)", "", base)
    tgt = tgt.strip("_-. ") or None
    return {"reviewer": reviewer, "verdict": verdict, "target": tgt}


def scan_verdicts(round_dir, keep=REVIEW_KEEP):
    """`*VERDICT*.md` mtime 워치 → 최신 keep건 review 항목 (계약 §2)."""
    items = []
    try:
        names = os.listdir(round_dir)
    except OSError:
        return {"ts": time.time(), "items": []}
    for fn in names:
        if not (fn.endswith(".md") and "VERDICT" in fn):
            continue
        fp = os.path.join(round_dir, fn)
        try:
            mtime = os.path.getmtime(fp)
            with open(fp, encoding="utf-8", errors="replace") as f:
                content = f.read()
        except OSError:
            continue
        parsed = parse_verdict(content, fn)
        if parsed:
            parsed["ts"] = mtime
            items.append(parsed)
    items.sort(key=lambda x: x["ts"], reverse=True)
    return {"ts": time.time(), "items": items[:keep]}


def verdict_fx(items, seen, now=None):
    """새 verdict 항목의 fx 프레임 목록. 순수 로직 (테스트 대상).

    route_event·route_spool과 동일한 백로그 정책: 과거(now-ts > BACKLOG_FX_SECS) 항목은
    seen 등록만 하고 연출을 억제한다 — (재)기동 시 seen이 비어 기존 verdict가 전부 신규로
    판정돼 fx가 폭주하는 것 방지("켜는 순간의 과거 연출 폭주 방지, 상태 손실 0"). seen은
    호출자 보유 set으로 in-place 갱신(억제해도 등록해 이후 중복 재방출 차단).
    """
    now = time.time() if now is None else now
    frames = []
    for it in items:
        sig = (it.get("reviewer"), it.get("verdict"), it.get("target"), it.get("ts"))
        if sig in seen:
            continue
        seen.add(sig)
        if (now - (it.get("ts") or now)) <= BACKLOG_FX_SECS:
            frames.append({"t": "fx", "kind": "verdict", "reviewer": it.get("reviewer"),
                           "verdict": it.get("verdict"), "target": it.get("target")})
    return frames


# ------------------------------------------------- 전광판 비용 (기능 12 · §5)
def read_cost_today(db_path, now=None):
    """transcripts.db를 read-only로 열어 오늘 비용/토큰 best-effort 산출. 불가·오류 시 null.

    스키마를 런타임 조사 — 비용/토큰 컬럼이 있으면 오늘자 합산, 없으면 {usd:null,tokens:null}.
    이 기능이 브리지를 죽이면 안 되므로 전체를 try/except로 감싼다.
    """
    import sqlite3
    now = time.time() if now is None else now
    out = {"usd": None, "tokens": None}
    con = None
    try:
        con = sqlite3.connect("file:%s?mode=ro" % db_path, uri=True, timeout=2.0)
        cols = {r[1].lower(): r[1] for r in con.execute("PRAGMA table_info(lines)")}
        # 오늘 로컬 자정 epoch
        lt = time.localtime(now)
        midnight = time.mktime((lt.tm_year, lt.tm_mon, lt.tm_mday, 0, 0, 0, 0, 0, -1))
        has_ts = "ts" in cols
        cost_col = next((cols[c] for c in ("cost_usd", "usd", "cost") if c in cols), None)
        tok_col = next((cols[c] for c in ("tokens", "total_tokens", "token_count") if c in cols),
                       None)
        where = "WHERE ts >= ?" if has_ts else ""
        args = (midnight,) if has_ts else ()
        if cost_col:
            v = con.execute("SELECT SUM(%s) FROM lines %s" % (cost_col, where), args).fetchone()
            out["usd"] = round(v[0], 4) if v and v[0] is not None else None
        if tok_col:
            v = con.execute("SELECT SUM(%s) FROM lines %s" % (tok_col, where), args).fetchone()
            out["tokens"] = int(v[0]) if v and v[0] is not None else None
    except Exception:
        return {"usd": None, "tokens": None}
    finally:
        if con is not None:
            try:
                con.close()
            except Exception:
                pass
    return out


# ------------------------------------------------------------------ 수집 루프
ARCHIVE_PATH = os.path.join(STATE_DIR, "fx_archive.jsonl")
ARCHIVE_CAP = 20 * 1024 * 1024   # 20MB 넘으면 뒤 절반 유지


def archive_fx(ts, frame):
    """타임머신(#4) 토대 — 연출 프레임을 시각과 함께 영속 (연출 리플레이 전용)."""
    try:
        os.makedirs(STATE_DIR, exist_ok=True)
        with open(ARCHIVE_PATH, "a") as f:
            f.write(json.dumps({"ts": ts or time.time(), "fx": frame},
                               ensure_ascii=False) + "\n")
        if os.path.getsize(ARCHIVE_PATH) > ARCHIVE_CAP:
            with open(ARCHIVE_PATH) as f:
                lines = f.readlines()
            with open(ARCHIVE_PATH, "w") as f:
                f.writelines(lines[len(lines)//2:])
    except OSError:
        pass


def read_history(after_ts, limit=6000):
    out = []
    try:
        with open(ARCHIVE_PATH) as f:
            for line in f:
                try:
                    e = json.loads(line)
                except ValueError:
                    continue
                if e.get("ts", 0) > after_ts:
                    out.append(e)
    except OSError:
        pass
    return out[-limit:]


# -------------------------------------------------- 스킬 카탈로그 (D6 · GET /skills)
def skill_sources(home=None):
    """스킬 스캔 소스 [(디렉토리, 계정 라벨)] 동적 탐색.

    <ROOT>/skills(pack) + ~/.claude/skills(claude) + glob ~/.claude-*/skills
    (라벨 = 디렉토리명 'claude-' 뒤 접미사). 계정 프로필을 하드코딩하지 않아 임의 계정을
    자동 지원하며(기능 확장), 소스에 개인 핸들 리터럴이 남지 않는다(라벨은 런타임 파생).
    """
    home = home or os.path.expanduser("~")
    srcs = [(os.path.join(ROOT, "skills"), "pack"),
            (os.path.join(home, ".claude", "skills"), "claude")]
    prefix = ".claude-"
    for d in sorted(glob.glob(os.path.join(home, prefix + "*", "skills"))):
        suffix = os.path.basename(os.path.dirname(d))[len(prefix):]   # .claude-<라벨>
        srcs.append((d, suffix or "claude"))
    return srcs


SKILLS_CACHE_SECS = 60.0
SKILL_DESC_MAX = 200
_skills_cache = {"ts": 0.0, "data": None}
_skills_lock = threading.Lock()
_SKILL_FM_RE = re.compile(r"^\s*(name|description)\s*:\s*(.*)$")


def parse_skill_md(path, dirname):
    """SKILL.md → (name, description). frontmatter name/description 우선, 없으면 디렉토리명·첫 문단.

    description 은 SKILL_DESC_MAX(200) 자 절단. 파일 부재·오류 시 (dirname, "").
    """
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError:
        return dirname, ""
    name = desc = None
    body = text
    if text.startswith("---"):
        end = text.find("\n---", 3)
        if end != -1:
            body = text[end + 4:]
            for line in text[3:end].splitlines():
                m = _SKILL_FM_RE.match(line)
                if not m:
                    continue
                k, v = m.group(1), m.group(2).strip()
                if len(v) >= 2 and v[0] in "\"'" and v[-1] == v[0]:
                    v = v[1:-1]
                if k == "name" and v:
                    name = v
                elif k == "description" and v:
                    desc = v
    if not name:
        name = dirname
    if not desc:
        for line in body.splitlines():   # 첫 문단(비어있지·헤딩·구분선 아닌 첫 줄)
            s = line.strip()
            if s and not s.startswith("#") and not s.startswith("---"):
                desc = s
                break
        desc = desc or ""
    return name, desc[:SKILL_DESC_MAX]


def scan_skills(now=None, sources=None):
    """4개 소스의 SKILL.md 스캔 → 병합 스킬 목록 {"skills":[{name,description,accounts}]}.

    동일 name 은 accounts 병합(마스터·워커 계정 스킬 편차 표기). 60s 캐시(시각 비교) —
    sources 명시(테스트) 시 캐시 우회. 각 소스는 하위 디렉토리의 SKILL.md 만 채택('_'·'.' 접두 skip).
    """
    now = time.time() if now is None else now
    use_cache = sources is None
    srcs = skill_sources() if sources is None else sources
    if use_cache:
        with _skills_lock:
            if _skills_cache["data"] is not None \
               and (now - _skills_cache["ts"]) < SKILLS_CACHE_SECS:
                return _skills_cache["data"]
    merged = {}   # name → {"name","description","accounts":[...]}
    for base, account in srcs:
        try:
            entries = sorted(os.listdir(base))
        except OSError:
            continue
        for dirname in entries:
            if dirname.startswith("_") or dirname.startswith("."):
                continue
            sk = os.path.join(base, dirname, "SKILL.md")
            if not os.path.isfile(sk) or retired_in_pack(ROOT, os.path.join(base, dirname)):
                continue
            nm, desc = parse_skill_md(sk, dirname)
            ent = merged.get(nm)
            if ent is None:
                merged[nm] = {"name": nm, "description": desc, "accounts": [account]}
            else:
                if account not in ent["accounts"]:
                    ent["accounts"].append(account)
                if not ent["description"] and desc:   # 앞 소스가 빈 설명이면 뒤 소스로 보강
                    ent["description"] = desc
    data = {"skills": sorted(merged.values(), key=lambda e: e["name"])}
    if use_cache:
        with _skills_lock:
            _skills_cache["ts"] = now
            _skills_cache["data"] = data
    return data


ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07")


def peek_surface(key, socket=None, lines=12):
    """직원 응답 회수(#2 대화) — read-screen 단발 조회 (상시 폴링 아님·관측 전용).

    M1: key 는 정식 키(<slug>@surface:N) — @ 뒤 bare surface:N 만 --surface 로 넘기고,
    부서 소켓(socket 인자)이 있으면 `cys --socket <path>` 전역 옵션으로 해당 데몬에 라우팅한다.
    """
    bare = key.split("@", 1)[1] if "@" in key else key
    args = [CYS]
    if socket:
        args += ["--socket", socket]
    args += ["read-screen", "--surface", bare, "--lines", "40"]
    try:
        r = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=10, **_nostdin(), **NOWIN)
        if r.returncode != 0:
            return None
        txt = ANSI_RE.sub("", r.stdout)
        rows = [ln.rstrip() for ln in txt.splitlines() if ln.strip()]
        return rows[-lines:]
    except Exception:
        return None


def run_json(args, timeout=10):
    try:
        out = subprocess.run([CYS] + args, capture_output=True, text=True, encoding="utf-8", errors="surrogateescape", timeout=timeout, **_nostdin(), **NOWIN)
        if out.returncode != 0:
            return None
        if _has_escape(out.stdout):   # (0.14.49) bytes that are not UTF-8: skip this snapshot round (same result as any failed call)
            with _STATS_LOCK:
                _STATS["damaged_snapshots"] = _STATS.get("damaged_snapshots", 0) + 1
            return None
        return json.loads(out.stdout)
    except Exception:
        return None


def fleet_loop(world, hub, poke):
    while True:
        fleet = run_json(["fleet", "--json"])
        status = run_json(["status", "--json"])
        patches, structural = world.merge_fleet(fleet, status)
        world.accumulate_heat(time.time())   # 전광판 히트 링 누적 (기능 12)
        if structural:
            hub.publish({"t": "world", "world": world.snapshot()})
        else:
            for fr in patches:
                hub.publish(fr)
        poke.wait(FLEET_POLL_SECS)
        poke.clear()


def reconcile_targets(desired, active, cap=SUB_CAP):
    """구독 타깃 조정 (P2-1 · 순수 로직 — 테스트 대상).

    desired: {slug: socket|None} (main 포함). active: 현재 구독 slug 집합/딕셔너리.
    반환 (to_spawn:{slug:socket}, to_reap:set) — 상한 cap 은 main 우선 + slug 정렬로 결정론적
    절단(런어웨이 방지). desired 에서 사라진 slug 은 reap, 신규 slug 은 spawn.
    """
    ordered = (["main"] if "main" in desired else []) + \
              sorted(s for s in desired if s != "main")
    capped = {s: desired[s] for s in ordered[:cap]}
    to_spawn = {s: sock for s, sock in capped.items() if s not in active}
    to_reap = set(active) - set(capped)
    return to_spawn, to_reap


def next_sub_backoff(prev, alive_secs, base=SUB_BACKOFF_SECS,
                     cap=SUB_BACKOFF_CAP_SECS, stable=SUB_STABLE_RESET_SECS):
    """구독 자식 재수립 대기 산출 (W2 · 순수 로직 — 테스트 대상).

    prev: 직전에 잔 대기(초), None = 첫 재수립. alive_secs: 방금 끝난 자식의 생존 시간(초).
    안정 생존(>= stable)은 정상 회전이므로 base 로 초기화, 조기 종료는 지수(×2)·cap 상한.
    고정 2초 재스폰은 즉사하는 events 자식(구 CLI 의 replay_gap 종료 등)과 결합해 새 cys 를
    영원히 재스폰하는 스톰이었다(설치 중 INSTDIR 의 cys.exe 상시 재잠금·평시 CPU 낭비) —
    상한 지수로 폭주 축을 끊되, 안정 구독의 정상 회전(데몬 rotate 등)은 벌하지 않는다.
    """
    if prev is None or alive_secs >= stable:
        return base
    return min(prev * 2.0, cap)


class SubscriptionSupervisor:
    """부서별 (slug,socket) 이벤트 구독 fan-out 슈퍼바이저 (P2-1).

    fleet 폴 주기마다 타깃({main:None} ∪ fleet dept/socket)과 실구독을 reconcile —
    신규 부서 spawn·소멸 부서 reap(proc terminate). 공유 Hub·공유 Coalescer 경유,
    cursor 는 slug 별 cursor-<slug>.seq. 각 구독은 독립 리더 스레드 + `cys [--socket S] events`.
    """

    def __init__(self, world, hub, coal, poke, state_dir):
        self.world = world
        self.hub = hub
        self.coal = coal
        self.poke = poke
        self.state_dir = state_dir
        self.subs = {}   # slug → {"stop":Event, "proc":[Popen|None], "thread":Thread, "socket":..}
        self.stats = {}   # (0.14.49) slug -> counters and last-line marks; survives thread restarts; read by /health
        self.revive = {}  # (0.14.49) slug -> {"backoff", "next_at", "born"} - dead-thread restart pacing
        self.behind = {}  # (0.14.49) slug -> monotonic time since which the reader is behind the daemon with no line

    def _st(self, slug):
        return self.stats.setdefault(slug, {"read_errors": 0, "respawns": 0, "thread_restarts": 0, "damaged": 0,
                                            "last_seq": 0, "last_line_at": None})

    def _note(self, slug, key):
        self._st(slug)[key] += 1

    def liveness(self, now=None):
        """(0.14.49) Bounded snapshot for /health. Copies only - safe to call from HTTP threads."""
        now = time.monotonic() if now is None else now
        rows = []
        for slug, sub in list(self.subs.items()):
            d = dict(self.stats.get(slug) or {})
            at = d.pop("last_line_at", None)
            rows.append((slug, {"alive": bool(sub["thread"].is_alive()),
                                "read_errors": d.get("read_errors", 0), "respawns": d.get("respawns", 0),
                                "thread_restarts": d.get("thread_restarts", 0), "damaged": d.get("damaged", 0),
                                "last_seq": d.get("last_seq", 0),
                                "idle_s": None if at is None else int(max(0, now - at))}))
        dead = sum(1 for _, r in rows if not r["alive"])
        rows.sort(key=lambda x: (x[1]["alive"], -(x[1]["read_errors"] + x[1]["thread_restarts"] + x[1]["damaged"]), x[0] != "main", x[0]))
        shown = rows[:SUBS_HEALTH_MAX]
        return {"total": len(rows), "dead": dead, "omitted": len(rows) - len(shown),
                "items": {str(slug)[:48]: r for slug, r in shown}}

    def revive_dead(self, now=None):
        """(0.14.49) Restart reader threads that ENDED without being reaped. Never touches a live thread (a live, blocked
        reader is the normal state). Pacing: 2 s doubling to the 60 s cap; it resets to 2 s only after the thread lived
        SUB_REVIVE_STABLE_SECS, so a thread that keeps dying - at once or after half a minute - settles at one restart
        per cap interval. The restart is never done in the pass that first sees the death."""
        now = time.monotonic() if now is None else now
        for slug, sub in list(self.subs.items()):
            if sub["thread"].is_alive() or sub["stop"].is_set():
                continue
            st = self.revive.setdefault(slug, {"backoff": None, "next_at": None, "born": sub.get("born", now)})
            if st["next_at"] is None:
                lived = now - st["born"]
                st["backoff"] = next_sub_backoff(st["backoff"], lived, stable=SUB_REVIVE_STABLE_SECS)
                st["next_at"] = now + st["backoff"]
                _log("reader thread ended (sub=%s, lived %.0fs) - restart in %.0fs" % (slug, lived, st["backoff"]))
                continue
            if now < st["next_at"]:
                continue
            proc = sub["proc"][0]
            if proc is not None:
                try:
                    proc.terminate()
                except Exception:
                    pass
            st["next_at"] = None
            st["born"] = now
            self._note(slug, "thread_restarts")
            self._spawn(slug, sub["socket"], born=now)
            self.poke.set()

    def note_behind(self, now=None):
        """(0.14.49) Observe only: the main reader has printed nothing while the daemon's latest_seq (2 s snapshot) moved past
        the reader's last seq for SUB_BEHIND_NOTE_SECS -> one log line per episode. No kill, no restart."""
        now = time.monotonic() if now is None else now
        sub = self.subs.get("main")
        if not sub:
            return None
        st = self._st("main")
        daemon_seq = (getattr(self.world, "daemon", None) or {}).get("latest_seq") or 0
        at = st["last_line_at"]
        quiet = (now - at) if at is not None else (now - sub.get("born", now))
        if daemon_seq > st["last_seq"] and quiet >= SUB_BEHIND_NOTE_SECS and sub["thread"].is_alive():
            if "main" not in self.behind:
                self.behind["main"] = now
                _log("events reader is behind the daemon (sub=main reader_seq=%s daemon_seq=%s quiet %.0fs) - observed only"
                     % (st["last_seq"], daemon_seq, quiet))
            return True
        self.behind.pop("main", None)
        return False

    def _reader(self, slug, socket, stop, holder):
        cursor = os.path.join(self.state_dir, f"cursor-{slug}.seq")
        args_base = [CYS] + (["--socket", socket] if socket else []) + \
                    ["events", "--reconnect", "--cursor-file", cursor]
        backoff = None    # W2: 직전에 잔 대기(초) — None = 첫 재수립(지수 백오프 상태)
        last_note = None  # W2: 같은 사유 연속 재종료는 1회만 로그(반복 억제)
        last_read_err = None  # (0.14.49) read-step exception type - log the first of a run only
        last_evt_err = None  # R1F-PK: 이벤트 처리 예외도 같은 형이 연속이면 첫 1회만 로그(이벤트 폭주 시 로그 폭주 억제)
        while not stop.is_set():
            born = time.monotonic()
            proc = subprocess.Popen(args_base, stdout=subprocess.PIPE,
                                    stderr=subprocess.DEVNULL, text=True, encoding="utf-8", errors="surrogateescape", bufsize=1, **_nostdin(), **NOWIN)
            if not _legacy_win():
                with _CHILDREN_LOCK:
                    _CHILDREN.add(proc)
            holder[0] = proc
            try:
                for line in proc.stdout:
                    if stop.is_set():
                        break
                    # ★(0.14.43 · R1F-PK · S3 minor 1) 이벤트 **한 건**의 처리 예외가 구독 스레드를 죽이지 못한다 — 종전엔 이 자리에 `except` 가
                    #   없어 예외 하나가 `_reader` 밖으로 나가면 스레드가 끝났고, `reconcile_targets` 는 스레드 생존을 보지 않아 다시 띄우지도
                    #   않았다(그 구독의 HUD 표시가 영구히 멎는다). 그 이벤트만 건너뛰고 다음 줄을 처리한다.
                    #   삼키는 것은 `Exception` 계열뿐이다 — KeyboardInterrupt·SystemExit(BaseException)은 그대로 통과한다. 종료 신호(`stop` ·
                    #   위 break)와 자식 EOF(for 문 끝) 와 읽기 단계의 예외(for 문 머리)는 이 try 밖이라 종전 그대로다.
                    st = self._st(slug)
                    st["last_line_at"] = time.monotonic()
                    if _has_escape(line):
                        # (0.14.49) the child wrote bytes that are not UTF-8 (cys never does): the line is not trusted and is
                        # not routed. State converges from the 2 s snapshot; one log line per run of damaged lines.
                        st["damaged"] += 1
                        if last_read_err != "damaged":
                            last_read_err = "damaged"
                            _log("events line with non-UTF-8 bytes skipped (sub=%s) - repeats not logged" % slug)
                        # at most one snapshot request per reconcile period: a pipe that stays damaged must not turn every line into a snapshot
                        if st["last_line_at"] - st.get("damaged_poke_at", -1e9) >= SUB_RECONCILE_SECS:
                            st["damaged_poke_at"] = st["last_line_at"]
                            self.poke.set()
                        continue
                    try:
                        try:
                            ev = json.loads(line)
                        except ValueError:
                            continue
                        if ev.get("type") != "event":
                            continue
                        self.world.seq = max(self.world.seq, ev.get("seq") or 0)
                        st["last_seq"] = max(st["last_seq"], ev.get("seq") or 0)
                        frames, want_poke = route_event(ev, self.world, self.coal, slug)
                        for fr in frames:
                            self.hub.publish(fr)
                            if fr.get("t") in ("fx", "dog"):   # D4 강아지 fx 도 /history 리플레이 포함
                                archive_fx(ev.get("timestamp"), fr)
                        if want_poke:
                            self.poke.set()
                    except Exception as e:
                        # 삼킨 사실은 기존 로그 방식(stderr 한 줄)으로 남긴다 — 같은 예외 형이 연속이면 첫 1회만. 로그 쓰기 자체가
                        # 실패해도(stderr 닫힘 등) 그것이 구독을 죽이지 못하게 가둔다.
                        sig = type(e).__name__
                        if sig != last_evt_err:
                            last_evt_err = sig
                            try:
                                _log("이벤트 처리 예외 — 그 이벤트만 건너뜀 (sub=%s %s: %s) — 같은 예외 연속분은 로그 생략"
                                     % (slug, sig, " ".join(str(e).split())[:120]))
                            except Exception:
                                pass
            except Exception as e:
                # (0.14.49) an exception raised by the READ step (the `for` head) used to leave _reader and end the thread for good.
                # It now ends only this child: the code below terminates it and re-establishes through the shipped backoff.
                self._note(slug, "read_errors")
                sig = type(e).__name__
                if sig != last_read_err:
                    last_read_err = sig
                    _log("events read error - child will be re-established with backoff (sub=%s %s: %s) - repeats not logged"
                         % (slug, sig, " ".join(str(e).split())[:120]))
            finally:
                try:
                    proc.terminate()
                except Exception:
                    pass
                with _CHILDREN_LOCK:
                    _CHILDREN.discard(proc)
            if stop.is_set():
                break
            self._note(slug, "respawns")
            self.poke.set()   # (0.14.49) events may have been lost while the child was down - take a snapshot now
            # W2 재스폰 스톰 차단: 조기 종료는 지수 백오프(2→4→…→60s), 안정 생존
            # (>= SUB_STABLE_RESET_SECS) 후 종료는 정상 회전으로 보고 백오프 초기화.
            alive = time.monotonic() - born
            backoff = next_sub_backoff(backoff, alive)
            try:                      # 종료 코드 회수(좀비 회수 겸) — EOF 후이므로 즉시가 정상
                rc = proc.wait(timeout=1.0)
            except Exception:
                rc = proc.poll()
            note = (alive < SUB_STABLE_RESET_SECS, rc)
            if note != last_note:     # 같은 (급속여부, rc) 연속이면 첫 1회만 — 로그 폭주 억제
                _log("events 자식 종료 (sub=%s rc=%s alive=%.1fs) — %.0fs 후 재수립%s"
                     % (slug, rc, alive, backoff,
                        " (지수 백오프)" if note[0] else " (안정 생존 — 백오프 초기화)"))
                last_note = note
            stop.wait(backoff)        # 구독 재수립 백오프 — Event.wait: reap 시 즉시 깨어남

    def _spawn(self, slug, socket, born=None):
        stop = threading.Event()
        holder = [None]
        t = threading.Thread(target=self._reader, args=(slug, socket, stop, holder), daemon=True)
        self.subs[slug] = {"stop": stop, "proc": holder, "thread": t, "socket": socket,
                           "born": time.monotonic() if born is None else born}
        t.start()

    def _reap(self, slug):
        sub = self.subs.pop(slug, None)
        self.revive.pop(slug, None)
        self.behind.pop(slug, None)
        if not sub:
            return
        sub["stop"].set()
        proc = sub["proc"][0]
        if proc is not None:   # stdout 블로킹 리더를 깨우려면 proc 을 외부에서 종료해야 한다
            try:
                proc.terminate()
            except Exception:
                pass

    def reconcile_once(self, now=None):
        desired = {"main": None}
        desired.update(self.world.dept_targets())
        to_spawn, to_reap = reconcile_targets(desired, self.subs)
        for slug in to_reap:
            self._reap(slug)
        for slug, sock in to_spawn.items():
            self._spawn(slug, sock)
        self.revive_dead(now)
        self.note_behind(now)

    def run(self):
        os.makedirs(self.state_dir, exist_ok=True)
        while True:
            try:
                self.reconcile_once()
            except Exception:
                pass   # reconcile 실패가 슈퍼바이저를 죽이지 않게(다음 주기 재시도)
            time.sleep(SUB_RECONCILE_SECS)


# --------------------------------------------- 오피스 디테일 v1.1 수집 루프
def _blank_ident():
    """(slice H) The record of a lane with nothing consumed: the next file at the live name is read from 0."""
    return {"offset": 0, "head": b"", "tail": b"", "prev_head": None, "last_ts": None}


def _load_offset_record(path):
    """(0.14.56 slice H · DESIGN-NOTE-H + ADDENDUM-1) The persisted v2 offset record, or None = first sight (missing, unreadable,
    not v2 - a plain-integer file of the unreleased e59aae92 included - or inconsistent). First sight never replays."""
    try:
        with open(path, "rb") as f:
            d = json.loads(f.read().decode("utf-8"))
        if not isinstance(d, dict) or d.get("v") != 2:
            return None
        off, lt, ph = d["offset"], d.get("last_ts"), d.get("prev_head")
        head = base64.b64decode(d.get("head") or "", validate=True)
        tail = base64.b64decode(d.get("tail") or "", validate=True)
        prev = base64.b64decode(ph, validate=True) if ph else None
    except (OSError, ValueError, KeyError, TypeError, UnicodeDecodeError):
        return None
    if type(off) is not int or off < 0 or (off > 0 and not head):
        return None
    if lt is not None and not (type(lt) in (int, float) and -1e18 < lt < 1e18):   # NaN and inf fail the comparison
        return None
    if max(len(head), len(tail), len(prev or b"")) > SPOOL_HEAD_BYTES:
        return None
    return {"offset": off, "head": head, "tail": tail, "prev_head": prev, "last_ts": lt}


def _save_offset_record(path, ident):
    """True when written. (0.14.56) A failed first-sight save makes the next poll first sight again (K4).
    (slice H) tmp + os.replace, and the record keeps its file's mode: a save over an existing record restores that record's
    mode; the first write gets what the former in-place open(path, "w") gave (0o666 minus the umask - never mkstemp's 0600)."""
    body = json.dumps({"v": 2, "offset": ident["offset"], "last_ts": ident["last_ts"],
                       "head": base64.b64encode(ident["head"]).decode("ascii"),
                       "tail": base64.b64encode(ident["tail"]).decode("ascii"),
                       "prev_head": base64.b64encode(ident["prev_head"]).decode("ascii") if ident["prev_head"] else None},
                      sort_keys=True).encode("utf-8")
    tmp = "%s.tmp-%d" % (path, os.getpid())
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        try:
            mode = os.stat(path).st_mode & 0o7777
        except FileNotFoundError:
            mode = None
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0)
        try:
            fd = os.open(tmp, flags, 0o666)
        except FileExistsError:
            os.unlink(tmp)                 # this process's own leftover (the name carries its pid)
            fd = os.open(tmp, flags, 0o666)
        try:
            with os.fdopen(fd, "wb") as f:
                f.write(body)
            if mode is not None:
                os.chmod(tmp, mode)
            os.replace(tmp, path)
        except BaseException:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise
        return True
    except OSError:
        return False


def _open_regular(path):
    """(slice H · R1-1) Open a spool file for reading without blocking: the reader used to stat before it opened, and a plain
    open() of a FIFO (or a device) at that name would block the spool thread forever. O_NONBLOCK makes that open return, and
    anything but a regular file is refused with OSError - the lane is HELD, never read."""
    fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0))
    try:
        if os.fstat(fd).st_mode & 0o170000 != 0o100000:      # not S_IFREG
            raise OSError("%s is not a regular file" % path)
        return os.fdopen(fd, "rb")
    except BaseException:
        os.close(fd)
        raise


def _first_line(buf):
    """(slice H) The first record line of `buf` (with its newline), cut to SPOOL_HEAD_BYTES; None while it cannot be judged yet
    (no newline in a buffer shorter than SPOOL_HEAD_BYTES). A copy or a restore keeps it; an append never changes it."""
    nl = buf.find(b"\n", 0, SPOOL_HEAD_BYTES)
    if nl != -1:
        return buf[:nl + 1]
    return buf[:SPOOL_HEAD_BYTES] if len(buf) >= SPOOL_HEAD_BYTES else None


def _parse_lines(chunk):
    entries = []
    for raw in chunk.split(b"\n"):
        if not raw.strip():
            continue
        try:
            entries.append(json.loads(raw.decode("utf-8")))
        except (ValueError, UnicodeDecodeError):
            continue           # 깨진 줄 skip
    return entries


def _ts(entry):
    v = entry.get("ts") if isinstance(entry, dict) else None
    return v if type(v) in (int, float) and -1e18 < v < 1e18 else None


def _max_ts(entries, floor):
    for e in entries:
        t = _ts(e)
        if t is not None and (floor is None or t > floor):
            floor = t
    return floor


def _tail_at(f, n):
    """(slice H) The bytes from the last newline before byte n up to n (the last consumed line), cut to SPOOL_HEAD_BYTES."""
    if n <= 0:
        return b""
    lo = max(0, n - SPOOL_HEAD_BYTES)
    f.seek(lo)
    win = f.read(n - lo)
    return win[win.rfind(b"\n", 0, max(len(win) - 1, 0)) + 1:]


def _ident_at(f, n, head, prev_head, last_ts):
    return {"offset": n, "head": head if n > 0 else b"", "tail": _tail_at(f, n), "prev_head": prev_head,
            "last_ts": last_ts}


def _first_sight_ident(path):
    """(slice H) First sight never replays: EOF when the spool exists (every present byte counts as consumed, and so does the
    newest ts among the whole lines of its last SPOOL_HEAD_BYTES), 0 when it is absent or has no whole first line yet."""
    try:
        with _open_regular(path) as f:
            size = os.fstat(f.fileno()).st_size
            first = _first_line(f.read(SPOOL_HEAD_BYTES)) if size else None
            if not first:
                return _blank_ident()
            lo = max(0, size - SPOOL_HEAD_BYTES)
            f.seek(lo)
            win = f.read(size - lo)
            if lo:
                win = win[win.find(b"\n") + 1:]   # drop the cut first line of the window
            return _ident_at(f, size, first, None, _max_ts(_parse_lines(win[:win.rfind(b"\n") + 1]), None))
    except OSError:
        return _blank_ident()


def _archive_firsts(spool_dir):
    """(slice H · GO amendment 1, the CEO's directory predicate) (name, first line, newest ts of its last lines) of every
    archive `evt_spool.<UTC>[-N].jsonl` in a lane's spool directory. An unreadable archive is skipped (stated residual)."""
    out = []
    try:
        names = os.listdir(spool_dir)
    except OSError:
        return out
    for fn in sorted(names):
        if not _SPOOL_ARCHIVE_RE.match(fn):
            continue
        try:
            with _open_regular(os.path.join(spool_dir, fn)) as f:
                size = os.fstat(f.fileno()).st_size
                first = _first_line(f.read(SPOOL_HEAD_BYTES))
                lo = max(0, size - SPOOL_HEAD_BYTES)
                f.seek(lo)
                win = f.read(size - lo)
        except OSError:
            continue
        if first:
            if lo:
                win = win[win.find(b"\n") + 1:]
            out.append((fn, first, _max_ts(_parse_lines(win[:win.rfind(b"\n") + 1]), None)))
    return out


def _resync(f, ident, first, floor_ts, note):
    """(slice H rows 5/6) The file at the live name holds bytes already consumed (an older copy or a rotated spool that came
    back). Route ONLY the records newer than everything consumed (ts > the floor) - the records appended after the swap or
    restore and before this poll - and continue at the end of its last whole line. Never a replay."""
    floor = ident["last_ts"]
    if floor_ts is not None and (floor is None or floor_ts > floor):
        floor = floor_ts
    f.seek(0)
    data = f.read()
    end = data.rfind(b"\n") + 1
    parsed = _parse_lines(data[:end])
    # Strict ">": a record whose ts EQUALS the floor is SKIPPED - the consumed record that set last_ts carries exactly that ts,
    # so ">=" would replay it. A new record with the identical float ts (or an earlier one raced in after the swap, or written
    # after a backward clock step) is the named residual: skipped from view, never replayed - and counted in the line below.
    new = [e for e in parsed if floor is not None and _ts(e) is not None and _ts(e) > floor]
    note = "%s; routed %d newer record(s), skipped %d (ts <= %r already read, or no numeric ts)" % (
        note, len(new), len(parsed) - len(new), floor)
    return new, _ident_at(f, end, first, ident["prev_head"], _max_ts(new, floor)), note


def read_spool_lane(path, ident):
    """(0.14.56 slice H · F2 · CEO E5 "never re-read as new") One poll of a lane's live spool against its offset record.
    Returns (entries, new_record, note). new_record None = HOLD: nothing read, nothing to save (note = the OSError, if any).
    One open file serves the identity check and the read (no TOCTOU between them). Rows of DESIGN-NOTE-H(+ADDENDUM-1):
      absent / stat error / empty / first line not judgeable yet -> HOLD (the offset is never set to 0 by an absence);
      same first line, byte N still ends the last consumed line -> continue at N;
      same first line otherwise (an install's copy, a restore) -> _resync;
      first line of the last rotated spool or of ANY archive in the spool dir -> _resync (a rotated spool came back);
      anything else -> a different file, read from 0 (the only reset besides this bridge's own rotation)."""
    try:
        f = _open_regular(path)
    except OSError as e:
        return [], None, e
    with f:
        try:
            size = os.fstat(f.fileno()).st_size
            first = _first_line(f.read(SPOOL_HEAD_BYTES)) if size else None
            if first is None:
                return [], None, None
            n, head = ident["offset"], ident["head"]
            if head and first == head:
                if size >= n and _tail_at(f, n) == ident["tail"]:
                    start, note = n, None
                else:
                    return _resync(f, ident, first, None, "%s holds bytes already read but does not continue at the saved "
                                   "offset %d (now %d B) - an older copy (a pack install or a restore): only records newer "
                                   "than those already read are routed, nothing is replayed" % (path, n, size))
            else:
                if first == ident["prev_head"]:
                    return _resync(f, ident, first, None, "%s starts like the last rotated spool - it came back under the "
                                   "live name (an install's copy or a restore): nothing is replayed" % path)
                for name, afirst, ats in _archive_firsts(os.path.dirname(path)):
                    if first == afirst:
                        return _resync(f, ident, first, ats, "%s starts like the archive %s - it came back under the live "
                                       "name (a restore): nothing is replayed" % (path, name))
                start = 0
                note = ("%s is a different file (its first record is not the one already read, nor any archive's): "
                        "reading it from 0" % path) if head else None
            f.seek(start)
            data = f.read()
            end = start + data.rfind(b"\n") + 1 if b"\n" in data else start
            entries = _parse_lines(data[:end - start])
            return entries, _ident_at(f, end, first if end else b"", ident["prev_head"],
                                      _max_ts(entries, ident["last_ts"])), note
        except OSError as e:
            return [], None, e


def _install_in_progress(pack_dir, now=None):
    """(0.14.56 slice H · F1-C G-b) The name of a live pack install next to pack_dir - a `.pack-staging-init-<pid>` sibling
    (pack.rs init_staging_dir: it exists from install_staged's copy until atomic_swap renames it into place) younger than
    STAGING_FRESH_SECS - "<parent> unreadable" when the parent cannot be listed, or None. The name carries no lane, so any
    install defers every lane. An older sibling is a crashed install's residue: logged once and ignored."""
    if not pack_dir:
        return None
    parent = os.path.dirname(os.path.normpath(pack_dir))
    now = time.time() if now is None else now
    try:
        names = os.listdir(parent)
    except OSError as e:
        return "%s unreadable: %s" % (parent, type(e).__name__)
    for fn in sorted(names):
        if not fn.startswith(_STAGING_PREFIX):
            continue
        p = os.path.join(parent, fn)
        try:
            age = now - os.lstat(p).st_mtime
        except OSError:
            continue                       # gone between the listing and the stat: that install has swapped or failed
        if age < STAGING_FRESH_SECS:
            return fn
        if p not in _STAGING_RESIDUE_LOGGED:
            _STAGING_RESIDUE_LOGGED.add(p)
            _log("pack staging residue ignored by spool rotation: %s (%d s old - a crashed install; `cys doctor --fix` "
                 "removes it)" % (p, age))
    return None


_STAGING_RESIDUE_LOGGED = set()


def load_heat(world):
    """부팅 시 히트 링 복원 (브리지 재시작 생존 · §2).

    M2: 부팅 직후는 fleet 미수집이라 bare 키(surface:N)를 정식 키로 매핑할 수 없다 —
    정식 키(@ 포함)는 heat_acc 로 즉시 복원하고, bare 키는 pending_heat 로 **보존만** 한 뒤
    첫 merge_fleet 완료 시점에 1회 기회적 승격한다(_migrate_pending_heat).
    """
    try:
        with open(PRESENCE_HEAT_PATH) as f:
            d = json.load(f)
    except (OSError, ValueError):
        return
    acc = d.get("acc")
    if isinstance(acc, dict):
        for k, v in acc.items():
            a = v.get("active"); t = v.get("total")
            if isinstance(a, list) and len(a) == 24 and isinstance(t, list) and len(t) == 24:
                entry = {"active": a, "total": t}
                if isinstance(k, str) and "@" in k:
                    world.heat_acc[k] = entry          # 정식 키 → 즉시 복원
                else:
                    world.pending_heat[k] = entry      # bare 키 → 지연 승격 대기
    if isinstance(d.get("hour"), int):
        world.heat_hour = d["hour"]


def persist_heat(world):
    try:
        os.makedirs(STATE_DIR, exist_ok=True)
        with world.lock:
            payload = {"v": 2, "hour": world.heat_hour,   # v2: acc 키 = 정식 노드 키
                       "acc": {k: dict(v) for k, v in world.heat_acc.items()}}
        tmp = PRESENCE_HEAT_PATH + ".tmp"
        with open(tmp, "w") as f:
            json.dump(payload, f, ensure_ascii=False)
        os.replace(tmp, PRESENCE_HEAT_PATH)
    except OSError:
        pass


# ------------------------------------- 0.14.56 X-8 CARRIER — per-lane spool reader (DESIGN-r3 §1·§2 · PLAN contract 3)
def _load_spool_leaf(path=None):
    """Load javis_spool_path.py by EXPLICIT PATH (ADDENDUM-1 Q3) - never a bare import: under `python -I` the script
    directory is not on sys.path. Returns (module, None) or (None, "<ExceptionType>"); no exception leaves (K9)."""
    try:
        import importlib.util
        spec = importlib.util.spec_from_file_location("javis_spool_path", path or SPOOL_LEAF_PATH)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        if not callable(getattr(mod, "spool_path_for_pack", None)):
            raise AttributeError("spool_path_for_pack")
        return mod, None
    except Exception as e:
        return None, type(e).__name__


SPOOL_RC2_WHY = "spool-path rc 2 (older pack without the subcommand)"


def _pack_version(pack_dir):
    """(PKG-3A #19) The pack's install marker `<pack>/.pack-version` (the commit marker every pack install writes last), or
    None when it cannot be read - then nothing is settled and the lane keeps its periodic re-check."""
    try:
        with open(os.path.join(pack_dir, ".pack-version"), "rb") as f:
            v = f.read(256).decode("utf-8", "replace").strip()
        return v or None
    except (OSError, TypeError):
        return None


def spool_self_check(pack_dir, want, python=None, timeout=None):
    """One lane's self-check (DESIGN §3(B) table · DESIGN-r3 §1): run THAT lane's own producer code -
    `<pack_dir>/bin/javis_event.py spool-path` - and compare what it prints with the reader's path `want`.

    Returns (check, why): ("verified", None) = the same file (the lane is then ok/absent by the file itself);
    ("mismatch", why) = another file (FAULT, the lane is not read - the 37-day class, caught at start);
    ("unverified", why) = rc 2 (an older pack without the subcommand - read with the formula, not a fault), or a
    timeout / a child that did not run / any other rc. Equal = the same string, or the same path after lexical
    normalisation (the child prints `<abspath of its pack>/state/evt_spool.jsonl`; no symlink is resolved).
    BYTES mode + an explicit decode (r2 gemini2-3): the AST census of text-mode children (test_hud_bridge_backoff
    SourceCensus) counts only calls passing text= / universal_newlines=, so it stays 5 by construction.
    """
    script = os.path.join(pack_dir, "bin", "javis_event.py")
    try:
        r = subprocess.run([python or sys.executable, "-I", "-B", script, "spool-path"], capture_output=True,
                           timeout=SPOOL_CHECK_TIMEOUT_SECS if timeout is None else timeout, **_nostdin(), **NOWIN)
    except subprocess.TimeoutExpired:
        return "unverified", "spool-path timed out"
    except Exception as e:
        return "unverified", "spool-path did not run (%s)" % type(e).__name__
    if r.returncode == 2:
        return "unverified", SPOOL_RC2_WHY
    if r.returncode != 0:
        return "unverified", "spool-path rc %s" % r.returncode
    out = r.stdout.decode("utf-8", "surrogateescape").strip()
    if out == want or os.path.normpath(out) == os.path.normpath(os.path.abspath(want)):
        return "verified", None
    return "mismatch", "the lane's producers write %r" % out[:200]


def _spool_entry(lane, socket, state, path=None, size=None, archives=0, archive_bytes=0, offset=None, dropped=0):
    """One /health `spool` entry - every key always present (PLAN contract 3). `fault` is the daemon's one decider."""
    return {"lane": lane, "socket": socket, "state": state, "fault": state in SPOOL_FAULT_STATES, "path": path,
            "bytes": size, "archives": archives, "archive_bytes": archive_bytes, "offset": offset,
            "foreign_key_dropped": dropped}


class SpoolReader:
    """Per-lane spool reader (0.14.56 X-8 CARRIER · DESIGN-r3 §1·§2). Lanes: `main` (P = this bridge's ROOT) and one per
    `cys fleet --json` dept row (P = the row's additive `pack_dir`; null -> unknown_pack, never guessed). Each lane's
    spool is spool_path_for_pack(P) from the leaf; a record's lane is the lane of its file.

    tick() runs on spool_loop's one thread. health() runs on HTTP threads and only copies under self.lock; the
    self-check child never runs under the lock. No lane is read before the first merge_fleet that carried a non-null
    fleet (the startup gate); offsets do not move while waiting.
    """

    def __init__(self, world, hub, coal, root=None, state_dir=None, leaf_path=None, cap=None, clock=None,
                 python=None):
        self.world, self.hub, self.coal = world, hub, coal
        self.root = ROOT if root is None else root
        self.state_dir = STATE_DIR if state_dir is None else state_dir
        self.leaf_path = leaf_path or SPOOL_LEAF_PATH
        self.cap = SUB_CAP if cap is None else cap
        self.clock = clock or time.monotonic
        self.python = python
        self.lock = threading.Lock()
        self.t0 = self.clock()
        self.leaf, err = _load_spool_leaf(self.leaf_path)
        self.leaf_tried = self.t0
        self.fleet_state = "waiting"       # -> ok on the first non-null fleet | fleet_unavailable at 60 s (latched) -> ok
        self.fleet_gen = 0                 # world.fleet_gen last applied
        self.sig = None                    # identity of the lane table last built
        self.checked = self.leaf is None   # spool_checked; a missing leaf is a terminal startup fault -> latched now (K9)
        self.lanes = [self._rec("main", None, self.root, None)]
        self.held = set()                  # (slice H) (lane, error) already logged while a lane's spool cannot be read
        self.failed = set()                # (PKG-3A #16 #18) (lane, kind[, error]) already logged - one line per episode
        if self.leaf is None:
            _log("spool leaf unavailable: %s - no spool is read (lane _bridge leaf_missing)" % err)

    def _rec(self, lane, socket, pack_dir, structural):
        path = None
        if self.leaf is not None and pack_dir is not None:
            try:
                path = self.leaf.spool_path_for_pack(pack_dir)   # known before the first check (state stays unverified until it)
            except Exception:
                path = None
        return {"lane": lane, "socket": socket, "pack_dir": pack_dir, "structural": structural, "path": path,
                "check": None, "why": None, "checked_at": None, "offset": None, "foreign_key_dropped": 0,
                "ident": None,             # (slice H) the offset record in memory (read_spool_lane); None = load it
                "unsaved": False,          # (PKG-3A #18) the offset record in memory is not on disk yet: the save is retried
                "route_failed": 0,         # (PKG-3A #16) records that failed to route, counted and skipped
                "settled": None}           # (PKG-3A #19) .pack-version an rc 2 self-check is settled for (None = not settled)

    def _offset_path(self, lane):
        return os.path.join(self.state_dir, "evt_spool-%s.offset" % lane)

    def _check(self, rec):
        """(check, why, path) of one lane. Precedence: leaf_missing > lane_key_collision / over_cap > unknown_pack >
        pack_missing > the lane's own `spool-path`. Never raises."""
        if self.leaf is None:
            return "leaf_missing", None, None
        pack, path = rec["pack_dir"], None
        if pack is not None:
            try:
                path = self.leaf.spool_path_for_pack(pack)
            except Exception as e:
                return "leaf_missing", type(e).__name__, None
        if rec["structural"]:
            return rec["structural"], None, path
        if path is None:
            return "unknown_pack", None, None
        if not os.path.isdir(pack):
            return "pack_missing", None, path
        check, why = spool_self_check(pack, path, self.python)
        return check, why, path

    def _run_check(self, rec, now):
        check, why, path = self._check(rec)
        with self.lock:
            old = (rec["check"], rec["why"])
            rec["check"], rec["why"], rec["path"], rec["checked_at"] = check, why, path, now
            # (PKG-3A #19) an older pack without the subcommand answers rc 2 until it is replaced: settled until its
            # .pack-version changes (unreadable version -> not settled, the 60 s re-check stays)
            rec["settled"] = _pack_version(rec["pack_dir"]) if (check, why) == ("unverified", SPOOL_RC2_WHY) else None
            if check not in ("verified", "unverified"):
                rec["offset"] = None       # not read while faulted; the persisted offset is reloaded when it clears
                rec["ident"] = None
        if (check, why) != old:            # one stderr line per change (DESIGN 3(B) "loud" (i))
            _log("spool lane %s: %s%s" % (rec["lane"], "self-check agrees" if check == "verified" else check,
                                          " - %s" % why if why else ""))

    def _build(self):
        """Lane table from the newest non-null fleet. None = no fleet merged since the last call; else
        (records to self-check now, first) - first = the first fleet: every lane it lists is checked."""
        gen = getattr(self.world, "fleet_gen", 0) or 0
        if gen == self.fleet_gen:
            return None
        self.fleet_gen = gen
        rows = self.world.spool_rows()
        items = [("main", None, self.root)]
        for r, (key, base) in zip(rows, spool_lane_keys(rows)):
            if base:
                continue
            sock, pack = r.get("socket"), r.get("pack_dir")
            items.append((key, sock if isinstance(sock, str) else None,
                          pack if isinstance(pack, str) and pack else None))
        counts = {}
        for key, _s, _p in items:
            counts[key] = counts.get(key, 0) + 1
        # main first, then the dept lanes by key (stable) - the SUB_CAP cut (as reconcile_targets) and the /health order
        order = items[:1] + sorted(items[1:], key=lambda it: it[0])
        want = tuple((key, sock, pack, "lane_key_collision" if counts[key] > 1 else ("over_cap" if i >= self.cap else None))
                     for i, (key, sock, pack) in enumerate(order))
        first = self.fleet_state != "ok"
        if want == self.sig and not first:
            return [], False
        pool = {}
        for rec in self.lanes:
            pool.setdefault((rec["lane"], rec["socket"], rec["pack_dir"], rec["structural"]), []).append(rec)
        lanes, todo = [], []
        for item in want:
            got = pool.get(item)
            if got:
                rec = got.pop(0)
                if first:
                    todo.append(rec)
            else:
                rec = self._rec(*item)
                todo.append(rec)
            lanes.append(rec)
        with self.lock:
            self.lanes, self.sig = lanes, want
        return todo, first

    def tick(self):
        """One reader pass: fleet gate and lane-set change, the 60 s re-check, then every readable lane is drained."""
        now = self.clock()
        built = self._build()
        if built is not None:
            todo, first = built
            for rec in todo:
                self._run_check(rec, now)
            if first:
                with self.lock:
                    self.fleet_state = "ok"
                    self.checked = True    # the first non-null fleet + one full self-check pass over every lane it lists
                _log("spool: first fleet merged - %d lane(s) self-checked" % len(todo))
        elif self.fleet_state == "waiting" and now - self.t0 >= SPOOL_FLEET_WAIT_SECS:
            with self.lock:
                self.fleet_state = "fleet_unavailable"
                self.checked = True        # a terminal startup fault is latched (K7)
            _log("spool: no fleet within %.0fs - lane _fleet fleet_unavailable; no lane is read" % SPOOL_FLEET_WAIT_SECS)
        if self.leaf is None and now - self.leaf_tried >= SPOOL_RECHECK_SECS:
            self.leaf_tried = now
            leaf, _err = _load_spool_leaf(self.leaf_path)
            if leaf is not None:
                with self.lock:
                    self.leaf = leaf
                    for rec in self.lanes:
                        rec["checked_at"] = None
                _log("spool leaf loaded - every lane is self-checked again")
        for rec in list(self.lanes):       # re-check every lane in FAULT or unverified (DESIGN-r2 1-5; clears only on a positive check, K8)
            c = rec["check"]               # (PKG-3A #19) at most ONE self-check per tick: each child can take up to 5 s
            if (c is None or c == "unverified" or c in SPOOL_FAULT_STATES) and \
                    (rec["checked_at"] is None or now - rec["checked_at"] >= SPOOL_RECHECK_SECS):
                if rec["settled"] is not None and rec["settled"] == _pack_version(rec["pack_dir"]):
                    with self.lock:
                        rec["checked_at"] = now   # still the same older pack: no child; the version is read again next interval
                    continue
                self._run_check(rec, now)
                break                      # the next due lane gets the next tick
        if self.fleet_state != "ok" or self.leaf is None:
            return                         # the startup gate: nothing is read, no offset moves
        for rec in list(self.lanes):
            if rec["check"] in ("verified", "unverified") and rec["path"]:
                try:                       # (PKG-3A #16) one lane that raises does not skip the other lanes this tick
                    self._drain(rec)
                except Exception as e:     # noqa: BLE001
                    key = (rec["lane"], "drain", type(e).__name__)
                    if key not in self.failed:
                        self.failed.add(key)
                        _log("spool lane %s: drain failed (%s: %s) - the other lanes are read; retried next poll, repeats not "
                             "logged" % (rec["lane"], type(e).__name__, " ".join(str(e).split())[:120]))

    def _drain(self, rec):
        """Tail one lane's spool; route each record with ITS lane; rotate when drained (DESIGN-r2 3-3).
        (0.14.56 slice H) The offset record carries the file's identity and read_spool_lane judges the file at the live name
        against it before reading: an absence never resets the offset, and only a different file or this bridge's own
        rotation starts at 0. A rotation waits while a pack install can be in its copy->swap window (_rotation_gate)."""
        path, lane = rec["path"], rec["lane"]
        opath = self._offset_path(lane)
        ident = rec["ident"]
        if ident is None:
            ident = _load_offset_record(opath)
            if ident is None:              # first sight: no replay - EOF if the spool exists, 0 if not (its first batch is read)
                ident = _first_sight_ident(path)
                if not _save_offset_record(opath, ident):
                    # (PKG-3A #18 - replaces K4's 'first sight again next poll', which never read the lane while the save
                    # kept failing) route from the record in memory and retry the save every poll (below)
                    self._unsaved(rec, lane, opath)
            with self.lock:
                rec["ident"], rec["offset"] = ident, ident["offset"]
        entries, new, note = read_spool_lane(path, ident)
        if new is None:                    # HOLD: nothing read, nothing saved, retried next poll
            if isinstance(note, OSError) and not isinstance(note, FileNotFoundError) \
                    and (lane, type(note).__name__) not in self.held:
                self.held.add((lane, type(note).__name__))
                _log("spool lane %s: %s cannot be read (%s) - its offset is kept and the read is retried every poll"
                     % (lane, path, note))
            return
        self.held = {h for h in self.held if h[0] != lane}
        if note:
            _log("spool lane %s: %s" % (lane, note))
        rotated = False
        if not entries and new["offset"] > SPOOL_ROTATE_BYTES:   # 드레인 상태에서만 로테이션 (무제한 성장 봉인 · 보관본은 지우지 않는다)
            in_grace = self.clock() - self.t0 < ROTATE_START_GRACE_SECS
            why = self._rotation_gate(rec, new["offset"], in_grace)
            if why:
                _rotation_skipped(path, why)
            else:
                rotated, entries, _ = maybe_rotate_spool(path, new["offset"])
                if rotated and in_grace:   # (slice J) only the size trigger rotates inside the start grace
                    _log("spool rotation of %s was size-triggered: %d B is over the size bound %d B, so it did not wait for "
                         "the bridge start grace (%d s) - a bridge restarted more often than that still rotates"
                         % (path, new["offset"], SPOOL_FORCE_ROTATE_BYTES, ROTATE_START_GRACE_SECS))
                if rotated:                # the rotated file's first line is remembered: a copy of it coming back is not new
                    new = dict(_blank_ident(), prev_head=new["head"], last_ts=_max_ts(entries, new["last_ts"]))
                    self._after_rotation(rec, path)
        routed = 0
        for entry in entries:
            if not isinstance(entry, dict):
                continue
            try:                           # (PKG-3A #16) a record that fails is counted and skipped: the offset still moves
                if spool_foreign(entry, lane):     # past the batch, so the records already routed are never replayed
                    with self.lock:
                        rec["foreign_key_dropped"] += 1
                    continue
                frames, _ = route_spool(entry, self.world, self.coal, lane=lane)
                routed += 1
                for fr in frames:
                    self.hub.publish(fr)
                    if fr.get("t") == "fx":
                        archive_fx(entry.get("ts"), fr)
            except Exception as e:         # noqa: BLE001
                with self.lock:
                    rec["route_failed"] += 1
                key = (lane, "route", type(e).__name__)
                if key not in self.failed:
                    self.failed.add(key)
                    _log("spool lane %s: a record failed to route (%s: %s) - counted and skipped; repeats not logged"
                         % (lane, type(e).__name__, " ".join(str(e).split())[:120]))
        if rotated or new != ident or rec["unsaved"]:
            # after routing: a rotation's leftover is routed BEFORE offset 0 is kept; (PKG-3A #18) an unsaved record is retried
            if _save_offset_record(opath, new):
                if rec["unsaved"]:
                    with self.lock:
                        rec["unsaved"] = False
                    self.failed.discard((lane, "offset"))
                    _log("spool lane %s: offset saved again to %s" % (lane, opath))
            else:
                self._unsaved(rec, lane, opath)
        with self.lock:
            rec["ident"], rec["offset"] = new, new["offset"]
        if routed:
            fr = self.world.top_frame("blocked")  # blocked[] 변경 시 상단 갱신
            if fr:
                self.hub.publish(fr)

    def _unsaved(self, rec, lane, opath):
        """(PKG-3A #18) The offset record could not be saved: keep routing from memory, retry every poll, log once."""
        with self.lock:
            rec["unsaved"] = True
        if (lane, "offset") not in self.failed:
            self.failed.add((lane, "offset"))
            _log("spool lane %s: offset cannot be saved to %s - routing continues from memory and the save is retried every "
                 "poll" % (lane, opath))

    def _rotation_gate(self, rec, offset, in_grace):
        """(0.14.56 slice H · F1-C) Why a rotation must wait now, or None. G-a: the update path starts cysd (and this bridge)
        and runs init-pack right after; G-b: a live `.pack-staging-init-*` next to the lane's pack.
        (slice J · CEO release blocker 97f1ea3b) G-a yields to size: over SPOOL_FORCE_ROTATE_BYTES a lane rotates inside the
        grace, so a bridge restarted more often than every ROTATE_START_GRACE_SECS still rotates (at most once per bound of
        growth). G-b never yields - overriding it would rotate inside an install's copy->swap window (F1-C). Residuals (named):
        over the bound, G-a no longer narrows the race between G-b's listing and the rename at an update's start; G-b still
        holds while new installs keep starting less than STAGING_FRESH_SECS apart, or while the pack's parent cannot be listed."""
        if in_grace and offset <= SPOOL_FORCE_ROTATE_BYTES:
            return "bridge start grace (%d s after the bridge starts)" % ROTATE_START_GRACE_SECS
        who = _install_in_progress(rec["pack_dir"])
        return "pack install in progress (%s)" % who if who else None

    def _after_rotation(self, rec, path):
        """(slice H · F1-C) The residual TOCTOU, made readable: an install that began between the gate and the rename."""
        who = _install_in_progress(rec["pack_dir"])
        if who and who.startswith(_STAGING_PREFIX):
            _log("spool rotation of %s may have raced a pack install (%s appeared during the rename): the archive just logged "
                 "may live only in <pack>.prev until the next init-pack; a copy of it that comes back under the live name is "
                 "not replayed" % (path, who))

    def health(self):
        """(spool_checked, entries) for /health (PLAN contract 3). `main`, `_bridge` and `_fleet` are ALWAYS listed (T8).
        File facts (ok/absent, bytes, archives, archive_bytes) are measured here, outside the lock."""
        with self.lock:
            lanes = [dict(r) for r in self.lanes]
            checked, fleet_state, leaf_ok = self.checked, self.fleet_state, self.leaf is not None
        out = []
        for r in lanes:
            path, size, n, total = r["path"], None, 0, 0
            if not leaf_ok:                # leaf missing: every listed lane is leaf_missing (path null) in every phase
                out.append(_spool_entry(r["lane"], r["socket"], "leaf_missing", dropped=r["foreign_key_dropped"]))
                continue
            if path:
                try:
                    size = os.path.getsize(path) if os.path.isfile(path) else None
                except OSError:
                    size = None
                n, total = spool_archives(os.path.dirname(path))
            c = r["check"]
            state = ("ok" if size is not None else "absent") if c == "verified" else (c or "unverified")
            out.append(_spool_entry(r["lane"], r["socket"], state, path, size, n, total,
                                    r["offset"] if state in SPOOL_READ_STATES else None, r["foreign_key_dropped"]))
        out.append(_spool_entry("_bridge", None, "ok" if leaf_ok else "leaf_missing"))
        out.append(_spool_entry("_fleet", None, fleet_state))
        return checked, out


def spool_loop(reader):
    """EVT spool per-lane tail → route_spool → SSE (1s 폴링 · 레인별 오프셋 영속 · truncate 감지 · 상한 로테이션 — SpoolReader)."""
    last_err = None
    while True:
        try:
            reader.tick()
            last_err = None
        except Exception as e:   # (0.14.56) one failed pass never ends the reader thread (the pin's loop had no guard)
            sig = type(e).__name__
            if sig != last_err:
                last_err = sig
                _log("spool reader pass failed (%s: %s) - retried next poll; repeats not logged"
                     % (sig, " ".join(str(e).split())[:120]))
        time.sleep(SPOOL_POLL_SECS)


def kanban_loop(world, hub):
    """`_round/tasks/*.json` mtime 게이트 스캔 → world.kanban + patch_top (기능 9)."""
    last = -1.0
    while True:
        mt = scan_dir_mtime(TASKS_DIR, ".json")
        if mt != last:
            last = mt
            kb = scan_kanban(TASKS_DIR)
            with world.lock:
                world.kanban = kb
            fr = world.top_frame("kanban")
            if fr:
                hub.publish(fr)
        time.sleep(KANBAN_POLL_SECS)


def verdict_loop(world, hub):
    """`*VERDICT*.md` mtime 워치 → world.review + fx verdict + patch_top (기능 10)."""
    last = -1.0
    seen = set()
    while True:
        mt = scan_dir_mtime(ROUND_DIR, ".md")
        if mt != last:
            last = mt
            rv = scan_verdicts(ROUND_DIR)
            with world.lock:
                world.review = rv     # 상태 반영은 무조건 (백로그 무관·손실 0)
            for fr in verdict_fx(rv["items"], seen):   # 신선 항목만 fx (과거 억제)
                hub.publish(fr)
            fr = world.top_frame("review")
            if fr:
                hub.publish(fr)
        time.sleep(VERDICT_POLL_SECS)


def board_loop(world, hub):
    """히트 링 60s 영속 + 비용 캐시 갱신 + 전광판 patch_top (기능 12)."""
    while True:
        time.sleep(BOARD_PERSIST_SECS)
        world.cost_cache = {"ts": time.time(),
                            "value": read_cost_today(TRANSCRIPTS_DB)}
        persist_heat(world)
        fr = world.top_frame("board")
        if fr:
            hub.publish(fr)


# ------------------------------------------------------------------ HTTP
class Handler(BaseHTTPRequestHandler):
    timeout = _req_timeout()    # B4-1 — 요청 처리 소켓 시간 제한(HUD_REQ_TIMEOUT · 0=끔 · 윈도우 종전=없음)
    world = None
    hub = None
    routes = {}
    token = None
    origins = set()

    def log_message(self, *a):  # 조용히
        pass

    def log_error(self, fmt, *a):
        # 시간 제한으로 끊은 접속은 줄을 찍지 않고 /health 의 계수로만 센다(접속마다 한 줄이면 로그가 불어난다).
        if isinstance(fmt, str) and fmt.startswith("Request timed out"):
            with _STATS_LOCK:
                _STATS["timeouts"] += 1

    def _send(self, code, ctype, body, cache=False):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        allow = cors_header_for(self.command, self.headers.get("Origin"), self.origins)
        if allow:
            self.send_header("Access-Control-Allow-Origin", allow)
            self.send_header("Vary", "Origin")
        if cache:
            self.send_header("Cache-Control", "max-age=86400")
        else:
            # HTML·API는 항상 최신 강제 — WKWebView(iframe)가 무헤더 응답을 휴리스틱
            # 캐시해 구버전 HUD가 재시작 후에도 잔존하는 것 차단(벤더 JS만 위 max-age).
            self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/world":
            body = json.dumps(self.world.snapshot(), ensure_ascii=False).encode()
            return self._send(200, "application/json; charset=utf-8", body)
        if path == "/stream":
            return self._sse()
        if path == "/health":   # B4-4 — 데몬의 건강 확인·오피스 화면·앱이 쓴다. 기존 주소의 응답은 바꾸지 않는다.
            return self._send(200, "application/json; charset=utf-8", health_body())
        if path == "/history":
            try:
                after = float((self.path.split("after=")[1].split("&")[0])
                              if "after=" in self.path else 0)
            except ValueError:
                after = 0.0
            body = json.dumps({"events": read_history(after)}, ensure_ascii=False).encode()
            return self._send(200, "application/json; charset=utf-8", body)
        if path == "/skills":   # D6: 카페 팝업스토어 진열용 스킬 카탈로그 (127.0.0.1·60s 캐시)
            body = json.dumps(scan_skills(), ensure_ascii=False).encode()
            return self._send(200, "application/json; charset=utf-8", body)
        if path == "/peek":
            tok = self.headers.get("X-HUD-Token")
            if not self.token or not tok or not secrets.compare_digest(str(tok), str(self.token)):
                return self._send(403, "application/json", b'{"ok": false, "error": "bad_token"}')
            key = (self.path.split("key=")[1].split("&")[0]) if "key=" in self.path else ""
            if not CMD_KEY_RE.match(key) or key not in self.world.known_keys():
                return self._send(403, "application/json", b'{"ok": false, "error": "bad_key"}')
            found, socket = self.world.socket_for(key)   # M1: 스냅샷 socket 캐리(재독 금지)
            if not found:                                 # 미지 키 → fail-closed
                return self._send(403, "application/json", b'{"ok": false, "error": "bad_key"}')
            rows = peek_surface(key, socket)
            body = json.dumps({"ok": rows is not None, "lines": rows or []},
                              ensure_ascii=False).encode()
            return self._send(200, "application/json; charset=utf-8", body)
        if path in self.routes:
            fp, ctype, cache = self.routes[path]
            try:
                with open(fp, "rb") as f:
                    body = f.read()
                if ctype.startswith("text/html"):   # 조작 토큰 주입 (동일 페이지 한정)
                    body = body.replace(b"__HUD_TOKEN__", (self.token or "").encode())
                    # W1-c 조용한 실패 배너 부트 가드 주입 — __HUD_TOKEN__ 치환과 별개
                    # 앵커(</head> 직전, 실측 존재). office3d.html 본문 무접촉 원칙 준수.
                    body = body.replace(
                        b"</head>",
                        b'<script src="/office-boot.js"></script>\n</head>', 1)
                    if b"/office-boot.js" not in body:  # 주입 self-check (침묵 실패 방지)
                        sys.stderr.write(
                            "[hud_bridge] WARN: office-boot.js 주입 실패 — "
                            "%s 에 </head> 앵커 부재\n" % fp)
                        sys.stderr.flush()
            except OSError:
                return self._send(404, "text/plain", b"missing asset")
            # B4-2 — 응답 전송은 try 밖: try 는 파일 읽기와 본문 치환만 감싼다(끊긴 응답 뒤에 404 를 덧붙이지 않는다).
            return self._send(200, ctype, body, cache)
        if path == "/favicon.ico":
            return self._send(204, "text/plain", b"")
        return self._send(404, "text/plain", b"not found")

    def do_OPTIONS(self):  # preflight 무조건 deny → 교차출처 커스텀헤더 요청 차단
        self._send(403, "text/plain", b"denied")

    def do_POST(self):
        if self.path.split("?")[0] != "/command":
            return self._send(405, "text/plain", b"unsupported")
        try:
            n = int(self.headers.get("Content-Length") or 0)
            if n <= 0 or n > 65536:
                raise ValueError
            body = json.loads(self.rfile.read(n))
        except Exception:
            return self._cmd_result(400, False, "bad_json", None)   # fail-closed
        ok, err, cleaned = gate_command(
            body, self.headers.get("X-HUD-Token"), self.token,
            self.headers.get("Origin"), self.origins, self.world.known_keys())
        if not ok:
            return self._cmd_result(403, False, err, body if isinstance(body, dict) else None)
        key, text = cleaned["key"], cleaned["text"]
        # M1 소켓 캐리: 정식 키(<slug>@surface:N)에서 스냅샷 socket 을 조회(depts.json 재독 금지).
        # 미지 키는 fail-closed 거부. @ 뒤 bare surface:N 만 --surface 로, 부서 소켓은 전역 옵션
        # `cys --socket <path>` 로 해당 데몬에 라우팅 — 본부(socket=None)는 --socket 생략.
        found, socket = self.world.socket_for(key)
        if not found:
            return self._cmd_result(403, False, "unknown_target", cleaned)
        bare = key.split("@", 1)[1]
        pre = [CYS] + (["--socket", socket] if socket else [])
        # 동일화 경로: cys send(타이핑) → send-key Return(확정). argv 배열 직접
        # 전달이라 shell 해석 표면 없음. 주입은 surface.input_injected 이벤트로
        # 데몬→브리지→SSE로 되돌아와 화면에 배달 연출로 확인된다(동시성).
        r1 = subprocess.run(pre + ["send", "--surface", bare, "--", text],
                            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=10, **_nostdin(), **NOWIN)
        if r1.returncode != 0:
            return self._cmd_result(502, False,
                                    "send_failed: " + (r1.stderr or "")[:120], cleaned)
        r2 = subprocess.run(pre + ["send-key", "--surface", bare, "Return"],
                            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=10, **_nostdin(), **NOWIN)
        if r2.returncode != 0:
            return self._cmd_result(502, False,
                                    "return_failed: " + (r2.stderr or "")[:120], cleaned)
        return self._cmd_result(200, True, None, cleaned)

    def _cmd_result(self, code, ok, err, req):
        try:  # 감사 로그 (원칙: 모든 조작 시도 기록 — allow·deny 불문)
            os.makedirs(STATE_DIR, exist_ok=True)
            with open(os.path.join(STATE_DIR, "command_audit.jsonl"), "a") as f:
                f.write(json.dumps({
                    "ts": time.time(), "ok": ok, "err": err,
                    "origin": self.headers.get("Origin"),
                    "key": (req or {}).get("key"),
                    "text": (req or {}).get("text"),
                }, ensure_ascii=False) + "\n")
        except OSError:
            pass
        body = json.dumps({"ok": ok, "error": err}).encode()
        self._send(code, "application/json; charset=utf-8", body)

    do_PUT = do_DELETE = do_PATCH = lambda self: self._send(405, "text/plain", b"unsupported")

    def _sse(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream; charset=utf-8")
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        q = self.hub.attach()
        try:
            first = json.dumps({"t": "world", "world": self.world.snapshot()},
                               ensure_ascii=False)
            self.wfile.write(f"data: {first}\n\n".encode())
            self.wfile.flush()
            while True:
                try:
                    data = q.get(timeout=15.0)
                    self.wfile.write(f"data: {data}\n\n".encode())
                except Empty:
                    self.wfile.write(b": keepalive\n\n")
                self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, OSError) as e:
            if isinstance(e, TimeoutError):
                with _STATS_LOCK:
                    _STATS["timeouts"] += 1
        finally:
            self.hub.detach(q)


def health_body():
    """B4-4 /health 본문 — 프로세스 번호·기동 식별자·팩 버전·화면 자산 세 파일 유무(파일 정보만 · 내용 안 읽음)·시간 제한 계수."""
    def has(*parts):
        try:
            return os.path.isfile(os.path.join(WEB_DIR, *parts))
        except OSError:
            return False
    with _STATS_LOCK:
        touts = _STATS["timeouts"]
        dsnap = _STATS.get("damaged_snapshots", 0)
    sup = _SUPERVISOR
    try:
        subs = sup.liveness() if sup is not None else None
    except Exception:
        subs = None   # /health must answer even if the snapshot fails
    if subs is not None:
        subs["damaged_snapshots"] = dsnap
    rd = _SPOOL
    try:
        spool_checked, spool = rd.health() if rd is not None else (False, None)
    except Exception:
        spool_checked, spool = False, None   # /health must answer even if the spool snapshot fails (the daemon's W1 sees no `spool`)
    return json.dumps({
        "spool_schema": SPOOL_SCHEMA,        # (0.14.56 X-8 CARRIER · PLAN contract 3) read by every cysd's spool_watch
        "spool_checked": spool_checked,
        "spool": spool,
        "subs": subs,
        "ok": True,
        "pid": os.getpid(),
        "boot_id": BOOT_ID,
        "pack_version": os.environ.get("HUD_PACK_VERSION") or None,
        "assets": {
            "office3d_html": has("office3d.html"),
            "office_boot_js": has("office-boot.js"),
            "three_module_js": has("vendor", "three.module.js"),
        },
        "timeouts": touts,
    }, ensure_ascii=False).encode()


class _BridgeServer(ThreadingHTTPServer):
    def server_bind(self):
        # 표준 HTTPServer.server_bind 는 바인드 직후 socket.getfqdn(host) 를 불러 역방향 이름 조회를 한다 — 이름 해석이 느린 기계
        # (CI 러너 등)에서는 그 몇 초~수십 초 동안 listen 이 시작되지 않아 /health·/world 가 열리지 않는다. server_name 은 어디에서도
        # 쓰지 않으므로 조회 없이 호스트 문자열을 그대로 둔다(동작 변화 없음 · 윈도우 포함 같은 효과).
        socketserver.TCPServer.server_bind(self)
        host, port = self.server_address[:2]
        self.server_name = str(host)
        self.server_port = port

    def handle_error(self, request, client_address):
        # 시간 제한으로 끊긴 쓰기(멈춘 수신자)·끊긴 연결은 줄도 추적도 없이 넘긴다 — 시간 제한은 /health 계수로만 센다(B4-3).
        exc = sys.exc_info()[1]
        if isinstance(exc, (TimeoutError, BrokenPipeError, ConnectionResetError, ConnectionAbortedError)):
            if isinstance(exc, TimeoutError):
                with _STATS_LOCK:
                    _STATS["timeouts"] += 1
            return
        # B4-3 요청 처리 중 예외 — 표준 추적 앞에 시각·스레드 이름 한 줄을 먼저 찍는다.
        _log("요청 처리 예외 (client=%s)" % (client_address,))
        super().handle_error(request, client_address)


_SHUTDOWN_LOCK = threading.Lock()


def _shutdown(reason):
    """B4-6 종료 절차 — 자식에게 종료 신호 → 최대 1초 대기 → 남은 것 강제 종료 → 프로세스 종료."""
    if not _SHUTDOWN_LOCK.acquire(blocking=False):   # 동시에 두 번 들어와도 한 번만 실행
        return
    try:
        _log("shutdown: %s" % reason)
        with _CHILDREN_LOCK:
            procs = list(_CHILDREN)
        for p in procs:
            try:
                p.terminate()
            except Exception:
                pass
        t_end = time.monotonic() + 1.0
        while time.monotonic() < t_end:
            if all(p.poll() is not None for p in procs):
                break
            time.sleep(0.05)
        for p in procs:
            if p.poll() is None:
                try:
                    p.kill()
                except Exception:
                    pass
        os._exit(0)
    except Exception:
        os._exit(0)


def _lifeline():
    """B2 수명줄 — 표준입력이 닫히면(데몬이 어떤 이유로든 사라짐) 종료 절차. 신호·부모 번호 폴링은 쓰지 않는다."""
    try:
        while True:
            b = os.read(0, 1)    # 버퍼 잠금 없는 읽기(종료 길의 "could not acquire lock" 방지)
            if not b:
                break
    except Exception:
        pass
    _shutdown("lifeline")


def _bind_or_exit():
    """B4-5 포트를 먼저 잡는다 — 못 잡으면 한 줄 찍고 바로 끝낸다(토큰 파일을 건드리기 전)."""
    try:
        return _BridgeServer((BIND, PORT), Handler)
    except OSError as e:
        _log("포트 %s 를 잡지 못해 종료합니다 (%s) — 토큰 파일은 건드리지 않았습니다" % (PORT, " ".join(str(e).split())[:80]))
        sys.exit(1)


def main():
    srv = None
    if not _legacy_win():
        srv = _bind_or_exit()                          # B4-5 — 윈도우 종전 순서는 아래 srv is None 분기
        signal.signal(signal.SIGTERM, lambda *_: _shutdown("sigterm"))     # B4-6
        if os.environ.get("HUD_LIFELINE") == "stdin":  # B2 — 파이프를 줄 때만(잘못된 배선은 브리지를 곧바로 끝낸다)
            threading.Thread(target=_lifeline, name="lifeline", daemon=True).start()
    world = World()
    hub = Hub()
    poke = threading.Event()
    os.makedirs(STATE_DIR, exist_ok=True)
    token = secrets.token_hex(16)          # 세션 토큰 — 기동마다 회전
    tk_path = os.path.join(STATE_DIR, "token")
    with open(tk_path, "w") as f:
        f.write(token)
    os.chmod(tk_path, 0o600)               # state 내부 신규 파일 권한 (게이트 자기보호)
    Handler.world = world
    Handler.hub = hub
    Handler.token = token
    Handler.origins = allowed_origins(PORT)
    Handler.routes = {
        "/": (os.path.join(WEB_DIR, "office3d.html"), "text/html; charset=utf-8", False),
        "/vendor/three.module.js":
            (os.path.join(WEB_DIR, "vendor", "three.module.js"),
             "text/javascript; charset=utf-8", True),
        # W1-c 부트 가드 — 침묵 실패 복구 안내. cache=False(no-store): 보안·복구
        # 자산이 WKWebView 휴리스틱 캐시로 구버전 잔존하면 안 됨(HTML과 동일 근거).
        "/office-boot.js":
            (os.path.join(WEB_DIR, "office-boot.js"),
             "text/javascript; charset=utf-8", False),
    }
    load_heat(world)                       # 히트 링 복원 (재시작 생존)
    world.cost_cache = {"ts": time.time(), "value": read_cost_today(TRANSCRIPTS_DB)}
    coal = Coalescer()                     # fx 전역 초당 예산 = 단일 인스턴스 (events·spool 공유)
    threading.Thread(target=fleet_loop, args=(world, hub, poke), daemon=True).start()
    # P2-1: 단일 events_loop → 부서별 멀티 구독 슈퍼바이저(공유 hub·coal·poke)
    sup = SubscriptionSupervisor(world, hub, coal, poke, STATE_DIR)
    global _SUPERVISOR
    _SUPERVISOR = sup   # (0.14.49) before the supervisor thread starts, so /health never sees a half-built object
    threading.Thread(target=sup.run, daemon=True).start()
    rd = SpoolReader(world, hub, coal)     # (0.14.56) loads the leaf by explicit path; reads no lane before the first non-null fleet
    global _SPOOL
    _SPOOL = rd                            # before its thread starts, so /health never sees a half-built reader
    threading.Thread(target=spool_loop, args=(rd,), daemon=True).start()
    threading.Thread(target=kanban_loop, args=(world, hub), daemon=True).start()
    threading.Thread(target=verdict_loop, args=(world, hub), daemon=True).start()
    threading.Thread(target=board_loop, args=(world, hub), daemon=True).start()
    if srv is None:
        srv = _BridgeServer((BIND, PORT), Handler)
    Handler.timeout = _req_timeout()
    _log(f"http://{BIND}:{PORT}  (읽기 전용 · 127.0.0.1 한정)")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
