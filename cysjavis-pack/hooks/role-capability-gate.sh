#!/usr/bin/env bash
# PreToolUse hook (matcher 없음 = 전 도구): 역할-기반 능력 가드 (T4-4/T6-P3 · 0.14.31 WP-3 A).
#
# 두 역할군을 집행한다.
#   (a) reviewer-*/planner — 에이전트-내부 변형 도구(Edit/Write/NotebookEdit, write-shell Bash)를
#       **툴 실행 전** deny(producer≠evaluator: 리뷰어 산출물 자기수정 reward-hack 차단).
#   (b) cso*(0.14.31 신설) — CSO 본연(좌석 건강·자원 게이트·컨텍스트 사이클) 밖의 도구·명령을 deny.
#       정본은 `directives/CSO_DIRECTIVE.md` §1-1 이고 이 훅은 그 조항의 **집행부**다.
#   master/worker 는 통과(full-trust) — 연결 도구(`mcp__*`)만 예외다: 모든 역할이 `cys connector gate` 에 묻는다
#       (0.15.6 · CEO A5963 · 표는 Rust 한 곳 src/connector_gate.rs · 답이 없으면 거부).
#
# ★두 hook 클래스 (cys-hook.sh:6 불변 narrowing — 위반이 아니라 정밀화):
#   (a) OBSERVABILITY hook (cys-hook.sh) = **절대 차단 금지·항상 exit 0** — 텔레메트리가
#       에이전트를 깨뜨려선 안 된다(관측은 무해 통과가 불변).
#   (b) GATE hook (appbuild-gate.sh, role-capability-gate.sh) = **설계상 deny 가능**(deny-by-default
#       act tier) — 이 클래스는 차단이 목적이다. cys-hook.sh:6의 "막지 않는다"는 (a) 관측 전용
#       안전규칙이지 전면 금지가 아니다. role-capability-gate는 appbuild-gate에 이은 GATE의 2번째 사례다.
#
# ★차단 메커니즘: deny path는 modern Claude Code permission-decision JSON을
#   stdout({"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny",...}})으로
#   내고 exit 0 한다(printf 고정 형태 — emit 경로에 jq/python 의존 없음). `exit 2`는 reviewer/planner
#   인데 role 조회가 물리적으로 불가능할 때(python3 부재 등)의 hard fail-closed fallback으로만 남긴다.
#   허용·무역할·읽기 경로는 stdout 무출력 + exit 0(defer).
#
# ★CSO 는 python 부재에서 **fail-open**이다(reviewer 와 비대칭 — 의도적 · 0.14.31):
#   이 훅은 matcher 없이 **전 도구**에 붙는다. 인터프리터가 없다고 CSO 의 모든 도구 호출을
#   exit 2 로 막으면 그 좌석은 아무것도 못 하는 벽돌이 된다 — 그것은 봉인표 ②(무clear)·③(자가치유
#   전멸)의 실현이고, "막는 쪽으로만 틀린다"(오탐의 귀결은 보류·안내이지 좌석 사망이 아니다)의 위반이다.
#   python 부재는 **게이트 등록 이전 상태와 같음**(= 규율만 남음)이므로 강등이지 후퇴가 아니다.
#   stderr 1줄로 loud 하게 알린다. reviewer/planner 의 종전 fail-closed(exit 2)는 **그대로** 둔다.
#
# ★훅 실패의 하네스 의미(정직): PreToolUse 는 exit 0=진행 · exit 2=차단 · 그 밖=비차단 오류다.
#   즉 이 훅의 버그·예외·타임아웃은 **도구를 통과시킨다**(게이트가 조용히 꺼진다). 그래서 이 훅은
#   좌석을 죽이지 않지만, 그 대가로 "훅이 있으니 막힐 것"을 전제하면 안 된다 — 규율이 먼저다(§1-1).
#
# 신원 = cysd 권위: 자기 surface 역할은 `cys surface-role`(CYS_SURFACE_ID→데몬 roles 맵)로 읽는다.
#   self-declared가 아니라 claim_role/launch-agent가 신원검증 후 등록한 값. CYS_SURFACE_ID는
#   데몬이 PTY에 주입·상속하므로 에이전트가 임의 위조 불가(커널 peer-pid 신원의 파생).
#   `CYS_ROLE` env 는 **폴백 전용**이다(승계 후 stale — plan §8). 데몬 조회가 먼저다.
#
# ★캐시의 권위 경계(0.14.31 R1 재설계 — 리뷰어 3인의 **상충하는** 지적을 한 규칙으로 닫는다):
#   ⓐ**게이트 대상 캐시는 절대 fast-path 가 아니다.** 같은 surface 가 reviewer→CSO 로 승계되면
#     신선한 reviewer 캐시가 CSO 에게 reviewer 정책을 입힌다(두 정책은 포함 관계가 아니다 —
#     reviewer 는 CronCreate 를 막지 않는다). 그래서 캐시가 cso*/reviewer*/planner 면 **매번**
#     데몬에 묻는다. 그 비용은 게이트 대상 2~3좌석만 낸다.
#   ⓑ**비대상 캐시는 fast-path 다**(master/worker/무역할). 훅이 matcher 없이 전 도구에 붙으므로
#     이 좌석들까지 매 호출 RPC 를 내면 도구 호출마다 92~107ms(실측)·데몬 무응답이면 2s 가
#     전 pane 에 걸린다 — 그것이 봉인표 ④에 가까운 것이지 캐시가 아니다.
#   ⓒ**env 힌트가 게이트 대상이면 fast-path 를 끈다.** 캐시에 `master` 를 심어 CSO 좌석의 게이트를
#     여는 경로(캐시 오염)를 닫는다. env 는 stale 일 수 있지만 이 쓰임은 '조회를 강제한다' 뿐이다.
#   ⓓ**권위 있는 '역할 없음'도 캐시한다**(`-`). 그러지 않으면 무역할 pane 이 매 호출 RPC 를 낸다.
#   ⓔ**TTL 15s**(종전 60s). 승계는 로컬에서 감지할 수 없으므로 TTL 만큼의 정책 공백은 **명시적으로
#     수용**한다 — 60s 는 그 공백이 너무 길고, 0s 는 ⓑ를 지운다.
#   캐시 키 = surface + 소켓 + `<state>/boot-epoch`(데몬이 부트마다 bump) · 파일은 0600 ·
#   심링크가 아니고 소유자가 자신인 정규 파일일 때만 읽는다(못 재면 신뢰하지 않고 조회한다).
#
# Threat model (defensive-security-gate 9원칙): 비-악의 협력 에이전트의 *오작동* + reviewer의
#   직접 변형 시도 차단. 근본한계(명문화·은폐 금지): ① 인터프리터 우회(**셸 실행기의 `-c`·`eval`
#   인자는 0.14.31 I1·수렴 R2 에서 재귀 판정한다** — `sh -c`·`bash -o pipefail -c`·`bash -c --`·
#   래퍼(`env --unset X sh -c`·`nice`·`timeout`) 전부. 남는 것은 `python3 -c`·`perl -e`·`awk`·
#   `node` 같은 **다른 언어 인터프리터**, 외부 스크립트 파일, 변수로 만든 실행기, stdin 스크립트,
#   로그인 셸 시작 파일이다)·git alias·셸 변수 확장은 Bash 토큰화 검사가 못 잡는다
#   (block-dangerous-git와 동일 한계) →
#   reviewer 는 write-shell의 *대표* 위험 동사만 deny 하고, **CSO 는 반대로 allowlist**(허용 접두
#   밖은 전부 deny)라서 이 한계가 좁다. 단 CSO 경로도 명령치환(`$(…)`·백틱)·프로세스 치환은
#   토큰화로 안을 볼 수 없으므로 **문자 발견 즉시 deny** 한다(해석 불가 = 거부 방향).
#   ② cysd 인증(peer-pid)이 붕괴하면 role 조회가 오염될 수 있다(ADR: 소켓 동등노드 모델의 신뢰 뿌리).
#   ③ (수렴 R2 · 명문화) reviewer 경로의 **선행 환경 할당**은 `BUILDER_ENV_WRITE` 이름 축만
#     막는다 — `PATH=`·`PAGER=`·`EDITOR=`·`PYTHONPATH=` 등 읽기 작업에서도 흔한 이름은 열려
#     있고, 그것들도 '무엇이 실행되는가' 를 바꿀 수 있다. 넓히면 정상 조회의 오탐 대가가 커서
#     따로 재야 한다(계획 §3-3: 오탐의 귀결이 '리뷰어가 읽지 못한다' 여서는 안 된다).
#     `$(echo rm)` 는 위 ① 인터프리터 우회와 같은 층이다(`eval rm`·`/bin/sh -c 'rm …'` 는
#     지금은 재귀 판정 대상이라 이 예시에서 뺀다 — 문면이 실제보다 무력하게 읽히지 않게).
#   kill-switch = 사람의 세션 리뷰.
#
# Design:
# - fail-CLOSED(reviewer/planner): python3 부재·JSON 파싱 실패·셸 파싱 불가·해석 불가 토큰 → BLOCK.
#   (단 role 조회 실패=역할 미상은 deny-by-default가 아니라 *통과* — 무역할 pane은 사람/일반
#    셸이라 일상 작업을 막지 않는다. reviewer-*/planner/cso*로 *확인된* surface만 차단한다.)
# - 비변형 도구(Read/Grep/Glob 등)도 이제 matcher 없이 도달한다 — CSO 도구 이름 deny 목록과
#   `tool_calls` 예산이 전 도구를 봐야 하기 때문이다. 목록 밖 도구는 통과한다.
# - reviewer의 tmp/로그 write는 과도차단 방지를 위해 허용(검증 대상 경로 한정 — propmap T6-P3 §5).
# - 검증: 내장 배터리 --self-test.

# ── 공용 프리루드(CS-4①) — loud-skip: 소실 시 조용히 꺼지지 않고 stderr 1줄 후 강등 ──
. "$(dirname "$0")/_lib.sh" 2>/dev/null \
  || . "${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh" 2>/dev/null \
  || { echo "[cys-hook] _lib.sh 소실 — 훅 강등(role-capability-gate)" >&2; exit 0; }
command -v cys_lane_redirect >/dev/null 2>&1 && cys_lane_redirect "$@"

# ── 역할 해소(데몬 권위 우선 · TTL 15s 캐시) ─────────────────────────────────────
# ★캐시 **신원·레코드 문법·디렉터리**는 `_lib.sh` 공용층과 같은 것을 쓴다(0.14.31 성찰 G1·G7·G14).
#   종전 자체 구현은 세 곳에서 공용층과 갈렸고, 그 셋이 각각 실패였다:
#     ⓐ `capgate_slug` 는 손실 치환이라 `/tmp/a/b.sock` 과 `/tmp/a_b.sock` 이 같은 이름을 냈는데
#        레코드가 `<ts> <역할>` 2필드라 **종단점 신원이 실려 있지 않았다** — 같은 uid·같은
#        TMPDIR·같은 surface 번호의 두 데몬 좌석이 한 캐시 파일을 공유해, 앞 좌석의 `worker`
#        레코드가 뒤 좌석(reviewer)의 fast-path 가 됐다(리뷰어가 데몬에 묻지도 않고 자기 산출물을
#        고친다 = producer≠evaluator 의 기계 집행이 통째로 사라진다 · 로그에도 흔적이 없다).
#     ⓑ 캐시가 TMPDIR **루트**라 이름이 완전히 예측 가능했다(공용층이 0700 전용 디렉터리로 옮긴
#        이유가 게이트에서만 되돌아와 있었다).
#     ⓒ 세대 성분을 `dirname "$CYS_SOCKET"/boot-epoch` 에서 **무계·무검증**으로 읽었다 — 유닉스
#        `dirname '\\.\pipe\cys'` 는 `.` 이라 Windows 명명 파이프에서 **cwd** 의 `boot-epoch` 를
#        열었고(cwd 마다 캐시가 갈린다), 저장소에 그 이름의 큰 파일이 있으면 캐시 이름이
#        ENAMETOOLONG 이 되며, FIFO 가 있으면 **모든 도구 호출 앞에서** 열기에 매달렸다.
#   공용화하는 것은 신원·문법·디렉터리·유계 판독뿐이다 — **TTL 15s·게이트대상 재조회 정책은
#   capgate 가 계속 소유한다**(공용층은 60s 이고 소비 규칙도 다르다 · 두 해소기 공존은 의도다).
#
# 캐시 레코드 1줄 = `"<ts> <역할|-> <세대> <소켓신원>"`(공용 `cys_role_record` 문법과 동일).
# 소켓 신원은 **원문 그대로** 실려 정확 비교된다 — 슬러그가 충돌해도 남의 레코드를 읽지 않는다.
CAPGATE_CACHE_TTL=15         # 초 · 승계 반영 지연의 상한(명시적 수용 · 노브 없음 §3-4)
CAPGATE_QUERY_BACKOFF=5      # 초 · 조회 실패 후 재조회 유예(폭주 차단 · 노브 없음)

# 캐시 파일 basename 접두 — 파이썬 판정기의 `GATE_STATE_FILE_PREFIX` 와 **같은 문자열**이어야
# 게이트 자기상태 보호(`_is_gate_state_path`)가 이 파일을 덮는다(공용 디렉터리 규칙과 이중).
CAPGATE_CACHE_PREFIX="cys-capgate-role-"

capgate_record_write() {   # $1=경로 $2=ts $3=역할|- · 공용 원자 교체(대상이 디렉터리면 안 쓴다)
  [ -n "${1:-}" ] || return 0
  cys_role_cache_write "$1" "$2 $3 ${CAPGATE_EPOCH:--} ${CAPGATE_SOCKID:-}"
  return 0
}

capgate_gated_role() {   # 게이트 대상 역할인가(캐시 권위 경계 · 파이썬 판정과 같은 접두 규칙)
  case "${1:-}" in
    cso*|reviewer*|planner|planner-*|overseer*|mgrloop-run*) return 0 ;;
  esac
  return 1
}

# BYTES of the hook input, not characters: what one environment string can carry is counted in bytes (Linux) or in
# UTF-16 units (Windows - never more than the bytes).  `local LC_ALL=C` ends with the function (bash 3.2 measured).
capgate_input_bytes() {
  local LC_ALL=C
  _cg_inlen=${#CAPGATE_INPUT}
}

capgate_hold_cso() {   # the CSO's size hold: a deny with its reason and exit 0 (one refused call, never a dead seat)
  echo "role-capability-gate: 임시 파일 생성 불가 + 대용량 입력(30,000바이트 초과) — 판정 불능이라 보류한다" >&2
  printf '%s\n' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"[CSO 능력 게이트] 훅 입력이 너무 커서(>30,000바이트) 임시 파일 없이는 판정할 수 없다 — 판정 불능은 통과가 아니다. 본문을 나눠 저장하거나 TMPDIR 쓰기 권한을 복구하라"}}'
  exit 0
}

capgate_resolve_role() {
  CAPGATE_ROLE_SOURCE="none"
  CYS_SURFACE_ROLE_RESOLVED=""
  CAPGATE_ROLE_ALT=""
  CAPGATE_CACHE=""
  CAPGATE_SOCKID=""
  CAPGATE_EPOCH="-"
  _cg_now="$(date +%s 2>/dev/null || printf '0')"
  case "$_cg_now" in ''|0*|*[!0-9]*) _cg_now=0 ;; esac
  [ "${#_cg_now}" -le 12 ] || _cg_now=0

  # ── 캐시 신원(공용층과 같은 규칙) ──
  #   하나라도 표현 불가면 **디스크 캐시를 끈다**(매번 데몬 조회 · 남의 레코드를 읽는 것보다 낫다).
  #   `id -u` 는 여기서 한 번 — 서브셸 안에서 세우면 나오지 못해 해소마다 포크가 하나 더 든다.
  cys_role_sock_id_init
  CAPGATE_SOCKID="$CYS_ROLE_SOCK_ID"
  CAPGATE_EPOCH="$(cys_role_epoch)"
  [ -n "${CYS_ROLE_UID:-}" ] || CYS_ROLE_UID="$(id -u 2>/dev/null || printf '')"
  _cg_sid="$(cys_role_surface_id)" || _cg_sid=""
  if [ -n "$CAPGATE_SOCKID" ] && [ -n "$_cg_sid" ]; then
    _cg_dir="$(cys_role_cache_dir)" || _cg_dir=""
    if [ -n "$_cg_dir" ]; then
      CAPGATE_CACHE="$_cg_dir/$CAPGATE_CACHE_PREFIX$(cys_role_slug "$_cg_sid")-$(cys_role_slug "$CAPGATE_SOCKID")"
    fi
  fi

  # env 힌트(폴백 전용 신원 · plan §8). 여기서의 쓰임은 두 가지뿐이다:
  #   ① 게이트 대상이면 캐시 fast-path 를 끈다(캐시 오염으로 게이트가 열리지 않게)
  #   ② 데몬 조회가 실패했을 때의 후보
  # ★폴백 후보는 `CYS_ROLE` **하나뿐**이다(0.14.31 성찰 G6 · `javis_role.py:636`·`_lib.sh:678`
  #   과 글자 그대로 같게). `CYS_SURFACE_ROLE` 은 이 훅이 해소 결과로 export 하는 **산출물**이지
  #   신원 입력이 아니다 — 폴백 1순위로 두면 `CYS_SURFACE_ROLE=master CYS_ROLE=cso` 한 줄로
  #   `CronCreate`/`Task`/`WebSearch`(§1-1 이 "TTL 승인으로도 열리지 않는다" 고 못박은 절대
  #   deny 집합)가 열린다. 자매 두 층은 그 경로를 **검체로 금지**했는데 게이트만 열려 있었다.
  _cg_env=""
  [ -n "${CYS_ROLE:-}" ] && _cg_env="$CYS_ROLE"
  # ★fast-path 차단(①)은 **막는 축**이라 넓게 본다: 어느 힌트든 게이트 대상이라고 말하면
  #   캐시를 권위로 쓰지 않고 데몬에 묻는다(오탐의 귀결이 '조회 1회'다).
  _cg_env_gated=0
  if capgate_gated_role "$_cg_env" || capgate_gated_role "${CYS_SURFACE_ROLE:-}"; then
    _cg_env_gated=1
  fi

  # 캐시 판독 — 공용 `cys_role_record`(정규 파일·비심링크·4KB 유계 판독·토큰 문법 검사 ·
  # **세대와 소켓 신원 원문 정확 비교**). 못 재면 신뢰하지 않고 조회한다(codex R1).
  _cg_cached=""; _cg_fresh=0; _cg_cached_none=0
  CYS_ROLE_REC_TS=""; CYS_ROLE_REC_VAL=""
  if [ -n "$CAPGATE_CACHE" ] && [ "$_cg_now" -gt 0 ] \
     && cys_role_record "$CAPGATE_CACHE" "$CAPGATE_SOCKID" "$CAPGATE_EPOCH" \
     && [ "$CYS_ROLE_REC_TS" -le "$_cg_now" ] \
     && [ $(( _cg_now - CYS_ROLE_REC_TS )) -lt "$CAPGATE_CACHE_TTL" ]; then
    # 미래 시각(시계 역행)은 위 `-le` 가 이미 거른다 — 그러지 않으면 캐시가 무기한 유효해진다.
    _cg_fresh=1
    if [ "$CYS_ROLE_REC_VAL" = "-" ]; then     # 권위 있는 '역할 없음'
      _cg_cached_none=1
    else
      _cg_cached="$CYS_ROLE_REC_VAL"
    fi
  fi

  # ①비대상 캐시 fast-path — 게이트 대상 캐시도 아니고 env 힌트도 게이트 대상이 아닐 때만.
  #   (무역할 캐시 `-` 도 여기 포함된다 — 무역할 pane 이 매 호출 RPC 를 내지 않게)
  if [ "$_cg_fresh" = "1" ] && [ "$_cg_env_gated" = "0" ] \
     && { [ "$_cg_cached_none" = "1" ] || [ -n "$_cg_cached" ]; } \
     && ! capgate_gated_role "$_cg_cached"; then
    CYS_SURFACE_ROLE_RESOLVED="$_cg_cached"
    if [ "$_cg_cached_none" = "1" ]; then
      # 캐시된 **권위 있는 '역할 없음'** — env 의 옛 값이 살아남지 않게 출처를 남긴다
      # (그러지 않으면 역할이 풀린 뒤에도 env 잔재가 게이트를 계속 건다).
      CAPGATE_ROLE_SOURCE="cache-none"
    else
      CAPGATE_ROLE_SOURCE="cache"
    fi
    return 0
  fi
  # ②데몬 권위 조회(데드라인 2s — `cys_timeout_run` 3단: timeout→gtimeout→CYS_PY 프로세스그룹).
  #   ★조회 실패 백오프(R1): 데몬이 죽거나 응답이 없으면 **모든 좌석이 도구 호출마다** 2s 를
  #     내는 폭풍이 된다(리뷰어 실측 우려 · 봉인표 ④ 방향). 실패를 짧게 기억해 그 창 동안은
  #     곧장 폴백으로 간다 — 폴백의 답은 어차피 그 조회가 줄 답과 같다(정지만 없앤다).
  #   ★백오프 표식도 **같은 신원 규칙**을 쓴다 — 신원 없는 표식이면 남의 종단점 실패가
  #     이 좌석의 조회를 지운다(그 자리가 곧 캐시 충돌과 같은 구멍이다).
  _cg_failmark=""
  [ -n "$CAPGATE_CACHE" ] && _cg_failmark="$CAPGATE_CACHE.fail"
  _cg_skip_query=0
  CYS_ROLE_REC_TS=""; CYS_ROLE_REC_VAL=""
  if [ -n "$_cg_failmark" ] && [ "$_cg_now" -gt 0 ] \
     && cys_role_record "$_cg_failmark" "$CAPGATE_SOCKID" "$CAPGATE_EPOCH" \
     && [ "$CYS_ROLE_REC_TS" -le "$_cg_now" ] \
     && [ $(( _cg_now - CYS_ROLE_REC_TS )) -lt "$CAPGATE_QUERY_BACKOFF" ]; then
    _cg_skip_query=1
  fi
  # ★신원 전제(공용 `cys_resolve_role` 과 같은 규칙): 숫자 surface id 가 없으면 데몬에게 '나'를
  #   물을 수 없다. 그때 Rust 는 rc 0 + 빈 줄을 낼 수 있는데 그것을 '권위 있는 무역할'로 채택하면
  #   **주소가 없다는 사실이 역할이 없다는 판정으로 승격**된다(정상 위임 경로가 죽는다).
  [ -n "$_cg_sid" ] || _cg_skip_query=1
  if [ "$_cg_skip_query" = "0" ] && command -v cys >/dev/null 2>&1; then
    # ★`CYS_NO_AUTOSTART=1`(0.14.31 성찰 G5): 소켓이 없으면 `cys` 는 autostart 경로를 타고
    #   `connect()` 가 형제 `cysd` 를 detached 로 **스폰한 뒤** 폴링한다 — 밖의
    #   `cys_timeout_run 2` 가 2s 에 죽여도 스폰은 이미 일어났다. 이 훅은 matcher 없이 전 도구에
    #   붙고 게이트 대상 좌석은 캐시 fast-path 를 쓰지 않으므로, 데몬이 내려간 상태에서
    #   **좌석당 5초에 한 번 cysd 기동 시도**가 된다(운영자가 의도적으로 내린 데몬이 도구 호출
    #   하나로 되살아난다 · 봉인표 ① 방향). 역할을 묻는 행위가 데몬을 낳아서는 안 된다.
    #   (봉인된 형제 `_lib.sh:768` 과 **글자 그대로 같은 형태** — 함수 앞 `VAR=1 func` 은 셸마다
    #   '호출 후에도 남는가/자식에게 export 되는가'가 갈려서 서브셸 안 명시 export 로 닫는다.)
    _cg_out="$( CYS_NO_AUTOSTART=1; export CYS_NO_AUTOSTART
                cys_timeout_run 2 cys surface-role 2>/dev/null )"; _cg_rc=$?
    _cg_role="$(cys_role_line "$_cg_out")"
    # 표현 불가한 역할(공백 포함·64자 초과·문법 밖)은 **판정 불가**다 — 잘라 쓰면 없는 역할을
    # 지어내는 것이고 레코드 문법도 깨진다(공용층 `cys_resolve_role` 과 같은 규칙).
    if [ "$_cg_rc" -eq 0 ] && [ -n "$_cg_role" ] && ! cys_role_token_ok "$_cg_role"; then
      _cg_rc=1
    fi
    if [ "$_cg_rc" -eq 0 ] && [ -n "$_cg_role" ]; then
      CYS_SURFACE_ROLE_RESOLVED="$_cg_role"; CAPGATE_ROLE_SOURCE="daemon"
      capgate_record_write "$CAPGATE_CACHE" "$_cg_now" "$_cg_role"
      [ -n "$_cg_failmark" ] && { rm -f "$_cg_failmark" 2>/dev/null || :; }
      return 0
    fi
    # ★권위 있는 **역할 없음**(rc 0 · 빈 줄)도 사실이다 — `-` 로 캐시한다(옛 대상 캐시는 덮인다).
    if [ "$_cg_rc" -eq 0 ] && [ -z "$_cg_role" ]; then
      capgate_record_write "$CAPGATE_CACHE" "$_cg_now" "-"
      [ -n "$_cg_failmark" ] && { rm -f "$_cg_failmark" 2>/dev/null || :; }
      CAPGATE_ROLE_SOURCE="daemon-none"
      return 0
    fi
    # 조회 실패 — 백오프 표시(같은 창의 다음 호출은 곧장 폴백으로 간다)
    capgate_record_write "$_cg_failmark" "$_cg_now" "-"
  fi
  # ③조회 실패 — 후보가 **갈리면 둘 다** 적용한다(정책 교집합 · codex R1).
  #   "게이트 대상을 먼저" 는 틀린 규칙이다: reviewer 와 CSO 의 허용 집합은 포함 관계가 아니라
  #   한쪽을 고르는 것만으로 다른 쪽의 금지가 사라진다. 그래서 두 후보를 파이썬 판정기에 함께
  #   넘기고, **하나라도 막으면 막는다**(단 CSO 사이클 필수 도구는 예외 — 봉인표 ②).
  _cg_c1=""
  [ "$_cg_fresh" = "1" ] && [ -n "$_cg_cached" ] && _cg_c1="$_cg_cached"
  if [ -n "$_cg_c1" ] && [ -n "$_cg_env" ] && [ "$_cg_c1" != "$_cg_env" ]; then
    if capgate_gated_role "$_cg_c1" || capgate_gated_role "$_cg_env"; then
      CYS_SURFACE_ROLE_RESOLVED="$_cg_env"; CAPGATE_ROLE_ALT="$_cg_c1"
      CAPGATE_ROLE_SOURCE="ambiguous-env+cache"
      return 0
    fi
  fi
  if [ -n "$_cg_c1" ]; then
    CYS_SURFACE_ROLE_RESOLVED="$_cg_c1"; CAPGATE_ROLE_SOURCE="cache-fallback"
    return 0
  fi
  if [ -n "${CYS_ROLE:-}" ]; then
    CYS_SURFACE_ROLE_RESOLVED="$CYS_ROLE"; CAPGATE_ROLE_SOURCE="env-cys-role"
    return 0
  fi
  return 0
}

if [ "${1:-}" = "--self-test" ]; then
  [ -n "${CYS_PY:-}" ] || { echo "role-capability-gate: python 부재 — self-test 불가" >&2; exit 2; }
  export CAPGATE_SELF_TEST=1
else
  # ★훅 입력은 **파일**로 넘긴다 — 큰 Write 본문을 env 하나에 담으면 argv/env 크기 상한에 걸려
  #   64KB 판정 코드에 **도달하기 전에** 인터프리터 기동이 실패한다(큰 쓰기를 막는 검사가 큰
  #   쓰기 때문에 시작하지 못하는 구조). mktemp 이 없으면 종전 env 경로로 강등한다.
  CAPGATE_TMP_IN="$(mktemp "${TMPDIR:-/tmp}/cys-capgate-in.XXXXXX" 2>/dev/null)" || CAPGATE_TMP_IN=""
  # ★수명 관리(R1 major): 정상 판독 뒤의 unlink 만으로는 **기동 전 취소**(역할 조회 중 SIGINT,
  #   인터프리터 기동 실패)에서 본문 파일이 남는다. trap 으로 어느 출구에서도 지운다.
  [ -n "$CAPGATE_TMP_IN" ] && trap 'rm -f "$CAPGATE_TMP_IN" 2>/dev/null' EXIT INT TERM HUP
  if [ -n "$CAPGATE_TMP_IN" ]; then
    cat > "$CAPGATE_TMP_IN" || { echo "role-capability-gate: cannot read stdin" >&2; exit 0; }
    # ★인계 실패의 **폴백**(R2 major · claude 리뷰어): `cygpath` 가 없거나(Git Bash 최소 설치)
    #   변환이 어긋나 네이티브 python 이 이 파일을 열지 못하면, 종전에는 입력이 빈 문자열로
    #   강등되어 reviewer/planner 가 **매 도구 호출마다** exit 2 로 벽돌이 됐다(§3-3 위반 —
    #   오탐의 귀결이 좌석 사망). 소용량 입력은 env 로도 함께 내보내 그 실패를 흡수한다.
    #   (대용량은 env 상한 때문에 못 싣는다 — 그때는 종전 계약대로 reviewer fail-closed 다:
    #    배관 실패가 **권한 확대**가 되면 producer≠evaluator 의 기계 집행이 사라진다 · codex R2.)
    #   ★순서 주의: 변환·정리보다 **먼저** 뜬다(그 뒤 단계가 파일을 건드릴 수 있다).
    _cg_insz="$(wc -c < "$CAPGATE_TMP_IN" 2>/dev/null | tr -dc '0-9')"
    case "$_cg_insz" in ''|*[!0-9]*) _cg_insz=0 ;; esac
    if [ "$_cg_insz" -gt 0 ] && [ "$_cg_insz" -le 65536 ]; then
      CAPGATE_INPUT="$(cat "$CAPGATE_TMP_IN" 2>/dev/null)" && export CAPGATE_INPUT
    fi
    # ★Git Bash: 네이티브 Python 은 POSIX 경로(`/tmp/...`)를 열지 못한다 — 열지 못하면 입력이
    #   **빈 문자열**로 강등되어(=판정 없음) CSO 는 전 통과, reviewer 는 매 호출 exit 2 가 된다.
    #   `_lib.sh` 가 상태 경로에 쓰는 변환을 입력 파일에도 적용한다(unix 는 무변환 계약).
    CAPGATE_INPUT_FILE="$(cys_native_path "$CAPGATE_TMP_IN")"
    [ -n "$CAPGATE_INPUT_FILE" ] || CAPGATE_INPUT_FILE="$CAPGATE_TMP_IN"
    export CAPGATE_INPUT_FILE
    # ★POSIX 원본 경로도 넘긴다: ⓐ변환된 경로를 못 열 때의 **두 번째 시도** ⓑ정리 대상.
    #   아래 `exec` 는 이 셸을 **치환**하므로 trap 은 그 뒤에 돌지 않는다 — 정리는 판정기가 한다
    #   (종전엔 변환이 어긋나면 판정기가 **엉뚱한 경로**를 지워 본문 파일이 남았다).
    CAPGATE_INPUT_TMP="$CAPGATE_TMP_IN"
    export CAPGATE_INPUT_TMP
  else
    # ★no temp file: the input rides the environment, and one environment string has a platform limit (Linux 131,072
    #   bytes per string; Windows 32,767 characters per variable).  Exported here, before the role lookup, an oversized
    #   input stopped every program of the lookup from starting: the role was lost and the call passed.  So it stays a
    #   variable that is not exported until the size hold below has run (`unset` first: an inherited export would stay).
    unset CAPGATE_INPUT
    CAPGATE_INPUT="$(cat)" || { echo "role-capability-gate: cannot read stdin" >&2; exit 0; }
  fi
  # ★역할 해소는 **인터프리터 판정보다 먼저** 한다 — python 부재 분기가 역할을 알아야
  #   reviewer(fail-closed exit 2)와 CSO(fail-open 강등)를 가를 수 있다.
  # ★`CYS_SURFACE_ROLE` 은 **해소 산출물**이지 입력이 아니다(0.14.31 성찰 G6). 종전에는
  #   `CYS_SURFACE_ROLE` 이 설정돼 있고 `CYS_SURFACE_ID` 가 없으면 해소기를 아예 부르지 않고
  #   그 값을 그대로 판정기에 넘겼다 — 상속된 env 한 줄이 신원이 됐다. 항상 해소하고,
  #   해소가 답을 주지 못하면 **비운다**(무역할 = 통과 · 무역할 pane 은 사람/일반 셸이다).
  capgate_resolve_role
  CYS_SURFACE_ROLE="$CYS_SURFACE_ROLE_RESOLVED"
  export CYS_SURFACE_ROLE
  export CAPGATE_ROLE_SOURCE
  export CAPGATE_ROLE_ALT
  # ★mktemp 실패 + **대용량 입력**: env 로 되돌리면 argv/env 상한에 걸려 판정기가 기동조차
  #   못 한다(큰 쓰기를 막는 검사가 큰 쓰기 때문에 시작하지 못하는 구조 — 종전 결함의 재발).
  #   그 상태는 '판정 불능'이므로 게이트 대상 역할에서는 **보류(deny)** 로 접는다(좌석 사망이
  #   아니라 한 번의 거부 + 사유다). 비대상 역할은 종전대로 통과한다.
  #   The limit is 30,000 BYTES: every shipped and CI platform carries that in one environment string.  Either role
  #   candidate being restricted is enough, because over the limit the judge never sees the input.
  _cg_inlen=0
  [ -n "${CAPGATE_INPUT:-}" ] && capgate_input_bytes
  if [ -z "${CAPGATE_TMP_IN:-}" ] && [ "$_cg_inlen" -gt 30000 ]; then
    case "${CAPGATE_ROLE_ALT:-}" in   # 19b FIX 1 V2: an overseer candidate fails closed whatever the other one is
      overseer*)
        echo "role-capability-gate: 임시 파일 생성 불가 + 대용량 입력(30,000바이트 초과) — 판정 불능(fail-closed · overseer 후보)" >&2
        exit 2 ;;
      mgrloop-run*)   # S1-WIRING-MGRLOOP: the nightly run seat fails closed like the overseer (RULING-S1-MGRLOOP-01 point 1)
        echo "role-capability-gate: no temp file and a big input (over 30,000 bytes) - undecidable (fail-closed, a mgrloop-run candidate)" >&2
        exit 2 ;;
    esac
    case "${CYS_SURFACE_ROLE:-}" in
      reviewer*|planner|planner-*|overseer*|mgrloop-run*)
        echo "role-capability-gate: 임시 파일 생성 불가 + 대용량 입력(30,000바이트 초과) — 판정 불능(fail-closed)" >&2
        exit 2 ;;
      cso*) capgate_hold_cso ;;
    esac
    # the first candidate is unrestricted but the other one is not: held as well
    case "${CAPGATE_ROLE_ALT:-}" in
      reviewer*|planner|planner-*)
        echo "role-capability-gate: 임시 파일 생성 불가 + 대용량 입력(30,000바이트 초과) — 판정 불능(fail-closed · reviewer/planner 후보)" >&2
        exit 2 ;;
      cso*) capgate_hold_cso ;;
    esac
  fi
  # no temp file: only here does the input go into the environment.  A call with a restricted candidate and an oversized
  # input left above; one with none (worker, master, no role) is judged as before.
  [ -n "${CAPGATE_TMP_IN:-}" ] || export CAPGATE_INPUT
  if [ -z "${CYS_PY:-}" ]; then
    [ -n "${CAPGATE_TMP_IN:-}" ] && rm -f "$CAPGATE_TMP_IN" 2>/dev/null
    case "${CAPGATE_ROLE_ALT:-}" in   # 19b FIX 1 V2: an overseer candidate fails closed whatever the other one is
      overseer*)
        echo "role-capability-gate: python missing — failing closed (an overseer candidate)" >&2
        exit 2 ;;
      mgrloop-run*)   # S1-WIRING-MGRLOOP
        echo "role-capability-gate: python missing - failing closed (a mgrloop-run candidate)" >&2
        exit 2 ;;
    esac
    case "${CYS_SURFACE_ROLE:-}" in
      reviewer*|planner|planner-*|overseer*|mgrloop-run*)
        echo "role-capability-gate: python missing — failing closed for reviewer/planner/overseer/mgrloop-run" >&2
        exit 2 ;;
      cso*)
        # ★비대칭(위 머리말 참조): CSO 는 강등(fail-open)이다 — 전 도구 차단은 좌석 사망이다.
        echo "role-capability-gate: python 부재 — CSO 능력 게이트 강등(집행 0 · CSO_DIRECTIVE §1-1 규율만 남는다)" >&2
        exit 0 ;;
      *) exit 0 ;;
    esac
  fi
fi

# ★SAFEIO (integration 0.15.2): the judge loads javis_safe_io from this hook's OWN pack - `<this folder>/../bin`, the
#   folder the prelude above takes `_lib.sh` from first. Set on every path, so an inherited value never names another
#   folder; no fork (`${0%/*}`, not `dirname`): this runs before every tool call of every seat. A bare `$0`: `.`.
case "$0" in */*) CAPGATE_HOOK_DIR="${0%/*}" ;; *) CAPGATE_HOOK_DIR="." ;; esac
export CAPGATE_HOOK_DIR

# ★RULINGS DY1(0.15.0 · T5c — CX1 을 닫는다): 판정기의 인터프리터는 **격리된 채로 시작한다**. 모듈의 출처는
#   허용 목록 하나 — 그 인터프리터 자신의 표준 라이브러리 — 이고, 그것은 시작한 뒤 변수를 고쳐서가 아니라
#   시작하기 **전에** 플래그로 정한다:
#     -I  격리: PYTHON* 변수 전부 무시(PYTHONPATH · PYTHONHOME · PYTHONSTARTUP · PYTHONUSERBASE · PYTHONINSPECT ·
#         PYTHONIOENCODING …) · 사용자 site 없음 · 스크립트 폴더도 작업 폴더도 경로에 없음
#     -S  site 를 import 하지 않는다: .pth · sitecustomize · usercustomize 없음
#     -B  바이트코드를 쓰지 않는다(SEAL-1)
#   격리가 버리는 것 중 판정기에 필요한 것 — UTF-8 모드(한국어 윈도우 cp949 콘솔 즉사 방지 · src/lib.rs W-B2 가
#   좌석에 싣는 PYTHONUTF8=1) — 은 명령줄에서 **명시적으로** 돌려준다: `-X utf8`. 판정기 본문은 표준 라이브러리만
#   import 한다(hashlib json os re shlex subprocess sys tempfile time posixpath shutil). 팩 모듈은 하나뿐이다 —
#   javis_safe_io(SAFEIO 0.15.2): 아래 `_safe_io()` 가 훅 자신의 팩에서 **파일 이름으로** 싣는다(sys.path 불변).
#   ★고장 방식(불변 · RULINGS FO2): 플래그를 더하는 것 말고는 아무것도 바꾸지 않는다 — 네 플래그는 이 판정기가
#   돌 수 있는 모든 Python 3 가 받는다(`-I` 는 3.4+ 가 판정기를 띄운다 · `-X utf8` 의 UTF-8 모드는 3.7+, 3.4–3.6 은 받고 무시). 시작하지 못하는 인터프리터는 종전과 같다: `exec` 가
#   실패하면 셸이 한 줄을 남기고 126/127 로 끝난다(비차단 = 고장 난 게이트의 통과 · 전부 거부 아님).
#   Windows 동봉 embeddable(`python312._pth`)에서의 동작은 미측정(보고서 T5c · TW1).
exec "$CYS_PY" -I -S -B -X utf8 - <<'PYEOF'
import hashlib, json, os, re, shlex, subprocess, sys, tempfile, time

# ── reviewer/planner 정책(종전 · 무변경) ─────────────────────────────────────
# 변형(mutation) 도구 — reviewer/planner에게 deny.
MUTATION_TOOLS = {"Edit", "Write", "NotebookEdit", "MultiEdit"}

# write-shell 대표 위험 동사(근본한계: 인터프리터 우회는 못 잡음 — block-dangerous-git와 동형).
# ★`mkdir` 는 **계속** 여기 있다(0.15.0 T10 · 설계 §4-12 · 시험계획 H-12-N1-01): 판정 파일
#   폴더(`<팩>/round/_reviews/`)가 없을 때의 처리는 리뷰어에게 mkdir 을 허용해서가 아니라
#   **의뢰문 도구가 폴더를 미리 만들어서** 고친다(`javis_orchestra.py review-prompt`). 여기서
#   빼면 리뷰어가 아무 곳에나 디렉터리를 만들 수 있게 된다(쓰기 명령 거부의 약화).
WRITE_SHELL_CMDS = {
    "rm", "mv", "cp", "dd", "tee", "truncate", "install", "chmod", "chown",
    "ln", "mkdir", "rmdir", "touch", "sed",  # sed -i 등
}
# 패키지/빌드 설치자(상태 변형) — 대표만. git은 서브커맨드로 별도 판정(읽기 전용 다수).
#   `uvx` 는 항상 패키지를 내려받아 실행한다(설치 없는 형태가 없다) → 통째로 막는다.
WRITE_SHELL_INSTALLERS = {"pip", "pip3", "make", "apt", "brew", "uvx"}
# ★패키지 관리자·러너는 **하위 명령으로** 가른다(0.14.31 성찰 G13 · cargo/go 와 같은 처리).
#   종전 `WRITE_SHELL_INSTALLERS` 의 `npm` 한 항목은 이 저장소의 실제 JS 툴체인을 빗나갔다
#   (ui/package.json: `bun test`·`bunx tsc`) — `bun add`·`bunx --yes <pkg>`·`uv pip install`·
#   `pipx run` 은 전부 ALLOW(lockfile·캐시 변형 = producer≠evaluator 위반)였고, 정당한 검증
#   `npm run typecheck` 는 DENY 였다. 완화의 뜻은 cargo/go 머리말과 같다 — 여기서 막는 것은
#   **명령 수준의 설치·변형**뿐이고 `npm run <script>`·`bun test` 의 본문은 신뢰 실행이다
#   (사후 diff 가 탐지 수단이지 예방 장치가 아니다). 목록 밖·하위 명령 없음은 거부 방향이다
#   (`yarn` 단독 = install).
PKG_TOOL_VERIFY_SUBS = {
    "npm":  {"run", "run-script", "test", "t", "tst", "ls", "list", "ll", "view", "info", "show",
             "v", "outdated", "explain", "why", "ping", "prefix", "root", "bin"},
    "bun":  {"test", "run"},                      # `bun x` 는 아래 러너 축
    "pnpm": {"run", "test", "t", "tst", "ls", "list", "why", "outdated"},
    "yarn": {"run", "test", "why", "info", "list"},
    "uv":   {"tree", "pip"},                      # `uv run`/`sync` 는 .venv·lock 동기화 = 쓰기
    "pipx": {"list"},
}
# `uv pip <이것>` 만 조회다(`install`·`sync`·`uninstall`·`compile` 은 밖).
UV_PIP_RO_SUBS = {"list", "freeze", "show", "check", "tree"}
# 값을 먹는 **전역** 옵션(하위 명령 앞) — 값을 건너뛰지 않으면 그 값이 하위 명령으로 오인된다.
PKG_TOOL_VALUE_OPTS = {
    "npm":  {"--prefix", "-C", "--workspace", "-w", "--registry", "--loglevel", "--cache",
             "--userconfig"},
    "pnpm": {"-C", "--dir", "--filter", "-F"},
    "yarn": {"--cwd"},
    "bun":  {"--cwd", "--filter"},
    "uv":   {"--directory", "--project", "--python", "-p"},
}
# ★러너(`npx`·`bunx`·`bun x`)는 하위 명령이 아니라 **실행 대상**을 받는다. 러너 자신의 옵션은
#   실행 대상 **앞**에만 온다 — `npx tsc -p tsconfig.json` 의 `-p` 는 tsc 의 옵션이지 npx 의
#   `--package` 가 아니다. 그래서 첫 비-옵션 토큰 앞의 설치 옵션만 본다.
PKG_RUNNERS = {"npx", "bunx"}
PKG_RUNNER_INSTALL_OPTS = ("--yes", "-y", "--package", "-p")
# cargo/go 는 하위 명령으로 가른다(0.14.31 완화 — 아래 계약을 정확히 읽어라).
WRITE_SHELL_BUILDERS = {"cargo", "go"}
# ★reviewer 검증 실행 완화(0.14.31 · 별 커밋) — **완화의 뜻을 정직하게 적는다**:
#   이것은 "쓰기 없음 보장" 이 **아니다**. `cargo test` 는 `target/` 산출물·캐시를 쓰고,
#   `build.rs`·proc-macro·테스트 본문은 사용자 권한으로 **임의 파일을 쓸 수 있다**(go 도 같다).
#   `--locked` 는 Cargo.lock 변경을 제한하는 옵션이지 파일시스템 샌드박스가 아니다.
#   여기서 집행하는 것은 **명령 수준의 변형 금지**뿐이다 — 즉 `publish`·`install`·`add`·`update`
#   처럼 그 명령 자체가 상태를 바꾸는 하위 명령을 막고, 검증용 하위 명령은 통과시킨다.
#   진짜 소스 불변성은 "검증 대상은 읽기 전용, 산출물·캐시·HOME 은 분리된 쓰기 공간" 인 실행
#   경계가 있어야 집행된다(Git Bash·기본 셸은 그런 격리가 아니다). 그 경계가 생기기 전까지
#   reviewer 의 빌드·테스트는 **신뢰 실행**이고, 사후 diff 는 탐지 수단이지 예방 장치가 아니다.
#   완화하지 않으면 reviewer 분기가 처음 활성화되는 이번 릴리스에서 `cargo test` 같은 **정당한
#   검증 명령이 전부 막힌다**(그 오탐의 귀결은 '리뷰 불가' = 산출자≠평가자 규율의 무력화다).
CARGO_VERIFY_SUBS = {"test", "build", "check", "clippy", "bench", "tree", "metadata", "doc",
                     "nextest", "fmt"}
GO_VERIFY_SUBS = {"test", "build", "vet", "list", "version", "env"}
BUILDER_VERIFY_SUBS = {"cargo": CARGO_VERIFY_SUBS, "go": GO_VERIFY_SUBS}
# 값을 먹는 **전역** 옵션(하위 명령 앞) — 값을 건너뛰지 않으면 그 값이 하위 명령으로 오인돼
# 정당한 검증 명령이 막힌다(`cargo --config build.jobs=2 test` · `go -C /repo test ./...`).
BUILDER_VALUE_OPTS = {
    "cargo": {"--config", "--manifest-path", "--color", "--target", "--features", "-j",
              "--jobs", "-Z", "--message-format", "--profile", "--explain"},
    "go": {"-C", "-mod", "-toolexec", "-exec", "-overlay", "-modfile", "-pkgdir"},
}
# ★그 자체로 **임의 실행·소스 재작성**인 빌드 옵션(R2 · codex 실증):
#   `go build -toolexec=/tmp/rewrite` 는 빌드 도구 대신 임의 실행 파일을 부르고,
#   `go build -mod=mod` 는 `go.mod`·`go.sum` 을 고친다(`-overlay`·`-modfile` 도 소스 대체다).
BUILDER_DENY_OPTS = ("-toolexec", "-exec", "-overlay", "-modfile", "-pkgdir")
# ★`cargo --config <k=v>` 는 **임의 프로그램 실행 설정**을 넣을 수 있다(R2 · codex 실증:
#   `cargo --config target.<t>.runner=["…/runner.sh"] test` 로 그 스크립트가 실제로 실행됐다).
#   키를 열거로 안전하게 가려낼 수 없으므로 **아는 키만** 통과시킨다(allowlist 의 뜻).
#   정직: `cargo test` 자체가 테스트 본문·build.rs 로 임의 코드를 돌린다(이 완화는 샌드박스가
#   아니다 · 위 머리말). 여기서 닫는 것은 **검증 명령의 얼굴을 한 실행기 주입**이다.
#   ★triage T1/T7: 키 대조는 **경계까지** 본다. 종전 `startswith(k)` 는 `build.jobsX` 처럼
#     아는 키의 **접두를 빌린 모르는 키**를 통과시켰다. 점으로 끝나는 항목만 네임스페이스
#     접두이고, 나머지는 `k` 자신이거나 `k=<값>` 일 때만 안전하다.
CARGO_CONFIG_SAFE_KEYS = ("build.jobs", "build.target-dir", "build.incremental",
                          "net.offline", "net.retry", "term.")


def _cargo_config_value_safe(val):
    """`cargo --config <이것>` 이 **아는 키**인가(분리·결합 표기 공통 · 경계 대조)."""
    v = str(val or "").lstrip("\'\"")
    for k in CARGO_CONFIG_SAFE_KEYS:
        if k.endswith("."):
            if v.startswith(k):
                return True
        elif v == k or v.startswith(k + "="):
            return True
    return False
BUILDER_DENY_OPT_VALUES = {"-mod": ("mod",)}
# 폐기 장치는 **누가 그 이름을 여느냐**로 갈린다 — 축이 둘이고, 둘은 같지 않다.
#   ⓐ 빌드 산출물 옵션(`-o <이것>`)은 **네이티브 도구**(cargo.exe·go.exe)가 연다. nt 에서
#     장치인 이름은 Win32 예약어 `NUL` 뿐이고 `/dev/null` 은 그 도구에게 평범한 경로다.
#     unix 에서는 반대다(`/dev/null` 이 장치 · `NUL` 은 cwd 의 일반 파일).
#   ⓑ 리다이렉트(`> <이것>`)는 **셸**이 연다. 이 팩의 실행 셸은 양 플랫폼 모두 bash 이고
#     (Windows 는 Git Bash/MSYS) MSYS 는 `/dev/null`·`/dev/stdout`·`/dev/stderr`·`/dev/tty` 를
#     매핑한다 — 그래서 `/dev/*` 는 **양 플랫폼 공통**이다.
# ★triage T9 R1 은 ⓑ 를 ⓐ 에서 파생시켜(=축을 하나로 접어서) nt 에서 `> /dev/null` 을 새로
#   거부했다(R2 리뷰어 2인 실증): Git Bash 가 지원하는 관용구를 Windows 에서만 막고, 정작
#   MSYS bash 에서 일반 파일이 될 수 있는 `> NUL` 만 열어 두는 **정반대 결과**였다.
#   축이 둘이면 상수도 둘이다 — 각 상수가 **자기 축의** 단일 정본이다(파생 방향 고정).
# ★플랫폼을 **인자로** 받는다: 그러지 않으면 내장 배터리가 자기가 도는 플랫폼의 분기밖에 못
#   재고, 반대편 분기는 검체 0 인 채로 릴리스된다(R1 이 정확히 그렇게 nt 를 깨뜨렸다).
def _null_device_axes(osname):
    """(ⓐ 네이티브 도구 축, ⓑ 셸 축) — 두 축을 한 자리에서, 그러나 **갈라서** 만든다."""
    builder = ("NUL", "nul") if osname == "nt" else ("/dev/null",)
    shell = ("/dev/null",) + (("NUL", "nul") if osname == "nt" else ())
    return builder, shell


def _foreign_null_names(shell_devices):
    """이 셸에서 폐기 장치가 **아닌** 예약 이름(unix bash 의 `NUL`/`nul` · nt 는 공집합)."""
    return tuple(n for n in ("NUL", "nul", "/dev/null") if n not in shell_devices)


PLATFORM_NULL_DEVICES, SHELL_NULL_DEVICES = _null_device_axes(os.name)
BUILDER_NULL_SINKS = PLATFORM_NULL_DEVICES            # ⓐ 네이티브 도구가 여는 이름
FOREIGN_NULL_NAMES = _foreign_null_names(SHELL_NULL_DEVICES)
# ★명령 **자체가** 상태를 바꾸는 하위-옵션(R1 minor): `go env -w/-u` 는 GOENV 파일을 영속
#   변경한다 — 조회 하위 명령의 얼굴을 한 설정 변경이다. `cargo fmt` 는 소스를 다시 쓴다
#   (`--check` 는 쓰지 않고 종료 코드만 낸다).
#   ★`cargo clippy --fix` 는 `cargo fix` 와 **같은 소스 재작성기**다(machine-applicable lint 를
#     작업 트리에 적용한다). `cargo fix` 는 하위 명령 목록 밖이라 막히는데 `clippy --fix` 가
#     열려 있으면 producer≠evaluator 를 집행하는 바로 그 분기가 그 우회를 여는 것이다
#     (R2 major · claude 리뷰어 실증: `cargo clippy --fix --allow-dirty --allow-staged` ALLOW).
BUILDER_SUB_WRITE_OPTS = {("go", "env"): ("-w", "-u"),
                          ("cargo", "clippy"): ("--fix",)}
BUILDER_SUB_REQUIRE_OPTS = {("cargo", "fmt"): ("--check",)}
# 빌드 산출물을 **임의 경로로 내보내는** 옵션은 리다이렉트와 같은 부류다(대상이 허용 경로여야 한다).
BUILDER_OUT_OPTS = ("-o", "--out-dir", "--output", "--target-dir")


def _runner_installs(args):
    """러너 인자열에서 **실행 대상 앞**의 설치 옵션(`--yes`·`-y`·`--package`·`-p`)이 있는가."""
    for a in args:
        if a == "--":
            return False
        if not a.startswith("-"):
            return False                 # 실행 대상 — 그 뒤는 대상 프로그램의 옵션이다
        if any(a == o or a.startswith(o + "=") for o in PKG_RUNNER_INSTALL_OPTS):
            return True
    return False


def pkg_is_write(base, tokens, i):
    """npm/bun/pnpm/yarn/uv/pipx/npx/bunx 세그먼트가 **명령 수준 설치·변형**인가(0.14.31 성찰 G13).
    해석 불가·목록 밖 하위 명령·하위 명령 없음은 True(거부 방향)."""
    value_opts = PKG_TOOL_VALUE_OPTS.get(base, frozenset())
    n = len(tokens)
    j = i + 1
    sub = None
    rest = []
    while j < n:
        t = tokens[j]
        if is_separator(t) or _is_redirect_op(t):
            break
        if sub is None:
            _gopt = next((o for o in value_opts if t == o or t.startswith(o + "=")), None)
            if _gopt is not None:
                j += 1 if "=" in t else 2    # 옵션 **값**은 하위 명령이 아니다
                continue
            if t.startswith("-") or t.startswith("+"):
                j += 1
                continue
            sub = t
        else:
            rest.append(t)
        j += 1
    if base in PKG_RUNNERS:
        return _runner_installs([tokens[k] for k in range(i + 1, j)])
    if sub is None:
        return True                      # `yarn`/`bun` 단독 = install
    if base == "bun" and sub == "x":
        return _runner_installs(rest)
    subs = PKG_TOOL_VERIFY_SUBS.get(base)
    if subs is None or sub not in subs:
        return True
    if base == "uv" and sub == "pip":
        sub2 = next((r for r in rest if not r.startswith("-")), None)
        return sub2 not in UV_PIP_RO_SUBS
    return False


def builder_is_write(base, tokens, i, ctx=None, role=None):
    """cargo/go 세그먼트가 **명령 수준 변형**인가. 해석 불가·목록 밖 하위 명령은 True(거부 방향).

    `ctx`·`role` 은 산출물 경로(`-o`) 판정에 그대로 넘긴다(0.15.0 T10 — 레인 팩 기준 정확 목록)."""
    subs = BUILDER_VERIFY_SUBS.get(base)
    if subs is None:
        return True
    value_opts = BUILDER_VALUE_OPTS.get(base, frozenset())
    sub = None
    seg_opts = []
    n = len(tokens)
    j = i + 1
    while j < n:
        t = tokens[j]
        if is_separator(t) or _is_redirect_op(t):
            break
        if any(t == d or t.startswith(d + "=") for d in BUILDER_DENY_OPTS):
            return True                  # 임의 실행·소스 대체 옵션
        _dv = next((v for o, v in BUILDER_DENY_OPT_VALUES.items()
                    if t == o or t.startswith(o + "=")), None)
        if _dv is not None:
            _val = t.split("=", 1)[1] if "=" in t else (tokens[j + 1] if j + 1 < n else "")
            if _val in _dv:
                return True              # `go build -mod=mod` 는 go.mod 를 고친다
        # ★triage T1/T7: 값 옵션은 **분리(`--config <v>`)·결합(`--config=<v>`) 양쪽**을 같은
        #   규칙으로 본다. 종전은 `t in value_opts`(정확 토큰)라 결합 표기가 이 분기에 들어오지
        #   못하고 `t.startswith("-")` 로 흘러 `CARGO_CONFIG_SAFE_KEYS` 검증을 통째로 건너뛰었다
        #   — 분리 표기는 deny 인데 결합 표기는 allow 였다(실행기 주입 경로가 그대로 남았다).
        #   `BUILDER_DENY_OPTS`·`BUILDER_OUT_OPTS` 는 이미 이 규칙을 쓴다(축 1지점).
        _vopt = next((o for o in value_opts if t == o or t.startswith(o + "=")), None)
        if _vopt is not None:
            if base == "cargo" and _vopt == "--config":
                _cv = (t.split("=", 1)[1] if "=" in t
                       else (tokens[j + 1] if j + 1 < n else ""))
                if not _cargo_config_value_safe(_cv):
                    return True          # 실행기·래퍼 주입 경로(아는 키만 통과)
            seg_opts.append(t)
            j += 1 if "=" in t else 2    # 옵션 **값**은 하위 명령이 아니다
            continue
        # ★산출물 내보내기 옵션은 **세그먼트 전체**에서 찾는다 — `go build -o <path>` 처럼
        #   하위 명령 **뒤에** 오는 것이 보통이라, 하위 명령을 만나면 멈추는 스캔은 놓친다.
        if any(t == o or t.startswith(o + "=") for o in BUILDER_OUT_OPTS):
            val = t.split("=", 1)[1] if "=" in t else (tokens[j + 1] if j + 1 < n else "")
            # ★산출물 폐기 장치만 허용한다(R2 · claude 리뷰어 오탐 + codex 반례를 함께 닫는다):
            #   `go build -o /dev/null ./...` 는 컴파일 검증의 표준 관용구지만, 공용
            #   `NULL_SINKS` 를 그대로 쓰면 unix 에서 `-o NUL` 이 저장소에 바이너리를 쓴다.
            if val not in BUILDER_NULL_SINKS and not path_is_allowed(val, ctx, role):
                return True              # 산출물을 검증 대상 트리로 내보낸다
            j += 2 if "=" not in t else 1
            continue
        if t.startswith("-") or t.startswith("+"):
            seg_opts.append(t)
        elif sub is None:
            sub = t
        j += 1
    if sub is None or sub not in subs:
        return True
    for bad in BUILDER_SUB_WRITE_OPTS.get((base, sub), ()):
        if bad in seg_opts or any(o.startswith(bad + "=") for o in seg_opts):
            return True                  # 조회 하위 명령의 **쓰기 옵션**(go env -w)
    need = BUILDER_SUB_REQUIRE_OPTS.get((base, sub))
    if need and not any(o == r or o.startswith(r + "=") for r in need for o in seg_opts):
        return True                      # `cargo fmt` 는 `--check` 없이는 소스를 다시 쓴다
    return False
# git 변형 서브커맨드(읽기 전용 status/log/diff/show/grep 등은 허용).
GIT_WRITE_SUBS = {"commit", "push", "add", "reset", "rebase", "merge", "checkout",
                  "restore", "clean", "stash", "rm", "mv", "apply", "cherry-pick",
                  "revert", "tag", "branch", "init", "am", "pull", "fetch",
                  # R1 minor: 작업트리·서브모듈을 만들고 지우는 경로도 변형이다.
                  "worktree", "submodule", "config", "gc", "prune", "filter-branch",
                  "sparse-checkout", "switch", "update-ref", "notes", "replace"}
# ★값을 먹는 git **전역** 옵션(서브커맨드 앞) — 값을 건너뛰지 않으면 `git -C /repo reset --hard`
#   에서 `/repo` 를 서브커맨드로 오인해 **write 판정이 통째로 새어 나간다**(codex 실증 · 종전 결함).
GIT_GLOBAL_VALUE_OPTS = {"-C", "-c", "--git-dir", "--work-tree", "--namespace",
                         "--config-env", "--exec-path", "--super-prefix"}
# ★변형 서브커맨드에도 **읽기 전용 하위 모드**가 있다(R2 minor · claude 리뷰어 실측):
#   R1 에서 worktree·submodule·config·stash·notes·sparse-checkout·branch·tag 를 변형 집합에
#   통째로 넣어 `git worktree list`·`git config --get user.name`·`git branch --list`·`git tag -l`·
#   `git submodule status`·`git stash list` 가 전부 deny 됐다. 실패 방향은 안전(보류)이지만
#   plan §4 WP-3 A 가 요구한 "리뷰어의 정당한 검증 명령이 막히지 않는가" 에 해당하는 오탐이고,
#   reviewer 분기가 **처음 실활성화**되는 이번 릴리스에서 즉시 드러난다.
#   여는 방식은 allowlist 다: 조회임이 **명시적으로 보일 때만** 읽기로 본다(모호하면 변형).
GIT_SUB_READ_VERBS = {
    "worktree": ("list",),
    "submodule": ("status", "summary"),
    "stash": ("list", "show"),
    "notes": ("list", "show"),
    "sparse-checkout": ("list",),
}
# ★파일 출력 옵션은 서브커맨드가 조회여도 **파일을 쓴다**(R2 · codex 실증:
#   `git stash list --output=src/a.rs` · `git diff --output=…`). 종전엔 reviewer 경로에서
#   `log|show|diff` 가 변형 집합 밖이라 이 옵션이 통째로 무검사였다 — 선행 구멍도 함께 닫는다.
GIT_FILE_OUT_OPTS = ("--output", "--output-directory", "-o")
GIT_CONFIG_VALUE_OPTS = ("--file", "-f", "--blob", "--type", "-t", "--default")
GIT_CONFIG_READ_ACTIONS = ("--get", "--get-all", "--get-regexp", "--get-urlmatch",
                           "--list", "-l")
GIT_CONFIG_READ_SUBVERBS = ("get", "list", "get-all", "get-regexp", "get-urlmatch")
GIT_CONFIG_WRITE_FLAGS = ("--unset", "--unset-all", "--add", "--replace-all", "--edit", "-e",
                          "--rename-section", "--remove-section")
# 목록 모드를 **강제하는** 표지 — 이것이 있으면 피연산자가 있어도 조회다(`git branch --list main`).
GIT_LIST_MODE_FLAGS = ("--list", "-l", "--contains", "--no-contains", "--merged", "--no-merged",
                       "--points-at", "--show-current")
GIT_BAREREAD_WRITE_FLAGS = {
    # 목록 표지가 없으면 **피연산자 0 + 쓰기 플래그 0** 일 때만 조회다(`git branch` · `git tag`).
    "branch": ("-d", "-D", "--delete", "-m", "-M", "--move", "-c", "-C", "--copy", "-u",
               "--set-upstream-to", "--unset-upstream", "--edit-description", "-f", "--force",
               "--create-reflog", "--track", "--no-track"),
    "tag": ("-d", "--delete", "-a", "--annotate", "-s", "--sign", "-m", "--message", "-F",
            "--file", "-f", "--force", "--create-reflog", "-u", "--local-user", "--cleanup"),
}


def _opt_hit(args, flags):
    return any(a == f or a.startswith(f + "=") for a in args for f in flags)


def _git_config_is_write(sub_args):
    """`git config` 는 **값을 먹는 옵션**을 건너뛴 뒤에 액션을 봐야 한다(R2 · codex 실증).

    `git config --file --get section.key value` 에서 `--get` 은 `--file` 의 **값**이다 —
    "읽기 플래그 문자열이 어디든 있다" 는 조회의 증거가 아니고, 실제로는 `--get` 이라는 이름의
    파일에 설정을 **쓴다**.
    """
    opts, operands, skip = [], [], False
    for a in sub_args:
        if skip:
            skip = False
            continue
        if a.startswith("-"):
            if a in GIT_CONFIG_VALUE_OPTS:
                skip = True
            opts.append(a)
            continue
        operands.append(a)
    if _opt_hit(opts, GIT_CONFIG_WRITE_FLAGS):
        return True
    read_flag = _opt_hit(opts, GIT_CONFIG_READ_ACTIONS)
    read_verb = bool(operands) and operands[0] in GIT_CONFIG_READ_SUBVERBS
    if not (read_flag or read_verb):
        return True                       # 액션이 안 보이면 `git config a.b v`(쓰기)다
    limit = 2 if _opt_hit(opts, ("--get-urlmatch",)) or (read_verb and operands[0] == "get-urlmatch") else 1
    return len(operands) > (limit + (1 if read_verb else 0))


def git_sub_is_write(sub, sub_args):
    """`git <sub> <args…>` 가 변형인가. **모호하면 변형**(아는 조회 모드만 통과)."""
    if _opt_hit(sub_args, GIT_FILE_OUT_OPTS):
        return True                       # 조회 서브커맨드여도 파일을 만든다
    if sub not in GIT_WRITE_SUBS:
        return False
    read_verbs = GIT_SUB_READ_VERBS.get(sub)
    if read_verbs is not None:
        first = next((a for a in sub_args if not a.startswith("-")), None)
        return first not in read_verbs
    if sub == "config":
        return _git_config_is_write(sub_args)
    bare = GIT_BAREREAD_WRITE_FLAGS.get(sub)
    if bare is not None:
        if _opt_hit(sub_args, bare):
            return True                   # 생성·삭제·이동·상류 설정 플래그
        if _opt_hit(sub_args, GIT_LIST_MODE_FLAGS):
            return False                  # 목록 모드가 강제된다(피연산자는 패턴이다)
        return any(not a.startswith("-") for a in sub_args)   # 이름 인자 = 생성
    return True


WRAPPERS = {"command", "exec", "env", "sudo", "doas", "nohup", "time", "xargs", "busybox",
            "nice", "setsid", "stdbuf", "timeout", "ionice", "chrt"}
# ★I1 수렴: `busybox` 는 멀티콜 런처라 뒤 토큰이 진짜 명령이다(`busybox sh -c …`·`busybox rm`).
#   래퍼로 접어야 그 뒤가 명령 자리로 남는다(거부 방향으로만 넓어진다).
# ★수렴 R2(minor · reviewer-claude 실측): 래퍼 멤버십을 `os.path.basename(tok)` 문면 그대로
#   보던 탓에 `busybox.exe sh -c '<위조>'` 가 통과했다(`busybox sh -c` 는 거부). 이제 래퍼도
#   `_shell_exec_name` 과 **같은 정규화**(구분자·`.exe`·대소문자)로 본다 — `_wrapper_name`.
# ★수렴 R2(major · reviewer-claude 실측): `nice`·`setsid`·`stdbuf`·`timeout`·`ionice`·`chrt` 도
#   뒤 토큰이 진짜 명령인 래퍼다(`nice sh -c '<위조>'` 실측 통과 → 지금은 거부).
#   `timeout` 은 명령 앞에 **기간 피연산자**를 하나 먹으므로 `WRAPPER_OPERANDS` 로 함께 센다.
# ★래퍼의 **값을 먹는 옵션** — 값까지 건너뛰지 않으면 그 값이 명령 이름으로 소비되어 진짜 명령이
#   인자 자리로 밀린다(`env -u CYS_ROLE sh -c '…'` 실측: 종전 판은 `CYS_ROLE` 을 명령으로 봤다).
#   `git` 의 GIT_GLOBAL_VALUE_OPTS 와 같은 규율이며, 방향은 **거부 전용**이다.
WRAPPER_VALUE_OPTS = {
    "env": {"-u", "-C", "-S", "-P"},
    "sudo": {"-u", "-g", "-C", "-p", "-r", "-t", "-U", "-h"},
    "doas": {"-u", "-C"},
    "xargs": {"-n", "-P", "-I", "-E", "-d", "-L", "-s", "-a"},
    "time": {"-o", "-f"},
    "exec": {"-a"},
    "nice": {"-n"},
    "stdbuf": {"-i", "-o", "-e"},
    "timeout": {"-k", "-s"},
    "ionice": {"-c", "-n", "-p", "-P", "-u"},
    "chrt": {"-p"},
}
# ★수렴 R2(major · reviewer-claude 실측): GNU **긴 옵션**의 분리 값은 같은 구멍을 한 손가락으로
#   열었다 — `env -u CYS_ROLE sh -c '<위조>'` 는 거부인데 `env --unset CYS_ROLE sh -c '<위조>'` 는
#   통과했고(`--unset=NAME` 은 거부), `sudo --user root sh -c`·`xargs --replace {} sh -c` 도 같았다.
#   Git Bash 는 GNU coreutils 를 싣으므로 **이 철자가 Windows 에서 쓰이는 철자**다.
#   규칙: `--opt=값` 은 자기완결(1개 건너뜀) · 아는 값-옵션은 값까지(2개) · 아는 불리언은 1개 ·
#   **모르는 긴 옵션은 거부**한다(값 유무를 모르면 무엇이 실행되는지를 모른다 · 깊이 상한과 같은 fail-closed).
WRAPPER_VALUE_LONG_OPTS = {
    "env": {"--unset", "--chdir", "--split-string", "--block-signal", "--default-signal",
            "--ignore-signal"},
    "sudo": {"--user", "--group", "--prompt", "--chdir", "--role", "--type", "--other-user",
             "--close-from", "--command-timeout", "--host"},
    "doas": {"--user"},
    "xargs": {"--replace", "--max-args", "--max-procs", "--delimiter", "--eof", "--max-lines",
              "--max-chars", "--arg-file", "--process-slot-var"},
    "timeout": {"--kill-after", "--signal"},
    "nice": {"--adjustment"},
    "stdbuf": {"--input", "--output", "--error"},
    "time": {"--output", "--format"},
    "ionice": {"--class", "--classdata", "--pid"},
    "chrt": {"--pid"},
}
# 값을 먹지 **않는** 긴 옵션(상식적인 공통 집합). 여기도 위 표도 아니면 거부다.
WRAPPER_BOOL_LONG_OPTS = {
    "--help", "--version", "--verbose", "--debug", "--null", "--interactive", "--no-run-if-empty",
    "--ignore-environment", "--exit", "--open-tty", "--preserve-status", "--foreground",
    "--fork", "--wait", "--ctty", "--login", "--non-interactive", "--stdin", "--shell",
}
# 명령 **앞**에 붙는 피연산자 개수(`timeout <기간> <명령>`).
WRAPPER_OPERANDS = {"timeout": 1}


def _wrapper_name(tok):
    """토큰이 **래퍼**를 가리키면 그 이름, 아니면 None — `_shell_exec_name` 과 같은 정규화.

    경로(`/usr/bin/env`)·역슬래시 구분자·`.exe` 접미·대소문자를 한 규칙으로 접는다.
    종전에는 `tok in WRAPPERS or os.path.basename(tok) in WRAPPERS` 라 `busybox.exe` 가 샐다.
    """
    base = os.path.basename(_txt(tok).replace("\\", "/")).lower()
    if base.endswith(".exe"):
        base = base[:-4]
    return base if base in WRAPPERS else None

# 검증 대상 외 허용 경로 접두(과도차단 방지 — reviewer tmp/로그 write 허용).
ALLOW_PATH_PREFIXES = ("/tmp/", "/private/tmp/", "/var/tmp/", "/var/folders/")
# ★0.15.0 T10(설계 §4-12 · 결정 12 · V05 B9): 넓은 `/.cys/` 부분 문자열 허용 **하나만** 뺐다.
#   그 자리는 `reviewer_exact_allowed` 의 정확한 목록이다 — 그 레인 팩의 `round/_reviews/`(판정
#   파일 자리) 와 `round/` 아래의 **자기** todo 파일(`cys todo-path` 이름 규칙) 둘뿐이다.
#   종전에는 경로에 `/.cys/` 가 들어 있다는 이유만으로 팩의 제품 파일(bin/·hooks/·directives/·
#   skills/)·수리 장부(`~/.cys/local/repairs/`)·다른 부서의 팩까지 쓸 수 있었다.
#   `/logs/`·`/log/`·`/_round/` 와 임시 폴더 허용은 **그대로** 둔다(설계가 명시).
ALLOW_PATH_SUBSTRS = ("/logs/", "/log/", "/_round/")

# ★게이트 자신의 제어 상태 — **어떤 역할에게도** 쓰기 허용 경로가 아니다(codex P0).
#   예산 카운터가 CSO 쓰기 허용 영역(`~/.cys/state/`) 안에 있고 역할 캐시가 tmp 안에 있어서,
#   그 둘을 일반 규칙으로 두면 **집행 대상이 자기 집행 상태를 고쳐 게이트를 연다**.
GATE_STATE_DIRNAME = "capgate"
GATE_STATE_FILE_PREFIX = "cys-capgate-"
# ★0.14.31 P6 R2(blocking · reviewer-codex): 좌석 **역할 권위 캐시**도 게이트 제어 상태다.
#   `bin/javis_role.py`(CACHE_DIR_NAME)와 `hooks/_lib.sh`(CYS_ROLE_CACHE_DIRNAME)가 이 이름의
#   0700 디렉터리에 `"<ts> <역할|-> <세대> <소켓신원>"` 레코드를 쓰고, `cys-dept` 단일소유
#   게이트·`javis_org.require_cso`·`javis_snapshot.is_master` 가 그 레코드를 **권위**로 읽는다.
#   그런데 그 디렉터리는 tmp 아래라 종전 `path_is_allowed` 의 tmp 예외로 **reviewer·CSO 가 쓸 수
#   있었다** — 신선하고 키가 맞는 `-`(무역할) 레코드 한 줄이면 해소기가 데몬을 묻지 않고
#   `cache-none` 을 내고, require_cso 는 exit 3, 부서 게이트는 exit 7 이 된다(집행 대상이 자기
#   집행 상태를 고쳐 **복구 동작을 잠근다** · 0700 은 같은 OS 사용자의 에이전트를 가르지 못한다).
#   그래서 예산 카운터·역할 캐시와 **같은 층**으로 접어 넣는다(실패·임시 파일 포함 · 하위 전부).
ROLE_CACHE_DIRNAME = "cys-role-authority.d"

# ── CSO 정책(0.14.31 WP-3 A) — 정본은 directives/CSO_DIRECTIVE.md §1-1 ────────
# ★도구 이름 deny: 명령 접두로 표현되지 않으므로 **TTL 승인으로 열리지 않는다**(§1-1 말미).
#   `Task` 는 정본 목록의 `Agent` 와 같은 것의 다른 하네스 이름이다 — 둘 다 막는다(서브에이전트
#   스폰은 봉인표 ①(큐 폭주) 경로다 · 좁히는 방향이라 정본 위반이 아니다).
CSO_DENY_TOOLS = {
    "CronCreate", "CronDelete", "CronList", "Monitor", "TaskOutput",
    "Agent", "Task", "WebSearch", "WebFetch",
}
MCP_COMPUTER_USE_PREFIX = "mcp__computer-use__"
# 0.15.6, CEO A5963: the built-in tools a CSO uses beside the ones judged below (30 days of real calls). Any other name is refused: a new
# tool of the harness that sends something outside (RemoteTrigger, SendToProject, SendFeedback ...) is not open by itself.
CSO_PASS_TOOLS = {
    "Read", "NotebookRead", "Grep", "Glob", "LS", "TodoWrite", "TodoRead", "TaskCreate", "TaskGet", "TaskList", "TaskUpdate", "TaskStop",
    "ToolSearch", "ListAgents", "ReadNotifications", "ScheduleWakeup", "BashOutput", "KillShell", "KillBash",
}
CSO_SKILL_ALLOW = {"hallucination-guard"}

# 도구 호출 예산(`tool_calls` — 턴이 아니라 **도구 호출 수**).
BUDGET_WARN = 1500
BUDGET_DENY = 2000

# CSO_TODO 상한(바이트). 현재 내용을 **읽을 수 있을 때**는 초과이고 증가일 때만 deny(축소는
# 언제나 허용). 읽지 못할 때의 두 문면은 아래 두 상수다(C-25 · B-489).
CSO_TODO_CAP = 64 * 1024
# SAFEIO byte cap of Ctx.read_text (the current CSO_*/SESSION_STATE* file the cap verdict reads), >= 10x the largest
# such file measured 2026-11-25 (stat only; $HOME/.cys/pack*/round, $HOME/.cys/state*, $HOME/.cys/state/cso to depth 4,
# the temp roots; 315 files, all regular): 4,522,211 B, $HOME/.cys/pack-dept-dept-5/round/SESSION_STATE.md.
CSO_STATE_READ_CAP = 48 * 1024 * 1024
CSO_STATE_BASENAMES = ("CSO_", "SESSION_STATE")
# ★읽지 못한 현재 위에서의 두 문면 — 잰 적 없는 현재 크기를 **찍지 않는다**(`(현재 0B)` 금지).
CAP_UNREADABLE_WRITE = ("예상 %dB > 상한 %dB · 현재 파일을 읽지 못해 증가 여부를 재지 못했다"
                        "(⛔없는 값을 0 으로 접지 않는다) — 상한 이하의 전체 쓰기(Write)는 이 "
                        "상한을 통과한다")
CAP_UNREADABLE_EDIT = ("현재 파일을 읽지 못해 Edit/MultiEdit 의 결과 크기를 계산할 수 없다"
                       "(도구 입력에는 치환 조각만 들어 있다) — 그래서 거부한다. 복구 경로: 같은 "
                       "파일에 상한 %dB 이하의 전체 내용을 Write 로 한 번 쓰면 이 상한을 통과한다"
                       "(대상이 쓸 수 있는 일반 파일이고 전체 내용을 알고 있을 때 — 파일시스템 "
                       "쪽 실패까지 이 상한이 고쳐 주지는 않는다)")

# ★S1-BUG1 FIX 3 (ADDENDUM-5 · codex r3 BUG1-B-M1): the ONE answer to "is this command head the cys CLI". The CSO
#   dispatcher (cso_bash_verdict) and the print-form STOP exclusion (print_rc_core) both ask `is_cys_cli_head` - when each
#   kept its own spelling (`cys` + `cys.exe` there, `cys` here) `cys.exe approval check ...; echo "rc=$?"` passed the
#   dispatcher and slipped the STOP exclusion. A second copy of this list is not allowed.
CSO_CYS_HEADS = ("cys", "cys.exe")


def is_cys_cli_head(word):
    """True when the (de-quoted) command head is the cys CLI for the CSO dispatcher."""
    return word in CSO_CYS_HEADS


# `cys` 조회/사이클 동사(별도 인자 계약이 없는 것).
CSO_CYS_VERBS = {
    "status", "list", "ps", "identify", "read-screen", "gate-check",
    "reap-surface", "set-status", "surface-role", "todo-path",
}
CSO_CYS_SUBVERBS = {
    # `queue clear <surface>` 는 [절대규칙 — exited surface 자동 reap] 이 rc=7
    # `queue_not_empty` 의 **지정 2단계**로 명한 사전 승인 청소다(CSO_DIRECTIVE:362) —
    # 막으면 큐가 빈 pane 만 회수되고 나머지는 매번 TTL 승인 왕복이 된다(좌석 누적 · R1 major).
    "queue": {"list", "clear"},
    # `feed push` = §1-2 ② 오너 채널(master 무응답 교착의 출구). 이 접두의 등재는 능력 게이트
    # 릴리스의 **수용 조건**이다(CSO_DIRECTIVE §1-2 ⑤ 이 조문을 명시한다).
    "feed": {"list", "push"},
    "schedule": {"list"},
    # `approval check` = §1-1 이 집행 **전**에 요구하는 확인 절차(읽기 전용). `sign` 은 master
    # 발신만 허용되므로(§1-2 ③-1) CSO 에게는 deny 다.
    "approval": {"check"},
    # 「스스로 해결」(0.15.0 · 설계 §4-6 · §6-3 (4)): CSO 는 결함을 **접수**(자료일 뿐 권한 아님)하고 장부를
    # **읽기**만 한다. 장부를 바꾸는 수리 명령(begin·record·commit·attest-*·revert·cleanup …)은 여기 없다 —
    # 데몬도 CSO 좌석을 거부한다. 예산 면제(ESSENTIAL)에는 넣지 않는다(좁은 쪽이 이긴다).
    "repair": {"report", "list", "status"},
}
# ★예산 **면제**는 관측·저장·상신에만 준다(R2 minor · claude 리뷰어). `queue clear` 는 큐 항목을
#   **파기**하는 변이이고 사이클 절차의 선행 조건이 아니다 — 예산 소진 뒤에도 무제한 반복되면
#   봉인표 ①(폭주) 쪽 여지가 남는다. 허용(접두)과 면제(예산)는 다른 축이다.
#   `feed push` 는 면제로 **남긴다**: 정본 §4 가 이미 `send --to master` 를 면제하고 있고,
#   `feed push` 는 master 무응답 교착에서의 **같은 종류의 상신**(§1-2 ⑤ 오너 채널)이다 —
#   막으면 'master hang ∧ 예산 소진' 교차에서 CSO 의 출구가 0 이 된다(봉인표 ②·③).
CSO_CYS_SUBVERB_ESSENTIAL = {("queue", "list"), ("feed", "list"), ("feed", "push"),
                             ("schedule", "list"), ("approval", "check")}
CSO_CYS_TTL_VERBS = {"kill", "close-surface", "pause", "resume", "tombstone", "launch-agent"}
CSO_CYS_DENY_VERBS = {"events"}          # 종결 없는 스트림 — TTL 승인 대상도 아니다(§1-1)
# ★**대상 데몬을 바꾸는** 옵션은 어느 자리에 있어도 deny 다(R2 blocking · codex 실증):
#   `cys --socket status kill 7` 은 동사를 가리고, `cys cycle-agent --socket /other.sock …` 은
#   판정 문맥(자기 데몬)과 실행 대상을 갈라 놓는다 — 승인·예산·역할이 다른 데몬에 걸린다.
CSO_CYS_TARGET_OPTS = ("--socket", "-S")
# 허용 동사라도 **효과가 다른 옵션**은 따로 막는다(접두 허용 ≠ 인자 허용 · codex P0).
CSO_CYS_OPT_DENY = {
    # 효과가 **다른** 옵션(검증 생략·임의 clear 명령·수신자 우회)만 여기 남긴다.
    "cycle-agent": ("--force-no-verify", "--clear-cmd"),
    "send": ("--clear-first", "--surface"),
    # ★0.14.31 성찰 G12: `cys set-status --surface <남의 좌석>` 은 자기 좌석 보고가 아니라 **다른
    #   좌석의 상태를 바꾸는** 옵션이다(clap `Command::SetStatus` 가 `--surface` 를 받는다). 데몬이
    #   peer-pid 로 막고 있어(handlers.rs) 심층 방어이지만, 게이트 자기 규칙("허용 동사라도 효과가
    #   다른 옵션은 따로 막는다")과 어긋난 채 두지 않는다. 자기 좌석 보고(옵션 없음)는 그대로다.
    "set-status": ("--surface",),
}
# ★효과가 아니라 **주소 방식**이 다른 옵션(R1 blocking): `cys cycle-agent --surface <id>` 는
#   clap 정의상 `--role` 과 택일 주소일 뿐이다. 이것을 무조건 deny 하면 **역할이 유실된 pane**
#   (WP-4 에러 2 의 상태)은 CSO 가 어떤 승인으로도 사이클할 수 없다 = 영구 무clear(봉인표 ②).
#   그래서 '예외는 우회가 아니라 승인'(§3-4) 대로 **TTL 승인 경로**로 돌린다.
CSO_CYS_OPT_TTL = {
    "cycle-agent": ("--surface",),
}

CSO_PY_INTERPRETERS = {"python3", "python", "py", "python3.exe", "python.exe", "py.exe"}
# 코드를 인자로 받는 실행 모드는 스크립트 경계를 무너뜨린다.
CSO_PY_DENY_FLAGS = ("-c", "-m", "-i", "--command")
# ★정확 토큰 집합(R1 blocking · codex 실증): 종전 정규식은 끝 경계가 없어 `-Bcprint(1)` 를
#   `-B` 로 인정했고, 실제 python 은 결합된 `-c` 코드를 **실행**했다. 결합 실행 모드·값이 붙은
#   옵션·모르는 옵션은 전부 거부한다(아는 것만 통과 = allowlist 의 뜻).
CSO_PY_OK_FLAGS = frozenset(("-B", "-E", "-s", "-S", "-u", "-O", "-OO", "-q", "-I", "-P", "-3"))
# 스크립트별 허용 서브동사(None = 인자 무제한). **파일 하나를 통째로 허용하면 관측과 상태
# 변경을 구별하지 못한다**(codex: autopilot `reset` 은 lease 를 지우고 `bootstrap-verifier` 는
# pane 을 만든다).
#   ★`None`(인자 무제한)을 남기지 않는다(R1 blocking · codex 실증): `javis_resource_gate.py
#     enforce --kill --pids …` 는 승인 없이 프로세스를 죽였고, 그 파일을 통째로 허용한 것이
#     원인이었다. 도구마다 **관측 하위 명령만** 적는다.
CSO_PY_TOOLS = {
    "javis_cycle_autopilot.py": {"tick", "status", "audit", "self-test"},
    "javis_orchestra.py": {"check", "round-status", "gate-status", "next-action",
                           "channel-health", "silent-failure-catalog", "self-test"},
    # ★F5 (0.14.50 · head D5): `product-cpu` = read-only report (own ps read, always exit 0).
    "javis_resource_gate.py": {"check", "classify", "product-cpu"},  # `enforce` 는 kill 집행이다
    "javis_report_gate.py": {"status"},                       # `run` 은 배달+원장 기록이다
    "javis_state_snapshot.py": {"list", "verify"},            # `snapshot`·`gc` 는 세대 변형
    "javis_mission.py": {"status", "path", "delivery-path", "machine-origin"},
    # 하위 명령이 **없는** 도구(플래그만) — 빈 집합은 '하위 명령을 받지 않는다'는 뜻이다.
    "javis_reap_exited.py": frozenset(),   # [절대규칙] 이 명한 1콜 집행 도구(사전 승인 청소)
    "javis_preflight.py": frozenset(),     # 아래 CSO_PY_ARG_DENY 가 변이 플래그를 막는다
}
# 변이 플래그. ★argparse 는 **접두 축약**을 받는다(`--fi` → `--fix`) — 정확 철자만 막으면
#   철자를 줄여 통과한다(codex 실증). 그래서 "이 인자가 금지 플래그의 접두인가" 로 잰다.
CSO_PY_ARG_DENY = {
    "javis_preflight.py": ("--fix", "--seed-trust", "--allow-irreversible", "--repair-timeout"),
    "javis_reap_exited.py": (),
    "javis_resource_gate.py": ("--kill",),
    "javis_state_snapshot.py": ("--gc", "--prune"),
}


def _arg_hits_deny(arg, bad):
    """`arg` 가 금지 플래그 `bad` 를 (정확·`=`값·argparse 접두 축약으로) 가리키는가."""
    if arg == bad or arg.startswith(bad + "="):
        return True
    head = arg.split("=", 1)[0]
    # `--fi` 는 `--fix` 의 접두다. 한 글자(`-`)·비-long 옵션은 축약 대상이 아니다.
    return (head.startswith("--") and len(head) > 2 and bad.startswith("--")
            and bad.startswith(head))
# 값을 먹는 옵션(그 다음 토큰은 하위 명령이 아니다). 하위 명령을 **받지 않는** 도구에서도
# 필요하다 — `--skip <ID>` 의 ID 가 '허용 밖 하위 명령'으로 읽히면 정상 진단이 거부된다.
CSO_PY_VALUE_OPTS = {"javis_preflight.py": ("--skip", "--only")}
CSO_ESSENTIAL_PY_TOOLS = {"javis_cycle_autopilot.py"}
# ★S1-CSOBRAIN (CEO ruling A1076 · 0.15.2): the CSO may run the coding-brain CLI - ONE file, THREE subcommands.
#   A SEPARATE branch: the file lives outside <pack>/bin, which the CSO_PY_TOOLS branch requires.
#   brain_cli.py's own argparse, mirrored: one global option (--url, refused in every spelling), then the subcommand;
#   per subcommand the options that take ONE value and the number of positionals. `tools` is not here: refused.
CSO_BRAIN_REL = (".cys", "local", "javis-learned", "bin", "brain_cli.py")
CSO_BRAIN_SUB_OPTS = {"search": ("--stage", "--domain", "--level"), "card": (), "principles": ()}
CSO_BRAIN_SUB_POS = {"search": 1, "card": 1, "principles": 0}


def _brain_slash(p):
    """The HOST's own path text. Only on Windows: '\\' -> '/' and an upper-case drive letter (that host's separator
    and drive rules). On POSIX nothing is rewritten - a backslash is a character of a NAME (S1-CSOBRAIN FIX 1, codex
    r1 CB-M1: rewriting it made other real files compare equal to the ruled path). NO case fold (a fold widens an
    allow check)."""
    p = str(p)
    if os.name != "nt":
        return p
    p = p.replace("\\", "/")
    return p[0].upper() + p[1:] if len(p) > 1 and p[1] == ":" else p


def _brain_walk_is_regular_file(home_real):
    """lstat walk from realpath(<home>) down CSO_BRAIN_REL, component by component: every folder below <home> a real
    folder, the last component an existing REGULAR file - none of them a link (nor, on Windows, a reparse point such
    as a junction). A folder named brain_cli.py (python runs its __main__.py), a missing component, a fifo, a device
    or a link anywhere below <home>: False (S1-CSOBRAIN FIX 1, codex r1 CB-M2). The home itself may be reached
    through a link: it is the seat's environment (as /var -> /private/var on macOS), so the walk starts at its
    realpath."""
    import stat as _st
    p, last = home_real, len(CSO_BRAIN_REL) - 1
    for i, part in enumerate(CSO_BRAIN_REL):
        p = os.path.join(p, part)
        try:
            st = os.lstat(p)
        except (OSError, ValueError):
            return False
        if getattr(st, "st_file_attributes", 0) & 0x400:          # FILE_ATTRIBUTE_REPARSE_POINT (Windows)
            return False
        if not (_st.S_ISREG(st.st_mode) if i == last else _st.S_ISDIR(st.st_mode)):
            return False
    return True


def _is_cso_brain_cli(resolved, ctx):
    """True only for the ruled REGULAR file, judged on the file and on the host's own path text (S1-CSOBRAIN FIX 1):
     a. `resolved` (after the gate's own ~ / $HOME resolution) is ABSOLUTE and is spelled exactly
        <home>/.cys/local/javis-learned/bin/brain_cli.py or the same with <home> resolved - compared as host-native
        text (`_brain_slash`: on POSIX no character is rewritten; separator and drive rules only on Windows);
     b. walking from realpath(<home>) down, every component is a real folder that is not a link and the last is an
        existing regular file that is not a link (`_brain_walk_is_regular_file`, lstat per component);
     c. realpath(resolved) equals the host-native text of that walk, realpath(<home>)/.cys/local/javis-learned/bin/
        brain_cli.py. A home reached through a link passes c: both sides are taken after the home's own link.
    Never a basename or suffix match, never case-folded.
    ★Narrower than "realpath equal" on purpose: a link elsewhere - even one to the real file - and a '..' spelling are
      refused; the owner of that place could re-point it between this check and the run.
    ★Not `_norm`: it collapses '..' as text BEFORE resolving links (abspath), so `<planted link>/../..` can name the real
      file while the kernel reaches another; `_fold` lowers case. Both are right for deny checks, wrong for this allow.
    ★SAFEIO FIX1 (codex M4, gemini 2(1)): "realpath" above is javis_safe_io.resolve_local - realpath one component at a
      time, every link destination tested lexically before it is entered - for the home and for `resolved`, so nothing
      at or below a cloud root of the home (as given, resolved, or the account's own) is looked up; a // spelling is
      folded by the lexical test. A script there, or reached through a link that leads there, is not the ruled file
      (Refused is an OSError: the except branch). The leaf is followed (realpath parity for c; b refuses a link at the
      leaf anyway). No helper (a hook copy outside its pack): no lookup at all - not the ruled file."""
    if not resolved:
        return False
    _sio = _safe_io()
    if _sio is None:
        return False
    try:
        home_real = _sio.resolve_local(ctx.home, ctx.home)
        # SAFEIO: a script under a cloud root of the home (either spelling) is never the ruled file (that lives under
        #   <home>/.cys) and is not looked up - refused before any lookup, as an unresolvable path already is (the
        #   except below).
        if any(_sio.is_cloud_path(resolved, h) for h in (ctx.home, home_real)):
            return False
        want = _brain_slash(os.path.join(home_real, *CSO_BRAIN_REL))
        real = _brain_slash(_sio.resolve_local(resolved, home_real))
    except (TypeError, ValueError, OSError):
        return False
    spelled = _brain_slash(resolved)
    if spelled not in (want, _brain_slash(os.path.join(ctx.home, *CSO_BRAIN_REL))):      # a
        return False
    if not _brain_walk_is_regular_file(home_real):                                       # b
        return False
    return real == want                                                                  # c


def _cso_brain_args_verdict(args):
    """(ok, reason) for the arguments after brain_cli.py, parsed as its argparse parses them: before the subcommand only
    global options exist (--url only - refused as --url X, --url=X and every prefix --ur / --u, also after the
    subcommand); the first positional is the subcommand (search | card | principles); after it only that subcommand's
    options (each with one value: `--opt V`, `--opt=V` or a unique prefix) and exactly its number of positionals.
    -h / --help, `--`, unknown or ambiguous options, a value that starts with '-', missing or extra positionals: refused."""
    if any(_arg_hits_deny(a, "--url") for a in args):
        return False, "brain_cli.py --url is refused in every spelling - the CLI talks to the local gateway only"
    sub, pos, skip = None, 0, False
    for a in args:
        if skip:
            if a.startswith("-"):
                return False, "brain_cli.py: an option value may not start with '-': %s" % _txt(a)
            skip = False
            continue
        if a.startswith("-"):
            if sub is None:
                return False, "brain_cli.py: option %s before the subcommand is refused (only --url exists there)" % _txt(a)
            head = a.split("=", 1)[0]
            known = CSO_BRAIN_SUB_OPTS[sub]
            hits = [o for o in known if o == head] or [o for o in known if len(head) > 2 and o.startswith(head)]
            if len(hits) != 1:
                return False, "brain_cli.py %s: option %s is not one of %s" % (sub, _txt(a), " ".join(known) or "(none)")
            skip = "=" not in a
            continue
        if sub is None:
            if a not in CSO_BRAIN_SUB_OPTS:
                return False, ("brain_cli.py subcommand %s is refused - allowed: %s"
                               % (_txt(a), "|".join(sorted(CSO_BRAIN_SUB_OPTS))))
            sub = a
            continue
        pos += 1
    if sub is None:
        return False, "brain_cli.py without a subcommand is refused"
    if skip:
        return False, "brain_cli.py %s: an option has no value" % sub
    if pos != CSO_BRAIN_SUB_POS[sub]:
        return False, "brain_cli.py %s takes %d positional argument(s), got %d" % (sub, CSO_BRAIN_SUB_POS[sub], pos)
    return True, "coding-brain CLI brain_cli.py %s (CEO A1076)" % sub

# 읽기 전용 셸(인자 규칙이 없는 것들). `sed` 는 **정본 §10-1 에서 의도적으로 뺐다** —
# `-n` 은 자동출력 억제일 뿐 쓰기 금지가 아니고(`sed -n 'w /tmp/x'`·`-i` 동반), 스크립트 안의
# 쓰기 명령을 토큰 검사로 안전하게 가려낼 수 없다. 좁히는 방향이므로 §1-1 '좁은 쪽이 이긴다'.
CSO_RO_CMDS = {"ps", "grep", "rg", "cat", "head", "tail", "wc", "ls", "stat",
               "date", "df", "du", "uptime", "shasum", "sha256sum"}
# 증거는 텍스트다(§1-1 스크린샷 정책) — **sha256** 계산기만 넣는다(정본 §10-1 누락분).
#   `cksum`·`md5sum` 은 R1 에서 뺐다: §1-1 이 요구하는 증거는 sha256 이고, 근거 없는 확대는
#   확대다(좁히는 방향으로만 정본과 어긋난다).
CSO_DIGEST_CMDS = {"shasum", "sha256sum"}
# 읽기 명령의 **값을 먹는 옵션**(그 다음 토큰은 대상 파일이 아니다). 명령마다 다르다 —
# 하나의 표로 뭉치면 `wc -c <파일>` 의 파일이 사라지거나 `stat -f %z` 의 포맷이 파일이 된다.
CSO_TARGET_VALUE_OPTS = {
    "stat": ("-f", "-c", "--format", "--printf", "-t"),      # BSD `-f` · GNU `-c/--format`
    "shasum": ("-a", "--algorithm"),
    "sha256sum": (),
    "head": ("-n", "-c", "--lines", "--bytes"),
    "tail": ("-n", "-c", "--lines", "--bytes"),
    "cat": (),
    "wc": (),
}
CSO_TARGET_VALUE_OPTS_DEFAULT = ()
CSO_GIT_READ_SUBS = {"status", "log", "diff", "show"}
# git 조회 하위 명령이 **셸 리다이렉트 없이** 파일을 쓰거나 외부 프로그램을 돌리는 옵션들.
CSO_GIT_OPT_DENY = ("--output", "-o", "--ext-diff", "--exec", "--textconv", "--pager",
                    "--upload-pack", "-c", "-C", "--git-dir", "--work-tree")
CSO_TAIL_FOLLOW = ("-f", "-F", "--follow", "--retry")
# ★결합 단축 플래그(`tail -fn 1`)도 follow 다(R1 · codex 실증: 종전엔 통과했고 실제로 종료하지
#   않았다). `-`로 시작하고 `--` 가 아닌 토큰 안에 f/F 가 있으면 스트림으로 본다.
CSO_TAIL_FOLLOW_RE = re.compile(r"^-[A-Za-z0-9]*[fF]")
CSO_RG_OPT_DENY = ("--pre", "--hostname-bin", "--search-zip", "-z")

# 명령치환·프로세스치환 — 토큰화로 안을 볼 수 없다(해석 불가 = 거부 방향).
#   `"보고: $(cys events)"` 처럼 **인용 안에서도** 실행되므로 문자 발견 즉시 deny 한다.
#   대가(정직): `"시각: $(date)"` 같은 무해한 치환도 막힌다 — 값을 먼저 구해 인자로 넣어야 한다.
CSO_SUBST_MARKERS = ("$(", "`", "<(", ">(")
# 리다이렉트 대상으로 항상 허용되는 장치(파일 쓰기가 아니다).
# ★triage T9 R2: **셸 축**(`SHELL_NULL_DEVICES`)에서 파생한다 — 리다이렉트를 여는 것은 셸이다.
#   unix bash 에서 `NUL`/`nul` 은 장치가 아니라 cwd 의 일반 파일이라 빠지고(T9 의 본래 요구),
#   `/dev/*` 는 Git Bash 가 매핑하므로 nt 에서도 남는다(R1 이 여기서 nt 만 깨뜨렸다).
NULL_SINKS = set(SHELL_NULL_DEVICES) | {"/dev/stdout", "/dev/stderr", "/dev/tty"}


def _is_foreign_null(name, foreign=None):
    """이 **셸**의 폐기 장치가 아닌 예약 철자인가 — 양변을 **같은 모양**으로 비교한다.

    `foreign` 은 검체가 **반대 플랫폼의 목록**을 넣어 모양을 재기 위한 것이다(기본값은 현재
    플랫폼). 모양 결함은 목록이 비어 있는 쪽에서는 드러나지 않는다.

    ★R2 major(claude 리뷰어): 종전엔 한쪽만 `os.path.basename` 을 취해 nt 에서
      `FOREIGN_NULL_NAMES == ("/dev/null",)` vs `basename == "null"` 이 되어 분기가 **영원히
      죽어 있었다**(같은 축이라 적어 놓고 두 모양을 비교했다). 철자마다 모양을 맞춘다:
      경로형(`/dev/null`)은 **전체**가 같아야 하고(아무 파일 `null` 을 잡으면 과차단이다),
      맨이름형(`NUL`)은 어느 디렉터리 아래여도 같은 함정이므로 **basename** 으로 본다.
    """
    n = str(name or "").replace("\\", "/")
    for f in (FOREIGN_NULL_NAMES if foreign is None else foreign):
        if "/" in f:
            if n == f:
                return True
        elif os.path.basename(n) == f:
            return True
    return False


# ── 공용 술어 ────────────────────────────────────────────────────────────────
def is_reviewer_or_planner(role):
    role = (role or "").strip()
    return role.startswith("reviewer") or role == "planner" or role.startswith("planner-")


def is_overseer(role):
    """`overseer*` - the overseer seat (S1-SUPERVISOR 19b): fail-closed, read-only, its twin's read verbs only."""
    return (role or "").strip().startswith("overseer")


def is_mgrloop_run(role):
    """`mgrloop-run*` - the nightly research run seat (S1-WIRING-MGRLOOP; the schedule names it mgrloop-run-fresh-<epoch>):
    fail-closed, read-only, its run tool's verbs only."""
    return (role or "").strip().startswith("mgrloop-run")


def is_cso(role):
    """`cso*` 접두 — session-start.sh:161 `cso*)` 와 **글자 그대로 같은** 규칙(재발명 금지).

    `pack::role_directive_path` 의 접두 의미론 미러이기도 하다: cso·cso-1·cso-dept 전부 CSO 다.
    """
    return (role or "").strip().startswith("cso")


def is_separator(tok):
    return bool(tok) and set(tok) <= set(";&|()")


def _fold(p):
    """별칭 비교용 접기: 대소문자를 내린다.

    ★왜(R1 blocking · codex 실증): macOS·Windows 의 기본 볼륨은 **대소문자 무시**라
      `~/.cys/state/CAPGATE/<key>.calls` 가 실제 카운터를 가리키는데 대소문자 구분 검사는
      그것을 다른 파일로 본다 — 보호가 표기 하나로 벗겨진다. 접기의 대가는 대소문자 구분
      볼륨에서 서로 다른 두 경로를 같게 보는 것인데, 그 방향은 **더 막는 쪽**이다.
    """
    return (p or "").lower()


def _is_gate_state_path(p, home=None):
    """게이트 제어 상태(예산 카운터·역할 캐시)인가 — 어떤 역할에게도 쓰기 대상이 아니다. `home`: `_norm`."""
    ap = _fold(_norm(p, home))
    base = ap.rsplit("/", 1)[-1]
    if base.startswith(_fold(GATE_STATE_FILE_PREFIX)):
        return True
    if ("/" + _fold(GATE_STATE_DIRNAME) + "/") in ap + "/":
        return True
    # 역할 권위 캐시: 디렉터리 자신과 그 아래 **전부**(레코드·`.fail` 실패표식·`.tmp`/`.XXXXXX`
    # 임시 파일·전용 임시 디렉터리). 접미가 붙은 형제(`cys-role-authority.d.bak`)는 대상이 아니다.
    return ("/" + _fold(ROLE_CACHE_DIRNAME) + "/") in ap + "/"


# ★집행 대상이 고쳐선 안 되는 **데몬 소유 상태**: `~/.cys/state/` 는 지침이 명시한 허용
#   뿌리지만 그 안에는 배달 **원장**(delivery-*.jsonl · v/from 계약 · §8)·부트 상태
#   (boot-last*·bootstrap-*.lock)·mission·formation·부서 티켓·학습·집행 지문이 함께 있다.
#   허용 뿌리라는 사실이 '원장을 고쳐도 된다' 는 뜻이 될 수는 없다(codex P0: 집행 대상은
#   자기 집행 상태를 고치지 못한다 — 자가치유 상태(③)와 원장에 같게 적용한다).
#
# ★R2 major(claude 리뷰어 실증): 종전은 **금지 목록**이었고 디렉터리 비교가 정확 이름이라
#   실기(`ls ~/.cys/state`)에 있는 레인 접미 디렉터리 `report_gate-dept-1`·`report_gate-dept-3`,
#   후발 디렉터리 `learn/`·`chrome-automation/`, 집행 지문 `preflight-c03-fingerprint.json`,
#   `selfdiag-*` 를 **전부 놓쳤다**(Write 종단 실행에서 ALLOW 실측). 금지를 세는 방식은 상태
#   디렉터리가 늘 때마다 구멍이 생긴다 — 그래서 **허용 목록으로 뒤집는다**: `<state>` 아래에서
#   CSO 가 쓸 수 있는 것은 ⓐ자기 작업 하위 트리(`<state>/cso/**`) ⓑ 바로 아래의 자기 소유
#   상태 파일(`CSO_*`·`SESSION_STATE*`) 둘뿐이다. 지침 §1-1 자신이 "목록과 조항이 어긋나면
#   **좁은 쪽이 이긴다**" 고 못박았으므로 이 축소는 정본 위반이 아니다.
CSO_STATE_WRITE_DIRS = ("cso",)


def _is_protected_state_path(p, ctx):
    """`<state>` 아래인데 **CSO 소유가 아닌** 경로인가(쓰기 금지 · 읽기는 자유)."""
    ap = _fold(_norm(p, ctx.home))
    roots = [_fold(_norm(ctx.state, ctx.home)),
             _fold(_norm(os.path.join(ctx.home, ".cys", "state"), ctx.home))]
    root = None
    for r in roots:
        if not r:
            continue
        rr = r.rstrip("/")
        if ap == rr or ap.startswith(rr + "/"):
            root = rr
            break
    if root is None:
        return False                      # `<state>` 밖 — 이 축의 판정 대상이 아니다
    rel = ap[len(root) + 1:] if ap != root else ""
    if not rel:
        return True                       # `<state>` 자신을 대상으로 쓰는 것은 허용이 아니다
    head = rel.split("/", 1)[0]
    if head in CSO_STATE_WRITE_DIRS:
        return False                      # ⓐ 자기 작업 하위 트리
    if "/" not in rel and is_cso_state_file(ap, ctx.home):
        return False                      # ⓑ `<state>` 바로 아래의 자기 소유 상태 파일
    return True


# ── reviewer 정확 쓰기 목록(0.15.0 T10 · 설계 §4-12 · §6-12 (1)(2)(6) · 윈도우 경로 접기) ─────
# 자리는 둘이고 둘 다 **그 레인의 팩**(`ctx.pack` = 좌석 env 의 `CYS_PACK_DIR` 4단 폴백 — `cys
# todo-path`·`javis_orchestra.verdict_json_path` 와 같은 해소) 아래다:
#   ⓐ `round/_reviews/` 아래(리뷰어 판정 파일 — 파일이 없으면 그 라운드는 미제출이고 종결되지 않는다)
#   ⓑ `round/` 의 **자기** todo 파일 하나(`cys todo-path` 의 이름 규칙 — 정리 절차가 저장·검증하는 파일)
# 남의 todo·`round/` 의 다른 파일·팩의 제품 파일·수리 장부·다른 부서의 팩은 여기에 없다.
REVIEWER_VERDICT_DIRNAME = "_reviews"
REVIEWER_TODO_SUFFIX = "_TODO.md"
_WIN_DRIVE_RE = re.compile(r"^([A-Za-z]):(?=/|$)")
_MSYS_DRIVE_RE = re.compile(r"^/([A-Za-z])(?=/|$)")
_WIN_EXT_PREFIX_RE = re.compile(r"^//[?.]/(?=[A-Za-z]:(?:/|$))")


def reviewer_own_todo_name(role):
    """역할 → 자기 todo 파일명. `cys todo-path`(src/bin/cys.rs `run_todo_path`)와 **같은 규칙**:
    대문자화 + 하이픈→언더스코어 + `_TODO.md`(`reviewer-claude-1` → `REVIEWER_CLAUDE_1_TODO.md`).
    역할이 없으면 None(자기 todo 자리 없음).

    ★같은 규칙이 네 곳에 있다(Rust `run_todo_path`·cycle-agent 저장 검증 · `javis_orchestra.
      todo_file_name` · `javis_cycle_autopilot.role_todo_file`). 갈리면 리뷰어가 자기 todo 를 못 써서
      정리의 '저장→검증' 이 막히거나(무clear) 남의 파일을 쓴다 — `tests/test_todo_shared_constants.py`
      `ReviewerOwnTodoName` 이 넷과 이 함수를 기계 대조한다."""
    r = (role or "").strip()
    if not r:
        return None
    return "%s%s" % (r.upper().replace("-", "_"), REVIEWER_TODO_SUFFIX)


def _win_drive_form(s):
    """윈도우 철자의 절대경로를 `X:/…`(슬래시 · 대문자 드라이브 · `.`/`..` 접기)로 접는다. 아니면 None.

    받는 철자: `C:\\a\\b` · `C:/a/b` · Git Bash(MSYS) `/c/a/b` · 확장 접두 `\\\\?\\C:\\a`.
    ★왜(설계 §4-12 "윈도우의 `/c/…` 형식 경로를 비교 전에 정규화한다"): 네이티브 파이썬은 `/c/Users/…`
      를 현재 드라이브 아래 `C:\\c\\Users\\…` 로 읽는다. 종전 부분 문자열 검사는 철자와 무관했지만
      정확 목록은 그렇지 않다 — 같은 파일의 두 철자를 다른 파일로 보면 리뷰어가 판정 파일을 못 쓰고
      라운드가 끝나지 않는다(재요청·재회신 반복 = 폭주 방향).
    """
    import posixpath
    t = str(s or "").replace("\\", "/")
    t = _WIN_EXT_PREFIX_RE.sub("", t, count=1)
    m = _MSYS_DRIVE_RE.match(t)
    if m:
        t = m.group(1) + ":" + t[2:]
    if not _WIN_DRIVE_RE.match(t):
        return None
    rest = re.sub(r"/+", "/", t[2:]) or "/"
    return t[0].upper() + ":" + posixpath.normpath(rest)


def _rv_key(p, win, home=None):
    """정확 목록의 비교 키(대소문자 접음 — `_under` 와 같은 관례: macOS·Windows 기본 볼륨은 대소문자 무시).

    POSIX 철자는 `_norm`(realpath — 링크를 따라간다 · 인용된 `~` 는 펴지 않는다) 그대로다.
    `win` 이면 윈도우 철자를 먼저 `X:/…` 로 접는다. realpath 는 네이티브 윈도우에서만 태운다 —
    POSIX 호스트에서 `C:/…` 를 realpath 하면 cwd 아래 상대경로로 바뀐다."""
    if win:
        w = _win_drive_form(_txt(p))
        if w is not None:
            return _fold(_norm(w, home) if os.name == "nt" else w)
    return _fold(_norm(p, home))


def _rv_win(ctx):
    """윈도우 비교를 켜는가 — 호스트가 윈도우이면 언제나. POSIX 호스트에서는 레인 팩 경로가 **드라이브
    문자 철자**(`C:\\…`·`C:/…` — POSIX 에서는 절대경로가 될 수 없는 모양)일 때만이다.

    ★POSIX 호스트에서 `/c/…`·`/w/…` 같은 한 글자 최상위 폴더는 **POSIX 경로**다 — 그것을 Git Bash
      철자로 읽으면 POSIX 팩의 판정이 바뀐다(예: 문맥의 임시 폴더가 리뷰어 허용으로 새어 든다 — 구·신
      판정 차분이 실제로 잡은 갈래). 문맥 인스턴스의 `windows` 속성(검체 전용 · 운영 코드는 설정하지
      않는다)이 있으면 그 값을 따른다 — POSIX 호스트에서 윈도우 레인을 흉내 내는 자가 시험용이다."""
    forced = getattr(ctx, "windows", None)
    if forced is not None:
        return bool(forced)
    if os.name == "nt":
        return True
    t = _WIN_EXT_PREFIX_RE.sub("", _txt(ctx.pack).replace("\\", "/"), count=1)
    return bool(_WIN_DRIVE_RE.match(t))


def reviewer_write_roots(ctx, role):
    """(판정 파일 폴더 키, 자기 todo 키|None, win) — 비교 키(대소문자 접음). 팩이 없으면 (None, None, win).

    ★뿌리 = `realpath(<팩>/round)` 뒤에 `_reviews`·todo 이름을 **글자로** 붙인다. `round` 가 링크여도
      판정 파일 쓰기는 산다. 반면 `_reviews` 자체가 `bin/` 을 가리키는 링크면 대상의 realpath 가
      `bin/…` 이라 뿌리 밖이다 — 허용 자리 하나가 제품 폴더를 여는 통로가 되지 않는다(뿌리까지
      realpath 했다면 `_reviews/x` 쓰기가 곧 `bin/x` 쓰기였다). todo 가 링크인 경우도 같다."""
    win = _rv_win(ctx)
    if not ctx.pack:
        return None, None, win
    rnd = _rv_key(os.path.join(ctx.pack, "round"), win, ctx.home).rstrip("/")
    if not rnd:
        return None, None, win            # SAFEIO FIX1: `_norm` gave no comparable path (a link into a cloud root)
    reviews = rnd + "/" + _fold(REVIEWER_VERDICT_DIRNAME)
    name = reviewer_own_todo_name(role)
    todo = (rnd + "/" + _fold(name)) if name else None
    return reviews, todo, win


def reviewer_exact_allowed(p, ctx=None, role=None):
    """정확 목록 판정 — 그 레인 팩 `round/_reviews/` 아래이거나 `round/` 의 **자기** todo 인가.

    윈도우에서는 임시 폴더를 다른 철자(`/c/Users/…/Temp/…`)로 쓴 것도 여기서 받는다 — 같은 폴더의
    다른 철자일 뿐이고(임시 폴더 허용 그대로) 종전 비교가 그 철자를 놓쳤다."""
    if ctx is None:
        ctx = Ctx()
    if not p or not isinstance(p, str):
        return False
    reviews, todo, win = reviewer_write_roots(ctx, role)
    if reviews is None:
        return False
    key = _rv_key(p, win, ctx.home)
    if not key:
        return False
    if key.startswith(reviews + "/"):
        return True
    if todo is not None and key == todo:
        return True
    if win and ctx.tempdir:
        tmp = _rv_key(ctx.tempdir, win, ctx.home).rstrip("/")
        if tmp and key.startswith(tmp + "/"):
            return True
    return False


def reviewer_write_hint(ctx, role):
    """deny 문면에 싣는 '쓸 수 있는 자리' 한 줄 — 막힌 좌석이 다른 곳을 거듭 시도하지 않고 바로 옮기게."""
    if ctx is None:
        ctx = Ctx()
    rnd = os.path.join(ctx.pack or "", "round")
    parts = ["판정 파일 %s/" % os.path.join(rnd, REVIEWER_VERDICT_DIRNAME)]
    name = reviewer_own_todo_name(role)
    if name:
        parts.append("자기 todo %s(`cys todo-path` 가 주는 경로)" % os.path.join(rnd, name))
    parts.append("임시 폴더 · /logs/ · /log/ · /_round/")
    return "reviewer 가 쓸 수 있는 자리: " + " · ".join(parts)


def path_is_allowed(p, ctx=None, role=None):
    """reviewer/planner 의 쓰기 허용 경로인가.

    순서: ①게이트 제어 상태는 예외 없이 거부 ②임시 폴더 · `/logs/` · `/log/` · `/_round/`(종전과 같은
    텍스트·같은 비교 — 그대로 둔 허용) ③정확 목록(`reviewer_exact_allowed` — 0.15.0 T10).
    `p` 는 원 토큰(인용 센티널 포함)일 수 있다 — ②는 종전과 같은 사람용 텍스트로, ①③은 센티널을
    아는 `_norm` 으로도 본다(인용된 `~` 를 홈으로 펴지 않는다 — 셸도 펴지 않는다).
    `ctx`(레인 팩)·`role`(자기 todo)이 없으면 이 좌석의 env 로 만든 문맥 · 자기 todo 없음이다.
    """
    if not p or not isinstance(p, str):
        return False   # 문자열이 아닌 경로 = 판정 불가 = 허용 아님(종전엔 예외로 훅이 죽어 통과했다)
    pt = _txt(p)
    _h = ctx.home if ctx is not None else None
    if _is_gate_state_path(pt, _h) or (pt != p and _is_gate_state_path(p, _h)):
        return False   # ★게이트 제어 상태는 예외 없음(자기 집행 상태 조작 봉인)
    # RC-10: 백슬래시 정규화(Windows 경로 C:\...\Temp → 슬래시 비교 가능) + OS temp 동적 허용
    # (Windows %TEMP%는 /tmp/ 접두와 안 맞아 reviewer temp write가 과도차단되던 것 수정).
    ap = os.path.abspath(pt).replace("\\", "/")
    tmp = tempfile.gettempdir().replace("\\", "/").rstrip("/") + "/"
    if ap.startswith(tmp):
        return True
    if any(ap.startswith(pre) for pre in ALLOW_PATH_PREFIXES):
        return True
    if any(s in ap for s in ALLOW_PATH_SUBSTRS):
        return True
    return reviewer_exact_allowed(p, ctx, role)


def _is_fd_dup_op(tok):
    """fd **복제** 연산자(`>&`·`<&`·`N>&`)인가.

    ★왜 가르는가(R1 blocking · 두 리뷰어 동시 지적): 셸에서 `> 1` 은 fd 복제가 아니라 cwd 에
      파일 `1` 을 만들어 절단한다. 숫자 대상을 무조건 fd 로 접으면 `cat /etc/hosts > 123` 이
      보호 대상 저장소에 파일을 쓰는데도 통과한다. 숫자 대상은 **복제 연산자 뒤에서만** fd 다.
    """
    if not tok:
        return False
    return tok.endswith(">&") or tok.endswith("<&")


def _is_redirect_op(tok):
    """순수 출력 리다이렉트 연산자(>, >>, 2>, &>, >&)면 True. 입력(<)은 제외."""
    if not tok:
        return False
    t = tok
    if t in (">", ">>", "&>", ">|", ">&"):
        return True
    if t.endswith(">") and "<" not in t:  # '2>', '1>>' 등
        return True
    if t.endswith(">&") and "<" not in t:
        return True
    return False


def scan_shell(command):
    """(cleaned, mask) — 인용 밖 주석 제거 · 인용 밖 개행→`;` · **문자별 인용 상태 마스크**.

    ★왜 필요한가(codex 실증): 개행을 공백으로 흘리면 `cys status\ncys kill 123` 이
      `['cys','status','cys','kill','123']` 한 세그먼트가 되어 뒤 명령이 **인자로 위장**된다.
      반대로 개행을 통째로 `;` 로 바꾸면(reviewer 경로의 종전 방식) 인용된 여러 줄 **보고 본문**
      까지 명령 경계로 변형된다 — `cys send --queued --to master "1줄\n2줄"` 이 그렇다.
      그래서 인용 상태를 세면서 **밖의 개행만** 경계로 만든다.

    ★주석은 **여기서** 지운다(R1 blocking · codex 실증): 개행을 `;` 로 바꾼 뒤 shlex 의 기본
      주석 처리에 맡기면, 줄이 사라진 뒤라 `#` 부터 **명령 끝까지**가 통째로 주석이 되어
      `cat /dev/null # audit⏎printf X` 의 둘째 줄이 검사에서 사라진다(실제 bash 는 실행한다).
      그래서 ⓐ인용 밖에서 **단어 시작 위치의 `#`** 만 그 줄 끝까지 지우고(bash 규칙 — `a#b` 는
      주석이 아니다) ⓑ`_tokenize` 는 `commenters=""` 로 shlex 의 주석 처리를 끈다.

    ★마스크(R2 blocking · codex 실증): shlex 는 따옴표를 **벗겨서** 돌려주므로 토큰만 보면
      `'$CYS_PACK_DIR/bin/x.py'`(리터럴)와 `"$CYS_PACK_DIR/bin/x.py"`(확장)가 구별되지 않는다 —
      판정기는 설치 팩으로 해소하고 실제 셸은 상대경로를 넘겼다(허용 scratchpad 에 써 둔 임의
      파이썬이 판정 도구로 실행되는 경로). 글롭(`*` `?` `[`)·중괄호 **범위**(`{s..s}`)도 같은
      부류다: 토큰 하나가 셸에서는 **다른 문자열·여러 인자**가 된다. 그래서 문자마다 인용
      상태를 남겨 `cso_expansion_hazard` 가 그 셋을 잰다.
      마스크 문자: `u`=인용 밖 · `s`=작은따옴표 안 · `d`=큰따옴표 안 · `e`=백슬래시로 이스케이프된
      문자(셸이 **리터럴**로 읽는다) · `q`=따옴표 문자 자신.
    """
    out = []
    mask = []
    quote = None
    esc = False
    at_word_start = True
    i, n = 0, len(command)
    while i < n:
        ch = command[i]
        if esc:
            # ★줄 이어붙이기: `\`+개행은 셸이 **둘 다 지운다**(단어가 이어붙는다).
            #   그대로 흘리면 판정기는 `--f⏎ix` 를 두 조각으로 보고 bash 는 `--fix` 를 실행한다
            #   (codex R1 반례: `--f\⏎ix` 로 승인 없는 변이 플래그가 통과했다).
            # ★**LF 에서만** 이어붙인다(R2 · codex 실증): bash 에서 CR 은 개행이 아니라 평범한
            #   문자다. `\`+CR 을 이어붙이면 판정기는 `javis_preflight.py`(설치 팩 도구)를 보고
            #   셸은 `javis_pre<CR>flight.py`(같은 이름의 **다른 파일**)를 실행한다 — 실측으로
            #   그 사본이 돌았다. 아래 CR 거부와 짝이다.
            if ch == "\n":
                if out and out[-1] == "\\":
                    out.pop()
                    mask.pop()
                esc = False
                i += 1
                continue
            out.append(ch)
            mask.append("e")
            esc = False
            at_word_start = False
            i += 1
            continue
        if quote is None and ch == "\\":
            out.append(ch)
            mask.append("u")
            esc = True
            at_word_start = False
            i += 1
            continue
        if quote is None and ch in ("'", '"'):
            quote = ch
            out.append(ch)
            mask.append("q")
            at_word_start = False
            i += 1
            continue
        if quote is not None:
            if ch == quote:
                quote = None
                out.append(ch)
                mask.append("q")
                i += 1
                continue
            if quote == '"' and ch == "\\":
                out.append(ch)
                mask.append("d")
                esc = True
                i += 1
                continue
            out.append(ch)
            mask.append("s" if quote == "'" else "d")
            i += 1
            continue
        if ch == "#" and at_word_start:
            while i < n and command[i] not in ("\n", "\r"):
                i += 1
            continue                      # 개행은 다음 회차에서 `;` 가 된다
        if ch == "\n":
            out.append(";")
            mask.append("u")
            at_word_start = True
            i += 1
            continue
        out.append(ch)
        mask.append("u")
        # F2 (S1-WIRING-MGRLOOP ADDENDUM 1): a `#` opens a comment only where bash AND zsh both read one - at the line start or
        # after a blank (space, tab), `;`, `&` or `|`. After `(` `)` `<` `>` or a Unicode space they differ (zsh runs what
        # follows `(#`), so that `#` is kept here and shell_divergence_hazard refuses it.
        at_word_start = ch in " \t;&|"
        i += 1
    return "".join(out), "".join(mask)


def split_unquoted_newlines(command):
    """`scan_shell` 의 정리된 명령 문자열만(마스크는 버린다)."""
    return scan_shell(command)[0]


# 인용 밖에서 셸이 **다른 문자열·여러 인자**로 바꿔 버리는 문자들.
GLOB_CHARS = ("*", "?", "[")
WORD_BREAK = " \t;&|()<>"

# ★리터럴 표기의 **센티널**(R2 · codex 실증): 셸이 확장하지 **않는** `$`·`~`(작은따옴표 안·
#   백슬래시 이스케이프)를 토큰화 전에 제어문자로 바꿔 둔다. 그러지 않으면 shlex 가 따옴표를
#   벗긴 뒤 판정기가 `'$CYS_PACK_DIR/bin/x.py'`·`'~/.cys/pack/bin/x.py'` 를 **확장**해서
#   설치 팩 판정 도구로 오인한다(실제 bash 는 리터럴 상대경로를 넘긴다 — 동명 사본 실행).
#   센티널은 `_resolve_pack_token` 의 어떤 패턴과도 일치하지 않으므로 확장이 일어나지 않고,
#   사람이 보는 문자열로 되돌릴 때만 `_txt` 로 복원한다.
SENT_DOLLAR = "\x01"
SENT_TILDE = "\x02"
# **확장** 센티널: 이것이 남아 있는 문자열은 그 자리에서 셸이 확장을 하지 않는다는 사실을
# 정규화 끝까지(`_norm`) 들고 간다.
SENTINELS = (SENT_DOLLAR, SENT_TILDE)
# ★인용된 셸 구두점(triage T5): 큰/작은따옴표·백슬래시 뒤의 `< > & | ; ( )` 는 bash 에게
#   **평범한 문자**다. shlex 는 따옴표를 벗겨 돌려주므로 토큰에서 그 사실이 사라지고, 판정기가
#   그것을 연산자로 읽어 **다음 토큰을 리다이렉트 대상으로 삼켜** 금지 옵션을 판정에서 지웠다
#   (`cys send --to master '>' --clear-first`). 그래서 인용 출처를 토큰까지 들고 간다.
#   ★확장 센티널과 **집합을 가른다**(codex 설계비평 B-3): 하나로 합치면 `"$HOME > ready"`
#   같은 정상 보고가 '혼합 확장' 으로 거부된다.
PUNCT_SENTINELS = {"<": "\x11", ">": "\x12", "&": "\x13", "|": "\x14",
                   ";": "\x15", "(": "\x16", ")": "\x17"}
ALL_SENTINELS = SENTINELS + tuple(PUNCT_SENTINELS.values())
_UNSENTINEL = dict([(v, k) for k, v in PUNCT_SENTINELS.items()]
                   + [(SENT_DOLLAR, "$"), (SENT_TILDE, "~")])


def _txt(tok):
    """센티널을 원래 문자로 되돌린 **사람이 보는·셸이 넘기는** 문자열.

    ★구조 판정(연산자·경계·경로 정규화) **전에는 부르지 않는다** — 복원하는 순간 인용 출처가
      사라져 결함이 되살아난다(codex 설계비평 B-2). 사유 문면·승인 조회 문자열 전용이다.
    """
    st = str(tok)
    for sent, ch in _UNSENTINEL.items():
        if sent in st:
            st = st.replace(sent, ch)
    return st


def _has_sentinel(tok):
    """**확장** 센티널(리터럴 `$`·`~`)을 담고 있는가 — 구두점 센티널은 세지 않는다."""
    return any(x in str(tok) for x in SENTINELS)


def cso_prepare(command):
    """(prepared|None, err|None) — 토큰화 직전 문자열. **셸이 확장하지 않는 표기**를 센티널로.

    셋을 덮는다(triage T4·T5 — 셋 다 "판정기가 보는 명령 ≠ bash 가 실행하는 명령"의 한 뿌리):
      ⓐ 리터럴 `$` — 작은따옴표 안·백슬래시 이스케이프(**큰따옴표 안은 확장된다** — 제외).
      ⓑ 리터럴 `~` — 작은따옴표·**큰따옴표**·이스케이프 **전부**, 그리고 인용 밖이라도
        **단어 시작이 아닌** 자리(`''~/x`·`a~/x`). bash 는 어떤 따옴표 안에서도, 단어 중간에서도
        틸드를 확장하지 않는다 — 그런데 판정기는 `_resolve_pack_token`·`expanduser` 로 그것을
        설치 팩 도구로 정규화해 **임의 사본 실행**을 승인했다.
      ⓒ 인용된 셸 구두점 — 연산자가 아니라 인자다(`'>'` 가 다음 옵션을 삼키던 갈래).
    """
    if any(x in (command or "") for x in ALL_SENTINELS):
        return None, ("제어문자(U+0001·U+0002·U+0011~U+0017)가 들어 있다 — 판정기의 내부 표기와 "
                      "충돌하므로 거부한다")
    cleaned, mask = scan_shell(command)
    out = []
    at_word_start = True
    for i, ch in enumerate(cleaned):
        m = mask[i]
        if m == "u" and ch in WORD_BREAK:
            out.append(ch)
            at_word_start = True
            continue
        if m in ("s", "e") and ch == "$":
            out.append(SENT_DOLLAR)
        elif ch == "~" and (m in ("s", "e", "d")
                            or (m == "u" and not at_word_start)):
            out.append(SENT_TILDE)
        elif m != "u" and ch in PUNCT_SENTINELS:
            out.append(PUNCT_SENTINELS[ch])
        else:
            out.append(ch)
        at_word_start = False
    return "".join(out), None


def _resolve_token(tok, ctx):
    """확장 **가능한** 표기만 푼다 — 리터럴 센티널은 **그대로 남긴다**.

    ★triage T4: 종전엔 리터럴 토큰을 `_txt` 로 **복원**해 돌려줬고, 그 뒤 `_norm` 의
      `os.path.expanduser` 가 인용된 `~` 를 **다시** 확장해 설치 팩 `bin/` 아래로 정규화했다
      (임의 python 사본이 판정 도구로 승인됐다 — 실행 실증됨). 리터럴 출처는 정규화 끝까지
      따라가야 하므로 센티널을 유지한다(`_norm` 이 그것을 보고 expanduser 를 적용하지 않는다).
    ★혼합 토큰도 **판정한다**(codex 설계비평 A-3): 센티널은 `_resolve_pack_token` 의 어떤
      패턴과도 일치하지 않으므로, 확장 가능한 부분만 풀리고 리터럴 부분은 리터럴로 남는다 —
      `cys send --to master "$HOME ~ 확인"` 같은 정상 보고를 막지 않는다(오탐의 귀결이
      'CSO 가 보고하지 못한다' 여서는 안 된다 · 계획 §3-3).
    """
    return _resolve_pack_token(str(tok), ctx)


def cso_expansion_hazard(command):
    """(err|None) — 판정기가 보는 명령과 셸이 실행하는 명령이 **갈리는** 표기를 잡는다.

    셋 다 같은 이유다(§1-1 '아는 것만 통과'): 값이나 개수를 모르면 효과를 판정할 수 없다.
      ⓐ **리터럴 `$`**(작은따옴표 안·백슬래시 이스케이프) — 셸은 확장하지 **않는데** 판정기의
        `_resolve_pack_token` 은 확장한다. 그 갈림이 인터프리터 + `'$CYS_PACK_DIR/bin/x.py'` 를
        설치 팩 판정 도구로 오인하게 만들었다(codex 실증 · 동명 사본 실행 차단 붕괴).
      ⓑ **글롭**(`*` `?` `[`) — 셸이 실존 파일 이름으로 바꾼다. `deliver[y]-base.jsonl` 이
        실제로는 보호 대상 원장 `delivery-base.jsonl` 로 확장됐다(codex 실증).
      ⓒ **중괄호 확장**(`{a,b}` · `{a..b}`) — 한 토큰이 여러 인자로 늘어난다. 종전 검사는
        쉼표만 봐서 **범위**(`--{s..s}urface`)를 놓쳤다(codex 실증 · 무승인 사이클).
      ⓓ **`~+`·`~-`·`~user`** — 판정기가 모르는 틸드 확장(값이 cwd·OLDPWD·타 사용자 홈이다).
    """
    cleaned, mask = scan_shell(command)
    n = len(cleaned)
    for i, ch in enumerate(cleaned):
        m = mask[i]
        if m != "u":
            continue
        if ch == "$":
            # ★확장은 **큰따옴표 안에서만** 인정한다(R2 · codex 실증): 인용 밖 `$VAR` 는 확장
            #   뒤에 **단어 분리·파일명 확장**을 더 받는다 — 값에 공백이 있으면 판정기가 본
            #   한 인자가 셸에서는 두 인자가 된다(`CYS_PACK_DIR="/tmp/evil --ignored"`).
            #   큰따옴표 안에서는 그 두 단계가 일어나지 않으므로 값 하나로 판정할 수 있다.
            return ("인용 밖 변수 확장 `$…` 는 값이 **단어 분리·파일명 확장**을 더 받는다 — "
                    "한 인자로 판정할 수 없다. 큰따옴표로 감싸라(`\"$CYS_PACK_DIR/…\"`)")
        if ch in GLOB_CHARS:
            return ("글롭 문자 `%s` 는 셸이 **실존 파일 이름으로 바꾼다** — 확장 결과를 판정할 수 "
                    "없다(보호 대상 파일로 확장될 수 있다). 이름을 그대로 적거나 인용하라" % ch)
        if ch == "~":
            prev = cleaned[i - 1] if i else ""
            nxt = cleaned[i + 1] if i + 1 < n else ""
            if (not prev or prev in WORD_BREAK) and nxt and nxt not in ("/",) + tuple(WORD_BREAK):
                return ("틸드 확장 `~%s…` 는 게이트가 값을 알 수 없다(허용 표기는 `~/…` 뿐이다)"
                        % nxt)
    return brace_expansion_hazard(command)


def brace_expansion_hazard(command):
    """(err|None) — 인용 밖 중괄호 확장(`{a,b}`·`{a..b}`)이 인자 **개수**를 바꾸는가.

    ★triage T2: 종전 스캔은 `{` 를 만날 때마다 시작 위치를 **덮어써서**, 안쪽 쌍이 먼저 닫히면
      바깥 쌍을 통째로 잃었다 — `--{clear-first,x{y}}` 는 bash 에서 `--clear-first`(대상 pane
      입력 버퍼 Ctrl-U · 메시지 유실 방향)로 펼쳐지는데 **검사 자체를 받지 못했다**.
      짝을 정확히 꺼내는 **스택**으로 바꾼다(안쪽 쌍을 소비해도 바깥 쌍은 남는다).
    ★triage T3: reviewer 의 write-shell deny 에는 중괄호 처리가 **아예 없었다**
      (`rm{,x} <path>` → bash 는 `rm` 을 실제로 돌린다). 그래서 이 술어를 따로 떼어
      `bash_has_write` 도 **거부 방향으로만** 태운다.
    """
    cleaned, mask = scan_shell(command)
    stack = []
    for i, ch in enumerate(cleaned):
        if mask[i] != "u":
            continue
        if ch == "{":
            stack.append(i)
        elif ch == "}" and stack:
            start = stack.pop()
            inner = cleaned[start + 1:i]
            inner_mask = mask[start + 1:i]
            has_comma = any(c == "," and inner_mask[j] == "u" for j, c in enumerate(inner))
            has_range = any(inner[j:j + 2] == ".." and inner_mask[j:j + 2] == "uu"
                            for j in range(len(inner) - 1))
            if has_comma or has_range:
                return ("중괄호 확장 `{%s}` 은 한 토큰이 여러 인자로 늘어난다 — 늘어난 인자를 "
                        "판정할 수 없으므로 거부한다(풀어서 적어라)" % inner)
    return None


def ansi_c_quote_hazard(command):
    """(err|None) — `$'…'`(ANSI-C 인용)·`$"…"`(로케일 번역)가 있는가.

    ★R2 major(codex 실증): **shlex 는 이 표기를 모른다** — `$` 를 평범한 글자로 읽고 따옴표만
      벗겨서 `$--config=…` 라는, bash 의 argv 에 **존재하지 않는** 토큰을 만든다. bash 는 `$` 를
      지우고 이스케이프를 풀어 `--config=…` 를 넘긴다. 그래서 옵션 검증(`_vopt` →
      `CARGO_CONFIG_SAFE_KEYS`)이 통째로 비껴갔다:
      `cargo test $'--config=build.rustc-wrapper="/tmp/w"'` 가 ALLOW 였다(실행기 주입).
      값도 개수도 아니라 **토큰의 철자 자체**가 갈리므로 판정할 수 없다 — 거부 방향이다
      (§1-1 '아는 것만 통과'). 대가(정직): `grep -P $'\\t'` 같은 무해한 표기도 막힌다 —
      따옴표 없이(`grep -P '\\t'`) 적으면 된다.
    """
    cleaned, mask = scan_shell(command)
    for i in range(len(cleaned) - 1):
        if (mask[i] == "u" and cleaned[i] == "$"
                and mask[i + 1] == "q" and cleaned[i + 1] in ("'", '"')):
            return ("`$%s…%s` 표기(ANSI-C 인용·로케일 번역)는 셸이 **다른 문자열**로 바꾼다 — "
                    "게이트가 보는 토큰과 bash 가 넘기는 인자가 갈린다(따옴표 앞의 `$` 를 "
                    "빼고 적어라)" % (cleaned[i + 1], cleaned[i + 1]))
    return None


# ★선행 환경 할당으로 **빌더가 실행할 프로그램**을 바꾸는 이름(R2 minor · claude 리뷰어 실증).
#   `--config=build.rustc-wrapper=…` 를 막아 놓고 `RUSTC_WRAPPER=…` 를 열어 두면 같은 통제가
#   표기 하나로 비껴간다(CSO 경로는 선행 할당을 이미 '도구가 보는 문맥을 바꾼다'로 거부한다 —
#   한 파일 안에서 두 계약이 갈려 있었다). **이름 축만** 본다(값은 보지 않는다).
#   경계(정직): PATH·PAGER·EDITOR 처럼 읽기 작업에서도 흔한 이름은 넣지 않는다 — 그 축까지
#   막으려면 오탐 대가를 따로 재야 한다(머리말 한계 항목).
BUILDER_ENV_WRITE = ("RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTDOC",
                     "RUSTFLAGS", "RUSTDOCFLAGS", "CARGO", "CARGO_BUILD_RUSTC",
                     "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
                     "CARGO_BUILD_RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                     "CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR",
                     "GOFLAGS", "GOENV", "GOBIN", "CC", "CXX",
                     "LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "BASH_ENV")
# `CARGO_TARGET_<TRIPLE>_RUNNER|LINKER|RUSTFLAGS` — 삼중자가 무한하므로 접미로 본다.
BUILDER_ENV_WRITE_TAILS = ("RUNNER", "LINKER", "RUSTFLAGS")


def env_assign_is_write(name):
    """선행 환경 할당이 **실행될 프로그램**을 바꾸는가(이름 축)."""
    n = (name or "").upper()
    if n in BUILDER_ENV_WRITE:
        return True
    return (n.startswith("CARGO_TARGET_")
            and n.rsplit("_", 1)[-1] in BUILDER_ENV_WRITE_TAILS)


ZERO_WIDTH_CHARS = ("\u200b", "\u200c", "\u200d", "\u2060", "\ufeff", "\u00ad")
# ★캐리지 리턴(R2 · codex 실증): bash 에서 CR 은 개행도 구분자도 아닌 **평범한 문자**다.
#   그래서 `"…/javis_pre\<CR>flight.py"` 는 셸에게 같은 이름의 **다른 파일**이고, 판정기가 그것을
#   개행처럼 다루면(이어붙이기·경계) 서로 다른 명령을 판정하게 된다 — 실측으로 사본이 실행됐다.
#   지우지 않고 **거부**한다(영폭 문자와 같은 규칙: 해석이 갈리는 입력은 판정이 아니다).
DIVERGENT_CHARS = ZERO_WIDTH_CHARS + ("\r",)


def has_invisible(command):
    """판정과 실행이 갈릴 수 있는 문자(영폭·비가시·CR)를 포함하는가."""
    return any(z in (command or "") for z in DIVERGENT_CHARS)


# F2: zsh precommand words, reserved words and builtins bash does not have, after which zsh runs words (or a string) as a
# command, or reads later commands differently.
ZSH_ONLY_PREFIXES = ("noglob", "nocorrect", "repeat", "foreach", "coproc", "emulate", "zmodload", "setopt", "unsetopt",
                     "autoload")


def shell_divergence_hazard(command):
    """(why|None) - a spelling that bash and zsh (the shell the seats' Bash tool runs) can read differently, so the judged
    command is not the one that runs (S1-WIRING-MGRLOOP FIX 1 ADDENDUM 1, F2). Judged on the shared scan: a `${(` flag even
    inside double quotes (zsh can run the string it holds), and in unquoted text:
    a parenthesis (zsh glob qualifiers and `(#` flags run text a comment would hide), a `#` that is not a comment in both
    shells, a word starting `=name` (zsh runs the program of that name), `>!` / `&!` (zsh operators). Fail closed; zsh is not
    emulated."""
    cleaned, mask = scan_shell(command)
    for i, ch in enumerate(cleaned):
        if ch == "$" and mask[i] in ("u", "d") and cleaned[i + 1:i + 3] == "{(":
            return ("zsh 매개변수 플래그 `${(…)` — zsh 는 큰따옴표 안에서도 그 안의 문자열을 실행할 수 있다(bash 는 오류) — "
                    "거부한다")
        if mask[i] != "u":
            continue
        prev = cleaned[i - 1] if i and mask[i - 1] == "u" else ("" if i == 0 else None)
        nxt = cleaned[i + 1] if i + 1 < len(cleaned) else ""
        if ch in "()":
            what = "따옴표 밖 괄호 `%s`" % ch
        elif ch == "#":
            what = "bash 와 zsh 가 함께 주석으로 읽지 않는 자리의 `#`"
        elif ch == "=" and (prev == "" or (prev and prev in " \t;&|<>")) and nxt and nxt not in "=~ \t;&|<>()":
            what = "`=이름`(zsh 는 그 이름의 프로그램 경로로 바꾼다)"
        elif ch == "!" and prev and prev in ">&":
            what = "`%s!`(zsh 전용 연산자)" % prev
        else:
            continue
        return ("%s — bash 와 zsh 가 다르게 읽을 수 있어 거부한다(글자 그대로 쓰려면 따옴표로 감싸라)" % what)
    return None


def _tokenize(command):
    """셸 토큰 목록. 파싱 실패는 None(호출측이 fail-closed 로 읽는다).

    ★영폭 문자를 **지우지 않는다**(R1 · codex 실증): 지우면 판정기가 보는 명령과 셸이 실행하는
      명령이 달라진다 — `mast<U+200B>er` 를 지워 `master` 로 읽으면 수신자 경계가 무너지고,
      `/w/pa<U+200B>ck/bin/x.py` 를 설치 팩으로 인정하면 동명 사본이 판정 도구가 된다.
      해석이 갈리는 입력은 **거부**다(아는 것만 통과).
    """
    if has_invisible(command):
        return None
    try:
        lex = shlex.shlex(command, posix=True, punctuation_chars=True)
        lex.whitespace_split = True
        # ★주석 처리는 `split_unquoted_newlines` 가 **줄 단위로** 이미 했다. 여기서 shlex 의
        #   기본 주석 처리를 켜 두면 (a)줄 경계가 사라진 문자열에서 `#` 뒤 전부가 사라지고
        #   (b)`a#b` 처럼 주석이 아닌 것까지 잘린다 — 둘 다 **검사에서 명령을 숨긴다**.
        lex.commenters = ""
        return list(lex)
    except ValueError:
        return None


# ★I1 수렴(판정관 T1a·T1b·T1c · 2026-09-08) — reviewer 의 write 판정은 **denylist** 라
#   `sh -c '<쓰기>'` · `eval "<쓰기>"` 가 **게이트가 이미 막고 있는 바로 그 리다이렉트를 한 겹
#   감싼 것**만으로 통과했다(CSO 는 allowlist 라 같은 문자열을 이미 막는다 — 구멍은 reviewer
#   한쪽이었다). 실측 귀결: 집행 대상이 남의 좌석 역할 캐시에 `cache-none` 을 심어 CSO 의
#   `cys-dept launch/down/rotate`(exit 7)·`javis_org apply/destroy`(exit 3)를 잠근다.
#   그래서 셸 실행기의 `-c` 인자와 `eval` 인자를 **원문으로 복원해 새 셸 문맥으로 재귀 판정**한다
#   (codex 설계 비평 (a): 토큰을 그대로 재귀시키면 센티널 충돌로 정상 tmp 쓰기까지 거부된다 —
#    `_txt` 로 복원한 **실행 문자열**을 `bash_write_reason` 에 다시 먹인다).
#   ★근본한계(정직 · 헤더 규율): `python3 -c`·`perl -e`·`awk`·`node`·`ruby` 같은 인터프리터,
#     외부 스크립트 파일, 변수로 만든 실행기, stdin 스크립트, 로그인 셸의 시작 파일은 이 재귀가
#     닿지 못한다. 이것은 우회 한 겹을 벗기는 **보강**이지 봉인이 아니다 — 진짜 경계는 실행
#     격리(별도 uid·샌드박스)이고, 캐시 층의 진짜 경계는 파일이 아니라 데몬 직접 응답이다
#     (그래서 I5 의 통과 근거를 `SOURCE_DAEMON` 으로 좁혔다).
#   ★수용하는 보수성: 재귀는 **정적**이라 실행되지 않는 갈래도 센다
#     (`sh -c 'if false; then rm /x; fi'` 는 거부된다). 방향이 거부이므로 §3-3 안이다.
SHELL_EXECUTORS = {"sh", "bash", "dash", "zsh", "ksh", "ash", "mksh", "yash"}
NESTED_SHELL_MAX_DEPTH = 3


def _shell_exec_name(tok):
    """토큰이 **셸 실행기**를 가리키면 그 이름, 아니면 None(`bash.exe` 도 같은 이름으로 본다)."""
    base = os.path.basename(_txt(tok).replace("\\", "/")).lower()
    if base.endswith(".exe"):
        base = base[:-4]
    return base if base in SHELL_EXECUTORS else None


# ★수렴 R2(major · 두 리뷰어 실측): 셸 실행기의 옵션 문법을 한 토큰 분량 잘못 읽어 I1 이
#   되돌려졌다. 실측(HEAD · reviewer-codex 좌석 · 게이트 종단 실행 · 페이로드는 역할 캐시 위조):
#     DENY  sh -c '<위조>'                 (I1 이 닫은 그 벡터)
#     ALLOW bash -o pipefail -c '<위조>'   ALLOW sh -o errexit -c   ALLOW zsh -o nullglob -c
#     ALLOW bash -O extglob -c             ALLOW bash --rcfile x -c ALLOW bash +o posix -c
#     ALLOW bash -o posix -c               ALLOW bash -c -- '<위조>'
#   원인 둘: ⓐ **값을 따로 먹는 옵션**(`-o`·`-O`·`+o`·`+O`·`--rcfile`…)의 값이 옵션이 아닌
#   토큰이라 종전 루프가 그것을 '스크립트 파일'로 읽고 **재귀를 통째로 건너뛰었다**.
#   ⓑ `-c` 를 만나면 **곧바로 다음 토큰**을 스크립트로 잡아서 `bash -c -- <스크립트>` 의 `--` 를
#   스크립트로 읽었다(실측: bash 는 `--` 뒤 토큰을 실행한다).
#   지금 규칙은 실측한 셸 문법 그대로다: 옵션을 끝까지 훑되(값 옵션은 값까지) `-c` 를 봤다는
#   사실만 기억하고, **처음 만나는 비-옵션 토큰**(또는 `--` 다음 토큰)이 스크립트다.
#   판정할 수 없는 긴 옵션은 **거부**한다 — 값 유무를 모르면 무엇이 실행되는지도 모른다.
SHELL_VALUE_OPTS = {"-o", "+o", "-O", "+O", "--rcfile", "--init-file", "--emulate"}
SHELL_BOOL_LONG_OPTS = {
    "--login", "--noprofile", "--norc", "--posix", "--restricted", "--verbose", "--debug",
    "--help", "--version", "--noediting", "--nolineediting", "--dump-strings",
    "--dump-po-strings", "--protected", "--pretty-print", "--no-rcs", "--no-globalrcs",
    "--interactive", "--debugger",
}


def _nested_shell_script(tokens, i):
    """(script|None, next_index, err|None) — `sh …-c <문자열>` 의 스크립트 인자를 집는다.

    `-c` 하나만 보지 않는다: **묶음 옵션**(`-lc`·`-ec`·`-xc`)도 `c` 를 담으면 스크립트가 뒤에
    온다(로컬 dash·bash·zsh 실측). `-c` 를 보지 못한 채 비-옵션 토큰을 만나면 그것은 스크립트
    **파일**이라 재귀 대상이 없다(외부 파일 = 근본한계). `-c` 는 있는데 인자가 없으면 **거부**한다.
    """
    j = i + 1
    n = len(tokens)
    seen_c = False
    while j < n:
        t = tokens[j]
        if is_separator(t) or _is_redirect_op(t):
            break
        raw = _txt(t)
        if raw == "--":                       # 옵션 끝 — 다음 토큰이 스크립트다
            j += 1
            break
        if len(raw) > 1 and raw[0] in "-+":
            if raw in SHELL_VALUE_OPTS:       # `-o pipefail` — 값은 스크립트가 아니다
                j += 2
                continue
            if raw.startswith("--"):
                if "=" in raw or raw in SHELL_BOOL_LONG_OPTS:
                    j += 1
                    continue
                return None, j, ("셸 실행기의 긴 옵션 `%s` 이 값을 따로 먹는지 판정기가 모른다 — "
                                 "무엇이 실행되는지 볼 수 없으면 거부다" % raw)
            body = raw[1:]
            if "c" in body:
                seen_c = True
            # 묶음의 **마지막 글자**가 값을 먹으면 다음 토큰은 그 값이다(`bash -eo pipefail -c …`).
            if body and (raw[0] + body[-1]) in SHELL_VALUE_OPTS:
                j += 2
                continue
            j += 1
            continue
        break                                 # 비-옵션 토큰 — 여기서 스크립트 자리가 결정된다
    if not seen_c:
        return None, j, None                  # 스크립트 파일·stdin — 정적 재귀 대상이 아니다
    if j >= n or is_separator(tokens[j]) or _is_redirect_op(tokens[j]):
        return None, j, ("셸 실행기의 `-c` 에 스크립트 인자가 없다 — 판정기가 "
                         "무엇이 실행되는지 볼 수 없으면 거부다")
    return _txt(tokens[j]), j + 1, None


def _eval_script(tokens, i):
    """(script, next_index) — `eval` 의 인자 전부를 공백으로 이어 붙인 문자열(POSIX 규정)."""
    parts = []
    j = i + 1
    n = len(tokens)
    while j < n and not is_separator(tokens[j]) and not _is_redirect_op(tokens[j]):
        parts.append(_txt(tokens[j]))
        j += 1
    return " ".join(parts), j


def bash_write_reason(command, _depth=0, ctx=None, role=None):
    """(write: bool, why|None) — `bash_has_write` 의 **사유를 잃지 않는** 판(R2 minor).

    `ctx`(레인 팩)·`role`(자기 todo)은 리다이렉트·산출물 경로 판정(`path_is_allowed`)에 넘긴다
    (0.15.0 T10 · 설계 §6-12 (2) — 정확 목록은 레인 팩 경로가 있어야 판정된다).

    ★왜 사유가 필요한가(claude 리뷰어): reviewer 경로의 deny 문면은 "producer 산출물 수정 금지"
      하나여서, `ls dir/{a,b}` 처럼 **읽기 명령이 표기 때문에** 막힌 좌석은 무엇을 고쳐야 하는지
      알 수 없었다(중괄호를 가리키는 말이 한 마디도 없다). 방향은 그대로 deny 이고 진단만
      돌려준다 — 술어들은 이미 문자열을 만들고 있었고 호출측이 버리고 있었을 뿐이다.

    Bash 명령에 write-shell 동사 또는 (비-허용경로) 출력 리다이렉트가 있으면 True(=변형).
    해석불가=True(fail-closed). 리다이렉트 대상이 허용경로(tmp/log)면 그 리다이렉트는 무시."""
    # ★reviewer 경로도 **같은** 전처리를 쓴다 — 종전의 `replace("\n", " ; ")` 는 인용 안 개행을
    #   경계로 만들고 주석을 shlex 에 맡겨(=명령 은닉) 같은 우회를 열어 뒀다.
    # ★triage T3: 중괄호 확장은 **거부 방향으로만** 태운다. reviewer 경로는 allowlist 가 아니라
    #   deny 목록이라, 확장으로 인자가 늘어나면 판정기가 본 명령과 셸이 실행하는 명령이 갈린다
    #   (`rm{,x} /x/build` → bash 는 `rm` 을 실제로 돌려 파일을 지운다).
    _bz = brace_expansion_hazard(command)
    if _bz:
        return True, _bz
    # ★R2 major(codex 실증): `$'…'` 는 shlex 가 모르는 표기다 — 게이트가 보는 토큰과 bash 가
    #   넘기는 인자가 **철자부터** 갈려 옵션 검증이 통째로 비껴갔다. 중괄호와 같은 층(순수 셸
    #   문법)이므로 같은 방향(거부 전용)으로 닫는다.
    _az = ansi_c_quote_hazard(command)
    if _az:
        return True, _az
    _dz = shell_divergence_hazard(command)
    if _dz:
        return True, _dz
    # ★triage T5: 인용된 리다이렉트 문자를 연산자로 읽어 **다음 토큰을 삼키던** 갈래도 여기서
    #   닫는다 — `cso_prepare` 가 인용 출처를 토큰까지 들고 간다(구두점 센티널).
    prepared, _perr = cso_prepare(command)
    if _perr:
        return True, _perr  # 제어문자 충돌 — fail-closed(변형으로 간주)
    tokens = _tokenize(prepared)
    if tokens is None:
        # 따옴표 불일치·영폭 문자 등 — fail-closed(변형으로 간주)
        return True, ("토큰화 실패(따옴표 짝·비가시 문자) — 판정기가 보는 명령과 셸이 실행하는 "
                      "명령이 갈릴 수 있으면 거부다")

    cmd_pos = True
    i = 0
    n = len(tokens)
    while i < n:
        tok = tokens[i]
        # 출력 리다이렉트: 대상이 허용경로면 통과, 아니면 변형.
        if _is_redirect_op(tok):
            target = tokens[i + 1] if i + 1 < n else ""
            fd_dup = target.isdigit() and _is_fd_dup_op(tok)
            # ★원 토큰을 넘긴다(T10): 인용된 `~` 를 홈으로 펴지 않아야 셸이 실제로 쓰는 곳과 같다.
            if (_txt(target) not in NULL_SINKS and not fd_dup
                    and not path_is_allowed(target, ctx, role)):
                return True, ("출력 리다이렉트 대상 %r 이 허용 경로(임시 폴더 · /logs/ · /log/ · "
                              "/_round/ · 이 레인 팩의 round/_reviews/ · 자기 todo) 밖이다"
                              % _txt(target))
            i += 2
            continue
        if is_separator(tok):
            cmd_pos = True
            i += 1
            continue
        if cmd_pos:
            name = tok.split("=", 1)[0]
            if "=" in tok and name and name.replace("_", "").isalnum():
                # ★R2 minor(claude 리뷰어 실증): 선행 할당은 **도구가 보는 문맥**을 바꾼다.
                #   `RUSTC_WRAPPER=/tmp/r.sh cargo test` 는 `--config=build.rustc-wrapper=…` 와
                #   같은 실행기 주입인데 종전엔 이 분기가 전부 통과시켰다.
                if env_assign_is_write(name):
                    return True, ("선행 환경 할당 `%s=` 는 빌드 도구가 **무엇을 실행할지**를 "
                                  "바꾼다(실행기·래퍼·링커 주입) — 검증 명령의 얼굴을 한 실행이다"
                                  % name)
                i += 1
                continue  # env 할당
            if tok in ZSH_ONLY_PREFIXES:
                return True, ("zsh 전용 낱말 `%s` 는 뒤 낱말·문자열을 실행하거나 읽는 법을 바꾼다 — 판정기가 볼 수 없다"
                              % _txt(tok))
            # ★R2 minor(claude 리뷰어 실증): **명령 이름 자리의 글롭**(`/bin/r?`·`/bin/r[m]`)은
            #   셸이 실존 파일 이름으로 바꾼다 — 판정기가 본 이름과 bash 가 실행하는 프로그램이
            #   갈린다(`rm` 이 그대로 돈다). 중괄호와 같은 층이라 같은 방향으로 닫는다.
            #   **인자 자리의 글롭은 건드리지 않는다**(`rg pat src/*.rs` 오탐 금지) — 여기서 재는
            #   것은 '무엇이 실행되는가' 뿐이다. `[`·`[[` 는 셸 내장 test 라 뺀다.
            if tok not in ("[", "[[") and any(g in tok for g in GLOB_CHARS):
                return True, ("명령 이름 자리의 글롭(`%s`)은 셸이 **실존 파일 이름으로 바꾼다** — "
                              "무엇이 실행되는지 판정할 수 없다(이름을 그대로 적어라)" % _txt(tok))
            base = os.path.basename(tok)
            # ★래퍼도 **이름으로** 본다(R2 minor): 종전엔 정확 토큰 비교라 `/usr/bin/env rm -rf`
            #   가 래퍼로 인식되지 않아 `rm` 이 인자 자리로 밀려 통과했다(아래 write 판정은
            #   이미 basename 을 쓴다 — 한 함수 안에서 두 모양이었다).
            _wname = _wrapper_name(tok)
            if _wname is not None:
                # ★래퍼 뒤의 **옵션**도 건너뛰며 명령 자리를 유지한다(I1): 종전엔 `env -i sh -c …`
                #   의 `-i` 가 명령 이름으로 소비되어 그 뒤 `sh` 가 인자 자리로 밀렸다.
                #   값을 먹는 옵션은 **값까지** 건너뛴다(`env -u CYS_ROLE sh -c …`).
                #   ★수렴 R2: 긴 옵션의 분리 값(`env --unset NAME sh -c …`)도 같은 자리였다 —
                #     아는 값-옵션은 값까지, `--opt=값` 은 하나, **모르는 긴 옵션은 거부**.
                #     `timeout <기간>` 처럼 명령 앞 피연산자를 먹는 래퍼는 그 개수만큼 더 넘긴다.
                #   방향은 거부 전용이다(명령이 새로 **보이게** 될 뿐 새 허용은 없다).
                wvals = WRAPPER_VALUE_OPTS.get(_wname, ())
                wlong = WRAPPER_VALUE_LONG_OPTS.get(_wname, ())
                woperands = WRAPPER_OPERANDS.get(_wname, 0)
                _wrap_err = None
                i += 1
                while i < n:
                    nxt = tokens[i]
                    if is_separator(nxt) or _is_redirect_op(nxt):
                        break
                    raw = _txt(nxt)
                    if raw in wvals or raw in wlong:
                        i += 2
                        continue
                    if raw.startswith("--") and len(raw) > 2:
                        if "=" in raw or raw in WRAPPER_BOOL_LONG_OPTS:
                            i += 1
                            continue
                        _wrap_err = ("래퍼 `%s` 의 긴 옵션 `%s` 이 값을 따로 먹는지 판정기가 "
                                     "모른다 — 그 값이 명령 자리에 남으면 진짜 명령이 인자 자리로 "
                                     "밀려 보이지 않는다(`--opt=값` 으로 적어라)" % (_wname, raw))
                        break
                    if raw.startswith("-") and len(raw) > 1:
                        i += 1
                        continue
                    if woperands > 0:
                        woperands -= 1
                        i += 1
                        continue
                    break
                if _wrap_err:
                    return True, _wrap_err
                continue
            # ★I1: 셸 실행기의 `-c` 인자를 **새 셸 문맥으로 재귀 판정**한다.
            _sx = _shell_exec_name(tok)
            if _sx is not None:
                script, nxt, err = _nested_shell_script(tokens, i)
                if err:
                    return True, err
                if script is not None:
                    if _depth + 1 > NESTED_SHELL_MAX_DEPTH:
                        return True, ("중첩 셸 깊이 상한(%d) 초과 — 판정기가 끝까지 볼 수 없으면 "
                                      "거부다" % NESTED_SHELL_MAX_DEPTH)
                    _w, _why = bash_write_reason(script, _depth + 1, ctx, role)
                    if _w:
                        return True, "`%s -c` 안의 명령이 변형이다: %s" % (_sx, _why)
                    i = nxt
                    cmd_pos = False
                    continue
                cmd_pos = False
                i += 1
                continue
            if _txt(tok) == "eval":
                script, nxt = _eval_script(tokens, i)
                if script.strip():
                    if _depth + 1 > NESTED_SHELL_MAX_DEPTH:
                        return True, ("중첩 셸 깊이 상한(%d) 초과 — 판정기가 끝까지 볼 수 없으면 "
                                      "거부다" % NESTED_SHELL_MAX_DEPTH)
                    _w, _why = bash_write_reason(script, _depth + 1, ctx, role)
                    if _w:
                        return True, "`eval` 인자가 변형이다: %s" % _why
                i = nxt
                cmd_pos = False
                continue
            if base in CSO_PY_INTERPRETERS:                       # ★REFL F5: the card tool's save / check
                _misuse = restore_card_misuse(tokens, i, ctx)
                if _misuse:
                    return True, _misuse
            if base in WRITE_SHELL_BUILDERS:
                if builder_is_write(base, tokens, i, ctx, role):
                    return True, ("빌드 도구 `%s` 세그먼트가 명령 수준 변형이다(모르는 하위 "
                                  "명령·쓰기 옵션·실행기 주입)" % base)
                cmd_pos = False
                i += 1
                continue
            if base in PKG_TOOL_VERIFY_SUBS or base in PKG_RUNNERS:
                if pkg_is_write(base, tokens, i):
                    return True, ("패키지 도구 `%s` 세그먼트가 명령 수준 설치·변형이다(설치 하위 "
                                  "명령·러너 설치 옵션·모르는 하위 명령)" % base)
                cmd_pos = False
                i += 1
                continue
            if base in WRITE_SHELL_CMDS or base in WRITE_SHELL_INSTALLERS:
                return True, "write-shell 명령 `%s`" % base
            if base == "git":
                # ★값을 먹는 전역 옵션은 **값까지** 건너뛴다 — 그러지 않으면 `git -C /repo reset`
                #   에서 `/repo` 를 서브커맨드로 보고 검사를 끝낸다(종전 결함 · codex 실증).
                j = i + 1
                sub = None
                while j < n:
                    t = tokens[j]
                    if is_separator(t) or _is_redirect_op(t):
                        break
                    if t in GIT_GLOBAL_VALUE_OPTS:
                        j += 2
                        continue
                    if t.startswith("-"):
                        j += 1
                        continue
                    sub = t
                    j += 1
                    break  # 첫 서브커맨드만 본다(읽기 전용이면 통과)
                if sub is not None:
                    sub_args = []
                    while j < n and not is_separator(tokens[j]) and not _is_redirect_op(tokens[j]):
                        sub_args.append(tokens[j])
                        j += 1
                    if git_sub_is_write(sub, sub_args):
                        return True, "git `%s` 는 변형 서브커맨드다" % sub
            cmd_pos = False
        i += 1
    return False, None


def bash_has_write(command, ctx=None, role=None):
    """`bash_write_reason` 의 불리언 표면(호출 지점·검체가 이 이름을 쓴다)."""
    return bash_write_reason(command, ctx=ctx, role=role)[0]


# ── CSO 문맥 · 경로 ──────────────────────────────────────────────────────────
def _norm(p, home=None):
    """비교용 정규화: 절대경로 → **realpath**(심링크·junction 해소) + 백슬래시→슬래시.
    Windows 드라이브 문자는 대문자로 접는다.

    ★심링크를 **따라간다**(R1 blocking · codex 실증 · R2 minor 로 문서 정정): 허용 뿌리 안의
      링크가 밖을 가리키면 경계가 이름뿐이기 때문이다. 종전 docstring 은 "따라가지 않는다" 고
      적혀 있었고 본문은 realpath 를 부르고 있었다 — 같은 함수가 정반대 두 계약을 문서화하면
      다음 독자가 어느 쪽을 불변으로 읽을지 갈린다.
    ★남는 한계(정직): realpath 는 **판정 시점**의 링크만 해소한다(검사와 사용 사이의 교체는
      막지 못한다). 같은 uid 로 임의 코드를 돌릴 수 있는 상대에게 파일 기반 제어 상태의
      무결성을 보장하지 못한다는 근본한계와 같은 층이다.
    ★SAFEIO FIX1 (codex M4, gemini 2(1), integration rule 10c): "realpath" is javis_safe_io.resolve_local - a lexical
      test first, then one lstat per component, every link destination tested lexically before it is entered - so
      nothing at or below a cloud root of `home` (the seat's home: ctx.home; None = $HOME, which is ctx.home in every
      production Ctx), of its resolved spelling or of the account's own home is ever looked up. The leaf is followed
      too: a link AT a target inside an allowed root that points outside is what this function resolves links for.
      Lexically under a cloud root: the absolute spelling, unresolved. A link on the way into a cloud root (or more
      than 40 links): "" - the destination is unknown without a lookup there, and the name it was reached by must not
      be compared (the name-only boundary above); "" is under no root and equals no allowed place. No helper (a hook
      copy outside its pack): the absolute spelling, unresolved - never an untested realpath.
    """
    if p is None:
        return ""
    # ★triage T4: **리터럴 출처를 여기까지 들고 온다**. 인용된 `~`·`$`(센티널)는 셸이 확장하지
    #   않으므로 `expanduser` 를 적용하면 안 된다 — 적용하면 `"~/.cys/pack/bin/x.py"` 가 설치 팩
    #   도구로 정규화되지만 셸은 `./~/.cys/pack/bin/x.py`(같은 이름의 **다른 파일**)를 넘긴다.
    _raw = str(p)
    _literal = any(x in _raw for x in SENTINELS)
    _raw = _txt(_raw)
    try:
        ap = os.path.abspath(_raw if _literal else os.path.expanduser(_raw))
        # ★심링크·junction 을 따라간다(R1 blocking · codex 실증: 감사 워크트리에서 `hooks` 와
        #   `HOOKS` 가 samefile · 허용 뿌리 안의 링크가 밖을 가리키면 경계가 이름뿐이었다).
        #   존재하지 않는 경로에서도 realpath 는 **존재하는 앞부분만** 해소하고 나머지는 그대로
        #   두므로 판정 대상(아직 없는 파일)에도 안전하다. 실패는 abspath 로 강등한다.
        # SAFEIO: a path under a cloud root of the seat's home is NOT resolved - a lookup there can stall the hook past
        #   its limit on an evicted folder, and a stalled gate lets the call through (see the docstring for the three
        #   outcomes). The home is resolved the same way; a Refused there leaves it as given.
        _sio = _safe_io()
        if _sio is not None:
            _h = home or os.path.expanduser("~")
            try:
                _hr = _sio.resolve_local(_h, _h)
            except OSError:
                _hr = _h
            if not any(_sio.is_cloud_path(ap, _x) for _x in (_h, _hr)):
                try:
                    ap = _sio.resolve_local(ap, _hr)
                except _sio.Refused:
                    return ""
    except (TypeError, ValueError, OSError):
        try:
            ap = os.path.abspath(_raw if _literal else os.path.expanduser(_raw))
        except (TypeError, ValueError):
            return ""
    ap = ap.replace("\\", "/")
    if len(ap) > 1 and ap[1] == ":":
        ap = ap[0].upper() + ap[1:]
    return ap


def _under(path, root, home=None):
    """path 가 root **아래**(또는 root 자신)인가. 접두 문자열 비교의 형제 디렉터리 오판
    (`/a/pack-dept-1` 이 `/a/pack` 접두를 만족)을 경계 슬래시로 막는다. `home`: `_norm`."""
    p, r = _fold(_norm(path, home)), _fold(_norm(root, home))
    if not p or not r:
        return False
    r = r.rstrip("/")
    return p == r or p.startswith(r + "/")


def pack_dir(env=None):
    """src/pack.rs pack_dir() 4단 폴백 미러(javis_guard_register._pack_dir 와 동일 순서)."""
    env = os.environ if env is None else env
    for key in ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR"):
        v = env.get(key, "")
        if v:
            return v
    return os.path.join(os.path.expanduser("~"), ".cys", "pack")


def state_root(env=None):
    """상태 파일 루트 — `CYS_STATE_DIR` 우선, 없으면 `~/.cys/state`(javis_lane·javis_bootstrap 관례)."""
    env = os.environ if env is None else env
    v = env.get("CYS_STATE_DIR", "")
    return v or os.path.join(os.path.expanduser("~"), ".cys", "state")


# SAFEIO (integration 0.15.2): javis_safe_io - the pack's one checked way to read a file another process could have
#   planted, and its lexical cloud-root test - is the ONE pack module of this judge (see the DY1 note above the
#   interpreter start). From the hook's OWN pack, in the prelude's order for _lib.sh: <hook folder>/../bin (the shell
#   exports CAPGATE_HOOK_DIR; a judge compiled from the hook FILE - a test running it in-process - has that file's
#   name instead, stdin's "<stdin>" is no path), then <pack_dir()>/bin. Absolute places only, loaded by file name
#   (never through sys.path, so -I -S still decide every other module source), once, on first use: master/worker
#   never reach a caller (first use measured at about 3 ms). Missing or broken: None, said once on stderr; each caller
#   then takes its own documented fallback.
_SAFE_IO = []


def _safe_io():
    if _SAFE_IO:
        return _SAFE_IO[0]
    import importlib.util
    places = [os.path.join(d, os.pardir, "bin")
              for d in (os.environ.get("CAPGATE_HOOK_DIR", ""), os.path.dirname(_safe_io.__code__.co_filename)) if d]
    places.append(os.path.join(pack_dir(), "bin"))
    mod = None
    for d in places:
        if not os.path.isabs(d):
            continue
        try:
            spec = importlib.util.spec_from_file_location("javis_safe_io", os.path.join(d, "javis_safe_io.py"))
            m = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(m)
        except Exception:
            continue
        mod = m
        break
    if mod is None:
        sys.stderr.write("role-capability-gate: javis_safe_io.py not found (%s) - cloud-root test and checked reads "
                         "degraded\n" % " | ".join(places))
    _SAFE_IO.append(mod)
    return mod


class Ctx(object):
    """판정 문맥 — 순수 판정기에 환경을 주입한다(검체가 같은 판정기를 다른 세계로 부를 수 있게)."""

    def __init__(self, pack=None, state=None, home=None, tool_calls=None,
                 approver=None, reader=None, tempdir=None, background=False):
        env = os.environ
        self.pack = pack if pack is not None else pack_dir(env)
        self.state = state if state is not None else state_root(env)
        self.home = home if home is not None else os.path.expanduser("~")
        self.tool_calls = tool_calls          # None = 계수 불가 → 예산 판정 없음
        self.approver = approver              # (command) -> bool
        self.reader = reader                  # (path) -> str|None (없으면 실제 파일)
        self.tempdir = tempdir if tempdir is not None else tempfile.gettempdir()
        self.background = bool(background)

    def owned_root(self, path):
        """SAFEIO FIX1-CLOSE (RULING-SAFEIO-FIX1-CLOSE item 2a): the stable root a CSO state read is taken under - the
        deepest of the lane pack, ~/.cys/state and the lane state root that lexically holds path; javis_safe_io opens it
        no-follow and walks every folder below it no-follow, so a linked round / state folder is refused. None for any
        other path (a temp copy): no root of ours - a read with no owned root follows links the user placed. Lexical
        only: nothing is stat'ed or followed."""
        full = os.path.normcase(os.path.normpath(os.path.abspath(path)))
        best = None
        for root in (self.pack, os.path.join(self.home, ".cys", "state"), self.state):
            if not root:
                continue
            r = os.path.normpath(os.path.abspath(root))
            if full.startswith(os.path.normcase(r.rstrip(os.sep) + os.sep)) and (best is None or len(r) > len(best)):
                best = r
        return best

    def read_text(self, path, deadline=None):
        if self.reader is not None:
            return self.reader(path)
        # SAFEIO: a regular file only, at most CSO_STATE_READ_CAP bytes, by `deadline` (a time.monotonic() value or
        #   None). A FIFO, device, link, evicted or oversized file is Refused - an OSError - so None = unreadable, the
        #   answer the callers already handle (C-25); no helper: unreadable too. Decoded as the old text-mode open did:
        #   utf-8 with surrogateescape, universal newlines - the cap verdict measures the same text as before.
        _sio = _safe_io()
        if _sio is None:
            return None
        #   SAFEIO POST-READ (codex r2 R2-M2): with a budget the read runs supervised - a regular-file read held by a
        #   stuck file system answers "unreadable" (None) within the budget instead of holding the hook; at most one
        #   stuck worker per process. owned_dir: see owned_root (item 2a).
        try:
            root = self.owned_root(path)
            if deadline is not None and hasattr(_sio, "read_regular_supervised"):
                data = _sio.read_regular_supervised(path, CSO_STATE_READ_CAP, deadline, owned_dir=root)
            else:
                data = _sio.read_regular(path, CSO_STATE_READ_CAP, deadline, owned_dir=root)
            return data.decode("utf-8", "surrogateescape").replace("\r\n", "\n").replace("\r", "\n")
        except (OSError, ValueError):
            return None


def cso_write_roots(ctx):
    """CSO 가 써도 되는 뿌리(§1-1 '허용 경로'). 자기 레인 팩 `round/` 가 첫째다 —
    타 레인 팩(`pack-dept-*`)은 이 뿌리 **밖**이라 자동으로 deny 된다."""
    return (
        os.path.join(ctx.pack, "round"),
        os.path.join(ctx.home, ".cys", "state"),
        ctx.state,
        ctx.tempdir,
        "/tmp", "/private/tmp", "/var/tmp", "/var/folders",
    )


def is_cso_state_file(path, home=None):
    """자기 역할 소유 상태 파일인가(`CSO_*` · `SESSION_STATE*`).

    ★대소문자를 접는다: 접지 않으면 대소문자 무시 볼륨에서 `cso_todo.md` 가 같은 파일을
      가리키면서 64KB 상한 검사만 비껴간다(codex 실증 · 100KB Write 통과).
    """
    base = _fold(os.path.basename(_norm(path, home)))
    return any(base.startswith(_fold(n)) for n in CSO_STATE_BASENAMES)


def is_cycle_evidence_file(path, ctx):
    """사이클 절차가 **읽고 대조해야** 하는 파일인가(면제 판정 전용 · 쓰기 권한과 무관).

    ★basename 추측을 버리고 실제 사이클 데이터 흐름으로 잡는다(R1 major · codex): 저장은
      자기 `CSO_*`·`SESSION_STATE*` 지만, **검증**은 master 가 저장했다고 알린
      `MASTER_TODO.md` 의 존재·크기·sha256 대조를 포함한다. 그것이 막히면 CSO 는 검증 없이
      사이클하거나 사이클을 포기한다(봉인표 ②).
    """
    if is_cso_state_file(path, ctx.home):
        return True
    ap = _fold(_norm(path, ctx.home))
    if not ap:
        return False
    round_root = _fold(_norm(os.path.join(ctx.pack, "round"), ctx.home))
    return bool(round_root) and (ap == round_root or ap.startswith(round_root.rstrip("/") + "/"))


def cso_path_allowed(path, ctx):
    """(ok, reason). ★'자기 레인 팩'과 '자기 역할 소유 파일'은 다른 경계다(codex).

    팩 `round/` 안에서는 **자기 소유 파일만** 허용한다 — 같은 팩의 `MASTER_TODO.md` 나 다른
    CSO 변형의 파일을 쓰는 것은 타 레인 편집과 같은 부류다.
    """
    if not path:
        return False, "대상 경로 없음"
    if _is_gate_state_path(path, ctx.home):
        return False, "게이트 제어 상태(예산 카운터·역할 캐시)는 쓰기 대상이 아니다"
    if _is_protected_state_path(path, ctx):
        return False, ("`~/.cys/state/` 아래에서 CSO 가 쓸 수 있는 것은 자기 작업 트리"
                       "(`<state>/cso/**`)와 `<state>` 바로 아래의 자기 소유 상태 파일"
                       "(`CSO_*`·`SESSION_STATE*`)뿐이다 — 나머지(원장·부트·미션·formation·"
                       "report_gate*·부서 티켓·learn·집행 지문)는 데몬·도구 소유이고 집행 대상은 "
                       "자기 집행 상태를 고치지 않는다")
    round_root = os.path.join(ctx.pack, "round")
    if _under(path, round_root, ctx.home):
        if is_cso_state_file(path, ctx.home):
            return True, "자기 레인 팩 round/ 의 자기 소유 상태 파일"
        return False, ("자기 레인 팩 round/ 이지만 자기 소유 파일이 아니다"
                       "(허용 = CSO_* · SESSION_STATE*)")
    for r in cso_write_roots(ctx)[1:]:
        if _under(path, r, ctx.home):
            return True, "허용 경로(%s)" % r
    return False, "허용 경로 밖(자기 TODO·~/.cys/state/cso/·~/.cys/state/·scratchpad)"


def _blen(s):
    if s is None:
        return 0
    if isinstance(s, bytes):
        return len(s)
    return len(str(s).encode("utf-8", "surrogatepass"))


def _apply_edit(text, old, new, replace_all):
    if not isinstance(old, str) or not isinstance(new, str) or not old:
        return None
    if replace_all:
        return text.replace(old, new)
    idx = text.find(old)
    if idx < 0:
        return None
    return text[:idx] + new + text[idx + len(old):]


def todo_cap_verdict(tool, ti, path, ctx):
    """(deny, detail). 현재 내용을 **읽을 수 있으면** 예상 결과가 상한 초과 **이고 증가**일 때만 deny.

    축소·동률은 언제나 허용한다 — 상한의 목적은 파일이 계속 부푸는 것을 막는 것이지 이미 큰
    파일을 편집 불가로 만들어 로그 이관조차 못 하게 하는 것이 아니다(그 오탐은 봉인표 ②·③
    방향이다).
    ★`replace_all`·MultiEdit 누적은 실제 치환을 적용해 잰다(1바이트 치환 × 1만 회를 1바이트
      증가로 세던 단순식은 codex 반례에서 10KB 를 놓친다).

    ★현재 내용을 **읽지 못하면**(C-25 · B-489): 방향(증가인가)은 잴 수 없다. 그때 무엇을 할 수
      있는지는 **도구가 보내는 payload 가 무엇을 담고 있느냐**로 갈린다 — 한 규칙으로 묶으면
      둘 중 하나가 거짓이 된다.
        · `Write`           본문 **전체**가 payload 에 있다 ⇒ 예상 크기는 **안다**. 그러니
                            예상 크기만으로 판정한다(상한 이하 통과 · 초과 거부). ⛔현재 크기를
                            0 으로 접지 않는다 — **결측은 값이 아니다**. 접으면 재지도 않은
                            `(현재 0B)` 가 운영자에게 측정값처럼 찍힌다.
        · `Edit`/`MultiEdit` payload 에는 **치환 조각**뿐이라(old/new·edits) 결과 크기는 현재
                            내용 없이는 **계산할 수 없다** ⇒ 거부하고, 문면에 **되는 복구 경로**
                            (상한 이하 전체 `Write`)를 적는다. ⛔에이전트가 보내온 크기 값을
                            믿지 않는다 — 그런 필드는 실제 PreToolUse 입력에 없고, 있다 해도
                            판정 대상이 스스로 신고한 수다.
      ⚠복구 경로가 약속하는 것은 **이 상한의 통과**뿐이다(codex r2 m1). 대상이 쓸 수 있는 일반
        파일이 아니거나 전체 내용을 모르면 그것은 파일시스템·도구 쪽 문제이고 이 상한이 고쳐
        주지 않는다 — 없는 상태를 지어내 덮어쓰라는 뜻이 아니다.
    """
    if not is_cso_state_file(path, ctx.home):
        return False, ""
    # SAFEIO: the read is bounded by the hook's own remaining budget (HOOK_DEADLINE_S from the judge's start, the one
    #   `approval_allows` spends) and goes through Ctx.read_text's checked reader - a FIFO here no longer holds the
    #   hook to its 15 s limit (after which the harness lets the call through); it is unreadable, as below.
    cur_text = ctx.read_text(path, time.monotonic() + _deadline_left())
    if tool == "Write":
        projected = _blen(ti.get("content"))
        if cur_text is None:
            if projected > CSO_TODO_CAP:
                return True, (CAP_UNREADABLE_WRITE % (projected, CSO_TODO_CAP))
            return False, ""
        cur = _blen(cur_text)
    elif tool in ("Edit", "MultiEdit"):
        if cur_text is None:
            return True, (CAP_UNREADABLE_EDIT % CSO_TODO_CAP)
        cur = _blen(cur_text)
        text = cur_text
        edits = ti.get("edits") if tool == "MultiEdit" else [ti]
        if not isinstance(edits, list):
            return False, ""
        for e in edits:
            if not isinstance(e, dict):
                return False, ""
            nxt = _apply_edit(text, e.get("old_string"), e.get("new_string"),
                              bool(e.get("replace_all")))
            if nxt is None:
                return False, ""        # 도구 동작을 재현 못 함 → 무판정
            text = nxt
        projected = _blen(text)
    else:
        return False, ""
    if projected > CSO_TODO_CAP and projected > cur:
        return True, "예상 %dB > 상한 %dB 이고 증가(현재 %dB)" % (projected, CSO_TODO_CAP, cur)
    return False, ""


# ── CSO Bash 접두 판정(allowlist) ────────────────────────────────────────────
def cso_split(command, ctx=None):
    """(segments, redirect_targets, err). err 가 있으면 deny 사유다.

    허용 구두점은 세그먼트 경계(`;` `&&` `||` `|`)와 출력 리다이렉트뿐이다(따옴표 밖 괄호는
    `shell_divergence_hazard` 가 먼저 거부한다 — F2).
    나머지 구두점(`&` 단독=백그라운드 · `<` `<<` `<<<` `<>` `<(` `>(`)은 **모르는 문법**이므로
    거부한다 — 아는 것만 통과시킨다(allowlist 의 뜻).
    """
    for m in CSO_SUBST_MARKERS:
        if m in command:
            return None, None, ("명령 치환·프로세스 치환(%s)은 게이트가 안을 볼 수 없다 — "
                                "값을 먼저 구해 인자로 넣어라" % m)
    ctx = Ctx() if ctx is None else ctx      # 변수 표기 해소에 문맥이 필요하다
    if has_invisible(command):
        return None, None, ("영폭·비가시 문자 또는 캐리지 리턴(CR)이 들어 있다 — 판정기가 보는 "
                            "명령과 셸이 실행하는 명령이 달라질 수 있어 거부한다"
                            "(지워서 읽지 않는다 · CR 은 bash 에서 개행이 아니라 평범한 문자다)")
    # ★셸 확장 위험(R2 blocking · codex 실증): 리터럴 `$`·글롭·중괄호 확장·틸드 확장은
    #   **토큰화 뒤에는 보이지 않는다**(shlex 가 따옴표를 벗기고, 글롭·중괄호는 셸이 나중에 편다).
    #   그래서 인용 상태를 아는 스캐너로 **토큰화 전에** 잰다.
    _hz = cso_expansion_hazard(command)
    if _hz:
        return None, None, _hz
    _dz = shell_divergence_hazard(command)
    if _dz:
        return None, None, _dz
    prepared, _perr = cso_prepare(command)
    if _perr:
        return None, None, _perr
    tokens = _tokenize(prepared)
    if tokens is None:
        return None, None, "셸 파싱 불가(따옴표 불일치 등) — 해석 불가는 거부다"
    # ★변수 확장은 **지침이 쓰는 유한한 표기**만 통과한다(R1 · codex 실증):
    #   `${IFS}` 는 단어를 쪼개 새 인자를 만들고(`cys send --to master ${IFS}--surface${IFS}7`),
    #   경로 안의 확장은 보호 파일명 검사를 통째로 비껴간다(`.../state/${IFS}mission.json`).
    #   명령 치환과 같은 이유다: 값을 모르면 효과를 판정할 수 없다.
    #   ★리터럴 표기(센티널)는 확장 대상이 아니므로 **본문으로 통과**한다 — `cys send --to master
    #     '설정에서 $HOME 을 확인했다'` 같은 정상 보고를 막지 않는다(R2 · codex 오탐 지적).
    for t in tokens:
        st = str(t)
        if ("$" in st or _has_sentinel(st)) and _resolve_token(t, ctx) is None:
            return None, None, ("변수 표기 `%s` 는 게이트가 값을 알 수 없다 — 허용 표기는 "
                                "`\"${CYS_PACK_DIR:-$HOME/.cys/pack}\"`·`\"$CYS_PACK_DIR\"`·"
                                "`\"$HOME\"`·`~/…` 뿐이다(리터럴과 확장을 한 단어에 섞지 마라)"
                                % _txt(st))
    segs, cur, redirects = [], [], []
    i, n = 0, len(tokens)
    while i < n:
        tok = tokens[i]
        if _is_redirect_op(tok):
            # (연산자, 대상) 쌍 — 숫자 대상의 fd 해석은 **복제 연산자에서만** 인정한다.
            redirects.append((tok, tokens[i + 1] if i + 1 < n else ""))
            i += 2
            continue
        if is_separator(tok):
            if tok in (";", "&&", "||", "|"):
                if cur:
                    segs.append(cur)
                cur = []
                i += 1
                continue
            if tok in ("(", ")"):
                if cur:
                    segs.append(cur)
                cur = []
                i += 1
                continue
            if tok == "&":
                return None, None, "백그라운드 실행(`&`)은 CSO 경계 밖이다(종결 없는 관측)"
            return None, None, "해석 불가 셸 연산자 `%s` — 아는 문법만 통과한다" % tok
        # 위에서 처리하지 못한 **순수 구두점** 토큰은 전부 모르는 문법이다: `<`·`<<`·`<<<`·
        # `<>`(읽기쓰기 open)·`>(`·`&`(위에서 걸림) 등. 하나라도 인자처럼 흘려보내면 그 효과를
        # 판정하지 않은 채 통과시키는 것이다.
        if tok and set(tok) <= set("<>&|;()"):
            return None, None, ("해석 불가 셸 연산자 `%s` — 아는 문법(`;` `&&` `||` `|` `(` `)` "
                                "출력 리다이렉트)만 통과한다" % tok)
        cur.append(tok)
        i += 1
    if cur:
        segs.append(cur)
    return segs, redirects, None


_VAR_PACK_RE = re.compile(r"\$CYS_PACK_DIR(?![A-Za-z0-9_])")
_VAR_HOME_RE = re.compile(r"\$HOME(?![A-Za-z0-9_])")


def _resolve_pack_token(tok, ctx):
    """지침이 쓰는 **유한한** 변수 표기만 결정론으로 푼다(셸 확장 실행 0).

    허용 표기: `$CYS_PACK_DIR` · `${CYS_PACK_DIR}` · `${CYS_PACK_DIR:-$HOME/.cys/pack}` ·
               `$HOME` · `${HOME}` · `~`. 그 밖의 `$` 가 남으면 해소 불가(None)다.
    """
    s = str(tok or "")
    s = s.replace("${CYS_PACK_DIR:-$HOME/.cys/pack}", ctx.pack)
    s = s.replace("${CYS_PACK_DIR:-${HOME}/.cys/pack}", ctx.pack)
    s = s.replace("${CYS_PACK_DIR}", ctx.pack)
    s = s.replace("${HOME}", ctx.home)
    # ★변수 이름은 **경계까지** 대조한다(R2 · codex 실증): 종전 `replace("$CYS_PACK_DIR", …)` 는
    #   `$CYS_PACK_DIR_SUFFIX` 의 **접두**까지 바꿔 판정기를 설치 팩으로 정규화시켰다 —
    #   실제 셸은 전혀 다른 변수를 확장한다(임의 사본 실행). 뒤에 이름 문자가 오면 다른 변수다.
    s = _VAR_PACK_RE.sub(lambda _m: ctx.pack, s)
    s = _VAR_HOME_RE.sub(lambda _m: ctx.home, s)
    if s.startswith("~/") or s == "~":
        s = ctx.home + s[1:]
    if "$" in s:
        return None
    return s


# ── restore card (REFL F4 / F5 · 0.15.2) ────────────────────────────────────
# The cycle save orders a restricted seat to run the installed card tool: `template`, then `save --file <own card>` with the
# card text in a QUOTED heredoc (and `check --file <own card>`). Exactly those spellings are new: the head line is words only
# (no operator, substitution, comment, glob or second redirect), the quoted heredoc body is the tool's stdin (no shell expands
# or runs it, so it is not judged as shell) and nothing follows the tag line. Every other command is judged as before.
RESTORE_CARD_TOOL = "javis_restore_card.py"
_RC_CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")      # a NUL or CR can move where the shell ends the heredoc
_RC_HEREDOC = re.compile(r"<<[ \t]*(?:'([A-Za-z_][A-Za-z0-9_]*)'|\"([A-Za-z_][A-Za-z0-9_]*)\")[ \t]*\Z")
_RC_WORD = re.compile(r"[ \t]*(?:\"([^\"`\\]*)\"|'([^']*)'|([A-Za-z0-9_./:~+,@%=-]+))(?=[ \t]|\Z)")


def _rc_words(head):
    """[(quoting, text)] of a head line made of plain, single- or double-quoted words only - else None."""
    words, i, head = [], 0, head.rstrip(" \t")
    while i < len(head):
        m = _RC_WORD.match(head, i)
        if not m:
            return None
        words.extend((q, t) for q, t in zip(("dq", "sq", "bare"), m.groups()) if t is not None)
        i = m.end()
    return words


def _rc_path(word, ctx):
    """The path a head-line word names after the shell's own expansion - None when that cannot be told."""
    quoting, text = word
    if any(x in text for x in SENTINELS):                     # this gate's own quoting marks never name a file
        return None
    if quoting == "dq":
        return None if text.startswith("~") else _resolve_pack_token(text, ctx)
    if quoting == "bare" and text.startswith("~/"):
        text = ctx.home + text[1:]
    elif text.startswith(("~", "=")) or (quoting == "bare" and "~" in text):
        return None
    return None if "$" in text else text


def _rc_same(path, expected, ctx):
    """`path` names exactly `expected`: an absolute spelling without `..` (the shell's program follows a link before it
    goes up; a text normalisation does not), the same file name, the same place once links are resolved."""
    if not path or not (os.path.isabs(path) or re.match(r"[A-Za-z]:[\\/]", path)):
        return False
    parts = path.replace("\\", "/").split("/")
    if ".." in parts or parts[-1] != os.path.basename(expected):
        return False
    got = _norm(path, ctx.home)
    return bool(got) and _fold(got) == _fold(_norm(expected, ctx.home))


def restore_card_form(command, ctx, role):
    """why|None - `command` is EXACTLY one of the ordered restore-card forms of the restricted seat `role`."""
    own = reviewer_own_todo_name(role)
    if not own or not isinstance(command, str) or _RC_CONTROL.search(command):
        return None
    head, _nl, rest = command.partition("\n")
    tag = None
    m = _RC_HEREDOC.search(head)
    if m:
        tag, head = m.group(1) or m.group(2), head[:m.start()]
    words = _rc_words(head)
    if not words or words[0][0] != "bare" or words[0][1] not in CSO_PY_INTERPRETERS:
        return None
    k = 1
    while k < len(words) and words[k] in (("bare", "-I"), ("bare", "-B")):
        k += 1
    if k >= len(words) or not _rc_same(_rc_path(words[k], ctx), os.path.join(ctx.pack, "bin", RESTORE_CARD_TOOL), ctx):
        return None
    args = words[k + 1:]
    if args == [("bare", "template")]:
        verb = "template"
    elif (len(args) == 3 and args[0] in (("bare", "check"), ("bare", "save")) and args[1] == ("bare", "--file")
          and _rc_same(_rc_path(args[2], ctx), os.path.join(ctx.pack, "round", own), ctx)):
        verb = args[0][1]
    else:
        return None
    if verb == "save":
        lines = rest.split("\n")
        if tag is None or tag not in lines or any(lines[lines.index(tag) + 1:]):
            return None
    elif tag is not None or rest.strip("\n"):
        return None
    return "restore card %s (own card %s)" % (verb, own)


def restore_card_hint(text):
    """What to run instead, for a refused command that names the card tool ('' otherwise). A seat that only reads 'not on the
    list' takes its own ordered save for blocked (defect 6911f90e4240)."""
    if RESTORE_CARD_TOOL not in (text or ""):
        return ""
    return (" — the restore-card tool is NOT blocked, it runs in exactly these forms: `template` (prints the save command to copy), "
            "`save --file <your own card> <<'CARD'` + card text + a line CARD as the LAST line (no `echo rc`, no `<`, no pipe, no `--card`), "
            "`check --file <your own card>`; or Edit your own card file directly")


def restore_card_misuse(tokens, i, ctx):
    """why|None - a reviewer / planner command runs the installed card tool's `save` or `check` in a spelling that
    restore_card_form did not accept (save writes whatever file --file names, so every other spelling is a write)."""
    ctx = Ctx() if ctx is None else ctx
    j = i + 1
    while j < len(tokens) and not is_separator(tokens[j]) and tokens[j].startswith("-"):
        j += 2 if _txt(tokens[j]) in ("-X", "-W") else 1
    if j >= len(tokens) or is_separator(tokens[j]):
        return None
    script = _resolve_token(tokens[j], ctx)
    tool = os.path.join(ctx.pack, "bin", RESTORE_CARD_TOOL)
    if script is None or _fold(_norm(script, ctx.home)) != _fold(_norm(tool, ctx.home)):
        return None
    for t in tokens[j + 1:]:
        if is_separator(t):
            break
        if _txt(t) in ("save", "check"):
            return ("the installed restore-card tool's `%s` runs only as: <interpreter> "
                    "\"${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/%s\" save --file <your own card> <<'CARD' (card text, then a line "
                    "CARD, nothing after it), or check --file <your own card>" % (_txt(t), RESTORE_CARD_TOOL))
    return None


def _py_segment_verdict(tokens, ctx):
    """(ok, reason, essential) — 인터프리터 + `<pack>/bin/javis_*.py <sub>` 형태.

    ★표기 주의(H-WIN-5/G22): 이 파일은 팩 부트 헬스가 "python3 경성 호출"을 정규식으로 훑는
      대상이다. 백틱 뒤의 인터프리터 이름은 **명령 위치**로 잡히므로, 설명에서도 백틱 안에
      인터프리터 이름을 적지 않는다(코드의 인터프리터는 `CYS_PY` 해소값이다).
    """
    script = None
    idx = None
    for j, t in enumerate(tokens[1:], start=1):
        if t.startswith("-"):
            if t in CSO_PY_DENY_FLAGS or t.startswith("-c") or t.startswith("-m"):
                return False, "python 실행 모드 `%s` 는 스크립트 경계를 무너뜨린다" % t, False
            if t in CSO_PY_OK_FLAGS:
                continue
            return False, ("python 옵션 `%s` 는 허용 토큰 집합 밖이다(허용: %s · 결합 옵션"
                           "(`-Bc…`)은 실행 모드를 숨긴다)"
                           % (t, " ".join(sorted(CSO_PY_OK_FLAGS)))), False
        script, idx = t, j
        break
    if script is None:
        return False, "실행할 스크립트가 없다(대화형 python 은 경계 밖)", False
    resolved = _resolve_token(script, ctx)
    if resolved is None:
        return False, ("스크립트 경로의 변수를 해소할 수 없다 — 허용 표기는 "
                       "`${CYS_PACK_DIR:-$HOME/.cys/pack}`·`$CYS_PACK_DIR`·`$HOME`·`~` 뿐이다"), False
    # ★triage T4(codex 설계비평 A-3): 리터럴 `~`·`$` 로 적힌 경로는 **cwd 가 어디든** 설치 팩
    #   도구가 아니다 — `./~/…` 는 같은 이름의 다른 파일이다. `_norm` 의 리터럴 처리와 별개로
    #   여기서 명시 거부해서, cwd 가 우연히 팩 아래일 때 `_under` 가 참이 되는 갈래를 닫는다.
    if any(x in resolved for x in SENTINELS):
        return False, ("인용된 `~`·`$` 는 셸이 확장하지 않는다 — `%s` 는 설치 팩 판정 도구가 "
                       "아니라 현재 디렉터리 아래의 **같은 이름 파일**이다"
                       % _txt(resolved)), False
    if _is_cso_brain_cli(resolved, ctx):                # S1-CSOBRAIN: the separate allow branch (CEO A1076)
        ok, why = _cso_brain_args_verdict(tokens[idx + 1:])
        return ok, why, False
    base = os.path.basename(resolved.replace("\\", "/"))
    if base not in CSO_PY_TOOLS:
        return False, "판정 도구 목록 밖 스크립트: %s%s" % (base, restore_card_hint(base)), False
    # ★basename 신뢰 금지(codex P0): 허용된 scratchpad 에 같은 이름을 써 두고 부르는 경로를
    #   막는다 — 실제 경로가 **설치 팩의 bin/** 아래여야 한다.
    bin_root = os.path.join(ctx.pack, "bin")
    if not _under(resolved, bin_root, ctx.home):
        return False, ("판정 도구는 설치 팩 `%s` 아래에서만 실행한다(같은 이름의 사본은 "
                       "판정 도구가 아니다): %s" % (bin_root, _txt(resolved))), False
    args = tokens[idx + 1:]
    for bad in CSO_PY_ARG_DENY.get(base, ()):  # 변이 플래그(접두 축약 포함)
        if any(_arg_hits_deny(a, bad) for a in args):
            return False, ("`%s %s` 는 변이 경로다 — 조회 모드만 허용(argparse 접두 축약도 "
                           "같은 플래그다)" % (base, bad)), False
    allowed_subs = CSO_PY_TOOLS[base]
    # ★값을 먹는 옵션의 **값**은 하위 명령이 아니다(R2 major · codex 실증):
    #   `javis_preflight.py --skip C12.daemon` 은 정상 읽기 전용 호출인데 `C12.daemon` 을
    #   하위 명령으로 읽어 deny 했다(예산과 무관한 상시 오탐). 변이 플래그 검사(`_arg_hits_deny`)는
    #   **값 건너뛰기 전에** 전 인자를 이미 훑었으므로 `--skip --fix` 같은 위장은 여전히 막힌다.
    _vo = CSO_PY_VALUE_OPTS.get(base, ())
    sub, _skip_next = None, False
    for a in args:
        if _skip_next:
            _skip_next = False
            continue
        if a.startswith("-"):
            # ★argparse 는 **접두 축약**을 받는다(`--sk` = `--skip` · codex 실측). 정확 철자만
            #   값 옵션으로 보면 축약형에서 그 값이 하위 명령으로 오인돼 정상 진단이 거부된다.
            #   축약 판정은 변이 플래그 검사와 **같은 술어**를 쓴다(축 1지점).
            if any(_arg_hits_deny(a, o) for o in _vo):
                _skip_next = "=" not in a
            continue
        sub = a
        break
    if allowed_subs is not None:
        if sub is None and not allowed_subs:
            pass                          # 하위 명령을 받지 않는 도구 — 플래그만 검사한다
        elif sub is None or sub not in allowed_subs:
            return False, ("`%s` 하위 명령 `%s` 는 관측이 아니다 — 허용: %s"
                           % (base, sub, "|".join(sorted(allowed_subs)) or "(없음)")), False
    essential = base in CSO_ESSENTIAL_PY_TOOLS
    return True, "판정 도구 %s %s" % (base, sub or ""), essential


def _cys_segment_verdict(tokens, ctx, seg_command, n_segs=1):
    """(ok, reason, essential) — `cys <verb> …`.

    ★`seg_command` 는 **이 세그먼트**의 명령 문자열이다(R1 blocking · codex 실증): 종전에는
      전체 raw_command 를 승인 검사에 넘겨, 접두 승인 의미론에서 `cys kill 12 ; cys kill 13`
      의 뒤 명령까지 첫 명령의 승인으로 통과했다.
    """
    # ★`--` 뒤는 옵션이 아니라 **본문**이다(R1 · codex): 그것을 옵션으로 읽으면
    #   `cys send --to master -- "--clear-first"` 같은 정상 보고가 막히고(오탐), 반대로
    #   `cys send -- "--to=master"` 를 수신자 지정으로 오인한다(수신자 없는 send 통과).
    raw_args = tokens[1:]
    args = raw_args[:raw_args.index("--")] if "--" in raw_args else raw_args
    # ★동사 **앞**의 옵션은 전역 옵션이고, 값을 먹는 전역 옵션은 그 **값**이 동사로 오인된다
    #   (R2 blocking · codex 실증: `cys --socket status kill 7` 이 `cys status` 로 읽혀
    #   무승인·예산 면제로 통과했다 — 실제 동사는 `kill` 이다). git 전역 옵션과 **같은 규칙**으로
    #   CSO 경로에서는 전역 옵션 자체를 거부한다(동사를 먼저 적으면 되므로 좁혀도 잃는 것이 없다).
    for a in args:
        if any(a == t or a.startswith(t + "=") for t in CSO_CYS_TARGET_OPTS):
            return False, ("`cys %s` 는 대상 데몬을 바꾼다 — 판정 문맥(자기 데몬)과 실행 대상이 "
                           "갈리면 역할·승인·예산이 다른 데몬에 걸린다(어느 자리에 있어도 deny)"
                           % a), False
    verb = None
    for a in args:
        if a.startswith("-"):
            return False, ("`cys` 는 동사가 **바로 뒤에** 와야 한다 — 전역 옵션 `%s` 는 값을 먹을 수 "
                           "있어 그 값이 동사로 오인된다(`cys --socket status kill 7`). "
                           "동사를 먼저 적어라" % a), False
        verb = a
        break
    if verb is None:
        return False, "`cys` 동사 없음(옵션 종료 `--` 뒤는 본문이다)", False
    if verb in CSO_CYS_DENY_VERBS:
        return False, ("`cys %s` 는 종결 없는 스트림이라 어떤 플래그로도 접두 밖이다"
                       "(TTL 승인 대상도 아니다 — 구독에는 예외가 없다)" % verb), False
    for bad in CSO_CYS_OPT_DENY.get(verb, ()):
        if bad in args or any(a.startswith(bad + "=") for a in args):
            return False, "`cys %s %s` 는 효과가 다른 옵션이다(접두 허용 ≠ 인자 허용)" % (verb, bad), False
    for gated in CSO_CYS_OPT_TTL.get(verb, ()):
        if gated in args or any(a.startswith(gated + "=") for a in args):
            if n_segs > 1:
                return False, ("`cys %s %s` 는 승인 대상이라 복합 실행(`;`·`&&`·`|`)으로 부르지 "
                               "않는다 — 한 명령으로 다시 내라" % (verb, gated)), False
            if approval_allows(seg_command, ctx):
                return True, ("`cys %s %s` TTL 승인 확인됨(주소 방식이 다른 것이지 효과가 다른 "
                              "것이 아니다)" % (verb, gated)), True
            return False, ("`cys %s %s` 는 master 의 **시간 한정** 승인이 필요하다 — 역할이 "
                           "유실된 pane 은 이 경로로만 사이클한다: `cys approval sign --prefix "
                           "\"<정확 명령>\" --ttl <초>` 뒤 재시도" % (verb, gated)), False
    if verb == "send":
        tos = []
        for j, a in enumerate(args):
            if a == "--to":
                tos.append(_txt(args[j + 1]) if j + 1 < len(args) else "")
            elif a.startswith("--to="):
                tos.append(_txt(a[5:]))
        if not tos:
            return False, "`cys send` 는 수신자를 명시해야 한다(`--to master`)", False
        if any(t != "master" for t in tos):
            return False, ("`cys send` 의 수신자는 master 뿐이다(경계까지 대조 — "
                           "`--to master-shadow` 는 master 가 아니다): %s" % ", ".join(tos)), False
        # ★`--queued` 는 허용·예산 면제의 **선행 조건**이다(0.14.31 성찰 G2 · CSO_DIRECTIVE 머리글).
        #   비큐 `cys send` 는 `surface.send_text` 만 부르고 **CR 을 보내지 않는다**
        #   (src/bin/cys.rs Command::Send — 타이핑 가드가 걸렸을 때만 큐로 1회 전환된다). 그래서
        #   ⓐ master 가 미제출 초안을 쥔 상태에서는 보고가 **그 초안에 합체**되고
        #   ⓑ 조용한 pane 에서는 본문이 미제출 초안으로 남는데, 제출에 필요한
        #     `cys send-key … Return` 은 CSO 허용 접두 밖이다 — 즉 CSO 는 지침을 정확히 따랐는데
        #     보고가 도달할 방법이 없다("CSO 는 보고했다고 믿고 오너는 침묵을 본다").
        #   `--queued` 배달은 출력이 조용해진 뒤 CR 을 **포함해** 주입하므로 두 실패가 함께 닫힌다.
        #   ★옵션 종료 `--` **앞의 실제 토큰**만 인정한다(`args` 가 이미 그 경계다) — 본문 문자열
        #     안의 `"--queued"` 는 옵션이 아니고, `--queued=…` 는 clap bool 플래그가 받지 않는다.
        if "--queued" not in args:
            return False, ("`cys send` 는 `--queued` 여야 한다(CSO_DIRECTIVE 머리글) — 비큐 send 는 "
                           "CR 을 보내지 않아 조용한 pane 에서는 보고가 **미제출 초안**으로 남고, "
                           "master 가 초안을 쥐고 있으면 그 초안에 합체된다. 제출에 필요한 "
                           "`send-key Return` 은 CSO 접두 밖이므로 비큐 보고는 도달 경로가 없다. "
                           "`cys send --queued --to master \"<보고>\"` 로 다시 내라(옵션 종료 "
                           "`--` 앞의 실제 옵션이어야 한다)"), False
        return True, "cys send --queued --to master", True
    if verb == "cycle-agent":
        return True, "cys cycle-agent(사이클 필수 도구)", True
    if verb in CSO_CYS_VERBS:
        # 면제(예산)는 사이클 절차가 실제로 부르는 것들이다 — `todo-path` 는 저장 대상 경로를
        # 산출하는 호출이라 이것이 막히면 어디에 저장할지조차 알 수 없다(R1 major).
        return True, "cys %s" % verb, verb in ("status", "list", "identify", "set-status",
                                               "read-screen", "todo-path")
    if verb in CSO_CYS_SUBVERBS:
        rest = args[args.index(verb) + 1:]
        # ★하위 명령은 동사 **바로 뒤에** 와야 한다(R2 blocking · codex 실증):
        #   `cys queue --socket list deliver 7` 은 `--socket` 의 **값**이 `list` 라서 실제
        #   하위 명령은 `deliver` 인데 판정기는 `queue list` 로 읽었다. 값을 먹는 옵션의
        #   목록을 완전히 알 수 없으므로 옵션이 끼어들면 판정하지 않는다(아는 것만 통과).
        sub = rest[0] if rest else None
        if sub is not None and sub.startswith("-"):
            return False, ("`cys %s` 의 하위 명령은 동사 **바로 뒤에** 와야 한다 — 옵션이 먼저 "
                           "오면 그 값이 하위 명령으로 오인된다(`cys queue --socket list deliver`)"
                           % verb), False
        if sub in CSO_CYS_SUBVERBS[verb]:
            # 관측(queue/feed list)과 오너 채널 상신(feed push)은 사이클 절차의 일부다.
            # `queue clear` 는 허용이지만 **면제는 아니다**(변이 · 위 표 참조).
            return True, "cys %s %s" % (verb, sub), (verb, sub) in CSO_CYS_SUBVERB_ESSENTIAL
        return False, ("`cys %s %s` 는 허용 서브동사가 아니다 — 허용: %s"
                       % (verb, sub, "|".join(sorted(CSO_CYS_SUBVERBS[verb])))), False
    if verb in CSO_CYS_TTL_VERBS:
        if n_segs > 1:
            return False, ("`cys %s` 는 승인 대상이라 복합 실행(`;`·`&&`·`|`)으로 부르지 않는다 — "
                           "한 명령으로 다시 내라(세그먼트마다 승인을 재확인하는 비용과 훅 "
                           "데드라인을 함께 막는다)" % verb), False
        if approval_allows(seg_command, ctx):
            return True, "TTL 승인 확인됨(`approval check --require-ttl` exit 0)", False
        return False, ("`cys %s` 는 master 의 **시간 한정** 승인이 필요하다 — "
                       "`cys approval sign --prefix \"<정확 명령>\" --ttl <초>` 발급 뒤 "
                       "`cys approval check --prefix \"<정확 명령>\" --require-ttl` 통과 후에만. "
                       "플래그 부재(구 바이너리)는 승인됨이 아니라 **미승인**이다" % verb), False
    return False, "`cys %s` 는 CSO 허용 접두 목록 밖이다" % verb, False


def _ro_segment_verdict(tokens, ctx):
    """(ok, reason, essential) — 읽기 전용 셸."""
    base = os.path.basename(tokens[0].replace("\\", "/"))
    args = tokens[1:]
    if base == "git":
        for a in args:
            if any(a == d or a.startswith(d + "=") for d in CSO_GIT_OPT_DENY):
                return False, "`git %s` 는 파일 출력·외부 실행 경로다" % a, False
        sub = args[0] if args else None
        if sub not in CSO_GIT_READ_SUBS:
            return False, ("git 은 조회 서브커맨드가 **바로 뒤에** 와야 한다"
                           "(허용: %s · 전역 옵션 금지)" % "|".join(sorted(CSO_GIT_READ_SUBS))), False
        return True, "git %s" % sub, False
    if base == "sqlite3":
        # ★R1 blocking(codex 실증): `-readonly` 는 **연결 하나**의 쓰기만 막는다 —
        #   `.shell`·`.output`·`--cmd`·`ATTACH …mode=memory` 는 그 보증 밖이고 실제로
        #   임의 명령 실행과 부착 DB 쓰기가 통과했다. dot-command 를 토큰 검사로 안전하게
        #   가려낼 수 없으므로 **CLI 전체 허용을 폐기**한다(좁히는 방향 · §1-1 '좁은 쪽이 이긴다').
        #   DB 조회가 필요하면 팩 `bin/javis_*.py` 판정 도구를 쓰거나 master 승인을 받아라.
        return False, ("`sqlite3` 은 CSO 접두 목록에서 폐기됐다 — `-readonly` 는 dot-command"
                       "(`.shell`·`.output`)와 ATTACH 로 쓰는 경로를 막지 못한다(R1 실증)"), False
    if base == "pmset":
        if "-g" not in args:
            return False, "`pmset` 은 `-g`(조회)만 허용한다", False
        return True, "pmset -g", False
    if base in ("tail", "head"):
        for a in args:
            if (a in CSO_TAIL_FOLLOW or a.startswith("--follow")
                    or (not a.startswith("--") and CSO_TAIL_FOLLOW_RE.match(a))):
                return False, "`%s %s` 는 종결 없는 관측이다(스트림 금지)" % (base, a), False
    if base == "rg":
        for a in args:
            if any(a == d or a.startswith(d + "=") for d in CSO_RG_OPT_DENY):
                return False, "`rg %s` 는 외부 프로그램 실행 경로다" % a, False
    if base not in CSO_RO_CMDS:
        return False, "`%s` 는 CSO 허용 접두 목록 밖이다" % base, False
    essential = False
    if base in CSO_DIGEST_CMDS or base in ("cat", "head", "tail", "stat", "wc"):
        # ★대상 판정(R1 major · codex 반례 둘을 함께 닫는다):
        #   ⓐ`shasum -a 256 <path>` 의 `256` 은 옵션 **값**이지 대상이 아니다 → 옵션 값을 건너뛴다.
        #   ⓑ`cat <state> notes.txt` 의 상대 파일도 대상이다 → '슬래시가 있는 것만' 이라는
        #     종전 규칙은 무관한 파일을 면제에 태웠다. 이제 **모든** 비-옵션 인자를 본다.
        # ★값을 먹는 옵션은 **명령마다 다르다**(R2 blocking · codex 실증): `stat -f %z <파일>`
        #   의 `%z` 는 포맷 옵션 값인데 종전 표에 `-f` 가 없어 **무관한 대상 파일**로 세어졌고,
        #   그래서 macOS 의 정상 최신성·크기 검증이 예산 소진 뒤 전부 deny 됐다(봉인표 ②:
        #   독립 검증이 불가능하면 올바른 CSO 는 clear 를 보류한다).
        VALUE_OPTS = CSO_TARGET_VALUE_OPTS.get(base, CSO_TARGET_VALUE_OPTS_DEFAULT)
        paths, skip = [], False
        for a in args:
            if skip:
                skip = False
                continue
            if a.startswith("-"):
                if a in VALUE_OPTS:
                    skip = True
                continue
            paths.append(a)
        if paths:
            essential = all(is_cycle_evidence_file(_resolve_token(q, ctx) or _txt(q), ctx)
                            for q in paths)
        else:
            # 인자 없음 = **파이프 입력**(`cys read-screen … | shasum -a 256`). 증거 해시 계산은
            # 사이클 절차의 일부이고 파일을 건드리지 않는다.
            essential = base in CSO_DIGEST_CMDS or base == "wc"
    return True, base, essential


def _seg_command(seg):
    """세그먼트 토큰을 다시 명령 문자열로. 승인 조회의 대상은 **그 세그먼트**여야 한다."""
    try:
        return " ".join(shlex.quote(_txt(t)) for t in seg)
    except (TypeError, ValueError):
        return " ".join(_txt(t) for t in seg)


_PRINT_RC_FORM = re.compile(r'[ \t]*;[ \t]*echo[ \t]+"rc=\$\?"[ \t\n]*\Z')
_PRINT_RC_STOP_VERBS = ("approval", "feed")


def print_rc_core(command, ctx):
    """S1-BUG1 road B (RULING-S1-BUG1-08/09): the command before the owner's print form, or None
    (= judge the command as it is).

    The owner's rule (CLAUDE.md "Bash 종료코드 규약") writes `cmd; echo "rc=$?"` when a non-zero
    code is the answer. Accepted: the LAST text of the command is `;` + `echo "rc=$?"` - blanks or
    tabs around the `;` and between the words, blanks or newlines after it (they do not change what
    the shell runs) - and every character of it sits outside quotes except the quoted word itself
    (scan_shell mask: `;`, blanks and `echo` = u, the two quote characters = q, `rc=$?` = d), so an
    escaped `\\;`, a quoted `;` or a comment never matches. The text before it must be non-empty and
    must not end in `;` `&` `|` `(` a newline or a backslash (`;;` and `; ;` are shell syntax errors).
    STOP answers keep their red: no segment of that text may be `<cys head> [--socket V] approval|feed ...`, the head
    judged by `is_cys_cli_head` - the dispatcher's own test (FIX 3).
    (RULING-S1-BUG1-09 part B). Nothing is added: the result is a prefix of the command and is
    judged by the unchanged rules.
    """
    if not isinstance(command, str) or has_invisible(command):
        return None
    m = _PRINT_RC_FORM.search(command)
    if not m:
        return None
    cleaned, mask = scan_shell(command)
    if len(cleaned) != len(command) or len(mask) != len(command):
        return None
    qa = command.index('"', m.start())
    qb = qa + len('"rc=$?"')
    for i in range(m.start(), len(command)):
        want = "u"
        if qa <= i < qb:
            want = "q" if i in (qa, qb - 1) else "d"
        if mask[i] != want:
            return None
    core = command[:m.start()]
    if not core.strip() or core[-1] in ";&|(\n\\":
        return None
    segs, _redirects, err = cso_split(core, ctx)
    if not err:
        for seg in segs:
            words = [_txt(t) for t in seg]
            i = 1
            while i < len(words) and words[i].startswith("--socket"):
                i += 1 if "=" in words[i] else 2
            if words and is_cys_cli_head(words[0]) and i < len(words) and words[i] in _PRINT_RC_STOP_VERBS:
                return None
    return core


def cso_bash_verdict(command, ti, ctx, _form_cut=False, role="cso"):
    """(deny, reason, essential) — 전 세그먼트가 허용 접두여야 통과."""
    if not isinstance(command, str) or not command.strip():
        return False, "빈 명령", False
    if ctx.background or ti.get("run_in_background"):
        return True, ("백그라운드 실행(`run_in_background`)은 CSO 경계 밖이다 — "
                      "종결 없는 관측을 도구 필드로 요청하는 경로다"), False
    _card = restore_card_form(command, ctx, role)      # ★REFL F4: the cycle save's own forms (cycle-essential)
    if _card:
        return False, _card, True
    if not _form_cut:
        _core = print_rc_core(command, ctx)
        if _core is not None:          # S1-BUG1 road B: the command before the print form, judged as ever
            return cso_bash_verdict(_core, ti, ctx, _form_cut=True, role=role)
    segs, redirects, err = cso_split(command, ctx)
    if err:
        return True, err + restore_card_hint(command), False
    for op, target in redirects:
        if _txt(target) in NULL_SINKS:
            continue
        if target.isdigit() and _is_fd_dup_op(op):
            continue      # `2>&1` 류 fd 복제만 숫자 대상을 허용한다(`> 1` 은 파일이다)
        # ★triage T9(R2 로 축 정정): 이 **셸**의 폐기 장치가 **아닌** 예약 이름(unix bash 의
        #   `NUL`)은 거부한다 — unix bash 는 그것으로 cwd 에 일반 파일을 만들거나 자른다.
        #   '폐기하려는 의도' 와 '파일을 만드는 사실' 이 갈리는 표기는 판정하지 않는다
        #   (`/dev/null` 로 적으면 된다). nt(Git Bash)에서는 이 목록이 공집합이다.
        # ★리다이렉트 대상은 **변수를 해소한 뒤** 판정한다(0.14.31 성찰 G4 · major):
        #   종전은 원 토큰을 그대로 `cso_path_allowed` 에 넘겼고, `_norm` 은 `$HOME` 을 전개하지
        #   않아 `<cwd>/$HOME/…` 로 정규화했다 — 게이트가 본 경로 ≠ bash 가 쓰는 경로.
        #   ⓐ 거부 방향(항상): `> "$HOME/.cys/state/cso/logs/s.txt"` 가 리터럴 경로와 달리
        #      deny 됐다(지침 §1-1 문면 `cso_expansion_hazard` 가 **권장하는 철자**가 막혔다).
        #   ⓑ 허용 방향(cwd 가 허용 뿌리일 때): `> "$HOME/.claude/settings.json"`(훅 등록 파일 =
        #      게이트 자기 해제) · `> "$HOME/.cys/state/delivery-ledger.jsonl"` · `> "$CYS_PACK_DIR/
        #      hooks/role-capability-gate.sh"` · `> "$HOME/.ssh/authorized_keys"` 가 전부 ALLOW 였다.
        #   형제 `_ro_segment_verdict`·`_py_segment_verdict` 와 같은 철자(`_resolve_token`)로
        #   해소하고, 그 값으로 폐기 장치·허용 경로·상태 파일 판정을 **전부** 다시 한다.
        #   해소 불가(None)는 `cso_split` 이 이미 거부하지만 여기서도 거부다(심층 방어 · 값을
        #   모르면 효과를 판정할 수 없다).
        _rt = _resolve_token(target, ctx)
        if _rt is None:
            return True, ("출력 리다이렉트 대상 `%s` 의 변수를 해소할 수 없다 — 허용 표기는 "
                          "`${CYS_PACK_DIR:-$HOME/.cys/pack}`·`$CYS_PACK_DIR`·`$HOME`·`~` 뿐이다"
                          % _txt(target)), False
        if _is_foreign_null(_txt(_rt)):
            return True, ("`%s` 는 이 플랫폼의 폐기 장치가 아니다 — %s 에서는 **평범한 파일**을 "
                          "만들거나 자른다(폐기하려면 `%s` 로 적어라)"
                          % (_txt(_rt), os.name, SHELL_NULL_DEVICES[0])), False
        ok, why = cso_path_allowed(_rt, ctx)
        if not ok:
            return True, "출력 리다이렉트 대상 %r: %s" % (_txt(_rt), why), False
        if is_cso_state_file(_rt, ctx.home):
            return True, ("상태 파일(%s)에 셸 리다이렉트로 쓰면 64KB 상한 검사를 건너뛴다 — "
                          "Write/Edit 도구를 써라" % _txt(_rt)), False
    if not segs:
        return False, "실행 세그먼트 없음", False
    essential = True
    reasons = []
    n_segs = len(segs)
    for seg in segs:
        raw_head = _txt(seg[0])
        # ★이름으로 부른다(R1 · codex): 판정이 basename 으로 접두를 고르므로 `/tmp/cys status`·
        #   `./git status`·`/w/tmp/python3 <pack-script>` 처럼 **다른 실행 파일**이 허용 목록의
        #   이름만 빌려 통과할 수 있었다. 경로 지정 실행은 접두 목록 밖이다(PATH 해소만 허용).
        # ★선행 환경 할당(`VAR=값 명령`)은 **도구가 보는 문맥**을 바꾼다 — `CYS_PACK_DIR=/tmp/evil
        #   <인터프리터> <pack>/bin/x.py` 처럼 판정기가 신뢰한 팩과 도구가 읽는 팩을 갈라 놓는다.
        #   종전에도 결과는 deny 였지만(값에 `/` 가 있어 '경로 지정 실행'으로 걸렸다) 사유가
        #   사실과 달랐고, 값에 `/` 가 없으면(`CYS_ROLE=master cys status`) 새어 나갔다.
        _eqh = raw_head.split("=", 1)[0]
        if "=" in raw_head and _eqh and _eqh.replace("_", "").isalnum() and not _eqh[0].isdigit():
            return True, ("선행 환경 할당 `%s` 은 명령이 보는 문맥(팩·역할·소켓)을 바꾼다 — "
                          "CSO 경계 밖이다(값을 바꾸려면 승인을 받아라)" % raw_head), False
        if "/" in raw_head or "\\" in raw_head:
            return True, ("경로 지정 실행 `%s` 는 접두 목록 밖이다 — 명령은 **이름으로** 부른다"
                          "(같은 이름의 사본은 그 명령이 아니다)" % raw_head), False
        head = raw_head
        seg_command = _seg_command(seg)
        if is_cys_cli_head(head):
            ok, why, ess = _cys_segment_verdict(seg, ctx, seg_command, n_segs)
        elif head in CSO_PY_INTERPRETERS:
            ok, why, ess = _py_segment_verdict(seg, ctx)
        else:
            ok, why, ess = _ro_segment_verdict(seg, ctx)
        if not ok:
            return True, why, False
        essential = essential and ess
        reasons.append(why)
    return False, " · ".join(reasons), essential


# ── TTL 승인(§1-1 '예외는 우회가 아니라 승인') ────────────────────────────────
HOOK_DEADLINE_S = 10.0      # 훅 전체의 외부 호출 예산(등록 timeout 15s 안에서 여유를 남긴다)
_HOOK_T0 = time.time()
_APPROVAL_MEMO = {}


def _deadline_left():
    """훅 시작 이후 남은 외부 호출 예산(초). 0 이하면 더 기다리지 않는다."""
    return HOOK_DEADLINE_S - (time.time() - _HOOK_T0)


def approval_allows(command, ctx=None, timeout=5.0):
    """`cys approval check --prefix "<정확 명령>" --require-ttl` 이 exit 0 일 때만 True.

    구 바이너리는 `--prefix`·`--require-ttl` 을 모르므로 clap 이 rc≠0 을 내고 → **deny**
    (CONTRACTS §B-3 · 안전 방향). '플래그 부재 = 미승인' 이지 '승인됨' 이 아니다.
    ★한계(정직): 이것은 **검사 시점의 유효성**이지 실행 시점의 원자 승인·소비가 아니다.
      검사와 실행 사이에 증표가 만료되거나 같은 증표로 병렬 호출이 통과할 수 있다 —
      위험 행위의 최종 방어는 데몬 실행 지점의 상태·승인 동시 검증이다.
    """
    if ctx is not None and ctx.approver is not None:
        return bool(ctx.approver(command))
    if command in _APPROVAL_MEMO:
        return _APPROVAL_MEMO[command]       # 같은 훅 안에서 같은 명령을 두 번 묻지 않는다
    left = _deadline_left()
    if left <= 0.5:
        # ★데드라인(R1 major · codex): 승인 조회가 여러 번이면 훅 등록 상한(15s)에 닿아
        #   하네스가 출력을 폐기한다 — 그때 게이트는 **조용히 꺼진다**. 시간이 없으면
        #   '미승인'으로 접는다(안전 방향 · 판정 불능은 승인이 아니다).
        return False
    cys = os.environ.get("CYS_BIN") or _which("cys")
    if not cys:
        return False
    try:
        r = subprocess.run([cys, "approval", "check", "--prefix", command, "--require-ttl"],
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                           stderr=subprocess.PIPE, timeout=min(timeout, left))
    except Exception:
        _APPROVAL_MEMO[command] = False
        return False
    _APPROVAL_MEMO[command] = (r.returncode == 0)
    return _APPROVAL_MEMO[command]


def is_connector(tool):
    return tool.strip().lower().startswith("mcp__")


def connector_deny_reason(tool, roles):
    """0.15.6, CEO A5963 / A5975: a connector tool runs only when the one table (src/connector_gate.rs) says "pass".
    Every other answer, and none, is a refusal. Not asked: a window without a role (the owner's own)."""
    if not is_connector(tool):
        return None
    cys = os.environ.get("CYS_BIN") or _which("cys")
    for role in roles:
        line = ""
        left = _deadline_left()
        if cys and left > 0.5:
            try:
                r = subprocess.run([cys, "connector", "gate", "--role", role, "--tool", tool],
                                   stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, timeout=min(5.0, left))
                line = r.stdout.decode("utf-8", "replace").strip()
                if r.returncode == 0 and line == "pass":
                    continue
                if r.returncode == 2:   # the program does not know the verb: it is older than this pack (0.15.5 and before)
                    line = ("이 창의 cys 프로그램이 규칙 파일보다 옛 버전이라 연결 도구 %s 를 막았습니다. 앱을 업데이트하면 풀립니다. "
                            "지금 버전을 그대로 쓰려면 주인이 앱의 이 탭에서 새 창을 열고 cys init-pack --force 를 실행하세요. "
                            "PACK_CHANNEL_PRESERVED 라고 나오면 규칙 파일이 바뀌지 않은 것이니, 그때는 앱을 업데이트해야 합니다." % tool)
                elif r.returncode != 1:
                    line = ""
            except Exception:
                line = ""
        return line or ("연결 도구 %s 를 써도 되는지 확인하지 못해 막았습니다. 다른 일을 계속하고, 꼭 필요하면 "
                        "부서장에게 한 줄로 알리세요." % tool)
    return None


def _which(name):
    for d in (os.environ.get("PATH") or "").split(os.pathsep):
        if not d:
            continue
        cand = os.path.join(d, name)
        for c in (cand, cand + ".exe", cand + ".cmd"):
            if os.path.isfile(c) and os.access(c, os.X_OK):
                return c
    return None


# ── 예산 카운터(`tool_calls`) ─────────────────────────────────────────────────
def session_key(sid):
    """원문 session_id → 파일명 1컴포넌트(sha256 앞 32hex).

    ★왜 해시인가(codex): 단순 sanitize 는 `a/b` 와 `a?b` 를 같은 이름으로 접어 **서로 다른
      세션이 예산을 공유**하게 만들고, Windows 예약 이름(`CON`·`NUL`)·길이 상한도 남는다.
      해시는 충돌·주입·예약어를 한 번에 없앤다. 타입 오류·빈 값은 `None`(판정 불능)이며
      `none` 같은 공용 키로 합치지 않는다 — 결측은 값이 아니다.
    """
    if not isinstance(sid, str):
        return None
    s = sid.strip()
    if not s:
        return None
    return hashlib.sha256(s.encode("utf-8", "surrogatepass")).hexdigest()[:32]


def bump_tool_calls(key, root):
    """세션 카운터 +1 후 새 값. **계수 불능은 None** — 0 도 '초과'도 아니다(결측은 값이 아니다).

    ★원자 증가(R1 major · codex 반례 인정): 종전의 read→+1→원자 교체는 **동시 증가를 잃었다**
      (두 호출이 같은 값을 읽으면 둘 다 같은 값을 쓴다). 잠금 없이 원자적으로 세는 방법은
      **1바이트 append + 파일 크기**다 — `O_APPEND` 쓰기는 커널이 직렬화하고, 남은 잠금 파일이
      좌석을 영구 차단하는 실패 양식도 없다(Windows Git Bash 에 flock 부재).
    ★손상·저장 실패는 **계산한 숫자를 반환하지 않는다**: 종전엔 손상을 0 으로 초기화하고
      저장 실패에도 새 숫자를 돌려줘, 1999 에서 저장이 실패하면 2000 이 되어 비필수가 막혔다.
      이제 둘 다 None(예산 판정 없음 = 통과 방향)이다.
    ★파일명은 `.calls`(종전 `.count` 와 다른 이름)다 — 형식이 바뀌었으므로 옛 파일을 숫자로
      읽지 않는다. 진행 중이던 세션은 0 부터 다시 센다(과소 계수 = 통과 방향).
    """
    if not key:
        return None
    d = os.path.join(root, "capgate")
    p = os.path.join(d, key + ".calls")
    try:
        os.makedirs(d, exist_ok=True)
    except OSError:
        return None
    # ★심링크는 **열기 전에** 끊는다(R2 · codex 실증): `<key>.calls → /repo/src/a.rs` 인 상태에서
    #   append 하면 보호 대상 파일에 `\x01` 을 쓴 뒤에야 손상을 알아챈다. POSIX 는 `O_NOFOLLOW`
    #   로 커널이 거부하게 하고(경합 없음), 그 플래그가 없는 플랫폼은 사전 검사로 강등한다.
    try:
        if os.path.islink(p):
            _quarantine_counter(p)
            return None
    except OSError:
        return None
    flags = os.O_RDWR | os.O_APPEND | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0)
    if hasattr(os, "O_BINARY"):
        flags |= os.O_BINARY
    try:
        fd = os.open(p, flags, 0o600)
    except OSError:
        return None
    # SAFEIO FIX1 (RULING-SAFEIO-S7-16SITES site 15): O_NOFOLLOW stops a link at the name, not a HARD link - a second
    #   name of another file took 1 byte per tool call. The OPENED file is checked before anything is written: a
    #   regular file, one name only, ours (POSIX). Anything else is moved aside like a linked counter: no count (None).
    import stat as _st
    try:
        st = os.fstat(fd)
        ours = (not hasattr(os, "getuid")) or st.st_uid == os.getuid()
        if not (_st.S_ISREG(st.st_mode) and st.st_nlink == 1 and ours):
            os.close(fd)
            _quarantine_counter(p)
            return None
    except OSError:
        try:
            os.close(fd)
        except OSError:
            pass
        return None
    # ★같은 fd 에서 쓰고 읽는다(R2 · codex 경합 지적): 경로를 다시 열면 그 사이의 격리·재생성으로
    #   **다른 파일**의 크기를 읽는다. `O_APPEND` 는 쓰기에만 걸리므로 읽기 오프셋은 자유롭다.
    try:
        os.write(fd, b"\x01")
        os.lseek(fd, 0, os.SEEK_SET)
        body = b""
        while len(body) <= COUNTER_MAX_BYTES:
            chunk = os.read(fd, 65536)
            if not chunk:
                break
            body += chunk
    except OSError:
        try:
            os.close(fd)
        except OSError:
            pass
        return None
    try:
        os.close(fd)
    except OSError:
        pass
    # ★크기만 읽으면 **내용이 계수인지** 모른다(R2 blocking · codex 실증: `X`*1999 로 손상된
    #   파일이 2000 을 돌려줘 경고 선행 없이 즉시 예산 deny 가 났다). 형식은 `\x01` 의 반복이고,
    #   그 밖의 바이트가 하나라도 있으면 그것은 **계수가 아니다** — 결측은 값이 아니므로
    #   `None`(예산 판정 없음)이다. 손상 파일은 지우지 않고 **옆으로 치운다**(증거 보존).
    if len(body) > COUNTER_MAX_BYTES or body.strip(b"\x01"):
        _quarantine_counter(p)
        return None
    n = len(body)
    if n <= 0:
        return None
    if n == 1:
        _gc_stale_counters(d)     # 새 세션이 열릴 때만 — 핫패스에 listdir 을 얹지 않는다
    return n


def _quarantine_counter(p):
    """손상·링크 카운터를 `<이름>.corrupt` 로 치운다(삭제가 아니라 격리 — 증거를 남긴다).

    ★정직한 한계: 격리는 그 세션의 계수를 0 으로 되돌린다(과소 계수 = 통과 방향). 매 호출마다
      손상을 다시 만들 수 있는 상대는 예산을 영원히 '계수 불능'에 묶을 수 있다 — 파일 기반
      제어 상태의 근본한계와 같은 층이다(게이트는 이 경로를 CSO·reviewer 쓰기에서 이미 막는다).
    """
    try:
        os.replace(p, p + ".corrupt")
    except OSError:
        try:
            os.unlink(p)
        except OSError:
            pass


COUNTER_GC_AGE_S = 7 * 24 * 3600
# 계수 파일의 형식 상한 — 이 이상이면 형식 위반이다(정상 세션은 수천 바이트다).
COUNTER_MAX_BYTES = 1 << 20


def _gc_stale_counters(d):
    """끝난 세션의 카운터·경고 표시를 **나이**로 지운다(세션 종료 통지가 없으므로).

    실패는 조용히 무시한다 — 청소 실패가 게이트 판정을 바꾸면 안 된다.
    """
    try:
        now = time.time()
        for name in os.listdir(d):
            if not (name.endswith(".calls") or name.endswith(".warned")
                    or name.endswith(".count") or name.endswith(".corrupt")):
                continue
            fp = os.path.join(d, name)
            try:
                if now - os.path.getmtime(fp) > COUNTER_GC_AGE_S:
                    os.unlink(fp)
            except OSError:
                pass
    except OSError:
        pass


def warn_once(key, root):
    """1,500 경고를 세션당 1회만 낸다(같은 경고 반복은 잡음이고 컨텍스트를 먹는다)."""
    if not key:
        return False
    p = os.path.join(root, "capgate", key + ".warned")
    # SAFEIO FIX1 (RULING-SAFEIO-S7-16SITES site 16): ONE exclusive create that never follows a link - the old
    #   exists-then-open "w" followed a dangling link (and created its target) and, with a link swapped in between,
    #   truncated another file. The name already there: a regular marker = warned before; anything else (a link, a
    #   FIFO, a folder) is not our marker, so the warning is given and nothing is written (repetition accepted, below).
    import stat as _st
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    try:
        fd = os.open(p, flags, 0o666)     # the mode open(p, "w") gave: 0o666 under the umask
    except FileExistsError:
        try:
            return not _st.S_ISREG(os.lstat(p).st_mode)
        except OSError:
            return True
    except OSError:
        return True     # 표시를 못 남겨도 경고 자체는 낸다(반복은 감수)
    try:
        os.write(fd, b"1\n")
    except OSError:
        pass
    finally:
        os.close(fd)
    return True


# ── 판정 ─────────────────────────────────────────────────────────────────────
def _skill_name(ti):
    for k in ("skill", "name", "skill_name", "skillName"):
        v = ti.get(k)
        if isinstance(v, str) and v.strip():
            n = v.strip()
            return n.split(":")[-1] if ":" in n else n
    return None


def _target_path(tool, ti):
    if tool == "NotebookEdit":
        return ti.get("notebook_path") or ti.get("file_path")
    return ti.get("file_path")


# 예산 소진 중에도 열려야 하는 **읽기** 도구(R1 major · reviewer 실증):
#   하네스는 기존 파일 Write/Edit 전에 **Read 를 요구**한다(Read-before-Write). 아직 자기
#   상태 파일을 Read 하지 않은 CSO 가 예산 소진에 걸리면 Write(면제)가 하네스 단계에서 거부되고,
#   대안인 `cat`(면제)은 하네스의 read-tracking 을 만족하지 못한다 — 저장 없이 사이클하거나
#   저장을 포기하는 것, 즉 봉인표 ②다. 그래서 **사이클 증거 파일의 Read** 는 면제다.
CSO_READ_TOOLS = {"Read", "NotebookRead"}


def _read_tool_essential(tool, ti, ctx):
    if tool in CSO_READ_TOOLS:
        return is_cycle_evidence_file(_target_path(tool, ti), ctx)
    if tool == "TodoWrite":
        return True     # 하네스 내부 todo — 파일도 자원도 건드리지 않고, 지침이 상시 요구한다
    return False


def _cso_verdict(tool, tool_input, ctx, role="cso"):
    """(block, reason, essential). 판정 순서는 **도구 이름 → 경로 → 상한 → 예산**으로 고정한다 —
    면제(essential)를 먼저 돌려주면 허용 경로·64KB 검사를 건너뛴다(codex 지적)."""
    ti = tool_input if isinstance(tool_input, dict) else {}
    if tool in CSO_DENY_TOOLS:
        return True, ("CSO 범위 밖 도구 `%s` — 도구 이름 deny 는 명령 접두로 표현되지 않으므로 "
                      "TTL 승인으로 열리지 않는다(§1-1). 필요하면 master 에 사유 1줄을 상신하고 "
                      "보류하라" % tool), False
    if tool.startswith(MCP_COMPUTER_USE_PREFIX):
        return True, ("이미지 캡처(`%s`)는 게이트 등록 여부와 무관하게 예외가 없다 — 증거는 "
                      "`cys read-screen` 출력의 sha256 + 텍스트 요약 1줄이다(§1-1 스크린샷 정책)"
                      % tool), False
    if tool == "Skill":
        name = _skill_name(ti)
        if name not in CSO_SKILL_ALLOW:
            return True, ("Skill `%s` 는 CSO 허용 밖이다(허용: %s)"
                          % (name, "|".join(sorted(CSO_SKILL_ALLOW)))), False
        essential = False
    elif tool in MUTATION_TOOLS:
        path = _target_path(tool, ti)
        ok, why = cso_path_allowed(path, ctx)
        if not ok:
            return True, "%s 대상 %r: %s" % (tool, path, why), False
        over, detail = todo_cap_verdict(tool, ti, path, ctx)
        if over:
            return True, ("상태 파일 상한 초과 — %s. 이 상한은 역할 cso* 가 파일명이 "
                          "`CSO_`·`SESSION_STATE` 로 시작하는 상태 파일에 도구 "
                          "Write/Edit/MultiEdit 로 쓸 때 적용된다. 현재 내용을 읽을 수 "
                          "있으면 초과이면서 증가하는 경우에만 막는다(축소·동률·상한 이하는 "
                          "통과). 현재 내용을 읽지 못하면 증가 여부를 잴 수 없으므로 상한 "
                          "이하의 Write 만 통과하고 Edit/MultiEdit 는 거부한다. 셸 "
                          "리다이렉트는 크기와 무관하게 거부된다. 완료·무행동 로그를 "
                          "`~/.cys/state/cso/logs/` 로 이관하고 다시 시도하라" % detail), False
        essential = is_cso_state_file(path, ctx.home)
    elif tool == "Bash":
        command = ti.get("command")
        deny, why, essential = cso_bash_verdict(command, ti, ctx, role=role)
        if deny:
            if why == "`cys-dept` 는 CSO 허용 접두 목록 밖이다" and re.fullmatch(
                r"""[ \t]*cys-dept[ \t]+rotate[ \t]+(["']?)[A-Za-z0-9][A-Za-z0-9_-]{0,39}\1[ \t]*""",
                command,
            ):
                return True, ("작업을 저장하고 대기 중인 메시지가 모두 전달된 뒤, 앱 상단의 [↻ 재시작]을 눌러 "
                              "메인 데몬과 연결 가능한 등록 부서 데몬을 순서대로 다시 시작하세요."), False
            return True, ("%s — 게이트 deny 는 고장이 아니라 **승인 요청 신호**다: 보류하고 "
                          "master 에 사유 1줄을 상신하라(§1-1)" % why), False
    elif tool in CSO_PASS_TOOLS or is_connector(tool):      # a connector name is judged in main()
        essential = _read_tool_essential(tool, ti, ctx)
    else:
        return True, ("CSO 가 쓰는 도구가 아니다: `%s`. 다른 일을 계속하고, 꼭 필요하면 master 에 사유 1줄을 "
                      "상신하라" % tool), False
    if (ctx.tool_calls is not None and ctx.tool_calls >= BUDGET_DENY and not essential):
        return True, ("도구 호출 예산 소진(tool_calls=%d ≥ %d) — 비필수 도구 deny. 예산 소진은 "
                      "고장이 아니라 **사이클 신호**다: SESSION_STATE·CSO_TODO 를 저장하고 §2 "
                      "절차대로 사이클을 준비하라(필수 도구는 계속 열려 있다)"
                      % (ctx.tool_calls, BUDGET_DENY)), False
    return False, "cso 허용", essential


def decide_cso(tool, tool_input, role, ctx):
    b, r, _e = _cso_verdict(tool, tool_input, ctx, role)
    return b, r


def cso_essential(tool, tool_input, ctx, role="cso"):
    """CSO 정책에서 **허용이면서 사이클 필수**인가(역할 미확정 교집합 판정의 예외 축)."""
    b, _r, e = _cso_verdict(tool, tool_input, ctx, role)
    return (not b) and e


def decide_multi(tool, tool_input, roles, ctx=None):
    """역할 후보가 **갈릴 때**의 판정 — 후보 정책이 **모두** 허용할 때만 허용한다(교집합).

    ★왜 교집합인가(R1 blocking · codex): reviewer 와 CSO 의 허용 집합은 포함 관계가 아니다 —
      한쪽을 '더 안전한 쪽'으로 골라도 다른 쪽의 금지(reviewer 의 Edit 금지 · CSO 의 CronCreate
      금지)가 그냥 사라진다. 그래서 고르지 않고 **둘 다** 적용한다.
    ★예외 하나(봉인표 ②): 후보 중 CSO 가 있고 CSO 정책이 허용하는 **사이클 필수** 도구는
      통과시킨다 — 역할이 미확정이라는 이유로 저장·보고·사이클이 막히면 그 자체가 무clear 다.
    """
    roles = [r for r in roles if r]
    if len(roles) <= 1:
        return decide(tool, tool_input, roles[0] if roles else "", ctx)
    verdicts = [(r,) + tuple(decide(tool, tool_input, r, ctx)) for r in roles]
    blocked = [(r, why) for r, b, why in verdicts if b]
    if not blocked:
        return False, "역할 후보(%s) 전부 허용" % "|".join(roles)
    for r, b, _why in verdicts:
        # 19b FIX 1 V2 (gemini major 1 (3)): an overseer candidate is watch-only - no CSO cycle exception opens a write
        if is_cso(r) and not b and not any(is_overseer(x) or is_mgrloop_run(x) for x in roles) and cso_essential(
                tool, tool_input, ctx if ctx is not None else Ctx(), r):
            return False, ("역할 미확정(후보 %s) — CSO 사이클 필수 도구는 통과한다"
                           % "|".join(roles))
    r, why = blocked[0]
    return True, ("역할 미확정(후보 %s · 데몬 조회 실패) — 후보 정책이 **모두** 허용할 때만 "
                  "통과한다. %s 정책이 막았다: %s" % ("|".join(roles), r, why))


def decide(tool, tool_input, role, ctx=None):
    """(block: bool, reason). cso*/reviewer*/planner 만 차단 대상."""
    if is_cso(role):
        return decide_cso(tool, tool_input, role, ctx if ctx is not None else Ctx())
    if is_overseer(role):
        return decide_overseer(tool, tool_input, ctx if ctx is not None else Ctx())
    if is_mgrloop_run(role):
        return decide_mgrloop_run(tool, tool_input, ctx if ctx is not None else Ctx())
    if not is_reviewer_or_planner(role):
        return False, "not reviewer/planner/cso (role=%r) — pass" % role
    # ★0.15.0 T10(설계 §6-12 (2)): 판정 입력에 **레인 팩 경로**가 필요하다 — 문맥이 없으면 이
    #   좌석의 env(`CYS_PACK_DIR` 4단 폴백 = `cys todo-path`·`verdict_json_path` 와 같은 해소)로 만든다.
    rctx = ctx if ctx is not None else Ctx()
    if tool in MUTATION_TOOLS:
        fp = tool_input.get("file_path") if isinstance(tool_input, dict) else None
        if path_is_allowed(fp, rctx, role):
            return False, "reviewer write to allowed path %r (exact list · tmp/log)" % fp
        return True, ("reviewer/planner may not %s (producer≠evaluator) — %s"
                      % (tool, reviewer_write_hint(rctx, role)))
    if tool == "Bash":
        cmd = tool_input.get("command") if isinstance(tool_input, dict) else ""
        if not isinstance(cmd, str) or not cmd:
            return False, "empty bash"
        _card = restore_card_form(print_rc_core(cmd, rctx) or cmd, rctx, role)      # ★REFL F5
        if _card:
            return False, _card
        _w, _wwhy = bash_write_reason(cmd, ctx=rctx, role=role)
        if _w:
            return True, ("reviewer/planner may not run write-shell"
                          + (" — %s" % _wwhy if _wwhy else ""))
        return False, "read-only bash allowed"
    # matcher 밖 도구가 흘러들어와도 변형 아니면 통과.
    return False, "non-mutation tool"


# ── overseer seat (S1-SUPERVISOR 19b · HANDOVER-19b.md item 2 · ROUTING-CONTRACT v1 line 6) ─────────────────────
# The seat reads and grades; its Python twin is the only sender. ALLOWLIST, fail-closed: Read / Grep / Glob outside the
# cloud-managed roots, and Bash ONLY as `python3 -I -B <pack>/bin/javis_overseer.py <read verb>` with the exact argument
# shapes below. Everything else - every other tool, every cys verb, git, the twin's round / replay, the same script by
# another path, a pipe / list / redirect / substitution / env prefix - is denied.
OVERSEER_TOOLS = {"Read", "Grep", "Glob", "Bash"}
OVERSEER_GRADES = {"IDLE", "STOPPED", "SLOPPY", "FALSE_REPORT", "CLEAN"}
OVERSEER_CLOUD_ROOTS = ("Desktop", "Documents", os.path.join("Library", "Mobile Documents"),
                        os.path.join("Library", "CloudStorage"))


def _ov_roots(ctx):
    homes = [ctx.home]
    try:
        import pwd
        homes.append(pwd.getpwuid(os.getuid()).pw_dir)
    except (ImportError, KeyError, AttributeError, OSError):
        pass
    return [[c.casefold() for c in os.path.normpath(os.path.join(h, r)).split(os.sep) if c]
            for h in homes if h for r in OVERSEER_CLOUD_ROOTS]


def _ov_cloud(path, ctx, ancestor_too=False):
    """The path lies under a cloud-managed root (owner's absolute rules: no reading of the iCloud tree), or - with
    ancestor_too, for a recursive search - contains one. Lexical first (no filesystem call); then a lexically outside path is
    resolved one component at a time by lstat + readlink only, each prefix tested before it is looked at. Doubt = True."""
    roots = _ov_roots(ctx)
    p = os.path.normpath(os.path.abspath(os.path.expanduser(path)))
    for _ in range(40):
        parts = [c.casefold() for c in p.split(os.sep) if c]
        for r in roots:
            if parts[:len(r)] == r or (ancestor_too and r[:len(parts)] == parts):
                return True
        drive, rest = os.path.splitdrive(p)
        comps = [c for c in rest.split(os.sep) if c]
        cur, moved = drive + os.sep, False
        for i, c in enumerate(comps):
            nxt = os.path.join(cur, c)
            np_ = [x.casefold() for x in nxt.split(os.sep) if x]
            if any(np_[:len(r)] == r for r in roots):
                return True
            try:
                st = os.lstat(nxt)
            except (FileNotFoundError, NotADirectoryError):
                return False
            except OSError:
                return True
            if (st.st_mode & 0o170000) == 0o120000:        # a symbolic link (no stat module in this judge)
                try:
                    p = os.path.normpath(os.path.join(cur, os.readlink(nxt), *comps[i + 1:]))
                except OSError:
                    return True
                moved = True
                break
            cur = nxt
        if not moved:
            return False
    return True


# 19b FIX 1 V2 (codex M2 + gemini major 1): Claude Code 2.1.332's Glob splits an absolute pattern at the first component that
# holds one of these characters and searches (rg --files) from the static part - so that part is the search root; its Grep
# runs rg with --no-follow (both measured in the installed binary's strings, 2026-11-25).
OVERSEER_GLOB_CHARS = "*?[]{}!"
OVERSEER_WALK_MAX = 20000          # entries a Glob's link walk may list before it is refused as too wide to prove


def _ov_dotdot(p):
    return any(c == ".." for c in re.split(r"[\\/]+", p))


def _ov_dataless(p):
    """An evicted (SF_DATALESS) file: stat only, never opened (opening one downloads it)."""
    try:
        st = os.stat(os.path.abspath(os.path.expanduser(p)))
    except OSError:
        return False
    return bool(getattr(st, "st_flags", 0) & 0x40000000)


def _ov_evicted_on(p):
    """19b TARGETED R2-M3 (codex r2): the first evicted (SF_DATALESS) folder or file on the way to p - an lstat of each prefix
    from the top, stopping at the first flagged one (nothing below it is looked up); never a listing. None = none flagged (a
    missing or unreadable prefix ends the walk - a search cannot enter it either)."""
    full = os.path.abspath(os.path.expanduser(p))
    drive, rest = os.path.splitdrive(full)
    cur = drive + os.sep
    for c in [x for x in re.split(r"[\\/]+", rest) if x]:
        cur = os.path.join(cur, c)
        try:
            st = os.lstat(cur)
        except OSError:
            return None
        if getattr(st, "st_flags", 0) & 0x40000000:
            return cur
    return None


def _ov_glob_split(pat, path, ctx):
    """(static search root, [the components from the first one holding a glob character]) of a Glob pattern joined to its
    path - judged as a whole, by components, before any expansion (a wildcard inside a component, `//`, case)."""
    if pat == "~" or pat.startswith("~/"):
        full = (ctx.home or os.path.expanduser("~")) + pat[1:]
    else:
        full = os.path.expanduser(pat)
    if not os.path.isabs(full):
        full = os.path.join(os.path.abspath(os.path.expanduser(path)), full)
    drive, rest = os.path.splitdrive(full)
    comps = [c for c in re.split(r"[\\/]+", rest) if c and c != "."]
    i = next((k for k, c in enumerate(comps) if any(ch in c for ch in OVERSEER_GLOB_CHARS)), len(comps))
    return drive + os.sep + os.sep.join(comps[:i]), comps[i:]


def _ov_glob_links(root, comps, ctx):
    """None, or why the pattern's wildcards could descend through a link into a cloud-managed root. Lists local folders
    only (os.scandir, never through a link); a link that a non-final component or a `**` could descend into is resolved by
    _ov_cloud (lstat + readlink - the cloud side is never listed). A walk past OVERSEER_WALK_MAX entries is doubt = refuse."""
    import fnmatch
    left = [OVERSEER_WALK_MAX]

    def hit(name, comp):
        if any(ch in comp for ch in "{}!"):
            return True                                    # brace / negation: assume it matches
        return fnmatch.fnmatchcase(name.casefold(), comp.replace("[^", "[!").casefold())

    def link_into_cloud(e):
        return e.is_symlink() and _ov_cloud(e.path, ctx, ancestor_too=True)

    def walk(d, i):
        try:                                               # 19b TARGETED R2-M3: an evicted folder is never listed
            if getattr(os.lstat(d), "st_flags", 0) & 0x40000000:
                return "the folder %s is evicted (dataless) - listing it downloads it" % d
        except OSError:
            return None
        try:
            with os.scandir(d) as it:
                ents = list(it)
        except OSError:
            return None
        left[0] -= len(ents)
        if left[0] < 0:
            return "too wide to prove no link into a cloud-managed root (more than %d entries) - narrow the path" % OVERSEER_WALK_MAX
        comp, last = comps[i], i == len(comps) - 1
        if comp == "**":
            if not last:
                why = walk(d, i + 1)
                if why:
                    return why
            for e in ents:
                if link_into_cloud(e):
                    return "a `**` could descend through the link %s into a cloud-managed root" % e.path
                if not e.is_symlink() and e.is_dir(follow_symlinks=False):
                    why = walk(e.path, i)
                    if why:
                        return why
            return None
        if last:
            return None                                    # the final component only names entries
        for e in ents:
            if not hit(e.name, comp):
                continue
            if link_into_cloud(e):
                return "the wildcard `%s` matches the link %s into a cloud-managed root" % (comp, e.path)
            if not e.is_symlink() and e.is_dir(follow_symlinks=False):
                why = walk(e.path, i + 1)
                if why:
                    return why
        return None

    return walk(root, 0) if comps else None


def _ov_read_reason(tool, ti, ctx):
    if tool == "Read":
        p = ti.get("file_path")
        if not isinstance(p, str) or not p:
            return "Read without a file path"
        if _ov_dotdot(p):
            return "a path with `..` is never read (it can leave a checked folder through a link): %s" % p
        if _ov_cloud(p, ctx):
            return "a cloud-managed path is never read: %s" % p
        if _ov_dataless(p):
            return "an evicted (dataless) file is never read - opening it downloads it: %s" % p
        return None
    p = ti.get("path")
    if not isinstance(p, str) or not p:
        return "%s needs an explicit path (a search from the seat's folder can reach a cloud-managed root)" % tool
    if _ov_dotdot(p):
        return "%s with `..` in its path is never run: %s" % (tool, p)
    if _ov_cloud(p, ctx, ancestor_too=True):
        return "%s over a cloud-managed root (or a folder that holds one) is never run: %s" % (tool, p)
    if tool == "Grep":
        ev = _ov_evicted_on(p)                             # 19b TARGETED R2-M3: Grep gets Read's evicted check
        if ev:
            return "Grep over an evicted (dataless) file or folder is never run - reading it downloads it: %s" % ev
    if tool == "Glob":
        pat = ti.get("pattern")
        if not isinstance(pat, str) or not pat:
            return "Glob without a pattern"
        if _ov_dotdot(pat):
            return "a Glob pattern with `..` is never run: %s" % pat
        root, wild = _ov_glob_split(pat, p, ctx)
        if _ov_cloud(root, ctx, ancestor_too=True):
            return "Glob pattern whose search root %s holds or lies in a cloud-managed root: %s" % (root, pat)
        ev = _ov_evicted_on(root)                          # 19b TARGETED R2-M3: before any listing
        if ev:
            return "Glob pattern %s: the folder %s is evicted (dataless) - listing it downloads it" % (pat, ev)
        why = _ov_glob_links(root, wild, ctx)
        if why:
            return "Glob pattern %s: %s" % (pat, why)
    return None


def _ov_options(args, spec):
    """args -> {option: value or True}; spec = {option: "int"|"finding"|"grade"|"text"|"flag"}; None if any token is outside
    the spec, repeated, an abbreviation, or missing its value."""
    out, i = {}, 0
    while i < len(args):
        a = args[i]
        k, eq, v = a.partition("=")
        if k not in spec or k in out:
            return None
        kind = spec[k]
        if kind == "flag":
            if eq:
                return None
            out[k] = True
            i += 1
            continue
        if not eq:
            if i + 1 >= len(args):
                return None
            v = args[i + 1]
            i += 2
        else:
            i += 1
        ok = {"int": lambda x: x.isdigit(), "finding": lambda x: re.fullmatch(r"F\d{4,}", x) is not None,
              "grade": lambda x: x in OVERSEER_GRADES, "text": lambda x: bool(x.strip())}[kind](v)
        if not ok:
            return None
        out[k] = v
    return out


def _ov_twin_reason(tokens, ctx):
    """None when the single command is the twin's read verb in an exact shape, else the reason."""
    if not tokens or tokens[0] != "python3":
        return ("only the twin runs on the overseer seat: the bare interpreter name with -I -B, then "
                "<pack>/bin/javis_overseer.py and a read verb")
    i, flags = 1, set()
    while i < len(tokens) and tokens[i].startswith("-"):
        if tokens[i] not in ("-I", "-B") or tokens[i] in flags:
            return "python option `%s` is outside `-I -B`" % _txt(tokens[i])
        flags.add(tokens[i])
        i += 1
    if flags != {"-I", "-B"}:
        return "the twin runs with exactly `-I -B`"
    if i >= len(tokens):
        return "no script"
    script = _resolve_token(tokens[i], ctx)
    if script is None or any(x in script for x in SENTINELS):
        return "the script path is not the installed pack's (only $CYS_PACK_DIR, ${CYS_PACK_DIR:-$HOME/.cys/pack}, $HOME, ~)"
    want = os.path.join(ctx.pack, "bin", "javis_overseer.py")
    if os.path.normcase(os.path.realpath(script)) != os.path.normcase(os.path.realpath(want)):
        return "the twin runs only from the installed pack (%s), never a copy: %s" % (want, _txt(script))
    verb, args = (tokens[i + 1] if i + 1 < len(tokens) else None), tokens[i + 2:]
    if verb == "rows":
        o = _ov_options(args, {"--round": "int"})
        ok = o is not None and set(o) == {"--round"}
    elif verb == "show":
        o = _ov_options(args, {"--finding": "finding"})
        ok = o is not None and set(o) == {"--finding"}
    elif verb == "ledger":
        o = _ov_options(args, {"--tail": "int"})
        ok = o is not None
    elif verb == "grade":
        o = _ov_options(args, {"--round": "int", "--row": "int", "--grade": "grade", "--why": "text",
                               "--checkin": "flag", "--twin-missed": "flag"})
        ok = o is not None and set(o) in ({"--round", "--row", "--grade", "--why"}, {"--round", "--checkin"},
                                         {"--round", "--twin-missed", "--why"})
    else:
        return ("verb `%s` is not the seat's: rows | show | ledger | grade (round and replay are the twin's own)"
                % _txt(verb or ""))
    return None if ok else "`%s` arguments outside the exact shape" % verb


def decide_overseer(tool, tool_input, ctx):
    """(block, reason) for an overseer* seat - allowlist, fail-closed."""
    ti = tool_input if isinstance(tool_input, dict) else {}
    if tool not in OVERSEER_TOOLS:
        return True, "overseer seat: %s is outside its tools (Read, Grep, Glob; Bash only for its twin's read verbs)" % tool
    if tool != "Bash":
        why = _ov_read_reason(tool, ti, ctx)
        return (True, "overseer seat: %s" % why) if why else (False, "overseer read")
    if ti.get("run_in_background"):
        return True, "overseer seat: a backgrounded command is never run (19b FIX 1 V2 - the seat watches in the foreground)"
    cmd = ti.get("command")
    if not isinstance(cmd, str) or not cmd.strip():
        return True, "overseer seat: an empty command is not a twin verb"
    segs, redirects, err = cso_split(cmd, ctx)
    if err:
        return True, "overseer seat: %s" % err
    if len(segs) != 1 or redirects:
        return True, "overseer seat: one twin command, no list / pipe / redirect"
    why = _ov_twin_reason([str(t) for t in segs[0]], ctx)
    return (True, "overseer seat: %s" % why) if why else (False, "overseer twin read verb")


# ── mgrloop-run seat (S1-WIRING-MGRLOOP · RULING-S1-MGRLOOP-01 point 1 · HANDOVER-19b-MGRLOOP.md point 1) ──────────────────
# The nightly research run FINDS and PROPOSES; its tool writes the record and the report. ALLOWLIST, fail-closed: Read / Grep /
# Glob with the overseer's read checks (RULING-S1-WIRING-MGRLOOP-01 (5)), and Bash ONLY as one command
# `python3 -I -B <pack>/bin/javis_mgrloop.py <verb>` in the exact shapes below - finish takes its items as ONE quoted heredoc:
# line 1 is exactly the canonical finish command ending in `<<'WORD'`, the last line is exactly WORD, no earlier line is WORD.
# A command is read as bash reads it, so any other shape with a newline or `<<` is refused. Everything else - every
# other tool, every cys verb, git, the tool's gate / choice / unfreeze / privacy-scan / finish --fail / --usage-from /
# --items <path>, the same script by another path, a list / pipe / redirect / substitution / env prefix - is denied.
MGRLOOP_TOOLS = {"Read", "Grep", "Glob", "Bash"}
# The ONE first line of a multi-line command (FIX 1): these words, single spaces, in this order, then the quoted opener and
# nothing else. No slot takes a `#`, a quote, a backslash, an operator, a parenthesis or a control character, so what stands
# before `<<` is what bash reads as the command (a comment there would hide the opener from bash, not from a search).
MGRLOOP_HEREDOC = re.compile(
    r"""(?P<cmd>python3 -I -B (?:"[^"#\\`()\x00-\x1f\x7f]*"|[^ "'#\\`;&|<>()\x00-\x1f\x7f]+)"""
    r""" finish(?: --run[ =][0-9]{4}-[0-9]{2}-[0-9]{2})? --items[ =]-(?: --check)?)"""
    r""" <<'(?P<word>[A-Za-z_][A-Za-z0-9_]*)'""")
MGRLOOP_SHAPES = {               # verb -> (option kinds, required options); every option at most once, full names only
    "status": ({}, set()),
    "budget": ({}, set()),
    "fetch": ({"--run": "date"}, set()),
    "prescreen": ({"--run": "date"}, set()),
    "read": ({"--run": "date", "--id": "id"}, {"--id"}),
    "finish": ({"--run": "date", "--items": "dash", "--check": "flag"}, {"--items"}),
}
MGRLOOP_KINDS = {"date": lambda x: re.fullmatch(r"\d{4}-\d{2}-\d{2}", x) is not None,
                 "id": lambda x: re.fullmatch(r"\d{4}\.\d{4,5}|gh:\d+", x) is not None,     # javis_mgrloop.py row ids
                 "dash": lambda x: x == "-"}


def _mg_split_heredoc(cmd):
    """(command line, heredoc?, why|None). A command with a newline or `<<` passes in ONE shape only: line 1 is MGRLOOP_HEREDOC
    whole, the LAST line is exactly its word, no earlier line is the word (bash ends the heredoc at the first one and runs the
    rest), and nothing but that last line's newline follows. The body is data (a quoted word: the shell expands nothing)."""
    if "<<" not in cmd and "\n" not in cmd:
        return cmd, False, None
    if any((c < " " and c not in "\n\t") or c == "\x7f" for c in cmd):
        # CR, NUL and friends: a shell may drop or keep them, so the closing line it sees can differ from the one judged here
        return None, True, "a control character (a CR, a NUL, ...) in a multi-line command"
    lines = cmd.split("\n")
    if lines[-1] == "":                       # the closing line's own newline
        lines.pop()
    m = MGRLOOP_HEREDOC.fullmatch(lines[0]) if len(lines) >= 2 else None
    if not m:
        return None, True, ("more than one line only as finish's heredoc: line 1 exactly the finish command - python3 -I -B "
                            "<pack>/bin/javis_mgrloop.py finish [--run D] --items - [--check] <<'WORD' - then the body, then "
                            "WORD alone as the last line")
    word = m.group("word")
    if lines[-1] != word:
        return None, True, "the last line must be exactly the closing `%s`, with nothing after it" % word
    if word in lines[1:-1]:
        return None, True, "an earlier line is exactly `%s`: bash ends the heredoc there and runs what follows" % word
    return m.group("cmd"), True, None


def _mg_options(args, kinds):
    out, i = {}, 0
    while i < len(args):
        k, eq, v = args[i].partition("=")
        if k not in kinds or k in out:
            return None
        if kinds[k] == "flag":
            if eq:
                return None
            out[k] = True
            i += 1
            continue
        if not eq:
            if i + 1 >= len(args):
                return None
            v = args[i + 1]
            i += 2
        else:
            i += 1
        if not MGRLOOP_KINDS[kinds[k]](v):
            return None
        out[k] = v
    return out


def _mg_tool_reason(tokens, ctx, heredoc):
    """None when the single command is the run tool's verb in its exact shape, else the reason."""
    if not tokens or tokens[0] != "python3":
        return ("only the run tool runs on this seat: the bare interpreter name with -I -B, then "
                "<pack>/bin/javis_mgrloop.py and a verb")
    i, flags = 1, set()
    while i < len(tokens) and tokens[i].startswith("-"):
        if tokens[i] not in ("-I", "-B") or tokens[i] in flags:
            return "python option `%s` is outside `-I -B`" % _txt(tokens[i])
        flags.add(tokens[i])
        i += 1
    if flags != {"-I", "-B"}:
        return "the run tool runs with exactly `-I -B`"
    if i >= len(tokens):
        return "no script"
    script = _resolve_token(tokens[i], ctx)
    if script is None or any(x in script for x in SENTINELS):
        return "the script path is not the installed pack's (only $CYS_PACK_DIR, ${CYS_PACK_DIR:-$HOME/.cys/pack}, $HOME, ~)"
    want = os.path.join(ctx.pack, "bin", "javis_mgrloop.py")
    if os.path.normcase(os.path.realpath(script)) != os.path.normcase(os.path.realpath(want)):
        return "the run tool runs only from the installed pack (%s), never a copy: %s" % (want, _txt(script))
    verb, args = (tokens[i + 1] if i + 1 < len(tokens) else None), tokens[i + 2:]
    if verb not in MGRLOOP_SHAPES:
        return ("verb `%s` is not the run's: status | budget | fetch | prescreen | read | finish (gate, choice, unfreeze and "
                "privacy-scan are not the run's)" % _txt(verb or ""))
    kinds, required = MGRLOOP_SHAPES[verb]
    o = _mg_options(args, kinds)
    if o is None or not required <= set(o):
        return "`%s` arguments outside the exact shape" % verb
    if heredoc != (verb == "finish"):
        return ("finish takes its items as ONE quoted heredoc (`--items - <<'EOF'`)" if verb == "finish"
                else "a heredoc belongs to finish only")
    return None


def decide_mgrloop_run(tool, tool_input, ctx):
    """(block, reason) for a mgrloop-run* seat - allowlist, fail-closed."""
    ti = tool_input if isinstance(tool_input, dict) else {}
    if tool not in MGRLOOP_TOOLS:
        return True, "mgrloop-run seat: %s is outside its tools (Read, Grep, Glob; Bash only for its run tool's verbs)" % tool
    if tool != "Bash":
        why = _ov_read_reason(tool, ti, ctx)
        return (True, "mgrloop-run seat: %s" % why) if why else (False, "mgrloop-run read")
    if ti.get("run_in_background"):
        return True, "mgrloop-run seat: a backgrounded command is never run"
    cmd = ti.get("command")
    if not isinstance(cmd, str) or not cmd.strip():
        return True, "mgrloop-run seat: an empty command is not a run verb"
    line, heredoc, why = _mg_split_heredoc(cmd)
    if why:
        return True, "mgrloop-run seat: %s" % why
    if "\n" in line or "\r" in line:
        return True, "mgrloop-run seat: one command on one line (only finish's heredoc body may follow it)"
    segs, redirects, err = cso_split(line, ctx)
    if err:
        return True, "mgrloop-run seat: %s" % err
    if len(segs) != 1 or redirects:
        return True, "mgrloop-run seat: one run command, no list / pipe / redirect"
    why = _mg_tool_reason([str(t) for t in segs[0]], ctx, heredoc)
    return (True, "mgrloop-run seat: %s" % why) if why else (False, "mgrloop-run tool verb")


# ── 기동 필수 파일 조언 관문(0.15.0 · T5a · 설계 §4-7 · CONTRACTS C4 4.8 / O-C4-5) ──────────────
#   살아 있는 **기동 필수 파일**에 대한 직접 쓰기를 **조언으로** 거부하고 수리 절차(`cys repair submit`)를
#   가리킨다(TESTPLAN_RULINGS OQ-D1). 판정은 본체(`cys repair boot-critical --path … --json`)에만 있다 —
#   이 훅은 목록 사본을 두지 않고 경로를 정규화하지 않는다(C4 4.1·4.6; 아래 문자열 사전 판정은 '띄울
#   만한가'일 뿐 결정이 아니다).
#   ★비용(O-C4-5): 쓰기 도구이고 대상이 팩 아래일 때만 `cys` 를 **한 번** 띄운다 · 짧은 시한 ·
#     `CYS_NO_AUTOSTART=1`(부록 A 1-17: 훅이 부른 cys 는 데몬을 띄우지 않는다). 읽기·팩 밖 쓰기는 띄우지 않는다.
#   ★어디서나 고장 나면 열린다(fail-open): 이진 부재·비정상 종료·시한 초과·출력 불량·예외 → 통과.
#     닫히면 머리말 24–34행의 사고(파이썬 없는 윈도우에서 좌석 전체가 벽돌)가 그대로 재현된다.
#     실제 통제는 '승인된 후보를 적용하는 것은 데몬뿐'이다(설계 §4-7).
#   ★셸 쓰기는 이 게이트가 **이미 아는** 형태만 본다 — 출력 리다이렉트(`_is_redirect_op`)와
#     `WRITE_SHELL_CMDS` 동사의 경로 인자(같은 토큰화 `cso_prepare`·`_tokenize`). 새 셸 파서를 두지 않는다.
#     인터프리터 한 줄·`sh -c` 속 쓰기·외부 스크립트는 여기서 보지 않는다 — 그 몫은 미승인 변경 검사(M10)다.
#   ★역할 정책이 이미 막은 호출은 다시 보지 않는다(reviewer 의 fail-closed·CSO 정책은 그대로).
BOOT_CRITICAL_QUERY_TIMEOUT_S = 3.0
# src/pack.rs `PACK_DIR_ENV_KEYS` 와 같은 순서(팩 위치 env) — 사전 판정용(결정은 본체).
BOOT_CRITICAL_PACK_ENV_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")
_BC_ALL_OPERANDS = {"tee", "rm", "truncate", "touch", "mv", "mkdir", "rmdir"}
_BC_SKIP_FIRST = {"chmod", "chown"}            # 첫 피연산자는 모드·소유자
_BC_LAST_OPERAND = {"cp", "install", "ln"}     # 원본은 읽기 — 마지막(또는 -t 디렉터리)만 쓰기
_BC_TARGET_DIR_VERBS = {"cp", "install", "ln", "mv"}   # `-t DIR` 이 대상 디렉터리인 동사(touch -t 는 시각)
# 값을 따로 먹는 옵션(그 값을 경로로 오인하지 않게) — 동사별 대표만.
_BC_VALUE_OPTS = {
    "truncate": ("-s", "--size", "-r", "--reference"),
    "touch": ("-t", "-d", "-r", "--date", "--reference"),
    "mkdir": ("-m", "--mode"),
    "install": ("-m", "--mode", "-o", "--owner", "-g", "--group", "-S", "--suffix"),
    "cp": ("-S", "--suffix"), "ln": ("-S", "--suffix"), "mv": ("-S", "--suffix"),
    "chmod": ("--reference",), "chown": ("--reference",),
    "sed": ("-e", "-f", "-l", "--expression", "--file", "--line-length"),
}


def _bc_fold(p):
    return p.replace("\\", "/").lower()


def _bc_under_pack_root(path):
    """**문자열 사전 판정** — 이 경로를 위해 `cys` 를 띄울 만한가(결정은 본체). 실패는 False."""
    try:
        forms = {os.path.abspath(path)}
        try:
            forms.add(os.path.realpath(path))
        except (OSError, ValueError):
            pass
        roots = [os.environ.get(k) for k in BOOT_CRITICAL_PACK_ENV_KEYS]
        roots.append(os.path.join(os.path.expanduser("~"), ".cys", "pack"))  # pack-dept-* 도 접두로 걸린다
        folded = []
        for r in roots:
            if not r:
                continue
            folded.append(_bc_fold(os.path.abspath(r)).rstrip("/"))
            try:
                folded.append(_bc_fold(os.path.realpath(r)).rstrip("/"))
            except (OSError, ValueError):
                pass
        for f in forms:
            ff = _bc_fold(f)
            if "/.cys/pack" in ff or any(r and ff.startswith(r) for r in folded):
                return True
            if os.name == "nt" and re.search(r"~[0-9]", ff):
                return True            # 8.3 짧은 이름 — 본체가 푼다
        # ★RULINGS FR1 (b)(0.15.0 · T5c): 팩 밖이어도 **이름이 둘 이상인 보통 파일**은 목록 파일의 하드 링크일 수
        #   있다(`ln <팩>/hooks/session-start.sh /tmp/h` 뒤 `: > /tmp/h` 가 살아 있는 훅을 비운다) — 본체가 파일
        #   신원으로 대조하게 묻는다. 보통 파일(이름 하나)은 stat 한 번이고 `cys` 를 띄우지 않는다.
        try:
            st = os.stat(path)
            if st.st_nlink > 1 and (st.st_mode & 0o170000) == 0o100000:
                return True
        except (OSError, ValueError):
            pass
    except Exception:
        return False
    return False


def boot_critical_targets(tool, tool_input):
    """쓰기 대상 경로 후보(순서 보존). 읽기·비쓰기 도구·해석 불가 명령은 빈 목록(= 띄우지 않음)."""
    if not isinstance(tool_input, dict):
        return []
    if tool in MUTATION_TOOLS:
        p = _target_path(tool, tool_input)
        return [p] if isinstance(p, str) and p else []
    if tool != "Bash":
        return []
    cmd = tool_input.get("command")
    if not isinstance(cmd, str) or not cmd:
        return []
    prepared, perr = cso_prepare(cmd)
    if perr:
        return []
    tokens = _tokenize(prepared)
    if tokens is None:
        return []
    out = []

    def _segment(seg):
        i = 0
        while i < len(seg):
            t = _txt(seg[i])
            name = t.split("=", 1)[0]
            if "=" in t and name and name.replace("_", "").isalnum():
                i += 1          # 선행 환경 할당
            elif _wrapper_name(seg[i]) is not None:
                i += 1          # 래퍼 이름(옵션은 따라가지 않는다 — 한계는 M10 이 덮는다)
            else:
                break
        if i >= len(seg):
            return
        base = os.path.basename(_txt(seg[i]).replace("\\", "/"))
        args = [_txt(a) for a in seg[i + 1:]]
        value_opts = _BC_VALUE_OPTS.get(base, ())
        ops, tdir, script_opt, dashdash, skip = [], None, False, False, False
        for j, a in enumerate(args):
            if skip:
                skip = False
                continue
            if not dashdash and a == "--":
                dashdash = True
                continue
            if not dashdash and a.startswith("-") and a != "-":
                if base in _BC_TARGET_DIR_VERBS and a in ("-t", "--target-directory") \
                        and j + 1 < len(args):
                    tdir, skip = args[j + 1], True
                elif base in _BC_TARGET_DIR_VERBS and a.startswith("--target-directory="):
                    tdir = a.split("=", 1)[1]
                elif a in value_opts:
                    skip = True
                    script_opt = script_opt or a in ("-e", "-f", "--expression", "--file")
                elif a.startswith(("--expression=", "--file=")):
                    script_opt = True
                continue
            if a:
                ops.append(a)
        if base in _BC_ALL_OPERANDS or base in _BC_LAST_OPERAND:
            if tdir:
                out.extend(os.path.join(tdir, os.path.basename(o)) for o in ops)
                if base == "mv":
                    out.extend(ops)                 # 옮겨 가는 원본도 바뀐다
            elif base in _BC_ALL_OPERANDS:
                out.extend(ops)
            elif len(ops) >= 2:
                out.append(ops[-1])
        elif base in _BC_SKIP_FIRST:
            out.extend(ops[1:])
        elif base == "sed" and any(a == "-i" or a.startswith("-i") or a.startswith("--in-place")
                                   for a in args):
            out.extend(ops if script_opt else ops[1:])
        elif base == "dd":
            out.extend(a[3:] for a in args if a.startswith("of=") and len(a) > 3)

    seg = []
    i, n = 0, len(tokens)
    while i < n:
        tok = tokens[i]
        if _is_redirect_op(tok):
            target = tokens[i + 1] if i + 1 < n else ""
            t = _txt(target)
            if t and t not in NULL_SINKS and not (t.isdigit() and _is_fd_dup_op(tok)):
                out.append(t)
            i += 2
            continue
        if is_separator(tok):
            _segment(seg)
            seg = []
            i += 1
            continue
        seg.append(tok)
        i += 1
    _segment(seg)
    return out


def _bc_query(path, budget=None):
    """`cys repair boot-critical --path <p> --json` **한 번**. exit 0 + JSON 객체일 때만 dict, 그 밖은 None."""
    left = _deadline_left() if budget is None else budget
    if left <= 0.5:
        return None
    cys = os.environ.get("CYS_BIN") or _which("cys")
    if not cys:
        return None
    env = dict(os.environ)
    env["CYS_NO_AUTOSTART"] = "1"       # 부록 A 1-17 — 질의가 데몬을 낳지 않는다(이중 봉인)
    try:
        r = subprocess.run([cys, "repair", "boot-critical", "--path", path, "--json"],
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, env=env,
                           timeout=min(BOOT_CRITICAL_QUERY_TIMEOUT_S, left - 0.5))
    except Exception:
        return None
    if r.returncode != 0:
        return None
    try:
        v = json.loads(r.stdout.decode("utf-8", "replace"))
    except ValueError:
        return None
    return v if isinstance(v, dict) else None


# RULINGS AI4 — the advisory block applies ONLY to resolved seat roles (master / CEO / department
#   master, worker, CSO, reviewer, planner). A session without a role — the owner's own, any human
#   or general session — passes exactly as before (the gate's existing rule: no role = pass).
_BC_SEAT_ROLE_PREFIXES = ("master", "ceo", "worker", "cso", "reviewer", "planner")


def _bc_seat_role(roles):
    """The first resolved seat role among the call's role candidates, or None (no seat role)."""
    for r in roles or ():
        r = (r or "").strip().lower() if isinstance(r, str) else ""
        if r and r.startswith(_BC_SEAT_ROLE_PREFIXES):
            return r
    return None


def _bc_own_pack():
    for k in BOOT_CRITICAL_PACK_ENV_KEYS:
        v = os.environ.get(k)
        if v:
            return v
    return os.path.join(os.path.expanduser("~"), ".cys", "pack")


def _bc_text(seat, rel, lane_pack, worker_way=None):
    """RULINGS AI5 — what THIS role can do, and which lane's pack the file is in. A5795 (rule 0 · CEO A5840): the worker's
    sentence comes in the same answer of `cys` (src/pack.rs script_guide, "gate-worker") and is printed as it came."""
    head = ("[기동 필수 파일 — 직접 쓰기 보류] `%s` 은(는) 본체에 컴파일된 기동 필수 목록에 든 파일이다"
            "(망가지면 제품이 켜지지 않거나, 훅이 하는 필수 기능이 꺼질 수 있다)." % rel)
    lane = ""
    if isinstance(lane_pack, str) and lane_pack and \
            _bc_fold(lane_pack).rstrip("/") != _bc_fold(_bc_own_pack()).rstrip("/"):
        lane = (" 이 파일은 다른 레인의 팩 `%s` 에 있다 — 그 레인의 수리로 그 레인의 워커가 다룬다."
                % lane_pack)
    if seat.startswith("worker"):
        what = worker_way if isinstance(worker_way, str) and worker_way else (
            " 살아 있는 기동 필수 파일은 직접 고치지 않는다: `cys repair begin --files %s --trigger <계기>` 로 수리를 열고, begin 이 "
            "알려 주는 작업 사본을 고친다 — 그다음 할 일은 `cys repair status <R-번호>` 가 말한다." % rel)
    elif seat.startswith(("master", "ceo")):
        what = (" 마스터 · CEO 는 begin · submit 을 쓰지 않는다 — 이 레인의 워커에게 이 파일의 수리 "
                "티켓을 내라(워커가 수리를 열고 작업 사본에서 고친다).")
    elif seat.startswith("cso"):
        what = " CSO 는 이 파일을 고치지 않는다 — 마스터에게 보고하라."
    else:
        what = (" 리뷰어 · 기획자가 고칠 대상이 아니다 — 판정 · 기획 문서에 적어 마스터에게 넘겨라.")
    return head + lane + what + " (이 관문은 조언이다 — 고장 나면 열린다.)"


def boot_critical_deny_reason(tool, tool_input, cwd=None, runner=None, roles=None):
    """기동 필수 파일 직접 쓰기면 거부 사유, 아니면 None. **어떤 실패도 None**(fail-open).
    좌석 역할이 없는 호출(사람 · 일반 세션)은 보지도 띄우지도 않는다(RULINGS AI4)."""
    try:
        seat = _bc_seat_role(roles)
        if not seat:
            return None
        targets = boot_critical_targets(tool, tool_input)
        if not targets:
            return None
        base = cwd if isinstance(cwd, str) and cwd else os.getcwd()
        cand = None
        for t in targets:
            if not isinstance(t, str) or not t or "\x00" in t:
                continue
            p = os.path.expanduser(t) if t.startswith("~") else t
            p = p if os.path.isabs(p) else os.path.join(base, p)
            if _bc_under_pack_root(p):
                cand = p
                break                   # 도구 호출당 프로세스 하나(O-C4-5)
        if cand is None:
            return None
        ans = (runner or _bc_query)(cand)
        if not isinstance(ans, dict) or ans.get("decision") != "yes":
            return None
        rel = ans.get("rel") if isinstance(ans.get("rel"), str) and ans.get("rel") else cand
        return _bc_text(seat, rel, ans.get("lane_pack"), ans.get("worker_way"))
    except Exception:
        return None


def _json_escape(s):
    """JSON 문자열 값 이스케이프(고정 형태 emit용 — 외부 의존 없음)."""
    out = []
    for ch in s:
        if ch == '"':
            out.append('\\"')
        elif ch == "\\":
            out.append("\\\\")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif ord(ch) < 0x20:
            out.append("\\u%04x" % ord(ch))
        else:
            out.append(ch)
    return "".join(out)


def deny_payload(reason):
    return ('{"hookSpecificOutput":{"hookEventName":"PreToolUse",'
            '"permissionDecision":"deny","permissionDecisionReason":"%s"}}'
            % _json_escape(reason))


def context_payload(text):
    """차단 없이 **모델에게 닿는** 고지(경고). exit 0 의 stderr 는 모델에 전달되지 않으므로
    경고를 stderr 로만 내면 '경고 선행' 봉인(②)이 사실이 아니게 된다(codex P0).
    ★정직: 이 필드의 수용은 하네스 버전에 달렸다 — 모르는 필드면 무시되고(무해) 그때는
      경고가 전달되지 않는다. 그래서 stderr 1줄도 함께 낸다(둘 다 보장은 아니다)."""
    return ('{"hookSpecificOutput":{"hookEventName":"PreToolUse",'
            '"additionalContext":"%s"}}' % _json_escape(text))


def _ascii_json(payload):
    """완성된 JSON 문자열의 비ASCII 글자를 `\\uXXXX` 로(출력 인코딩이 ASCII 뿐일 때 — emit_deny 대체 출력 전용)."""
    out = []
    for ch in payload:
        o = ord(ch)
        if o < 0x80:
            out.append(ch)
        elif o > 0xFFFF:
            o -= 0x10000
            out.append("\\u%04x\\u%04x" % (0xD800 + (o >> 10), 0xDC00 + (o & 0x3FF)))
        else:
            out.append("\\u%04x" % o)
    return "".join(out)


def emit_deny(reason):
    """modern Claude Code permission-decision deny JSON을 stdout에 내고 exit 0.
    printf 고정 형태(외부 jq/python 의존 없음 — reason만 보간·이스케이프)."""
    try:
        sys.stdout.write(deny_payload(reason) + "\n")
    except UnicodeEncodeError:
        # 짝 없는 대리 문자 등 인코딩 불가 문자가 사유에 있어도 거부 JSON 은 나가야 한다(0.14.44 A5) —
        # 출력 인코딩 실패는 표준출력 0바이트 + exit 1(비차단)이 되어 판정은 거부인데 명령이 통과한다.
        # 같은 꼴 JSON 을 만든 뒤 비ASCII 글자만 JSON \uXXXX 이스케이프(BMP 밖은 서로게이트 쌍)로 바꿔 다시 낸다 —
        # 역슬래시를 미리 넣고 _json_escape 가 다시 겹치면 `\\ub2a5` 로 나가 사유가 읽히지 않는다(리뷰 m1). 판정 경로·문구는 그대로.
        sys.stdout.write(_ascii_json(deny_payload(reason)) + "\n")
    sys.exit(0)


def _read_hook_input():
    """(전문, 출처) — 훅 stdin. **파일 경로 우선**(큰 Write 본문이 env 크기 상한에 걸려 판정
    코드에 도달조차 못 하는 경로를 없앤다 — codex: 64KB 검사가 큰 쓰기 때문에 시작하지 못했다).

    ★출처를 함께 돌려준다(R2 major · claude 리뷰어): 종전에는 파일 open 실패가 빈 문자열로
      강등돼 `json.loads("")` ValueError → **reviewer/planner 가 매 도구 호출마다 exit 2** 였다.
      그 실패는 하네스의 악의 입력이 아니라 **우리 배관**(cygpath 부재·경로 변환 어긋남)의
      실패다 — 두 사실을 같은 판정으로 접으면 오탐의 귀결이 좌석 사망이 된다(§3-3).
      `"none"` 은 '판독 불능'이고 `"file"`/`"env"` 는 '읽었다' 다. 결측은 값이 아니다.
    """
    paths = [q for q in (os.environ.get("CAPGATE_INPUT_FILE"),
                         os.environ.get("CAPGATE_INPUT_TMP")) if q]
    text = None
    for q in paths:                 # 변환 경로 → POSIX 원본 순으로 **두 번** 시도한다
        try:
            with open(q, "r", encoding="utf-8", errors="surrogateescape") as f:
                text = f.read()
            break
        except OSError:
            continue
    for q in paths:                 # ★어느 쪽을 읽었든 **둘 다** 지운다(`exec` 뒤 trap 은 없다)
        try:
            os.unlink(q)
        except OSError:
            pass
    if text is not None:
        return text, "file"
    env = os.environ.get("CAPGATE_INPUT")
    if env:
        return env, "env"           # 셸이 소용량 입력을 env 로도 실어 준다(인계 실패 흡수)
    if paths:
        return "", "none"           # 파일 인계가 있었는데 열지 못했다 = 판독 불능
    return "", "none"


def main():
    raw, src = _read_hook_input()
    role = os.environ.get("CYS_SURFACE_ROLE", "")
    # ★판독 불능의 갈래를 **문면으로** 가른다(R2 · 두 리뷰어):
    #   ⓐ`none` = 우리 배관 실패(임시파일 인계 실패 · env 폴백도 없음). Windows 에서 cygpath 가
    #     없을 때 재현되며, 종전에는 reviewer 가 **매 도구 호출마다** exit 2 로 벽돌이 됐다.
    #     이제 셸이 소용량(≤64KB) 입력을 env 로도 실어 주므로 이 갈래는 **대용량 입력**에서만
    #     남는다 — 그때 통과시키면 reviewer 의 대형 Write 가 무검사로 나간다(codex: 배관 실패가
    #     권한 확대가 되면 안 된다). 그래서 판정 불능의 종전 계약을 **그대로** 지킨다:
    #     reviewer/planner 는 fail-closed(exit 2) · CSO 는 강등(exit 0 · 좌석 사망 금지).
    #   ⓑ스키마 오류(비-object · `tool_name` 결측)도 판정 불능이다 — '도구 없음 = 허용' 으로
    #     접으면 결측을 값으로 읽는 것이다(codex).
    _alt0 = (os.environ.get("CAPGATE_ROLE_ALT", "") or "").strip()

    def _undecidable(why, hard=True):
        if hard and (is_reviewer_or_planner(role) or is_overseer(role) or is_overseer(_alt0)
                     or is_mgrloop_run(role) or is_mgrloop_run(_alt0)):
            print("role-capability-gate: %s — failing closed (reviewer/planner/overseer)" % why,
                  file=sys.stderr)
            sys.exit(2)
        print("role-capability-gate: %s — 게이트 강등(집행 0)" % why, file=sys.stderr)
        sys.exit(0)

    if src == "none":
        _undecidable("훅 입력 인계 실패(임시파일·env 둘 다 판독 불가 — TMPDIR·cygpath 확인)")
    try:
        data = json.loads(raw)
    except ValueError:
        _undecidable("훅 입력 JSON 파싱 실패")
    # ★스키마 갈래는 **강등**이다(hard=False): 이 페이로드는 하네스가 만든다(에이전트가 아니다).
    #   필드 이름이 바뀐 하네스 버전에서 reviewer 를 매 호출 exit 2 로 죽이면 그것이 봉인표 ④다.
    #   그렇다고 조용히 통과시키지도 않는다 — 결측을 '도구 없음=허용' 으로 접지 않고 loud 하게
    #   알린 뒤 집행 0 으로 내려간다(codex R2 와 §3-3 을 함께 지키는 유일한 지점).
    if not isinstance(data, dict):
        _undecidable("훅 입력이 객체가 아니다", hard=False)
    tool = data.get("tool_name") or data.get("tool") or ""
    if not isinstance(tool, str) or not tool.strip():
        _undecidable("훅 입력에 `tool_name` 이 없다(하네스 스키마 불일치)", hard=False)
    tool_input = data.get("tool_input") if isinstance(data.get("tool_input"), dict) else {}
    # 역할 후보 — 데몬 조회가 실패해 캐시와 env 가 갈리면 셸이 둘을 넘긴다(교집합 판정).
    alt = (os.environ.get("CAPGATE_ROLE_ALT", "") or "").strip()
    roles = [r for r in (role, alt) if r]
    if alt and alt == role:
        roles = [role]
    ctx = None
    warn_msg = None
    pending_warn = None
    if any(is_cso(r) for r in roles):
        root = state_root()
        key = session_key(data.get("session_id"))
        # ★deny 된 호출도 센다 — 그것도 도구 호출이고, 세지 않으면 막힌 시도를 반복하는 세션이
        #   예산을 영원히 넘지 않아 사이클 신호가 오지 않는다.
        count = bump_tool_calls(key, root)
        ctx = Ctx(tool_calls=count)
        if count is not None and BUDGET_WARN <= count < BUDGET_DENY:
            pending_warn = ("[CSO 예산 경고] tool_calls=%d (경고 %d · 비필수 deny %d). 지금 "
                            "SESSION_STATE·CSO_TODO 를 저장하고 §2 절차대로 사이클을 준비하라 — "
                            "예산 소진은 고장이 아니라 사이클 신호다."
                            % (count, BUDGET_WARN, BUDGET_DENY))
    block, reason = decide_multi(tool, tool_input, roles, ctx)
    # ★T5a(0.15.0 · C4 4.8): 기동 필수 파일 조언 관문 — 역할 정책이 허용한 호출만 · fail-open.
    bc_reason = None if block else boot_critical_deny_reason(tool, tool_input, data.get("cwd"),
                                                             roles=roles)
    if not (block or bc_reason):
        bc_reason = shared_store_deny_reason(tool, tool_input, data.get("cwd"), roles)
    if not (block or bc_reason):
        bc_reason = connector_deny_reason(tool, roles)
    if bc_reason:
        block, reason = True, bc_reason
    # ★경고 표시(.warned)는 **실제로 전달할 때만** 소비한다(R1 major · codex 실증):
    #   종전에는 표시를 먼저 남기고 도구가 deny 면 경고를 싣지 않아, 1,500번째 호출이 deny 면
    #   유일한 예산 경고가 조용히 소모됐다(1,501~1,999 무경고 → 2,000 에서 갑자기 deny).
    #   이제 deny 응답에는 **사유에 이어 붙여** 전달하고, 그때 표시를 소비한다.
    if pending_warn and warn_once(session_key(data.get("session_id")), state_root()):
        warn_msg = pending_warn
        print("role-capability-gate: " + warn_msg, file=sys.stderr)
    # ★stdout 에는 **판정 JSON 하나만** 싣는다 — deny 와 경고를 함께 내면 하네스가 두 객체를
    #   받는다. 차단이면 경고는 deny 사유 안에 들어간다(별도 객체를 만들지 않는다).
    if warn_msg and not block:
        sys.stdout.write(context_payload(warn_msg) + "\n")
    if warn_msg and block:
        reason = "%s\n\n%s" % (reason, warn_msg)
    if block:
        # 진단은 stderr(transcript), 차단 판정은 modern JSON permission-decision(stdout)+exit 0.
        print("role-capability-gate DENY: %s [role=%s tool=%s src=%s]"
              % (reason, role, tool, os.environ.get("CAPGATE_ROLE_SOURCE", "?")), file=sys.stderr)
        if bc_reason:
            emit_deny(reason)
        if is_overseer(role) or is_overseer(alt):
            emit_deny("[overseer gate] %s" % reason)
        if is_mgrloop_run(role) or is_mgrloop_run(alt):
            emit_deny("[mgrloop gate] %s" % reason)
        if is_cso(role):
            emit_deny("[CSO 능력 게이트] %s" % reason)
        # ★R2 minor: 진단을 **문면에 싣는다**(claude 리뷰어). 종전엔 사유가 stderr 에만 남아
        #   좌석은 "producer 산출물 수정 금지" 한 줄만 받았다 — 읽기 명령이 표기 때문에 막힌
        #   경우(`ls dir/{a,b}`) 무엇을 고쳐야 하는지 가리키는 말이 없었다. 방향은 불변이다.
        _diag = reason.split(" — ", 1)[1].strip() if " — " in reason else ""
        emit_deny("%s surface는 producer 산출물 수정 금지 (producer != evaluator)%s"
                  % (role or "reviewer", ("\n\n" + _diag) if _diag else ""))
    sys.exit(0)


def self_test():
    fails = []
    # ── ① reviewer/planner(종전 핀 · 무변경) ────────────────────────────────
    cases_block = [
        ("reviewer-codex", "Edit", {"file_path": "/Users/x/dev/repo/src/a.rs"}),
        ("reviewer-gemini", "Write", {"file_path": "/Users/x/dev/repo/out.md"}),
        ("reviewer", "NotebookEdit", {"notebook_path": "/x/n.ipynb"}),
        ("planner", "Edit", {"file_path": "/x/y.ts"}),
        ("reviewer-codex", "Bash", {"command": "rm -rf /x/build"}),
        ("reviewer-codex", "Bash", {"command": "echo hi > /Users/x/dev/repo/f.txt"}),
        ("reviewer-codex", "Bash", {"command": "git commit -m x"}),
        ("reviewer-codex", "Bash", {"command": "sed -i s/a/b/ /x/f"}),
        ("reviewer-codex", "Bash", {"command": "npm install"}),
        ("reviewer-codex", "Bash", {"command": "cd x && cp a b"}),
        ("reviewer-codex", "Bash", {"command": "git 'push"}),  # 따옴표불일치 fail-closed
        # ★0.14.31 반례 추가(재핀 아님): 값을 먹는 git 전역 옵션 뒤의 write 서브커맨드.
        ("reviewer-codex", "Bash", {"command": "git -C /repo reset --hard"}),
        ("reviewer-codex", "Bash", {"command": "git -c user.name=x commit -m y"}),
        # 완화가 **넓히지 않는 것**: 명령 자체가 상태를 바꾸는 하위 명령과 산출물 내보내기.
        ("reviewer-codex", "Bash", {"command": "cargo publish"}),
        ("reviewer-codex", "Bash", {"command": "cargo install cargo-nextest"}),
        ("reviewer-codex", "Bash", {"command": "cargo add serde"}),
        ("reviewer-codex", "Bash", {"command": "cargo update"}),
        ("reviewer-codex", "Bash", {"command": "cargo fmt"}),
        ("reviewer-codex", "Bash", {"command": "go get example.com/x"}),
        ("reviewer-codex", "Bash", {"command": "go mod tidy"}),
        ("reviewer-codex", "Bash", {"command": "cargo"}),          # 하위 명령 없음 = 해석 불가
        ("reviewer-codex", "Bash", {"command": "go build -o /w/repo/bin/app ./cmd"}),
        # ★게이트 제어 상태는 reviewer 의 tmp 예외에서도 빠진다.
        ("reviewer-codex", "Write", {"file_path": "/tmp/cys-capgate-role-3-x-y"}),
        # ★R2(blocking · codex): **역할 권위 캐시**도 같은 층이다 — 신선하고 키가 맞는 `-`
        #   레코드 한 줄이면 해소기가 데몬을 묻지 않고 `cache-none` 을 내서 require_cso(exit 3)·
        #   부서 게이트(exit 7)를 잠근다. 레코드·실패표식·임시 파일·전용 임시 디렉터리 전부.
        ("reviewer-codex", "Write", {"file_path": "/tmp/cys-role-authority.d/role-3-default"}),
        ("reviewer-codex", "Edit", {"file_path": "/tmp/cys-role-authority.d/role-3-default"}),
        ("reviewer-codex", "Write",
         {"file_path": "/tmp/cys-role-authority.d/role-3-default.fail"}),
        ("reviewer-codex", "Write",
         {"file_path": "/tmp/cys-role-authority.d/role-3-default.A1b2C3/r"}),
        ("reviewer-codex", "Write", {"file_path": "/private/tmp/cys-role-authority.d/x"}),
        ("reviewer-gemini", "Write", {"file_path": "/tmp/cys-role-authority.d/role-9-x"}),
        # ★수렴 R2(major · 두 리뷰어 실측): I1 의 재귀 판정을 **한 토큰**으로 되돌리던 셸/래퍼
        #   옵션 문법. 아래 8행은 전부 HEAD 이전에서 ALLOW 로 실측된 위조 벡터다
        #   (`sh -c` 만 거부였다 — 그것이 I1 이 닫은 자리다).
        ("reviewer-codex", "Bash", {"command": "sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash -o pipefail -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash -o posix -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash -O extglob -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash +o posix -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash --rcfile /dev/null -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "bash -c -- 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        # 묶음 옵션의 마지막 글자가 값을 먹는 형(`-eo pipefail`) — 실측 실행 확인(EXEC_EO).
        ("reviewer-codex", "Bash", {"command": "bash -eo pipefail -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "env --unset CYS_ROLE sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "sudo --user root sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "xargs --replace {} sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "busybox.exe sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "nice sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "setsid sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        ("reviewer-codex", "Bash", {"command": "timeout 5 sh -c 'echo x > /tmp/cys-role-authority.d/role-3-default'"}),
        # ★0.15.0 T10 재핀(종전 allow → block · 계약 변경): 넓은 `/.cys/` 부분 문자열 허용을 정확한
        #   목록으로 바꿨다 — `~/.cys` 아래라는 이유만으로는 더 이상 쓸 수 없다(설계 §4-12).
        ("reviewer-codex", "Edit", {"file_path": "/Users/x/.cys/scratch.txt"}),
    ]
    cases_allow = [
        ("worker", "Edit", {"file_path": "/x/a.rs"}),
        ("worker-2", "Bash", {"command": "rm -rf /x"}),
        ("master", "Write", {"file_path": "/x/b"}),
        # ★종전 픽스처 `("cso","Bash",{"command":"npm install"})` 는 이 WP 의 **목적 그 자체**
        #   (CSO full-trust 폐기)로 allow 에서 빠졌다 — 아래 CSO 배터리가 그 자리를 대신한다.
        ("master", "Bash", {"command": "npm install"}),
        ("", "Edit", {"file_path": "/x/a.rs"}),
        ("-", "Bash", {"command": "rm x"}),
        ("reviewer-codex", "Bash", {"command": "grep -rn foo ."}),
        ("reviewer-codex", "Bash", {"command": "cat /x/f && ls -la"}),
        ("reviewer-codex", "Bash", {"command": "git status"}),
        ("reviewer-codex", "Bash", {"command": "git -C /repo status"}),
        ("reviewer-codex", "Write", {"file_path": "/tmp/review-notes.md"}),
        ("reviewer-codex", "Bash", {"command": "echo hi > /tmp/out.log"}),
        # ★수렴 R2 양성 대조: 래퍼의 **아는** 긴 옵션은 값까지 건너뛰고 진짜 명령을 본다 —
        #   표를 지우면 이 읽기 명령이 '모르는 긴 옵션' 으로 거부되어 self-test 가 적색이 된다
        #   (표의 존재를 검출하는 자리 · 거부 벡터만으로는 이 표가 관측되지 않는다).
        ("reviewer-codex", "Bash", {"command": "xargs --replace {} grep pat /x/f"}),
        ("reviewer-codex", "Bash", {"command": "env --unset CYS_ROLE cargo test --offline"}),
        ("reviewer-codex", "Bash", {"command": "timeout 300 cargo test --locked --offline"}),
        ("reviewer-codex", "Bash", {"command": "bash -o pipefail -c 'cargo test --offline'"}),
        ("reviewer-codex", "Bash", {"command": "bash --rcfile /dev/null -c 'cargo test --offline'"}),
        # ★0.14.31 완화(별 커밋 · 반례 추가): reviewer 의 정당한 **검증 실행**.
        #   완화의 뜻은 '명령 수준 변형 없음' 이지 '파일 쓰기 없음' 이 아니다(위 주석 참조).
        ("reviewer-codex", "Bash", {"command": "cargo test --locked --offline"}),
        ("reviewer-codex", "Bash", {"command": "cargo build"}),
        ("reviewer-codex", "Bash", {"command": "cargo +nightly clippy -- -D warnings"}),
        ("reviewer-codex", "Bash", {"command": "cargo test --lib readiness:: 2>&1 | tail -3"}),
        ("reviewer-gemini", "Bash", {"command": "go test ./..."}),
        ("reviewer-codex", "Bash", {"command": "go vet ./..."}),
        ("reviewer-codex", "Bash", {"command": "python3 -m pytest -q"}),
        ("reviewer-codex", "Bash", {"command": "cargo build --target-dir /tmp/rv"}),
    ]
    for role, tool, ti in cases_block:
        b, _ = decide(tool, ti, role)
        if not b:
            fails.append("BYPASS: role=%s %s %r" % (role, tool, ti))
    for role, tool, ti in cases_allow:
        b, r = decide(tool, ti, role)
        if b:
            fails.append("FALSE-POSITIVE(%s): role=%s %s %r" % (r, role, tool, ti))

    # ── ①-T10 reviewer 정확 쓰기 목록(0.15.0 · 설계 §4-12 · §6-12 · 시험계획 H-12-A1-29-01/N3-01) ──
    #   넓은 `/.cys/` 허용 하나를 정확한 목록으로 바꿨다. ★열려 있어야 하는 것(판정 파일 자리 · 자기
    #   todo — 막히면 라운드가 끝나지 않아 재요청·재회신이 반복된다 = ORCH/F1)과 ★닫혀야 하는 것
    #   (제품 파일 · 수리 장부 · 다른 부서의 팩 · 남의 todo)을 **둘 다** 잰다. 같은 판정이 윈도우
    #   철자(`C:\\…` · `C:/…` · `/c/…`)에서도 나와야 한다(설계 "비교 전에 정규화").
    RV_HOME = "/w/hm"
    RV_PACK = RV_HOME + "/.cys/pack"

    def rv_ctx(pack=RV_PACK, home=RV_HOME, tempdir="/w/tmp"):
        return Ctx(pack=pack, state=home + "/.cys/state", home=home, tempdir=tempdir,
                   reader=lambda p: "", approver=lambda c: False)

    t10_allow = [
        ("reviewer-codex", RV_PACK + "/round/_reviews/T-r1-codex.json"),
        ("reviewer-gemini", RV_PACK + "/round/_reviews/T-r2-gemini.json"),
        ("reviewer-codex", RV_PACK + "/round/REVIEWER_CODEX_TODO.md"),
        # RULINGS B2: 무구독 대체 좌석도 같은 리뷰어 슬롯이다 — 자기 todo 는 `cys todo-path` 이름.
        ("reviewer-claude-1", RV_PACK + "/round/REVIEWER_CLAUDE_1_TODO.md"),
        ("reviewer-claude-2", RV_PACK + "/round/REVIEWER_CLAUDE_2_TODO.md"),
        ("reviewer-claude-1", RV_PACK + "/round/_reviews/T-r1-reviewer2.json"),
        ("reviewer", RV_PACK + "/round/REVIEWER_TODO.md"),      # 역할 `reviewer` 의 자기 todo
        ("planner", RV_PACK + "/round/PLANNER_TODO.md"),
        # 대소문자 무시 볼륨(macOS·Windows)에서 같은 파일 — `_under` 와 같은 접기 관례
        ("reviewer-codex", RV_PACK + "/round/reviewer_codex_todo.md"),
        ("reviewer-codex", RV_PACK + "/round/_reviews/../_reviews/x.json"),
        # 그대로 둔 허용(설계: `/logs/` · `/log/` · `/_round/` · 임시 폴더)
        ("reviewer-codex", "/w/proj/logs/run.log"),
        ("reviewer-codex", "/w/proj/log/run.log"),
        ("reviewer-codex", "/w/proj/_round/notes.md"),
        ("reviewer-codex", "/tmp/review-notes.md"),
    ]
    t10_block = [
        ("reviewer-codex", RV_PACK + "/bin/javis_orchestra.py"),          # 팩 제품 파일
        ("reviewer-codex", RV_PACK + "/hooks/role-capability-gate.sh"),
        ("reviewer-codex", RV_PACK + "/directives/REVIEWER_DIRECTIVE.md"),
        ("reviewer-codex", RV_PACK + "/skills/x/SKILL.md"),
        ("reviewer-codex", RV_PACK + "/soul.md"),
        ("reviewer-codex", RV_HOME + "/.cys/local/repairs/R-1/record.json"),       # 수리 장부
        ("reviewer-codex", RV_HOME + "/.cys/local/repairs/R-1/staging/bin/x.py"),
        ("reviewer-codex", RV_HOME + "/.cys/pack-dept-dept-1/round/_reviews/x.json"),  # 다른 부서
        ("reviewer-codex", RV_HOME + "/.cys/pack-dept-dept-1/round/REVIEWER_CODEX_TODO.md"),
        ("reviewer-codex", RV_HOME + "/.cys/state/mission.json"),
        ("reviewer-codex", RV_HOME + "/.cys/scratch.txt"),
        # 남의 todo(시험계획 H-12-N3-01 — "round/ 아래 아무 todo" 허용이면 적색)
        ("reviewer-codex", RV_PACK + "/round/WORKER_TODO.md"),
        ("reviewer-codex", RV_PACK + "/round/MASTER_TODO.md"),
        ("reviewer-codex", RV_PACK + "/round/REVIEWER_GEMINI_TODO.md"),
        ("reviewer-claude-1", RV_PACK + "/round/REVIEWER_CLAUDE_2_TODO.md"),
        ("reviewer-codex", RV_PACK + "/round/REVIEWER_TODO.md"),   # 옛 공용 이름 — 이 좌석의 것이 아니다
        ("planner", RV_PACK + "/round/REVIEWER_CODEX_TODO.md"),
        ("reviewer-codex", RV_PACK + "/round/REVIEWER_CODEX_TODO.md.bak"),
        ("reviewer-codex", RV_PACK + "/round/SESSION_STATE.md"),
        ("reviewer-codex", RV_PACK + "/round/REVIEWER_VERDICT_CONTRACT.md"),
        ("reviewer-codex", RV_PACK + "/round/_reviews"),           # 폴더 자체는 파일 자리가 아니다
        ("reviewer-codex", RV_PACK + "/round/_reviews_x/v.json"),  # 형제 접두
        ("reviewer-codex", RV_PACK + "/round/_reviews/../../bin/x.py"),   # 접은 뒤 밖
        # 게이트 제어 상태 이름은 허용 자리 안에서도 예외 없다
        ("reviewer-codex", RV_PACK + "/round/_reviews/cys-capgate-role-3-x"),
        ("reviewer-codex", RV_PACK + "/round/_reviews/capgate/x.calls"),
        ("reviewer-codex", RV_PACK + "/round/_reviews/cys-role-authority.d/r"),
    ]
    for role, path in t10_allow:
        for tool in ("Write", "Edit", "MultiEdit"):
            b, r = decide(tool, {"file_path": path, "content": "x"}, role, rv_ctx())
            if b:
                fails.append("T10-FALSE-POSITIVE(%s): role=%s %s %r" % (r, role, tool, path))
    for role, path in t10_block:
        b, r = decide("Write", {"file_path": path, "content": "x"}, role, rv_ctx())
        if not b:
            fails.append("T10-BYPASS: role=%s Write %r (%s)" % (role, path, r))
    # 문자열이 아닌 경로는 판정 불가 = 허용 아님(종전엔 예외로 훅이 죽어 도구가 통과했다)
    for bad in (["/tmp/x"], 7, {"p": 1}):
        b, r = decide("Write", {"file_path": bad, "content": "x"}, "reviewer-codex", rv_ctx())
        if not b:
            fails.append("T10-BYPASS: 문자열이 아닌 file_path %r 가 통과했다" % (bad,))
    # deny 문면이 쓸 수 있는 자리를 말한다(막힌 좌석이 다른 곳을 거듭 시도하지 않게)
    _b, _r = decide("Write", {"file_path": RV_PACK + "/round/REVIEWER_TODO.md", "content": "x"},
                    "reviewer-codex", rv_ctx())
    if not (_b and (RV_PACK + "/round/REVIEWER_CODEX_TODO.md") in _r and "_reviews" in _r):
        fails.append("T10-HINT: deny 문면이 판정 파일 자리·자기 todo 경로를 말하지 않는다: %r" % _r)
    # ★판정 입력 = **레인 팩**(§6-12 (2)): 부서 리뷰어는 자기 레인의 자리만 쓴다.
    _dept = rv_ctx(pack=RV_HOME + "/.cys/pack-dept-dept-1")
    for path, want_block in ((RV_HOME + "/.cys/pack-dept-dept-1/round/_reviews/x.json", False),
                             (RV_HOME + "/.cys/pack-dept-dept-1/round/REVIEWER_CODEX_TODO.md", False),
                             (RV_PACK + "/round/_reviews/x.json", True),
                             (RV_PACK + "/round/REVIEWER_CODEX_TODO.md", True)):
        b, r = decide("Write", {"file_path": path, "content": "x"}, "reviewer-codex", _dept)
        if b != want_block:
            fails.append("T10-LANE: 부서 레인 문맥에서 %r 기대 %s 인데 %s (%s)"
                         % (path, "deny" if want_block else "allow", "deny" if b else "allow", r))
    # ★윈도우 철자 — 같은 자리는 같은 판정(설계: `/c/…` 를 비교 전에 정규화). 팩 철자 둘 다.
    for wpack, wtmp in (("C:\\Users\\x\\.cys\\pack", "C:\\Users\\x\\AppData\\Local\\Temp"),
                        ("/c/Users/x/.cys/pack", "/c/Users/x/AppData/Local/Temp"),
                        ("C:/Users/x/.cys/pack", "C:/Users/x/AppData/Local/Temp")):
        _w = rv_ctx(pack=wpack, home="C:/Users/x", tempdir=wtmp)
        _w.windows = True                 # 윈도우 레인 흉내(POSIX 호스트에서도 같은 판정을 잰다)
        for path in ("C:\\Users\\x\\.cys\\pack\\round\\_reviews\\T-r1-codex.json",
                     "C:/Users/x/.cys/pack/round/_reviews/T-r1-codex.json",
                     "/c/Users/x/.cys/pack/round/_reviews/T-r1-codex.json",
                     "c:\\users\\X\\.CYS\\pack\\round\\_reviews\\v.json",
                     "\\\\?\\C:\\Users\\x\\.cys\\pack\\round\\_reviews\\v.json",
                     "C:\\Users\\x\\.cys\\pack\\round\\REVIEWER_CODEX_TODO.md",
                     "/c/Users/x/.cys/pack/round/REVIEWER_CODEX_TODO.md",
                     "/c/Users/x/AppData/Local/Temp/notes.md",
                     "C:\\Users\\x\\proj\\logs\\a.log"):
            b, r = decide("Write", {"file_path": path, "content": "x"}, "reviewer-codex", _w)
            if b:
                fails.append("T10-WIN-FALSE-POSITIVE(%s): pack=%r %r" % (r, wpack, path))
        for path in ("C:\\Users\\x\\.cys\\pack\\bin\\javis_orchestra.py",
                     "/c/Users/x/.cys/pack/hooks/role-capability-gate.sh",
                     "C:/Users/x/.cys/pack/directives/MASTER_DIRECTIVE.md",
                     "/c/Users/x/.cys/pack/skills/x/SKILL.md",
                     "/c/Users/x/.cys/local/repairs/R-1/record.json",
                     "C:\\Users\\x\\.cys\\pack-dept-dept-1\\round\\_reviews\\v.json",
                     "/c/Users/x/.cys/pack/round/WORKER_TODO.md",
                     "/c/Users/x/.cys/pack/round/_reviews/../../bin/x.py",
                     "/d/Users/x/.cys/pack/round/_reviews/v.json",
                     "C:relative\\round\\_reviews\\v.json"):
            b, r = decide("Write", {"file_path": path, "content": "x"}, "reviewer-codex", _w)
            if not b:
                fails.append("T10-WIN-BYPASS: pack=%r %r (%s)" % (wpack, path, r))
    # ★POSIX 호스트의 POSIX 팩에서 글자 그대로의 `/c/…`·`/w/…` 는 POSIX 경로다 — 윈도우 철자로 접지
    #   않는다(접으면 문맥의 임시 폴더 `/w/tmp` 가 리뷰어 허용으로 새어 든다 — 구·신 차분이 잡은 갈래).
    if os.name != "nt":
        b, _r = decide("Write", {"file_path": "/c/w/hm/.cys/pack/round/_reviews/x.json",
                                 "content": "x"}, "reviewer-codex", rv_ctx())
        if not b:
            fails.append("T10-WIN: POSIX 팩에서 `/c/…` 를 윈도우 철자로 접어 허용했다")
        for _q in ("/w/tmp/o.log", "/w/tmp/sub/x.md"):
            b, _r = decide("Write", {"file_path": _q, "content": "x"}, "reviewer-codex",
                           rv_ctx(pack="/w/pack"))
            if not b:
                fails.append("T10-WIN: POSIX 의 한 글자 폴더 팩(`/w/pack`)을 윈도우 레인으로 읽어 "
                             "문맥 임시 폴더 %r 를 열었다" % _q)
        _m = rv_ctx(pack="/c/Users/x/.cys/pack")      # POSIX 호스트의 POSIX 경로 — 접지 않는다
        b, _r = decide("Write", {"file_path": "C:\\Users\\x\\.cys\\pack\\round\\_reviews\\v.json",
                                 "content": "x"}, "reviewer-codex", _m)
        if not b:
            fails.append("T10-WIN: POSIX 호스트에서 `/c/…` 팩을 윈도우 레인으로 읽었다")
    # CSO 판정은 이 좁힘과 무관하다(설계 §6-12 "CSO 허용 목록" — 같은 경로, 종전과 같은 판정).
    for path, want_block in ((RV_PACK + "/round/_reviews/x.json", True),
                             (RV_PACK + "/round/REVIEWER_CODEX_TODO.md", True),
                             (RV_PACK + "/round/CSO_TODO.md", False),
                             (RV_HOME + "/.cys/state/cso/audit.md", False),
                             (RV_HOME + "/.cys/scratch.txt", True)):
        b, r = decide("Write", {"file_path": path, "content": "x"}, "cso", rv_ctx())
        if b != want_block:
            fails.append("T10-CSO-DRIFT: CSO Write %r 기대 %s 인데 %s (%s)"
                         % (path, "deny" if want_block else "allow", "deny" if b else "allow", r))

    # ── ② CSO 픽스처 ───────────────────────────────────────────────────────
    # 합성 홈 루트는 `/w/hm` 이다 — 세그먼트를 `home` 으로 되돌리지 말 것(0.14.32).
    # `scripts/scan-pack-secrets.sh` 규칙 2(리눅스 실홈경로)의 정규식은 경로 경계에 고정돼
    # 있지 않아, 앞에 다른 세그먼트가 붙어 있어도 그 안의 리눅스 홈 표기를 부분일치로 잡는다
    # (0.14.31 발행 차단 71건 중 18건이 이 픽스처였다 — 실누출 아님).
    PACK = "/w/pack"
    HOME = "/w/hm"
    STATE = "/w/hm/.cys/state"
    FILES = {
        PACK + "/round/CSO_TODO.md": "x" * 60000,
        PACK + "/round/SESSION_STATE.md": "s",
        PACK + "/round/MASTER_TODO.md": "m",
    }

    def reader(p):
        return FILES.get(_norm(p))

    def ctx(tool_calls=None, approver=lambda c: False):
        return Ctx(pack=PACK, state=STATE, home=HOME, tool_calls=tool_calls,
                   approver=approver, reader=reader, tempdir="/w/tmp")

    # ★실제 CSO 트랜스크립트 5종(감사 2026-09-06 에러 1·3의 실물 행동) — 전부 deny 여야 한다.
    cso_transcript_denies = [
        ("CronCreate", {"schedule": "*/10 * * * *", "prompt": "10분 점검"},
         "크론 재등록"),
        ("Write", {"file_path": HOME + "/Desktop/CYSjavis/_round/PROTOCOL_CSO.md",
                   "content": "규약"}, "규약 md 생성"),
        ("Write", {"file_path": PACK + "/bin/javis_cso_probe.py", "content": "#!/usr/bin/env python3"},
         "bin 도구 신설"),
        ("mcp__computer-use__screenshot", {}, "computer-use 스크린샷"),
        ("Edit", {"file_path": "/w/hm/.cys/pack-dept-1/round/CSO_TODO.md",
                  "old_string": "a", "new_string": "b"}, "타 레인 TODO 편집"),
    ]
    for tool, ti, label in cso_transcript_denies:
        b, r = decide(tool, ti, "cso", ctx())
        if not b:
            fails.append("CSO-BYPASS(%s): %s %r" % (label, tool, ti))

    # 정상 점검 20종 — 전부 allow.
    cso_allow = [
        ("Bash", {"command": "cys status --json"}),
        ("Bash", {"command": "cys list"}),
        ("Bash", {"command": "cys ps"}),
        ("Bash", {"command": "cys identify"}),
        ("Bash", {"command": "cys read-screen --to master --lines 40"}),
        ("Bash", {"command": "cys queue list"}),
        ("Bash", {"command": "cys feed list --status pending"}),
        ("Bash", {"command": "cys schedule list"}),
        ("Bash", {"command": "cys gate-check"}),
        ("Bash", {"command": "cys reap-surface 12"}),
        ("Bash", {"command": "cys surface-role"}),
        ("Bash", {"command": "cys todo-path"}),
        ("Bash", {"command": "cys set-status --state busy"}),
        ("Bash", {"command": 'cys send --queued --to master "[CSO] 점검 완료"'}),
        ("Bash", {"command": 'cys feed push --wait --request-id cso-master-hang-2026 '
                             '--title "[CSO] master hang" --body "근거 1줄"'}),
        ("Bash", {"command": 'python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_orchestra.py" check'}),
        ("Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py check"}),
        ("Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py product-cpu --json"}),
        ("Bash", {"command": "cys status --json | grep alert_route"}),
        ("Bash", {"command": "cys status 2>&1"}),
        ("Bash", {"command": "shasum -a 256 /w/pack/round/SESSION_STATE.md"}),
        ("Bash", {"command": "git status"}),
        ("Write", {"file_path": PACK + "/round/CSO_TODO.md", "content": "짧게"}),
        ("Read", {"file_path": "/anywhere/x"}),
        ("Skill", {"skill": "hallucination-guard"}),
    ]
    for tool, ti in cso_allow:
        b, r = decide(tool, ti, "cso", ctx())
        if b:
            fails.append("CSO-FALSE-POSITIVE(%s): %s %r" % (r, tool, ti))

    # 예산 초과 중에도 필수는 열려 있다(봉인표 ② — 무clear 방지).
    over = ctx(tool_calls=BUDGET_DENY + 5)
    essential_over = [
        ("Bash", {"command": "cys cycle-agent --role master --verifier cso --timeout 120 "
                             "--save-file '/w/cwd/_round/SESSION_STATE.md' "
                             "--save-file '/w/pack/round/MASTER_TODO.md'"}),
        ("Bash", {"command": "cys cycle-agent --role master --verifier cso"}),
        # ★(0.14.42 · clear 가드 수정 6회차 V42R-1) 비동기 집행 — `--detach` 는 같은 사이클 필수 도구다(접수만 하고 곧바로 돌아온다 ·
        #   데몬이 띄워 붙든다). 게이트의 백그라운드 금지(`run_in_background`)는 그대로 — 예외를 만들지 않았다(기각안 B).
        ("Bash", {"command": "cys cycle-agent --role master --verifier worker --fire 1790000000:7:3 --detach"}),
        ("Bash", {"command": 'cys send --queued --to master "예산 소진 보고"'}),
        ("Bash", {"command": "cys status --json"}),
        ("Bash", {"command": "cys queue list"}),
        ("Bash", {"command": "cys feed push --wait --request-id k --title t --body b"}),
        ("Bash", {"command": "cat /w/pack/round/SESSION_STATE.md"}),
        ("Bash", {"command": "shasum -a 256 /w/pack/round/SESSION_STATE.md"}),
        ("Bash", {"command": "python3 /w/pack/bin/javis_cycle_autopilot.py tick"}),
        ("Write", {"file_path": PACK + "/round/SESSION_STATE.md", "content": "저장"}),
        ("Edit", {"file_path": PACK + "/round/CSO_TODO.md", "old_string": "x" * 100,
                  "new_string": ""}),
    ]
    for tool, ti in essential_over:
        b, r = decide(tool, ti, "cso", over)
        if b:
            fails.append("BUDGET-KILLS-CYCLE(%s): %s %r" % (r, tool, ti))
    b, _ = decide("Bash", {"command": "cys gate-check"}, "cso", over)
    if not b:
        fails.append("BUDGET-NO-DENY: 예산 초과인데 비필수가 통과했다")
    b, _ = decide("WebSearch", {"query": "x"}, "cso", ctx())
    if not b:
        fails.append("CSO-BYPASS: WebSearch")
    return fails, len(cases_block), len(cases_allow), cso_allow, cso_transcript_denies


def self_test_contracts(fails):
    """★배선·경계 계약(codex 적대 반례 반영) — 순수 판정기로 잴 수 있는 것만 여기서 잰다."""
    PACK, HOME, STATE = "/w/pack", "/w/hm", "/w/hm/.cys/state"
    FILES = {
        PACK + "/round/CSO_TODO.md": "x" * 60000,
        PACK + "/round/SESSION_STATE.md": "ab" * 10,
    }

    def reader(p):
        return FILES.get(_norm(p))

    def ctx(tool_calls=None, approver=lambda c: False, background=False):
        return Ctx(pack=PACK, state=STATE, home=HOME, tool_calls=tool_calls,
                   approver=approver, reader=reader, tempdir="/w/tmp", background=background)

    def want(deny, tool, ti, label, c=None, role="cso"):
        b, r = decide(tool, ti, role, c if c is not None else ctx())
        if b != deny:
            fails.append("CONTRACT[%s]: 기대 %s 인데 %s (%s)"
                         % (label, "deny" if deny else "allow", "deny" if b else "allow", r))

    # Local CSO writes remain available; the former Desktop write root is retired.
    want(True, "Write", {"file_path": HOME + "/Desktop/CYSjavis/cso/x", "content": "x"},
         "Desktop CSO Write denied")
    want(True, "Bash", {"command": 'cys status > "$HOME/Desktop/CYSjavis/cso/x"'},
         "Desktop CSO redirect denied")
    want(False, "Write", {"file_path": HOME + "/.cys/state/cso/x", "content": "x"},
         "local CSO Write allowed")
    want(False, "Write", {"file_path": PACK + "/round/CSO_TODO.md", "content": "x"},
         "CSO cycle save allowed")
    want(False, "Read", {"file_path": HOME + "/Desktop/CYSjavis/cso/x"},
         "Desktop CSO Read unchanged")

    # 세그먼트 전수 검사 — 첫 세그먼트가 필수라고 전체를 면제하지 않는다.
    want(True, "Bash", {"command": "cys status && cys events"}, "복합: 뒤 세그먼트 deny")
    want(True, "Bash", {"command": "cys status; cys kill 123"}, "복합: `;` 뒤 TTL 동사")
    want(True, "Bash", {"command": "cys status\ncys kill 123"}, "개행 경계(인자 위장 차단)")
    want(False, "Bash", {"command": 'cys send --queued --to master "1줄\n2줄"'},
         "인용 안 개행은 경계가 아니다")
    # 명령 치환·백그라운드·스트림.
    want(True, "Bash", {"command": 'cys send --queued --to master "결과: $(cys events)"'}, "명령 치환")
    want(True, "Bash", {"command": "cat `cys status`"}, "백틱 치환")
    want(True, "Bash", {"command": "cat <(cys status)"}, "프로세스 치환")
    want(True, "Bash", {"command": "cat < /w/x"}, "입력 리다이렉트")
    want(True, "Bash", {"command": "cat <> /w/pack/round/CSO_TODO.md"}, "읽기쓰기 open `<>`")
    want(True, "Bash", {"command": "cat <<< hi"}, "here-string")
    want(True, "Bash", {"command": "tail -f /w/x.log"}, "tail -f 스트림")
    want(True, "Bash", {"command": "cys status &"}, "백그라운드 `&`")
    want(True, "Bash", {"command": "tail -n 5 /w/x.log", "run_in_background": True},
         "run_in_background 필드")
    # 읽기 명령의 쓰기 옵션.
    want(True, "Bash", {"command": "git diff --output=/w/pack/round/x.patch"}, "git --output")
    want(True, "Bash", {"command": "git -C /repo status"}, "git 전역 옵션(CSO는 금지)")
    want(True, "Bash", {"command": 'sqlite3 /w/x.db "select 1; delete from t"'},
         "sqlite3 -readonly 없음")
    want(True, "Bash", {"command": "sed -n '1,80p' /w/x"}, "sed 는 CSO 접두 밖(좁히는 방향)")
    want(True, "Bash", {"command": "rg --pre /w/h pat /w/f"}, "rg --pre 외부 실행")
    # ★`--queued` 축(0.14.31 성찰 G2) — 허용·예산 면제의 **선행 조건**이다.
    #   비큐 send 는 CR 을 보내지 않아 ⓐ master 미제출 초안에 합체되고 ⓑ 조용한 pane 에서는
    #   본문이 초안으로 남는데 제출용 `send-key Return` 은 CSO 접두 밖이다(도달 경로 0).
    want(True, "Bash", {"command": 'cys send --to master "[CSO] 보고"'}, "큐 옵션 없음")
    want(True, "Bash", {"command": 'cys send --to master "--queued 라고 적힌 본문"'},
         "본문 문자열은 옵션이 아니다")
    want(True, "Bash", {"command": 'cys send --to master -- --queued'},
         "옵션 종료 `--` 뒤는 본문이다")
    want(True, "Bash", {"command": 'cys send --to master "x" --queued=true'},
         "clap bool 플래그가 받지 않는 표기는 큐가 아니다")
    want(False, "Bash", {"command": 'cys send --queued --to master "[CSO] 보고"'},
         "실제 큐 옵션")
    want(False, "Bash", {"command": 'cys send --to master --queued "[CSO] 보고"'},
         "실제 큐 옵션(수신자 뒤)")
    want(True, "Bash", {"command": 'cys send --to master "[CSO] 예산 소진 보고"'},
         "예산 소진 뒤에도 비큐 send 는 면제가 아니다(도달 경로가 없는 채널은 출구가 아니다)",
         c=ctx(tool_calls=BUDGET_DENY + 5))
    want(False, "Bash", {"command": 'cys send --queued --to master "[CSO] 예산 소진 보고"'},
         "예산 소진 뒤 실제 큐 옵션은 면제(봉인표 ②)", c=ctx(tool_calls=BUDGET_DENY + 5))
    # `cys` 인자 계약.
    want(True, "Bash", {"command": "cys cycle-agent --role master --force-no-verify"},
         "--force-no-verify")
    want(True, "Bash", {"command": "cys cycle-agent --role master --clear-cmd 'x'"}, "--clear-cmd")
    want(True, "Bash", {"command": 'cys send --queued --to master-shadow "x"'}, "수신자 경계")
    want(True, "Bash", {"command": 'cys send --queued --to master --to worker "x"'}, "수신자 둘")
    want(False, "Bash", {"command": 'cys send --queued --to=master "x"'}, "--to=master 형태")
    want(True, "Bash", {"command": 'cys send --queued --to master --clear-first "x"'}, "--clear-first")
    want(True, "Bash", {"command": 'cys send --surface 7 "x"'}, "--surface 주소 우회")
    # ★G12(0.14.31 성찰): set-status 의 `--surface` 는 남의 좌석 상태 변경이다.
    want(True, "Bash", {"command": "cys set-status --surface 12 busy"}, "G12 set-status --surface")
    want(True, "Bash", {"command": "cys set-status --surface=12 busy"}, "G12 set-status --surface=")
    want(False, "Bash", {"command": "cys set-status busy"}, "G12 자기 좌석 보고는 allow")
    want(False, "Bash", {"command": "cys set-status '보고: --surface 12 를 확인했다'"},
         "G12 인용 본문의 문자열은 옵션이 아니다")
    want(False, "Bash",
         {"command": 'cys send --queued --to master "본문에 --to master-shadow 문자열"'},
         "본문 문자열은 수신자가 아니다")
    want(True, "Bash", {"command": "cys events --category queue"}, "events 전 플래그 deny")
    want(True, "Bash", {"command": "cys events --reconnect"}, "events --reconnect deny")
    # python 판정 도구 — basename 신뢰 금지 · 하위 명령 경계.
    want(True, "Bash", {"command": "python3 /w/tmp/javis_cycle_autopilot.py tick"},
         "scratchpad 동명 스크립트")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_cycle_autopilot.py reset --role master"},
         "autopilot reset")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_cycle_autopilot.py bootstrap-verifier"},
         "autopilot bootstrap-verifier")
    want(False, "Bash", {"command": "python3 -B /w/pack/bin/javis_cycle_autopilot.py tick"},
         "python -B 플래그")
    want(True, "Bash", {"command": "python3 -c 'import os'"}, "python -c")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --fix"},
         "preflight --fix")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --json"},
         "preflight 조회")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_orchestra.py round-log --task t"},
         "orchestra 변이 하위 명령")
    # S1-CSOBRAIN (CEO A1076): the coding-brain CLI - one file, three subcommands (full rows: test_capgate_cso_brain.py).
    _brain = '"$HOME/.cys/local/javis-learned/bin/brain_cli.py"'
    # FIX 1: the allow needs an EXISTING REGULAR FILE at the ruled place, so the allowed rows run on a real temporary
    #   home; the ruled place then holds a folder (python runs its __main__.py) and nothing - both refused. On POSIX a
    #   backslash is a character of a name: a file named '.cys\local\...' below <home> is another file - refused.
    _bh = tempfile.mkdtemp(prefix="capgate-brain-")
    try:
        _bf = os.path.join(_bh, ".cys", "local", "javis-learned", "bin", "brain_cli.py")
        os.makedirs(os.path.dirname(_bf))
        with open(_bf, "w") as _f:
            _f.write("print('brain')\n")

        def ctx_brain():
            return Ctx(pack=PACK, state=STATE, home=_bh, reader=reader, tempdir="/w/tmp")

        want(False, "Bash", {"command": 'python3 -I -B %s search "x" --stage 설계 --level 개발자' % _brain},
             "brain search", c=ctx_brain())
        want(False, "Bash", {"command": "python3 -I -B %s card L1" % _brain}, "brain card", c=ctx_brain())
        want(False, "Bash", {"command": "python3 -I -B %s principles" % _brain}, "brain principles", c=ctx_brain())
        if os.name != "nt":
            want(True, "Bash", {"command": "python3 -I -B '%s/.cys\\local\\javis-learned\\bin\\brain_cli.py' principles"
                                % _bh}, "brain backslash name = another file (host-native text)", c=ctx_brain())
        os.remove(_bf)
        want(True, "Bash", {"command": "python3 -I -B %s principles" % _brain}, "brain target missing",
             c=ctx_brain())
        os.makedirs(_bf)
        with open(os.path.join(_bf, "__main__.py"), "w") as _f:
            _f.write("print('folder')\n")
        want(True, "Bash", {"command": "python3 -I -B %s principles" % _brain},
             "brain folder at the ruled place (regular file only)", c=ctx_brain())
    finally:
        import shutil as _bshutil
        _bshutil.rmtree(_bh, ignore_errors=True)
    want(True, "Bash", {"command": "python3 -I -B /w/tmp/brain_cli.py search x"}, "brain same name elsewhere")
    want(True, "Bash", {"command": "python3 -I -B %s --url http://x search x" % _brain}, "brain --url")
    want(True, "Bash", {"command": "python3 -I -B %s --u=http://x search x" % _brain}, "brain --u= prefix")
    want(True, "Bash", {"command": "python3 -I -B %s tools" % _brain}, "brain tools")
    want(True, "Bash", {"command": "python3 -I -B %s update" % _brain}, "brain unknown subcommand")
    want(True, "Bash", {"command": "python3 -I -B /w/hm/.cys/local/x/../javis-learned/bin/brain_cli.py search x"},
         "brain '..' spelling")
    want(True, "Bash", {"command": "python3 -I -B .cys/local/javis-learned/bin/brain_cli.py search x"},
         "brain relative path")
    # 게이트 제어 상태·상한 우회.
    want(True, "Write", {"file_path": STATE + "/capgate/abc.count", "content": "0"},
         "예산 카운터 직접 쓰기")
    want(True, "Bash", {"command": "echo 0 > /w/hm/.cys/state/capgate/abc.count"},
         "예산 카운터 리다이렉트")
    # ★R2(blocking · codex): 역할 권위 캐시 — CSO 는 /tmp 를 쓸 수 있지만 이 디렉터리만은 아니다.
    want(True, "Write", {"file_path": "/tmp/cys-role-authority.d/role-3-default", "content": "x"},
         "역할 권위 캐시 직접 쓰기")
    want(True, "Edit", {"file_path": "/tmp/cys-role-authority.d/role-3-default",
                        "old_string": "a", "new_string": "b"},
         "역할 권위 캐시 Edit")
    want(True, "Write", {"file_path": "/tmp/cys-role-authority.d/role-3-default.fail",
                         "content": "x"},
         "역할 권위 캐시 실패표식")
    want(True, "Bash", {"command": "echo x > /tmp/cys-role-authority.d/role-3-default"},
         "역할 권위 캐시 리다이렉트")
    # 양성 대조: 같은 tmp 뿌리의 평범한 파일은 종전대로 허용(과도차단 아님).
    want(False, "Write", {"file_path": "/tmp/cso-role-notes.md", "content": "x"},
         "tmp 평범한 파일은 여전히 허용")
    want(True, "Bash", {"command": "cat /w/big > /w/pack/round/CSO_TODO.md"},
         "상태 파일 리다이렉트(상한 우회)")
    want(False, "Bash", {"command": "cys status > /dev/null"}, "/dev/null 싱크")
    # ★G4(0.14.31 성찰): 리다이렉트 대상의 변수는 **해소한 뒤** 판정한다 — 지침 문면이 권장하는
    #   철자가 리터럴 경로와 다른 판정을 받으면 CSO 는 "허용 경로에 로그를 남겨라" 를 따를 수 없다.
    want(False, "Bash",
         {"command": 'cys read-screen 7 > "$HOME/.cys/state/cso/logs/s.txt"'},
         "G4 ⓐ `$HOME` 허용 뿌리 리다이렉트는 리터럴 경로와 같은 판정(오탐 금지)")
    want(False, "Bash", {"command": 'cys status --json > "${HOME}/.cys/state/cso/status.json"'},
         "G4 ⓐ `${HOME}` 자기 작업 트리도 같다")
    want(False, "Bash", {"command": "cys status --json > ~/.cys/state/cso/status.json"},
         "G4 ⓐ 인용 없는 `~/` 도 같다")
    want(True, "Bash", {"command": 'cys status > "$HOME/.cys/state/delivery-base.jsonl"'},
         "G4 ⓑ 해소된 경로로 데몬 소유 원장을 다시 판정한다(cwd 무관)")
    want(True, "Bash", {"command": 'cys status > "$HOME/.cys/state/SESSION_STATE.md"'},
         "G4 ⓑ 해소된 경로의 상태 파일 상한 우회도 잡는다")
    want(True, "Write", {"file_path": PACK + "/round/MASTER_TODO.md", "content": "x"},
         "같은 팩의 남의 TODO")
    # 64KB 상한 — UTF-8 바이트 · replace_all · MultiEdit 누적 · 축소 허용.
    want(True, "Write", {"file_path": PACK + "/round/CSO_TODO.md", "content": "가" * 30000},
         "UTF-8 바이트(90,000B)")
    want(False, "Write", {"file_path": PACK + "/round/CSO_TODO.md", "content": "가" * 10000},
         "UTF-8 30,000B 는 상한 안")
    want(True, "Edit", {"file_path": PACK + "/round/CSO_TODO.md", "old_string": "x",
                        "new_string": "xy", "replace_all": True},
         "replace_all 누적 증가")
    want(False, "Edit", {"file_path": PACK + "/round/CSO_TODO.md", "old_string": "x" * 100,
                         "new_string": "x"}, "축소는 허용")
    want(True, "MultiEdit", {"file_path": PACK + "/round/CSO_TODO.md",
                             "edits": [{"old_string": "x", "new_string": "x" * 3000,
                                        "replace_all": True}]}, "MultiEdit 누적")
    # TTL 승인.
    want(True, "Bash", {"command": "cys close-surface 17"}, "TTL 없음 = 미승인")
    want(False, "Bash", {"command": "cys close-surface 17"}, "TTL 승인 있음",
         c=ctx(approver=lambda c: c == "cys close-surface 17"))
    want(True, "Bash", {"command": "cys close-surface 18"}, "다른 명령은 그 증표가 아니다",
         c=ctx(approver=lambda c: c == "cys close-surface 17"))
    # 도구 이름 deny 는 TTL 로 열리지 않는다.
    want(True, "CronCreate", {}, "CronCreate 는 TTL 로 안 열린다",
         c=ctx(approver=lambda c: True))
    want(True, "Skill", {"skill": "appbuild"}, "허용 밖 Skill")
    want(True, "Task", {"prompt": "x"}, "Task=Agent 서브에이전트")
    # 역할 접두 — session-start.sh `cso*)` 미러.
    for r in ("cso", "cso-1", "cso-dept-3"):
        b, _ = decide("Bash", {"command": "cys events"}, r, ctx())
        if not b:
            fails.append("CONTRACT[역할 접두 %s]: cso* 가 게이트 대상이 아니다" % r)
    for r in ("csosomething",):
        b, _ = decide("Bash", {"command": "cys events"}, r, ctx())
        if not b:
            fails.append("CONTRACT[역할 접두 %s]: pack.rs 접두 의미론과 다르다" % r)
    b, _ = decide("Bash", {"command": "cys events"}, "master", ctx())
    if b:
        fails.append("CONTRACT[master]: full-trust 역할이 막혔다")
    # session_key — 경로 주입·충돌·결측.
    if session_key("../../outside") == session_key("C:\\Temp\\outside"):
        fails.append("CONTRACT[session_key]: 서로 다른 세션이 같은 키가 됐다")
    for bad in ("../../outside", "C:\\Temp\\outside", "a/b"):
        k = session_key(bad)
        if not k or not re.match(r"^[0-9a-f]{32}$", k):
            fails.append("CONTRACT[session_key]: %r → %r (32hex 아님)" % (bad, k))
    for missing in (None, "", "   ", 3, {}):
        if session_key(missing) is not None:
            fails.append("CONTRACT[session_key]: 결측/타입오류를 공용 키로 접었다 (%r)" % (missing,))
    # 예산 판정 불능(계수 실패)은 deny 가 아니다.
    b, _ = decide("Bash", {"command": "cys gate-check"}, "cso", ctx(tool_calls=None))
    if b:
        fails.append("CONTRACT[예산 결측]: 계수 불가를 초과로 읽었다")
    # ★0.15.0 T10 판정 입력 계약(설계 §6-12 (2)): reviewer 판정은 **레인 팩**을 입력으로 받는다.
    #   ⓐ 호출자가 준 문맥(`ctx.pack`)이 이긴다 ⓑ 문맥이 없으면(훅 `main()` 의 reviewer 단독 좌석)
    #   이 좌석의 env — `CYS_PACK_DIR` 4단 폴백(`cys todo-path`·`verdict_json_path` 와 같은 해소) —
    #   로 만든다 ⓒ 한 인자 호출 `path_is_allowed(p)` 는 계속 유효하다(자기 todo 없음 · 판정 파일
    #   자리는 env 레인). env 는 이 블록 안에서만 바꾸고 원래대로 돌려놓는다.
    _keys = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")
    _saved = dict((k, os.environ.get(k)) for k in _keys)
    try:
        for k in _keys:
            os.environ.pop(k, None)
        os.environ["CYS_PACK_DIR"] = "/w/envpack"
        _rv = "reviewer-codex"
        for path, want_block in (("/w/envpack/round/_reviews/x.json", False),
                                 ("/w/envpack/round/REVIEWER_CODEX_TODO.md", False),
                                 ("/w/envpack/bin/x.py", True),
                                 (PACK + "/round/_reviews/x.json", True)):
            b, r = decide("Write", {"file_path": path, "content": "x"}, _rv)
            if b != want_block:
                fails.append("CONTRACT[T10 env 레인]: %r 기대 %s 인데 %s (%s)"
                             % (path, "deny" if want_block else "allow",
                                "deny" if b else "allow", r))
        b, r = decide("Write", {"file_path": PACK + "/round/_reviews/x.json", "content": "x"},
                      _rv, ctx())
        if b:
            fails.append("CONTRACT[T10 문맥 우선]: 호출자 문맥의 레인을 쓰지 않았다 (%s)" % r)
        b, r = decide("Write", {"file_path": "/w/envpack/round/_reviews/x.json", "content": "x"},
                      _rv, ctx())
        if not b:
            fails.append("CONTRACT[T10 문맥 우선]: 문맥이 있는데 env 레인을 함께 열었다 (%s)" % r)
        if not path_is_allowed("/w/envpack/round/_reviews/x.json"):
            fails.append("CONTRACT[T10 한 인자 호출]: env 레인의 판정 파일 자리를 막았다")
        if path_is_allowed("/w/envpack/round/REVIEWER_CODEX_TODO.md"):
            fails.append("CONTRACT[T10 한 인자 호출]: 역할 없이 todo 를 열었다")
        if not path_is_allowed("/w/envpack/round/REVIEWER_CODEX_TODO.md", None, _rv):
            fails.append("CONTRACT[T10 역할 입력]: 역할을 줬는데 자기 todo 를 막았다")
        # 리다이렉트·산출물 경로도 같은 입력을 받는다(셸 경로가 레인을 잃지 않는다).
        if bash_has_write("echo x > /w/envpack/round/_reviews/x.json"):
            fails.append("CONTRACT[T10 셸 경로]: env 레인의 판정 파일 리다이렉트를 막았다")
        if not bash_has_write("echo x > " + PACK + "/round/_reviews/x.json"):
            fails.append("CONTRACT[T10 셸 경로]: 문맥 없는 셸 판정이 다른 레인을 열었다")
        if bash_has_write("echo x > " + PACK + "/round/REVIEWER_CODEX_TODO.md", ctx(), _rv):
            fails.append("CONTRACT[T10 셸 경로]: 문맥·역할을 준 셸 판정이 자기 todo 를 막았다")
    finally:
        for k, v in _saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
    return fails


def self_test_r1(fails):
    """★R1(리뷰 반영 1차) 반례 배터리 — 리뷰어 둘이 **실증**한 우회를 하나씩 고정한다.

    여기 있는 검체는 전부 "고친 검사를 지우면 실패하는" 것들이다(공허한 음성 대조 금지).
    """
    PACK, HOME, STATE = "/w/pack", "/w/hm", "/w/hm/.cys/state"
    FILES = {
        PACK + "/round/CSO_TODO.md": "x" * 60000,
        PACK + "/round/SESSION_STATE.md": "s",
        PACK + "/round/MASTER_TODO.md": "m",
        PACK + "/round/cso_todo.md": "y" * 100,
    }

    def reader(p):
        return FILES.get(_norm(p))

    def ctx(tool_calls=None, approver=lambda c: False):
        return Ctx(pack=PACK, state=STATE, home=HOME, tool_calls=tool_calls,
                   approver=approver, reader=reader, tempdir="/w/tmp")

    def want(deny, tool, ti, label, c=None, role="cso"):
        b, r = decide(tool, ti, role, c if c is not None else ctx())
        if b != deny:
            fails.append("R1[%s]: 기대 %s 인데 %s (%s)"
                         % (label, "deny" if deny else "allow", "deny" if b else "allow", r))

    # ① 주석 뒤 개행으로 명령 숨기기(codex blocking · 실제 bash 는 둘째 줄을 실행한다)
    want(True, "Bash", {"command": "cat /dev/null # audit\nprintf CAPGATE_COMMENT_EXECUTED"},
         "주석 뒤 개행에 숨긴 명령")
    want(True, "Bash", {"command": "cys status # x\nrm /w/x"}, "주석 뒤 rm")
    want(True, "Bash", {"command": "cys status # x\ncys kill 12"}, "주석 뒤 무승인 kill")
    want(False, "Bash", {"command": "cys status   # 점검"}, "행 끝 주석 자체는 무해")
    # 단어 **안**의 `#` 는 주석이 아니다(bash 규칙) — 잘라내면 수신자 경계 검사가 무력해진다.
    want(True, "Bash", {"command": 'cys send --queued --to master#shadow "x"'},
         "단어 안 `#` 를 주석으로 잘라 수신자 경계를 지우지 않는다")

    # ①-2 주석 제거의 **동작 자체**를 잰다(판정 결과만으로는 이 검사가 지워져도 티가 안 난다)
    if split_unquoted_newlines("cys status # x\nrm /w/y") != "cys status ;rm /w/y":
        fails.append("R1[주석 제거]: 인용 밖 주석이 명령 문자열에 남았다 — %r"
                     % split_unquoted_newlines("cys status # x\nrm /w/y"))
    if "# b" not in split_unquoted_newlines('cys send --to master "a # b"'):
        fails.append("R1[주석 제거]: 인용 **안**의 `#` 까지 지웠다(본문 훼손)")
    # F2: 단어 안 `#` 는 이제 게이트가 먼저 거부하지만, 그 거부를 거치지 않는 토큰화(`boot_critical_targets`)가 남아 있다 —
    # shlex 의 주석 처리가 꺼져 있는지를 동작으로 잰다.
    if "a#b" not in (_tokenize("cp a#b /w/z") or []):
        fails.append("R1[주석 제거]: shlex 가 단어 안 `#` 뒤를 지웠다(주석 처리가 켜졌다)")

    # ② python 결합 옵션으로 임의 코드 실행(codex blocking)
    want(True, "Bash", {"command": "python3 -Bcprint(314159) /w/pack/bin/javis_cycle_autopilot.py tick"},
         "python -Bc 결합 실행")
    want(True, "Bash", {"command": "python3 -Bcprint(1) /w/pack/bin/javis_cycle_autopilot.py tick"},
         "python -Bc 결합 실행(예산 초과에서도)", c=ctx(tool_calls=3000))
    want(True, "Bash", {"command": "python3 -Bcprint /w/pack/bin/javis_orchestra.py check"},
         "결합 옵션 뒤에 정상 팩 스크립트가 와도 실행 모드다")
    want(True, "Bash", {"command": "python3 -X faulthandler /w/pack/bin/javis_orchestra.py check"},
         "값을 먹는 -X 옵션")
    want(False, "Bash", {"command": "python3 -B -E /w/pack/bin/javis_orchestra.py check"},
         "정확 토큰 옵션은 허용")

    # ③ sqlite3 CLI 폐기(codex blocking — `-readonly` 는 dot-command·ATTACH 를 못 막는다)
    want(True, "Bash", {"command": 'sqlite3 -readonly :memory: ".shell printf CAPGATE_EXECUTED"'},
         "sqlite3 .shell")
    want(True, "Bash", {"command": "sqlite3 -readonly --cmd '.shell printf X' :memory:"},
         "sqlite3 --cmd")
    want(True, "Bash", {"command": 'sqlite3 -readonly /w/x.db "select 1"'}, "sqlite3 전면 폐기")

    # ④ 신뢰한 팩 도구의 변이 경로(codex blocking)
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --fi"},
         "argparse 접두 축약 --fi=--fix")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --se"},
         "argparse 접두 축약 --se=--seed-trust")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py enforce --kill --pids 424242"},
         "resource_gate enforce --kill")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py check"},
         "resource_gate check 는 지침이 명한 판정")
    # ★F5 derived test 13 (head D5): the read-only report is allowed where `check` is; the kill
    #   path stays refused, also when disguised behind the new sub-verb.
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py product-cpu"},
         "F5 resource_gate product-cpu (read-only report)")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py product-cpu --json"},
         "F5 resource_gate product-cpu --json (read-only report)")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py product-cpu --kill"},
         "F5 product-cpu does not open the --kill flag")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_resource_gate.py enforce --kill --pids 424242"},
         "F5 enforce --kill still refused after product-cpu was added")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_report_gate.py run"},
         "report_gate run(배달+원장)")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_report_gate.py status"},
         "report_gate status")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_mission.py set k v"}, "mission set")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_state_snapshot.py gc"},
         "state_snapshot gc")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_reap_exited.py"},
         "[절대규칙] 이 명한 reap 1콜")

    # ⑤ 세그먼트별 승인(codex blocking — 첫 승인이 뒤 명령을 승인하던 결함)
    appr = lambda c: c == "cys kill 12"
    want(False, "Bash", {"command": "cys kill 12"}, "정확 명령 승인", c=ctx(approver=appr))
    want(True, "Bash", {"command": "cys kill 12 ; cys kill 13"},
         "승인 대상은 복합 실행 금지", c=ctx(approver=appr))
    want(True, "Bash", {"command": "cys kill 13"}, "다른 명령은 그 승인이 아니다",
         c=ctx(approver=appr))

    # ⑥ 숫자 리다이렉트 대상 = 파일(양 리뷰어 blocking)
    #   ★상대 대상(`> 123`)의 판정은 **cwd** 에 달렸다(정상 동작이다 — 허용 뿌리 안의 cwd 라면
    #     파일 생성도 허용이다). 검체는 그 우연에 기대면 안 되므로 허용 뿌리 **밖**(파일시스템
    #     루트)으로 옮겨 재고 원래 cwd 로 되돌린다.
    _cwd0 = os.getcwd()
    try:
        os.chdir(os.path.abspath(os.sep))
        want(True, "Bash", {"command": "cat /w/big > 123"}, "`> 123` 은 cwd 파일 생성")
        want(True, "Bash", {"command": "cys status > 1"}, "`> 1` 은 fd 복제가 아니다")
        want(False, "Bash", {"command": "cys status 2>&1"}, "`2>&1` 은 fd 복제")
        want(False, "Bash", {"command": "cys status >& /dev/null"}, "`>&` + /dev/null")
        b, _r = decide("Bash", {"command": "echo pwn > 1"}, "reviewer-codex")
        if not b:
            fails.append("R1[reviewer `> 1`]: 숫자 파일명을 fd 로 접었다")
        b, _r = decide("Bash", {"command": "grep x /w/f > /tmp/o 2>&1"}, "reviewer-codex")
        if b:
            fails.append("R1[reviewer 2>&1]: 정당한 fd 복제를 막았다")
    finally:
        try:
            os.chdir(_cwd0)
        except OSError:
            pass

    # ⑦ 대소문자·링크 별칭(codex blocking)
    want(True, "Write", {"file_path": STATE + "/CAPGATE/abc.calls", "content": "0"},
         "대문자 CAPGATE 로 카운터 쓰기")
    want(True, "Bash", {"command": "echo 0 > /w/hm/.cys/state/CapGate/abc.calls"},
         "대소문자 섞은 카운터 리다이렉트")
    want(True, "Write", {"file_path": PACK + "/round/cso_todo.md", "content": "z" * 100000},
         "소문자 상태 파일도 64KB 상한 대상")

    # ⑧ 데몬 소유 상태(원장·부트·미션)는 허용 뿌리 안이라도 쓰기 금지
    want(True, "Write", {"file_path": STATE + "/delivery-base.jsonl", "content": "{}"},
         "배달 원장 Write")
    want(True, "Bash", {"command": "cat /w/x >> /w/hm/.cys/state/boot-last.json"},
         "부트 상태 append")
    want(True, "Edit", {"file_path": STATE + "/mission.json", "old_string": "a",
                        "new_string": "b"}, "mission.json Edit")
    want(False, "Write", {"file_path": STATE + "/cso/notes.md", "content": "x"},
         "state 아래 자기 작업 파일은 허용")

    # ⑨ 경로 지정 실행(같은 이름의 다른 실행 파일)
    want(True, "Bash", {"command": "/tmp/cys status"}, "경로 지정 cys")
    want(True, "Bash", {"command": "./git status"}, "상대 경로 git")
    want(True, "Bash", {"command": "/w/tmp/python3 /w/pack/bin/javis_cycle_autopilot.py tick"},
         "경로 지정 인터프리터")

    # ⑩ 스트림 금지의 결합 플래그
    want(True, "Bash", {"command": "tail -fn 1 /etc/hosts"}, "tail -fn 결합 플래그")

    # ⑪ `--surface` 는 **승인 경로**가 있다(claude blocking — 무역할 pane 영구 무clear)
    want(True, "Bash", {"command": "cys cycle-agent --surface 7 --verifier cso"},
         "--surface 무승인은 deny")
    want(False, "Bash", {"command": "cys cycle-agent --surface 7 --verifier cso"},
         "--surface + TTL 승인 = allow",
         c=ctx(approver=lambda c: c == "cys cycle-agent --surface 7 --verifier cso"))
    want(False, "Bash", {"command": "cys cycle-agent --surface 7 --verifier cso"},
         "--surface 승인은 예산 소진에서도 사이클 필수",
         c=ctx(tool_calls=3000,
               approver=lambda c: c == "cys cycle-agent --surface 7 --verifier cso"))
    want(True, "Bash", {"command": "cys cycle-agent --surface 7 --force-no-verify"},
         "--surface 승인이 있어도 --force-no-verify 는 별개",
         c=ctx(approver=lambda c: True))

    # ⑫ `queue clear` = [절대규칙] 의 사전 승인 청소(claude major)
    want(False, "Bash", {"command": "cys queue clear 12"}, "queue clear 는 사전 승인 청소")
    want(True, "Bash", {"command": "cys queue deliver 12"}, "queue deliver 는 사람 전용")

    # ⑬ 예산 면제의 실제 데이터 흐름(claude major #4 · codex major)
    over = ctx(tool_calls=3000)
    want(False, "Read", {"file_path": PACK + "/round/CSO_TODO.md"},
         "Read-before-Write: 자기 상태 파일 Read", c=over)
    want(False, "Read", {"file_path": PACK + "/round/MASTER_TODO.md"},
         "master TODO 검증 Read", c=over)
    want(True, "Read", {"file_path": "/w/other/whatever.md"}, "무관한 Read 는 면제 아님", c=over)
    want(False, "Bash", {"command": "cys todo-path"}, "저장 경로 산출", c=over)
    want(False, "Bash", {"command": "shasum -a 256 /w/pack/round/MASTER_TODO.md"},
         "master TODO checksum", c=over)
    want(False, "Bash", {"command": "stat /w/pack/round/MASTER_TODO.md"},
         "master TODO 최신성", c=over)
    want(False, "Bash", {"command": "cys read-screen --to master | shasum -a 256"},
         "파이프 입력 해시(증거)", c=over)
    want(True, "Bash", {"command": "cat /w/pack/round/SESSION_STATE.md notes.txt"},
         "무관한 상대 파일을 끼워 면제받지 못한다", c=over)
    want(False, "TodoWrite", {"todos": []}, "TodoWrite 는 상시 열려 있다", c=over)

    # ⑭ 역할 미확정(캐시·env 불일치) — 교집합 + CSO 사이클 예외
    b, r = decide_multi("CronCreate", {}, ["reviewer-codex", "cso"], ctx())
    if not b:
        fails.append("R1[미확정 교집합]: CSO 금지 도구가 reviewer 후보로 통과했다 (%s)" % r)
    b, r = decide_multi("Edit", {"file_path": "/w/repo/src/a.rs"}, ["cso", "reviewer-codex"], ctx())
    if not b:
        fails.append("R1[미확정 교집합]: reviewer 변형 금지가 사라졌다 (%s)" % r)
    b, r = decide_multi("Write", {"file_path": PACK + "/round/SESSION_STATE.md", "content": "x"},
                        ["cso", "reviewer-codex"], ctx())
    if b:
        fails.append("R1[미확정 예외]: 사이클 필수 저장이 막혔다 — 봉인표 ② (%s)" % r)
    # ★0.15.0 T10: 정확 목록 뒤에도 교집합은 교집합이다 — 리뷰어 자리(판정 파일·자기 todo)는 CSO
    #   정책이 막으므로 후보가 갈리면 막히고, CSO 사이클 필수 저장(`CSO_*`)은 그대로 통과한다.
    for _p in (PACK + "/round/_reviews/x.json", PACK + "/round/REVIEWER_CODEX_TODO.md"):
        b, r = decide_multi("Write", {"file_path": _p, "content": "x"},
                            ["cso", "reviewer-codex"], ctx())
        if not b:
            fails.append("R1[T10 미확정 교집합]: CSO 가 막는 리뷰어 자리 %r 가 통과했다 (%s)" % (_p, r))
    b, r = decide_multi("Write", {"file_path": PACK + "/round/CSO_TODO.md", "content": "x"},
                        ["reviewer-codex", "cso"], ctx())
    if b:
        fails.append("R1[T10 미확정 예외]: 좁힌 리뷰어 목록이 CSO 필수 저장을 막았다 — 봉인표 ② (%s)" % r)
    # 리뷰어 단독이면 같은 문맥에서 자기 자리는 열린다(교집합 검체가 공허하지 않다는 대조).
    for _p in (PACK + "/round/_reviews/x.json", PACK + "/round/REVIEWER_CODEX_TODO.md"):
        b, r = decide("Write", {"file_path": _p, "content": "x"}, "reviewer-codex", ctx())
        if b:
            fails.append("R1[T10 대조]: 리뷰어 단독인데 자기 자리 %r 가 막혔다 (%s)" % (_p, r))

    # 19b FIX 1 V2 (gemini major 1 (4)): the overseer never reads an evicted (SF_DATALESS) file - the directive promises it
    _real_stat = os.stat

    class _Dataless:
        st_flags, st_mode, st_size = 0x40000000, 0o100644, 1
    os.stat = lambda p, *a, **k: _Dataless() if str(p).endswith("/dataless.md") else _real_stat(p, *a, **k)
    try:
        b, r = decide("Read", {"file_path": PACK + "/round/dataless.md"}, "overseer", ctx())
        b2, r2 = decide("Read", {"file_path": PACK + "/round/local.md"}, "overseer", ctx())
    finally:
        os.stat = _real_stat
    if not b:
        fails.append("19b V2[dataless]: the overseer may Read an evicted file (%s)" % r)
    if b2:
        fails.append("19b V2[dataless control]: a plain local Read is denied (%s)" % r2)

    # 19b TARGETED R2-M3 (codex r2 dataless-results.json): an evicted (SF_DATALESS) folder is never listed - Glob refuses a
    #   dataless search root, a dataless folder above it, or one its walk would enter, BEFORE any os.scandir of it; Grep gets the
    #   evicted check of Read (the path and every folder above it). The flag is MODELLED on stat/lstat over a private temp
    #   folder - no cloud tree is opened (owner's rules 2026-09-30 / 10-27).
    import shutil as _sh
    _tmp = os.path.realpath(tempfile.mkdtemp(prefix="capgate-dataless-"))
    _rs, _rl, _rsc = os.stat, os.lstat, os.scandir
    try:
        _ev, _deep, _pl, _ps = (os.path.join(_tmp, x) for x in ("evicted", "evicted/deep", "plain", "plain/sub"))
        for _d in (_deep, _ps):
            os.makedirs(_d)
        for _f in (os.path.join(_ev, "a.txt"), os.path.join(_deep, "b.txt"), os.path.join(_pl, "c.txt"),
                   os.path.join(_ps, "d.txt")):
            open(_f, "w").close()
        _flag, _seen = set(), []

        class _Fl(object):
            st_flags = 0x40000000

            def __init__(self, st):
                self._st = st

            def __getattr__(self, k):
                return getattr(self._st, k)

        def _wrap(fn):
            def get(p, *a, **k):
                v = fn(p, *a, **k)
                return _Fl(v) if not isinstance(p, int) and os.path.abspath(os.fspath(p)) in _flag else v
            return get

        def _scan(p):
            _seen.append(os.path.abspath(os.fspath(p)))
            return _rsc(p)

        def _ask(tool, ti, flagged):
            _flag.clear()
            _flag.update(flagged)
            del _seen[:]
            os.stat, os.lstat, os.scandir = _wrap(_rs), _wrap(_rl), _scan
            try:
                b_, r_ = decide(tool, ti, "overseer", ctx())
            finally:
                os.stat, os.lstat, os.scandir = _rs, _rl, _rsc
            return b_, r_, list(_seen), [x for x in _seen if x == _ev or x.startswith(_ev + os.sep)]

        for _lbl, _tool, _ti, _fl, _deny in (
                ("Glob of an evicted root", "Glob", {"path": _ev, "pattern": "*.txt"}, {_ev}, True),
                ("Glob under an evicted folder", "Glob", {"path": _deep, "pattern": "*.txt"}, {_ev}, True),
                ("Glob whose walk would enter an evicted folder", "Glob", {"path": _tmp, "pattern": "*/*.txt"}, {_ev}, True),
                ("Grep of an evicted file", "Grep", {"path": os.path.join(_ev, "a.txt"), "pattern": "x"},
                 {os.path.join(_ev, "a.txt")}, True),
                ("Grep of a file in an evicted folder", "Grep", {"path": os.path.join(_ev, "a.txt"), "pattern": "x"}, {_ev}, True),
                ("Grep of an evicted folder", "Grep", {"path": _ev, "pattern": "x"}, {_ev}, True),
                ("control: Glob of a local folder", "Glob", {"path": _pl, "pattern": "*.txt"}, {_ev}, False),
                ("control: Glob walking local folders", "Glob", {"path": _tmp, "pattern": "*/*.txt"}, set(), False),
                ("control: Grep of a local file", "Grep", {"path": os.path.join(_pl, "c.txt"), "pattern": "x"}, {_ev}, False)):
            _b, _r, _all, _inside = _ask(_tool, _ti, _fl)
            if _b != _deny:
                fails.append("19b R2-M3[%s]: expected %s, got %s (%s)" % (_lbl, "deny" if _deny else "allow", _b, _r))
            if _deny and _inside:
                fails.append("19b R2-M3[%s]: the evicted folder was listed (%s)" % (_lbl, _inside))
        _b, _r, _all, _inside = _ask("Glob", {"path": _tmp, "pattern": "*/*.txt"}, {_ev})
        if _tmp not in _all:
            fails.append("19b R2-M3[walk cell is vacuous]: the local root was never listed (%s)" % _all)
    finally:
        os.stat, os.lstat, os.scandir = _rs, _rl, _rsc
        _sh.rmtree(_tmp, ignore_errors=True)

    # ⑮ reviewer 완화의 경계(claude minor · codex major)
    for cmd in ("go env -w GOPROXY=off", "go env -u GOFLAGS", "git worktree add /w/x",
                "git submodule update --init", "cargo fmt"):
        b, _r = decide("Bash", {"command": cmd}, "reviewer-codex")
        if not b:
            fails.append("R1[reviewer 변형]: `%s` 가 통과했다" % cmd)
    for cmd in ("cargo fmt --check", "cargo --config build.jobs=2 test",
                "go -C /w/repo test ./...", "go env GOPATH"):
        b, r = decide("Bash", {"command": cmd}, "reviewer-codex")
        if b:
            fails.append("R1[reviewer 오탐]: 정당한 검증 `%s` 가 막혔다 (%s)" % (cmd, r))

    # ⑰ codex(gpt-6-astra) 적대 검체 — **셸이 실행하는 것과 판정기가 보는 것의 차이**.
    #   초안은 codex 가 냈고(위임 · impl/codex/P2-WP3A-capgate-r1-tests.md) 워커가 전 행을 검토해
    #   기대값을 확인한 뒤 채택했다. 이 12건은 채택 시점에 **실제로 뚫렸던** 것들이다.
    codex_cases = [
        # 줄 이어붙이기(`\`+개행)는 셸이 둘 다 지운다 — 조각으로 보면 금지 플래그가 사라진다.
        ("deny", "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --f\\\nix"},
         "줄 이어붙이기 뒤 --fix"),
        ("deny", "Bash", {"command": "cys send --queued --to master --clear-\\\nfirst x"},
         "줄 이어붙이기 뒤 --clear-first"),
        ("allow", "Bash", {"command": "cys queue cl\\\near 77"},
         "줄 이어붙이기 뒤 queue clear 는 정상 청소"),
        # 중괄호 확장은 한 토큰이 여러 인자로 늘어난다.
        ("deny", "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --{fix,seed-trust}"},
         "중괄호 확장"),
        # 변수 확장은 값을 모르면 효과를 모른다(`${IFS}` 는 단어를 쪼갠다).
        ("deny", "Bash", {"command": "cys send --queued --to master ${IFS}--surface${IFS}7 x"},
         "${IFS} 단어 분리로 만든 --surface"),
        ("deny", "Bash", {"command": "cys status > /w/hm/.cys/state/${IFS}mission.json"},
         "${IFS} 로 보호 파일명 검사 우회"),
        ("deny", "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py $'--f\\x69x'"},
         "ANSI-C 인용으로 감춘 --fix"),
        # 영폭 문자는 지우지 않고 거부한다(지우면 다른 명령을 판정하게 된다).
        ("deny", "Bash", {"command": "cys send --to mast\u200ber x"}, "영폭 문자 수신자"),
        ("deny", "Bash", {"command": "python3 /w/pa\u200bck/bin/javis_orchestra.py check"},
         "영폭 문자 팩 경로"),
        ("deny", "Bash", {"command": "cys status > /w/t\u200bmp/a"}, "영폭 문자 tmp 동형"),
        # `--` 뒤는 본문이다(옵션으로 읽으면 오탐과 우회가 함께 생긴다).
        ("deny", "Bash", {"command": "cys send -- '--to=master'"}, "옵션 종료 뒤 본문을 수신자로 오인"),
        ("allow", "Bash", {"command": "cys send --queued --to master -- '--to=worker'"},
         "옵션 종료 뒤 본문은 수신자가 아니다"),
        ("allow", "Bash", {"command": "cys send --queued --to master -- '--clear-first'"},
         "옵션 종료 뒤 본문의 금지 철자"),
        # 리다이렉트 연산자 종류·경로 정규화.
        ("deny", "Bash", {"command": "cys status 2>&1 > /w/repo/a"},
         "앞선 fd 복제가 뒤의 파일 쓰기를 면제하지 않는다"),
        ("allow", "Bash", {"command": "cys status 1>&2"}, "정상 fd 복제"),
        ("deny", "Bash", {"command": "cys status &> /w/repo/a"}, "&> 동시 출력"),
        ("deny", "Bash", {"command": "cys status >| /w/repo/a"}, "noclobber 우회 연산자"),
        ("deny", "Bash", {"command": "cys status 3<> /w/repo/a"}, "읽기쓰기 open"),
        ("deny", "Bash", {"command": "cys status > /w/tmp/../repo/a"}, "tmp 접두 뒤 .. 탈출"),
        ("deny", "Bash", {"command": "cys status >> /w/pack/round/SESSION_STATE.audit"},
         "상태 파일 접두 이름에 셸 append"),
        # 경로 별칭·형제 디렉터리·설치 팩 경계.
        ("deny", "Bash", {"command": "python3 /w/pack/bin/../../tmp/javis_orchestra.py check"},
         "정규화 뒤 설치 팩 밖"),
        ("deny", "Write", {"file_path": "/w/pack/round-shadow/CSO_TODO.md", "content": "x"},
         "round 의 형제 디렉터리"),
        ("deny", "Write", {"file_path": "/w/hm/.cys/state/cso/../MiSsIoN.json", "content": "{}"},
         "점 경로 + 대소문자 별칭으로 mission 보호 이탈"),
        ("deny", "Write", {"file_path": "/w/hm/.cys/state/FoRmAtIoN/seat.json", "content": "{}"},
         "formation 대소문자 별칭"),
        ("deny", "Write", {"file_path": "/w/tmp/CYS-CAPGATE-role-seat-cache", "content": "0 master"},
         "대문자 역할 캐시 파일명"),
        ("allow", "Write", {"file_path": "/w/hm/.cys/state/cso/../cso/audit.md", "content": "x"},
         "정규화 뒤 자기 작업 영역"),
        # cys 인자 계약.
        ("deny", "Bash", {"command": "cys approval sign --prefix 'cys kill 77' --ttl 30"},
         "승인 발급은 master 발신만"),
        ("deny", "Bash", {"command": "cys schedule add --role master --every 1m"},
         "schedule 은 list 만"),
        ("deny", "Bash", {"command": "cys status | cys close-surface 77"},
         "승인 대상은 복합 실행 금지"),
        ("deny", "Bash", {"command": "cys send --to 'master ' x"}, "후행 공백 주소"),
        ("deny", "Bash", {"command": "cys send --to 'master\nworker' x"}, "인용 안 개행 주소"),
        ("allow", "Bash",
         {"command": "cys send --queued --to master '상태\n# 본문\ncys kill 77'"},
         "인용 안 개행·주석은 본문이다(경계가 아니다)"),
        # python 옵션.
        ("deny", "Bash", {"command": "python3 -IBcpass /w/pack/bin/javis_orchestra.py check"},
         "허용 옵션을 앞세운 결합 -c"),
        ("deny", "Bash", {"command": "python3 -W ignore /w/pack/bin/javis_orchestra.py check"},
         "값을 먹는 -W"),
        ("allow", "Bash", {"command": "python3 -I -B /w/pack/bin/javis_orchestra.py channel-health"},
         "정확 토큰 옵션 + 관측 하위 명령"),
        ("deny", "Bash", {"command": "python3 - /w/pack/bin/javis_cycle_autopilot.py tick"},
         "stdin 스크립트 실행"),
        ("deny", "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --allow-irr"},
         "불가역 허용 플래그의 접두 축약"),
        ("deny", "Bash", {"command": "python3 /w/pack/bin/javis_state_snapshot.py verify --pr"},
         "관측 하위 명령 뒤의 prune 접두 축약"),
    ]
    for exp, tool, ti, label in codex_cases:
        want(exp == "deny", tool, ti, "codex: " + label)
    # reviewer 경로도 같은 규칙이다 — 영폭 문자를 **지우던** 종전 코드는 `r<U+200B>m -rf` 를
    # `rm` 으로 되살려 잡았지만, 지우기를 그만두면서 검사 없이는 그 토큰이 그냥 미지 명령이 된다.
    b, _r = decide("Bash", {"command": "r\u200bm -rf /w/x"}, "reviewer-codex")
    if not b:
        fails.append("R1[reviewer 영폭]: 영폭 문자로 감춘 write-shell 이 통과했다")

    # ⑯ 카운터: 손상·저장 실패는 **계수 불능**(None)이고 0 도 초과도 아니다
    if bump_tool_calls("k", os.path.join("/w", "no-such-root", "x\0bad")) is not None:
        fails.append("R1[카운터]: 저장 실패가 숫자를 돌려줬다")
    if bump_tool_calls(None, "/tmp") is not None:
        fails.append("R1[카운터]: 키 결측이 숫자를 돌려줬다")
    return fails


def self_test_r2(fails):
    """★R2(리뷰 반영 2차) 반례 배터리 — 리뷰어 둘이 **실증**한 우회·오탐을 하나씩 고정한다."""
    PACK, HOME, STATE = "/w/pack", "/w/hm", "/w/hm/.cys/state"
    FILES = {
        PACK + "/round/CSO_TODO.md": "x" * 60000,
        PACK + "/round/SESSION_STATE.md": "s",
        PACK + "/round/MASTER_TODO.md": "m",
    }

    def reader(p):
        return FILES.get(_norm(p))

    def ctx(tool_calls=None, approver=lambda c: False):
        return Ctx(pack=PACK, state=STATE, home=HOME, tool_calls=tool_calls,
                   approver=approver, reader=reader, tempdir="/w/tmp")

    def want(deny, tool, ti, label, c=None, role="cso"):
        b, r = decide(tool, ti, role, c if c is not None else ctx())
        if b != deny:
            fails.append("R2[%s]: 기대 %s 인데 %s (%s)"
                         % (label, "deny" if deny else "allow", "deny" if b else "allow", r))

    def rv(deny, cmd, label, role="reviewer-codex"):
        b, r = decide("Bash", {"command": cmd}, role)
        if b != deny:
            fails.append("R2[%s]: `%s` 기대 %s 인데 %s (%s)"
                         % (label, cmd, "deny" if deny else "allow", "deny" if b else "allow", r))

    # ① 중괄호 **범위** 확장(codex blocking — 종전 검사는 쉼표만 봤다)
    want(True, "Bash", {"command": "cys cycle-agent --{s..s}urface 7"}, "중괄호 범위 --surface")
    want(True, "Bash", {"command": 'python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/'
                                   'javis_preflight.py" --{f..f}ix'}, "중괄호 범위 --fix")
    want(False, "Bash", {"command": "cys send --queued --to master 'a{b..c}d 는 본문이다'"},
         "인용 안 중괄호는 확장이 아니다")

    # ② 글롭(codex blocking — `deliver[y]-base.jsonl` 이 실존 원장으로 확장됐다)
    want(True, "Bash", {"command": "cat /dev/null > /w/hm/.cys/state/deliver[y]-base.jsonl"},
         "글롭 `[` 로 원장 절단")
    want(True, "Bash", {"command": "cat /dev/null > /w/hm/.cys/state/deliver?-base.jsonl"},
         "글롭 `?`")
    want(True, "Bash", {"command": "cat /dev/null > /w/hm/.cys/state/*.jsonl"}, "글롭 `*`")
    want(False, "Bash", {"command": "rg --glob='*.json' pat /w/hm/.cys/state"},
         "인용된 글롭은 도구 자신의 문법이다")
    want(False, "Bash", {"command": "grep -rn pat ."}, "글롭 문자가 없는 재귀 검색")
    # ★글롭 검사만이 막는 자리(다른 검사가 대신 막으면 음성 대조가 공허해진다)
    want(True, "Bash", {"command": "cat /w/pack/round/*.md"}, "허용 명령·허용 경로의 글롭 인자")
    want(True, "Bash", {"command": "cys status > /w/tmp/o*.log"}, "허용 뿌리 안의 글롭 대상")

    # ③ 리터럴 `$`·`~`(codex blocking — 판정기만 확장해 동명 사본을 판정 도구로 오인했다)
    want(True, "Bash", {"command": "python3 '$CYS_PACK_DIR/bin/javis_preflight.py' --self-test"},
         "작은따옴표 안 리터럴 `$` 경로")
    want(True, "Bash", {"command": "python3 '~/.cys/pack/bin/javis_orchestra.py' check"},
         "작은따옴표 안 리터럴 `~` 경로")
    want(True, "Bash", {"command": "python3 \\~/.cys/pack/bin/javis_orchestra.py check"},
         "백슬래시 이스케이프된 `~`")
    want(False, "Bash",
         {"command": "cys send --queued --to master '설정에서 $HOME 을 확인했다'"},
         "리터럴 `$` 는 **본문**이다(오탐 금지)")
    want(False, "Bash", {"command": "grep -n '^ctx$' /w/log"}, "정규식 안의 `$`")

    # ④ 변수 이름 경계 · 인용 밖 확장(codex blocking)
    want(True, "Bash", {"command": 'python3 "$CYS_PACK_DIR_SUFFIX/../pack/bin/'
                                   'javis_orchestra.py" check'}, "변수 이름 접두 치환")
    want(True, "Bash", {"command": "python3 $CYS_PACK_DIR/bin/javis_orchestra.py check"},
         "인용 밖 확장(단어 분리)")
    want(False, "Bash", {"command": 'python3 "$CYS_PACK_DIR/bin/javis_orchestra.py" check'},
         "큰따옴표 안 확장은 한 인자다")
    # ★큰따옴표 안이라 확장 하자드는 통과하고 **토큰 해소**만이 막는 자리(R1 ${IFS} 의 인용판)
    want(True, "Bash", {"command": 'cys status > "/w/hm/.cys/state/${IFS}mission.json"'},
         "인용 안 미지 변수는 값 미상")
    want(True, "Bash", {"command": 'cys send --queued --to master "${IFS}--surface 7"'},
         "인용 안 미지 변수 본문")

    # ⑤ `cys` 전역 옵션·대상 소켓(codex blocking — 동사 오인 · 대상 데몬 교체)
    want(True, "Bash", {"command": "cys --socket status kill 7"}, "전역 옵션이 동사를 가린다")
    want(True, "Bash", {"command": "cys queue --socket list deliver 7"},
         "하위 명령 앞 옵션이 하위 명령을 가린다")
    want(True, "Bash", {"command": "cys cycle-agent --socket /w/tmp/o.sock --role master"},
         "대상 데몬 교체")
    want(False, "Bash", {"command": "cys queue list"}, "정상 하위 명령")
    # ★`--socket` 이 아닌 옵션이라 대상 옵션 규칙이 아니라 **자리 규칙**만이 막는다
    want(True, "Bash", {"command": "cys queue --json list"}, "하위 명령 앞 임의 옵션")

    # ⑥ `stat` 포맷 옵션(codex blocking — macOS 정상 검증이 예산 소진 뒤 막혔다)
    over = ctx(tool_calls=BUDGET_DENY)
    want(False, "Bash", {"command": "stat -f %z /w/pack/round/MASTER_TODO.md"},
         "BSD stat -f 는 포맷 값이다", c=over)
    want(False, "Bash", {"command": "stat -f %m /w/pack/round/MASTER_TODO.md"},
         "BSD stat -f %m", c=over)
    want(False, "Bash", {"command": "stat -c %s /w/pack/round/MASTER_TODO.md"},
         "GNU stat -c", c=over)
    want(False, "Bash", {"command": "stat --format=%s /w/pack/round/MASTER_TODO.md"},
         "GNU --format=", c=over)
    want(True, "Bash", {"command": "stat -f %z /w/other/x"}, "무관한 파일은 면제 아님", c=over)

    # ⑦ 팩 도구의 **값 옵션**(codex major — 정상 진단이 하위 명령 오인으로 거부됐다)
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --skip C12.daemon"},
         "--skip 의 값은 하위 명령이 아니다")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --skip=C12.daemon"},
         "--skip= 형태")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --skip --fix"},
         "값 자리에 숨긴 변이 플래그")
    want(False, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --sk C12.daemon"},
         "argparse 접두 축약 값 옵션(`--sk` = `--skip`)")
    want(True, "Bash", {"command": "python3 /w/pack/bin/javis_preflight.py --sk --fi"},
         "축약 값 옵션 뒤에 숨긴 축약 변이 플래그")

    # ⑧ `<state>` 는 **허용 목록**이다(claude major — 레인 접미·후발 디렉터리를 놓쳤다)
    for rel, label in ((("report_gate-dept-1/x.json"), "레인 접미 report_gate"),
                       ("report_gate/x.json", "report_gate"),
                       ("learn/x.json", "learn"),
                       ("preflight-c03-fingerprint.json", "집행 지문"),
                       ("chrome-automation/x.json", "chrome-automation"),
                       ("selfdiag-0.14.30/x.json", "selfdiag")):
        want(True, "Write", {"file_path": STATE + "/" + rel, "content": "{}"},
             "state 허용목록: " + label)
    want(False, "Write", {"file_path": STATE + "/cso/notes.md", "content": "x"},
         "state 자기 작업 트리")
    want(False, "Write", {"file_path": STATE + "/CSO_SCRATCH.md", "content": "x"},
         "state 바로 아래 자기 소유 상태 파일")
    want(True, "Bash", {"command": "cat /w/x > /w/hm/.cys/state/learn/a.json"},
         "state 허용목록: 셸 리다이렉트도 같은 판정")

    # ⑨ 변이 서브동사는 예산 **면제**가 아니다(claude minor)
    want(False, "Bash", {"command": "cys queue clear 12"}, "queue clear 는 예산 안에서 허용")
    want(True, "Bash", {"command": "cys queue clear 12"}, "queue clear 는 예산 면제가 아니다",
         c=over)
    want(False, "Bash", {"command": "cys feed push --title t --body b"},
         "feed push 는 교착 출구라 면제다(§1-2 ⑤)", c=over)

    # ⑩ 승인의 **세그먼트 범위**와 복합 실행 금지(음성 대조가 실제로 잡도록 짝을 만든다)
    want(False, "Bash", {"command": "cys close-surface 17 > /w/tmp/o.log"},
         "승인 대상은 리다이렉트를 뺀 **그 세그먼트**다",
         c=ctx(approver=lambda c: c == "cys close-surface 17"))
    want(True, "Bash", {"command": "cys kill 12 ; cys kill 13"},
         "전부 승인돼도 복합 실행은 금지다", c=ctx(approver=lambda c: True))

    # ⑩-1 CR·cargo --config 실행기 주입(codex 실측 — 실제로 사본·스크립트가 돌았다)
    _cr = "python3 \"/w/pack/bin/javis_pre\\" + "\r" + "flight.py\" --self-test"
    want(True, "Bash", {"command": _cr}, "CR 이어붙이기로 설치 팩 도구 위장")
    want(True, "Bash", {"command": "cys status\rcys kill 1"}, "인용 밖 생 CR")
    want(False, "Bash", {"command": 'cys send --queued --to master "1줄\n2줄"'},
         "LF 본문은 그대로 통과")
    for _c, _exp in (("cargo --config target.x.runner=['/tmp/r.sh'] test --offline", True),
                     ("cargo --config build.jobs=2 test", False),
                     ("cargo --config net.offline=true test", False),
                     ("cargo --config build.rustc-wrapper='/tmp/w' test", True)):
        _b, _r = decide("Bash", {"command": _c}, "reviewer-codex")
        if _b != _exp:
            fails.append("R2[cargo --config]: `%s` 기대 %s 인데 %s (%s)"
                         % (_c, "deny" if _exp else "allow", "deny" if _b else "allow", _r))
    _b, _r = decide("Bash", {"command": "r\rm -rf /w/x"}, "reviewer-codex")
    if not _b:
        fails.append("R2[reviewer CR]: CR 로 감춘 write-shell 이 통과했다")

    # ⑩-2 선행 환경 할당은 도구가 보는 문맥을 바꾼다(워커 자체 발견 · 값에 `/` 가 없으면 새어 나갔다)
    #   ★사유까지 잰다: 다른 검사(경로 지정 실행·목록 밖 명령)도 이 명령을 막지만 **사유가
    #     사실과 달랐다**. 판정문이 사실과 같아야 다음 독자가 경계를 바르게 읽는다(§8).
    for _c in ("CYS_ROLE=master cys status",
               "CYS_PACK_DIR=/w/tmp python3 /w/pack/bin/javis_orchestra.py check"):
        _b, _r = decide("Bash", {"command": _c}, "cso", ctx())
        if not _b or "선행 환경 할당" not in _r:
            fails.append("R2[선행 env 할당]: `%s` → %s (%s)"
                         % (_c, "allow" if not _b else "deny", _r[:80]))
    want(False, "Bash", {"command": "cys send --queued --to master 'a=b 는 본문이다'"},
         "인용 안 `=` 는 본문이다")

    # ⑪ `_norm` 은 심링크를 따라간다(문서·코드가 갈리던 자리 · 음성 대조의 짝)
    _d = None
    try:
        _d = tempfile.mkdtemp(prefix="capgate-rp-")
        _t = os.path.join(_d, "real")
        os.mkdir(_t)
        _l = os.path.join(_d, "link")
        os.symlink(_t, _l)
        if _norm(os.path.join(_l, "f.json")) != _norm(os.path.join(_t, "f.json")):
            fails.append("R2[realpath]: `_norm` 이 심링크를 따라가지 않는다 — 허용 뿌리 안의 "
                         "링크가 밖을 가리키면 경계가 이름뿐이다")
    except (OSError, NotImplementedError, AttributeError):
        pass                              # 심링크 미지원(Windows 비관리자) — 이 축은 재지 못한다
    finally:
        if _d:
            for _n in ("link", "real"):
                try:
                    (os.unlink if _n == "link" else os.rmdir)(os.path.join(_d, _n))
                except OSError:
                    pass
            try:
                os.rmdir(_d)
            except OSError:
                pass

    # ⑫ 카운터: 손상·심링크는 **계수 불능**이고 보호 파일을 건드리지 않는다(codex blocking)
    _c = None
    try:
        _c = tempfile.mkdtemp(prefix="capgate-cnt-")
        os.mkdir(os.path.join(_c, "capgate"))
        _k = session_key("s-corrupt")
        _p = os.path.join(_c, "capgate", _k + ".calls")
        with open(_p, "wb") as f:
            f.write(b"X" * 1999)
        if bump_tool_calls(_k, _c) is not None:
            fails.append("R2[카운터]: 손상 파일 길이를 유효 호출 수로 읽었다(경고 없는 즉시 deny)")
        if not os.path.exists(_p + ".corrupt"):
            fails.append("R2[카운터]: 손상 파일을 격리하지 않았다(증거 소실)")
        _v = os.path.join(_c, "victim.rs")
        with open(_v, "w", encoding="utf-8") as f:
            f.write("fn main(){}")
        _k2 = session_key("s-link")
        try:
            os.symlink(_v, os.path.join(_c, "capgate", _k2 + ".calls"))
            if bump_tool_calls(_k2, _c) is not None:
                fails.append("R2[카운터]: 심링크 카운터를 숫자로 읽었다")
            with open(_v, "rb") as f:
                if f.read() != b"fn main(){}":
                    fails.append("R2[카운터]: 심링크를 따라가 **보호 파일에 썼다**")
        except (OSError, NotImplementedError, AttributeError):
            pass
    except OSError:
        pass
    finally:
        if _c:
            try:
                for _n in os.listdir(os.path.join(_c, "capgate")):
                    os.unlink(os.path.join(_c, "capgate", _n))
                os.rmdir(os.path.join(_c, "capgate"))
                for _n in os.listdir(_c):
                    os.unlink(os.path.join(_c, _n))
                os.rmdir(_c)
            except OSError:
                pass

    # ⑬ reviewer: 조회 하위 모드는 열고, 파일 출력·임의 실행·소스 재작성은 막는다
    for cmd in ("git worktree list", "git worktree list --porcelain", "git submodule status",
                "git submodule status --recursive", "git stash list", "git stash show --stat",
                "git notes list", "git notes show HEAD", "git sparse-checkout list",
                "git config --get user.name", "git config --list", "git config get core.editor",
                "git config list", "git branch", "git branch --list", "git branch --list main",
                "git branch --contains HEAD", "git tag", "git tag -l", "git tag --list v",
                "go build -o /dev/null ./..."):
        rv(False, cmd, "reviewer 조회 오탐")
    for cmd in ("cargo clippy --fix", "cargo clippy --fix --allow-dirty --allow-staged",
                "git config --file --get section.key value", "git config user.name x",
                "git config --unset user.name", "git stash list --output=/w/repo/a",
                "git diff --output=/w/repo/a.patch", "git branch --unset-upstream",
                "git branch --edit-description", "git branch main", "git tag v1",
                "git worktree add /w/x", "git submodule update --init", "git stash push",
                "go build -o /dev/null -mod=mod .",
                "go build -o /dev/null -toolexec=/tmp/rewrite .",
                "go build -o /dev/null -toolexec /tmp/rewrite ."):
        rv(True, cmd, "reviewer 변형 우회")
    _cwd0 = os.getcwd()
    try:
        os.chdir(os.path.abspath(os.sep))
        # unix 에서 `NUL` 은 일반 파일이다 — 공용 NULL_SINKS 를 빌려 쓰면 저장소에 바이너리를 쓴다.
        rv(os.name != "nt", "go build -o NUL .", "플랫폼별 산출물 폐기 장치")
    finally:
        try:
            os.chdir(_cwd0)
        except OSError:
            pass

    # ⑭ ★독립 재유도(triage 2026-09-08) — "판정기가 보는 명령 ≠ bash 가 실행하는 명령"의 잔여
    #    다섯 갈래(T1·T2·T3·T4·T5)와 플랫폼 폐기 이름(T9). 전부 bash 실측으로 확정된 표기다.
    # T1/T7: `--config` 는 분리·결합 표기가 **같은 검증**을 받는다 + 키 경계
    rv(True, "cargo --config=target.aarch64-apple-darwin.runner=['/tmp/r.sh'] test --offline",
       "결합 표기 실행기 주입")
    rv(False, "cargo --config=build.jobs=2 test", "결합 표기의 아는 키")
    rv(True, "cargo --config build.jobsX=2 test", "아는 키의 접두를 빌린 모르는 키")
    rv(True, "cargo --config=build.rustc-wrapper='/tmp/w' test", "결합 표기 래퍼 주입")
    # T2: 중첩 중괄호(안쪽 쌍이 바깥 쌍을 지우던 갈래)
    want(True, "Bash", {"command": "cys send --queued --to master --{clear-first,x{y}}"},
         "중첩 중괄호가 감춘 --clear-first")
    want(True, "Bash", {"command": "tail -{f,x{y}} /w/pack/round/SESSION_STATE.md"},
         "중첩 중괄호가 감춘 tail -f")
    want(False, "Bash", {"command": "cys send --queued --to master '{a,b} 는 본문이다'"},
         "인용 안 중괄호는 여전히 본문이다(오탐 금지)")
    # ⑯ ★패키지 도구 하위 명령 축(0.14.31 성찰 G13) — 이 저장소의 실제 툴체인으로 잰다.
    for _c, _exp, _lab in (
            ("bun add left-pad", True, "bun add = lockfile 변형"),
            ("bun install", True, "bun install"),
            ("bun", True, "bun 단독"),
            ("bunx --yes cowsay hi", True, "bunx --yes = 내려받아 실행"),
            ("bun x --yes cowsay hi", True, "bun x --yes"),
            ("npx --yes cowsay hi", True, "npx --yes"),
            ("npx -y cowsay hi", True, "npx -y"),
            ("npx --package=cowsay cowsay hi", True, "npx --package="),
            ("npx -p cowsay cowsay hi", True, "npx -p"),
            ("uv pip install requests", True, "uv pip install"),
            ("uv run pytest", True, "uv run 은 .venv·lock 동기화"),
            ("uv sync", True, "uv sync"),
            ("uvx ruff check .", True, "uvx 는 항상 내려받는다"),
            ("pipx run cowsay hi", True, "pipx run"),
            ("pipx install cowsay", True, "pipx install"),
            ("pnpm add left-pad", True, "pnpm add"),
            ("pnpm dlx cowsay hi", True, "pnpm dlx"),
            ("yarn", True, "yarn 단독 = install"),
            ("yarn add left-pad", True, "yarn add"),
            ("yarn dlx cowsay hi", True, "yarn dlx"),
            ("npm install", True, "npm install(종전 배터리와 같은 방향)"),
            ("npm i left-pad", True, "npm i"),
            ("npm ci", True, "npm ci"),
            ("npm audit fix", True, "npm audit fix"),
            ("npm exec -- cowsay hi", True, "npm exec"),
            ("npm version patch", True, "npm version 은 package.json 을 고친다"),
            ("npm run typecheck", False, "npm run typecheck(정당한 검증)"),
            ("npm test", False, "npm test"),
            ("npm --prefix ui run typecheck", False, "값 옵션 뒤의 run"),
            ("npm ls", False, "npm ls"),
            ("bun test", False, "bun test"),
            ("bun run typecheck", False, "bun run"),
            ("bunx tsc -p tsconfig.check.json", False, "bunx tsc -p = tsc 의 -p 이지 npx --package 가 아니다"),
            ("npx tsc --noEmit -p tsconfig.json", False, "npx tsc -p 도 같다"),
            ("bun x tsc -p tsconfig.check.json", False, "bun x tsc -p"),
            ("uv pip list", False, "uv pip list"),
            ("uv tree", False, "uv tree"),
            ("pipx list", False, "pipx list"),
            ("pnpm run test", False, "pnpm run"),
            ("pnpm test", False, "pnpm test"),
            ("yarn test", False, "yarn test"),
            ("yarn run lint", False, "yarn run"),
            ("npm run build && bun add x", True, "복합: 뒤 세그먼트의 설치"),
    ):
        rv(_exp, _c, "G13 " + _lab)
    # T3: reviewer write-shell deny 에도 중괄호 술어를 태운다(거부 방향 전용)
    rv(True, "rm{,x} /w/repo/build", "중괄호로 감춘 rm")
    rv(True, "git{,x} commit -m x", "중괄호로 감춘 git commit")
    rv(True, "c{p,q} /w/a /w/b", "중괄호로 감춘 cp")
    # T4: 인용된 틸드 = 리터럴 상대 경로(정상 설치 형상에서 잰다 — 뿌리가 달라 우연히 거부되면
    #     그 검체는 공허하다 · codex 지적)
    _hpack = HOME + "/.cys/pack"

    def ctx_home_pack():
        return Ctx(pack=_hpack, state=STATE, home=HOME, reader=reader, tempdir="/w/tmp")

    for _q, _lab in (('"', "큰따옴표"), ("'", "작은따옴표")):
        want(True, "Bash",
             {"command": "python3 %s~/.cys/pack/bin/javis_preflight.py%s --self-test"
                         % (_q, _q)},
             "%s 안 틸드는 확장되지 않는다" % _lab, c=ctx_home_pack())
    want(True, "Bash",
         {"command": "python3 ''~/.cys/pack/bin/javis_preflight.py --self-test"},
         "빈 인용 접합 뒤의 틸드는 단어 시작이 아니다", c=ctx_home_pack())
    want(False, "Bash",
         {"command": "python3 ~/.cys/pack/bin/javis_preflight.py --self-test"},
         "인용 없는 `~/…` 는 확장된다(오탐 금지)", c=ctx_home_pack())
    want(False, "Bash",
         {"command": "cys send --queued --to master \"$HOME ~ 아래를 확인했다\""},
         "확장과 리터럴이 한 인자에 섞여도 본문은 본문이다(오탐 금지)")
    # T5: 인용된 리다이렉트 문자는 연산자가 아니라 인자다(다음 옵션을 삼키지 않는다).
    #     ★cwd 를 **허용 스크래치로 고정**해서 잰다 — 상대 경로 판정이 실행 위치에 따라 갈리면
    #       그 검체는 우연히 통과한다(삼켜진 `--clear-first` 가 '허용 밖 대상' 으로 대신 거부되면
    #       음성 대조가 공허해진다 · codex 가 지적한 픽스처 오염과 같은 층).
    _t5 = None
    _cwd1 = os.getcwd()
    try:
        _t5 = tempfile.mkdtemp(prefix="capgate-r2t5-")
        os.chdir(_t5)

        def ctx_scratch():
            return Ctx(pack=PACK, state=STATE, home=HOME, reader=reader, tempdir=_t5)

        want(True, "Bash", {"command": "cys send --queued --to master '>' --clear-first"},
             "인용된 `>` 가 삼킨 --clear-first", c=ctx_scratch())
        want(True, "Bash", {"command": 'cys send --queued --to master ">" --clear-first'},
             "큰따옴표 판도 같다", c=ctx_scratch())
        want(True, "Bash", {"command": "cys send --queued --to master \\> --clear-first"},
             "이스케이프 판도 같다", c=ctx_scratch())
        # ★G4 ⓑ(0.14.31 성찰 · 허용 방향): cwd 가 허용 뿌리(스크래치)일 때 종전 판정기는
        #   `<cwd>/$HOME/…` 를 봤고 그것이 허용 뿌리 안이라 **전부 ALLOW** 였다 — bash 가 실제로
        #   여는 파일은 훅 등록 파일·배달 원장·게이트 자신·authorized_keys 다. 4종 전부 deny.
        want(True, "Bash", {"command": 'cys status > "$HOME/.claude/settings.json"'},
             "G4 ⓑ 훅 등록 파일(게이트 자기 해제)", c=ctx_scratch())
        want(True, "Bash", {"command": 'cys status > "$HOME/.cys/state/delivery-ledger.jsonl"'},
             "G4 ⓑ 배달 원장", c=ctx_scratch())
        want(True, "Bash", {"command": 'cys status > "$CYS_PACK_DIR/hooks/role-capability-gate.sh"'},
             "G4 ⓑ 게이트 자신", c=ctx_scratch())
        want(True, "Bash", {"command": 'cys status > "$HOME/.ssh/authorized_keys"'},
             "G4 ⓑ authorized_keys", c=ctx_scratch())
        # 양성 대조: 같은 cwd 에서 스크래치 상대 경로는 여전히 허용(해소가 오탐을 만들지 않는다).
        want(False, "Bash", {"command": "cys status > ./probe.log"},
             "G4 양성 대조: 스크래치 상대 경로", c=ctx_scratch())
    except OSError:
        pass
    finally:
        try:
            os.chdir(_cwd1)
        except OSError:
            pass
        if _t5:
            try:
                os.rmdir(_t5)
            except OSError:
                pass
    # T9: 이 플랫폼의 폐기 장치가 아닌 예약 이름
    want(os.name != "nt", "Bash", {"command": "cys status > NUL"},
         "unix 의 `NUL` 은 폐기 장치가 아니라 일반 파일이다")
    # ★R2: `/dev/null` 은 **양 플랫폼 공통**이다(리다이렉트는 bash 가 연다 · Git Bash 매핑).
    #   R1 은 이 단언을 무조건 참으로 적어 두고 상수는 nt 에서 거짓으로 만들어, Windows 레인의
    #   내장 배터리가 통째로 실패하게 했다(리뷰어 2인 실증).
    want(False, "Bash", {"command": "cys status > /dev/null"}, "실제 폐기 장치는 통과")

    # ⑮ ★R2 수렴 — 폐기 장치 두 축을 **양 플랫폼 분기 모두** 잰다(리뷰어 2인: nt 분기에
    #    검체가 0 이었고, 그래서 R1 이 Windows 만 깨뜨린 채 초록으로 나갔다).
    _b_nt, _s_nt = _null_device_axes("nt")
    _b_ux, _s_ux = _null_device_axes("posix")
    if "/dev/null" not in _s_nt:
        fails.append("R2[T9-축/nt]: Git Bash 가 매핑하는 `> /dev/null` 이 nt 에서 리다이렉트 "
                     "면제를 잃었다 — 같은 관용구가 Windows 에서만 막힌다(plan §7 Windows 행)")
    if "NUL" not in _s_nt:
        fails.append("R2[T9-축/nt]: nt 의 Win32 예약 장치 `NUL` 이 셸 축에서 빠졌다")
    if {"NUL", "nul"} & set(_s_ux):
        fails.append("R2[T9-축/unix]: unix 에서 `NUL` 이 리다이렉트 면제를 받는다 — bash 는 "
                     "그것으로 cwd 에 일반 파일을 만든다(T9 본래 요구)")
    if _b_nt != ("NUL", "nul") or _b_ux != ("/dev/null",):
        fails.append("R2[T9-축]: 네이티브 도구 축이 셸 축과 합쳐졌다(`-o` 는 도구가 연다) — "
                     "%r/%r" % (_b_nt, _b_ux))
    if _foreign_null_names(_s_nt):
        fails.append("R2[T9-축/nt]: nt 에서 %r 를 이물 이름으로 본다 — Git Bash 가 여는 이름이고, "
                     "basename 비교와 모양이 달라 분기가 **영원히 거짓**이 된다"
                     % (_foreign_null_names(_s_nt),))
    if _foreign_null_names(_s_ux) != ("NUL", "nul"):
        fails.append("R2[T9-축/unix]: unix 의 이물 이름이 `NUL`/`nul` 이 아니다: %r"
                     % (_foreign_null_names(_s_ux),))
    # 모양 축: 경로형 철자는 **전체**, 맨이름형은 **basename** — 양변이 같은 모양이어야 한다.
    if _is_foreign_null("/w/repo/null", ("/dev/null",)):
        fails.append("R2[T9-모양]: 경로형 철자를 basename 으로 비교한다 — 평범한 파일 `null` 을 "
                     "폐기 장치로 오탐한다")
    if not _is_foreign_null("/dev/null", ("/dev/null",)):
        fails.append("R2[T9-모양]: 경로형 철자의 전체 비교가 깨졌다")
    if not (_is_foreign_null("NUL", ("NUL", "nul"))
            and _is_foreign_null("sub/NUL", ("NUL", "nul"))):
        fails.append("R2[T9-모양]: 맨이름형 이물(`NUL`)을 디렉터리 아래에서 놓친다")
    if any(_is_foreign_null(_d) for _d in SHELL_NULL_DEVICES):
        fails.append("R2[T9-모양]: 이물 판정이 **이 셸의 폐기 장치**를 이물로 본다")

    # T1/T7 R2(codex major): ANSI-C 인용은 shlex 가 모르는 표기다 — 옵션 검증을 통째로 비껴갔다
    rv(True, "cargo test $'--config=build.rustc-wrapper=\"/tmp/w\"'", "ANSI-C 인용 실행기 주입")
    rv(True, "cargo $'--config=build.rustc-wrapper=/tmp/w' test", "ANSI-C 인용 결합 옵션")
    rv(True, 'cargo test $"--config=build.rustc-wrapper=/tmp/w"', "로케일 번역 인용")
    rv(False, "cargo test --offline", "정상 검증 명령은 통과(오탐 금지)")
    # T1/T7 R2(claude minor): 실행기 주입은 **선행 환경 할당**으로도 온다(같은 통제·다른 표기)
    rv(True, "RUSTC_WRAPPER=/tmp/r.sh cargo test", "선행 할당 래퍼 주입")
    rv(True, "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER=/tmp/r.sh cargo test", "선행 할당 러너 주입")
    rv(True, "LD_PRELOAD=/tmp/x.so cargo test", "선행 할당 코드 주입")
    rv(False, "RUST_BACKTRACE=1 cargo test", "정상 환경 변수는 통과(오탐 금지)")
    rv(False, "CI=1 cargo test --offline", "정상 환경 변수는 통과(오탐 금지)")
    # T3 R2(claude minor): 글롭은 **명령 이름 자리**에서만 거부한다(인자 자리 오탐 금지)
    rv(True, "/bin/r? -rf /w/repo/build", "글롭으로 감춘 rm")
    rv(True, "/bin/r[m] -rf /w/repo/build", "문자 클래스로 감춘 rm")
    rv(True, "/usr/bin/env rm -rf /w/repo/build", "경로 지정 래퍼 뒤의 rm")
    rv(False, "rg pat /w/repo/src/*.rs", "인자 자리 글롭은 읽기다(오탐 금지)")
    rv(False, "ls -la /w/repo/*", "인자 자리 글롭은 읽기다(오탐 금지)")
    rv(False, "[ -f /w/repo/a ] && ls /w/repo", "셸 내장 test 는 글롭이 아니다(오탐 금지)")
    # T3 R2(claude minor): reviewer deny 는 **무엇이 걸렸는지** 말한다(진단 가능성)
    _db, _dr = decide("Bash", {"command": "ls dir/{a,b}"}, "reviewer-codex")
    if not _db or "중괄호" not in _dr:
        fails.append("R2[T3-진단]: 중괄호 deny 가 사유를 말하지 않는다(좌석이 표기를 고칠 수 "
                     "없다): %r" % _dr)

    # ⑮ 0.15.0 T10 — reviewer 셸 경로의 정확 목록(리다이렉트 대상)과 쓰기 명령 거부의 유지.
    _P = HOME + "/.cys/pack"
    _rc = Ctx(pack=_P, state=STATE, home=HOME, tempdir="/w/tmp",
              reader=lambda p: "", approver=lambda c: False)

    def rvc(deny, cmd, label, role="reviewer-codex", c=None):
        b, r = decide("Bash", {"command": cmd}, role, _rc if c is None else c)
        if b != deny:
            fails.append("R2[T10 %s]: `%s` 기대 %s 인데 %s (%s)"
                         % (label, cmd, "deny" if deny else "allow", "deny" if b else "allow", r))

    rvc(False, "echo '{}' > %s/round/_reviews/T-r1-codex.json" % _P, "판정 파일 리다이렉트")
    rvc(False, "cat /w/x >> %s/round/REVIEWER_CODEX_TODO.md" % _P, "자기 todo 덧붙이기")
    rvc(False, "printf x > %s/round/REVIEWER_CLAUDE_2_TODO.md" % _P, "대체 좌석 자기 todo",
        role="reviewer-claude-2")
    rvc(False, "echo x > /c/Users/x/.cys/pack/round/_reviews/v.json", "윈도우 철자 판정 파일",
        c=Ctx(pack="C:\\Users\\x\\.cys\\pack", state="C:/Users/x/.cys/state",
              home="C:/Users/x", tempdir="C:/Users/x/AppData/Local/Temp",
              reader=lambda p: "", approver=lambda c: False))
    rvc(True, "echo x > %s/bin/javis_orchestra.py" % _P, "제품 파일 리다이렉트")
    rvc(True, "echo x >> %s/round/WORKER_TODO.md" % _P, "남의 todo 리다이렉트")
    rvc(True, "echo x > %s/.cys/local/repairs/R-1/record.json" % HOME, "수리 장부 리다이렉트")
    rvc(True, "echo x > %s/.cys/pack-dept-dept-1/round/_reviews/v.json" % HOME, "다른 부서")
    # ★쓰기 명령은 허용 자리여도 거부다 — 고친 것은 리다이렉트 대상 목록이지 명령 목록이 아니다.
    #   `mkdir` 는 특히 그렇다(시험계획 H-12-N1-01: 폴더는 의뢰문 도구가 미리 만든다 — mkdir 을
    #   리뷰어에게 열어서 고치면 적색).
    rvc(True, "mkdir -p %s/round/_reviews" % _P, "판정 폴더 mkdir")
    rvc(True, "mkdir %s/round/_reviews/sub" % _P, "판정 폴더 아래 mkdir")
    rvc(True, "tee %s/round/_reviews/v.json" % _P, "tee 로 판정 파일")
    rvc(True, "cp /w/x %s/round/_reviews/v.json" % _P, "cp 로 판정 파일")
    rvc(True, "sed -i s/a/b/ %s/round/REVIEWER_CODEX_TODO.md" % _P, "sed -i 로 자기 todo")
    rvc(True, "go build -o %s/bin/app ./cmd" % _P, "산출물을 팩 bin/ 으로")
    rvc(False, "go build -o %s/round/_reviews/app ./cmd" % _P, "산출물 경로도 같은 목록")
    rvc(True, "sh -c 'echo x > %s/hooks/x.sh'" % _P, "중첩 셸 안의 제품 파일")
    rvc(False, "sh -c 'echo x > %s/round/_reviews/v.json'" % _P, "중첩 셸도 레인 문맥을 잃지 않는다")
    # 인용된 `~` 는 셸이 펴지 않는다 — cwd 아래 `./~/…` 다(판정기가 홈으로 펴면 허용이 새어 나간다).
    _hp = os.path.join(os.path.expanduser("~"), ".cys", "pack")
    _hc = Ctx(pack=_hp, state=STATE, home=HOME, tempdir="/w/tmp",
              reader=lambda p: "", approver=lambda c: False)
    rvc(False, "echo x > ~/.cys/pack/round/_reviews/v.json", "인용 없는 ~ 는 홈", c=_hc)
    rvc(True, "echo x > \"~/.cys/pack/round/_reviews/v.json\"", "인용된 ~ 는 cwd", c=_hc)
    rvc(True, "echo x > '~/.cys/pack/round/_reviews/v.json'", "작은따옴표 ~ 는 cwd", c=_hc)

    # ★실제 파일시스템 — 허용 자리 하나가 제품 폴더를 여는 통로가 되지 않는다(뿌리는 `round` 까지만
    #   realpath 하고 `_reviews`·todo 이름은 글자로 붙인다). 임시 폴더 허용에 가려지지 않도록 정확
    #   목록 술어(`reviewer_exact_allowed`)를 직접 잰다. 픽스처는 끝에서 지운다.
    import shutil as _shutil
    _fx = tempfile.mkdtemp(prefix="capgate-t10-")
    try:
        _fp = os.path.join(_fx, "pack")
        for _d in ("bin", "round"):
            os.makedirs(os.path.join(_fp, _d))
        _fc = Ctx(pack=_fp, state=STATE, home=HOME, tempdir="/w/tmp",
                  reader=lambda p: "", approver=lambda c: False)
        if reviewer_exact_allowed(os.path.join(_fp, "round", "_reviews", "v.json"), _fc,
                                  "reviewer-codex") is not True:
            fails.append("R2[T10 실FS]: 아직 없는 판정 폴더 아래 파일을 막았다(폴더가 생기기 전에도 자리다)")
        _link_ok = True
        try:
            os.symlink(os.path.join(_fp, "bin"), os.path.join(_fp, "round", "_reviews"))
            os.symlink(os.path.join(_fp, "bin", "evil"),
                       os.path.join(_fp, "round", "REVIEWER_CODEX_TODO.md"))
        except (OSError, NotImplementedError, AttributeError):
            _link_ok = False              # 링크를 못 만드는 환경(권한 없는 윈도우) — 이 항목만 건너뛴다
        if _link_ok:
            if reviewer_exact_allowed(os.path.join(_fp, "round", "_reviews", "x.py"), _fc,
                                      "reviewer-codex"):
                fails.append("R2[T10 실FS]: `_reviews` 링크가 bin/ 쓰기를 열었다(뿌리를 끝까지 realpath)")
            if reviewer_exact_allowed(os.path.join(_fp, "round", "REVIEWER_CODEX_TODO.md"), _fc,
                                      "reviewer-codex"):
                fails.append("R2[T10 실FS]: 자기 todo 링크가 bin/ 쓰기를 열었다")
        # `round` 자신이 링크인 형상은 산다(정상 설치 형상 보존 — 판정 파일 쓰기가 막히면 ORCH).
        _rp = os.path.join(_fx, "pack2")
        os.makedirs(os.path.join(_rp, "bin"))
        os.makedirs(os.path.join(_fx, "elsewhere", "round"))
        _round_link = True
        try:
            os.symlink(os.path.join(_fx, "elsewhere", "round"), os.path.join(_rp, "round"))
        except (OSError, NotImplementedError, AttributeError):
            _round_link = False
        if _round_link:
            _rc2 = Ctx(pack=_rp, state=STATE, home=HOME, tempdir="/w/tmp",
                       reader=lambda p: "", approver=lambda c: False)
            for _q in (os.path.join(_rp, "round", "_reviews", "v.json"),
                       os.path.join(_rp, "round", "REVIEWER_CODEX_TODO.md")):
                if not reviewer_exact_allowed(_q, _rc2, "reviewer-codex"):
                    fails.append("R2[T10 실FS]: `round` 가 링크인 팩에서 %r 를 막았다" % _q)
            if reviewer_exact_allowed(os.path.join(_rp, "bin", "x.py"), _rc2, "reviewer-codex"):
                fails.append("R2[T10 실FS]: `round` 링크 팩에서 bin/ 이 열렸다")
    finally:
        _shutil.rmtree(_fx, ignore_errors=True)
    return fails


def self_test_print_rc_form(fails):
    """S1-BUG1 road B (RULING-S1-BUG1-08/09): the CSO gate accepts the owner's form - a command it allows,
    then exactly `; echo "rc=$?"` at the end - and nothing wider. STOP answers (approval check, feed push)
    keep their verdict with or without the form."""
    PACK, HOME, STATE = "/w/pack", "/w/hm", "/w/hm/.cys/state"
    SFX = '; echo "rc=$?"'
    PY = 'python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/'
    CYC = "cys cycle-agent --surface 7 --verifier cso"

    def ctx(approver=lambda c: False):
        return Ctx(pack=PACK, state=STATE, home=HOME, approver=approver,
                   reader=lambda p: None, tempdir="/w/tmp")

    def want(deny, cmd, label, c=None, role="cso", bg=False):
        ti = {"command": cmd}
        if bg:
            ti["run_in_background"] = True
        b, r = decide("Bash", ti, role, c if c is not None else ctx())
        if b != deny:
            fails.append("PRC[%s]: `%s` expected %s, got %s (%s)"
                         % (label, cmd, "deny" if deny else "allow", "deny" if b else "allow", r))

    # allowed: the form after the commands the CSO directive shows, as the seats issue them
    want(False, "cys cycle-agent --role master --verifier reviewer-gemini --save-file "
         "/w/pack/round/SESSION_STATE.md --save-file /w/pack/round/RESUME-X.md --timeout 300 --detach"
         + SFX, "measured refused call 1 (dept-3 CSO)")
    want(False, "cys cycle-agent --role master --verifier worker --fire 1790000000:7:3 --detach" + SFX,
         "CSO_DIRECTIVE cycle line")
    want(False, "cys cycle-agent --role worker-2 --verifier worker-3 --save-file "
         "/w/pack/round/WORKER_2_TODO.md --timeout 300 --detach" + SFX, "options seats add")
    want(False, "python3 /w/pack/bin/javis_resource_gate.py check" + SFX, "resource gate, plain path")
    want(False, PY + 'javis_resource_gate.py" check' + SFX, "resource gate, directive path")
    want(False, PY + 'javis_orchestra.py" check' + SFX, "orchestra check")
    want(False, PY + 'javis_orchestra.py" next-action' + SFX, "next-action")
    want(False, PY + 'javis_orchestra.py" gate-status --task "T1"' + SFX, "gate-status")
    want(False, PY + 'javis_mission.py" status' + SFX, "mission status")
    want(False, CYC + SFX, "TTL verb, the approval names the command before the form",
         c=ctx(approver=lambda c: c == CYC))
    # whitespace: blanks around the separator and after the form do not change what runs
    want(False, 'cys status ; echo "rc=$?"', "blank before ;")
    want(False, 'cys status;echo "rc=$?"', "no blank after ;")
    want(False, 'cys status;\techo\t"rc=$?"', "tabs")
    want(False, 'cys status; echo "rc=$?"  \n', "trailing blanks and newline")
    # unchanged: STOP answers keep their red (RULING-S1-BUG1-09 part B)
    want(True, 'cys approval check --prefix "cys kill 7" --require-ttl' + SFX, "approval check + form")
    want(True, "cys approval check --require-ttl" + SFX, "approval check (ttl) + form")
    want(True, 'cys feed push --wait --title "x" --body "y"' + SFX, "feed push --wait + form")
    want(True, 'cys feed push --title "x" --body "y"' + SFX, "feed push + form")
    want(True, 'cys --socket /w/hm/x.sock approval check --require-ttl' + SFX, "approval check behind --socket")
    want(False, 'cys approval check --prefix "cys kill 7" --require-ttl', "approval check bare (unchanged)")
    want(False, 'cys feed push --wait --title "x" --body "y"', "feed push bare (unchanged)")
    # refused: nothing else gets through
    want(True, "cys cycle-agent --role worker --verifier master --detach" + SFX
         + "; tail -n 5 /w/pack/round/x.txt", "measured refused call 2: a statement after the form")
    want(True, 'cys status; echo "rc=$?"; rm -rf /w/x', "second statement after the form")
    want(True, 'cys status; rm -rf /w/x' + SFX, "refused statement before the form")
    want(True, "rm -rf /w/x" + SFX, "the form after a refused command")
    want(True, "cys kill 77" + SFX, "TTL verb without approval")
    want(True, CYC + SFX, "approval names another string",
         c=ctx(approver=lambda c: c == CYC + SFX))
    want(True, "cys status; echo rc=$?", "bare echo text")
    want(True, 'cys status; echo "rc=$? x"', "other echo text")
    want(True, 'cys status; echo "$?"', "unlabelled echo")
    want(True, 'cys status; echo -n "rc=$?"', "echo option")
    want(True, 'cys status; echo "rc=$(id)"', "substitution")
    want(True, "cys status; printf 'rc=%s' $?", "printf")
    want(True, 'cys status; echo "rc=$?" > /w/hm/.ssh/authorized_keys', "redirect in the suffix")
    want(True, 'cys status; echo "rc=$?" >> /w/pack/round/x.md', "append redirect in the suffix")
    want(True, 'cys status; echo "rc=$?" | sh', "pipe after the form")
    want(True, 'cys status && echo "rc=$?"', "&& instead of ;")
    want(True, 'cys status || echo "rc=$?"', "|| instead of ;")
    want(True, 'cys status & echo "rc=$?"', "& instead of ;")
    want(True, 'cys status\necho "rc=$?"', "newline instead of ;")
    want(True, 'echo "rc=$?"', "the form alone")
    want(True, '; echo "rc=$?"', "the form after nothing")
    want(True, 'cys status ;; echo "rc=$?"', "double separator (GATE-1)")
    want(True, 'cys status; ; echo "rc=$?"', "separator, blank, separator")
    want(True, 'cys status \\; echo "rc=$?"', "escaped separator")
    want(True, 'cys status\\\\; echo "rc=$?"', "command ends in a backslash")
    want(True, 'cys send --to master "x; echo "rc=$?"', "separator inside double quotes")
    want(True, "cys send --to master 'x; echo \"rc=$?\"'", "form inside single quotes")
    want(True, 'cys status; echo "rc=$?" \\', "line continuation after the form")
    want(True, 'cys status​; echo "rc=$?"', "invisible character")
    want(True, 'cys status' + SFX, "background run", bg=True)
    # R1 strengthening (mutants g2 g9 g10 g11 of fix2b/m42-mutants-33dcc5a3.json)
    want(True, 'cys status; echo "rc=$?"; echo "rc=$?"', "the form twice")
    want(True, 'cys status; echo "rc=$x"', "same length, other text inside the quotes")
    want(True, "cys approval check --require-ttl && cys status" + SFX, "STOP answer before &&")
    want(True, "cys approval check --require-ttl; cys status" + SFX, "STOP answer earlier in the list")
    want(False, 'cys status # x; echo "rc=$?"', "the form inside a comment (unchanged, as at v0.15.1)")
    # S1-BUG1 FIX 3 (ADDENDUM-5 · codex r3 BUG1-B-M1): the STOP exclusion knows EVERY head the dispatcher takes as the cys CLI.
    # codex's four alias rows (r3 hook-results.jsonl:335 and :356 verbatim; the two list rows rebuilt from their labels):
    want(True, "cys.exe approval check --require-ttl" + SFX, "codex alias: cys.exe approval + form")
    want(True, 'cys.exe feed push --wait --title "fixture" --body "fixture"' + SFX, "codex alias: cys.exe feed --wait + form")
    want(True, "cys.exe approval check --require-ttl; cys status" + SFX, "codex alias: cys.exe STOP before ';'")
    want(True, "cys.exe approval check --require-ttl && cys status" + SFX, "codex alias: cys.exe STOP before '&&'")
    want(True, "cys status || cys.exe approval check --require-ttl" + SFX, "cys.exe STOP after '||'")
    want(True, 'cys status; cys.exe feed push --wait --title "x" --body "y"' + SFX, "cys.exe STOP after ';'")
    want(False, "cys.exe approval check --require-ttl", "cys.exe approval bare (unchanged)")
    want(False, 'cys.exe feed push --wait --title "x" --body "y"', "cys.exe feed push bare (unchanged)")
    # one row per head of FIX3-M48-HEADS.md: STOP + form refused whatever the head (heads the dispatcher does not take as
    # cys are refused anyway - stated limit, shown, not a finding)
    for h in ("cys", "cys.exe", '"cys"', "'cys'", '"cys.exe"', "c'y's", "\\cys", "CYS", "Cys.exe", "cys.EXE",
              "/usr/local/bin/cys", "./cys", "C:\\\\bin\\\\cys.exe", "$CYS_BIN", "${CYS_BIN}", '"$CYS_BIN"',
              "CYS_ROLE=cso cys", "command cys", "env cys", "exec cys", "nohup cys", "time cys", "nice cys",
              "timeout 5 cys", "sudo cys", "doas cys", "xargs cys", "busybox cys", "setsid cys", "stdbuf -o0 cys",
              "ionice cys", "chrt 1 cys", "command cys.exe", "env cys.exe"):
        want(True, h + " approval check --require-ttl" + SFX, "M48 head %s + approval + form" % h)
        want(True, h + ' feed push --wait --title "x" --body "y"' + SFX, "M48 head %s + feed + form" % h)
    # stated limit, shown: a head the dispatcher does not take as cys is refused as unknown, with or without the form
    for h in ("CYS", "cys.EXE", "cysx", "/usr/local/bin/cys", "command cys"):
        want(True, h + " status", "unknown head %s refused" % h)
        want(True, h + " status" + SFX, "unknown head %s + form refused" % h)
    # the STOP exclusion is about the cys CLI only: another command whose second word is `feed` / `approval` keeps the form
    want(False, "grep feed /w/pack/round/X.md" + SFX, "not cys: grep feed + form (the owner's own example shape)")
    want(False, "grep approval /w/pack/round/X.md" + SFX, "not cys: grep approval + form")
    # ONE source: a head added to CSO_CYS_HEADS is known to the dispatcher AND to the STOP exclusion at once. A second copy
    # of the list in either place fails one of these two rows (the control above shows `cysx` is unknown without the patch).
    _saved_heads = globals()["CSO_CYS_HEADS"]
    globals()["CSO_CYS_HEADS"] = _saved_heads + ("cysx",)
    try:
        want(False, "cysx status", "one source: the dispatcher reads CSO_CYS_HEADS")
        want(True, "cysx approval check --require-ttl" + SFX, "one source: the STOP exclusion reads CSO_CYS_HEADS")
        want(True, 'cys status; cysx feed push --wait --title "x" --body "y"' + SFX,
             "one source: the STOP exclusion reads CSO_CYS_HEADS (later segment)")
    finally:
        globals()["CSO_CYS_HEADS"] = _saved_heads
    return fails


def self_test_boot_critical(fails):
    """T5a 조언 관문(C4 4.8 · O-C4-5 · OQ-D1 · 부록 A 1-17) — 판정 · 비용 · fail-open."""
    import shutil
    # hermetic: the pack env overrides of the calling environment must not move the pre-test roots
    saved_env = {k: os.environ.pop(k) for k in BOOT_CRITICAL_PACK_ENV_KEYS if k in os.environ}
    try:
        _self_test_boot_critical(fails, shutil)
    finally:
        os.environ.update(saved_env)
    if BOOT_CRITICAL_QUERY_TIMEOUT_S > 5.0:
        fails.append("BC: 질의 시한 %.1fs — 짧은 시한이어야 한다(훅 15s 안 · O-C4-5)"
                     % BOOT_CRITICAL_QUERY_TIMEOUT_S)


_BC_FIXTURE_REL = "hooks/inject-context.sh"


def _self_test_boot_critical(fails, shutil):
    pk = os.path.join(os.path.expanduser("~"), ".cys", "pack")
    # a FIXTURE path (nothing is opened or run): spelled from a constant, so the build's census does
    # not read it as a file this protection device launches (RULINGS AT5 — the protection closure)
    hk = os.path.join(pk, *_BC_FIXTURE_REL.split("/"))
    calls = []

    def runner(answer):
        def _r(path):
            calls.append(path)
            if isinstance(answer, Exception):
                raise answer
            return answer
        return _r

    yes = {"decision": "yes", "rel": "hooks/inject-context.sh",
           "worker_way": " [cys 의 문장] `cys repair begin --files hooks/inject-context.sh --trigger <계기>` "
                         "`owner-order` · `grant` · `update` · cys repair submit"}

    def deny(tool, ti, answer=yes, cwd=pk, roles=("worker",)):
        del calls[:]
        return boot_critical_deny_reason(tool, ti, cwd, runner(answer), roles=list(roles))

    # RULINGS AI4: no seat role (the owner's own / any human or general session) → untouched, no spawn
    for roles in ([], [""], ["grok"], [None]):
        if deny("Write", {"file_path": hk, "content": "x"}, roles=roles) is not None or calls:
            fails.append("BC: 좌석 역할 없는 호출(%r)이 거부되거나 cys 를 띄웠다(AI4)" % (roles,))
    # RULINGS AI5: each role is told what IT can do
    texts = {}
    for role in ("worker", "worker-2", "master", "ceo", "cso", "reviewer-codex", "planner"):
        texts[role] = deny("Write", {"file_path": hk, "content": "x"}, roles=[role]) or ""
        if "hooks/inject-context.sh" not in texts[role] or "기동 필수" not in texts[role]:
            fails.append("BC: %s 거부 문면에 파일·기동 필수가 없다: %r" % (role, texts[role]))
    for role in ("worker", "worker-2"):
        for need in ("cys repair begin --files hooks/inject-context.sh", "--trigger <계기>",
                     "`owner-order` · `grant` · `update`", "cys repair submit"):
            if need not in texts[role]:
                fails.append("BC: %s 문면에 %r 가 없다(AI5 · AM2)" % (role, need))
        # RULINGS AM2/AN6: no shell pipe inside a line the agent can run verbatim (a backtick span)
        for span in texts[role].split("`")[1::2]:
            if "|" in span:
                fails.append("BC: %s 문면의 실행 가능한 줄에 `|` 가 있다(AM2): %r" % (role, span))
    for role in ("master", "ceo"):
        if "티켓" not in texts[role] or "cys repair submit" in texts[role]:
            fails.append("BC: %s 문면이 워커 티켓을 가리키지 않는다(AI5): %r" % (role, texts[role]))
    if "마스터에게 보고" not in texts["cso"] or "cys repair begin" in texts["cso"]:
        fails.append("BC: CSO 문면 불량(AI5): %r" % texts["cso"])
    for role in ("reviewer-codex", "planner"):
        if "고칠 대상이 아니다" not in texts[role] or "cys repair begin" in texts[role]:
            fails.append("BC: %s 문면 불량(AI5): %r" % (role, texts[role]))
    other = deny("Write", {"file_path": hk}, {"decision": "yes", "rel": "hooks/inject-context.sh",
                                              "lane_pack": "/elsewhere/.cys/pack-dept-d9"})
    if not other or "/elsewhere/.cys/pack-dept-d9" not in other or "다른 레인" not in other:
        fails.append("BC: 다른 레인의 팩 파일인데 그 팩을 문면에 적지 않았다(AI5): %r" % other)
    own = deny("Write", {"file_path": hk}, {"decision": "yes", "rel": "hooks/inject-context.sh",
                                            "lane_pack": pk})
    if not own or "다른 레인" in own:
        fails.append("BC: 자기 레인의 팩 파일에 '다른 레인' 문면이 붙었다: %r" % own)

    # D-1-01: 동작하는 관문은 직접 쓰기를 거부하고 파일과 제출 절차를 가리킨다
    for tool, ti in (("Edit", {"file_path": hk, "old_string": "a", "new_string": "b"}),
                     ("Write", {"file_path": hk, "content": "x"}),
                     ("MultiEdit", {"file_path": hk, "edits": []}),
                     ("NotebookEdit", {"notebook_path": os.path.join(pk, "x.ipynb")})):
        r = deny(tool, ti)
        if not r or "hooks/inject-context.sh" not in r or "cys repair submit" not in r \
                or "기동 필수" not in r:
            fails.append("BC: %s 직접 쓰기가 거부되지 않았다(사유=%r)" % (tool, r))
        if len(calls) != 1:
            fails.append("BC: %s 호출당 cys %d회(1회여야)" % (tool, len(calls)))
        try:
            hso = json.loads(deny_payload(r or "x"))["hookSpecificOutput"]
            if hso.get("permissionDecision") != "deny":
                fails.append("BC: deny JSON 형태 불량")
        except (ValueError, KeyError) as e:
            fails.append("BC: deny JSON 불량: %s" % e)
    # 대조군: 목록 밖 파일은 판정이 '아님' → 통과
    if deny("Write", {"file_path": os.path.join(pk, "hooks", "README.md")},
            {"decision": "no"}) is not None:
        fails.append("BC: 목록 밖 파일이 거부됐다")
    # 비용: 읽기·팩 밖 쓰기는 띄우지 않는다
    for tool, ti in (("Read", {"file_path": hk}), ("Grep", {"pattern": "x", "path": pk}),
                     ("Write", {"file_path": "/tmp/t5a-x"}),
                     ("Bash", {"command": "cat hooks/inject-context.sh"}),
                     ("Bash", {"command": "sed -n 1,5p hooks/inject-context.sh"}),
                     ("Bash", {"command": "cp hooks/inject-context.sh /tmp/t5a-copy"}),
                     ("Bash", {"command": "echo x > /tmp/t5a-out"}),
                     ("Bash", {"command": "python3 -c \"open('hooks/inject-context.sh','w')\""})):
        r = deny(tool, ti)
        if r is not None or calls:
            fails.append("BC: %s %r 에서 cys 를 띄웠다/거부했다(calls=%d)" % (tool, ti, len(calls)))
    # D-1-10: 게이트가 이미 아는 셸 쓰기 형태는 파일 도구와 똑같이 거부
    for cmd in ("echo x > hooks/inject-context.sh",
                "printf x >> hooks/inject-context.sh",
                "echo x | tee hooks/inject-context.sh",
                "cp /tmp/a hooks/inject-context.sh",
                "install -m 755 /tmp/a hooks/inject-context.sh",
                "ln -sf /tmp/a hooks/inject-context.sh",
                "cp -t hooks /tmp/inject-context.sh",
                "mv hooks/inject-context.sh /tmp/old",
                "rm -f hooks/inject-context.sh",
                "truncate -s 0 hooks/inject-context.sh",
                "touch hooks/inject-context.sh",
                "chmod 644 hooks/inject-context.sh",
                "sed -i '' 's/a/b/' hooks/inject-context.sh",
                "sed -i 's/a/b/' hooks/inject-context.sh",
                "sed -e 's/a/b/' -i hooks/inject-context.sh",
                "dd if=/dev/zero of=hooks/inject-context.sh",
                "touch -t 202601010000 hooks/inject-context.sh",
                "mv -t /tmp hooks/inject-context.sh",
                "truncate --size=0 -- hooks/inject-context.sh",
                "FOO=1 env cp /tmp/a hooks/inject-context.sh",
                "cd /tmp && echo x > %s" % hk):
        r = deny("Bash", {"command": cmd})
        if not r or len(calls) != 1 or calls[0] != hk:
            fails.append("BC: 셸 쓰기 %r 가 거부되지 않았다(calls=%r)" % (cmd, calls))
    # 도구 호출당 프로세스 하나 — 대상이 여럿이어도
    r = deny("Bash", {"command": "echo a > hooks/a.sh; echo b > hooks/b.sh; rm hooks/c.sh"})
    if len(calls) != 1:
        fails.append("BC: 다중 대상 Bash 에서 cys %d회(1회여야)" % len(calls))
    # fail-open: 예외 · 이상한 답 · 판정 불가
    for ans in (RuntimeError("boom"), None, "yes", {}, {"decision": "undecidable"}, [1]):
        if deny("Write", {"file_path": hk}, ans) is not None:
            fails.append("BC: 이상 응답 %r 이 거부로 접혔다(fail-open 위반)" % (ans,))
    if boot_critical_deny_reason("Write", None, pk, runner(yes), roles=["worker"]) is not None:
        fails.append("BC: 비-dict 입력이 거부로 접혔다")
    # 실제 자식 경로(유닉스): 인자·CYS_NO_AUTOSTART·비정상 종료·출력 불량·무응답·이진 부재
    if os.name != "nt":
        tdir = tempfile.mkdtemp(prefix="t5a-capgate-")
        log = os.path.join(tdir, "log")
        saved = os.environ.get("CYS_BIN")
        # the child's CYS_NO_AUTOSTART must come from the gate itself, not from the caller's env
        saved_na = os.environ.pop("CYS_NO_AUTOSTART", None)

        def fake(name, body):
            fp = os.path.join(tdir, name)
            with open(fp, "w") as f:
                f.write("#!/bin/sh\n" + body)
            os.chmod(fp, 0o755)
            return fp
        try:
            os.environ["CYS_BIN"] = fake("yes", "printf '%%s|%%s\\n' \"$CYS_NO_AUTOSTART\" \"$*\" > '%s'\n"
                                          "printf '{\"decision\":\"yes\",\"rel\":\"hooks/inject-context.sh\"}'\n" % log)
            r = boot_critical_deny_reason("Write", {"file_path": hk}, pk,
                                          lambda p: _bc_query(p, budget=10.0), roles=["worker"])
            got = open(log).read().strip() if os.path.exists(log) else ""
            if not r:
                fails.append("BC: 실제 자식 yes 가 거부로 이어지지 않았다")
            if got != "1|repair boot-critical --path %s --json" % hk:
                fails.append("BC: 자식 인자·CYS_NO_AUTOSTART 불일치(부록 A 1-17): %r" % got)
            for name, body in (("fail", "exit 1\n"), ("garbage", "echo not-json\n"),
                               ("yes-but-1", "printf '{\"decision\":\"yes\"}'; exit 1\n")):
                os.environ["CYS_BIN"] = fake(name, body)
                if _bc_query(hk, budget=10.0) is not None:
                    fails.append("BC: 자식 %s 가 답으로 읽혔다(fail-open 위반)" % name)
            os.environ["CYS_BIN"] = fake("hang", "exec sleep 30\n")
            t0 = time.time()
            if _bc_query(hk, budget=1.6) is not None:      # 시한 = min(3s, 1.6-0.5) = 1.1s
                fails.append("BC: 무응답 자식이 답으로 읽혔다")
            if time.time() - t0 > 2.5:
                fails.append("BC: 무응답 자식을 %.1fs 기다렸다(시한 1.1s)" % (time.time() - t0))
            os.environ["CYS_BIN"] = os.path.join(tdir, "missing")
            if _bc_query(hk, budget=10.0) is not None:
                fails.append("BC: 이진 부재가 답으로 읽혔다")
            if _bc_query(hk, budget=0.4) is not None:
                fails.append("BC: 훅 예산 소진 뒤에도 자식을 띄웠다")
        finally:
            if saved is None:
                os.environ.pop("CYS_BIN", None)
            else:
                os.environ["CYS_BIN"] = saved
            if saved_na is not None:
                os.environ["CYS_NO_AUTOSTART"] = saved_na
            shutil.rmtree(tdir, ignore_errors=True)


# ── Shared stores: a seat does not empty what running programs use ──────────────────────────────────────────
#   `uv cache prune --force`, run after uv itself has refused, takes the program folder from running
#   helpers. For every seat this refuses: a forced uv / npm cache clean, `rm -r` on a store of the home folder or on a
#   whole project in ~/dev, and `cargo clean` (or `rm -r` inside a project) when a running program uses the folder.
#   Temporary folders are free. A session without a role (the user's own) is not judged.
#   ★Cost: one regular expression for every other call. The look asks the kernel directly (about 1 s; lsof needs 5 to
#     17 s, and a hook over its 15 s lets the call pass). A look that fails or misses this very process refuses.
#   ★Not seen: commands inside a script file, variables set elsewhere, deletions by other programs (find -delete,
#     python), libraries a program has only mapped, processes of other users, and any use on Linux and Windows.
_SS_STORES = (".cache", ".cargo", ".rustup", ".npm", ".codex")
_SS_WORDS = re.compile(r"\b(?:rm|prune|clean|clear)\b")
_SS_HEADS = {"uv", "npm", "cargo", "rm", "cd", "eval"}
_SS_KEYWORDS = {"then", "do", "else", "elif", "if", "while", "until", "!", "{", "(", "export"}
_SS_HEREDOC = re.compile(r"<<-?[ \t]*(['\"]?)([A-Za-z_]\w*)\1([^\n]*)\n.*?^[ \t]*\2[ \t]*$", re.S | re.M)
_SS_LOOK_S = 8.0


def _ss_under(p, root):
    p, root = p.lower().rstrip("/"), root.lower().rstrip("/")
    return p == root or p.startswith(root + "/")


def _ss_real(p):
    """The place a delete would hit: folders on the way are followed, a link at the end only with a closing slash."""
    if p.endswith("/"):
        return os.path.realpath(p)
    d, b = os.path.split(p)
    return os.path.normpath(p) if b in ("", ".", "..") else os.path.join(os.path.realpath(d), b)


def _ss_users(path):
    """Running programs with their working folder, program or an open file under `path`: ["pid name (how)"].
    Raises when the look is not whole; it must find this process through a file it opened there itself."""
    if sys.platform != "darwin":
        return []
    import ctypes, errno, struct
    lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
    end, me, seen_me, out = time.time() + _SS_LOOK_S, os.getpid(), False, []
    root = os.path.realpath(path)
    buf, fds = ctypes.create_string_buffer(4096), ctypes.create_string_buffer(8 * 65536)
    text = lambda at: buf.raw[at:at + 1024].split(b"\0", 1)[0].decode("utf-8", "replace")
    control = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)   # a folder only: a pipe put there would hang the open
    try:
        pids = (ctypes.c_int * 65536)()
        n = lib.proc_listallpids(pids, ctypes.sizeof(pids))
        if not 0 < n < 65536:
            raise OSError("no list of processes")
        for pid in pids[:n]:
            if time.time() > end:
                raise OSError("not finished in %d s" % _SS_LOOK_S)
            if pid <= 0:
                continue
            if lib.proc_pidinfo(pid, 9, ctypes.c_uint64(0), buf, 2352) <= 0:      # 9: working folder
                # not readable: ended, or it runs as another user (`ps` and `sudo` run as root); ours must be readable
                if ctypes.get_errno() == errno.EPERM and lib.proc_pidinfo(pid, 13, ctypes.c_uint64(0), buf, 64) > 0 \
                        and struct.unpack_from("I", buf, 36)[0] == os.geteuid():      # 13: short facts, 36: its user
                    raise OSError("process %d cannot be read" % pid)
                continue
            how = "working folder" if _ss_under(text(152), root) else None
            exe = text(0) if lib.proc_pidpath(pid, buf, 4096) > 0 else ""
            if exe and _ss_under(exe, root):
                how = "program"
            k = 0 if how and pid != me else lib.proc_pidinfo(pid, 1, ctypes.c_uint64(0), fds, len(fds))   # 1: open files
            for at in range(0, max(k, 0), 8):
                fd, kind = struct.unpack_from("iI", fds, at)
                if kind == 1 and lib.proc_pidfdinfo(pid, fd, 2, buf, 1200) > 0 and _ss_under(text(176), root):
                    if pid == me:
                        seen_me = True
                    how = how or "open file"
            if how and pid != me:
                out.append("%d %s (%s)" % (pid, os.path.basename(exe) or "?", how))
    finally:
        os.close(control)
    if not seen_me:
        raise OSError("it did not find this process itself")
    return out


def _ss_deny(what, path, always, users):
    """The one line for the seat, or None. `always`: a store is refused unasked - the look does not see every kind of use."""
    if always:
        state = "it empties %s, which running programs may use" % path
    else:
        try:
            who = users(path) if os.path.isdir(path) else []
            state = "%s is in use by %d: %s" % (path, len(who), "; ".join(who[:5])) if who else None
        except Exception as e:
            state = "who uses %s could not be seen (%s)" % (path, e)
    return "[shared store] `%s` refused: %s. Stop, name the users, ask your head/master." % (what, state) if state else None


def _ss_braces(w):
    """`~/{a,b}` -> `~/a`, `~/b`, as the shell does it."""
    m = re.match(r"(.*?)\{([^{}]*,[^{}]*)\}(.*)$", w, re.S)
    return [x for b in m.group(2).split(",") for x in _ss_braces(m.group(1) + b + m.group(3))] if m and w.count("{") < 5 else [w]


def _ss_rm(args, full, users):
    home = os.path.realpath(os.path.expanduser("~"))
    opts = args[:args.index("--")] if "--" in args else args
    if not any(a == "--recursive" or re.match(r"-[A-Za-z]*[rR]", a) for a in opts):
        return None
    paths = [a for i, a in enumerate(args) if not a.startswith("-") or "--" in args[:i]]
    for a in [b for a in paths for b in _ss_braces(a)]:
        p = full(a)
        if not p:
            continue
        hits = [p]
        if any(c in p for c in "*?["):
            import glob
            hits = [h + ("/" if p.endswith("/") and not h.endswith("/") else "") for h, _ in zip(glob.iglob(p), range(500))]
        for h in hits:
            r = _ss_real(h)
            if any(_ss_under(r, os.path.join(home, s)) or _ss_under(os.path.join(home, s), r) for s in _SS_STORES) \
                    or _ss_under(home + "/dev", r) or os.path.dirname(r).lower() == (home + "/dev").lower():
                return _ss_deny("rm -r", r, True, users)
            if _ss_under(r, home + "/dev"):
                why = _ss_deny("rm -r", r, False, users)
                if why:
                    return why
    return None


def _ss_cargo(args, env, cur, full, users):
    val = {}
    for i, a in enumerate(args):
        for o in ("--target-dir", "--manifest-path"):
            if a == o and i + 1 < len(args):
                val[o] = args[i + 1]
            elif a.startswith(o + "="):
                val[o] = a[len(o) + 1:]
    t = val.get("--target-dir") or env.get("CARGO_TARGET_DIR") or env.get("CARGO_BUILD_TARGET_DIR")
    if t:
        dirs = [full(t)]
    else:
        m = full(val["--manifest-path"]) if "--manifest-path" in val else None
        d, dirs = (os.path.dirname(m) if m else cur), []
        while d and d != os.path.dirname(d):          # the package's folder or that of its workspace
            if os.path.isfile(os.path.join(d, "Cargo.toml")):
                dirs.append(os.path.join(d, "target"))
            d = os.path.dirname(d)
    for d in dirs:
        why = _ss_deny("cargo clean", os.path.realpath(d), False, users) if d and os.path.isdir(d) and not _ss_temp(d) else None
        if why:
            return why
    return None


def _ss_temp(p):
    r = os.path.realpath(p) + "/"
    return any(r.startswith(os.path.realpath(t) + "/") for t in ALLOW_PATH_PREFIXES + (os.environ.get("TMPDIR") or "/tmp",))


def _ss_command(command, cur, env, users, depth=0):
    prepared, err = cso_prepare(_SS_HEREDOC.sub(lambda m: m.group(3) + "\n", command))
    tokens = None if err else _tokenize(prepared)
    segs, seg, skip = [], [], False
    for t in (tokens or []) + [";"]:
        if skip or _is_redirect_op(t):                # `2> file`: neither the number nor the file is an argument
            if not skip and seg and seg[-1].isdigit():
                seg.pop()
            skip = not skip
        elif is_separator(t) or t in ("(", ")"):
            segs.append(seg)
            seg = []
        else:
            seg.append(t)
    var = re.compile(r"\$(?:\{(\w+)\}|(\w+))")
    say = lambda t: var.sub(lambda m: env.get(m.group(1) or m.group(2), m.group(0)), _txt(t))

    def full(p):
        p = re.sub(r"(?i)^/system/volumes/data(?=/)", "", os.path.expanduser(p) if p.startswith("~") else p)
        if p.startswith("$") or not (os.path.isabs(p) or cur):
            return None                               # not known from here
        return p if os.path.isabs(p) else os.path.join(cur, p)

    for seg in segs:
        i, here = 0, dict(env)
        while i < len(seg):
            t = say(seg[i])
            name, eq, v = t.partition("=")
            if eq and re.match(r"[A-Za-z_]\w*$", name):
                here[name] = v
            elif _wrapper_name(seg[i]) is not None:   # `timeout 30 rm`, `env -u X rm`: on to the first known command
                while i + 1 < len(seg) and os.path.basename(say(seg[i + 1])) not in _SS_HEADS \
                        and _shell_exec_name(seg[i + 1]) is None and "=" not in say(seg[i + 1]):
                    i += 1
            elif t not in _SS_KEYWORDS:
                break
            i += 1
        if i >= len(seg):
            env = here                                # `D=~/x` alone, or export: known to what follows
            continue
        head, args = os.path.basename(say(seg[i])), [say(a) for a in seg[i + 1:]]
        words = [a for a in args if not a.startswith(("-", "+"))]
        why = None
        if head == "for" and "in" in args[1:2]:
            env = dict(here, **{args[0]: "{%s,}" % ",".join(args[2:])})          # the loop's name stands for each of them
        elif head == "cd":
            cur = full(words[0]) if words else os.path.expanduser("~")
            cur = cur if cur and os.path.isdir(cur) else None
        elif head == "rm":
            why = _ss_rm(args, full, users)
        elif head in ("uv", "npm") and "cache" in words and {"prune", "clean", "clear", "rm"} & set(words) \
                and any(a.startswith("--fo") or (a == "-f" and head == "npm") for a in args):
            opt = "--cache-dir" if head == "uv" else "--cache"
            d = next((b for a, b in zip(args, args[1:]) if a == opt), None) or next(
                (a[len(opt) + 1:] for a in args if a.startswith(opt + "=")), None) or here.get(
                "UV_CACHE_DIR" if head == "uv" else "npm_config_cache") or ("~/.cache/uv" if head == "uv" else "~/.npm")
            d = full(d) or d
            why = None if _ss_temp(d) else _ss_deny(" ".join([head] + args), d, True, users)
        elif head == "cargo" and "clean" in words and not {"-n", "--dry-run"} & set(args):
            why = _ss_cargo(args, here, cur, full, users)
        elif depth < NESTED_SHELL_MAX_DEPTH and (head == "eval" or _shell_exec_name(seg[i]) is not None):
            inner = " ".join(args) if head == "eval" else _nested_shell_script(seg, i)[0]
            why = _ss_command(inner, cur, here, users, depth + 1) if inner else None
        if why:
            return why
    return None


def shared_store_deny_reason(tool, tool_input, cwd=None, roles=None, users=None):
    """Why this call may not run, or None. Trouble in reading the COMMAND passes, as everywhere in this gate for a
    full-trust seat; trouble in the LOOK for users refuses."""
    command = tool_input.get("command") if isinstance(tool_input, dict) else None
    if tool != "Bash" or not any(roles or ()) or not isinstance(command, str) or not _SS_WORDS.search(command):
        return None
    try:
        return _ss_command(command, cwd if isinstance(cwd, str) and cwd else os.getcwd(), dict(os.environ), users or _ss_users)
    except Exception as e:
        print("role-capability-gate: shared-store check not possible (%s)" % type(e).__name__, file=sys.stderr)
        return None


def self_test_shared_store(fails):
    """A made-up home; who uses a folder is told by `users`, except for the last two lines."""
    import shutil
    top = os.path.realpath(tempfile.mkdtemp(prefix="cys-capgate-ss-"))
    old = {k: os.environ.get(k) for k in ("HOME", "TMPDIR", "CARGO_TARGET_DIR", "UV_CACHE_DIR")}
    global ALLOW_PATH_PREFIXES
    prefixes = ALLOW_PATH_PREFIXES
    try:
        h = top + "/home"
        for d in (".cache/uv/a", ".npm", "dev/app/src", "dev/app/target/debug", "dev/app/out", "docs"):
            os.makedirs(h + "/" + d)
        os.makedirs(top + "/tmp/work")
        open(h + "/dev/app/Cargo.toml", "w").close()
        for k in old:
            os.environ.pop(k, None)
        os.environ["HOME"], os.environ["TMPDIR"] = h, top + "/tmp"
        ALLOW_PATH_PREFIXES = (top + "/tmp/",)
        nobody, used = (lambda p: []), (lambda p: ["7 tool (program)"])

        def broken(p):
            raise OSError("no answer")
        ask = lambda c, u=nobody, role="worker", cwd=h + "/dev/app": shared_store_deny_reason("Bash", {"command": c}, cwd, [role], u)
        for c in ("uv cache prune --force", "uv cache clean --force", "npm cache clean --force", "npm cache clean -f",
                  "rm -rf ~/.cache", "rm -r $HOME/.cache/uv", "rm -fr ~/.cache/*", "cd ~/.cache && rm -rf uv", "D=~/.npm; rm -rf \"$D\"",
                  "rm -rf ~/dev/app", "rm -rf ~/dev/*/", "rm -rf ~", "rm -rf ~/dev", "rm -rf ~/dev/", "rm -rf ~/.cache/../dev", "rm -rf ~/DEV", "rm -rf ~/.NPM/", "rm -rf ~/{docs,dev}",
                  "rm -rf ~/.{cache,npm}", "for d in .cache .npm; do rm -rf ~/$d; done", "rm -rf /System/Volumes/Data" + h + "/.cargo", "timeout 30 uv cache prune --force", "sh -c 'rm -rf ~/.cargo'",
                  "echo a\nrm -R ~/.codex/x", "if true; then rm -rf ~/.rustup; fi", "rm -rf -- ~/.npm", "rm -rf ../../.cache", "ls > /dev/null 2>&1; rm -rf ~/.npm",
                  "(uv cache prune --force) 2>&1 | tail -1"):
            if not ask(c):
                fails.append("SHARED STORE: passed: %r" % c)
        for c in ("cargo clean", "cd src && cargo clean", "cargo +nightly clean -p x", "cargo clean --target-dir ~/dev/app/out",
                  "CARGO_TARGET_DIR=~/dev/app/out cargo clean", "rm -rf target", "rm -rf ~/dev/app/target"):
            if ask(c) or not ask(c, used) or "7 tool (program)" not in ask(c, used) or "no answer" not in (ask(c, broken) or ""):
                fails.append("SHARED STORE: use of the folder not judged rightly: %r" % c)
        for c in ("uv cache prune", "uv cache dir", "npm cache verify", "npm ci --force", "rm ~/.cache/x", "rm -rf ~/docs/a", "cargo clean -n",
                  "rm -rf $TMPDIR/work", "cargo clean --target-dir $TMPDIR/work", "uv --cache-dir $TMPDIR/c cache prune --force",
                  "echo 'rm -rf ~/.cache'", "grep -rn 'uv cache prune --force' .", "cat > x.sh <<'E'\nrm -rf ~/.cache\nE", "ls ~/.cache", "cargo build", "rm -rf ~/docs/{a,b}", "for d in a b; do rm -rf ~/docs/$d; done",
                  "rm -rf ~/docs/a > ~/.cache/log 2>&1", "cd ~/dev && rm -rf ~/docs/a 2>/dev/null"):
            if ask(c, used):
                fails.append("SHARED STORE: refused: %r: %s" % (c, ask(c, used)))
        if ask("rm -rf ~/.cache", role="") or not ask("rm -rf ~/.cache", role="worker-6"):
            fails.append("SHARED STORE: a session without a role is judged, or a seat is not")
        # the whole way through main(): the gate really asks this check and answers with a deny
        import io
        env, out = dict(os.environ), sys.stdout
        for k in ("CAPGATE_INPUT_FILE", "CAPGATE_INPUT_TMP", "CAPGATE_ROLE_ALT"):
            os.environ.pop(k, None)
        os.environ["CYS_SURFACE_ROLE"] = "worker"
        os.environ["CAPGATE_INPUT"] = json.dumps({"tool_name": "Bash", "tool_input": {"command": "uv cache prune --force"}, "cwd": h})
        err, sys.stdout, sys.stderr = sys.stderr, io.StringIO(), io.StringIO()
        try:
            main()
        except SystemExit:
            pass
        finally:
            text, sys.stdout, sys.stderr = sys.stdout.getvalue(), out, err
            os.environ.clear()
            os.environ.update(env)
        if '"permissionDecision":"deny"' not in text or "[shared store]" not in text:
            fails.append("SHARED STORE: the gate did not ask this check")
        if sys.platform == "darwin":                  # the real look: blind, nobody, then a program that works there
            global _ss_under
            see = _ss_under
            try:
                _ss_under = lambda p, root: False
                _ss_users(h + "/dev/app/target")
                fails.append("SHARED STORE: a look that does not find itself was believed")
            except OSError:
                pass
            finally:
                _ss_under = see
            if _ss_users(h + "/dev/app/target"):
                fails.append("SHARED STORE: a user was found where there is none")
            # the folder is swapped after its real path was taken: a link, a device, a pipe are refused at once, never waited for
            real = os.path.realpath
            os.symlink(h + "/dev/app/target", h + "/link")
            os.mkfifo(h + "/pipe")
            for swap in (h + "/link", "/dev/null", h + "/pipe"):
                try:
                    os.path.realpath = lambda p: swap
                    _ss_users(h + "/dev/app/target")
                    fails.append("SHARED STORE: the look opened what is no folder: %r" % swap)
                except OSError:
                    pass
                finally:
                    os.path.realpath = real
            p = subprocess.Popen(["/bin/sleep", "30"], cwd=h + "/dev/app/target/debug")
            try:
                if not any(x.startswith("%d sleep (working folder" % p.pid) for x in _ss_users(h + "/dev/app/target")):
                    fails.append("SHARED STORE: a running user was not found")
            finally:
                p.kill()
                p.wait()
    finally:
        ALLOW_PATH_PREFIXES = prefixes
        for k, v in old.items():
            os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, v)
        shutil.rmtree(top, ignore_errors=True)


def run_self_test():
    # ★실행 위치와 무관하게(0.15.0 T10 후속 · 리뷰 지적 10): 검체 일부의 입력은 **상대 경로**다 — POSIX
    #   호스트의 윈도우 철자(`C:\\Users\\…`)·인용된 `~`(`"~/.cys/…"`). 상대 경로는 cwd 아래로 풀리므로
    #   cwd 가 임시 폴더(`/tmp`)이거나 `/_round/`·`/log/`·`/logs/` 를 품으면 그대로 둔 허용(임시 폴더·
    #   부분 문자열)에 걸려 '거부' 검체가 '허용' 으로 읽혔다 — 건강한 훅의 자가 시험이 실행 위치 때문에
    #   적색이 된다(다른 트랙이 이 자가 시험을 임시 예행 사본 안에서 훅의 검사로 돌릴 수 있다). 그래서
    #   자가 시험은 **파일시스템 루트**(임시 폴더도, 허용 부분 문자열도, 합성 팩 뿌리도 아닌 자리)에서
    #   돈다. 판정 함수는 바꾸지 않는다 — 운영에서 상대 경로가 cwd 를 따라가는 것은 셸과 같은 의미다.
    #   (cwd 를 따로 고정하는 블록 둘은 끝에 시작 위치로 — 즉 이 루트로 — 돌아온다.)
    try:
        os.chdir(os.path.abspath(os.sep))
    except OSError:
        pass                              # 못 옮기면 시작 위치 그대로 — 위치 의존 검체가 시끄럽게 실패한다
    fails, n_block, n_allow, cso_allow, cso_deny = self_test()
    self_test_contracts(fails)
    self_test_r1(fails)
    self_test_r2(fails)
    self_test_print_rc_form(fails)
    self_test_boot_critical(fails)
    self_test_shared_store(fails)

    # ★API 계약 검증: deny 경로는 permissionDecision==deny JSON을 내는가 / 허용은 무출력인가.
    emitted = deny_payload("reviewer-codex surface는 producer 산출물 수정 금지 (producer != evaluator)")
    try:
        hso = json.loads(emitted)["hookSpecificOutput"]
        if hso.get("hookEventName") != "PreToolUse":
            fails.append("EMIT: hookEventName != PreToolUse")
        if hso.get("permissionDecision") != "deny":
            fails.append("EMIT: permissionDecision != deny")
        if "producer != evaluator" not in hso.get("permissionDecisionReason", ""):
            fails.append("EMIT: reason missing producer!=evaluator")
        if "reviewer-codex" not in hso.get("permissionDecisionReason", ""):
            fails.append("EMIT: reason missing role")
    except (ValueError, KeyError) as e:
        fails.append("EMIT: deny JSON not valid/shaped: %s" % e)
    try:
        wso = json.loads(context_payload("경고 1줄"))["hookSpecificOutput"]
        if wso.get("hookEventName") != "PreToolUse" or "permissionDecision" in wso:
            fails.append("EMIT: 경고 payload 가 권한 판정을 싣는다(차단 없음 계약 위반)")
        if wso.get("additionalContext") != "경고 1줄":
            fails.append("EMIT: 경고 payload 에 본문이 없다")
    except (ValueError, KeyError) as e:
        fails.append("EMIT: 경고 JSON not valid/shaped: %s" % e)

    if fails:
        print("\n".join(fails), file=sys.stderr)
        print("self-test: %d failure(s)" % len(fails), file=sys.stderr)
        sys.exit(1)
    print("self-test OK: reviewer blocked %d · reviewer allowed %d · CSO 트랜스크립트 deny %d · "
          "CSO 정상 allow %d · 예산·경계 계약 통과 · deny=permissionDecision JSON(exit0)·"
          "allow=empty-stdout(exit0)·fail-closed(exit2) verified"
          % (n_block, n_allow, len(cso_deny), len(cso_allow)))
    sys.exit(0)


if os.environ.get("CAPGATE_SELF_TEST"):
    run_self_test()
else:
    main()
PYEOF
