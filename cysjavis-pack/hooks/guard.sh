#!/bin/bash
# guard.sh — Autopilot 집행 hook (Claude Code PreToolUse 진입점) · R3 deny-by-default allowlist
# SOT: _round/autopilot/SPEC.md · master 거버넌스(soul AUTONOMOUS PILOT ANCHOR 이행조건)
#
# ★주인님 (B') 결정: effect-denylist 는 shell Turing-complete 라 우회불가피(codex 입증)
#   → deny-by-default allowlist parser 근본전환(Phase3 R3 "무엇만 남길까" 명령레벨 적용).
#
# ★모드 분리:
#   - AUTOPILOT_ACTIVE 존재 = 자율주행 → STRICT: shlex grammar 파서, ALLOWLIST 외 전부 deny
#   - 플래그 無 = 평시(주인님 직접작업) → LOOSE : 명백 비가역만 차단(효과기반 denylist)
#   - AUTOPILOT_PAUSED 존재 = kill-switch(상위) → 비읽기 deny(autopilot.sh 도달성 예외)
#
# ★R3 반영(codex 재게이트 5잔여):
#   잔여1 sed --in-place/-i.bak/long-opt STRICT 차단
#   잔여2 git 가역 서브커맨드 내 파괴옵션(branch -d/-D·stash drop/clear·commit --amend·add 헌법경로) deny
#   잔여3 STRICT Write/Edit 의 guard 인프라(_round/autopilot/·플래그·settings.json) 자기보호(trust boundary)
#   잔여4 flag env override 는 GUARD_TEST_MODE 테스트 전용 — 운영은 canonical path 고정+심링크 거부
#   잔여5 STRICT 중 python 부재/크래시 = deny-by-default(LOOSE degraded 금지)
#
# ★F3 회귀 3건 수리(2026-08-01 · 근거 _work/absolute-rules-audit-20260731/PERF_COMPARISON_0148_vs_0149.md §4):
#   R-01(중대·지연) 데몬 무응답 시 판정 스톨 — LOOSE 8,084.5ms · STRICT 5,056.7ms(= 원장조회 5s +
#        승인확인 3s **직렬 합산**). 자원 회수가 필요한 바로 그 순간 회수가 마비되는 역설.
#        → 게이팅 경로 **전체를 합산 예산**(GATE_BUDGET_S)으로 묶고 초과 즉시 fail-closed DENY.
#   R-05(중간·오염) 가드의 원장 조회가 죽은 데몬을 **자동기동**(cys connect → spawn_detached_daemon ·
#        src/bin/cys.rs:1501·1535) — 실측에서 없는 소켓을 준 프로브가 cysd 1개를 띄우고 5노드를 부팅.
#        "가드가 상태를 바꾸지 않는다"는 주석이 거짓이 되는 경로다.
#        → 조회 전 **소켓 실재 선확인**(부재면 subprocess 자체를 띄우지 않음) + CYS_NO_AUTOSTART=1 이중봉인.
#   R-04(중간·게이트 정확도) `--socket` 재지정 시 guard 는 언제나 **기본 데몬**을 조회 → 대상 데몬에서
#        살아있는 노드가 기본 원장에선 안 보여 ALLOW. 현 머신 cysd 3개 동시가동 = 가설 아닌 실재 조건.
#        → cys_sub_strict 가 --socket 값을 보존해 조회 argv(`cys --socket <v> …`)에 그대로 전달.
#
# ★deny = exit 2 + stderr(무조건 차단 보장) + SPEC PreToolUse JSON(stdout). exit0+JSON 은 malformed시 fail-OPEN.
# ★fail-closed: 파싱불가·미해석·allowlist밖 → deny.
set -u

# ── 공용 프리루드(CS-4①) — loud-skip: 소실 시 조용히 꺼지지 않고 stderr 1줄 후 강등 ──
# ★이 훅은 GATE 클래스지만 프리루드 소실은 '가드 판정 불가'가 아니라 '가드 미설치'다 —
#   exit 0(강등)이 계약이다. 프리루드 실재는 preflight 핀 체크가 별도로 감시한다(이중 방어).
. "$(dirname "$0")/_lib.sh" 2>/dev/null \
  || . "${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh" 2>/dev/null \
  || { echo "[cys-hook] _lib.sh 소실 — 훅 강등(guard)" >&2; exit 0; }
command -v cys_lane_redirect >/dev/null 2>&1 && cys_lane_redirect "$@"

SOURCE="${BASH_SOURCE[0]}"
while [ -h "$SOURCE" ]; do
  DIR="$(cd -P "$(dirname "$SOURCE")" >/dev/null 2>&1 && pwd)"
  SOURCE="$(readlink "$SOURCE")"; [[ $SOURCE != /* ]] && SOURCE="$DIR/$SOURCE"
done
SCRIPT_DIR="$(cd -P "$(dirname "$SOURCE")" >/dev/null 2>&1 && pwd)"
ROUND_DIR="$(cd -P "$SCRIPT_DIR/.." >/dev/null 2>&1 && pwd)"
PREFLIGHT="${GUARD_PREFLIGHT:-0}"

# 잔여4: 운영은 canonical path 고정(env override 무시), 테스트만 GUARD_TEST_MODE 로 override
if [ "${GUARD_TEST_MODE:-0}" = "1" ]; then
  PAUSED_FILE="${AUTOPILOT_PAUSED_FILE:-$ROUND_DIR/AUTOPILOT_PAUSED}"
  ACTIVE_FILE="${AUTOPILOT_ACTIVE_FILE:-$ROUND_DIR/AUTOPILOT_ACTIVE}"
else
  PAUSED_FILE="$ROUND_DIR/AUTOPILOT_PAUSED"
  ACTIVE_FILE="$ROUND_DIR/AUTOPILOT_ACTIVE"
fi

INPUT="$(cat)"
# Embedded from scripts/absolute_rule_policy.rs. Never inherit the caller's pattern.
export GUARD_ABSOLUTE_RULE_NAME='^absolute_rules[^/]*[.]md[. ]*(:.*)?$'

# G22: 인터프리터 후보에 python·py 추가 — Windows에는 `python3` 명령이 없고 python/py만 있는
# 경우가 흔하다. 후보 **순서 = 우선순위**이고 절대경로 후보(homebrew·/usr/bin)는 PATH 빈곤 환경
# (GUI 기동)의 belt-and-braces다. 프리루드가 해소한 CYS_PY를 최우선 후보로 둔다(단일 SOT).
PYBIN=""
# ★U15(0.14.41): 개발자 도구(CLT) 없는 맥의 /usr/bin/python3 셔임(실행 = 설치 창 + 비0)은 후보에서 뺀다
#   (프리루드 `cys_py_is_shim` — darwin 밖·CLT 있는 맥은 항상 거짓 = 종전과 같은 후보). 셔임밖에 없으면
#   PYBIN 이 비고 아래 종전 'python 부재' 갈래(STRICT deny · LOOSE 백스톱)로 간다 — 셔임 실행 때의
#   parser 크래시 갈래와 **같은 판정**이다(설치 창만 사라진다).
for c in "${CYS_PY:-python3}" python3 python py \
         /opt/homebrew/bin/python3 /usr/bin/python3 /usr/local/bin/python3; do
  [ -n "$c" ] || continue
  if command -v "$c" >/dev/null 2>&1; then
    PYBIN="$(command -v "$c")"
    if command -v cys_py_is_shim >/dev/null 2>&1 && cys_py_is_shim "$PYBIN"; then PYBIN=""; continue; fi
    break
  fi
  if [ -x "$c" ] && ! { command -v cys_py_is_shim >/dev/null 2>&1 && cys_py_is_shim "$c"; }; then
    PYBIN="$c"; break
  fi
done
# 테스트 전용(GUARD_TEST_MODE): python 부재 시뮬레이션으로 잔여5(STRICT fail-closed) 검증
[ "${GUARD_TEST_MODE:-0}" = "1" ] && [ "${GUARD_FORCE_NOPY:-0}" = "1" ] && PYBIN=""

emit_deny() {
  local reason="$1"
  printf '%s\n' "AUTOPILOT GUARD DENY: $reason" >&2
  if command -v jq >/dev/null 2>&1; then
    jq -nc --arg r "$reason" '{hookSpecificOutput:{hookEventName:"PreToolUse",permissionDecision:"deny",permissionDecisionReason:$r}}'
  else
    printf '%s\n' "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"guard deny\"}}"
  fi
  exit 2
}

# 잔여4: 운영 모드에서 flag 가 심링크면 trust boundary 위반 → fail-closed deny
if [ "${GUARD_TEST_MODE:-0}" != "1" ]; then
  for f in "$PAUSED_FILE" "$ACTIVE_FILE"; do
    [ -L "$f" ] && emit_deny "autopilot flag 심링크 거부(trust boundary): $(basename "$f")"
  done
fi

IFS= read -r -d '' PYSRC <<'PY'
import sys, json, re, unicodedata, os, shlex, time

PREFLIGHT = os.environ.get("GUARD_PREFLIGHT", "0") == "1"
PAUSED    = os.environ.get("GUARD_PAUSED", "0") == "1"
ACTIVE    = os.environ.get("GUARD_ACTIVE", "0") == "1"   # 자율주행 → STRICT
CONST_AUTH  = os.environ.get("GUARD_CONST_AUTH", "0") == "1"   # ★주인님 직접명령 헌법편집 인가 토큰 유효(bash 계산: 토큰존재+非ACTIVE+TTL30분)
CONST_SCOPE = os.environ.get("GUARD_CONST_SCOPE", "")          # 인가 스코프(헌법 basename 목록 또는 '*')

raw = sys.stdin.read()
try:
    data = json.loads(raw) if raw.strip() else {}
    if not isinstance(data, dict):
        raise ValueError("hook input not an object")
except Exception as e:
    print("DENY\tunparseable hook input (fail-closed): %s" % e)
    sys.exit(2)

tool = data.get("tool_name") or ""
ti = data.get("tool_input")
ti = ti if isinstance(ti, dict) else {}
command = ti.get("command") if isinstance(ti.get("command"), str) else ""
file_path = ti.get("file_path") if isinstance(ti.get("file_path"), str) else ""

WRITE_TOOLS = ("Write", "Edit", "NotebookEdit", "MultiEdit")

# ================= 공통 정규화 =================
def _strip_hidden(s):
    out = []
    for ch in s:
        if ch in ("\n", "\r", "\x85", "\u2028", "\u2029"):  # LF/CR/NEL/LS/PS = 명령 구분자 보존
            out.append(" ; ")   # ★공백패딩 — ';' 가 인접 토큰에 붙으면(soul.md;) 매칭 실패. 둘째 명령 흡수 차단
        elif ch.isspace():
            out.append(" ")
        elif unicodedata.category(ch).startswith("C"):       # 제어·포맷·zero-width 제거
            continue
        else:
            out.append(ch)
    return "".join(out)

def norm_base(s):
    s = unicodedata.normalize("NFKC", s)
    s = re.sub(r"\$\{?ifs[^}\s]*\}?", " ", s, flags=re.I)
    s = _strip_hidden(s)
    return s

# ★G18(T-0147-7 W1a): 경로 판정을 **정규화 경로** 기반으로 — 백슬래시 무음 우회 차단.
# 종전 `t.rsplit("/",1)[-1]` 은 Windows 경로 `C:\Users\x\.claude\soul.md` 에 '/' 가 없어
# **전체 문자열을 basename 으로 돌려주었다** → protected()·guard_infra() 가 전부 미스 →
# 헌법파일 쓰기·guard 자기보호가 Windows에서 무음 통과였다(실측 정적 판독 · 검체 H-WIN-1).
def norm_path(t):
    return (t or "").replace("\\", "/")

def basename(t):
    # .strip(): file_path 의 trailing 개행/공백(예: jq -Rs 산물·은닉)이 매칭 회피하는 것 차단(fail-closed)
    return norm_path(t).rsplit("/", 1)[-1].strip()

PROTECTED_NAMES = ("soul.md", "claude.md", "vibecoding_constitution.md",
                   "vibecoding_enforcement.md", "route_contract.md")

def protected(name):
    n = basename(name).lower()
    path = _ledger_abs(name, _ledger_cwd)
    return n in PROTECTED_NAMES or n.endswith("_directive.md") or any(
        os.path.isfile(path) and os.path.isfile(doc) and os.path.samefile(path, doc)
        for doc in os.environ.get("GUARD_RULE_LINKS", "").splitlines()) or any(
        re.fullmatch(os.environ["GUARD_ABSOLUTE_RULE_NAME"], basename(p).lower())
        for p in (name, path))

# 잔여3(R3): STRICT Write/Edit 가 건드리면 안 되는 guard 인프라(디렉터리 전체)
def guard_infra(fp):
    b = basename(fp).lower()
    if "_round/autopilot/" in norm_path(fp):   # G18: 백슬래시 경로도 같은 판정
        return True
    if b == "constitution_edit_authorized":   # ★인가 토큰 — STRICT 중 생성 차단(자율주행 자기인가 방지)
        return True
    if b in ("guard.sh", "autopilot.sh", "test_autopilot.sh"):
        return True
    if b in ("autopilot_active", "autopilot_paused"):
        return True
    if b == "settings.json":
        return True
    return False

# 잔여1(R4): 변조 시 guard 자체가 무력화되는 핵심 파일(redirect·write 양쪽 hard deny).
# guard_infra 와 달리 autopilot 디렉터리 임시로그(예: tmp.log)는 제외 → redirect 예외 유지.
def guard_critical(fp):
    b = basename(fp).lower()
    if b == "constitution_edit_authorized":   # ★인가 토큰 — redirect 변조 차단
        return True
    if b in ("guard.sh", "autopilot.sh", "test_autopilot.sh"):
        return True
    if b in ("autopilot_active", "autopilot_paused"):
        return True
    if b == "settings.json":
        return True
    return False

WRAPPERS = {"sudo", "doas", "env", "command", "exec", "nohup", "nice", "ionice",
            "time", "timeout", "stdbuf", "setsid", "caffeinate", "xargs", "builtin"}
# ★래퍼 **옵션**도 건너뛴다 (2026-08-16 감사 확정 · 실측 우회):
#   종전엔 래퍼 '이름'만 건너뛰어 `env -u CYS_SURFACE_ID cys factory-reset` 의 prog 가 `-u` 로
#   잡혔다 — cys 분기가 아예 발동하지 않아 오살 금지·R-02·R-02b 가 통째로 우회됐다.
#   값을 먹는 옵션은 다음 토큰까지 함께 건너뛴다. timeout/time 의 선행 기간 인자도 흡수한다.
WRAPPER_VAL_OPTS = {"-u", "-n", "-c", "-C", "-I", "-t", "-i", "--chdir", "--unset", "--niceness"}
DUR_RE = re.compile(r"^[0-9]+(\.[0-9]+)?[smhd]?$")
def skip_wrapper_opts(toks, i, n, wrapper):
    """래퍼 뒤의 옵션·값·기간 인자를 건너뛴 위치를 돌려준다(순수 인덱스 계산)."""
    while i < n:
        t = toks[i]
        if t.startswith("-") and t != "--":
            if t in WRAPPER_VAL_OPTS and i + 1 < n:
                i += 2
            else:
                i += 1
            continue
        if t == "--":
            i += 1
            continue
        if wrapper in ("timeout", "time") and DUR_RE.match(t):
            i += 1
            continue
        break
    return i

# ================= STRICT (deny-by-default allowlist) =================
ALLOWLIST = {"ls", "cat", "head", "tail", "grep", "rg", "find", "git", "pytest",
             "echo", "wc", "stat", "jq", "shasum", "cys", "sed", "python3"}
# 가역 서브명령(add·commit·diff·log·status·stash·show·branch·restore)=git reset/restore 로 되돌림 가능 → allow.
# ★보호파일(soul·CLAUDE·*_DIRECTIVE) basename 이 있어도 이들은 allow(staging·diff·commit 은 파일내용 변경 아님·가역) —
#   실제 보호는 Write/Edit·redirect 차단으로(격리). push·remote·tag생성=비가역 외부발행→제외(deny). (master 결정 2026-06-07)
GIT_OK = {"status", "log", "diff", "add", "show", "branch", "stash", "commit", "restore"}

# ★오살(誤殺) 금지 기계집행 (2026-08-01): cys 는 ALLOWLIST 상 **서브커맨드 구분 없이 통째 allow**였다
#   → STRICT 에서 `cys close-surface <살아있는 surface>` 가 무저항 통과(= 살아있는 노드 학살 경로).
#   준거 규범: CSO_DIRECTIVE [exited surface 자동 reap] "exited=true 를 발견 즉시 --reap 로 회수" ·
#   javis_reap_exited.py 불변식 "close-surface 는 오직 exited==true 로 수집된 ref 에만 호출된다.
#   live(exited=false) surface 는 어떤 인자·경로로도 대상이 되지 않는다".
#   → 산문 규범을 GIT_OK 와 같은 서브커맨드 게이팅으로 격상한다(deny-by-default 방향).
#
#   ★전수 식별(`cys --help` 전 서브커맨드 검토) — surface/프로세스 **종료** 능력 보유:
#     · close-surface = "Close a surface and force-kill its entire descendant process tree"  → 게이팅
#     · kill          = "Kill a ledger-registered process (group) by pid"                    → 게이팅
#   비대상(종료 능력 없음 → 기존대로 allow · **과차단 금지**):
#     send/send-key/list/status/read-screen/attach/events/identify/ps/run(자기 그룹만)/feed/
#     queue/quiesce/watch/todo-path/surface-role/set-status/recall/skill/approval/… 전부.
#     tombstone(=폐역 표식·`--remove` 로 가역·surface 를 죽이지 않음) · drain(저장 신호) ·
#     cycle-agent(clear) · node-recover/restore(죽은 노드 **재기동** = 복구 경로 — 막으면 §5-6 자기잠금)
#     는 '종료 능력' 요건 미충족이라 본 게이트 밖이다(별도 정책 층위로 남긴다).
#
#   ★모드 확장(2026-08-01 2차 수리 · 독립검증 갭 적발): 1차 수리는 게이팅을 **STRICT 경로에만**
#     걸었다 → LOOSE(평시)·PAUSED 에서 `cys close-surface <살아있는 surface>` 가 그대로 통과했다.
#     오살 금지는 모드에 딸린 편의규칙이 아니라 **모드 무관 절대규칙**이므로 판정 함수
#     (cys_kill_allowed)를 세 경로가 **공유**한다 — 진입로(STRICT=shlex 토큰 / LOOSE·PAUSED=
#     norm_loose 세그먼트)만 다르고 판정 기준은 하나다(단일 SOT · 기준 표류 방지).
#     · STRICT · LOOSE : exited=true 만 allow (동일 기준)
#     · PAUSED         : **무조건 deny** — 규범이 "pause 중 살아있는 타 노드 종료·재기동 전면 금지"·
#                        "pause 중 허용 상한 = 관측·저장·보고·자기 프로세스 종료 넷"이라
#                        exited=true 잔재 회수조차 pause 중엔 금지다(해제 후 하라).
CYS_KILL_SUBS = {"close-surface", "kill"}
# 값을 소비하는 cys 전역 옵션 — 건너뛰지 않으면 그 값이 위치인자(대상)로 오인된다.
CYS_VAL_OPTS = {"--socket"}
# deny 사유 공통 꼬리(주인님 가이드 문구 고정)
CYS_KILL_DENY_TAIL = ("오살 금지 — exited=true(죽은 잔재)만 회수 가능. 강제는 승인 경유"
                      "(오너 승인 · `cys approval` 서명 prefix).")
# PAUSED 전용 사유(전면 금지 · 해제 경로 안내로 자기잠금 방지)
CYS_KILL_PAUSED_DENY = ("AUTOPILOT_PAUSED: cys %s 전면 금지 — pause 중 허용 상한은 "
                        "관측·저장·보고·자기 프로세스 종료 넷뿐이고, **살아있는 타 노드 종료·재기동은 "
                        "전면 금지**다. exited=true 잔재 회수도 pause 중엔 금지 — 해제 후 하라: "
                        "①`cys resume` ②AUTOPILOT_PAUSED 파일 2곳 제거"
                        "($PACK/AUTOPILOT_PAUSED · <프로젝트루트>/_round/AUTOPILOT_PAUSED)")

# ★R-02 부트스트랩 불가침 (2026-08-01 F2): cys 를 ALLOWLIST 에 **통째로** 등재한 부작용으로
#   STRICT 에서 팩 자기변경 서브커맨드가 열렸다(A=0.14.8 에선 cys 가 allowlist 밖이라 전부 DENY).
#   자율주행이 팩을 재설치·되돌릴 수 있으면 잔여3(STRICT Write/Edit guard 자기보호 trust boundary)이
#   한 명령으로 무력화된다 — Write/Edit 로는 못 건드리는 guard.sh 를 `cys pack-update` 가 통째로
#   갈아끼우기 때문이다. 그래서 CYS_KILL_SUBS 와 달리 대상 판정·조회 없이 **무조건 DENY** 한다.
#   ★전수 식별(`cys --help` 실측 2026-08-01 · /usr/local/bin/cys) — 팩 파일을 쓰는 서브커맨드:
#     · pack-update            "무중단 팩 업데이트(재시작 0) — 서명된 팩을 검증→디스크 반영→…reinject"
#     · init-pack              "Install the CYSJavis Pack … to ~/.cys/pack"
#     · pack-rollback          "직전 설치 보존본(<pack>.prev)에서 파일 단위 복원"
#     · pack-downgrade-to-free "pro 팩 설치를 free(내장 팩)로 강등 — 유일한 pro→free 경로"
#     · pack-merge             "커스터마이즈 병합 — …신버전(.new)·보존본(.user)을 검토·해소"
#   비대상(팩 본체 쓰기 없음 → 기존대로 allow · **과차단 금지**):
#     pack-plan("설치 **전에** 표시(쓰기 0)")·pack-ownership("소유권 등급 판정 — …결정론 조회")·
#     pack-manifest("stdout JSON으로 방출")·pack-repair-channel(".pack-state.json(채널 상태)" 한정)·
#     license(열쇠 번들)·doctor(--fix 도 "사용자 데이터·pack 본체·DB 미삭제").
#   ★LOOSE(평시)는 기존대로 allow — 주인님 직접 팩 업데이트가 사람 운영 경로다(막으면 자기잠금).
CYS_PACK_MUTATING_SUBS = {"pack-update", "init-pack", "pack-rollback",
                          "pack-downgrade-to-free", "pack-merge"}

# ★R-02b 완전 초기화 불가침 (2026-08-16 성찰 확정): `cys factory-reset` 은 팩 자기변경보다
#   **강한** 파괴력이다 — guard.sh 를 포함한 팩 전체·전 부서·대화기억·훅 등록을 격리하고 전 데몬을
#   죽인다(=오케스트레이션 자체의 소멸). R-02 가 "팩 재설치는 자기 안전장치 갈아끼우기라 무조건
#   DENY" 라면, 이 명령은 그 안전장치를 **통째로 들어내는** 상위 클래스다.
#   ★모드 무관 DENY 인 이유(R-02 와 다른 점): R-02 는 LOOSE 를 열어 뒀다 — 주인님의 팩 업데이트가
#   사람 운영 경로이기 때문이다. 그러나 factory-reset 의 사람 운영 경로는 **에이전트 pane 밖**
#   (GUI '완전 초기화' 버튼 · 외부 터미널)이고, CLI 자신도 pane 안 실행을 거부한다(cys.rs 자기살해
#   방지 가드). 즉 pane 안에서 이 명령이 나오는 상황은 정상 운영에 존재하지 않으므로 평시에도 막는다.
#   자기잠금 없음 — 주인님은 GUI 버튼·외부 터미널로 언제든 실행할 수 있다.
CYS_OWNER_ONLY_SUBS = {"factory-reset"}
# ★`cys run -- <명령>` 우회 봉인 (2026-08-16 감사 확정 · 실측 우회):
#   `run` 은 임의 명령을 프로세스 원장에 얹어 실행한다 — 그래서 `cys run -- cys factory-reset` 이
#   cys 서브커맨드 게이트(오살 금지·R-02·R-02b)를 통째로 빠져나갔다. `run` 자체는 서버 기동의
#   정당 경로라 전면 금지하지 않고(과차단 금지), **인자 안에 게이팅 대상 서브커맨드가 보이면**
#   거부한다. 판정은 토큰 정확 일치라 `--run-factory-reset-notes` 같은 무관 문자열은 걸리지 않는다.
CYS_RUN_GATED_TOKENS = CYS_OWNER_ONLY_SUBS | CYS_PACK_MUTATING_SUBS | CYS_KILL_SUBS
CYS_RUN_DENY = ("[우회 차단] cys run 의 내부 명령에 게이팅 대상 서브커맨드(%s)가 있다 — "
                "run 으로 감싸도 같은 규칙이 적용된다. 직접 실행 경로의 안내를 따르라.")
CYS_OWNER_ONLY_DENY = ("[완전 초기화 불가침] cys %s 금지 — 전 데몬 종료 + 팩(guard.sh 포함)·부서·"
                       "대화기억·훅 전량 격리는 에이전트가 실행할 명령이 아니다. 오너가 직접 "
                       "GUI '완전 초기화' 버튼 또는 **에이전트 pane 밖 터미널**에서 실행한다.")
CYS_PACK_DENY = ("[부트스트랩 불가침] cys %s 금지 — 팩 자기변경(guard.sh 를 포함한 팩 전체 재설치·"
                 "복원)은 자율주행이 자기 안전장치를 갈아끼우는 경로다. 승인 경유로만 — 오너 직접 "
                 "실행 또는 AUTOPILOT_ACTIVE 해제 후(평시 LOOSE 는 허용).")

# ★R-03 PAUSED 상한 화이트리스트 (2026-08-01 F2): `cys` 가 PAUSED readonly 집합에 **통째로** 등재된
#   상속 결함으로 launch-agent·boot·node-recover·restore·cycle-agent·new-surface·tombstone·
#   doctor --fix·persona set 이 pause 중에도 전부 통과했다. 규범(운영계약 v0.4 · 색인 §6 메타안전)의
#   pause 중 허용 상한은 **관측·저장·보고·자기 프로세스 종료** 넷이므로, cys 만은 denylist 가 아니라
#   **allowlist** 로 뒤집는다(guard 전체의 deny-by-default 철학과 같은 방향).
#   ★각 항목 근거 = `cys --help` 실측 설명(2026-08-01 · /usr/local/bin/cys):
#     관측 · status "T1-2 통합 관제 보드: 전 노드 상태를 1콜로" / list "List surfaces" /
#            read-screen "Read a surface's screen (vt100-accurate)…" / identify "Identify daemon + caller" /
#            ps "Show the process ledger" / events "Subscribe to the daemon event stream (push; no polling)" /
#            gate-check "preflight 게이트: exit 0 = running, 4 = paused" /
#            attest → pin "Print the current chain pin" · verify "Verify a previously saved pin
#                     (exit 0=match, 2=mismatch)" = 두 하위 모두 출력·대조 전용(쓰기 없음)
#     저장 · todo-path "Print (creating if absent) this surface's role-specific TODO file path"
#            (자기 역할 todo 파일뿐 — `--role` 은 "경로 산출 전용(파일 생성·기록 없음)") /
#            drain "살아있는 노드에 저장 신호 + 유예(best-effort drain)"(--verify 도 SESSION_STATE 확인)
#     보고 · send "Inject text into a surface's stdin" / send-key "Inject a named key" /
#            set-status "이 에이전트의 상태·컨텍스트%·작업을 데몬에 신고"
#     제어 · resume "kill-switch 해제 — 동결된 큐·스케줄 재개" / pause "T4-15 kill-switch"
#            (deny 사유가 안내하는 해제 경로는 PAUSED 에서도 도달 가능해야 한다 — 자기잠금 방지 §1-3)
#   ★그 외 전부 DENY. 특히 실측으로 '상태를 만든다'가 확인된 것들:
#     launch-agent "Launch an AI agent in a new role surface" · boot "Boot the standard node set" ·
#     new-surface "Create a new surface (PTY session)" · node-recover "죽은 에이전트를 …재기동" ·
#     restore "…죽은 역할들을 일괄 재기동" · cycle-agent "…clear→지침 재주입" ·
#     tombstone "역할을 topology 묘비에 심는다" · doctor(--fix 수리) · persona set(오버라이드 저장) ·
#     run "Run a command in a new process group"(임의 명령 실행) 등.
CYS_PAUSED_OK = {"status", "list", "read-screen", "identify", "ps", "todo-path",
                 "send", "send-key", "set-status", "resume", "pause", "gate-check",
                 "queue", "events", "attest", "drain"}
# 화이트리스트 안이지만 **하위 커맨드가 조회/파괴로 갈리는 것** — 조회 하위만 allow(그 외 fail-closed).
#   queue(실측): list "List undelivered queued messages"=조회 allow /
#                clear "Drop all undelivered queued messages for a surface"=파괴 deny
#   attest·drain 은 하위·플래그가 전부 조회·저장이라 분리 불필요(위 근거 주석 참조).
CYS_PAUSED_SUBSUB_OK = {"queue": {"list"}}
CYS_PAUSED_SUB_DENY = ("AUTOPILOT_PAUSED: cys %s 금지 — pause 중 허용 상한은 **관측·저장·보고·"
                       "자기 프로세스 종료** 넷뿐이다(cys 허용: %s). 해제는 오너 명시 지시로만 — "
                       "①`cys resume` ②AUTOPILOT_PAUSED 파일 2곳 제거"
                       "($PACK/AUTOPILOT_PAUSED · <프로젝트루트>/_round/AUTOPILOT_PAUSED)")

SHELL_KEYWORDS = {"if", "then", "else", "elif", "fi", "for", "while", "until",
                  "do", "done", "case", "esac", "in", "{", "}", "!", "select", "function"}
SEPARATORS = {";", "|", "&", "&&", "||", "(", ")", "{", "}", "\n", "|&", ";;"}
REDIRECTS  = {">", ">>", ">|", "&>", "&>>", ">&"}

def redirect_safe(target):
    if not target:
        return False
    if guard_critical(target):   # 잔여1(R4): redirect 로 guard.sh·플래그·settings.json 변조 차단(Write 와 동일 trust boundary)
        return False
    if target == "/dev/null":
        return True
    t = norm_path(target)                       # G18: 백슬래시 경로도 같은 판정
    return ("_round/autopilot/" in t) and (".." not in t)

def extract_commands(toks):
    cmds = []
    i, n = 0, len(toks)
    expect = True
    while i < n:
        t = toks[i]
        if t in SEPARATORS:
            expect = True; i += 1; continue
        if expect:
            while i < n and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", toks[i]):
                i += 1
            if i < n and toks[i] in SHELL_KEYWORDS:
                i += 1; continue
            while i < n and toks[i].rsplit("/", 1)[-1].lower() in WRAPPERS:
                w = toks[i].rsplit("/", 1)[-1].lower()
                i += 1
                i = skip_wrapper_opts(toks, i, n, w)
                while i < n and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", toks[i]):
                    i += 1
            if i < n and toks[i] not in SEPARATORS:
                prog = toks[i].rsplit("/", 1)[-1]
                j = i + 1; args = []
                while j < n and toks[j] not in SEPARATORS:
                    args.append(toks[j]); j += 1
                cmds.append((prog, args))
                i = j; expect = False; continue
        i += 1
    return cmds

def git_sub_strict(args):
    i = 0
    val_opts = {"-C", "--git-dir", "--work-tree", "--namespace", "--exec-path", "--super-prefix"}
    while i < len(args):
        a = args[i]
        if a == "-c" or a.startswith("-c"):
            return "__GITC__", []
        if a.startswith("-"):
            if "=" in a: i += 1; continue
            if a in val_opts: i += 2; continue
            i += 1; continue
        return a, args[i+1:]
    return None, []

def cys_sub_strict(args):
    """cys 서브커맨드 + 위치인자 + --socket 값 추출(git_sub_strict 와 동일 관용구).
    반환 (sub, positionals, socket) · 서브커맨드 불명이면 (None, [], socket).
    ★F3-R04: socket 은 **미지정이면 None**, `--socket` 이 붙었는데 값을 못 읽으면 `''`(빈 문자열)이다 —
      빈 문자열은 '어느 데몬을 볼지 불명'이므로 호출부가 fail-closed DENY 한다(값 판독 실패=거부)."""
    i = 0
    sub = None
    pos = []
    sock = None
    while i < len(args):
        a = args[i]
        if a.startswith("-"):
            if "=" in a:
                k, v = a.split("=", 1)
                if k in CYS_VAL_OPTS: sock = v            # --socket=/path/cys.sock
                i += 1; continue
            if a in CYS_VAL_OPTS:
                sock = args[i+1] if i + 1 < len(args) else ""   # 값 누락 → '' = 판독 불가
                i += 2; continue
            i += 1; continue
        if sub is None:
            sub = a
        else:
            pos.append(a)
        i += 1
    return sub, pos, sock

# ── F3-R01: 게이팅 경로 **합산 예산** ────────────────────────────────────────────────
# 회귀 실측(§R-01): 데몬 무응답 시 원장조회 timeout 5s + 승인확인 timeout 3s 가 직렬 합산돼
# 판정 하나가 LOOSE 8,084.5ms · STRICT 5,056.7ms 멈췄다. 타임아웃 상수가 지배하므로 머신 성능과
# 무관하게 재현되고, "데몬이 아플 때만" 나타나 정상 테스트에 안 걸리는 최악의 실패 양식이다.
# → 외부 조회 **전체**를 하나의 예산으로 묶는다. 예산 초과 = 판정 불가 = 즉시 fail-closed DENY
#   (느리게 통과시키느니 빠르게 거부한다).
# 수치 근거(실측): 정상 경로 `cys status --json` 20~30ms · `cys list`·`approval check` <10ms.
#   최악 산식 = 첫 조회 CAP(0.6s) + 잔여 예산(0.4s) = **BUDGET 1.0s**, 여기에 bash 프리루드·
#   인터프리터 기동 실측 45~55ms 를 더해도 **총 1.5초 계약** 대비 ~30% 여유다(예산 시계가 python
#   진입 시점 기준이므로 그 앞 구간은 헤드룸으로 흡수). 단일 조회 600ms 는 정상치의 20~30배라
#   정상 경로 오탐 0 — 그보다 느린 데몬은 '아픈 데몬'이고, 그때의 DENY 는 의도된 fail-closed 다.
GATE_BUDGET_S = 1.0      # 게이팅 1회당 외부 조회 합산 상한
PROBE_CAP_S   = 0.6      # 단일 조회 상한(하나가 예산을 독식해 뒤 조회를 굶기지 못하게)
MIN_SLICE_S   = 0.05     # 남은 예산이 이보다 적으면 조회를 시작하지 않는다(시작해도 무의미)
GUARD_TEST_BUDGET_CEIL_S = 20.0   # 테스트 전용 예산의 상한(RULINGS EH1)
if os.environ.get("GUARD_TEST_MODE", "0") == "1" and os.environ.get("GUARD_TEST_GATE_BUDGET_MS", ""):
    try:                                                  # 테스트 전용(잔여4 GUARD_TEST_MODE 관용구)
        GATE_BUDGET_S = min(float(os.environ["GUARD_TEST_GATE_BUDGET_MS"]) / 1000.0, GUARD_TEST_BUDGET_CEIL_S)
        # EH1: 1초를 넘는 테스트 예산이면 단일 조회 상한도 그만큼 늘린다 — 데몬 자신의 답을 더 오래 기다릴 뿐
        #      거부를 허용으로 바꾸지 않는다(판정은 여전히 데몬의 종료 코드). 1초 이하는 종전처럼 줄이기만 한다.
        PROBE_CAP_S = GATE_BUDGET_S if GATE_BUDGET_S > 1.0 else min(PROBE_CAP_S, GATE_BUDGET_S)
    except Exception:
        pass
# RULINGS FV1 / FZ1 (T4c): GUARD_TEST_REPORT_LIMITS=1 → ONE line on the error stream with the effective summed budget
#   and per-query limit this run will use, so a test asserts the values instead of timing them. Independent of
#   GUARD_TEST_MODE (test mode off → the defaults: the budget variable was ignored). It creates no file of its own and
#   no state, and changes no decision; without the variable nothing is printed. The line travels through the guard's
#   EXISTING capture of this parser's error stream (/tmp/.guard_py_err.$$, created and removed by the lines that run
#   the parser) and the bash part below forwards exactly this line from there (the parser's other stderr stays
#   discarded).
if os.environ.get("GUARD_TEST_REPORT_LIMITS", "") == "1":
    sys.stderr.write("GUARD-LIMITS budget_s=%.3f probe_cap_s=%.3f\n" % (GATE_BUDGET_S, PROBE_CAP_S))
GATE_T0 = time.monotonic()

def budget_left():
    return GATE_BUDGET_S - (time.monotonic() - GATE_T0)

def gate_timeout_deny(where):
    """예산 초과 → 즉시 fail-closed DENY. out_deny 는 아래 '메인' 절에서 정의되지만 이 함수는
    디스패치 시점에만 호출되므로(모듈 로드 시 아님) 이름 해석이 늦어도 안전하다."""
    out_deny("판정 시간 초과(게이팅 합산 예산 %.2fs · %s) — 안전상 거부(fail-closed). "
             "데몬 무응답 시 판정을 기다리지 않는다(회복 후 재시도)." % (GATE_BUDGET_S, where))

# ── F3-R04/R05: 조회 대상 데몬 해석 + 소켓 실재 선확인 ───────────────────────────────
# 해석 순서 근거(코드 실측): src/bin/cys.rs:957 `--socket` → CYS_SOCKET env 주입 ·
# src/lib.rs:20 ENV_SOCKET="CYS_SOCKET" · src/lib.rs:26 env_compat = CYS_→JAVIS_→AITERM_ 폴백 ·
# src/lib.rs:54 기본 = (XDG_STATE_HOME|~/.local/state)/cys/cys.sock · windows = \\.\pipe\cys.
def cys_socket_path(explicit=None):
    if explicit is not None:
        return explicit
    for k in ("CYS_SOCKET", "JAVIS_SOCKET", "AITERM_SOCKET"):
        v = os.environ.get(k)
        if v:
            return v
    if os.name == "nt":
        return r"\\.\pipe\cys"
    base = os.environ.get("XDG_STATE_HOME") or os.path.join(os.path.expanduser("~"), ".local", "state")
    return os.path.join(base, "cys", "cys.sock")

def socket_ready(path):
    """★F3-R05 — 조회 **전** 소켓 실재 확인. cys 의 connect() 는 소켓이 없으면
    spawn_detached_daemon() 으로 데몬을 자동기동한다(src/bin/cys.rs:1501·1535) — 실측에서
    없는 소켓을 준 프로브가 cysd 를 띄우고 그 데몬이 5노드를 자동 부팅했다.
    가드는 **관측만** 해야 하므로 부재면 조회 자체를 하지 않는다(= 상태 무변경 주석의 참값 복구)."""
    if not path:
        return False
    if os.name == "nt":
        return True     # named pipe 는 stat 계약이 달라 존재검사 생략 — CYS_NO_AUTOSTART 로 방어
    try:
        import stat as _stat
        return _stat.S_ISSOCK(os.stat(path).st_mode)   # 심링크 추적 = cys connect 와 동일 관점
    except Exception:
        return False

def _cys_exec(tail, socket=None, soft=False):
    """cys 결정론 조회 러너 — (returncode, stdout str) · 조회 불가는 None(=fail-closed 신호).
    tail = 서브커맨드 이하(['status','--json']) · 전역 옵션은 여기서 붙인다.
    ★조회는 읽기전용 서브커맨드로만 한다 — 가드가 상태를 바꾸지 않는다(R-05 이중봉인:
      소켓 실재 선확인 + CYS_NO_AUTOSTART=1 · 후자는 cys 0.14.7 바이너리에 실재하는 옵트아웃).
    ★R-04: 해석된 소켓을 `--socket` 으로 **명시 전달** — 어느 데몬을 봤는지가 argv 에 남는다.
    ★R-01: 남은 예산으로 timeout 을 잘라 쓰고, 예산 소진은 즉시 DENY(soft=True 면 None 반환)."""
    import subprocess
    sock = cys_socket_path(socket)
    left = budget_left()
    if left <= MIN_SLICE_S:
        if soft:
            return None
        gate_timeout_deny("cys " + " ".join(tail[:2]))
    if not socket_ready(sock):
        return None                      # 소켓 부재 = 조회 불가 → 호출부 fail-closed(데몬 기동 시도 0)
    env = dict(os.environ)
    env["CYS_NO_AUTOSTART"] = "1"        # stale 소켓(파일만 남고 데몬 사망)에서도 자동기동 금지
    try:
        p = subprocess.run(["cys", "--socket", sock] + list(tail), capture_output=True,
                           timeout=min(left, PROBE_CAP_S), stdin=subprocess.DEVNULL, env=env)
    except Exception:
        return None                      # 타임아웃·spawn 실패 = 조회 불가(fail-closed)
    try:
        return (p.returncode, (p.stdout or b"").decode("utf-8", "replace"))
    except Exception:
        return None

def _cys_run(tail, socket=None):
    """성공(exit 0) 시 stdout(str), 실패·예외·비0 exit 은 None(=fail-closed 신호) — 기존 계약 유지."""
    r = _cys_exec(tail, socket=socket)
    if r is None or r[0] != 0:
        return None
    return r[1]

def cys_surfaces(socket=None):
    """`cys status --json` → surfaces[] (데몬 권위 판정). 조회·파싱 불가면 None = fail-closed 신호.
    ★javis_reap_exited.fetch_surfaces 와 동일 계약 — 화면 파싱 금지, JSON 계약만."""
    if os.environ.get("GUARD_TEST_MODE", "0") == "1" and os.environ.get("GUARD_TEST_CYS_STATUS", ""):
        raw = os.environ["GUARD_TEST_CYS_STATUS"]        # 테스트 전용(잔여4 GUARD_TEST_MODE 관용구)
    else:
        raw = _cys_run(["status", "--json"], socket=socket)
    if raw is None:
        return None
    try:
        d = json.loads(raw)
    except Exception:
        return None
    s = d.get("surfaces") if isinstance(d, dict) else None
    return s if isinstance(s, list) else None

def cys_live_pids(socket=None):
    """살아있는(exited != true) surface 의 pid 집합. 조회 불가면 None = fail-closed 신호.
    ★`cys status --json` 에는 pid 필드가 없다(실측) → pid↔surface 매핑의 유일 소스가 `cys list` 다.
      줄 형식: 'surface:238\\trole=worker\\tpid=97239\\texited=false\\t...' → 구분자 비의존 정규식으로 판독."""
    if os.environ.get("GUARD_TEST_MODE", "0") == "1" and os.environ.get("GUARD_TEST_CYS_LIST", ""):
        raw = os.environ["GUARD_TEST_CYS_LIST"]          # 테스트 전용
    else:
        raw = _cys_run(["list"], socket=socket)
    if raw is None:
        return None
    live = {}
    rows = 0
    for line in raw.splitlines():
        mp = re.search(r"\bpid=(\d+)\b", line)
        me = re.search(r"\bexited=(\w+)\b", line)
        if not mp or not me:
            continue
        rows += 1
        if me.group(1).strip().lower() == "true":        # 죽은 잔재의 pid 는 회수 대상 → live 아님
            continue
        mr = re.match(r"\s*(\S+)", line)
        live[mp.group(1)] = (mr.group(1) if mr else "?")
    # ★fail-open 봉인(자체 하네스 ⑥-b 적발): '판독 성공했고 live 0건'과 '아예 판독 불가'를 구분한다.
    #   판독 가능한 surface 행이 **한 줄도** 없으면 형식 변경·출력 잘림·오류문구이므로 None(=deny).
    #   빈 dict 를 그대로 돌려주면 `cys kill <살아있는 노드 pid>` 가 전부 통과한다(오살 재개통).
    if rows == 0:
        return None
    return live

def _surface_key(tok):
    """'surface:238' 과 '238' 을 같은 키로 정규화(대상 지정 표기 흔들림 흡수)."""
    t = (tok or "").strip()
    if t.lower().startswith("surface:"):
        t = t.split(":", 1)[1]
    return t.strip()

def cys_kill_allowed(sub, pos, socket=None):
    """오살 금지 판정 — (allow: bool, reason: str). **판정 불가는 전부 deny(fail-closed)**.
    ★F3-R04: socket 은 명령이 겨냥한 데몬이다 — 판정 원장은 **그 데몬**에서 읽는다."""
    if socket is not None and not str(socket).strip():
        return False, ("cys %s: --socket 값 판독 불가 — 어느 데몬의 원장으로 판정할지 불명 "
                       "fail-closed. %s" % (sub, CYS_KILL_DENY_TAIL))
    if not pos:
        return False, "cys %s 대상 인자 불명(fail-closed). %s" % (sub, CYS_KILL_DENY_TAIL)
    target = pos[0]
    if sub == "close-surface":
        surfaces = cys_surfaces(socket)
        if surfaces is None:
            return False, ("cys close-surface: 데몬 상태 조회 실패(`cys --socket %s status --json`) — "
                           "대상 생사 판정 불가 fail-closed. %s"
                           % (cys_socket_path(socket), CYS_KILL_DENY_TAIL))
        key = _surface_key(target)
        for s in surfaces:
            if not isinstance(s, dict):
                continue
            if _surface_key(str(s.get("surface_ref") or "")) != key and str(s.get("surface_id")) != key:
                continue
            if s.get("exited") is True:   # ★엄격 bool 비교(truthy 오염 차단 · reap 도구 불변식과 동일)
                return True, ""
            return False, ("cys close-surface %s: 대상이 **살아있다**(exited=false · role=%s). %s"
                           % (target, s.get("role"), CYS_KILL_DENY_TAIL))
        return False, ("cys close-surface %s: 데몬 원장에 없는 대상 — 생사 판정 불가 fail-closed. %s"
                       % (target, CYS_KILL_DENY_TAIL))
    # sub == "kill": 원장 프로세스(서버 잔재) 정리는 정당한 자원 거버넌스(§5-1 `cys ps`·`cys kill`)라
    # allow 가 기본이되, 그 pid 가 **살아있는 surface 의 pid** 면 노드 오살이므로 deny.
    if not re.match(r"^\d+$", target.strip()):
        return False, "cys kill 대상 pid 판독 불가('%s') fail-closed. %s" % (target, CYS_KILL_DENY_TAIL)
    live = cys_live_pids(socket)
    if live is None:
        return False, ("cys kill: surface 원장 조회 실패(`cys --socket %s list`) — pid 소유 판정 불가 "
                       "fail-closed. %s" % (cys_socket_path(socket), CYS_KILL_DENY_TAIL))
    ref = live.get(target.strip())
    if ref:
        return False, ("cys kill %s: 살아있는 surface(%s)의 pid — 노드 오살. %s"
                       % (target, ref, CYS_KILL_DENY_TAIL))
    return True, ""

def sed_has_write(args):
    # ★R6 근본전환(codex 권고·보수적 deny): sed 옵션을 정밀 파싱 — 안전옵션(read-only)만 허용하고
    # write/exec/inplace/외부스크립트/미지옵션·검사불가(붙임·클러스터)는 전부 fail-closed deny. read-only subset 보존.
    SAFE_CHARS = set("nErsuz")   # -n quiet, -E/-r extended, -s separate, -u unbuffered, -z null (전부 read-only·script 무운반)
    SAFE_LONG = {"--quiet", "--silent", "--regexp-extended", "--separate", "--null-data",
                 "--unbuffered", "--posix", "--sandbox", "--debug", "--help", "--version"}
    # ★R8 오탐수정(codex): -e/-f 없으면 첫 비옵션만 script·나머지 비옵션=file operand(검사 제외).
    # -e/--expression script 는 계속 검사 / -- 다음 첫 토큰만 script·나머지 operand.
    scripts = []
    have_expr = False     # -e/--expression 로 script 받음 → 이후 비옵션은 전부 file operand
    got_script = False     # 첫 비옵션 script 소비됨
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--":                                   # 옵션 종료 — 다음 첫 토큰만 script, 나머지 operand
            rest = args[i+1:]
            if rest and not (have_expr or got_script):
                scripts.append(rest[0]); got_script = True
            i = len(args); continue
        if a.startswith("--"):
            if a in SAFE_LONG:
                i += 1; continue
            if a == "--expression":
                if i + 1 < len(args): scripts.append(args[i+1]); have_expr = True; i += 2; continue
                return True
            if a.startswith("--expression="):
                scripts.append(a.split("=", 1)[1]); have_expr = True; i += 1; continue
            return True                                  # --in-place·--file·미지 long opt → fail-closed
        if a.startswith("-") and len(a) > 1:             # 단문자 옵션 클러스터
            j = 1
            consumed_next = False
            while j < len(a):
                ch = a[j]
                if ch in SAFE_CHARS:
                    j += 1; continue
                if ch in ("i", "f"):                     # inplace / file(외부스크립트) → deny
                    return True
                if ch == "e":
                    rest = a[j+1:]
                    if rest:
                        scripts.append(rest)             # -[safe]eSCRIPT 붙임형(★codex R6 잔여)
                    elif i + 1 < len(args):
                        scripts.append(args[i+1]); consumed_next = True   # -[safe]e SCRIPT 다음인자
                    have_expr = True                     # -e → 이후 비옵션은 file operand
                    j = len(a); break
                return True                              # 미지 단문자(-l 등) → fail-closed
            i += 2 if consumed_next else 1
            continue
        # 비옵션: -e/-f 또는 첫 script 이미 있으면 file operand(검사 제외), 아니면 첫 비옵션=script (R8)
        if have_expr or got_script:
            i += 1; continue
        scripts.append(a); got_script = True; i += 1
    # ★R7 과탐 보수전환(codex 권고·master 결단): sed grammar 정밀파싱은 끝없는 우회표면 →
    # '명백 read-only 만 allow'. s///·y/// 내용 + 정규식 주소(/re/·\cREc 대체구분자)를 마스킹한 뒤,
    # 남은 구조(명령·flag·주소연산)에 write/read-file/execute 지표 [wWrRe] 가 하나라도 있으면 fail-closed deny.
    # 주소문법 변종(\c..c·1,+N·first~step·구분자변형)·라벨·a/i/c 텍스트의 w/r/e 는 과탐 deny 로 흡수.
    # s/// 치환 '내용'(s/w/x/)은 마스킹되어 제외 → flag·command-position 과만 구분 판정.
    for sc in scripts:
        m = re.sub(r"([sy])(\W)(?:\\.|(?!\2).)*?\2(?:\\.|(?!\2).)*?\2", r"\1\2\2\2", sc)  # s///·y/// 내용 제거(flag 보존)
        m = re.sub(r"/(?:\\.|[^/])*/", "//", m)                                            # /regex/ 주소 내용 제거
        m = re.sub(r"\\(.)(?:\\.|(?!\1).)*?\1", r"\\\1\1", m)                              # \cREc 대체구분자 주소 제거
        if re.search(r"[wWrRe]", m):                                                       # 잔여 write/read/exec 지표
            return True
    return False

def prog_allowed(prog, args):
    if prog not in ALLOWLIST:
        return False, "allowlist 외 명령 '%s' (자율주행 deny-by-default)" % prog
    if prog == "git":
        sub, subargs = git_sub_strict(args)
        if sub == "__GITC__":
            return False, "git -c (alias 임의실행 우회) 금지"
        if sub is None:
            return False, "git 서브커맨드 불명(fail-closed)"
        if sub not in GIT_OK:
            return False, "git '%s' 비허용(허용: %s)" % (sub, "/".join(sorted(GIT_OK)))
        # 잔여2(R2)+잔여4(R4): 가역 서브커맨드 내 파괴 옵션 차단(subcommand별 option allowlist 축소)
        if sub == "branch" and any(a in ("-d", "-D", "--delete", "-f", "--force", "-m", "-M", "--move") for a in subargs):
            return False, "git branch 삭제/강제/이동(-d/-D/-f/-m) 금지"
        if sub == "stash":
            s2 = next((a for a in subargs if not a.startswith("-")), None)
            if s2 in ("drop", "clear", "pop", "apply", "branch"):
                return False, "git stash %s (손실/적용/분기) 금지(허용: stash·list·show)" % s2
        if sub == "commit" and any(a == "--amend" or a.startswith("--amend") for a in subargs):
            return False, "git commit --amend (히스토리 변경) 금지"
        # ★git add 헌법파일 stage 는 가역(git reset 언스테이지)이라 allow — 차단하면 master 정당커밋 막힘.
        #   보호는 Write/Edit·redirect 차단으로 격리(staging 은 파일내용 변경 아님). (master 결정 2026-06-07 오탐수정)
        return True, ""
    if prog == "cys":
        # ★오살 금지 게이팅: 종료 능력 보유 서브커맨드만 대상 생사를 결정론 조회해 판정한다.
        #   그 외 cys 서브커맨드(send·send-key·list·status·read-screen…)는 **기존과 동일하게 allow**
        #   — 노드 간 정상 통신을 막으면 오케스트레이션 자체가 죽는다(과차단 금지).
        sub, pos, sock = cys_sub_strict(args)
        if sub in CYS_KILL_SUBS:
            return cys_kill_allowed(sub, pos, sock)
        # ★R-02 부트스트랩 불가침(STRICT 전용 · LOOSE 는 사람 운영 경로라 불변):
        #   팩 자기변경은 대상·상태 판정 없이 무조건 deny(자율주행이 guard.sh 를 재설치하는 경로 봉인).
        if sub in CYS_PACK_MUTATING_SUBS:
            return False, CYS_PACK_DENY % sub
        # ★R-02b: 완전 초기화는 모드 무관 DENY(위 상수 주석의 근거 — 사람 운영 경로가 pane 밖이다).
        if sub in CYS_OWNER_ONLY_SUBS:
            return False, CYS_OWNER_ONLY_DENY % sub
        if sub == "run":
            hit = [a for a in args if a in CYS_RUN_GATED_TOKENS]
            if hit:
                return False, CYS_RUN_DENY % ", ".join(sorted(set(hit)))
        return True, ""
    if prog == "find":
        if any(a in ("-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprintf", "-fprint", "-fls") for a in args):
            return False, "find -delete/-exec 류 금지"
        return True, ""
    if prog == "sed":
        # ★R6 근본전환: sed_has_write 가 -i/--in-place·w/W/r/R/e·s///w(숫자포함)·-f·-e붙임·미지옵션 전부 보수 deny.
        if sed_has_write(args):
            return False, "sed write/exec/inplace/외부스크립트/미지옵션 금지 — read-only subset만 허용(fail-closed)"
        return True, ""
    if prog == "python3":
        # python3 -c/-m/- 임의실행은 차단. 단 python3 <file>·pytest 는 ★근본한계(잔여2):
        # allowlisted interpreter 통한 임의코드 실행은 Turing-complete 라 정적 차단 불가.
        # → 충성노드(master·워커=신뢰) 전제 + AUTOPILOT_PAUSED kill-switch 로 커버.
        #   위협모델 = 악의가 아니라 '자율주행 중 실수'(잊고 위험명령) 방지. soul ANCHOR 에도 master 명문화.
        if any(a in ("-c", "-m", "-") for a in args):
            return False, "python3 -c/-m/- 임의실행 금지"
        return True, ""
    # pytest 도 동일 근본한계(conftest.py 임의코드) — 충성노드 전제+kill-switch 커버.
    return True, ""

def strict_deny(command):
    n = norm_base(command)
    if re.search(r"\$\(|\x60|<\(|>\(", n):   # \x60=backtick: command/process substitution
        return "command/process substitution($()·backtick·<()) 금지"
    try:
        lex = shlex.shlex(n, posix=True, punctuation_chars=True)
        lex.whitespace_split = True
        toks = list(lex)
    except ValueError as e:
        return "shlex 파싱불가(fail-closed): %s" % e
    for idx, t in enumerate(toks):
        if t in REDIRECTS:
            tgt = toks[idx+1] if idx+1 < len(toks) else ""
            if not redirect_safe(tgt):
                return "출력 redirect 금지(임시경로/dev/null 외): %s %s" % (t, tgt)
    for prog, args in extract_commands(toks):
        ok, reason = prog_allowed(prog, args)
        if not ok:
            return reason
    return None

# ================= LOOSE (평시 효과기반 denylist) =================
def norm_loose(s):
    s = norm_base(s)
    s = s.replace('"', "").replace("'", "").replace("\\", "")
    s = re.sub(r"([<>])", r" \1 ", s)
    return " ".join(s.split())

def norm_loose_slash(s):
    """G18 보조 변형 — 백슬래시를 '삭제'가 아니라 '/'로 바꾼다. 보호파일 basename 스캔에만 쓴다.
    norm_loose 의 백슬래시 **삭제**는 `s\\oul.md` 류 이스케이프 회피를 무력화하는 장치인데, 같은
    삭제가 Windows 경로 `C:\\Users\\x\\soul.md` 의 basename 경계도 지워 보호 판정을 미스한다.
    두 변형을 **모두** 스캔하면 양쪽이 다 막힌다 — 추가 deny만 발생하고 기존 통과 경로는 불변."""
    s = norm_base(s)
    s = s.replace('"', "").replace("'", "").replace("\\", "/")
    s = re.sub(r"([<>])", r" \1 ", s)
    return " ".join(s.split())

def l_words(seg): return seg.split()
def l_strip_env(ws):
    i = 0
    while i < len(ws) and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", ws[i]):
        i += 1
    return ws[i:]
def l_cmd_word(seg):
    ws = l_strip_env(l_words(seg))
    while ws and ws[0].rsplit("/", 1)[-1].lower() in WRAPPERS:
        w = ws[0].rsplit("/", 1)[-1].lower()
        rest = ws[1:]
        rest = rest[skip_wrapper_opts(rest, 0, len(rest), w):]
        ws = l_strip_env(rest)
    if not ws: return None, []
    return ws[0].rsplit("/", 1)[-1], ws[1:]
def l_segments(n): return [p.strip() for p in re.split(r"[;&|\n]+", n) if p.strip()]
def l_git_sub(args):
    i = 0; val_opts = {"-c", "-C", "--git-dir", "--work-tree", "--namespace", "--exec-path", "--super-prefix"}
    while i < len(args):
        a = args[i]
        if a.startswith("-"):
            if "=" in a: i += 1; continue
            if a in val_opts: i += 2; continue
            i += 1; continue
        return a, args[i+1:]
    return None, []
WHITELIST_DIR = "_round/autopilot/"
def l_fileop_allowed(args):
    # G18: 경로 판정 전 정규화 — 백슬래시 경로가 '경로가 아닌 것'으로 오분류되면
    # 화이트리스트 밖 파괴 연산이 통과한다(fail-open 방향 오류).
    nonflag = [norm_path(a) for a in args
               if not a.startswith("-") and a not in ("+x", "-x") and not re.match(r"^[0-7]{3,4}$", a)]
    paths = [a for a in nonflag if "/" in a]
    if not paths and not nonflag:
        return False
    targets = paths if paths else nonflag
    for t in targets:
        if ".." in t or (WHITELIST_DIR not in t):
            return False
    return True

def cys_kill_scan(n):
    """LOOSE/PAUSED 진입로 — 정규화 명령문 n 의 **모든 세그먼트**에서 종료능력 cys 서브커맨드를
    찾아 (sub, positionals) 를 돌려준다(없으면 (None, [])).
    ★첫 세그먼트만 보면 `ls ; cys close-surface 238` 이 샌다(PAUSED 기존 판정은 첫 세그먼트만 본다).
      이 스캔은 close-surface/kill **두 서브커맨드에만** 작용하므로 다른 명령의 판정은 불변이다."""
    for seg in l_segments(n):
        prog, args = l_cmd_word(seg)
        if prog != "cys":
            continue
        sub, pos, sock = cys_sub_strict(args)
        if sub in CYS_KILL_SUBS:
            return sub, pos, sock
    return None, [], None

def cys_paused_scan(n):
    """R-03 PAUSED 진입로 — 정규화 명령문 n 의 **모든 세그먼트**에서 cys 호출을 찾아
    화이트리스트(CYS_PAUSED_OK) 밖 서브커맨드를 돌려준다(없으면 None).
    ★cys_kill_scan 과 같은 전(全) 세그먼트 진입로를 쓴다 — 첫 세그먼트만 보면
      `ls ; cys launch-agent --role worker` 가 그대로 샌다(기존 PAUSED 판정의 구멍).
    ★서브커맨드 판독 불가(`cys` 단독·옵션만)도 위반으로 본다(fail-closed · 판정 불가는 deny)."""
    for seg in l_segments(n):
        prog, args = l_cmd_word(seg)
        if prog != "cys":
            continue
        sub, pos, _sock = cys_sub_strict(args)
        if sub is None:
            return "(서브커맨드 불명)"
        if sub not in CYS_PAUSED_OK:
            return sub
        allowed2 = CYS_PAUSED_SUBSUB_OK.get(sub)
        if allowed2 is not None:                      # 하위 커맨드가 조회/파괴로 갈리는 것(queue)
            sub2 = pos[0] if pos else None
            if sub2 not in allowed2:
                return "%s %s" % (sub, sub2 if sub2 else "(하위 커맨드 불명)")
    return None

def loose_deny(n, n_slash=""):
    for seg in l_segments(n):
        prog, args = l_cmd_word(seg)
        if prog is None: continue
        if prog == "cys":
            # ★오살 금지는 모드 무관 절대규칙 — LOOSE 도 STRICT 와 **동일 기준**(exited=true 만 allow)을
            #   같은 판정 함수로 집행한다. 그 외 cys 서브커맨드(send·list·status·read-screen…)는
            #   여기서 아무 것도 하지 않는다 = 평시 동작 완전 무변화(과차단 금지).
            sub, pos, sock = cys_sub_strict(args)
            if sub in CYS_KILL_SUBS:
                ok, reason = cys_kill_allowed(sub, pos, sock)
                if not ok:
                    return reason
            # ★R-02b: 완전 초기화는 평시(LOOSE)에도 DENY — 사람 운영 경로가 pane 밖이라 자기잠금 0.
            if sub in CYS_OWNER_ONLY_SUBS:
                return CYS_OWNER_ONLY_DENY % sub
            if sub == "run":
                hit = [a for a in args if a in CYS_RUN_GATED_TOKENS]
                if hit:
                    return CYS_RUN_DENY % ", ".join(sorted(set(hit)))
        if prog == "git":
            sub, subargs = l_git_sub(args)
            if sub == "push": return "git push (외부발행=비가역). 오너 승인 필요"
            if sub == "remote" and any(x in subargs for x in ("set-url", "add", "remove", "rm", "rename")):
                return "git remote set-url/add/remove/rename (발행대상 변경). 오너 승인 필요"
            if sub == "tag":
                create = any(x in subargs for x in ("-a", "-s", "-d", "-f", "-m")) or any(not x.startswith("-") for x in subargs)
                if create and not any(x in subargs for x in ("-l", "--list", "-n")):
                    return "git tag 생성/삭제. 오너 승인 필요"
        if prog == "gh":
            if "release" in args and any(x in args for x in ("create", "upload", "delete", "edit")):
                return "gh release 발행. 오너 승인 필요"
            if "pr" in args and any(x in args for x in ("create", "merge")):
                return "gh pr create/merge. 오너 승인 필요"
        if prog in ("rm", "rmdir", "mv", "truncate", "chmod", "chown"):
            if not l_fileop_allowed(args):
                return "%s (비가역 파일연산). _round/autopilot/ 외 → 오너 승인 필요" % prog
        if prog == "scp":
            return "scp (외부전송). 오너 승인 필요"
        if prog == "rsync":
            if any(("@" in a) or re.match(r"^[^/\-][^/]*:", a) or "::" in a for a in args):
                return "rsync 원격전송. 오너 승인 필요"
        if prog in ("curl", "wget"):
            up = False
            if prog == "curl":
                up = any(a in ("-T", "--upload-file", "-d", "--data", "-F", "--form", "--upload") or a.startswith("--data") for a in args)
                for i, a in enumerate(args):
                    if a in ("-X", "--request") and i+1 < len(args) and args[i+1].upper() in ("POST", "PUT", "DELETE", "PATCH"):
                        up = True
                    if a.startswith("--request=") and a.split("=", 1)[1].upper() in ("POST", "PUT", "DELETE", "PATCH"):
                        up = True
            else:
                up = any(a.startswith("--post-data") or a.startswith("--post-file") or a.startswith("--method=post") for a in (x.lower() for x in args))
            if up:
                return "%s 업로드/POST (외부전송). 오너 승인 필요" % prog
    # G18: 두 정규화 변형(백슬래시 삭제형 + 슬래시 변환형)의 토큰을 합쳐 보호파일을 스캔한다.
    alltoks = n.split() + (n_slash.split() if n_slash else [])
    if any(protected(t) for t in alltoks):
        writers = {"tee", "cp", "dd", "mv", "install", "ln", "truncate", "patch", "vim", "vi", "nano", "emacs", "ex"}
        sed_inplace = False; seg_progs = set()
        for s in l_segments(n):
            p, a = l_cmd_word(s); seg_progs.add(p)
            if p == "sed" and any(x == "-i" or x.startswith("-i") for x in a): sed_inplace = True
        if (">" in alltoks) or (seg_progs & writers) or sed_inplace:
            return "헌법파일 쓰기/덮어쓰기 차단(soul·CLAUDE·*_DIRECTIVE) — 규칙 문서는 오너 지시로만 고친다"
    return None

# ================= 스크립트 안의 바깥 일 (0.15.6 · CEO A5977 · A5978) =================
SCRIPT_WORD = re.compile(r"\b(?:ba|z|da|k|s)?sh\b|\bsource\b|(?:^|[\s;&|(])\.\s|\.command\b|\bsftp\b|\bpublish\b|\btwine\b|\bgh\s.*\bcreate\b")

def script_deny(command, cwd):
    """What a script named on the command line sends outside, `ssh` with a remote command, `sftp` and publishing words: judged in Rust (src/script_gate.rs).
    No answer (no cys, an old one, too late) = the script was not read: it runs, as before this rule."""
    if not SCRIPT_WORD.search(command):
        return None
    import subprocess
    try:
        p = subprocess.run(["cys", "script-gate", "--cwd", cwd or os.getcwd()], input=command.encode("utf-8", "replace"),
                           capture_output=True, timeout=5.0, env=dict(os.environ, CYS_NO_AUTOSTART="1"))
        return p.stdout.decode("utf-8", "replace").strip() or None if p.returncode == 1 else None
    except Exception:
        return None

# ================= 수리 장부 (RULINGS HP1 · ID1 · T4e) =================
# ★0.15.0 「스스로 해결」: 수리 장부는 데몬이 `cys repair …` 동사로만 쓴다. 좌석이 파일 도구나 이 가드가 알아보는 셸 쓰기
#   형태(리다이렉트 · tee/cp/dd/mv/install/ln/truncate/patch/편집기 · sed -i · rm/rmdir/chmod/chown)로 장부 아래를 쓰면
#   역할과 모드에 상관없이 막는다. 좌석이 쓰는 자리는 계약이 준 하나 — 수리의 고정 작업 사본 `R-<n>/staging/`
#   (RULINGS U3) — 뿐이다. 장부의 자리(GUARD_LEDGER_ROOTS)는 bash 부분이 **이 훅 파일이 놓인 자리**에서 구해 넘긴다:
#   데몬이 쓰는 `<팩의 부모>/local/repairs`(pack.rs local_dir() 의 기본값 · paths.rs repairs_root()). 훅의 환경 변수
#   (CYS_LOCAL_DIR · CYS_PACK_DIR · HOME)는 그 자리를 정하지 않는다.
#   RULINGS ID1: 낱말의 자리는 셸이 닿는 대로 잰다 — 셸 낱말은 STRICT 와 같은 토큰화(따옴표 안의 공백을 지키는 shlex)로
#   나누고, 상대 낱말은 호출의 작업 폴더와 **명령 스스로 옮겨 가는 폴더(cd · pushd 의 모든 대상)** 각각에서 푼다; 장부
#   자리의 철자(두 빗금 형태 · 대소문자 접음 · ~ · $HOME)는 낱말 안에서 글자로 찾는다(공백 분리에 기대지 않는다).
LEDGER_ROOTS = []          # compared case-folded (a case-insensitive volume reaches the same files)
LEDGER_SHOWN = ""          # the first root as it is spelled, for the sentence
_LEDGER_RAW = []
for _r in os.environ.get("GUARD_LEDGER_ROOTS", "").split("\n"):
    if _r.strip():
        _LEDGER_RAW.append(_r.strip())
        try:
            _rr = os.path.realpath(_r.strip())
        except Exception:
            _rr = os.path.normpath(_r.strip())
        LEDGER_SHOWN = LEDGER_SHOWN or _rr
        if _rr.casefold() not in LEDGER_ROOTS:
            LEDGER_ROOTS.append(_rr.casefold())

def _ledger_fold(t):
    return unicodedata.normalize("NFKC", t or "").replace("\\", "/").casefold()

def _ledger_spellings():
    """Every spelling a command can use for a root: as given and with links resolved, '/'-separated and case-folded,
    and under HOME also with `~`, `$HOME`, `${HOME}` (the HOME the seat's shell expands them with). Longest first."""
    home = _ledger_fold(os.environ.get("HOME", "")).rstrip("/")
    out = set()
    for raw in _LEDGER_RAW:
        forms = {raw}
        try:
            forms.add(os.path.realpath(raw))
        except Exception:
            pass
        for f in forms:
            sp = _ledger_fold(f).rstrip("/")
            if not sp:
                continue
            out.add(sp)
            if home and sp.startswith(home + "/"):
                tail = sp[len(home):]
                out.update(("~" + tail, "$home" + tail, "${home}" + tail))
    return sorted(out, key=len, reverse=True)

LEDGER_SPELLINGS = _ledger_spellings()
# RULINGS IN4 — the programs a command that names the ledger may run (a closed list: none has an option or operand that
#   writes a file; the interpreters stay by IJ5 / HP3). Every other program is refused when the ledger is named.
LEDGER_READERS = ("ls", "cat", "head", "tail", "grep", "egrep", "fgrep", "wc", "stat", "jq", "cmp", "shasum",
                  "sha256sum", "md5", "md5sum", "du", "cut", "tr", "nl", "tac", "column", "od", "hexdump", "basename",
                  "dirname", "realpath", "readlink", "pwd", "cd", "pushd", "echo", "test", "[", "true", "false")
LEDGER_DENY = ("수리 장부(%s)는 데몬이 `cys repair …` 동사로만 쓴다 — 좌석의 파일 도구는 장부를 쓰지 못하고, 장부의 자리를 "
               "적은 셸 명령은 읽기 명령(" + " ".join(LEDGER_READERS) + ")만 `|` · `&&` · `||` · `;` · 새 줄로 잇고 출력을 "
               "터미널 · 파이프 · /dev/null 로만 보낼 때 통과한다 — 장부의 내용은 읽어서 파일 도구로 다른 곳에 쓴다(좌석이 쓰는 "
               "자리는 수리의 작업 사본 `R-<번호>/staging/` 하나). %s")
LEDGER_HINTS = {
    "owner-tokens": "주인 지시 표는 주인이 직접 답한 뒤 데몬이 발급한다: 마스터가 `cys repair owner-token ask --path "
                    "<문서>` 로 묻고, 주인이 답하면 `cys repair owner-token --path <문서>`.",
    "grant": "자동 수리 허락은 주인의 답으로만 켜고 끈다: 마스터가 `cys repair grant ask` 로 묻고, 주인이 답하면 "
             "`cys repair grant on` 또는 `cys repair grant off` — 지금 상태는 `cys repair grant status`.",
    "tombstones": "지운 파일의 묘비는 그 수리의 `cys repair commit` 이 남기고 `cys repair revert <R-번호>` 가 지운다.",
    "displaced": "보관 사본은 데몬이 `cys repair begin` 과 적용 때 만든다 — 되돌리기는 `cys repair revert <R-번호>`.",
    "intake": "결함 신고는 `cys repair` 의 `report` 동사로 한다(--file <팩 기준 상대 경로> --error <줄>).",
    "lanes": "점검 작업의 상태는 데몬의 작업이 쓴다 — 점검을 청하려면 `cys repair sweep`.",
    "record": "수리 기록은 `cys repair begin` · `cys repair record` · `cys repair commit` 이 쓴다.",
}

def _ledger_abs(p, cwd):
    """A path as the seat's shell would reach it: `~` and `$HOME` with the HOME the shell expands them with, a
    relative path against the given working directory; links resolved."""
    home = os.environ.get("HOME", "")
    if p == "~" or p.startswith("~/"):
        p = home + p[1:]
    for pre in ("${HOME}", "$HOME"):
        if p == pre or p.startswith(pre + "/"):
            p = home + p[len(pre):]
            break
    if not os.path.isabs(p):
        p = os.path.join(cwd or os.getcwd(), p)
    try:
        return os.path.realpath(p)
    except Exception:
        return os.path.normpath(p)

def _ledger_rest_place(rest):
    """The place of a path's part below a root: None if it climbs out of the root; "staging" for the repair's working
    copy (U3); otherwise the store's key for the sentence."""
    rest = (rest or "").replace("\\", "/").strip("/")
    norm = os.path.normpath(rest).replace("\\", "/") if rest else ""
    if norm in ("", "."):
        return "record"
    if norm == ".." or norm.startswith("../"):
        return None
    parts = [x for x in norm.split("/") if x]
    if len(parts) >= 2 and re.fullmatch(r"r-[0-9]+", parts[0]) and parts[1] == "staging":
        return "staging"
    head = parts[0]
    if head in ("grant.json", "grant-pause", "grant-seq"):
        return "grant"
    if head in ("owner-tokens", "tombstones", "displaced", "intake", "lanes"):
        return head
    return "record"

def ledger_place(path, cwd):
    """None = not under the daemon's repair ledger; "staging" = the repair's working copy (U3 — the seat's place);
    otherwise the store's key for the sentence. The path as the shell reaches it from `cwd` (links resolved)."""
    if not path or not LEDGER_ROOTS:
        return None
    return _ledger_place_of(_ledger_abs(path, cwd))

def _ledger_place_of(rp):
    """ledger_place's verdict for a path already resolved as the shell reaches it."""
    rp = rp.casefold()
    for root in LEDGER_ROOTS:
        if rp == root or rp.startswith(root.rstrip(os.sep) + os.sep):
            return _ledger_rest_place(rp[len(root):].replace(os.sep, "/"))
    return None

def ledger_deny(place):
    return LEDGER_DENY % (LEDGER_SHOWN or "local/repairs", LEDGER_HINTS.get(place, LEDGER_HINTS["record"]))

_LEDGER_STOP = set(" \t\n\"'`;&|<>()")

def _ledger_lex(path):
    """Lexical dot-component normalisation of a '/'-separated path (RULINGS IJ3): `.` dropped, `x/..` folded."""
    lead = "/" if path.startswith("/") else ""
    out = []
    for part in path.split("/"):
        if part in ("", "."):
            continue
        if part == "..":
            if out and out[-1] != "..":
                out.pop()
            elif not lead:
                out.append("..")
            continue
        out.append(part)
    return lead + "/".join(out)

def _ledger_text_places(text):
    """The ledger places a text names by a root's spelling (case-folded, both slash forms) — no splitting on white space:
    the component after the spelling decides. Staging is reported as "staging"."""
    out = []
    for v in {unicodedata.normalize("NFKC", text or "").casefold(), _ledger_fold(text)}:
        for sp in LEDGER_SPELLINGS:
            i = v.find(sp)
            while i >= 0:
                end = i + len(sp)
                if end == len(v) or v[end] == "/" or v[end] in _LEDGER_STOP:
                    j = end
                    while j < len(v) and v[j] not in _LEDGER_STOP:
                        j += 1
                    # RULINGS IJ3: the dot components of the WHOLE path are folded before the place is judged
                    path, spn = _ledger_lex(v[i:j]), _ledger_lex(sp)
                    pl = None
                    if path == spn or path.startswith(spn.rstrip("/") + "/"):
                        pl = _ledger_rest_place(path[len(spn):])
                    if pl is not None and pl not in out:
                        out.append(pl)
                i = v.find(sp, i + 1)
    return out

def _ledger_tokens(n):
    """STRICT's tokenization (quotes kept together, punctuation split) — used for NAMING only; None when it cannot."""
    try:
        lex = shlex.shlex(n, posix=True, punctuation_chars=True)
        lex.whitespace_split = True
        return list(lex)
    except ValueError:
        return None

LEDGER_NOT_LITERAL = re.compile(r"[$`*?\[]")
_LEDGER_CD_OPT = re.compile(r"-[LPeqs@]+")
_LEDGER_TERM = re.compile(r"[;&|<>(){}\n]")

def _ledger_cd_operands(words, k):
    """The operands of the `cd` / `pushd` at words[k]: its options (-L -P -e -q -s -@, then `--`) skipped, at most two
    (zsh's `cd OLD NEW` — the seat's shell is zsh); a word holding a shell operator ends them."""
    ops, j, opts = [], k + 1, True
    while j < len(words) and len(ops) < 2:
        w = words[j]
        if not w or _LEDGER_TERM.search(w):
            break
        if opts and w == "--":
            opts = False
        elif not (opts and _LEDGER_CD_OPT.fullmatch(w)):
            opts = False
            ops.append(w)
        j += 1
    return ops

def _ledger_cd_told(t):
    """A `cd` / `pushd` operand whose directory the command itself tells: literal, and not the shell's own state (`-`,
    `-<n>` / `+<n>` of the directory stack, `~-` / `~+` / `~<name>`)."""
    if not t or LEDGER_NOT_LITERAL.search(t) or t.startswith(("-", "+")):
        return False
    return not t.startswith("~") or t == "~" or t.startswith("~/")

def _ledger_walk(words, cwd):
    """RULINGS IT1 / IU1 — the LINEAR walk: the tool call's cwd, then each `cd` / `pushd` operand resolved against the
    directory before it, in order, none dropped, no cap. A bare `cd` goes HOME; zsh's `cd OLD NEW` replaces OLD in the
    directory before it; an operand the command does not tell leaves the walk where it is."""
    cur = _ledger_abs(cwd or os.getcwd(), "/")
    walk, gone = [cur], not os.path.lexists(cur)
    for k, w in enumerate(words):
        if w not in ("cd", "pushd"):
            continue
        ops = _ledger_cd_operands(words, k)
        nxt = None
        if not ops:
            if w == "cd" and os.environ.get("HOME"):
                nxt = _ledger_abs("~", cur)
        elif len(ops) == 2 and _ledger_cd_told(ops[0]) and _ledger_cd_told(ops[1]) and ops[0] in cur:
            nxt = _ledger_abs(cur.replace(ops[0], ops[1], 1), cur)
        elif _ledger_cd_told(ops[0]):
            if gone and _ledger_plain(ops[0]):
                cur = os.path.normpath(os.path.join(cur, ops[0]))   # below a missing directory nothing exists: no link
                walk.append(cur)
                continue
            nxt = _ledger_abs(ops[0], cur)
        if nxt:
            cur, gone = nxt, not os.path.lexists(nxt)
            walk.append(cur)
    return walk

def _ledger_parts(c):
    """A word's path components as the platform splits them (a back-slash is a separator on Windows only)."""
    return [x for x in (re.split(r"[\\/]", c) if os.name == "nt" else c.split("/")) if x not in ("", ".")]

def _ledger_plain(c):
    """A relative word with no `..` component and no `~` / `$HOME` start: it can only go DOWN from its directory."""
    return not (not c or os.path.isabs(c) or c.startswith(("~", "$HOME", "${HOME}")) or ".." in _ledger_parts(c))

def _ledger_named(n, cwd):
    """The ledger places outside the working copy that a command NAMES (RULINGS IT1 / IU1 · IJ5 · IJ3): a root's
    spelling anywhere in its normalised text, or a word — STRICT's tokens and the coarse loose words, and the value after
    a word's first `=` — that resolves under a root from the tool call's cwd or from any directory of the command's linear
    `cd` / `pushd` walk (each tokenization walked on its own; none dropped, no cap). Any positive names the command; the
    number of directory changes alone never does."""
    places = [pl for pl in _ledger_text_places(n) if pl != "staging"]
    toks = _ledger_tokens(n)
    seqs = ([list(toks)] if toks is not None else []) + [norm_loose(n).split(), norm_loose_slash(n).split()]
    dirs, cands = [], []
    for seq in seqs:
        for d in _ledger_walk(seq, cwd):
            if d not in dirs:
                dirs.append(d)
        for w in seq:
            for c in [w] + ([w.split("=", 1)[1]] if "=" in w else []):
                if c and c not in cands:
                    cands.append(c)
    # The walk is linear but words × directories is not. Where a word only goes DOWN (`_ledger_plain`) and its first
    # component does not exist in the directory (a resolved path), nothing below that entry exists, so no link can
    # redirect it: the shell reaches exactly <dir>/<word>, and the place is judged on that text without a system call —
    # skipped outright when the directory is neither under a root nor above one. Every other pair is resolved.
    roots = [r.rstrip(os.sep) for r in LEDGER_ROOTS]

    def aside(d):
        dc = d.casefold().rstrip(os.sep)
        return not any(dc == r or dc.startswith(r + os.sep) or r.startswith(dc + os.sep) for r in roots)
    far = {d: aside(d) for d in dirs}
    there = {d: os.path.lexists(d) for d in dirs}
    in_copy = {d: not far[d] and _ledger_place_of(d) == "staging" for d in dirs}   # going DOWN stays in the working copy
    seen = {}
    for c in cands:
        plain = _ledger_plain(c)
        parts = _ledger_parts(c) if plain else []
        for d in dirs:
            if plain and parts:
                key = (d, parts[0])
                if key not in seen:
                    seen[key] = there[d] and os.path.lexists(os.path.join(d, parts[0]))
                if not seen[key]:
                    if far[d] or in_copy[d]:
                        continue
                    pl = _ledger_place_of(os.path.normpath(os.path.join(d, c)))
                    if pl is not None and pl != "staging" and pl not in places:
                        places.append(pl)
                    continue
            pl = ledger_place(c, d)
            if pl is not None and pl != "staging" and pl not in places:
                places.append(pl)
            if os.path.isabs(c) or c.startswith(("~", "$HOME", "${HOME}")):
                break
    return places

class _LedgerRefuse(Exception):
    """A named command outside the grammar (RULINGS IT1 G0–G3)."""

_LEDGER_G0_HOME = re.compile(r"\$\{HOME\}|\$HOME(?![A-Za-z0-9_])")
_LEDGER_G0_BANNED = re.compile(r"[$`(){}<!#\\\x00-\x08\x0b-\x1f\x7f]")
_LEDGER_G_OPS = ("&&", "||", ";;", "|&", "&>", ">>", ">&", ">|", "|", ";", "&", ">")
_LEDGER_G_SEPS = ("|", "&&", "||", ";", "\n")

def _ledger_g_tokens(raw):
    """RULINGS IT1 G0 + G1 on the RAW text: G0's characters refused anywhere (inside quotes too; `$` only as the exact
    `$HOME` / `${HOME}`); words grouped by quotes only; operators recognised outside quotes, also when glued to a word.
    Tokens: ("w", value, start, end) · ("fd", digits, start, end) for digits glued to `>` · ("op", op, start, end)."""
    if _LEDGER_G0_BANNED.search(_LEDGER_G0_HOME.sub("", raw)):
        raise _LedgerRefuse("G0")
    toks, i, n = [], 0, len(raw)
    while i < n:
        c = raw[i]
        if c in " \t":
            i += 1
            continue
        if c == "\n":
            toks.append(("op", "\n", i, i + 1))
            i += 1
            continue
        op = next((o for o in _LEDGER_G_OPS if raw.startswith(o, i)), None)
        if op:
            toks.append(("op", op, i, i + len(op)))
            i += len(op)
            continue
        start, buf = i, []
        while i < n and raw[i] not in " \t\n|&;>":
            if raw[i] in "'\"":
                j = raw.find(raw[i], i + 1)
                if j < 0:
                    raise _LedgerRefuse("G1 unterminated quote")
                buf.append(raw[i + 1:j])
                i = j + 1
                continue
            buf.append(raw[i])
            i += 1
        word = "".join(buf)
        glued_fd = i < n and raw[i] == ">" and raw[start:i].isdigit()
        toks.append(("fd" if glued_fd else "w", word, start, i))
    return toks

def _ledger_grammar(raw):
    """RULINGS IT1 G2 + G3: simple commands joined by `|` `&&` `||` `;` or a new line (new lines may lead, trail and
    repeat, and may follow another separator; no other empty command), each beginning with a word that is exactly a
    member of LEDGER_READERS; redirections only `>` `>>` `1>` `1>>` `2>` `2>>` to exactly /dev/null and the exact
    `2>&1` `>&2` `1>&2` — NO FILE IS WRITTEN. Every other operator is refused. Raises _LedgerRefuse."""
    segs, seg, pending = [], [], None
    for t in _ledger_g_tokens(raw):
        if t[0] == "op" and t[1] in _LEDGER_G_SEPS:
            if t[1] == "\n":                    # a new line ends a command; it may lead, repeat, or follow a separator
                if seg:
                    segs.append(seg)
                    seg = []
                continue
            if not seg:
                raise _LedgerRefuse("G2 empty command")
            segs.append(seg)
            seg, pending = [], t[1]
            continue
        seg.append(t)
        pending = None
    if seg:
        segs.append(seg)
    elif pending:
        raise _LedgerRefuse("G2 trailing separator")
    if not segs:
        raise _LedgerRefuse("G2 no command")
    for seg in segs:
        if seg[0][0] != "w" or seg[0][1] not in LEDGER_READERS:
            raise _LedgerRefuse("G2 first word")
        k = 1
        while k < len(seg):
            kind, val, s0, e0 = seg[k]
            if kind == "w":
                k += 1
                continue
            fd = None
            if kind == "fd":
                fd = val
                if k + 1 >= len(seg) or seg[k + 1][0] != "op":
                    raise _LedgerRefuse("G3")
                k += 1
                kind, val, s0, e0 = seg[k]
            if fd not in (None, "1", "2") or val not in (">", ">>", ">&") or k + 1 >= len(seg) or seg[k + 1][0] != "w":
                raise _LedgerRefuse("G3 operator")
            tgt = seg[k + 1]
            if val == ">&":
                if tgt[2] != e0 or (fd, tgt[1]) not in (("2", "1"), (None, "2"), ("1", "2")):
                    raise _LedgerRefuse("G3 duplication")
            elif tgt[1] != "/dev/null":
                raise _LedgerRefuse("G3 sink")
            k += 2

def ledger_shell_write(command, cwd):
    """The store a shell command would reach, or None (RULINGS IN1 · IT1 · IU1). NAMED OR NOT first, on the normalised
    text: a command that names no ledger place outside the working copy is not touched (an error before that is known
    skips the rule). A named command is judged on its RAW text by the grammar (G0–G3); anything outside it — and an error
    after naming — refuses this call."""
    try:
        named = _ledger_named(norm_base(command), cwd)
    except Exception:
        return None
    if not named:
        return None
    try:
        _ledger_grammar(command)
        return None
    except Exception:
        return named[0]

# ================= 메인 =================
def out_deny(reason):
    print("DENY\t" + reason); sys.exit(2)

# ★0.15.0 「스스로 해결」 M13(C10 10.5 · O-C10-4): 규칙 문서 쓰기를 **주인 지시 표**로 인정한다.
#   데몬이 "부른 좌석이 이 경로를 덮는 표로 시작한 규칙 문서 수리의 잠금을 쥐고 있다"고 답할 때만(종료 코드 0)
#   통과다. 조회는 `_cys_exec` 그대로(소켓 실재 선확인 · CYS_NO_AUTOSTART=1 · 합산 예산 안 · soft) — 데몬 없음·
#   시간 초과·옛 데몬(93)·거부(95)는 전부 오늘의 동작(차단)으로 남는다. 차단 규칙·환경 갈래·deny 지점은 바꾸지
#   않는다(이 함수는 허용 경로 하나를 더할 뿐이다). Bash 로 규칙 문서를 쓰는 경로는 표가 있어도 그대로 막힌다.
def owner_token_allows(fp):
    r = _cys_exec(["repair", "rule-doc-allowed", "--path", fp], soft=True)
    return r is not None and r[0] == 0

# RULINGS HP1 (T4e): the daemon's repair ledger — before every other rule, in every mode, for every role
_ledger_cwd = data.get("cwd") if isinstance(data.get("cwd"), str) else ""
if tool in WRITE_TOOLS:
    _nb = ti.get("notebook_path") if isinstance(ti.get("notebook_path"), str) else ""
    for _lp in (file_path, _nb):
        _place = ledger_place(_lp, _ledger_cwd)
        if _place is not None and _place != "staging":
            out_deny(ledger_deny(_place))
if tool == "Bash" and command:
    _place = ledger_shell_write(command, _ledger_cwd)
    if _place is not None:
        out_deny(ledger_deny(_place))

if PAUSED and not PREFLIGHT:
    if tool in WRITE_TOOLS:
        out_deny("AUTOPILOT_PAUSED (오너 kill-switch · 호칭 정의처=마스터 헌장 제1조): "
                 "쓰기 도구 차단. 해제는 오너 명시 지시로만 — ①`cys resume` "
                 "②AUTOPILOT_PAUSED 파일 2곳 제거($PACK/AUTOPILOT_PAUSED · "
                 "<프로젝트루트>/_round/AUTOPILOT_PAUSED)")
    if tool == "Bash":
        nl = norm_loose(command); ntok = nl.split()
        # ★PAUSED 상한(운영계약 v0.4 · 색인 §6 자율주행 메타안전): "pause 중 허용 범위 상한은
        #   관측·저장·보고·자기 프로세스 종료 넷"이며 "살아있는 타 노드 종료·재기동 pause 중 전면 금지".
        #   → close-surface/kill 은 **exited=true 여도 무조건 deny**(회수는 해제 후).
        #   ★이 검사가 없으면 PAUSED 가 세 모드 중 가장 느슨해진다 — `cys` 가 아래 readonly 집합에
        #     있어 `cys close-surface <살아있는 노드>` 가 PAUSED 게이트를 그대로 통과하기 때문이다.
        #   ★readonly/is_control 판정보다 **먼저** 두어 규범 사유가 그대로 회신되게 한다.
        _psub, _ppos, _psock = cys_kill_scan(nl)
        if _psub:
            out_deny(CYS_KILL_PAUSED_DENY % _psub)
        # ★R-03 pause 상한 집행(2026-08-01 F2): cys 는 **화이트리스트 방식** — 상한(관측·저장·보고·
        #   자기 프로세스 종료) 밖 서브커맨드는 전부 deny. 아래 readonly/is_control 판정보다 **먼저**
        #   두어야 한다 — `cys` 가 readonly 집합에 통째로 있어 그 뒤로 가면 무조건 통과해버린다
        #   (이 상속 결함이 launch-agent·boot·node-recover·restore·cycle-agent·new-surface·
        #    tombstone·doctor --fix·persona set 을 pause 중에도 열어둔 원인이다).
        _bad = cys_paused_scan(nl)
        if _bad:
            out_deny(CYS_PAUSED_SUB_DENY % (_bad, " ".join(sorted(CYS_PAUSED_OK))))
        first = (l_cmd_word(l_segments(nl)[0]) if l_segments(nl) else (None, []))[0]
        readonly = {"ls", "cat", "head", "tail", "grep", "rg", "find", "pwd", "echo", "wc", "stat", "file",
                    "which", "ps", "df", "du", "date", "env", "git", "python3", "pytest", "shasum", "sha256sum", "jq", "cys"}
        # ★자기잠금 방지(운영계약 §1-3 준용): deny 메시지가 안내하는 해제 경로는 PAUSED
        #   상태에서도 도달 가능해야 한다. 존재하지 않는 스크립트 대신 실재 해제 명령
        #   (`cys resume`·`cys pause`·`cys gate-check`)만 통제 명령으로 인정한다.
        is_control = bool(re.match(r"\s*cys\s+(resume|pause|gate-check)\b", nl))
        has_redirect = (">" in ntok) or (">>" in ntok) or any(w.startswith(">") for w in ntok)
        if not is_control and (has_redirect or first not in readonly):
            out_deny("AUTOPILOT_PAUSED: 비읽기 Bash 차단(%s). 해제는 오너 명시 지시로만 — "
                     "①`cys resume` ②AUTOPILOT_PAUSED 파일 2곳 제거"
                     "($PACK/AUTOPILOT_PAUSED · <프로젝트루트>/_round/AUTOPILOT_PAUSED)"
                     % (first or "?"))

if tool == "Bash" and command:
    if ACTIVE:
        r = strict_deny(command)
        if r: out_deny("[STRICT] " + r)
    else:
        r = script_deny(command, _ledger_cwd)
        if r: out_deny(r)
        r = loose_deny(norm_loose(command), norm_loose_slash(command))
        if r:
            # P1-2 HMAC 서명 우회: master가 서명한 명령 접두는 LOOSE deny를 우회한다.
            # cys approval check exit 0 = 서명됨 → 허용 / 미서명·cysd미가용 = fail-closed(deny 유지).
            # ★F3-R01: 이 확인도 **같은 합산 예산** 안에서 한다(종전 timeout 3s 가 원장조회 5s 뒤에
            #   직렬로 붙어 8.08s 스톨을 만들었다). 예산이 남지 않으면 확인을 **건너뛰고 즉시 DENY** —
            #   원장 조회가 이미 실패한 상황이라 결론은 어차피 DENY 로 동일하다(보고서 완화책 ②).
            # ★F3-R05: 이 경로도 cys connect → 자동기동 표면이므로 _cys_exec 의 소켓 실재 선확인·
            #   CYS_NO_AUTOSTART 를 그대로 탄다(가드는 관측만 한다).
            try:
                _cwd = os.getcwd()
            except Exception:
                _cwd = "."
            _ap = _cys_exec(["approval", "check", "--command", command, "--cwd", _cwd], soft=True)
            if _ap is not None and _ap[0] == 0:
                sys.exit(0)  # 서명됨 → LOOSE deny 우회 허용
            out_deny("[LOOSE] " + r)

if tool in WRITE_TOOLS and _nb and protected(_nb):
    file_path = _nb
if tool in WRITE_TOOLS and file_path:
    if protected(file_path):
        # ★오너 인가 루트(제품 기본 절차): 오너 직접명령('헌법에 넣어라'·'절대규칙에 기록')→
        #   master가 CONSTITUTION_EDIT_AUTHORIZED 토큰(스코프=헌법 basename 또는 '*') 생성→해당 파일 헌법편집 인가.
        #   ★autopilot(ACTIVE) 중엔 CONST_AUTH=0 강제(bash)=자율주행 자기인가·실수 차단 · TTL30분 · master 편집 직후 토큰 제거(단일배치).
        _scope_toks = (CONST_SCOPE.splitlines()[0].lower().split() if CONST_SCOPE.strip() else [])  # ★스코프=첫 줄 토큰만(주석의 * 오인 차단)·정확매칭
        if CONST_AUTH and (("*" in _scope_toks) or (basename(file_path).lower() in _scope_toks)):
            sys.stderr.write("AUTOPILOT GUARD: 헌법편집 인가됨(오너 직접명령 토큰·%s)\n" % basename(file_path))
        elif owner_token_allows(file_path):
            sys.stderr.write("AUTOPILOT GUARD: 주인 지시 표로 허용됨(cys repair rule-doc-allowed · %s)\n" % basename(file_path))
        else:
            out_deny("헌법파일(%s) %s 차단 — 규칙 문서는 오너 지시로만 고친다(오너 직접명령 인가토큰 CONSTITUTION_EDIT_AUTHORIZED 필요)" % (basename(file_path), tool))
    if ACTIVE and guard_infra(file_path):   # 잔여3: STRICT trust boundary
        out_deny("[STRICT] guard 인프라(%s) %s 차단(자기보호 trust boundary)" % (basename(file_path), tool))

sys.exit(0)
PY

# ===== 실행 =====
# ★RULINGS HP1 (T4e): 수리 장부의 자리 = 데몬이 쓰는 자리 `<팩의 부모>/local/repairs`. 이 훅 파일 자신의 자리에서 구한다
#   (실제 경로 ROUND_DIR 와 이 훅이 불린 논리 경로 둘 다) — 훅의 환경 변수(CYS_LOCAL_DIR · CYS_PACK_DIR · HOME)는 읽지 않는다.
GUARD_LEDGER_ROOTS="$(dirname "$ROUND_DIR")/local/repairs"
_GL_PACK="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." >/dev/null 2>&1 && pwd -L)"
[ -n "$_GL_PACK" ] && GUARD_LEDGER_ROOTS="$GUARD_LEDGER_ROOTS
$(dirname "$_GL_PACK")/local/repairs"
GUARD_PAUSED=0; [ -e "$PAUSED_FILE" ] && GUARD_PAUSED=1
GUARD_ACTIVE=0; [ -e "$ACTIVE_FILE" ] && GUARD_ACTIVE=1

# ★오너 직접명령 헌법편집 인가 토큰: 非ACTIVE + 토큰존재(비심링크) + TTL 30분 → CONST_AUTH=1·스코프 전달
GUARD_CONST_AUTH=0; GUARD_CONST_SCOPE=""
CONST_TOKEN="$SCRIPT_DIR/CONSTITUTION_EDIT_AUTHORIZED"
if [ "$GUARD_ACTIVE" != "1" ] && [ -f "$CONST_TOKEN" ] && [ ! -L "$CONST_TOKEN" ]; then
  _cnow=$(date +%s); _cmt=$(stat -f %m "$CONST_TOKEN" 2>/dev/null)
  case "$_cmt" in ""|*[!0-9]*) _cmt=$(stat -c %Y "$CONST_TOKEN" 2>/dev/null) ;; esac
  case "$_cmt" in ""|*[!0-9]*) _cmt=0 ;; esac
  if [ $(( _cnow - _cmt )) -le 1800 ]; then
    GUARD_CONST_AUTH=1; GUARD_CONST_SCOPE="$(cat "$CONST_TOKEN" 2>/dev/null)"
  fi
fi

# ★RULINGS ID2 · IN6 · IT3 (T4e): 수리 장부 규칙은 강등된 백스톱에서도 순수 셸로 지킨다(규칙 문서처럼). 장부의 자리는 위에서
#   이 훅의 자리로 구한 GUARD_LEDGER_ROOTS 그대로다. 파일 도구의 경로가 장부 아래이고 `R-<n>/staging/` 이 아니면 막고,
#   셸 명령의 글에 장부의 자리가 적혀 있으면(작업 사본만이 아니고) 그 명령은 G0 의 글자만 쓴 읽기 명령 하나일 때만 통과한다(IT3).
#   장부의 자리를 가리키지 않는 호출은 결코 막지 않는다(치명 4: 모든 것을 막는 강등된 가드는 모든 좌석을 죽인다).
ledger_rest_is_ledger() {
  # RULINGS IJ3: the shell cannot normalise dot components here — the root's spelling followed by anything that holds a
  #   `..` component IS a ledger place (the working-copy exception does not apply to it)
  local rest="${1#/}" re='^r-[0-9]+/staging(/|$)' dd='(^|/)\.\.(/|$)'
  if [[ $rest =~ $dd ]]; then return 0; fi
  if [[ $rest =~ $re ]]; then return 1; fi
  return 0
}
ledger_backstop_spellings() {
  local r sp home t
  home="$(printf '%s' "${HOME:-}" | tr 'A-Z\\' 'a-z/')"; home="${home%/}"
  while IFS= read -r r; do
    [ -n "$r" ] || continue
    sp="$(printf '%s' "$r" | tr 'A-Z\\' 'a-z/')"; sp="${sp%/}"
    [ -n "$sp" ] || continue
    printf '%s\n' "$sp"
    if [ -n "$home" ]; then
      case "$sp" in "$home"/*) t="${sp#"$home"}"; printf '%s\n' "~$t" "\$home$t" "\${home}$t" ;; esac
    fi
  done <<EOF_LEDGER_ROOTS
$GUARD_LEDGER_ROOTS
EOF_LEDGER_ROOTS
}
ledger_backstop_one_reader() {
  # RULINGS IT3 (= IS4): 0 when the command ($1, as given) is ONE simple command with G0's characters (no `$` but the
  #   exact `$HOME` / `${HOME}`, no back-quote, ( ) { } < ! # back-slash, no control character but a tab — and no new
  #   line), whose first word is a reader other than `cd` / `pushd`, and whose only redirections are the whole words
  #   2>/dev/null, >/dev/null, 2>&1; any other word holding ; | & > is refused (a quoted one too — the degraded cost).
  local c="$1" g w readers nl=$'\n' re_home='^(.*)\$HOME($|[^A-Za-z0-9_].*)$'
  local -a words=()
  case "$c" in *"$nl"*) return 1 ;; esac
  g="${c//'${HOME}'/}"
  while [[ $g =~ $re_home ]]; do g="${BASH_REMATCH[1]}${BASH_REMATCH[2]}"; done
  case "$g" in *'$'*|*'`'*|*'('*|*')'*|*'{'*|*'}'*|*'<'*|*'!'*|*'#'*|*'\'*) return 1 ;; esac
  g="${g//$'\t'/}"
  [[ $g =~ [[:cntrl:]] ]] && return 1
  IFS=$' \t' read -r -a words <<EOF_LEDGER_CMD
$c
EOF_LEDGER_CMD
  [ "${#words[@]}" -gt 0 ] || return 1
  # RULINGS IU2: the reader names are the judge's own LEDGER_READERS — ONE list, read here from the PYSRC text in pure bash
  #   (no call, no subshell); IT3 leaves `cd` and `pushd` out. A list that cannot be read stays empty, and then every
  #   command that names the ledger is refused.
  local re='LEDGER_READERS = \(([^)]*)\)'
  [[ $PYSRC =~ $re ]] || return 1
  readers="${BASH_REMATCH[1]}"; readers="${readers//\"/}"; readers="${readers//,/ }"; readers=" ${readers//$'\n'/ } "
  case "${words[0]}" in cd|pushd) return 1 ;; esac
  case "$readers" in *" ${words[0]} "*) ;; *) return 1 ;; esac
  for w in "${words[@]:1}"; do
    case "$w" in
      '2>/dev/null'|'>/dev/null'|'2>&1') ;;
      *[\;\|\&\>]*) return 1 ;;
    esac
  done
  return 0
}
ledger_backstop() {
  # RULINGS IJ4 / IN6: the degraded backstop protects the ledger exactly as far as it protects the rule documents — with
  #   jq: a WRITING tool's path (a Read is never refused) and, AFTER the early return for a command that does not name the
  #   ledger, the one-simple-reader form (IN6 / IT3); without jq use the raw protected-name check below.
  local tool="$1" fp="$2" nb="$3" cmd="$4" sps sp p lp s c seg named="" first
  [ -n "$GUARD_LEDGER_ROOTS" ] || return 0
  sps="$(ledger_backstop_spellings)"
  first="$(printf '%s\n' "$GUARD_LEDGER_ROOTS" | sed -n '1p')"
  local msg="백스톱: 수리 장부(${first})는 데몬이 \`cys repair …\` 동사로만 쓴다 — 좌석의 파일 도구는 장부를 쓰지 못하고, 판정기가 없는 지금 장부의 자리를 적은 셸 명령은 읽기 명령 하나(cd · pushd 아님 · 리다이렉트는 2>/dev/null · >/dev/null · 2>&1 만 · \$ 는 \$HOME 만)일 때만 통과한다(좌석이 쓰는 자리는 수리의 작업 사본 \`R-<번호>/staging/\` 하나)."
  case "$tool" in
    Write|Edit|MultiEdit|NotebookEdit)
      for p in "$fp" "$nb"; do
        [ -n "$p" ] || continue
        lp="$(printf '%s' "$p" | tr 'A-Z\\' 'a-z/')"
        while IFS= read -r sp; do
          [ -n "$sp" ] || continue
          case "$lp" in "$sp"|"$sp"/*) ledger_rest_is_ledger "${lp#"$sp"}" && emit_deny "$msg" ;; esac
        done <<EOF_LEDGER_SPS
$sps
EOF_LEDGER_SPS
      done ;;
  esac
  [ "$tool" = "Bash" ] && [ -n "$cmd" ] || return 0
  local lc; lc="$(printf '%s' "$cmd" | tr 'A-Z\\' 'a-z/')"
  while IFS= read -r sp; do
    [ -n "$sp" ] || continue
    s="$lc"
    while [[ "$s" == *"$sp"* ]]; do
      s="${s#*"$sp"}"
      c="${s:0:1}"
      case "$c" in
        ""|/|" "|$'\t'|$'\n'|'"'|"'"|';'|'&'|'|'|'<'|'>'|'('|')')
          seg="${s%%[[:space:]]*}"; seg="${seg%%[\"\';\&\|\<\>\(\)]*}"
          if ledger_rest_is_ledger "$seg"; then named=1; break 2; fi ;;
      esac
    done
  done <<EOF_LEDGER_SPS
$sps
EOF_LEDGER_SPS
  [ -n "$named" ] || return 0
  ledger_backstop_one_reader "$cmd" || emit_deny "$msg"
  return 0
}

# Use the same rule on the spelling and every link destination. Never evaluate
# a command or a path from the request. A loop or unreadable link is not safe.
absolute_rule_target() {
  local p="${1//\\//}" dir next name depth=0
  [ -n "$p" ] || return 1
  case "$p" in /*|?:/*) ;; *) p="${2:-$PWD}/$p" ;; esac
  while :; do
    name="$(printf '%s' "${p##*/}" | LC_ALL=C tr 'A-Z' 'a-z')"
    [[ "$name" =~ $GUARD_ABSOLUTE_RULE_NAME ]] && return 0
    [ -L "$p" ] || return 1
    depth=$((depth + 1))
    [ "$depth" -le 40 ] || return 0
    next="$(readlink "$p")" || return 0
    dir="${p%/*}"
    case "$next" in /*|?:/*) p=$next ;; *) p="$dir/$next" ;; esac
  done
}

# A hard link has a different name and no readlink target. Compare identities
# against the actual pack files, including the shared pack from a department.
absolute_alias() {
  local p="$1" cwd="$2" root doc name
  [ -n "$p" ] || return 1
  case "$p" in /*|?:/*) ;; *) p="${cwd:-$PWD}/$p" ;; esac
  [ -f "$p" ] || return 1
  for root in "$ROUND_DIR" "${ROUND_DIR%/*}/pack"; do
    for doc in "$root"/directives/[Aa][Bb][Ss][Oo][Ll][Uu][Tt][Ee]_[Rr][Uu][Ll][Ee][Ss]*.[Mm][Dd]; do
      [ -f "$doc" ] && [ "$p" -ef "$doc" ] || continue
      name="$(printf '%s' "${p##*/}" | LC_ALL=C tr 'A-Z' 'a-z')"
      [[ "$name" =~ $GUARD_ABSOLUTE_RULE_NAME ]] || return 0
    done
  done
  return 1
}

absolute_shell_targets() {
  local cmd="$1" cwd="$2" mode="$3" token line
  local -a words
  if [[ "$cmd" == *'>'* || "$cmd" =~ (^|[[:space:];|])(tee|cp|mv|dd|install|ln|truncate|patch|sed)([[:space:]]|$) ]]; then
    line="${cmd//>/ }"
    line="${line//\"/}"
    line="${line//\'/}"
    line="${line//$'\n'/ }"
    read -r -a words <<< "$line"
    for token in "${words[@]}"; do
      absolute_alias "$token" "$cwd" && emit_deny "Protected rule file"
      if [ "$mode" = backstop ]; then
        absolute_rule_target "$token" "$cwd" && emit_deny "Protected rule file"
      fi
    done
  fi
}

# Without either JSON reader, never infer consent. Only protected names are
# blocked. An opaque hard-link name cannot be identified from raw text alone.
guard_raw_names() {
  local slash=/ raw="$INPUT" low hex ch key reader token
  local escape='\\u00([0-7][0-9a-fA-F])'
  # Decode only the fixed-width ASCII escapes used to spell protected paths.
  # No payload bytes are evaluated as shell syntax.
  while [[ "$raw" =~ $escape ]]; do
    key="${BASH_REMATCH[0]}"; hex="${BASH_REMATCH[1]}"
    printf -v ch '%b' "\\x$hex"
    raw="${raw//"$key"/$ch}"
  done
  shopt -s nocasematch
  low="${raw//\\//}"
  while [[ "$low" == *'//'* ]]; do low="${low//\/\//$slash}"; done
  while [[ "$low" == *'/./'* ]]; do low="${low//\/\.\//$slash}"; done
  local write='"tool_name"[[:space:]]*:[[:space:]]*"(write|edit|multiedit|notebookedit)"'
  local readonly='"tool_name"[[:space:]]*:[[:space:]]*"read"'
  local bash='"tool_name"[[:space:]]*:[[:space:]]*"bash"'
  if ! [[ "$low" =~ $write ]]; then
    if [[ "$low" =~ $bash ]]; then
      reader='"command"[[:space:]]*:[[:space:]]*"([^"\\]*)"[[:space:]]*[,}]'
      if [[ "$raw" =~ $reader ]]; then
        token="${BASH_REMATCH[1]}"
        ledger_backstop_one_reader "$token" && return 0
      fi
    elif [[ "$low" =~ $readonly ]]; then
      return 0
    fi
  fi
  local names='(soul[.]md|claude[.]md|_directive[.]md|absolute_rules|vibecoding_constitution[.]md|vibecoding_enforcement[.]md|route_contract[.]md|constitution_edit_authorized|owner-tokens/)'
  if [[ "$low" =~ $names ]]; then emit_deny "Protected rules or approval records require verification"; fi
  if [[ "$low" == *local/repairs/* ]]; then
    # Only a write wholly inside one staging directory is exempt.
    local clean="$low" stage='local/repairs/r-[0-9]+/staging/'
    while [[ "$clean" =~ $stage ]]; do
      key="${BASH_REMATCH[0]}"
      clean="${clean//"$key"/staging/}"
    done
    if [[ "$clean" == *local/repairs/* || "$clean" == *staging/*'/../'* || "$clean" == *'staging/..'* ]]; then
      emit_deny "Protected rules or approval records require verification"
    fi
  fi
}

run_loose_backstop() {
  printf '%s\n' "AUTOPILOT GUARD: python3 미가용 → bash 백스톱(LOOSE degraded) 모드" >&2
  if ! command -v jq >/dev/null 2>&1; then
    guard_raw_names
    exit 0
  fi
  local cmd fp low tool nb
  cmd="$(printf '%s' "$INPUT" | jq -r '.tool_input.command // ""' 2>/dev/null)"
  fp="$(printf '%s' "$INPUT" | jq -r '.tool_input.file_path // ""' 2>/dev/null)"
  tool="$(printf '%s' "$INPUT" | jq -r '.tool_name // ""' 2>/dev/null)"
  nb="$(printf '%s' "$INPUT" | jq -r '.tool_input.notebook_path // ""' 2>/dev/null)"
  ledger_backstop "$tool" "$fp" "$nb" "$cmd"
  local cwd token
  cwd="$(printf '%s' "$INPUT" | jq -r '.cwd // ""' 2>/dev/null)"
  case "$tool" in
    Write|Edit|MultiEdit|NotebookEdit)
      for token in "$fp" "$nb"; do
        { absolute_rule_target "$token" "$cwd" || absolute_alias "$token" "$cwd"; } && emit_deny "Protected rule file"
      done ;;
    Bash) absolute_shell_targets "$cmd" "$cwd" backstop ;;
  esac
  low="$(printf '%s' "$cmd" | tr 'A-Z' 'a-z' | tr -s ' \t' ' ')"
  case "$low" in
    *"git push"*|*"git remote set-url"*|*"git remote remove"*|*"gh release create"*|*"gh pr create"*|*"scp "*)
      emit_deny "백스톱: 비가역 명령. 오너 승인 필요" ;;
  esac
  if printf '%s' "$low" | grep -Eq '(^| )rm +-[a-z]*[rf]|(^| )(rmdir|chmod|chown|truncate) '; then
    case "$low" in *"_round/autopilot/"*) : ;; *) emit_deny "백스톱: 파괴적 파일연산. 오너 승인 필요" ;; esac
  fi
  case "$(basename "$fp" 2>/dev/null | tr 'A-Z' 'a-z')" in
    soul.md|claude.md|*_directive.md) emit_deny "백스톱: 헌법파일 쓰기 차단 — 규칙 문서는 오너 지시로만 고친다" ;;
  esac
  exit 0
}

if [ -z "$PYBIN" ]; then
  # 잔여5: STRICT(자율주행) 중 parser 부재 → deny-by-default (LOOSE degraded 금지)
  [ "$GUARD_ACTIVE" = "1" ] && emit_deny "[STRICT] python3 미가용 — parser 부재 fail-closed deny(자율주행)"
  run_loose_backstop
fi

# ★H-WIN-1(2026-08-10 Windows 실기 run 31400677188): PYSRC(≈42k자)를 `-c` argv 로 넘기면
#   Windows CreateProcess 명령행 상한(32,767자)에 걸려 **파서 스폰 자체가 실패**한다(E2BIG) —
#   모든 판정이 bash 백스톱으로 강등돼, Write 차단은 우연히(cygwin basename 이 백슬래시를
#   성분으로 취급) 살아남지만 LOOSE 의 writers(tee 등) 헌법파일 차단이 무음 통과했다.
#   → 소스를 mktemp 파일로 내리고 파일 경로(cys_native_path 변환)로 실행한다. mktemp/쓰기
#   불가 환경만 종전 argv 경로로 폴백한다(POSIX 는 argv 상한이 커서 종전 경로도 안전).
# ★RULINGS ES1(0.15.0 · T5c — DY1 을 보호장치 G 의 판정기에): 판정기 인터프리터는 **격리된 채로 시작한다** —
#   `-I`(PYTHON* 변수 전부 무시 · 사용자 site 없음 · 스크립트 폴더(= 소스를 쓴 TMPDIR)도 작업 폴더도 경로에
#   없음) · `-S`(site 없음: .pth · sitecustomize · usercustomize 없음) · `-B`(바이트코드 없음) · `-X utf8`
#   (좌석의 PYTHONUTF8=1 이 주던 UTF-8 모드를 명시로). 종전엔 파일 경로 실행이 TMPDIR 을, `-c` 가 작업 폴더를
#   import 경로 맨 앞에 두었다 — 좌석이 쓸 수 있는 곳의 `json.py` 하나로 G 가 꺼졌다. 판정기는 표준
#   라이브러리만 import 하고 PYTHON* 변수에 기대지 않는다. 고장 방식(RULINGS FO2): 플래그를 더하는 것 말고는
#   바꾸지 않는다 — 네 플래그는 이 판정기가 돌 수 있는 모든 Python 3 가 받고(`-I` 는 3.4+), 시작하지 못하는
#   인터프리터는 종전처럼 아래 '파서 크래시' 갈래(STRICT deny · LOOSE 백스톱)로 간다.
# The parser already has the decoded paths. Supply the same protected files
# for identity comparison if jq cannot pre-check aliases.
GUARD_RULE_LINKS=""
if ! command -v jq >/dev/null 2>&1; then
  for _aroot in "$ROUND_DIR" "${ROUND_DIR%/*}/pack"; do
    for _adoc in "$_aroot"/directives/[Aa][Bb][Ss][Oo][Ll][Uu][Tt][Ee]_[Rr][Uu][Ll][Ee][Ss]*.[Mm][Dd]; do
      [ ! -f "$_adoc" ] || GUARD_RULE_LINKS+="$_adoc"$'\n'
    done
  done
fi
export GUARD_RULE_LINKS
# Only named writes need a hard-link check. Read tools keep their existing route.
if [[ "$INPUT" == *file_path* || "$INPUT" == *notebook_path* || "$INPUT" == *command* ]] && command -v jq >/dev/null 2>&1; then
  case "$(printf '%s' "$INPUT" | jq -r '.tool_name // ""')" in
    Bash)
      _acmd="$(printf '%s' "$INPUT" | jq -r '.tool_input.command // ""')"
      _acwd="$(printf '%s' "$INPUT" | jq -r '.cwd // ""')"
      absolute_shell_targets "$_acmd" "$_acwd" parser ;;
    Write|Edit|MultiEdit|NotebookEdit)
      _acwd="$(printf '%s' "$INPUT" | jq -r '.cwd // ""')"
      for _akey in file_path notebook_path; do
        _apath="$(printf '%s' "$INPUT" | jq -r --arg k "$_akey" '.tool_input[$k] // ""')"
        absolute_alias "$_apath" "$_acwd" && emit_deny "Protected rule file"
      done ;;
  esac
fi
GUARD_PYFILE="$(mktemp "${TMPDIR:-/tmp}/.guard_pysrc.XXXXXX" 2>/dev/null || printf '%s' '')"
if [ -n "$GUARD_PYFILE" ] && printf '%s' "$PYSRC" > "$GUARD_PYFILE" 2>/dev/null; then
  PYOUT="$(printf '%s' "$INPUT" | GUARD_PAUSED="$GUARD_PAUSED" GUARD_ACTIVE="$GUARD_ACTIVE" GUARD_CONST_AUTH="$GUARD_CONST_AUTH" GUARD_CONST_SCOPE="$GUARD_CONST_SCOPE" GUARD_PREFLIGHT="$PREFLIGHT" GUARD_LEDGER_ROOTS="$GUARD_LEDGER_ROOTS" "$PYBIN" -I -S -B -X utf8 "$(cys_native_path "$GUARD_PYFILE")" 2>/tmp/.guard_py_err.$$)"
  RC=$?
  rm -f "$GUARD_PYFILE" 2>/dev/null
else
  [ -n "$GUARD_PYFILE" ] && rm -f "$GUARD_PYFILE" 2>/dev/null
  PYOUT="$(printf '%s' "$INPUT" | GUARD_PAUSED="$GUARD_PAUSED" GUARD_ACTIVE="$GUARD_ACTIVE" GUARD_CONST_AUTH="$GUARD_CONST_AUTH" GUARD_CONST_SCOPE="$GUARD_CONST_SCOPE" GUARD_PREFLIGHT="$PREFLIGHT" GUARD_LEDGER_ROOTS="$GUARD_LEDGER_ROOTS" "$PYBIN" -I -S -B -X utf8 -c "$PYSRC" 2>/tmp/.guard_py_err.$$)"
  RC=$?
fi
# RULINGS FV1 / FZ1 (T4c): with GUARD_TEST_REPORT_LIMITS=1 forward the parser's ONE limits line from the existing
# capture of its error stream (the file above, removed right below) to the hook's error stream; its other stderr stays
# discarded; without the variable nothing here runs.
if [ "${GUARD_TEST_REPORT_LIMITS:-}" = "1" ] && [ -f /tmp/.guard_py_err.$$ ]; then
  while IFS= read -r _gl || [ -n "$_gl" ]; do
    case "$_gl" in "GUARD-LIMITS "*) printf '%s\n' "$_gl" >&2; break;; esac
  done < /tmp/.guard_py_err.$$
fi
rm -f /tmp/.guard_py_err.$$ 2>/dev/null
if [ "$RC" -eq 0 ]; then
  exit 0
elif [ "$RC" -eq 2 ]; then
  reason="${PYOUT#DENY$'\t'}"; [ "$reason" = "$PYOUT" ] && reason="$PYOUT"
  emit_deny "$reason"
else
  # 잔여5: STRICT 중 parser 크래시 → deny. LOOSE 만 백스톱 강등.
  [ "$GUARD_ACTIVE" = "1" ] && emit_deny "[STRICT] parser 크래시(rc=$RC) — fail-closed deny(자율주행)"
  run_loose_backstop
fi
