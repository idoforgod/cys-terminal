//! cys (CYSJavis Terminal) — shared protocol types, socket path resolution, and key mapping.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub mod action_catalog;
/// AUTOINSTALL-A(0.15.3) — 첫 설치 뒤 Claude Code·Codex·agy 를 동의 받아 앱이 설치하는 엔진·동의 기록.
pub mod agent_install;
/// agy(Antigravity CLI) 상태줄 자동 연결(0.14.42 · 오너 승인 2026-09-24) — 설정 칸이 비었거나 없을 때만 넣고,
/// 사용자 설정은 덮지 않으며, 표지 달린 cys 연결만 뺀다. 윈도우는 자동 연결 끔(안내만).
pub mod agy_statusline;
/// A7135 C: the own conversation of an agy seat - never `--continue`.
pub mod agy_own;
pub mod settings_surgery;
/// Windows 좌석 Claude Code classic 렌더러 보장(0.14.45 휠 스크롤 수리) — 좌석 설정 폴더 settings.json 에
/// `tui` 키가 없을 때만 `"default"` 를 넣는다(사용자 값 불가침 · 실패는 기동을 막지 않는다).
pub mod claude_tui;
pub mod claude_autostart;
pub mod claude_launch;
pub mod path_repair;
#[cfg(any(windows, test))]
pub mod windows_path_repair;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod cli_path_bridge;
pub mod autostart_run;
pub mod factory_reset;
/// 앱 번들 완본 검증 + 원자 교체 계약(ATOMIC-1) — 2026-08-01 "손상되었기 때문에 열 수 없습니다" 사고의
/// 재발 차단. SEAL-1(아래 `ENV_PY_NO_BYTECODE`)이 **번들이 스스로 봉인을 깨는 것**을 막는다면,
/// 이쪽은 **교체가 반쪽으로 끝나는 것**을 막는다(같은 사고의 다른 절반).
pub mod app_bundle;
pub mod declaration;
pub mod mission_gate;
pub mod directive_compose;
pub mod edit_kinds;
/// 첫기동 관문 코퍼스 — **코드 임베드 정본**(U-12 · K-1). `agents.json` 값 수정은 사용자 소유
/// 파일 계층에 막혀 기존 설치 기계에 도달하지 못하므로, 관문 데이터의 진실원천은 코드다.
pub mod first_run_gates;
/// 주입·제출 관문 가드(U-14) + 폴더신뢰 Return 정책(U-15) — "지금 이 pane 에 키를 보내도 되는가".
/// ready 를 잘못 선언했을 때 실제로 좌석을 죽이는 것은 **제출 Return** 이므로, 판정(U-13)과 별개로
/// 전송 직전에 한 번 더 화면을 본다. 생애 창은 첫 각성 ack 이전으로 상한이 걸려 있다.
pub mod inject_guard;
/// 레인 판정·경로 규약의 **단일 소유자**(2026-09-04 B2-c e-1) — 데몬(원장·표식)·훅 CLI(임무 대장)·
/// python(`javis_lane`) 셋이 같은 규칙을 써야 하고, 사본이 갈리면 층1 판정이 조용히 무력화된다.
pub mod lane;
#[cfg(all(test, unix))]
mod a4578_a5_p5_tests;
pub mod license;
/// U15(0.14.41) — 개발자 도구(CLT) 없는 맥의 `/usr/bin/python3` 셔임 회피 SOT. 판정은 파일 존재만
/// 보고(셔임 실행 0), 소비자 셋(스폰 env ⑦ · 부트 감독 자식 PATH · 회수 자식 PATH)이 같은 한 판정을
/// 거친다 — CLT 있는 맥·윈도우·리눅스는 출력이 종전과 바이트 동일하다(조건부 쌍 규율).
pub mod macos_devtools;
pub mod merge3;
pub mod hidden;
#[cfg_attr(not(test), allow(dead_code))]
mod owner_orders;
pub mod pack;
pub mod living_rules;
pub mod rules_approved;
/// The pack-apply lock (RULINGS B7 — moved from the CLI by a pure move; the repair mechanism's only lock).
pub mod pack_apply_lock;
pub mod repair;
/// A4264: the reviewed-result reader (crate 406a30a2, moved verbatim). macOS only, as the crate was
/// (`reviewed_result/PLATFORMS.md`). Its one entry is [`reviewed_result::main`], called by `cys reviewed-result` (A4264 W2).
#[cfg(target_os = "macos")]
pub mod reviewed_result;
/// @generated C-07 previous-vendor hash table (scripts/gen_prev_vendor_hashes.py).
pub mod pack_prev_vendor;
pub mod pack_line_swap;
pub mod pack_update_result;
/// 괄호 붙여넣기 울타리 살균·봉투(0.14.42 · 설계 C D1) — 본문 안 `ESC[201~`(C1 형 포함)·끝 미완성
/// 이스케이프가 봉투를 조기에 닫는 결함의 단일 정의처(cysd 주입 writer·큐 다이제스트·CLI inject_text 공용).
pub mod paste_fence;
/// 프로필 인증 전제 판정기(U-17) — "이 프로필로 좌석을 만들면 로그인 관문 앞에 서는가".
/// 시드(U-19)는 로그인 화면을 **지우므로** 판정이 시드보다 먼저 있어야 한다. 판정은 순수함수
/// 하나(`profile_gate::classify`)가 소유하고, `auth_class` 8값 중 `unknown` 은 **통과가 아니다**.
pub mod profile_gate;
pub mod process_observation;
/// ready 술어 단일화(U-13) — `ready = 입력활성 증거 ∧ 관문 문면 부재`. 판정은 순수함수 하나가
/// 소유하고(`readiness::judge`), 부트 폴링과 `adapter_ready` 두 소비처가 같은 술어를 경유한다.
/// 종전엔 네 자리가 각자 ready 를 선언해 "마커 축만 고치면 아무것도 안 바뀌는" 상태였다.
pub mod readiness;
pub mod terminal_screen;
pub mod agent_markers;
pub mod packsig;
pub mod overrides;
pub mod title;
pub mod todo_decl;
pub mod todo_scan;
/// ★U16(0.14.41) 말로 팀 만들기 — 팀 제안(feed kind `team-create-request`)의 스키마·검증·코덱·
/// 데몬 잠금 정책 단일 정의처(cysd·cys CLI·cys-app 공용 · 사고 방지 층 — 머리말의 정직한 한계 참조).
pub mod team_spec;
pub mod owner_need;
pub mod update_launch;
pub mod wire;
/// S1-HOME: the owner's ONE work folder (`<Desktop>/cysjavis`) - resolver and first-start step; twin of javis_home.py.
pub mod work_folder;
#[cfg(target_os = "macos")]
pub mod launchd;
pub mod seat_lines;
/// 0.15.6 rows 10-II and 11: the checks that refuse a step, their one way out and their count by name (`cys refusals`).
pub mod refusing_checks;
/// 0.15.6, CEO A5963: which connector tool (`mcp__*`) a seat may use (`cys connector`; the role gate asks it).
pub mod connector_gate;
pub mod script_gate;
/// 0.15.6, CEO A5982: what the window of a reviewer may ask of the daemon.
pub mod reviewer_fence;
pub mod shell_sign;
pub mod app_only;
pub mod approval_key;
pub mod seat_fence;

pub const ENV_SOCKET: &str = "CYS_SOCKET";
pub const ENV_SURFACE_ID: &str = "CYS_SURFACE_ID";
/// ★(P1) 좌석 토큰 env 키 — 데몬이 pane 스폰 시 PTY env 로**만** 배달하는 세대 각인 비밀
/// (`"{daemon.started_at:x}-{pid:x}.{128bit hex}"` — 발급·대조·수명은 데몬 소유: cysd/state.rs
/// `mint_seat_token` · cysd/handlers.rs claim_role/hook.decide). CLI 는 값을 해석하지 않고
/// 실어 나르기만 한다. `CYS_SURFACE_ID`(자기신고라 위조 가능·신뢰 안 함)와 달리 이 값은
/// 데몬 발급 비밀의 **대조**라 자기신고가 아니다. 관측 채널(로그·stdout·surface.list) 등재 금지.
pub const ENV_SEAT_TOKEN: &str = "CYS_SEAT_TOKEN";

/// ★(B5 · 명세 §2-8 · T1-8) 부트 논스 — 데몬이 pane 스폰 시 PTY env 로만 배달하는 발급 비밀.
/// 훅(`cys hook user-prompt-submit --input`)이 **이 값이 프롬프트에 실려 도착했는지**를 보고
/// 그 자리에서 ack 를 신고한다. env 로만 오므로 프롬프트가 이 값을 담고 있다는 사실 자체가
/// "데몬이 주입한 디렉티브가 실제로 이 세션에 도착했다"는 증거다.
pub const ENV_BOOT_NONCE: &str = "CYS_BOOT_NONCE";
pub const ENV_SURFACE_REF: &str = "CYS_SURFACE_REF";
pub const ENV_ROLE: &str = "CYS_ROLE";

/// ★SEAL-1 (2026-08-01 실사고 근본원인 · "손상되었기 때문에 열 수 없습니다"):
/// 동봉 Python 이 **자기 번들 안에** 바이트코드를 쓰면 코드서명 봉인이 스스로 깨진다.
///
/// 재현 사슬: 번들 python(`Contents/Resources/runtime/python/bin/python3`)이 stdlib 을 import
/// → CPython 이 `.../lib/python3.12/__pycache__/*.pyc` 를 **번들 안에** 새로 쓴다 →
/// `codesign --verify` 가 `a sealed resource is missing or invalid / file added:
/// .../__pycache__/_compression.cpython-312.pyc` 로 실패 → 브라우저로 받은 사본은 quarantine 이
/// 붙어 있어 **첫 실행 시 Gatekeeper 전체 재검증**에 걸려 실행이 차단된다(공증·staple 은 정상).
///
/// **왜 PYTHONDONTWRITEBYTECODE 이고 PYTHONPYCACHEPREFIX(번들 밖 캐시)가 아닌가** — 근거 3:
/// ① **활용할 동봉 .pyc 가 애초에 없다**: 동봉본은 python-build-standalone `install_only`
///    tar 를 그대로 전개한 것이라(`scripts/prep-mac-runtime.sh`) 선컴파일 `.pyc` 가 없다.
///    실측(2026-08-01 설치본): `.pyc` 46개 · `__pycache__` 디렉터리 **5개뿐**이고 그 집합이
///    정확히 기동 시 import 되는 것들(최상위·re·encodings·json·collections)이며 mtime 이
///    전부 그날 실행 시각이다 — 전 stdlib 선컴파일이라면 200개 넘는 디렉터리여야 한다.
///    즉 "기존 동봉 .pyc 활용"은 성립하지 않아 PYCACHEPREFIX 의 재사용 이점이 사라진다
///    (첫 실행에서 어차피 전부 새로 컴파일한다).
/// ② **기동 대가는 지불 가능한 크기**(동봉 python 실측 · 2026-08-01 · 격리 사본):
///    캐시 적중(PYCACHEPREFIX warm) 대비 매번 재컴파일(DONTWRITEBYTECODE)의 차이는
///    훅 hot path(`import sys,json` · 20회 평균) **13.6ms → 37.5ms (+23.9ms)**,
///    무거운 팩 스크립트급 import 16종(10회 평균) **23.8ms → 88.8ms (+65.0ms)** 였다.
///    자식 대부분이 수백 ms~수십 s 짜리 잡(스케줄·phoenix·게이트)이라 감내 가능하고,
///    **이 손해를 되찾는 올바른 수단은 PYCACHEPREFIX 가 아니라 ※의 빌드타임 선컴파일이다**
///    (그쪽은 캐시 이득과 봉인 안전을 동시에 준다 — 트레이드오프가 아니다).
/// ③ **실패모드가 안전하다**: PYCACHEPREFIX 는 값이 **빈 문자열이면 미설정과 동일**하게
///    취급돼 in-tree 쓰기(=봉인 파손)로 조용히 되돌아간다. 즉 "env 가 어긋나면 사고가
///    그대로 재발"한다. 게다가 캐시 디렉터리라는 새 쓰기 상태·경로 계산을 하나 더 떠안는다
///    (HOME 붕괴 환경까지 따라온다 — hooks/_lib.sh 가 backfill 하는 바로 그 문제).
///    DONTWRITEBYTECODE 는 상태 0 · 경로 0 이고 "안 쓴다"는 한 방향으로만 실패한다
///    (최악 = 매번 재컴파일, 봉인은 절대 안 깨짐). 봉인 파손의 대가가 **앱 실행 불가**라
///    비대칭이 압도적이다.
///
/// ※ 이 상수가 못 덮는 갭과 그 해소(SEAL-2 · 빌드 층위 · **구현 완료**): 이 env 는 **우리가
///   스폰하는** python 만 덮는다. 사용자·에이전트가 번들 python 을 절대경로로 **직접** 부르면
///   env 를 못 타고 `.pyc` 가 번들 안에 쓰인다. 그래서 서명 **전**에
///   `compileall --invalidation-mode unchecked-hash` 로 동봉 런타임 전체(stdlib·site-packages·
///   node-gyp/gyp)를 미리 컴파일해 `.pyc` 를 **서명 대상**으로 넣는다
///   (`scripts/precompile-bundled-python.sh` — prep-mac-runtime.sh·build-macos-signed.sh 가 호출).
///   그러면 ⓐ 어떤 호출 경로에서도 새로 쓸 것이 없고 ⓑ ②의 기동 손해도 사라진다.
///   ★두 층은 대체가 아니라 심층방어다 — 이 env 는 사용자가 팩을 밖으로 꺼내 쓰는 등
///   봉인 밖 경로까지 덮고, SEAL-2 는 env 를 못 타는 직접 호출을 덮는다.
///   기계 확인은 `scripts/verify-gatekeeper-user-path.sh` ⑥-A(SEAL-2)·⑥-B(이 env).
pub const ENV_PY_NO_BYTECODE: &str = "PYTHONDONTWRITEBYTECODE";
/// `ENV_PY_NO_BYTECODE` 의 켜짐 값. CPython 은 **비어 있지 않으면** 참으로 읽는다 —
/// 빈 문자열은 "끔"이므로 반드시 이 상수를 쓴다(빈 값 주입 = 봉인 파손 복귀).
pub const PY_NO_BYTECODE_ON: &str = "1";

/// ★UTF-8 모드 강제(감사 blocker #4 · W-B2): 한국어 Windows 는 콘솔·ANSI 코드페이지가 cp949 라
/// 파이썬 stdio 인코딩·`open()` 기본 인코딩이 cp949 로 잡히고, 부트 체인(`javis_orchestra.py
/// check` 등)이 '✓' 같은 비-cp949 문자를 찍는 순간 UnicodeEncodeError 로 즉사한다(UTF-8 팩
/// 파일을 ANSI 코드페이지로 읽다 UnicodeDecodeError 로 죽는 RC-6 도 같은 뿌리). PYTHONUTF8=1 은
/// PEP 540 UTF-8 모드를 강제해 stdio·open() 두 경로를 함께 봉인한다(mac 실측 재현:
/// `LC_ALL=ko_KR.eucKR python3 -c 'print("✓")'` 즉사 → PYTHONUTF8=1 로 치유 · unix 는 이미
/// UTF-8 로케일이라 무해 no-op). 팩 쪽도 R3(D-IMPL-3)로 orchestra·bootstrap 이 자기 stdio 를
/// `reconfigure(encoding="utf-8")` 보강했지만 그 방패는 **자기 stdio 한정**이다 — 팩 채널
/// 스큐(구팩+신앱)·비보강 스크립트(훅·기타 javis_*)·`open()` 기본 인코딩까지 덮는 이 env 층과는
/// 대체가 아니라 심층방어 관계다.
///
/// pane 스폰(state.rs · RC-6)은 같은 쌍을 literal("PYTHONUTF8","1")로 이미 주입한다 — 이 상수의
/// `spawn_env_pairs` 편입으로 pane 경로엔 **중복 주입**이 생기지만, 두 빌더(portable-pty
/// `CommandBuilder`·std `Command`) 모두 env 를 맵으로 들어 **나중 주입이 이기고**(vendor
/// cmdbuilder.rs `envs: BTreeMap` insert 실측), 양쪽 값이 동일한 "1" 이라 어느 쪽이 이겨도
/// 결과가 같다(무해). literal→상수 단일화는 state.rs 접촉이 필요해 후속 티켓 소관이다
/// (W-B2 는 state.rs 무접촉 제약).
pub const ENV_PY_UTF8: &str = "PYTHONUTF8";
/// `ENV_PY_UTF8` 의 켜짐 값. ★`PY_NO_BYTECODE_ON`("비어 있지 않으면 참")과 값 규약이 다르다 —
/// CPython 은 PYTHONUTF8 을 "1"/"0" 만 유효로 읽고 그 외 비어 있지 않은 값은
/// "Fatal Python error: preconfig_init_utf8_mode: invalid PYTHONUTF8 environment variable value"
/// 로 **파이썬 기동 자체가 죽는다**(실측). 빈 문자열은 미설정 취급(끔). 반드시 이 상수만 쓴다.
pub const PY_UTF8_ON: &str = "1";

/// 동봉 Python 을 **직접** 스폰하는 모든 지점의 단일 팩토리(SEAL-1 · 중복 구현 금지).
/// `std::process::Command::new(python)` 을 이걸로 바꾸기만 하면 `.pyc` 번들 오염이 봉쇄된다.
///
/// 셸을 거쳐 python 이 도는 경로(pane·스케줄 잡·훅)는 이 팩토리를 못 타므로
/// `spawn_env_pairs`(PATH·HOME 과 같은 자리)가 같은 쌍을 얹어 **상속**으로 덮는다 —
/// 두 층이 같은 상수를 소비하므로 규약이 산재하지 않는다.
/// tokio 자식처럼 `std::process::Command` 가 아닌 빌더는
/// `.env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON)` 한 줄로 같은 상수를 소비한다.
pub fn python_command<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.env(ENV_PY_NO_BYTECODE, PY_NO_BYTECODE_ON);
    cmd
}

/// ★SEAL-1 층3 — **프로세스 자기 env 에 한 번 심어 모든 자손이 상속하게 한다**(드리프트 봉인).
///
/// 층1(`python_command`)·층2(`spawn_env_pairs`)는 **우리가 프로그램을 아는** 스폰만 덮는다.
/// 그런데 세 프로세스 패밀리에는 프로그램을 **모르는** 스폰이 남는다 — 대표 둘(실측):
///   · cysd `channels.rs::spawn_bridge` — 사용자 설정 `bridge_cmd` 를 `sh -c`/`cmd /C` 로 실행
///   · cysd `accounts.rs` cmd 어댑터 — 사용자 설정 `cmd` 를 **≥60초 주기로 반복** 실행
/// 여기에 python 이 들어오면 층1·층2 어느 쪽도 닿지 않는다. 특히 두 번째는 반복 스폰이라
/// "한 번만 새면 봉인이 깨진다"는 이 사고의 성질과 최악으로 맞물린다.
///
/// **왜 호출부마다 `.env(...)` 를 더하지 않는가**: 그건 스폰 지점 수에 비례하는 사본이고,
/// 새 스폰이 생기는 순간 또 빠진다(= 이 사고의 원래 기제). 프로세스 env 는 스폰 지점 수와
/// 무관하게 한 번에 닫힌다 — 층1·층2 를 대체하는 게 아니라 **그 아래를 받치는 바닥**이다
/// (층1·층2 는 명시적이라 회귀 핀을 걸 수 있고, 이 층은 빠짐없음을 보장한다).
///
/// ★계약: **스레드가 생기기 전**(각 바이너리 `main` 첫 줄)에만 부른다. `set_var` 는 프로세스
/// 전역 상태라 다른 스레드가 env 를 읽는 중이면 경합한다. 세 진입점이 이 계약을 지킨다 —
/// `cys`(sync main 선두) · `cysd`(sync `main` 이 tokio 런타임을 만들기 **전**) · `cys-app`
/// (tauri Builder 전). 그래서 cysd 의 `#[tokio::main]` 은 `async_main` 으로 내려가 있다.
///
/// 무조건 강제(setdefault 아님): 이 키의 실패 방향은 하나뿐이고(최악 = 매번 재컴파일),
/// 반대 방향의 대가는 **앱 실행 불가**다. 비대칭이 압도적이라 운영자 오프스위치를 두지 않는다.
pub fn seal_python_bytecode_in_process() {
    std::env::set_var(ENV_PY_NO_BYTECODE, PY_NO_BYTECODE_ON);
}

/// ★0.15.3 ROTATE-STALE-ROLE — the identity a SEAT carries in its environment. The owner's GUI is not a seat, but an
/// app started from a seat's shell (and every restart that re-executes it) keeps that seat's identity, and then every
/// `cys-dept` / `javis_org` child it spawns is judged as that seat by the lifecycle gate (measured 2026-12-02: app pid
/// 29128 carried CYS_ROLE=master + CYS_SURFACE_ID=153, a seat no daemon lists any more -> exit 7 on rotate, create,
/// close and purge). The keys are the four identity variables under the three prefixes `env_compat` reads
/// (`CYS_` · `JAVIS_` · `AITERM_`). `CYS_SOCKET` / `CYS_PACK_DIR` are lane addressing, not identity: they stay.
pub const SEAT_IDENTITY_ENV_KEYS: [&str; 12] = [
    "CYS_ROLE",
    "JAVIS_ROLE",
    "AITERM_ROLE",
    "CYS_SURFACE_ID",
    "JAVIS_SURFACE_ID",
    "AITERM_SURFACE_ID",
    "CYS_SURFACE_REF",
    "JAVIS_SURFACE_REF",
    "AITERM_SURFACE_REF",
    "CYS_SEAT_TOKEN",
    "JAVIS_SEAT_TOKEN",
    "AITERM_SEAT_TOKEN",
];

/// Strips the seat identity from ONE child the GUI spawns. Call it BEFORE any explicit `.env(..)` of the call site
/// (a site that sets `CYS_ROLE=cso` or `CYS_SURFACE_ID=<ref>` on purpose keeps that value, because it comes after).
/// The gate in `cys-dept` is not touched: a seat that really is a seat still carries its identity and is judged by the
/// daemon exactly as before; only a process that is NOT a seat stops pretending to be one.
pub fn scrub_seat_identity(cmd: &mut std::process::Command) -> &mut std::process::Command {
    for key in SEAT_IDENTITY_ENV_KEYS {
        cmd.env_remove(key);
    }
    cmd
}

/// What `scrub_seat_identity_in_process` found: whether `CYS_SURFACE_ID` was set (the factory-reset guard needs that
/// fact after the scrub) and how many of the identity keys it removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InheritedSeatIdentity {
    pub surface_id_was_set: bool,
    pub removed: usize,
}

/// Removes the seat identity from THIS process, once, at the very start of `cys-app`'s `main` (same contract and same
/// place as `seal_python_bytecode_in_process`: before any thread exists, `remove_var` is process-global). Everything
/// the app starts afterwards (the daemon it spawns, the setup chains, the buttons) then inherits a clean environment,
/// which is what an app opened from the Dock / Finder has. An OLD app that re-executes a NEW app at update hands the
/// new one its stale environment; the new one cleans itself here. Returns what it found.
pub fn scrub_seat_identity_in_process() -> InheritedSeatIdentity {
    // same reading as the factory-reset guard it feeds: CYS_SURFACE_ID set and not empty = started inside a pane
    let surface_id_was_set = std::env::var_os(ENV_SURFACE_ID).map(|v| !v.is_empty()).unwrap_or(false);
    let mut removed = 0;
    for key in SEAT_IDENTITY_ENV_KEYS {
        if std::env::var_os(key).is_some() {
            std::env::remove_var(key);
            removed += 1;
        }
    }
    InheritedSeatIdentity { surface_id_was_set, removed }
}

// ════════════════════════════════════════════════════════════════════════════
// ★U-7 · 자식 스폰 분리 규약 단일 정의처 (detached spawn convention)
// ════════════════════════════════════════════════════════════════════════════

/// 데몬 autostart 옵트아웃 env 키. **데몬이 낳은 자식 CLI** 는 반드시 이걸 켜야 한다 —
/// 켜지 않으면 그 CLI 가 소켓 연결 실패(데몬 종료 중·소켓 교체 중)를 만났을 때
/// `spawn_detached_daemon` 으로 **라이벌 데몬을 낳는다**(재귀 기동 · 폭주 ①).
pub const ENV_NO_AUTOSTART: &str = "CYS_NO_AUTOSTART";
/// `ENV_NO_AUTOSTART` 의 켜짐 값. 소비측(`cys.rs` autostart 게이트)이 `== "1"` 로 읽으므로
/// 이 상수만 쓴다("true"·"yes" 는 통하지 않는다 — 실측 계약).
pub const NO_AUTOSTART_ON: &str = "1";

/// Windows `CREATE_NEW_PROCESS_GROUP` — 자식을 **새 콘솔 프로세스 그룹**의 루트로 만든다.
/// 부모 콘솔의 Ctrl-C/Ctrl-Break 가 자식에게 전파되지 않는다.
///
/// ★효력 범위(과장 금지 · 2026-08-24 정정): 이 flag 가 막는 것은 **콘솔 컨트롤 이벤트 전파**
/// 하나다. Windows 의 **트리 종료**는 job object(부모가 쥔 job 이 끝나면 자식도 끝난다)와
/// `taskkill /T`(스냅샷의 부모-자식 링크를 따라 내려간다)로 일어나며 **둘 다 프로세스 그룹과
/// 무관**하다 — 즉 "훅이 트리를 죽여도 살아남는다"를 이 flag 로 얻지는 못한다.
/// unix `setsid` 의 **부분** 대응물이라고 읽어야 정확하다(setsid 는 세션·그룹을 실제로 갈라
/// 시그널 전파를 끊는다). 이 비대칭을 지운 채 두 플랫폼을 같은 문장으로 적으면, Windows 에서
/// 보호받고 있다고 **잘못 믿는** 상태가 된다.
#[cfg(windows)]
const WIN_CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
/// Windows `CREATE_NO_WINDOW` — 콘솔 자식에게 새 콘솔 창을 할당하지 않는다.
/// 콘솔 없는 프로세스(cysd·cys-app)가 콘솔 자식을 낳을 때 빈 검은 창이 뜨는 실사고(2026-07-10) 차단.
///
/// ★스폰 규칙(U5 · 0.14.41 · Microsoft conhost `srvinit.cpp`/`IoDispatchers.cpp` 근거):
/// ① 콘솔 없는 cysd·cys-app 이 **직접** 낳는 콘솔 자식(루트)에는 반드시 등급(→ 이 flag)을 건다 —
///    누락은 `spawn_policy_tests::consoleless_spawns_carry_window_policy` 가 적색으로 잡는다.
/// ② 그 아래 자손은 손대지 않는다 — 숨은 콘솔을 물려받아 창이 없다.
/// ③ `DETACHED_PROCESS`·`CREATE_NEW_CONSOLE` 는 어느 층에서도 쓰지 않는다(자손이 매번 새 창을 받는다).
/// ④ ConPTY(pane) 자식에는 **절대 걸지 않는다** — 검은 pane(22ff28f6 · `conpty_children_never_get_create_no_window`).
#[cfg(windows)]
const WIN_CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// **자식 생사 등급** — "이 자식은 부모가 죽을 때 같이 죽어야 하는가"를 스폰 지점마다 명시한다.
///
/// 이 분류가 필요한 이유(실측 · PROBE_RESULTS.md V-c): Claude Code 훅은 잘릴 때
/// **프로세스 그룹/트리 단위로 자식까지 죽인다**. 그리고 `setsid(1)` 은 이 맥에도,
/// Windows 동봉 PortableGit 에도 **없다**(PROBE_RESULTS_WINDOWS.md WIN-6). 즉 분리는
/// 외부 유틸리티가 아니라 **스폰 시점의 flag/pre_exec 로만** 얻을 수 있고,
/// 잘못 분리하면 정반대의 사고(고아 잔존 = 자원 누적)가 난다. 그래서 등급을 강제한다.
///
/// | 등급 | 부모 사망 시 자식 | 회수 책임 |
/// |---|---|---|
/// | `Survivor`     | **살아남아야 한다** | 자기 자신(데몬 flock·수명주기) |
/// | `GroupScoped`  | 시그널로는 안 죽는다 | **원장(ledger)의 명시적 그룹 kill** |
/// | `ConsoleScoped`| unix=시그널 면역 / **Windows=콘솔 Ctrl-C 로 함께 죽는다** | 부모의 `kill_group`(정상 종료 경로) + Windows 콘솔 전파(비정상 종료 경로) |
/// | `Attached`     | **같이 죽어야 한다** | 부모(`wait`/`kill_on_drop`/트리 kill) |
///
/// ★U-7 이동의 정직한 손익(2026-08-24 정정 — 종전 주석의 "값·행동 무변경, 정의처만 이동"은
/// 이 지점에서 **거짓**이었다):
/// · `spawn_detached_daemon`(cys.rs · `Survivor`)의 Windows arm 은 종전 `CREATE_NO_WINDOW`
///   **단독**이었고, 지금은 `CREATE_NEW_PROCESS_GROUP` 이 **새로 걸린다**. 무해한 방향이지만
///   무변경은 아니다.
/// · `state.rs::HideConsole::hide_console`(`Attached` 별칭)은 값·행동 모두 무변경이다
///   (`CREATE_NO_WINDOW` 단독 · unix 무동작).
/// · 그리고 위 `WIN_CREATE_NEW_PROCESS_GROUP` 주석대로, Windows 에서 그 flag 는 **트리 종료
///   (job object · `taskkill /T`)로부터 보호해 주지 않는다.** 등급표의 "부모 사망 시 자식"
///   열은 **unix 기준**으로 읽고, Windows 는 콘솔 Ctrl-C 축만 이 flag 가 다룬다고 읽어라.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildLifetime {
    /// 부모(CLI)가 죽어도 살아남아야 하는 자식. **유일 사례 = `cys` → `cysd` 기동.**
    /// 새 세션(unix)·새 프로세스 그룹(Windows) + 콘솔 없음 + **부모 파이프 무점유**.
    Survivor,
    /// 시그널 그룹에서는 떼되 **원장이 pgid 로 회수**하는 장수 자식(채널 브리지).
    /// 부모 콘솔이 없다는 전제라 Windows 콘솔 창도 숨긴다.
    GroupScoped,
    /// 사용자 콘솔을 **그대로 물려받는** 전경 자식(`cys run -- <명령>`).
    /// unix 는 `setsid` + 부모의 SIGINT/SIGTERM/SIGHUP 핸들러가 `killpg` 로 회수한다.
    /// ★Windows 는 **일부러 분리하지 않는다**: 대응 콘솔 컨트롤 핸들러가 없어서,
    ///   분리하면 CLI 가 Ctrl-C 로 죽는 순간 `kill_group`(= `child.wait()` 이후에만 도달)이
    ///   영영 실행되지 않아 자식이 **영구 고아**로 남는다. 회수 수단을 얻기 전의 분리는
    ///   개선이 아니라 자원 누적이다. `CREATE_NO_WINDOW` 도 금지 — 사용자가 실행을 요청한
    ///   명령의 출력을 가리게 된다.
    ConsoleScoped,
    /// 부모가 `wait`/`kill_on_drop` 으로 붙들고 있는 유계 자식(auto-restore·브리지 재기동·
    /// launch-agent 호출·스케줄 명령). **분리 금지** — 트리 kill 로 함께 죽는 것이 정상 동작이다.
    /// Windows 콘솔 창만 숨긴다. `cysd/state.rs::HideConsole::hide_console` 은 **이 등급의
    /// 별칭**이다(같은 flag · 같은 행동 — 정의처가 둘이던 것을 하나로 접었다).
    Attached,
}

impl ChildLifetime {
    /// 이 등급의 Windows `creation_flags` **완성값** — flag word 의 **유일한 정의처**다.
    ///
    /// `creation_flags` 는 누적이 아니라 **덮어쓰기**라, 한 빌더 체인에서 두 번 얹으면 뒤엣것이
    /// 앞엣것을 통째로 지운다(channels.rs 원주석이 지적한 함정). 등급 하나가 flag word 전체를
    /// 결정하므로 **"등급끼리 섞여 반쪽 flag 가 되는" 조합은 표현할 수 없다.**
    ///
    /// ★남은 위험은 정직하게 적는다: `hide_console()`(= `Attached` 별칭)을 다른 등급 뒤에
    /// 이어 붙이는 **병용**은 타입으로는 여전히 가능하고, 그 순간 앞 등급의 flag 가 조용히
    /// 사라진다(mac/Linux 무증상 · CI 전부 초록). 그 조합은 타입이 아니라 소스 핀
    /// (`spawn_policy_tests::lifetime_grade_and_hide_console_are_never_mixed`)이 막는다 —
    /// "구조적으로 불가능"이 아니라 "기계가 막는다"가 사실이다.
    #[cfg(windows)]
    const fn win_creation_flags(self) -> u32 {
        match self {
            ChildLifetime::Survivor => WIN_CREATE_NEW_PROCESS_GROUP | WIN_CREATE_NO_WINDOW,
            ChildLifetime::GroupScoped => WIN_CREATE_NEW_PROCESS_GROUP | WIN_CREATE_NO_WINDOW,
            ChildLifetime::ConsoleScoped => 0,
            ChildLifetime::Attached => WIN_CREATE_NO_WINDOW,
        }
    }

    /// unix 에서 새 세션(`setsid`)으로 떼어낼 등급인가.
    const fn unix_setsid(self) -> bool {
        matches!(
            self,
            ChildLifetime::Survivor | ChildLifetime::GroupScoped | ChildLifetime::ConsoleScoped
        )
    }

    /// 부모의 stdin/stdout/stderr 를 **물려받지 않게** 할 등급인가.
    /// 분리 자식이 부모 파이프를 쥐고 있으면, 부모가 먼저 끝나도 그 파이프를 읽는 쪽
    /// (`$(cys …)`·CI 러너)이 자식이 죽을 때까지 EOF 를 못 받아 **부모 종료가 지연**된다.
    /// `Survivor` 만 해당 — 나머지는 로그/캡처가 유일한 진단 채널이라 호출부가 정한다
    /// (침묵 고장 클래스를 새로 만들지 않는다).
    const fn detach_stdio(self) -> bool {
        matches!(self, ChildLifetime::Survivor)
    }
}

/// 자식 스폰 규약을 **한 곳에서** 얹는 확장 트레이트. `std::process::Command` 와
/// `tokio::process::Command` 양쪽에 같은 의미로 구현된다(빌더 종류가 규약을 갈라놓지 않는다).
///
/// ★규약: 프로덕션의 모든 자식 스폰은 `pre_exec`/`creation_flags` 를 **직접 부르지 않고**
/// 이 트레이트를 경유한다. 소스 핀 테스트가 우회 스폰을 적색으로 잡는다.
pub trait SpawnPolicy {
    /// 생사 등급에 맞는 세션/그룹 분리 + Windows 콘솔 정책 + (해당 등급이면) 파이프 무점유.
    fn spawn_policy(&mut self, class: ChildLifetime) -> &mut Self;
    /// 이 자식(및 그 자손)이 라이벌 데몬을 autostart 하지 못하게 봉인한다.
    fn no_autostart(&mut self) -> &mut Self;
}

#[cfg(unix)]
enum UnixChildSetup {
    NewSession,
    TerminalSignals,
    #[cfg(target_os = "linux")]
    Landlock(std::os::fd::OwnedFd),
}

#[cfg(unix)]
trait PrepareUnixChild {
    fn prepare(&mut self, setup: UnixChildSetup);
}

// The reviewer stays in the terminal's foreground group. Its parent waits
// for it and ignores the terminal signals that the child must receive.
#[cfg(unix)]
fn attach_reviewer(cmd: &mut std::process::Command) {
    cmd.spawn_policy(ChildLifetime::Attached)
        .prepare(UnixChildSetup::TerminalSignals);
}

#[cfg(target_os = "linux")]
fn restrict_reviewer(cmd: &mut std::process::Command, rules: std::os::fd::OwnedFd) {
    cmd.spawn_policy(ChildLifetime::Attached)
        .prepare(UnixChildSetup::Landlock(rules));
}

macro_rules! impl_spawn_policy {
    ($t:ty) => {
        #[cfg(unix)]
        impl PrepareUnixChild for $t {
            fn prepare(&mut self, setup: UnixChildSetup) {
                // SAFETY: Between fork and exec use only the signal/session
                // primitives and direct kernel calls, with no allocation or locks.
                unsafe {
                    self.pre_exec(move || {
                        match &setup {
                            UnixChildSetup::NewSession => { libc::setsid(); }
                            UnixChildSetup::TerminalSignals => {
                                libc::signal(libc::SIGINT, libc::SIG_DFL);
                                libc::signal(libc::SIGQUIT, libc::SIG_DFL);
                            }
                            #[cfg(target_os = "linux")]
                            UnixChildSetup::Landlock(rules) => {
                                use std::os::fd::AsRawFd;
                                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                                    || libc::syscall(446, rules.as_raw_fd(), 0) != 0
                                {
                                    return Err(std::io::Error::last_os_error());
                                }
                            }
                        }
                        Ok(())
                    });
                }
            }
        }

        impl SpawnPolicy for $t {
            fn spawn_policy(&mut self, class: ChildLifetime) -> &mut Self {
                if class.detach_stdio() {
                    self.stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                }
                #[cfg(unix)]
                {
                    if class.unix_setsid() {
                        self.prepare(UnixChildSetup::NewSession);
                    }
                }
                #[cfg(windows)]
                {
                    let f = class.win_creation_flags();
                    if f != 0 {
                        self.creation_flags(f);
                    }
                }
                self
            }

            fn no_autostart(&mut self) -> &mut Self {
                self.env(ENV_NO_AUTOSTART, NO_AUTOSTART_ON)
            }
        }
    };
}

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;

impl_spawn_policy!(std::process::Command);
impl_spawn_policy!(tokio::process::Command);

/// 이행기 호환: CYS_* 우선 → 구 JAVIS_* → 구 AITERM_* 순 폴백.
pub fn env_compat(primary: &str) -> Option<String> {
    let javis = primary.replacen("CYS_", "JAVIS_", 1);
    let aiterm = primary.replacen("CYS_", "AITERM_", 1);
    [primary, javis.as_str(), aiterm.as_str()]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// 선두 UTF-8 BOM(U+FEFF) **1개**를 벗긴다 — JSON 파일 판독기의 공용 전처리(C3-c · 2026-09-17 3라운드).
///
/// 왜 공용인가: `serde_json` 은 선두 U+FEFF 를 문법 오류로 거부하고, 한국어 Windows 편집기("UTF-8(BOM)")가
/// 저장한 `depts.json`·`dept-catalog.json` 은 BOM 을 단다. 2라운드까지 GUI(src-tauri) 만 벗기고 CLI 판독기
/// (cys.rs drain_verify_targets · run_fleet)는 원문을 그대로 넣어, 같은 파일이 GUI 에는 보이고 CLI 집계·검증에서는
/// 부서가 빠졌다(codex minor). 판독기마다 사본을 두면 다시 갈리므로 구현은 여기 하나다.
///
/// 값 안의 U+FEFF 와 두 번째 이후의 BOM 은 데이터로 보존한다(선두 1개만). 입력이 `&str` 인 것은 의도다 —
/// 무효 UTF-8(cp949 저장)은 `read_to_string` 단계에서 InvalidData 로 걸리며 그 처리는 호출측 정책이다.
pub fn strip_utf8_bom(s: &str) -> &str {
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

/// Wire protocol: one JSON object per line (NDJSON), request/response with id echo.
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

pub fn ok_response(id: &Value, result: Value) -> Value {
    serde_json::json!({"id": id, "ok": true, "result": result})
}

pub fn err_response(id: &Value, code: &str, message: &str) -> Value {
    serde_json::json!({"id": id, "ok": false, "error": {"code": code, "message": message}})
}

/// 접속 소켓 경로 — CYS_SOCKET(레거시 JAVIS_/AITERM_ 포함)이 우선이며, 없으면 기본 경로다.
pub fn socket_path() -> PathBuf {
    if let Some(p) = env_compat(ENV_SOCKET) {
        return PathBuf::from(p);
    }
    default_socket_path()
}

/// 소켓 override 환경변수를 보지 않는 기본 경로(순수 계산).
/// unix 는 ~/.local/state/cys/cys.sock, windows 는 \\.\pipe\cys 규약을 그대로 따른다.
pub fn default_socket_path() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(r"\\.\pipe\cys")
    }
    #[cfg(not(windows))]
    {
        let base = dirs::state_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let dir = if base.ends_with(".local/state") || base.to_string_lossy().contains("state") {
            base.join("cys")
        } else {
            base.join(".local/state/cys")
        };
        dir.join("cys.sock")
    }
}

/// Windows named pipe busy-retry 정책 — CLI(cys)·GUI(cys-app) 클라이언트 공용 **단일 진실**
/// (이원 정의는 정책 변경 시 샷건 서저리). ERROR_PIPE_BUSY(os error 231, "모든 파이프
/// 인스턴스가 사용 중")는 데몬 다운이 아니라 listening 인스턴스 순간 소진(정상 혼잡)이다 —
/// 서버(cysd 리스너 풀)는 accept 직후 인스턴스를 재생성하므로 잠깐 기다리면 열린다.
/// Microsoft 파이프 클라이언트 계약상 busy 는 대기·재시도가 필수(WaitNamedPipe 관례)이며,
/// 재시도 없는 1회 open 은 멀티 노드 동시 RPC 에서 상시 실패한다(2026-07-10 Windows 실사고).
/// 그 외 오류(파이프 부재 ERROR_FILE_NOT_FOUND = 데몬 다운 등)는 **즉시 반환**이 계약이다
/// (autostart 판단은 호출부 몫 — 다운을 대기로 오처리하면 autostart 가 데드라인만큼 늦는다).
///
/// 재시도 리듬: 고정 간격 폴링은 fan-out(앱 기동 daemon_status+pane별 attach+event forwarder
/// 동시 연결)에서 전 클라이언트가 같은 위상으로 충돌한다 — busy 시 ① `wait_named_pipe`
/// (WaitNamedPipeW 커널 대기, `PIPE_BUSY_WAIT_SLICE` 슬라이스)로 인스턴스 가용을 기다리고
/// ② 타임아웃이면 `next_busy_delay`(decorrelated jitter, `PIPE_BUSY_RETRY_INTERVAL` 하한 ·
/// `PIPE_BUSY_BACKOFF_CAP` 상한)로 재개 시점을 분산한다. 총 데드라인(5s)은 유지 — 상향은
/// wedge 감지를 늦춘다. 전 OS에서 컴파일되는 pub 상수·순수 함수라 비-Windows 테스트가
/// 정책 불변을 박제할 수 있다.
pub const PIPE_BUSY_ERROR: i32 = 231;
pub const PIPE_BUSY_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);
pub const PIPE_BUSY_RETRY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);
/// busy 1회당 WaitNamedPipeW 커널 대기 슬라이스 — 데드라인(5s)보다 충분히 짧아 슬라이스
/// 사이마다 open 재판정(비-busy 오류 즉시 반환 계약)이 돈다.
pub const PIPE_BUSY_WAIT_SLICE: std::time::Duration = std::time::Duration::from_millis(250);
/// jitter 백오프 상한 — 상한 없는 지수 증가는 데드라인 내 재시도 횟수를 고갈시킨다.
pub const PIPE_BUSY_BACKOFF_CAP: std::time::Duration = std::time::Duration::from_millis(200);

/// busy 백오프의 다음 대기 시간(순수 · decorrelated jitter): `[RETRY_INTERVAL, min(prev*3, CAP)]`
/// 구간을 rand01(∈[0,1])로 샘플한다. 이전 대기와 탈상관돼 fan-out 동시 재시도의 위상 충돌을
/// 깬다. 어떤 입력(0·NaN·범위 밖 rand01 포함)에도 결과는 [RETRY_INTERVAL, BACKOFF_CAP] 안 —
/// 0 반환은 busy spin, 과대 반환은 데드라인 낭비라 양쪽 다 클램프가 계약이다.
pub fn next_busy_delay(prev: std::time::Duration, rand01: f64) -> std::time::Duration {
    let r = if rand01.is_finite() {
        rand01.clamp(0.0, 1.0)
    } else {
        0.0 // 오염 난수는 하한(즉시 재시도 리듬)으로 — 대기 자체는 항상 성립.
    };
    let hi = prev
        .saturating_mul(3)
        .clamp(PIPE_BUSY_RETRY_INTERVAL, PIPE_BUSY_BACKOFF_CAP);
    let span = hi - PIPE_BUSY_RETRY_INTERVAL; // hi ≥ 하한이 클램프로 보장됨.
    PIPE_BUSY_RETRY_INTERVAL + std::time::Duration::from_secs_f64(span.as_secs_f64() * r)
}

// ══════════════════════════════════════════════════════════════════════════════
// 상태 JSON 원자 쓰기 — python `javis_lock.atomic_write_json` 파리티 (명세 v2.1 **A13**)
// ══════════════════════════════════════════════════════════════════════════════
//
// ★왜 `pack::write_atomic_mode` 를 쓰지 않는가(두 벌인 이유):
//   그쪽 tmp 이름은 `.{fname}.tmp.{pid}` 로 **pid 당 하나로 고정**이다. 같은 pid 안에서 두
//   task 가 같은 파일을 쓰면 서로의 tmp 를 파손한다 — python 이 주석으로 못박은 바로 그 실패
//   모드다("고정 `.tmp` 이름을 쓰면 동시 writer가 서로의 임시 파일을 파손"). 데몬은 연결별
//   tokio task 로 병행하므로 이 축에서는 **호출마다 유일한** 이름이 필요하다. 그쪽은 설치
//   경로용(fsync + unix mode)이고 이쪽은 상태 파일용(무 fsync + 유일 tmp)이라 목적도 갈린다.
//
// ★재시도를 넣지 않는 이유(A13 · 실측으로 확정): python 정본은 재시도를 **위험해서 기각**했다
//   — `javis_bootstrap._Log._persist` 원문: "쓰기 재시도 루프: 공유 위반은 수 초 지속될 수
//   있고 부트 경로의 동기 재시도는 **싱글플라이트 락 보유 연장(치명 앵커 ③)** 이다. 어차피
//   다음 단계의 write 가 곧 같은 내용을 다시 시도한다(유실 없음)". 명세 초안의 '5회 백오프'는
//   오기였고 master 가 A13 으로 정정했다.
//
// ★실패 계수·미러 1줄은 **호출부** 몫이다(python 도 `_Log._persist` 가 진다) — 이 함수는
//   `io::Result` 를 정직하게 돌려주기만 한다. 계수를 여기 넣으면 "어느 파일의 실패인지"를
//   잃고, 호출부마다 다른 누적 정책이 필요해진다.

/// 상태 JSON 을 원자적으로 쓴다 — python `javis_lock.atomic_write_json` 과 **바이트 동일**.
///
/// 바이트 계약: `indent=1`(공백 **한 칸**) · `ensure_ascii=false`(한글 그대로) · **말미 개행**.
/// 세 가지가 다 맞아야 두 구현이 같은 파일을 낳는다 — 하나라도 갈리면 골든 대조가 깨진다.
///
/// tmp 이름은 `.tmp-<basename>-<rand>` 로 **호출마다 유일**하며(python `mkstemp` 동형 · pid 를
/// 넣지 않는다), 성공하면 rename 으로 사라지고 실패하면 `finally` 자리에서 **자기 것만** 지운다
/// (남의 tmp 를 pid 로 스캔해 지우지 않는다 — 남의 진행 중 쓰기를 파손하는 경로다).
///
/// ## ★키 순서 — 골든 대조를 하려면 **타입 구조체**로 넘겨라 (실측으로 확정)
/// `serde_json` 은 `preserve_order` 없이 빌드돼 있어 [`serde_json::Value`] 의 객체가 내부적으로
/// `BTreeMap` 이다 — 즉 **키가 알파벳순으로 정렬돼** 나간다. python `json.dump` 는 **삽입
/// 순서**를 보존하므로, 같은 내용을 `Value` 로 넘기면 들여쓰기·escape 는 같은데 **키 순서만
/// 갈린다**(실측: `{"result","n","t"}` → Rust `n,result,t` / python `result,n,t`).
///
/// 그래서 이 함수는 `T: Serialize` 로 **제네릭**이다. serde 는 구조체를 **필드 선언 순서**로
/// 직렬화하므로, python 과 같은 순서로 필드를 선언한 구조체를 넘기면 바이트가 정확히 같아진다
/// (`LedgerRecord` 가 이미 그 방식이다). boot-last 골든 writer(B4-4)도 반드시 구조체여야 한다.
///
/// `preserve_order` 피처를 켜지 않는 이유: 크레이트 **전역**이라 데몬 프로토콜 JSON 의 키 순서
/// 까지 바꾼다 — 폭발 반경이 이 축의 이득보다 크다.
pub fn atomic_write_json<T>(path: &Path, value: &T) -> std::io::Result<()>
where
    T: serde::Serialize + ?Sized,
{
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    value
        .serialize(&mut ser)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    buf.push(b'\n');
    atomic_write_bytes(path, &buf)
}

/// [`atomic_write_json`] 의 바이트 절반 — 같은 tmp·rename 규약을 쓰는 비-JSON 소비자용.
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "파일명 없음"))?;

    // mkstemp 동형 — `create_new`(O_EXCL)가 커널 수준 유일성을 보증한다(house 관행:
    // `boot_supervisor::insert_intent_exclusive`). 충돌하면 다음 후보로 넘어간다.
    let mut last_err: Option<std::io::Error> = None;
    for _ in 0..TMP_NAME_TRIES {
        let tmp = tmp_path_for(dir, base);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o644); // python `atomic_write_bytes` 의 mode=0o644 와 같다
        }
        let mut f = match opts.open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = Some(e);
                continue; // 이름 충돌뿐 — 다른 후보로(이것은 '재시도'가 아니라 이름 뽑기다)
            }
            Err(e) => return Err(e),
        };
        // 여기서부터는 tmp 가 **내 것**이다 — 어느 경로로 빠져나가든 내가 치운다.
        let res = f.write_all(data).and_then(|_| {
            drop(f); // Windows: 열려 있는 핸들이 있으면 rename 이 공유위반으로 막힌다
            // `std::fs::rename` 은 Windows 에서 MoveFileEx REPLACE_EXISTING 의미다(대상 덮어씀).
            std::fs::rename(&tmp, path)
        });
        return match res {
            Ok(()) => Ok(()),
            Err(e) => {
                // ★자기 것만 지운다. 재시도하지 않는다(A13) — 실패는 호출부가 계수·보고한다.
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        };
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::AlreadyExists, "tmp 이름을 얻지 못했다")
    }))
}

/// tmp 이름 후보 수 — 이름 **충돌**에만 쓰이며 쓰기 실패 재시도가 아니다(A13: 재시도 0).
const TMP_NAME_TRIES: usize = 16;

/// tmp **경로**를 만든다 — 호출마다 다른 이름이어야 한다.
///
/// 이름 구성을 따로 뽑은 이유(mutation A-M3 이 드러낸 사각): `tmp_suffix()` 만 시험하면
/// "난수는 유일한데 쓰기 경로가 그것을 **안 쓰는**" 변이를 못 잡는다. 성공 경로는 tmp 를
/// rename 으로 지우므로 이름을 사후에 관측할 수도 없다. 그래서 **구성 함수 자체**를 박는다.
fn tmp_path_for(dir: &Path, base: &str) -> PathBuf {
    dir.join(format!(".tmp-{base}-{}", tmp_suffix()))
}

/// tmp 이름의 난수 꼬리(python `mkstemp` 의 무작위 부분 대응).
/// 암호학적 품질 불요 — 같은 디렉터리 안에서 **동시 writer 끼리 갈리기만** 하면 된다.
fn tmp_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // pid 를 **이름에 넣지 않는다**(A13) — 그러나 프로세스 간 충돌을 줄이려 섞기에는 쓴다.
    let mixed = nanos
        .wrapping_mul(6364136223846793005)
        .wrapping_add(seq.wrapping_mul(1442695040888963407))
        .wrapping_add(std::process::id() as u64);
    format!("{mixed:016x}")
}

/// jitter 전용 저비용 난수(∈[0,1)) — 암호학적 품질 불요(토큰 생성 금지, 위상 분산 전용).
/// 시계 나노초 + pid 해시라 프로세스·호출 간 위상이 갈린다.
pub fn rand01_cheap() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0) as u64;
    let mixed = nanos
        .wrapping_mul(6364136223846793005)
        .wrapping_add(std::process::id() as u64);
    (mixed % 1_000_000) as f64 / 1_000_000.0
}

/// WaitNamedPipeW 래퍼 — busy 파이프의 인스턴스 가용을 커널에서 기다린다(폴링 아님).
/// true = 인스턴스 가용(즉시 open 재시도 가치), false = 타임아웃·오류(파이프 소멸 포함).
/// 최종 판정자는 언제나 다음 open 이다 — 여기 false 를 다운 판정으로 쓰지 않는다.
#[cfg(windows)]
pub fn wait_named_pipe(path: &Path, timeout: std::time::Duration) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // 0 은 NMPWAIT_USE_DEFAULT_WAIT(서버 기본값) 의미라 최소 1ms 로 못박는다.
    let ms = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    unsafe { windows_sys::Win32::System::Pipes::WaitNamedPipeW(wide.as_ptr(), ms) != 0 }
}

/// 타이핑 가드 거부의 **에러 코드·메시지 단일 소스**(T-0147-6).
///
/// 생산자 = `cysd` handlers(`surface.send_text`·`surface.send_key`), 소비자 = `cys` 클라이언트의
/// 주입 경로. 클라이언트는 와이어에서 `error.message` 를 받으므로(`rpc_roundtrip`) 이 문구가 곧 판정
/// 근거다 — **양쪽이 리터럴을 따로 들고 있으면** 문구를 다듬는 순간 소비자의 `--queued` 폴백이
/// 조용히 죽는다(RC1 문자열 계약 드리프트). 그래서 상수로 못박고 양쪽이 이것만 쓴다.
pub const ERR_TYPING_GUARD: &str = "typing_guard";
pub const MSG_TYPING_GUARD: &str = "human is typing in this pane; retry later or use --queued";
/// ★(B-360) Error code of a direct agent write the writer journal refused (zero bytes). Producer = cysd handlers
/// (`journal_barrier_verdict`), consumers = the `cys` launch-agent / node-recover dispositions, which must keep the
/// seat instead of closing or reclaiming it. Must never contain the typing-guard strings above (that would turn it
/// into a `--queued` fallback).
pub const ERR_JOURNAL_UNAVAILABLE: &str = "journal_unavailable";
/// ★(B-360 R2) Error code of a direct agent write whose OUTCOME IS UNKNOWN: the seat's writer had not reached it within
/// the barrier budget, so it is still queued and may yet be typed (or still be refused). NOT safe to retry - a retry can
/// type it twice. Producer = cysd handlers (`journal_barrier_verdict`); consumers = `cys` `exit_for_error` (the exit code
/// of `run()` and `run_reinject`), the launch-agent arm (pane kept), node-recover's fold (non-destructive rc 79) and
/// `cycle_agent_exit`. Like the code above, it must never contain the typing-guard strings.
pub const ERR_WRITE_OUTCOME_UNKNOWN: &str = "write_outcome_unknown";
/// ★(0.14.56 · P1 D9) Error code of a key or control-only text refused at receipt on a master/CEO composer (zero bytes):
/// an untokened Return from a caller that is not the seat's creator-before-first-turn, or text with no printable byte.
/// Producer = cysd handlers (the D9 arms of `surface.send_text` / `surface.send_key`); consumers = `cys` node-recover's
/// fold (non-destructive rc 79) and restore's in-seat arm (seat kept, no fresh fallback). Must never contain the
/// typing-guard strings (that would turn it into a `--queued` fallback).
pub const ERR_COMPOSER_KEY_DENIED: &str = "composer_key_denied";
/// 직접 send 초안 거부의 사유 태그 — 기존 타이핑 가드 메시지 접두 뒤에 붙인다.
pub const DRAFT_GATE_TAG: &str = "draft_gate";
/// ★(0.14.43 · C5 · RQFIX I-8) 유령 계수 처방 — 데몬이 직접 send 거부 응답·강제 배달 거부 문구의 **맨 끝**에 덧붙이고(앞 문구·접두·태그의 위치·바이트는 불변),
/// `cys` CLI 가 `--queued` 폴백 안내 뒤에 같은 문자열로 stderr 처방 줄을 찍는다. 두 크레이트가 **이 한 정의처**만 쓴다(리터럴을 따로 들면 문구를 다듬는 순간
/// CLI 의 처방 줄이 조용히 죽는다 — 위 `MSG_TYPING_GUARD` 와 같은 RC1 계약). 사람이 하는 일이다(기계가 Ctrl-U 를 보내는 경로는 없다).
pub const GHOST_CTRL_U_SUFFIX: &str = " — 입력줄이 비어 보이면 유령 계수다: 그 창에서 사람이 Ctrl-U 한 번";
/// D-12 CancelKey(원시 Ctrl-U/Ctrl-C) 거부 문구 — `MSG_TYPING_GUARD` 와 달리 `--queued` 를
/// 안내하지 않는다: 취소 키는 텍스트 큐에 실을 수 없어(send_key queued 는 Return/Enter 한정)
/// 그 처방은 존재하지 않는 경로를 가리킨다(수정 라운드 3 · 감사 minor). 코드는 `ERR_TYPING_GUARD` 를 유지한다.
pub const MSG_DRAFT_GATE_CANCEL_KEY: &str =
    "human draft in this pane; cancel key refused (it would erase the draft) — wait for the human or let them clear the line";

/// ★(0.14.42 · S21-SETTLE) 직접 send D-12 거부의 **정착 증명** 태그 — 거부 문구 끝에 ` [settle:<ms>]` 로 붙는다.
///
/// 뜻: "이 거부의 원인은 진행 중인 **기계 제출**(writer 에 넘긴 제출 CR · 방금 쓴 CR 의 분리 창 · 짝 Return 을
/// 기다리는 새 기계 본문)이고, 약 `<ms>` 뒤 줄이 빈다". 데몬은 쓰기 0 이 확정된 명시 거부(원장·PTY 인계보다 앞 ·
/// 또는 input_gate 안 쓰기 전)에만 붙인다. 사람 초안·모달·타이핑 가드에는 붙이지 않는다.
/// 신 CLI(`cys send`)는 이 태그가 있을 때만 예산 안에서 같은 본문을 다시 보내고, 없으면 종전처럼 곧바로
/// `--queued` 로 1회 전환한다. 구 CLI 는 거부 문구를 `contains(MSG_TYPING_GUARD)` 로만 보므로 종전 폴백 그대로다.
/// 생산자(cysd handlers)와 소비자(cys)가 이 상수·아래 두 함수만 쓴다(문자열 계약 드리프트 방지 — RC1).
pub const SEND_SETTLE_TAG: &str = "settle";

/// 정착 증명 접미(` [settle:<ms>]`) — 생산자 단일 정의처.
pub fn send_settle_suffix(hint_ms: u64) -> String {
    format!(" [{SEND_SETTLE_TAG}:{hint_ms}]")
}

/// 거부 문구에서 정착 힌트(ms)를 읽는다(순수 · 소비자 단일 정의처). D-12 태그(`[draft_gate:…]`)와 정착 태그가
/// **둘 다** 있을 때만 `Some` — 그 밖의 거부(전송 오류·ACL·큐 만석·태그 없는 타이핑 가드)는 `None`(재시도 0회).
pub fn send_settle_hint_ms(msg: &str) -> Option<u64> {
    if !msg.contains(&format!("[{DRAFT_GATE_TAG}:")) {
        return None;
    }
    let key = format!("[{SEND_SETTLE_TAG}:");
    let rest = &msg[msg.rfind(&key)? + key.len()..];
    rest[..rest.find(']')?].trim().parse().ok()
}

/// 정착 재시도·증명 끔 스위치 값인가(순수) — `0`·`false`·`off`(대소문자·앞뒤 공백 무시). 데몬·CLI 공용
/// (env `CYS_SEND_SETTLE`). 결측·그 밖의 값은 켬이다.
pub fn send_settle_env_off(v: Option<&str>) -> bool {
    v.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
}

/// `cys boot` 가 **무스폰 skip**(다른 boot 가 락 보유)을 낼 때의 종료코드 — EX_TEMPFAIL(75).
///
/// ★(T-0147-7 W4 · G11·하드 제약 6-⑧) bare exit 계약: **0 = Fatal 없음(Degrade-only 포함) ·
/// 1 = Fatal 실패(mandatory 역할의 failed·missing) · 75 = busy(무스폰)**.
/// 구계약에서 busy 는 0(성공)이었고, 그래서 소비부가 '팀을 세웠다'로 읽어 1회성 CEO 티켓을
/// **무스폰 상태로 소각**했다(G11). 반대로 1(Fatal)로 접으면 정상적인 훅↔GUI 중첩 부트마다
/// '팀 기동 실패' 위경보가 난다(P3-B16 부류) — 그래서 **별도 값**이다.
/// 75 는 sysexits.h EX_TEMPFAIL 로, clap 사용오류(2)·EX_USAGE(64)·부트 게이트 exit 공간(3~11)과
/// 겹치지 않는다.
///
/// **왜 lib 상수인가**: 생산자(`cys.rs::run_boot`)와 소비자(GUI `cys-app`)가 다른 크레이트이고,
/// 파이썬 소비자(`javis_bootstrap.CYS_BOOT_EXIT_BUSY`)까지 셋이다. 값을 세 곳에 적으면 그것이
/// RC1(다중 구현) 의 새 인스턴스다 — 검체 `H-EXIT-2` 가 3자 파리티를 기계 대조한다.
pub const EXIT_BOOT_BUSY: i32 = 75;

// ─────────────────────────────────────────────────────────────────────────────
// ★(U-10) 좌석 **제4 등급** `gate_pending` 축 — 스키마 자리 + 롤백 킬스위치(단일 지점)
// ─────────────────────────────────────────────────────────────────────────────
//
// **무엇인가**: "프로세스는 살아 있으나 첫기동 관문(테마·로그인방식·OAuth·폴더신뢰·면책·
// 새기능안내)에 갇혀 입력을 받을 수 없는 좌석". 종전 3등급(AwakeConfirmed / AlivePresumed /
// Absent + 판정불가 Unknown)에는 이 사실을 담을 자리가 없어서, 관문에 갇힌 좌석이
// `agent_alive == true` 하나로 `AlivePresumed` 가 되고 `run_boot` 이 그것을
// **"이미 가동 중 — 건너뜀"(already_alive)** 으로 접었다. 그 상태로 U-11(readiness 실패 시
// close 대신 보류)을 착지시키면 **관문에 갇힌 팀 전체가 "정상 가동 중" 으로 집계**된다.
//
// **이 단위(U-10)의 범위 — additive 만**: 자리(스키마 키·등급 변형·미러 상수)를 만들고,
// 그 등급을 '충족' 에서 제외해야 하는 소비처를 **전수 동시 정합**시킨다.
// **생산자는 이 단위에 없다** — 값은 항상 `null`(미도입) 이고, 생산은 U-11/U-13 이 한다.
// 그래서 구 데몬 ↔ 신 CLI, 신 데몬 ↔ 구 CLI 어느 혼재에서도 거동이 오늘과 같다.
//
// **`null` 규약(래치 '부재≠부정' 과 동형)**: 키 부재·`null` 은 "관문에 갇히지 **않았다**" 가
// 아니라 **'이 축에 대해 말할 것이 없음'**(구 데몬 = 축 미도입)이다. 소비자는 그 경우
// 이 항을 **통째로 생략**하고 종전 판정으로 흘러야 한다. 반대로 읽으면(= null 을 부정으로)
// 새 사망 경로가 열린다.
//
// **형(型) 규약**: 값은 `null` 또는 **object**(`{"gate": …, "since": …}`) 둘 중 하나다.
// object 가 아닌 non-null(스큐·손상)은 **무신호로 접는다**(fail-open → 종전 동작). 여기서
// 'gated' 로 접으면 판정불가가 미충족을 만들어 부트 재시도 라이브락(A1 클래스)이 된다 —
// 이 축의 fail-open 방향은 "오늘보다 나빠지지 않는다" 로 고정한다.

/// `gate_pending` 축 **롤백 킬스위치**의 env 이름(단일 지점 · 기본 = 축 노출).
///
/// `CYS_GATE_PENDING=0` 이면 데몬은 이 키를 항상 `null` 로 직렬화하고 CLI·팩은 이 축을
/// 읽지 않는다 → 전 소비자가 **종전 3등급 판정으로 즉시 복귀**한다. 생산자가 붙는
/// U-11/U-13 이후에도 이 스위치 하나로 축 전체를 무장해제할 수 있어야 한다(그것이 이
/// 스위치의 존재 이유다 — 관문 문면 오탐 1건이 팀 전체를 미충족으로 만드는 사고의 탈출구).
/// python 미러: `javis_boot_node.gate_pending_axis_enabled()`(같은 이름·같은 극성 ·
/// **같은 3스위치 접기** — 마스터 `CYS_BOOT_GATES=0` · 강등 `CYS_GATE_PENDING_CLOSE=1` ·
/// 축 `CYS_GATE_PENDING=0` 어느 하나로도 꺼진다. 두 언어의 동형성은 헬스 검체가 기계 대조).
pub const ENV_GATE_PENDING: &str = "CYS_GATE_PENDING";

/// `gate_pending` 축의 **wire 키 이름 정본** — `surface.list` · `org.status` · `topology.json`
/// · python 미러가 **같은 키·같은 의미**로 쓴다(동형성 핀이 기계 대조).
pub const GATE_PENDING_KEY: &str = "gate_pending";

/// 축이 **실제로 노출되는가** — 데몬 직렬화 지점(`state.rs::gate_pending_wire`)과 전 Rust
/// 소비처의 단일 술어(**부작용 있음** — env 3회 판독). 규약은 순수 코어
/// [`gate_pending_axis_effective_from`].
///
/// ★(BLOCK-3 잔여분 수리 · 2026-08-24) 종전 이 함수는 `CYS_GATE_PENDING` **하나만** 읽었다.
/// 그래서 마스터 스위치(`CYS_BOOT_GATES=0`)를 눌러도 **데몬에는 닿지 않아** 이미 실린
/// gate_pending 표식이 TTL(30분)까지 계속 직렬화됐다 — CLI 는 종전 판정으로 돌아갔는데
/// 데몬은 여전히 좌석을 보류로 내보내는 **반쪽 롤백**이고, 그 조합이 정확히 BLOCK-4 가
/// 없앤 "관측은 하는데 귀결은 없는" 상태다. 사고 순간에 쥐는 손잡이 하나가 데몬까지 닿아야
/// '되돌렸다'가 참이 된다.
pub fn gate_pending_axis_enabled() -> bool {
    gate_pending_axis_effective_from(
        std::env::var(ENV_BOOT_GATES).ok().as_deref(),
        std::env::var(ENV_GATE_PENDING_CLOSE).ok().as_deref(),
        std::env::var(ENV_GATE_PENDING).ok().as_deref(),
    )
}

/// 축 노출 판정의 **순수 코어** — 세 스위치의 접기.
///
/// 규약: **축 노출 ⟺ 보류 장치가 켜져 있다.** 마스터(`CYS_BOOT_GATES=0`)·강등
/// (`CYS_GATE_PENDING_CLOSE=1`)·축(`CYS_GATE_PENDING=0`) 어느 하나를 눌러도 **동시에** 꺼진다.
/// ★불변식은 여기서 다시 쓰지 않고 [`gate_axes_from`] 의 산출값을 뒤집어 쓴다 — 조건을 두 벌로
/// 적는 순간 한 벌만 고쳐지고, 그 갈라짐이 이 저장소가 반복해서 맞은 사본 드리프트다.
/// (판정 축 노브들은 이 축과 무관하므로 `None` 을 먹인다 — `gate_pending_close` 는 그것들에
/// 의존하지 않는다. U-17 이 축을 하나 더 얹었어도 같다: 축 노브는 자기 축만 끈다.)
pub fn gate_pending_axis_effective_from(
    master_env: Option<&str>,
    close_env: Option<&str>,
    axis_env: Option<&str>,
) -> bool {
    !gate_axes_from(master_env, None, None, None, close_env, axis_env, None, None).gate_pending_close
}

/// **축 노브 하나만** 보는 순수 코어 — `"0"` 만 끈다.
///
/// ★이것은 축 술어가 아니다(그것은 [`gate_pending_axis_effective_from`]). 여기는 노브 한 개의
/// 판독 규약이고, 마스터·강등 스위치와의 합류는 [`gate_axes_from`] 이 소유한다.
///
/// ★극성이 왜 '기본 켜짐 · "0" 만 끔' 인가: 이 단위에서 축이 켜져 있어도 **생산자가 없어
/// 값은 항상 null** 이므로 기본값이 곧 종전 동작이다. 반대로 '기본 꺼짐 + "1" 로 켬' 으로
/// 두면 U-11 착지 시 켜는 것을 잊는 순간 보류 좌석이 다시 `already_alive` 로 접힌다 —
/// 잊어서 위험해지는 방향이 아니라 **잊어도 오늘과 같은** 방향으로 배치한다.
/// `"false"`·`"off"`·빈 값 같은 느슨한 falsy 는 끄지 않는다(형제 게이트와 같은 엄격 비교 —
/// 오타로 안전장치가 조용히 꺼지는 사고 방지).
pub fn gate_pending_axis_enabled_from(env_val: Option<&str>) -> bool {
    env_val != Some("0")
}

/// wire 값(`null` | object) → **관문 보류인가**. 전 Rust 소비처의 단일 술어(**부작용 있음** —
/// 킬스위치 env 판독). 판정 규약 자체는 순수 코어 `gate_pending_from_wire_with` 에 있다.
pub fn gate_pending_from_wire(v: &Value) -> bool {
    gate_pending_from_wire_with(gate_pending_axis_enabled(), v)
}

/// 관문 보류 술어의 **순수 코어** — 킬스위치 상태와 wire 값만 받아 판정한다.
///
/// 계약: `enabled ∧ object` → 보류(true) · 그 밖(off · null · 키 부재 · 비 object) →
/// **무신호**(false = 종전 판정으로 흐름).
/// ★비 object non-null(스큐·손상)을 'gated' 로 접지 않는 이유: 판정불가를 미충족으로 만들면
/// 부트가 영원히 재시도하는 라이브락(A1 클래스)이 된다. 이 축의 fail-open 방향은
/// **"오늘보다 나빠지지 않는다"** 로 고정한다.
pub fn gate_pending_from_wire_with(enabled: bool, v: &Value) -> bool {
    enabled && v.is_object()
}

// ─────────────────────────────────────────────────────────────────────────────
// ★(U-11) readiness 실패 귀결의 재정의 — 만료 규약 · 롤백 킬스위치 · 종료코드
// ─────────────────────────────────────────────────────────────────────────────
//
// U-10 이 좌석 **자리**(제4 등급)를 만들었고, 여기서 그 자리에 값이 실린다. 값이 실리는 순간
// 세 가지가 **동시에** 정해져야 한다 — 그렇지 않으면 새 사망 경로·라이브락이 열린다:
//   ① **만료**: 보류 표식은 사람이 관문을 통과시켜도 저절로 사라지지 않는다. 지우는 계약이
//      없으면 좌석이 영원히 미충족 → `check` 영구 실패 → 부트 라이브락(A1 클래스)이다.
//      U-10 이 이 규약을 **명시적으로 U-11 에 인계**했다(state.rs `gate_pending` 필드 doc).
//   ② **롤백**: 보류는 '닫지 않는다' 는 결정이다. 그 결정이 틀린 기계에서 좌석이 고이면
//      env 하나로 **종전(무조건 close)** 으로 돌아갈 수 있어야 한다.
//   ③ **종료코드**: 보류는 성공(0)도 실패(1)도 아니다. 둘 중 하나로 접으면 소비부가
//      '팀을 세웠다' 또는 '기동이 깨졌다' 로 오독한다(G11 계열의 의미 융합).

/// 관문 보류 표식의 **수명 상한**(초). 이 나이를 넘긴 표식은 데몬의 단일 직렬화 지점
/// (`Surface::gate_pending_wire`)에서 **null 로 접힌다** = 전 소비자가 종전 판정으로 복귀한다.
///
/// ★왜 만료가 **필수**인가: 표식을 지우는 유일한 능동 경로는 "그 좌석에서 readiness 가 다시
/// 확정될 때"인데, 보류 좌석은 `run_boot` 이 **관측만 하고 건너뛰므로**(U-10) 재확정 기회가
/// 오지 않는다. 사람이 화면에서 관문을 통과시켜도 표식만 남아 좌석이 영구 미충족이 된다 —
/// 그 자체가 부트 라이브락이다. 만료는 그 라이브락의 **상한**이다.
///
/// ★왜 이 방향이 안전한가: 만료의 귀결은 "축이 없던 것처럼 = **정확히 오늘의 동작**" 이다
/// (관문 좌석이 다시 `AlivePresumed` → `already_alive`). 즉 만료는 새 위험을 만들지 않고
/// 관측을 잃을 뿐이다. 반대 방향(무기한 보류)만이 새 고장을 만든다.
///
/// ★값 30분: 사람이 pane 을 보고 관문 한 번을 통과시키는 현실적 창. 짧으면 관측이 일찍
/// 사라지고(=오늘로 복귀), 길면 라이브락 상한이 길어진다. **새 leaf 다** — 기존 예산 leaf
/// (`BUDGET_*` · `javis_budget.LEAF_FLOORS`)는 어느 것도 건드리지 않는다.
pub const GATE_PENDING_TTL_SECS: f64 = 1800.0;

/// ★★M2 수리(2026-08-24 자기성찰 3회전) — TTL 만료 좌석의 **`gate` 라벨 정본**.
///
/// ## 무엇이 틀렸었는가 — 만료가 '침묵 복귀' 였다
///
/// 위 doc 이 만료를 정당화한 근거는 "보류 좌석은 `run_boot` 이 관측만 하고 건너뛰므로 재확정
/// 기회가 오지 않는다 → 무기한 보류는 부트 라이브락" 이었다. 그 전제는 참이었지만, 만료의 귀결
/// ("축이 없던 것처럼 = 정확히 오늘의 동작")이 **안전하지 않다**는 것이 실측으로 드러났다:
/// 표식이 null 로 접히면 그 좌석은 `alive_presumed` 로 떨어지고 `javis_orchestra.py check` 가
/// 그것을 **충족으로 세어 exit 0 = READY** 를 낸다. 즉 **절대지침이 한 번도 주입되지 않은
/// 좌석이 30분 뒤 초록으로 집계된다** — 근본원인 R1 이 타이머로 재발한다.
///
/// ## 무엇을 하는가
///
/// 만료는 표식을 지우지 않고 **사유를 바꾼다**. wire 술어(`gate_pending_from_wire` = "object 인가")
/// 는 그대로 참이므로 소비부는 계속 **미충족**으로 읽고, `gate` 라벨이 `gate_pending_stale` 로
/// 바뀌어 "오래된 보류다(사람 조치가 30분 넘게 없었다)" 를 진단이 구별할 수 있다.
///
/// 라이브락 우려는 M2 의 **재관측 경로**(`cys.rs::gate_pending_reobserve`)가 받는다 —
/// `cys boot` 이 스폰 0 으로 관문 통과를 확인하면 `clear_gate_pending` 이 표식을 지운다.
/// 즉 해소의 능동 경로가 실재하므로, 만료가 침묵으로 풀어 줄 이유가 사라졌다.
pub const GATE_PENDING_STALE_GATE: &str = "gate_pending_stale";

/// 표식이 아직 유효한가 — **순수 코어**(시계·env 비의존, 진리표 테스트 대상).
///
/// 계약: `since` 가 미래거나(시계 되돌림·스큐) NaN 이면 **유효**로 본다. 판정불가를 만료로
/// 접으면 관측이 조용히 사라지고, 그 방향의 실수는 "보류를 already_alive 로 되돌리는" 것 —
/// 이 단위가 없애려는 바로 그 상태다. 반대로 유효로 두면 최악이 TTL 만큼의 지연이다.
pub fn gate_pending_fresh(since: f64, now: f64, ttl: f64) -> bool {
    let age = now - since;
    !(age.is_finite() && age > ttl)
}

/// 보류 귀결의 **롤백 킬스위치** env 이름(단일 지점).
///
/// `CYS_GATE_PENDING_CLOSE=1` 이면 `GatePending` 판정을 **`LaunchFailed` 로 강등**한다 →
/// 좌석은 종전처럼 즉시 close 되고, 표식도 실리지 않는다(= 이 단위 착지 이전과 동일).
/// 강등은 CLI 의 **판정 반환 지점 한 곳**에서만 일어난다(호출부 3곳이 각자 분기하면 그 순간
/// 롤백이 3지점이 되고, 한 곳이라도 빠지면 롤백이 거짓말이 된다).
pub const ENV_GATE_PENDING_CLOSE: &str = "CYS_GATE_PENDING_CLOSE";

/// 롤백 판정의 **단일 진입점**(부작용 있음 — env 2회). 규약은 순수 코어
/// `gate_pending_close_override_from`.
///
/// ★두 스위치를 **여기서 합류**시키는 이유(반쪽 롤백 차단): U-10 의 축 스위치
/// (`CYS_GATE_PENDING=0`)는 "데몬이 이 축을 직렬화하지 않는다" 는 뜻이다. 그 상태에서 CLI 만
/// 보류를 계속하면 **pane 은 남는데 좌석은 여전히 `already_alive` 로 읽히는** 반쪽 상태가 된다
/// (관측 없는 보류 = 허위 READY). 롤백은 '반쯤 되돌아가는' 것이 가장 위험하다 — 어느 스위치를
/// 눌러도 기능 **전체**가 꺼지게 한다.
pub fn gate_pending_close_override() -> bool {
    gate_axes().gate_pending_close
}

/// 롤백 합류의 **순수 코어** — 두 스위치 중 하나라도 켜지면 종전(즉시 close)으로 돌아간다.
///
/// ★(BLOCK-4 · 2026-08-24) 이 함수는 **축 스위치 둘만** 본다. 마스터 스위치와의 합류,
/// 그리고 "엄격 판정 + 즉시 close 는 성립 불가" 불변식은 [`gate_axes_from`] 이 소유한다.
pub fn gate_pending_close_override_from(close_env: Option<&str>, axis_env: Option<&str>) -> bool {
    gate_pending_close_from(close_env) || !gate_pending_axis_enabled_from(axis_env)
}

// ─────────────────────────────────────────────────────────────────────────────
// ★(BLOCK-3 · BLOCK-4 · 2026-08-24) 부트 관문 판정 축의 **단일 접기 지점**
// ─────────────────────────────────────────────────────────────────────────────
//
// ## BLOCK-3 — 문서화된 탈출구가 작동하지 않았다
//
// U-13 은 "문제 생기면 `CYS_READINESS_V1=1` 로 되돌려라" 라고 보고했지만 **단독으로는
// 무효**였다(리뷰어 4칸 진리표 전수): V1=1 로 ready 가 나도 부트 사전 가드와 `inject_text`
// 가드가 다시 잡아 여전히 rc 78 · 미주입이었고, 종전 동작 복귀의 유일한 조합은
// `CYS_READINESS_V1=1` **AND** `CYS_INJECT_GATE_GUARD=0` 이었다. 축마다 노브가 따로 있고
// 조합해야 복귀하는 구조는 **사고 순간에 사람이 쓸 수 없다**. 그래서 상위
// **마스터 스위치**([`ENV_BOOT_GATES`]`=0`)를 둔다 — 하나를 끄면 이 캠페인이 추가한 판정 축이
// **전부 동시에** 종전 동작으로 복귀한다. 개별 노브는 축 단위 조정용으로 남는다.
//
// ## BLOCK-4 — 롤백 스위치 하나가 기저보다 파괴적인 상태를 만들었다
//
// `CYS_GATE_PENDING=0` **단독**이 "**엄격 판정 + 즉시 close**" 를 만들었다:
// `gate_pending_close_override_from(None, Some("0")) == true`(합류 OR) 인데
// `readiness::legacy_v1_from(None) == false`(엄격 유지) → 관문 화면이 `GateHeld` 로 잡혀
// 영원히 ready 가 아니고 → readiness 타임아웃 → `boot_verdict_effective(_, true)` 가
// **LaunchFailed 로 강등** → 호출부가 `surface.close`. 문서화된 스위치 하나로 전 pane 사망이다.
//
// **불변식**: `보류 장치가 꺼졌다(close 강등) ⇒ 이 캠페인이 추가한 판정 축은 전부 종전(느슨)`.
// 엄격화와 보류는 한 몸이다 — 보류라는 안전한 귀결이 없는 상태에서 엄격해질 권리는 없다.
// 이 불변식은 [`gate_axes_from`] **한 곳**에서만 성립하고, 진리표
// `strict_judgment_and_immediate_close_is_unreachable_in_every_env_combination` 이
// 관련 env 전 조합으로 전수 집행한다.

/// ★마스터 롤백 스위치의 env 이름. `0` → 이 캠페인이 추가한 판정 축 **전부** 종전 복귀.
///
/// 개별 노브(`CYS_READINESS_V1`·`CYS_INJECT_GATE_GUARD`·`CYS_TRUST_RETURN_V1`·
/// `CYS_GATE_PENDING_CLOSE`·`CYS_GATE_PENDING`·`CYS_PROFILE_GATE_OBSERVE_ONLY`)는 축 단위
/// 조정용으로 남지만, **사고 순간에 사람이 쥐는 손잡이는 이것 하나**다.
///
/// ★새 판정 축은 **태어날 때 여기에 접는다**(U-17 이 그 규율의 첫 적용). 축마다 노브를 따로
/// 두고 나중에 합치는 순서는 BLOCK-3 에서 이미 실패했다 — 사고 순간에는 조합을 못 만든다.
pub const ENV_BOOT_GATES: &str = "CYS_BOOT_GATES";

/// 마스터 스위치 판정의 **순수 코어** — `"0"` 만 끈다.
///
/// 형제 게이트(`gate_pending_axis_enabled_from`)와 같은 엄격 비교다. 기본(미설정)이 신동작인
/// 이유도 같다: 잊어서 위험해지는 방향이 아니라 **잊으면 새 안전장치가 켜져 있는** 방향.
pub fn boot_gates_master_off_from(env_val: Option<&str>) -> bool {
    env_val == Some("0")
}

/// 이 캠페인이 추가한 판정 축의 **최종 유효값**. 축이 여럿이라 bool 을 따로 들고 다니면
/// 어느 호출부가 하나를 빠뜨렸는지 알 수 없다 — 한 타입으로 묶어 **동시에** 결정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateAxes {
    /// readiness 관문 AND 항이 꺼졌는가(= U-13 이전 판정).
    pub readiness_legacy: bool,
    /// 주입·제출 가드가 **관측 전용**으로 강등됐는가(= U-14 이전 전송).
    pub inject_guard_off: bool,
    /// 폴더신뢰 Return 정책이 종전(재전송 상한 · 하드코딩 needle)인가(= U-15 이전).
    pub trust_legacy: bool,
    /// 보류 판정을 즉시 close 로 강등하는가(= U-11 이전 귀결).
    pub gate_pending_close: bool,
    /// ★(U-17) 프로필 인증 전제 판정기가 **관측·보고 전용**으로 강등됐는가(= 차단 안 함).
    ///
    /// 이 축이 여기 있는 이유: 판정 축을 새로 만들 때마다 노브가 따로 생기면 사고 순간에
    /// 사람이 조합을 기억해야 한다(BLOCK-3 이 그 값을 치렀다). 새 축은 태어날 때 마스터에
    /// 접는다 — `CYS_BOOT_GATES=0` 하나로 이 판정기도 함께 종전(차단 없음)으로 돌아간다.
    pub profile_gate_observe_only: bool,
    /// ★(H2-B · 수렴 R2) 관문 **확인 경계의 버전 대조**가 관측 전용으로 강등됐는가
    /// (= 버전을 보지 않던 종전 · [`inject_guard::confirm_denied`] 의 축 ⑤).
    ///
    /// 이 축이 여기 있는 이유(reviewer-claude major · codex blocking 재기): 이 축의 보류는
    /// **재실측 전 기계의 기본 상태**다. 마스터를 눌러도 이 축만 엄격하게 남으면
    /// ⓐ Return 은 끝내 안 나가고 ⓑ readiness 는 legacy 라 관문 화면을 Ready 라 하고
    /// ⓒ 주입 가드는 강등돼 디렉티브가 신뢰 모달로 들어가고 ⓓ `gate_pending_close` 가 좌석을
    /// 닫는다 — 문서화된 롤백 손잡이 하나로 §7 봉인표의 '전 pane 사망' 이 재현된다.
    /// **엄격화와 보류는 한 몸**(BLOCK-4)이라, 이 축도 예외가 아니다.
    pub version_pin_legacy: bool,
}

/// ★판정 축의 **순수 접기 함수**(진리표 대상). env 는 하나도 읽지 않는다.
///
/// 규약:
///   ① 마스터(`CYS_BOOT_GATES=0`)는 축을 **전부** 종전으로 되돌린다(BLOCK-3).
///   ② 보류 장치가 꺼지면(`gate_pending_close`) 판정 축도 **전부** 종전으로 되돌아간다
///      — 엄격 판정 + 즉시 close 조합을 구조적으로 불가능하게 한다(BLOCK-4).
///   ③ 개별 노브는 **자기 축만** 끈다(교차 오염 금지 — 신뢰 노브가 킬체인 가드를 열면 안 된다).
pub fn gate_axes_from(
    master_env: Option<&str>,
    readiness_v1_env: Option<&str>,
    guard_env: Option<&str>,
    trust_v1_env: Option<&str>,
    close_env: Option<&str>,
    axis_env: Option<&str>,
    profile_gate_env: Option<&str>,
    version_pin_env: Option<&str>,
) -> GateAxes {
    // 보류 장치가 꺼졌는가 = 마스터 ∨ 강등 스위치 ∨ 축 스위치.
    let holding_off = boot_gates_master_off_from(master_env)
        || gate_pending_close_override_from(close_env, axis_env);
    GateAxes {
        readiness_legacy: holding_off || readiness::legacy_v1_from(readiness_v1_env),
        inject_guard_off: holding_off || inject_guard::guard_off_from(guard_env),
        trust_legacy: holding_off || inject_guard::trust_v1_from(trust_v1_env),
        gate_pending_close: holding_off,
        profile_gate_observe_only: holding_off
            || profile_gate::observe_only_from(profile_gate_env),
        version_pin_legacy: holding_off || inject_guard::version_pin_legacy_from(version_pin_env),
    }
}

/// 위의 **단일 진입점**(부작용 있음 — env 6회 판독). 규약은 순수 코어 [`gate_axes_from`].
pub fn gate_axes() -> GateAxes {
    gate_axes_from(
        std::env::var(ENV_BOOT_GATES).ok().as_deref(),
        std::env::var(readiness::ENV_V1).ok().as_deref(),
        std::env::var(inject_guard::ENV_GUARD_OFF).ok().as_deref(),
        std::env::var(inject_guard::ENV_TRUST_V1).ok().as_deref(),
        std::env::var(ENV_GATE_PENDING_CLOSE).ok().as_deref(),
        std::env::var(ENV_GATE_PENDING).ok().as_deref(),
        std::env::var(profile_gate::ENV_OBSERVE_ONLY).ok().as_deref(),
        std::env::var(inject_guard::ENV_VERSION_PIN).ok().as_deref(),
    )
}

/// "이 캠페인이 추가한 판정 축을 **전부** 종전으로 되돌려야 하는가" — 마스터·보류 축의 합류.
///
/// 각 축 모듈(`readiness`·`inject_guard`)이 자기 env 를 1지점에서 읽되 이 합류값과 OR 하도록
/// 나눠 둔 이유: 롤백 스위치의 **축별 1지점 규약**(검체가 판독 지점 수를 센다)을 지키면서도
/// 불변식은 이 파일 하나가 소유하기 위해서다.
pub fn gate_axes_forced_legacy() -> bool {
    boot_gates_master_off_from(std::env::var(ENV_BOOT_GATES).ok().as_deref())
        || gate_pending_close_override_from(
            std::env::var(ENV_GATE_PENDING_CLOSE).ok().as_deref(),
            std::env::var(ENV_GATE_PENDING).ok().as_deref(),
        )
}

/// 롤백 판정의 **순수 코어** — `"1"` 만 켠다.
///
/// 형제 게이트(`gate_pending_axis_enabled_from` 의 `"0"` 만 끔)와 **같은 엄격 비교**다:
/// `"true"`·`"yes"`·빈 값 같은 느슨한 truthy 를 받아주면 오타 하나로 안전장치가 조용히
/// 뒤집힌다. 기본(미설정) = 신동작(보류) 이고, 되돌림은 명시 `1` 하나뿐이다.
pub fn gate_pending_close_from(env_val: Option<&str>) -> bool {
    env_val == Some("1")
}

/// `cys launch-agent` 의 **관문 보류 전용 종료코드**(sysexits `EX_CONFIG`).
///
/// 종전 계약은 성공 0 / 그 밖 전부 1 이었다. 보류는 그 1비트에 담기지 않는다 —
/// **surface 는 만들어졌고 에이전트 프로세스는 살아 있으며 stdout 에 ref 도 나갔지만, 사람이
/// 관문을 한 번 통과시키기 전까지는 쓸 수 없다.** 0 을 주면 소비부가 '노드를 세웠다'로 읽어
/// 디렉티브·티켓을 태우고(그 주입이 관문 창의 Return 이 된다 = 실측 킬 스텝), 1 을 주면
/// '기동이 깨졌다'로 읽어 **살아 있는 좌석을 회수·파괴**하려 든다. 둘 다 이 단위가 막으려는
/// 사고다.
///
/// ★왜 2~11 이 아니라 78 인가: 게이트 exit 공간 2~11 은 `javis_bootstrap` 헤더 표가 소유한
/// 만원 공간이다(H-DOC-4 가 유령·결손 양방향 대조). 형제 선례 `EXIT_BOOT_BUSY = 75`
/// (EX_TEMPFAIL)와 같은 sysexits 공간을 쓴다. 78 = `EX_CONFIG`("설정이 완결되지 않았다")가
/// 첫기동 관문의 성격에 정확히 대응한다.
///
/// ★소비 3자 파리티(H-EXIT-11 이 기계 대조): 이 상수(정본) ↔ `javis_bootstrap.py`
/// `CYS_LAUNCH_EXIT_GATE_PENDING` ↔ GUI `src-tauri` 분기. 구 바이너리는 78 을 내지 않으므로
/// (0/1 만) 이 분기는 신 바이너리에서만 발동한다 — 스큐 안전.
pub const EXIT_GATE_PENDING: i32 = 78;

/// A4578 S1-R1 R1: `cys launch-agent` exit when the daemon holds the role (its login folder is unknown): no seat was made and
/// nothing is closed. Callers count it held, not failed (restore, javis_boot_node, phoenix). (`cys repair` uses 92 for its own
/// role refusal - another command, no caller reads both.)
pub const EXIT_HELD_LOGIN_FOLDER: i32 = 92;

/// `cys` did nothing: no department was named, and the processes above it do not say which one is meant (A4578 S6).
pub const EXIT_NO_LANE: i32 = 93;

/// 동봉 runtime PATH 선두 주입(RC-5 · 공용 — cysd PTY 자식·GUI 직스폰이 공유, 중복 구현 금지).
/// `exe_dir`(바이너리 폴더) + Windows 자기완결 설치의 `<install>\runtime\{python, git\cmd, git\usr\bin}`
/// 중 **실재하는** 디렉토리를 `current_path` 앞에 (중복 제거) 얹은 새 PATH를 반환. 얹을 게 없으면
/// None(기존 동작 무변경). current_path를 인자로 받아 순수 함수(테스트 가능·env 비의존).
/// 근거: GUI(Finder/Explorer) 기동 프로세스는 PATH가 빈곤해 bash/python3 lookup 실패(RC-5 ＋부서 무반응).
/// 동봉 runtime의 bin 디렉토리들(디스크에 실재하는 것만) — OS별 레이아웃. 반환 순서 = PATH 선두 우선순위.
/// Windows(RC-5): exe 형제 `runtime/`(python·git/cmd·git/usr/bin).
/// macOS(RC-18·T6b): 앱 번들은 실행바이너리=Contents/MacOS·리소스(runtime/)=Contents/Resources →
///   `exe_dir/../Resources/runtime`(python/bin·devtools/bin·git/bin·uv·node/bin). 개발 빌드(exe 형제 runtime/)도 폴백.
///   ★S1 버그2: `devtools/bin`(git 런처 하나)이 `git/bin` **앞**이다 — 동봉 git 은 맨몸으로 켜면 보조 프로그램을
///   `//libexec/git-core` 에서 찾아 https 원격(clone·fetch·push)이 전부 죽는다(`git: 'remote-https' is not a git
///   command` 실측). 런처가 GIT_EXEC_PATH 를 세운 뒤 그 git 을 연다. 런처가 없는 번들은 종전 순서 그대로다.
/// runtime_prefixed_path(PATH 선두주입)와 state.rs `-lc` 재선두주입(D8 — 로그인셸 path_helper 강등 회피)이 공유.
pub fn runtime_bin_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_mut))]
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        let rt = exe_dir.join("runtime");
        for d in [
            rt.join("python"),
            rt.join("git").join("cmd"),
            rt.join("git").join("usr").join("bin"),
            rt.join("node"), // ★T6b 파리티: node.exe·npm·npx (mac runtime/node/bin 대칭 — win은 top-level)
        ] {
            if d.is_dir() {
                dirs.push(d);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // 앱 번들 리소스 경로 우선, 개발 빌드(형제 runtime/) 폴백. 첫 유효 루트만 사용.
        let roots = [
            exe_dir.parent().map(|p| p.join("Resources").join("runtime")),
            Some(exe_dir.join("runtime")),
        ];
        for rt in roots.into_iter().flatten() {
            if !rt.is_dir() {
                continue;
            }
            for d in [
                rt.join("python").join("bin"),
                rt.join("devtools").join("bin"), // ★S1 버그2: git 런처 — 맨몸 git(git/bin) 앞
                rt.join("git").join("bin"),
                rt.join("uv"),
                rt.join("node").join("bin"),
            ] {
                if d.is_dir() {
                    dirs.push(d);
                }
            }
            break;
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = exe_dir;
    }
    dirs
}

/// pane/자식 프로세스에 물릴 PATH 를 계산 — 결과가 현행과 다르면 Some(주입값), 무변경이면 None.
/// **이중 의미론**: unix = exe_dir + 번들 runtime bins 선두 주입 + `~/.local/bin` 말미 append(나머지 보존) —
/// 로그인 셸(-l) 프로파일이 PATH 를 복원하나 claude native 설치기가 rc 를 수정하지 않음이 실측 확인되어
/// `~/.local/bin` 은 belt-and-braces 로 직접 append 한다(compose_unix_pane_path 참조).
/// Windows = 레지스트리에서 신선 PATH 를 재합성한다. 데몬은 자기 기동 시점 PATH 스냅샷을 자식에 물리는데,
/// 실행 중엔 WM_SETTINGCHANGE 를 못 받아 레지스트리 PATH 변경(claude 사후 설치 등)이 반영되지 않는다 →
/// spawn 마다 HKLM/HKCU 에서 신선 PATH 를 읽어 재합성 = 새 PowerShell 창과 등가(compose_pane_path 참조).
pub fn runtime_prefixed_path(exe_dir: &Path, current_path: &str) -> Option<String> {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let mut prefixes: Vec<String> = vec![exe_dir.to_string_lossy().into_owned()];
    for d in runtime_bin_dirs(exe_dir) {
        prefixes.push(d.to_string_lossy().into_owned());
    }
    #[cfg(windows)]
    {
        // ★Windows stale PATH: 데몬은 WM_SETTINGCHANGE 를 못 받아 레지스트리 PATH 변경(claude 사후 설치)이
        // 프로세스 PATH 스냅샷에 반영 안 됨 → spawn 마다 레지스트리에서 신선 PATH 재합성 = 새 PowerShell 등가.
        // 어떤 실패도 현행보다 나빠지지 않게(fail-open): fresh=None 이면 아래 compose 가 프로세스 PATH 폴백.
        let fresh = windows_registry_path();
        let home = home_dir();
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        // ★B7: `%LOCALAPPDATA%\cys-npm` 는 ⑥이 얹는 npm 기본 prefix 다 — 주입과 발견은 한 쌍.
        let localappdata = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let user_bins: Vec<String> =
            windows_user_bin_dirs(&home, appdata.as_deref(), localappdata.as_deref())
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let composed = compose_pane_path(&prefixes, fresh.as_deref(), &user_bins, current_path, sep);
        // 기존 계약 유지: 결과가 현행과 같으면 None(무주입). 레지스트리 재합성이 보통 값을 바꾼다.
        if composed == current_path {
            return None;
        }
        return Some(composed);
    }
    #[cfg(not(windows))]
    {
        // unix: 로그인 셸(-l) 프로파일이 PATH 를 복원하지만, claude native 설치기(2.1.207)가 rc 를
        // 수정하지 않음이 실측 확인되어 ~/.local/bin 은 belt-and-braces 로 무조건 append 한다.
        let _ = sep; // unix 합성은 compose_unix_pane_path 가 ':' 고정 사용.
        // ★S1 M2(1): runtime 폴더(앱의 python3·git·node)는 언제나 맨 앞으로 넘긴다. exe_dir(cys 자신)은 종전 규칙 —
        //   상속 PATH 에 없을 때만 넘겨 맨 앞에 서고, 있으면 그 자리다(~/.local/bin·/usr/bin 같은 exe_dir 이 사용자 PATH
        //   순서를 바꾸지 않게).
        let exe = &prefixes[0];
        if current_path.split(':').any(|e| e == exe) {
            prefixes.remove(0);
        }
        compose_unix_pane_path(&prefixes, &home_dir(), current_path)
    }
}

/// Claude Code 가 **Windows 에서 훅·셸 실행에 쓸 bash** 를 지정하는 벤더 env 키(U-20).
///
/// 왜 이 키가 부트 안전 문제인가: 시스템 Git 이 없는 Windows 기계에서 이 값이 비어 있으면
/// Claude Code 는 훅을 **한 번도 실행하지 못한다**. 훅이 죽으면 각성·부트 체인이 통째로
/// 무음이 되고, 증상은 "아무 일도 안 일어난다" 뿐이라 원인 추적이 극히 어렵다.
/// 우리는 PortableGit 을 동봉하므로 그 기계에도 bash 는 **실재한다** — 벤더에게 그 자리를
/// 알려주기만 하면 된다.
pub const ENV_CLAUDE_CODE_GIT_BASH_PATH: &str = "CLAUDE_CODE_GIT_BASH_PATH";

/// 동봉 PortableGit **런처** bash 의 설치 루트 상대 경로 세그먼트(`runtime\git\bin\bash.exe`).
///
/// ★`git\bin` 이지 `git\usr\bin` 이 **아니다**(B-12) — 근거 셋:
///   ① 릴리스 레인이 이미 이 경로를 하드 단언한다. `.github/workflows/windows-build.yml`:
///      "Claude Code 는 훅(hook) 실행에 PortableGit 의 **런처** bash(`runtime\git\bin\bash.exe`)
///      를 쓴다 — MSYS 실 바이너리인 `usr\bin\bash.exe` 와 **다른 파일**" + 부재 시 FATAL 종료.
///   ② `git\bin\bash.exe` 는 MSYS2 런타임과 Git 환경을 세워 주는 런처다. `usr\bin\bash.exe` 를
///      직접 부르면 그 준비가 없는 raw MSYS bash 가 뜬다.
///   ③ 하필 이 구분이 위험한 이유: 데몬 셸 탐지의 기존 후보 순서
///      (`schedule.rs windows_bash_candidates` = [`runtime_bin_dirs`] + `git\bin` **덧댐**)는
///      [`runtime_bin_dirs`] 의 Windows 순서(python → git\cmd → **git\usr\bin** → node) 때문에
///      `usr\bin\bash.exe` 를 **먼저** 집는다. 그 순서는 스케줄 잡의 살아있는 계약이라
///      건드리지 않고(순서 교정은 별도 티켓), **이 키만 `git\bin` 으로 단일 고정**한다.
pub const BUNDLED_GIT_BASH_REL: [&str; 4] = ["runtime", "git", "bin", "bash.exe"];

/// 동봉 bash 절대경로 해소(**부작용: 파일 stat 1회** — OS 는 인자로 받는다).
///
/// `os` 가 `"windows"` 가 아니면 **무조건 None**: mac/linux 에는 이 키를 얹지 않는다.
/// 형제 선례 [`d5_gate_for_os`] 와 같은 꼴로 `cfg!` 대신 OS 문자열을 인자로 받는 이유는,
/// 회귀 핀이 **다른 플랫폼 CI 에서도 Windows 분기를 실제로 밟게** 하기 위해서다
/// (`std::env::consts::OS` 는 타깃별 컴파일 상수라 실효는 `cfg(windows)` 와 같다).
///
/// 실재하지 않으면 None = **fail-open**. 없는 경로를 벤더에게 통보하는 쪽이 미통보보다 나쁘다
/// (벤더가 그 경로로 spawn 을 시도하다 실패하면 진단이 더 어려워진다).
pub fn bundled_git_bash_path_for(exe_dir: &Path, os: &str) -> Option<PathBuf> {
    if os != "windows" {
        return None;
    }
    let mut p = exe_dir.to_path_buf();
    for seg in BUNDLED_GIT_BASH_REL {
        p.push(seg);
    }
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// `CLAUDE_CODE_GIT_BASH_PATH` 기본값 주입의 **순수 코어**(env 도 디스크도 보지 않는다).
///
/// 불가침 계약 넷([`inject_claude_alt_screen_default_for`] 의 3계약과 동형 + 롤백 1):
///   ① `user_env_set` — 사용자가 이미 값을 가졌으면 **절대 덮지 않는다**(프로세스 env 관측은
///      호출부의 몫이다. 그 값이 우리 것보다 나쁘더라도 사용자 소유물이다).
///   ② 이미 쌓인 쌍에 같은 키가 있으면 손대지 않는다(later-wins 뒤집기·중복 금지).
///   ③ `resolved == None` 이면 아무것도 얹지 않는다 — **fail-open**. 이 축의 최악값은
///      "종전과 동일"이지 "더 나빠짐"이 아니다.
///   ④ `master_off`(= `CYS_BOOT_GATES=0`)면 주입하지 않는다 = 종전 동작 완전 복귀.
///      새 판정 축은 태어날 때 마스터에 접는다 — 사고 순간에 사람은 노브를 조합하지 못한다
///      (BLOCK-3 이 그 값을 이미 치렀다). 이 축 전용 노브는 **만들지 않는다**.
pub fn inject_claude_code_git_bash_path_for(
    env_pairs: &mut Vec<(String, String)>,
    resolved: Option<&Path>,
    user_env_set: bool,
    master_off: bool,
) {
    if master_off || user_env_set {
        return;
    }
    let Some(p) = resolved else { return };
    if env_pairs
        .iter()
        .any(|(k, _)| k == ENV_CLAUDE_CODE_GIT_BASH_PATH)
    {
        return;
    }
    env_pairs.push((
        ENV_CLAUDE_CODE_GIT_BASH_PATH.to_string(),
        p.to_string_lossy().into_owned(),
    ));
}

/// ── B7(F4 · 명세 §2-10 · 시뮬 T2-4): npm 전역 prefix ────────────────────────────
///
/// npm 전역 설치 prefix 를 지정하는 env 키. npm 은 `npm_config_<key>` **소문자** 규약으로
/// 설정을 env 에서 읽는다(대문자 `NPM_CONFIG_PREFIX` 도 npm 이 접지만, 우리가 쓰는 철자는
/// 하나로 고정한다 — 두 철자를 동시에 얹으면 어느 쪽이 이겼는지 진단이 불가능해진다).
pub const ENV_NPM_CONFIG_PREFIX: &str = "npm_config_prefix";

/// Windows 기본 prefix 가 놓이는 `%LOCALAPPDATA%` 하위 디렉터리 이름.
///
/// `%LOCALAPPDATA%\npm`(npm 관례)이 아니라 **전용 이름**을 쓰는 이유: 우리가 만들어 준
/// 기본값과 사용자가 스스로 쓰던 npm 트리를 구별할 수 있어야 G5(봉인) 진단이 "누가 넣었나"를
/// 말할 수 있다. `%APPDATA%\npm` 은 [`windows_user_bin_dirs`] 가 PATH 후보로 이미 싣는다.
pub const NPM_PREFIX_WIN_SUBDIR: &str = "cys-npm";

/// `npm_config_prefix` 기본값(**순수** — env 도 디스크도 보지 않는다).
///
/// os 를 인자로 받는 이유는 [`bundled_git_bash_path_for`] 와 동일하다 — 회귀 핀이 mac CI 에서도
/// Windows 분기를 **실제로 밟는다**(cfg 로 갈라 두면 그 분기는 영원히 시험되지 않는다).
///
///   · `windows` → `%LOCALAPPDATA%\cys-npm`
///   · 그 외      → `$HOME/.local`  (claude native 설치 위치 `~/.local/bin` 의 부모 =
///     [`compose_unix_pane_path`] 가 이미 PATH 말미에 얹는 그 트리와 같은 곳이다)
///
/// 근거 좌표(home·localappdata)가 없으면 `None` = **무주입**(fail-open). 없는 경로를 prefix 로
/// 통보하는 쪽이 미통보보다 나쁘다(npm 이 그 경로에 설치를 시도하다 실패한다).
pub fn npm_config_prefix_default_for(
    os: &str,
    home: Option<&Path>,
    localappdata: Option<&Path>,
) -> Option<PathBuf> {
    if os == "windows" {
        return localappdata
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join(NPM_PREFIX_WIN_SUBDIR));
    }
    home.filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join(".local"))
}

/// 설치 스코프 루트(**순수**) — "이 트리 아래는 우리 설치본이다" 의 좌표.
///
/// macOS 는 실행물이 `…/X.app/Contents/MacOS/` 에 있으므로 exe_dir 자신이 아니라 **번들
/// 루트**(`X.app`)가 스코프다. 그 레이아웃 판정의 SOT 는 [`crate::app_bundle::enclosing_bundle`]
/// 하나이며 여기서 **재사용**한다 — 규칙 사본을 만들면 한쪽만 고쳐지는 회귀가 난다
/// (`BUNDLED_GIT_BASH_REL` 재사용 계약과 같은 규율). 입력 arity 만 다르므로(그쪽은 exe 경로,
/// 여기는 exe_dir) 더미 파일명을 얹어 같은 규칙에 태운다.
///
/// Windows·Linux 는 설치 디렉터리가 곧 exe_dir 이다(NSIS `<install>\cys.exe`).
/// 번들 레이아웃이 아니면 exe_dir 을 그대로 돌려준다 — 개발 빌드(`target/debug/`)에서는
/// 그 디렉터리 아래를 prefix 로 쓰는 사람이 없으므로 무해하다.
pub fn install_scope_root_for(exe_dir: &Path, os: &str) -> PathBuf {
    if os == "macos" {
        if let Some(root) = crate::app_bundle::enclosing_bundle(&exe_dir.join("x")) {
            return root;
        }
    }
    exe_dir.to_path_buf()
}

/// `npm_config_prefix` 에 대한 **판정**(순수). 네 값은 서로 배타적이며 각각 다른 행동을 낳는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NpmPrefixVerdict {
    /// 사용자 값 부재 → 기본값을 얹는다.
    Inject(PathBuf),
    /// 사용자 값 존재 · 설치본 **밖** → 무접촉. 그 값이 우리 것보다 나쁘더라도 **사용자
    /// 소유물**이다(⑤ 불가침 계약 ①과 같은 규율).
    KeepUser,
    /// 사용자 값 존재 · 설치본 **내부** → 무접촉 + **경고**.
    ///
    /// ★시뮬 T2-4 가 명세 §2-10 을 뒤집은 지점이다(§4 반영 목록 = v2.1 · 명세보다 우선).
    /// v2 초안은 "기본값으로 **덮고** 고지"였다. 그러나 그것은 사용자가 **의도적으로** 설정한
    /// 값을 우리가 말없이 무효화하는 것이라 MAJ#1(fail-open) 정신과 정면으로 충돌한다.
    /// 그래서 덮지 않고 **경고만** 한다 — G5(봉인 보존)의 정의를 "우리 기본값이 번들을
    /// 오염시키지 않는다"로 **정직하게 축소**하고, 사용자의 의도적 오염은 보장 밖으로 둔다.
    WarnBundlePolluted {
        /// 사용자가 설정한 값(원문).
        user_value: String,
        /// 그 값이 그 아래에 있다고 판정된 설치 스코프 루트.
        scope_root: PathBuf,
    },
    /// 기본값 좌표가 없다(home·%LOCALAPPDATA% 부재) → 무접촉. **fail-open**.
    NoDefault,
}

/// [`NpmPrefixVerdict`] 산출(**순수**). env·디스크는 호출부가 관측해 인자로 넘긴다.
///
/// 판정 순서가 곧 우선순위다: 사용자 값 있음(→ 번들 내부인가) → 없음(→ 기본값 있는가).
/// 사용자 값을 먼저 보는 이유는 ①이 불가침이기 때문이다 — 기본값 계산 실패가 사용자 값
/// 존중을 뒤집어선 안 된다.
pub fn npm_config_prefix_verdict_for(
    os: &str,
    exe_dir: &Path,
    home: Option<&Path>,
    localappdata: Option<&Path>,
    user_value: Option<&str>,
) -> NpmPrefixVerdict {
    if let Some(uv) = user_value.filter(|v| !v.trim().is_empty()) {
        let scope_root = install_scope_root_for(exe_dir, os);
        if path_is_within_for(uv, &scope_root.to_string_lossy(), os) {
            return NpmPrefixVerdict::WarnBundlePolluted {
                user_value: uv.to_string(),
                scope_root,
            };
        }
        return NpmPrefixVerdict::KeepUser;
    }
    match npm_config_prefix_default_for(os, home, localappdata) {
        Some(p) => NpmPrefixVerdict::Inject(p),
        None => NpmPrefixVerdict::NoDefault,
    }
}

/// `candidate` 가 `root` 아래(또는 root 자신)인가 — **순수·어휘적 판정**(디스크 무접촉).
///
/// `starts_with` 를 쓰는 이유이자 그 한계: `Path::starts_with` 는 **컴포넌트 단위**로 비교하므로
/// `/a/bc` 가 `/a/b` 아래로 잘못 잡히는 접두 사고가 없다(문자열 비교였다면 났다).
/// 대신 심볼릭 링크·`..`·대소문자(Windows)는 **풀지 않는다** — 이 판정의 소비자는 경고 한 줄
/// 뿐이라 오탐·미탐의 대가가 모두 작고, 여기서 `canonicalize` 를 부르면 순수성과 함께
/// "존재하지 않는 경로는 판정 불가" 라는 새 실패 모드가 생긴다(그쪽이 더 나쁘다).
pub fn path_is_within(candidate: &Path, root: &Path) -> bool {
    !root.as_os_str().is_empty() && candidate.starts_with(root)
}

/// 경로 비교용 **어휘 정규화**(순수·디스크 무접촉) — `(절대경로인가, 컴포넌트 목록)`.
///
/// os 를 인자로 받는 이유는 [`npm_config_prefix_default_for`] 와 같다: mac CI 가 Windows 분기를
/// **실제로 밟아야** 한다. `std::path` 로는 그럴 수 없다 — unix 빌드의 `Path` 는 `\` 를 구분자로
/// 보지 않아 `C:\Program Files\cys` 가 컴포넌트 **한 개**가 된다. 그래서 종전 검체(POSIX 경로만)는
/// Windows 오염을 한 건도 재현하지 못했다(codex R1 #8 · "실제 Windows 오염 prefix 미탐").
///
/// windows 규칙 셋 — 셋 다 **미탐**(오염인데 경고 없음)을 만들던 축이다:
///   ⓐ `\` 와 `/` 를 **둘 다** 구분자로 본다(`C:/Program Files/cys` 도 같은 경로다)
///   ⓑ ASCII 대소문자를 접는다(`c:\program files\cys` 는 `C:\Program Files\cys` 다)
///   ⓒ `.` 을 버리고 `..` 을 **어휘적으로** 되감는다(`…\other\..\cys\x` 는 `…\cys\x` 다)
///
/// 그 외 OS 는 `/` 만 구분자이고 **대소문자를 접지 않는다**. mac 도 실제로는 대소문자 무시
/// 파일시스템이 흔하지만 그것은 **파일시스템의 성질**이라 경로 문자열만 보고 단정할 수 없다 —
/// 접지 않는 쪽이 오탐을 만들지 않는다. `.`·`..` 정리는 OS 무관하게 한다(어휘 규칙이다).
///
/// ★`..` 되감기의 정직한 한계: 심볼릭 링크는 풀지 않으므로 링크를 관통하는 `..` 은 커널 해석과
/// 다를 수 있다. `canonicalize` 를 부르지 않는 이유는 [`path_is_within`] 주석 그대로다(순수성
/// 상실 + "존재하지 않는 경로는 판정 불가"라는 새 실패 모드). 되감지 **않던** 종전 동작은
/// 미탐(`…/other/../cys`)과 오탐(`…/cys/../evil`)을 **둘 다** 만들었으므로 양방향으로 낫다.
fn path_lexical_parts(p: &str, os: &str) -> (bool, Vec<String>) {
    let win = os == "windows";
    let is_sep = |c: char| c == '/' || (win && c == '\\');
    // 드라이브 문자(`C:`)로 시작하는 Windows 경로도 절대경로다 — 선행 구분자가 없어도.
    let drive_rooted = win && {
        let mut it = p.chars();
        matches!((it.next(), it.next()), (Some(c), Some(':')) if c.is_ascii_alphabetic())
    };
    let abs = p.starts_with(is_sep) || drive_rooted;
    let mut out: Vec<String> = Vec::new();
    for raw in p.split(is_sep) {
        if raw.is_empty() || raw == "." {
            continue;
        }
        if raw == ".." {
            // 되감을 것이 없으면(루트 위 · 선행 `..`) **리터럴로 남긴다** — 조용히 삼키면
            // 서로 다른 경로가 같아 보인다.
            match out.last() {
                Some(last) if last != ".." => {
                    out.pop();
                }
                _ => out.push("..".to_string()),
            }
            continue;
        }
        out.push(if win { raw.to_ascii_lowercase() } else { raw.to_string() });
    }
    (abs, out)
}

/// `candidate` 가 `root` 아래(또는 root 자신)인가 — **OS 규칙을 인자로 받는** 순수 판정.
/// [`path_lexical_parts`] 로 양쪽을 같은 규칙에 태운 뒤 **컴포넌트 단위**로 접두 비교한다.
///
/// 계약 넷(①~③은 [`path_is_within`] 에서 그대로 옮겨온 것이다):
///   ① 빈 루트는 "모든 경로가 그 아래"가 아니다 — 스코프 소실 시 전면 경고를 막는다.
///   ② 컴포넌트 단위라 `…/cys.app-old` 는 `…/cys.app` 아래가 아니다(형제 접두 음성 대조).
///   ③ 루트 자신은 루트 아래로 본다.
///   ④ 절대·상대 성질이 다르면 아래로 보지 않는다(정규화가 선행 `/` 를 지우므로 명시 비교).
pub fn path_is_within_for(candidate: &str, root: &str, os: &str) -> bool {
    let (root_abs, root_parts) = path_lexical_parts(root, os);
    if root_parts.is_empty() {
        return false; // ①
    }
    let (cand_abs, cand_parts) = path_lexical_parts(candidate, os);
    cand_abs == root_abs && cand_parts.starts_with(&root_parts) // ②③④
}

/// 번들 오염 경고 문안(순수) — pane 첫 줄 고지와 preflight 가 **같은 문자열**을 쓴다.
/// 문안을 두 벌 두면 한쪽만 고쳐져 사용자가 서로 다른 처방을 받는다.
pub fn npm_prefix_bundle_warning(user_value: &str, scope_root: &Path) -> String {
    format!(
        "[cys] npm_config_prefix 가 설치본 안({})을 가리킵니다: {user_value}\n\
         \u{2003}npm 전역 설치가 설치본을 변경하면 코드서명·봉인이 깨져 다음 실행이 차단될 수 \
         있습니다(그래도 값은 덮지 않습니다 — 사용자 설정입니다).\n\
         \u{2003}설치본 밖(예: {}) 으로 옮기시길 권합니다.",
        scope_root.display(),
        if cfg!(windows) {
            "%LOCALAPPDATA%\\cys-npm"
        } else {
            "$HOME/.local"
        }
    )
}

/// 번들 오염 **1줄 고지**(pane 주입 전용 렌더). 문안의 단일 진실은 여전히
/// [`npm_prefix_bundle_warning`] 하나이고 여기서는 **접기만** 한다 — 두 벌을 두면 한쪽만
/// 고쳐져 사용자가 pane 과 preflight 에서 서로 다른 처방을 받는다.
///
/// 왜 1줄이어야 하는가: 좌석은 셸이라 텍스트 주입이 곧 '입력'이고 **개행은 곧 Enter** 다.
/// 여러 줄을 넣으면 프롬프트에 미제출 잔재가 남아 사용자의 다음 Return 이 그것을 명령으로
/// 실행한다(고지가 사고를 만든다). `#` 접두는 실행돼도 no-op 이고 scrollback 에는 남는다 —
/// `announce_seat_takeover` 가 같은 이유로 같은 모양을 쓴다.
pub fn npm_prefix_bundle_warning_line(user_value: &str, scope_root: &Path) -> String {
    npm_prefix_bundle_warning_line_for(user_value, scope_root, POSIX_SHELL_FOR_NOTICE)
}

/// 고지 렌더의 **기준 셸** — 위 함수가 유지하는 종전 계약(`#` 접두)의 근거를 이름으로 못박는다.
/// 이벤트 채널(`env.advisory`)도 이 표기를 쓴다: 이벤트는 셸이 아니라 GUI·저널이 읽으므로
/// pane 마다 달라지면 안 되고, 사람이 눈으로 대조할 **정본 표기**가 하나 있어야 한다.
pub const POSIX_SHELL_FOR_NOTICE: &str = "sh";

/// 이 셸에서 **한 줄 주석**을 여는 접두(순수 · os 비의존).
///
/// ★왜 필요한가(codex R2 #2 · blocking): 고지는 pane 셸에 **입력으로** 들어가므로 접두가
/// 그 셸의 주석이 아니면 고지가 곧 명령이 된다. 종전 코드는 그 위험을 `cfg!(unix)` 로 피했고
/// (cmd.exe 가 `#` 를 오류로 뱉는다는 근거) 그 대가로 **Windows pane 은 아무 고지도 못 받았다**
/// — 정작 봉인이 깨지는 사고는 Windows 에서 더 잦다. 접두를 셸별로 고르면 둘 다 지킬 수 있다.
///
/// ★`os` 가 아니라 **셸 이름**을 받는 이유: Windows pane 의 기본 셸은 `powershell.exe`
/// (`cysd/state.rs` `default_shell`)이고 `#` 는 PowerShell 에서 **정상 주석**이다. 즉 위험한
/// 것은 "Windows" 가 아니라 "cmd.exe" 하나다. 게다가 `CYS_SHELL` 로 어느 OS 에서든 셸이
/// 바뀌므로 os 로 가르면 틀린다 — 판정 입력은 실제 셸이어야 한다(`windows_exec_flag` 와 동일 규율).
///
/// 인자를 받는 순수 함수라 mac CI 가 cmd.exe 분기를 **실제로 밟는다**
/// (`npm_config_prefix_default_for` 가 `os` 를 받는 것과 같은 이유).
pub fn shell_comment_prefix(shell: &str) -> &'static str {
    // 경로·확장자를 떼고 베이스 이름만 소문자로 비교(`C:\Windows\System32\cmd.exe` → `cmd`).
    // `cysd::state::windows_exec_flag` 와 **같은 정규화**다 — 한쪽만 고치면 갈린다.
    let base = shell
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(shell)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    // cmd.exe 만 `#` 를 모른다. `rem` 은 cmd 의 주석 명령이고 실행돼도 no-op 이다.
    // (`::` 도 주석으로 쓰이지만 파이프·괄호 안에서 깨지는 알려진 함정이 있어 `rem` 을 쓴다.)
    if base == "cmd" {
        "rem "
    } else {
        "# "
    }
}

/// [`npm_prefix_bundle_warning_line`] 의 **셸 주입판**. 문안의 단일 진실은 여전히
/// [`npm_prefix_bundle_warning`] 하나이고, 여기서 바뀌는 것은 **주석 접두뿐**이다
/// (한 글자도 버리지 않는다 — 요약이 아니라 렌더 변경이다).
pub fn npm_prefix_bundle_warning_line_for(
    user_value: &str,
    scope_root: &Path,
    shell: &str,
) -> String {
    let full = npm_prefix_bundle_warning(user_value, scope_root);
    // 공백 런(개행·U+2003 들여쓰기 포함)을 ASCII 공백 1개로 접는다.
    let folded = full.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}{folded}", shell_comment_prefix(shell))
}

/// 번들이 오염됐는가 — **모든 소비자가 쓰는 단 하나의 술어**(codex R1 #2 수리).
///
/// 소비자마다 `matches!` 를 손으로 쓰면 한쪽만 고쳐져 "pane 에는 경고가 뜨는데 `org.status`
/// 는 깨끗하다" 같은 진단 분열이 난다. 판정은 [`npm_config_prefix_verdict_for`] 하나, 그
/// 판정의 해석도 여기 하나다.
pub fn npm_prefix_polluted(v: &NpmPrefixVerdict) -> bool {
    matches!(v, NpmPrefixVerdict::WarnBundlePolluted { .. })
}

/// 오염이면 pane 에 넣을 **1줄 고지**, 아니면 `None`.
/// [`npm_prefix_polluted`] 와 같은 사실의 두 표현이며, 호출부가 판정을 다시 풀지 않게 한다.
pub fn npm_prefix_pollution_notice(v: &NpmPrefixVerdict) -> Option<String> {
    npm_prefix_pollution_notice_for(v, POSIX_SHELL_FOR_NOTICE)
}

/// 오염이면 **그 셸에 안전한** 1줄 고지, 아니면 `None`(codex R2 #2).
/// pane 주입은 반드시 이쪽을 쓴다 — 실제로 그 셸이 읽을 문자열이어야 하기 때문이다.
pub fn npm_prefix_pollution_notice_for(v: &NpmPrefixVerdict, shell: &str) -> Option<String> {
    match v {
        NpmPrefixVerdict::WarnBundlePolluted { user_value, scope_root } => {
            Some(npm_prefix_bundle_warning_line_for(user_value, scope_root, shell))
        }
        _ => None,
    }
}

/// `npm_config_prefix` 주입의 **순수 코어**. 불가침 계약은
/// [`inject_claude_code_git_bash_path_for`] 와 **동형**이다:
///   ① 사용자가 값을 가졌으면 절대 덮지 않는다(판정이 `Inject` 가 아닌 모든 경우).
///   ② 이미 쌓인 쌍에 같은 키가 있으면 손대지 않는다(later-wins 뒤집기·중복 금지).
///   ③ 기본값 좌표가 없으면 아무것도 얹지 않는다 — fail-open.
///   ④ `master_off`(`CYS_BOOT_GATES=0`)면 주입하지 않는다 = 종전 동작 완전 복귀.
///      이 축 전용 노브는 **만들지 않는다**(⑤ 주석의 규율 — 사고 순간에 사람은 노브를
///      조합하지 못한다).
pub fn inject_npm_config_prefix_for(
    env_pairs: &mut Vec<(String, String)>,
    verdict: &NpmPrefixVerdict,
    master_off: bool,
) {
    if master_off {
        return;
    }
    let NpmPrefixVerdict::Inject(p) = verdict else {
        return;
    };
    if env_pairs.iter().any(|(k, _)| k == ENV_NPM_CONFIG_PREFIX) {
        return;
    }
    env_pairs.push((
        ENV_NPM_CONFIG_PREFIX.to_string(),
        p.to_string_lossy().into_owned(),
    ));
}

/// [`npm_config_prefix_verdict_for`] 를 **현재 프로세스 env** 로 계산한다(관측 층).
///
/// 경고 문안이 필요한 소비자(pane 첫 줄 고지·preflight 브리지)가 `spawn_env_pairs` 의
/// 반환값(쌍 목록)에서는 판정을 되읽을 수 없으므로, 같은 판정을 **한 번 더** 부르는 이
/// 접근자를 둔다. 판정은 순수 함수 하나뿐이라 두 호출이 갈릴 수 없다.
pub fn npm_config_prefix_verdict_from_process(exe_dir: &Path) -> NpmPrefixVerdict {
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(home_dir);
    let localappdata = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let user = std::env::var(ENV_NPM_CONFIG_PREFIX).ok();
    npm_config_prefix_verdict_for(
        std::env::consts::OS,
        exe_dir,
        Some(home.as_path()),
        localappdata.as_deref(),
        user.as_deref(),
    )
}

/// [`npm_config_prefix_verdict_from_process`] 를 **현재 실행물의 디렉터리**로 부른다.
///
/// exe_dir 해소를 고지 호출부마다 복붙하지 않게 하는 얇은 층이다. 해소가 실패하면 빈 경로를
/// 넘긴다 — 그러면 스코프 루트가 비어 [`path_is_within_for`] 계약 ①이 발동해 **경고하지
/// 않는다**(스코프를 모르면 오염 여부도 모른다 · 없는 근거로 겁주지 않는다). 사용자 값이
/// 없을 때의 기본값 산출은 exe_dir 에 의존하지 않으므로 그대로 유효하다.
pub fn npm_config_prefix_verdict_from_exe() -> NpmPrefixVerdict {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    npm_config_prefix_verdict_from_process(&exe_dir)
}

/// ── P4-2: Windows 설치본 runtime 결손 검사(advisory 전용 · stat-only) ─────────────
///
/// 감시 4좌표 — 실측 근거는 릴리스 레인 자신이다(`.github/workflows/windows-build.yml` 이
/// 네 파일 전부를 빌드 게이트로 단언한다 · `runtime/git/bin/bash.exe` 는 부재 시 FATAL):
///   ① `runtime\git\bin\bash.exe`   — Claude Code 훅 실행 **런처**(U-20 주입과 동일 파일).
///      ★[`BUNDLED_GIT_BASH_REL`] 재사용이 계약이다: 좌표 상수를 이원화하면 "결손 통보"와
///      "U-20 주입"의 판정이 어긋난다(한쪽만 고쳐지는 회귀 — P4-2 couplings[callee]).
///   ② `runtime\git\usr\bin\bash.exe` — MSYS 실 바이너리. cysd PATH 주입·셸 탐지가 집는 쪽
///      (windows-build.yml:131 "cysd PATH 주입이 기대하는 정확 경로").
///   ③ `runtime\python\python3.exe` — 팩 부트 체인(`javis_*.py`)의 인터프리터.
///   ④ `runtime\node\node.exe`     — npm/npx 동봉(mac 파리티).
///
/// 이 검사가 곧 P4-3 '경고 격상'의 실체다: ①이 사라지면 훅 전멸 + U-20 미주입이 **동시에**
/// 일어나는데 증상은 "아무 일도 안 일어난다" 뿐이다 — 그 침묵을 기동 시 안내로 깬다.
pub const BUNDLED_WINDOWS_RUNTIME_REL: [&[&str]; 4] = [
    &BUNDLED_GIT_BASH_REL,
    &["runtime", "git", "usr", "bin", "bash.exe"],
    &["runtime", "python", "python3.exe"],
    &["runtime", "node", "node.exe"],
];

/// Windows 설치본 runtime 4좌표 결손 목록(부작용: 디렉터리 stat 1회 + 파일 stat ≤4회).
///
/// 반환 계약(3값 — '판정 불가'와 '무결'을 섞지 않는다):
///   · `None`      = 판정하지 않음 — 비 Windows, 또는 `exe_dir\runtime` 디렉터리 자체가 없는
///     **비설치 레이아웃**(cargo run·CI 테스트 바이너리·포터블 실행). macOS 짝
///     (`bundle_integrity_guidance` 의 "번들 미탐지 = 완전 무음")과 대칭이다 — 이 가드가 없으면
///     Windows 개발 빌드 매 기동이 "재설치 필요" 오보가 된다. 대가로 "runtime 디렉터리가
///     통째로 사라진 설치본"은 이 검사의 사각이다(그 계급은 설치기 게이트의 영토 — P4-1).
///   · `Some([])`  = 판정했고 무결.
///   · `Some([..])`= 판정했고 결손 — 항목은 Windows 표기(`runtime\…`) 고정 라벨이라
///     비 Windows CI 의 회귀 핀에서도 문면이 결정론이다.
///
/// OS 를 인자로 받는 이유는 [`bundled_git_bash_path_for`] 와 동일 — 회귀 핀이 다른 플랫폼
/// CI 에서도 Windows 분기를 실제로 밟게 하기 위해서다.
pub fn windows_runtime_missing_for(exe_dir: &Path, os: &str) -> Option<Vec<String>> {
    if os != "windows" {
        return None;
    }
    if !exe_dir.join("runtime").is_dir() {
        return None;
    }
    let mut missing = Vec::new();
    for coord in BUNDLED_WINDOWS_RUNTIME_REL {
        let mut p = exe_dir.to_path_buf();
        for seg in coord {
            p.push(seg);
        }
        if !p.is_file() {
            missing.push(coord.join("\\"));
        }
    }
    Some(missing)
}

/// 결손 목록 → 사용자 안내문(순수 함수 = 회귀 핀 대상). 결손 0 이면 None(무음).
///
/// ★제목 계약(R3-P04-2 ①): 이 안내는 기존 `bundle-damaged` 채널로 나가고, 그 토스트 제목은
///   프론트에 "설치본이 온전하지 않습니다 — 재설치 필요"로 하드코딩돼 있다(ui/src/main.ts).
///   따라서 이 채널에는 **설치 무결성·재설치류 결론의 advisory 만** 싣는다 — AV 격리 복원은
///   "재설치보다 먼저 시도할 빠른 길"로 본문에 흡수하고(치유가 예외 등록일 수 있음을 정직하게),
///   재설치와 무관한 다른 처방을 이 채널에 실으면 오도다.
/// ★복구 어순 계약(P4-ref2 SF-A): 격리 복구는 **예외 등록이 먼저, 복원이 그다음**이다 —
///   복원을 먼저 하면 백신이 그 파일을 즉시 다시 격리해 제자리걸음이 된다.
///   docs/INSTALL-Windows-KR.md 문제해결 ①과 같은 어순을 유지해야 하며(두 정본 충돌 금지),
///   회귀 핀(windows_runtime_damage_notice_contract)이 이 어순을 단언한다.
/// ★경로 표기: 사용자 홈은 env 표기(`%USERPROFILE%`)만 쓴다(예시 경로 규칙 — 시크릿 스캐너가
///   실계정 절대경로를 차단하는 전례).
pub fn windows_runtime_damage_notice(missing: &[String]) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    let list = missing
        .iter()
        .map(|m| format!("\u{2003}- {m}"))
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "cys 설치본에서 동봉 실행 구성요소가 빠져 있습니다 — 설치가 불완전했거나, \
         백신(AV)이 설치 후 파일을 격리했을 수 있습니다.\n\
         빠진 파일(설치 폴더 기준):\n{list}\n\n\
         이 상태에서는 자동화 훅(bash)·python·node 기반 기능이 조용히 동작하지 않습니다 \
         (앱 자체는 계속 쓸 수 있습니다 — 이 안내는 기동을 막지 않습니다).\n\
         ★함께 멈추는 것(같은 파일 하나가 원인입니다): 10분마다 도는 **자동 점검 작업** — \
         부서 상비편성 복구(노드가 모두 죽은 부서를 되살리는 유일한 자동 경로)와 CEO 승격 \
         집행 — 도 POSIX 셸이 없어 실패합니다. 증상은 '아무 일도 안 일어남' 뿐이라 \
         스스로는 알아채기 어렵습니다.\n\n\
         복구 절차(순서대로):\n\
         \u{2003}1) 먼저 cys 설치 폴더를 백신 검사 **예외에 추가**한 뒤, 백신의 격리(검역) \
         목록에서 위 파일이 격리돼 있으면 **복원**합니다 — 복원을 먼저 하면 백신이 즉시 \
         다시 격리해 제자리걸음이 됩니다.\n\
         \u{2003}2) 격리 이력이 없거나 복원해도 이 안내가 반복되면, 최신 설치파일로 \
         **재설치**합니다 — www.cysinsight.com\n\
         \u{2003}3) 재설치 직후 같은 안내가 다시 뜨면 백신이 새 파일을 또 격리한 것입니다 — \
         예외 등록 후 한 번 더 재설치하세요.\n\
         설정·대화기록(%USERPROFILE%\\.cys)은 설치 폴더 밖에 있어 재설치로 지워지지 않습니다."
    ))
}

/// 자식 프로세스(pane 스폰·스케줄 발화·GUI 직스폰)에 얹을 env 주입 쌍(OS 무관 컴파일).
///
/// ★'순수' 표기 정정(U-20 · 2026-08-24): 이 자리엔 오래 "(순수 — 회귀 핀·OS 무관 컴파일)"
/// 이라고 적혀 있었지만 **사실이 아니었다**. ①은 [`runtime_prefixed_path`] 를 거쳐 디렉터리
/// `is_dir()` stat 을 돌리고, Windows 에서는 레지스트리(HKLM/HKCU `Environment\Path`)까지
/// 읽는다. ⑤가 여기에 파일 stat 1회와 프로세스 env 판독 2회를 더 얹으므로 지금 정정한다 —
/// 이 함수는 **인자로 받는 것(exe_dir·PATH·HOME·USERPROFILE)에 대해서만 결정론**이고,
/// 나머지는 디스크·레지스트리·프로세스 env 를 본다. 회귀 핀이 이 함수를 직접 호출해도 되는
/// 이유는 '순수해서'가 아니라 **핀이 실재하지 않는 exe_dir 를 넘겨 디스크 축을 고정**하기
/// 때문이다(`/nonexistent-exe-dir-for-pin`).
///
/// ① PATH: 동봉 runtime 선두 주입. 데몬은 GUI(Explorer/Finder) 기동이라 PATH 가 빈곤해
///    python3·printf·tail 을 못 찾는다 — office-bridge/auto-restore 와 **동일 SOT**
///    (`runtime_prefixed_path`)를 재사용한다(중복 구현 금지). 무변경이면 쌍 없음.
/// ② HOME: Windows 의 비로그인 셸(`bash -c`)·순수 cmd 스폰은 HOME 이 없어 페이로드의
///    `${CYS_PACK_DIR:-$HOME/.cys/pack}` 이 `/.cys/pack` 으로 붕괴한다 → **미설정일 때만**
///    USERPROFILE 로 채운다. HOME 이 이미 있으면 무접촉(unix 는 항상 이 경로 → 무변경).
/// ③ PYTHONDONTWRITEBYTECODE(★SEAL-1): ①이 PATH 선두에 **번들 python** 을 꽂는 바로 그 자리다 —
///    그래서 이 자식들이 부르는 `python3` 는 곧 앱 번들 안의 인터프리터이고, 그게 `__pycache__`
///    를 번들에 쓰면 코드서명 봉인이 깨져 다음 실행이 Gatekeeper 에 차단된다(2026-08-01 실사고).
///    pane·스케줄 잡·훅은 셸을 거치므로 `python_command` 팩토리를 못 탄다 → **상속**으로 덮는
///    유일한 지점이 여기다. 항상 얹는다(무조건 쌍 1개 추가 — PATH 무변경이어도 이건 나간다).
///    근거·대안 비교는 `ENV_PY_NO_BYTECODE` 상수 주석.
/// ④ PYTHONUTF8(감사 blocker #4 · W-B2): 한국어 Windows(cp949)에서 이 규약으로 스폰되는 python 의
///    stdio·open() 기본 인코딩이 ANSI 코드페이지로 붕괴해 부트 체인(`javis_orchestra.py check`)이
///    UnicodeEncodeError 로 즉사한다. pane 스폰은 state.rs literal(RC-6)로 이미 막았지만 스케줄
///    발화·GUI 직스폰은 무보호였다 → 공용 규약에 편입해 세 소비 경로가 같이 덮인다. ③과 같이
///    **항상** 얹는다(무조건 쌍 — PATH 무변경이어도 나간다). state.rs literal 과의 중복 주입이
///    무해한 근거(같은 값 "1"·later-wins)는 `ENV_PY_UTF8` 상수 주석.
/// ⑤ CLAUDE_CODE_GIT_BASH_PATH(U-20 · **Windows 전용**): 시스템 Git 이 없는 Windows 기계에서
///    Claude Code 는 훅 실행용 bash 를 못 찾아 훅을 **한 번도 실행하지 못한다**(각성·부트
///    체인이 통째로 무음). 동봉 PortableGit 의 런처 bash 가 실재할 때만, 그리고 **사용자가
///    이미 값을 갖고 있지 않을 때만** 그 절대경로를 얹는다. ③④와 달리 **조건부 쌍**이다 —
///    조건 미충족 시 아무것도 얹지 않아 종전과 완전히 동일하다(fail-open).
///    ★Windows 실기 검증은 이 커밋 범위 밖이다(mac 개발기에서 실기 재현 불가). 여기서
///    증명된 것은 ⓐ경로 선택 규약 ⓑ불가침 계약 ⓒ타 플랫폼 미주입 셋뿐이고, 실제 훅이 뜨는가는
///    `feat/**` 브랜치 windows-health 잡과 실기 재현의 몫이다 — 과장하지 않는다.
/// ⑦ CYS_PY + CYS_PY_ORIGIN(U15 · 0.14.41 · **macOS·CLT 부재 전용 조건부 쌍**): 개발자 도구(CLT) 없는
///    맥에서 좌석은 `zsh -l` 이라 path_helper 가 `/usr/bin` 을 동봉 runtime 앞으로 되돌리고, 훅이 PATH 첫
///    `python3` = 셔임(설치 창 + 비0)을 불렀다. 판정은 [`macos_devtools::clt_absent_bundled_python`] 하나
///    (macOS ∧ 롤백 아님 ∧ 동봉 python3 실재 ∧ CLT python3 부재 — 셔임 실행 0, stat 만)이고, 사용자
///    프로세스 env 에 `CYS_PY` 가 있으면 덮지 않는다. 훅 프리루드 `cys_resolve_py` 첫 갈래가 미리 설정된
///    값을 존중하므로 이 한 쌍으로 좌석 훅 전체가 동봉 python 을 쓴다. 마커는 `cys-dept` 헤더가 소비한다.
///    ⑤·⑥ 과 같이 조건 미충족이면 아무것도 얹지 않는다 — CLT 있는 맥·윈도우·리눅스는 **바이트 동일**.
/// ⑧ DEVELOPER_DIR(S1 버그2 · 오너 2026-11-22 · **macOS·CLT 부재 전용 조건부 쌍**): ⑦ 은 훅만 고친다 — 에이전트가
///    Bash 도구에서 직접 치는 `python3`·`git`, Claude Code·codex·gemini 자신의 git 호출, 그 하위 셸은 여전히
///    `/usr/bin` 의 애플 셔임(설치 창 + 비0)으로 풀렸다. 셔임은 `DEVELOPER_DIR` 를 가장 먼저 보고 그 디렉터리의
///    `usr/bin/xcrun <도구> <인자…>` 를 대신 실행하므로(macOS 27.2 실측), 앱에 든 **대역 개발자 디렉터리**
///    (`<runtime>/devtools` — 그 xcrun 이 동봉 python·git 을 연다)를 좌석 env 에 실으면 좌석 안의 어떤 하위 셸에서도
///    그 이름들이 앱에 든 것으로 풀린다. 좌석 밖(사용자의 다른 터미널·시스템)은 한 바이트도 바뀌지 않는다.
///    조건: ⑦ 과 **같은 판정**(CLT 부재) ∧ 대역 xcrun 이 실행 가능 파일 ∧ 사용자 프로세스 env 에 `DEVELOPER_DIR`
///    가 없을 것. CLT·Xcode 가 있는 맥은 싣지 않는다 — 그 맥의 애플 Git(키체인 자격 증명)·`xcode-select -p` 를
///    소비하는 빌드 도구를 바꾸지 않기 위해서다. 규칙의 정의처 = [`macos_devtools`] 머리말 ⑤.
///    (① PATH 쌍은 이 판부터 런처가 든 번들이면 어느 맥에서나 `devtools/bin` 한 칸이 는다 — `runtime_bin_dirs` 주석.)
///
/// ★T-0147-7 W1a(A17): 이 함수는 `schedule.rs` 의 private fn 이었다. **pane 스폰 경로
///   (state.rs)에는 같은 backfill 이 없어** Windows 에서 pane 속 훅·python 이 `$HOME` 붕괴로
///   발화 무산됐다(감사 A17: "state.rs pane 스폰에 backfill 부재 — schedule.rs:882 에는 있음").
///   사본을 늘리는 대신 lib 공용 함수로 승격해 **두 스폰 경로가 같은 규약을 소비**하게 한다
///   (RC4 '규약 산재' 소멸 · 검체 H-WIN-8). GUI 직스폰(src-tauri `inject_runtime_path`)의
///   편입은 W-B2 에서 완료 — 세 스폰 경로(pane·스케줄 발화·GUI 직스폰)가 이 규약 하나를
///   소비한다(회귀 핀: src-tauri `gui_spawn_env_matches_pane_spawn_env`).
pub fn spawn_env_pairs(
    exe_dir: &Path,
    current_path: &str,
    home: Option<&str>,
    userprofile: Option<&str>,
) -> Vec<(String, String)> {
    // ⑦ 의 판정(macOS·CLT 부재·동봉 실재·사용자 무설정)만 여기서 실측(디스크 stat + 프로세스 env
    // 판독)하고, 나머지 전부는 [`spawn_env_pairs_with`] 가 순수하게 조립한다 — 리뷰1 MAJOR-1(⑦ 배선
    // 핀이 호스트 판정에 갇혀 CI 의 어느 레인에서도 양성 갈래를 돌리지 못했다)에 대응해, 그 순수 틈이
    // 가짜 판정을 주입받아 호스트와 무관하게 배선을 잴 수 있게 만들었다(테스트는 macos_devtools.rs
    // `spawn_env_pairs_with_wires_seventh_pair_regardless_of_host` 참고).
    spawn_env_pairs_with(
        exe_dir,
        current_path,
        home,
        userprofile,
        macos_devtools::clt_absent_bundled_python(exe_dir).as_deref(),
        std::env::var_os(macos_devtools::ENV_CYS_PY).is_some(),
    )
}

/// [`spawn_env_pairs`] 의 순수 조립부 — ⑦ 의 CLT-부재 판정(`clt_absent_bundled`)과 사용자 `CYS_PY`
/// 존재 여부(`user_has_cys_py`)를 **인자로 받는다**(디스크 stat·프로세스 env 판독은 호출부의 몫이다).
/// 운영 경로는 항상 [`spawn_env_pairs`] 를 거쳐 실제 호스트로 이 값들을 채운다 — 이 함수를 직접
/// 부르는 것은 테스트뿐이고, 그 목적은 가짜 판정(`Some(..)`)을 주입해 **어느 호스트에서든** ⑦ 배선을
/// 잴 수 있게 하는 것이다(호스트가 어떻든 결과가 같아야 하는 순수 함수라 회귀 위험이 없다).
pub fn spawn_env_pairs_with(
    exe_dir: &Path,
    current_path: &str,
    home: Option<&str>,
    userprofile: Option<&str>,
    clt_absent_bundled: Option<&Path>,
    user_has_cys_py: bool,
) -> Vec<(String, String)> {
    let mut env = Vec::new();
    if let Some(newp) = runtime_prefixed_path(exe_dir, current_path) {
        env.push(("PATH".to_string(), newp));
    }
    if home.map(|h| h.is_empty()).unwrap_or(true) {
        if let Some(up) = userprofile.filter(|u| !u.is_empty()) {
            env.push(("HOME".to_string(), up.to_string()));
        }
    }
    // ③ SEAL-1: 셸 경유 python(pane·훅·스케줄 잡)이 번들에 .pyc 를 못 쓰게 상속으로 봉인.
    env.push((
        ENV_PY_NO_BYTECODE.to_string(),
        PY_NO_BYTECODE_ON.to_string(),
    ));
    // ④ 감사 blocker #4(W-B2): cp949 콘솔 상속 python 의 UnicodeEncodeError 즉사 봉인 — UTF-8
    //    모드 강제(③처럼 무조건 쌍). 값 규약("1"만 유효·그 외 기동 fatal)은 ENV_PY_UTF8 주석.
    env.push((ENV_PY_UTF8.to_string(), PY_UTF8_ON.to_string()));
    // ⑤ U-20: Windows 동봉 bash 를 벤더 훅 실행기에 알린다. 판정은 순수 코어 두 개가 소유하고
    //    여기서는 **관측만** 한다 — OS·디스크(해소기) · 사용자 env(1회 판독) · 마스터 롤백
    //    스위치(1회 판독). 조건 미충족이면 쌍이 하나도 늘지 않는다(종전 동작 그대로).
    inject_claude_code_git_bash_path_for(
        &mut env,
        bundled_git_bash_path_for(exe_dir, std::env::consts::OS).as_deref(),
        std::env::var_os(ENV_CLAUDE_CODE_GIT_BASH_PATH).is_some(),
        boot_gates_master_off_from(std::env::var(ENV_BOOT_GATES).ok().as_deref()),
    );
    // ⑥ npm_config_prefix(B7 · F4 · 명세 §2-10 + 시뮬 T2-4): npm 전역 설치가 **설치본 안**에
    //    쓰이면 코드서명 봉인이 깨진다(SEAL-1 이 .pyc 로 겪은 그 사고의 npm 판). 그래서 키가
    //    **부재할 때만** 설치본 밖 기본값을 얹는다. 사용자 값이 이미 있으면 그것이 설치본
    //    안이더라도 **덮지 않고 경고만** 한다(T2-4 — 의도적 설정을 말없이 무효화하지 않는다).
    //    ⑤와 같이 조건부 쌍이다 — 조건 미충족 시 아무것도 얹지 않아 종전과 완전히 동일하다.
    //    경고 문안이 필요한 소비자는 `npm_config_prefix_verdict_from_process` 로 같은 판정을
    //    되읽는다(판정은 순수 함수 하나뿐이라 두 호출이 갈릴 수 없다).
    inject_npm_config_prefix_for(
        &mut env,
        &npm_config_prefix_verdict_from_process(exe_dir),
        boot_gates_master_off_from(std::env::var(ENV_BOOT_GATES).ok().as_deref()),
    );
    // ⑦ U15(0.14.41): CLT 없는 맥에서만 동봉 python 을 훅에 명시한다(판정·롤백은 단일 판정이 소유 ·
    //    비-macOS 는 디스크 stat 0 으로 None). 조건 미충족 = 쌍 0개 = 종전과 바이트 동일.
    macos_devtools::inject_cys_py_for(&mut env, clt_absent_bundled, user_has_cys_py);
    // ⑧ S1 버그2: 같은 판정(CLT 부재)일 때만 대역 개발자 디렉터리를 싣는다 — 셔임이 앱에 든 python3·git 으로
    //    넘어간다. ⑤처럼 여기서는 **관측만** 한다(디스크: 대역 실재 · 사용자 env 1회 판독). 사용자 `CYS_PY` 와는
    //    독립이다(셔임은 그 변수를 보지 않는다). 조건 미충족 = 쌍 0개 = 종전과 바이트 동일.
    macos_devtools::inject_developer_dir_for(
        &mut env,
        macos_devtools::standin_developer_dir_for(clt_absent_bundled, exe_dir).as_deref(),
        std::env::var_os(macos_devtools::ENV_DEVELOPER_DIR)
            .map(|v| !v.is_empty())
            .unwrap_or(false),
    );
    env
}

/// `spawn_env_pairs` 를 **현재 프로세스 env** 로 계산한다(호출부 3중 복붙 제거).
/// 반환 쌍을 각 스폰 빌더(`tokio::process::Command`·portable-pty `CommandBuilder`)에 얹는다.
pub fn spawn_env_pairs_from_process(exe_dir: &Path) -> Vec<(String, String)> {
    let path = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME").ok();
    let userprofile = std::env::var("USERPROFILE").ok();
    spawn_env_pairs(exe_dir, &path, home.as_deref(), userprofile.as_deref())
}

/// unix pane PATH 합성(순수·테스트 가능 · **unix 전용 의미론** · OS 무관 컴파일). 순서:
/// `[prefixes: exe_dir + 번들 runtime bins] 중 신규분 선두` ; `current_path 전체(순서 그대로 보존)` ;
/// `~/.local/bin(claude native 설치 위치) 신규분 말미 append`. claude 설치기가 ~/.zshrc 를 수정하지
/// 않아(수동 안내만 출력·실측) 프로파일 복원만으론 claude 가 영원히 미발견 → windows_user_bin_dirs 의
/// belt-and-braces 를 unix 로 대칭 확장, is_dir 게이트 없이 무조건 append(셸은 없는 PATH 항목을 무시).
/// append 인 이유는 MAJ#1 과 동일: 발견이 목적 — 기존 항목의 precedence 를 강등하지 않는다.
/// dedup 은 unix 관례대로 case-sensitive 단순 비교. 결과가 현행과 같으면 None(무변경 계약 유지).
///
/// ★S1 M2(1)(ADDENDUM 5 · reviewer-codex DEV-M1): prefix 는 **언제나 맨 앞**이다 — 상속 PATH 뒤쪽에 이미 있던 사본은
/// 지운다. 종전엔 「이미 있으면 그 자리」였고, 앞선 폴더(cys-dept 의 ~/.local/bin:/opt/homebrew/bin 등)의 python3·git·node
/// 가 앱의 것을 이겼다. 호출부(runtime_prefixed_path)는 앱 runtime 폴더만 언제나 넘기고, exe_dir 은 없을 때만 넘긴다.
/// 한계: 로그인 셸(`-l`)은 이 뒤에 /etc/zprofile 의 path_helper 와 사용자 .zprofile 로 PATH 를 다시 짠다(이월 목록).
pub fn compose_unix_pane_path(prefixes: &[String], home: &Path, current_path: &str) -> Option<String> {
    let sep = ':';
    let rest: Vec<&str> = current_path
        .split(sep)
        .filter(|e| !prefixes.iter().any(|p| p == e))
        .collect();
    let local_bin = home.join(".local").join("bin").to_string_lossy().into_owned();
    let append_local = !current_path.split(sep).any(|e| e == local_bin)
        && !prefixes.iter().any(|p| *p == local_bin);
    let mut composed = String::new();
    if !prefixes.is_empty() {
        composed.push_str(&prefixes.join(&sep.to_string()));
        composed.push(sep);
    }
    composed.push_str(&rest.join(&sep.to_string()));
    if append_local {
        composed.push(sep);
        composed.push_str(&local_bin);
    }
    if composed == current_path {
        return None;
    }
    Some(composed)
}

/// Windows `%VAR%` 전개(ExpandEnvironmentStrings 의미론 근사) — OS 무관 컴파일(순수·테스트 가능).
/// 짝을 이룬 `%..%` 만 치환하고, **미지 변수·미종결 %·빈 이름(%%)은 원문 그대로 보존**(안전 폴백:
/// 레지스트리 REG_EXPAND_SZ 의 %USERPROFILE% 등을 프로세스 env 로 전개하되 못 푼 건 깨뜨리지 않는다).
pub fn expand_windows_env(s: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '%') {
                let close = i + 1 + rel;
                let name: String = chars[i + 1..close].iter().collect();
                if !name.is_empty() {
                    if let Some(val) = lookup(&name) {
                        out.push_str(&val); // %VAR% → 값
                    } else {
                        out.extend(chars[i..=close].iter()); // 미지 변수: %NAME% 원문 유지
                    }
                    i = close + 1;
                    continue;
                }
                // 빈 이름(%%): 첫 % 만 리터럴로 밀어 원문(%%)을 보존.
                out.push('%');
                i += 1;
                continue;
            }
            // 미종결 %: 리터럴.
            out.push('%');
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Windows 사용자 bin 후보(belt-and-braces) — claude native 설치 위치 `%USERPROFILE%\.local\bin`,
/// npm 전역 `%APPDATA%\npm`, 그리고 ★B7 이 추가한 우리 기본 prefix `%LOCALAPPDATA%\cys-npm\bin`.
///
/// ★★소비처가 **둘**이다(INV-1 · 0.14.53 WP8). 이 목록은 (a) pane·자식 PATH 합성
/// ([`runtime_prefixed_path`] → [`compose_pane_path`])과 (b) **claude CLI 설치 감지 게이트**
/// (`cys.rs` `windows_agent_candidates`)가 **같이** 쓴다. 두 소비처를 한 목록으로 묶은 이유:
/// 종전에는 게이트가 자기 목록(`%APPDATA%\npm`·`%LOCALAPPDATA%\npm` 둘뿐)을 따로 들고 있어
/// 두 집합이 **양방향으로** 어긋났고, 그 어긋남이 그대로 사용자 결함이 됐다 —
///   · 게이트에만 없던 `%USERPROFILE%\.local\bin`(= **권장** native 설치 위치)·`cys-npm`:
///     pane 은 실행할 수 있는데 게이트가 '미설치'로 판정해 **좌석을 아예 만들지 않았다**.
///   · pane 에만 없던 `%LOCALAPPDATA%\npm`: 게이트는 통과시키는데 pane PATH 에 그 폴더가 없어
///     **좌석은 뜨고 claude 는 시작되지 않았다**.
/// ⇒ 불변식: **게이트가 받아들이는 폴더는 모두 pane PATH 에 실린다.** 한쪽에만 폴더를 더하면
/// 그 결함이 되살아나므로, 이 함수에 항목을 더하는 것이 **두 소비처에 동시에 더하는** 유일한 방법이다
/// (핀: `windows_gate_dirs_are_a_subset_of_pane_path_dirs`).
/// ★순서는 **선호 순서**다 — native 설치본이 먼저, 레거시(`.claude\local`)가 마지막. 항목 0..3 의
/// 상대 순서는 종전과 바이트 동일하게 유지한다(이미 도는 기계가 고르는 본을 바꾸지 않는다).
/// 설치기가 레지스트리 등록을 빠뜨려도 잡히게 is_dir 게이트 없이 무조건 포함
/// (셸은 없는 PATH 항목을 무시·claude 설치 직후 재시작 없이 발견). OS 무관 컴파일(순수·테스트 가능).
///
/// ★B7(명세 §2-10) 시그니처 확장 — `localappdata` 3번째 인자 추가. 이유: [`spawn_env_pairs`] ⑥이
/// `npm_config_prefix` 를 `%LOCALAPPDATA%\cys-npm` 로 **얹기만 하고** 그 아래 `bin` 을 PATH 후보로
/// 넣지 않으면, 사용자가 `npm i -g <도구>` 를 해도 그 도구를 **영원히 발견하지 못한다**(claude
/// native 설치가 `~/.local/bin` 을 rc 에 안 넣어 겪은 그 결함과 동형). 주입과 발견은 한 쌍이다.
///
/// npm 은 Windows 에서 prefix **직하**에 `.cmd` 셈을 놓는 구현과 `prefix\bin` 을 쓰는 구현이
/// 섞여 있어(설정·버전 의존) **둘 다** 후보로 넣는다 — is_dir 게이트가 없으므로 없는 쪽은
/// 셸이 조용히 무시하고, 있는 쪽만 효력을 갖는다(과잉 후보의 대가 = 0).
pub fn windows_user_bin_dirs(
    home: &Path,
    appdata: Option<&Path>,
    localappdata: Option<&Path>,
) -> Vec<PathBuf> {
    let mut v = vec![home.join(".local").join("bin")];
    if let Some(a) = appdata {
        v.push(a.join("npm"));
    }
    if let Some(l) = localappdata.filter(|p| !p.as_os_str().is_empty()) {
        let root = l.join(NPM_PREFIX_WIN_SUBDIR);
        v.push(root.join("bin"));
        v.push(root);
        // ★(0.14.53 WP8) `%LOCALAPPDATA%\npm` — 종전에는 **감지 게이트에만** 있고 pane PATH 에는
        //   없었다(`cys.rs` 구 B8 ②). 그래서 claude 가 여기 있으면 게이트는 '설치됨'을 내는데 pane 이
        //   맨 이름 `claude` 를 해소하지 못해 좌석만 뜨고 CLI 는 시작되지 않았다. INV-1 의 역방향 구멍.
        v.push(l.join("npm"));
        // ★(0.14.53 WP8) WinGet 명령 별칭 폴더 — `winget install Anthropic.ClaudeCode` 는 Anthropic
        //   공식 설치 경로 하나다(code.claude.com/docs/en/setup). WinGet 이 보통 이 폴더를 PATH 에
        //   넣지만, 넣기 **전**(설치 직후·앱 기동 뒤 등록) 창에서는 아무도 못 찾았다.
        //   ⚠이 폴더 경로 자체는 Microsoft 1차 문서로 확인하지 못했다(REPORT UNMEASURED-2) —
        //   틀렸을 때의 대가는 '영원히 안 맞는 후보 1개'이고(게이트는 is_file 을 요구하고 셸은 없는
        //   PATH 항목을 무시한다) 오탐은 만들지 않으므로, 단정하지 않고 후보로만 싣는다.
        v.push(l.join("Microsoft").join("WinGet").join("Links"));
        // ★(0.15.3 UNIT-C item 2) Google's agy installer puts `agy.exe` here (RUNNER-3CLI.md G1: 10 of 10 Windows legs
        //   failed on the adapter's `~/.local/bin/agy`; unit A's SEAM.md rule 6). Detection and the pane PATH both read
        //   this list, so a working agy is no longer reported missing and a bare `agy` resolves in a new pane.
        v.push(l.join("agy").join("bin"));
    }
    // ★(0.14.53 WP8) 레거시 로컬 npm 설치 위치 — 공식 문서가 "the legacy local npm install created by
    //   older versions of Claude Code" 로 명시하고 제거 명령까지 싣는다
    //   (code.claude.com/docs/en/troubleshoot-install · Check for conflicting installations).
    //   **선호 순서상 맨 마지막**이다: 여기만 있는 사용자는 구제하되, native 설치본이 함께 있으면
    //   그쪽이 먼저 잡혀야 한다(문서도 native 를 권장본으로 지목한다).
    v.push(home.join(".claude").join("local"));
    // ★(0.14.53 WP8 · R1-3) 레거시 트리는 **bin 폴더가 아니라 npm 로컬 설치 트리**다 — 공식 문서의
    //   제거 명령이 `-Recurse` 인 것이 그 단서다. npm 로컬 설치는 실행 파일을
    //   `<dir>\node_modules\.bin\<name>` 에 둔다. 바로 위 한 줄만으로는 `.claude\local\claude.exe` 를
    //   찾게 되는데 그 레이아웃은 그런 파일을 만들지 않는다 ⇒ **있으나 맞지 않는 후보**였다
    //   (이 티켓이 고치려는 결함과 같은 꼴이다). 두 자리를 모두 후보로 둔다.
    //   ⚠둘 중 어느 것이 실제로 맞는지는 Windows 실기 미확인이다(REPORT UNMEASURED-6) —
    //   "후보를 추가했다"만 주장하고 "L6 를 닫았다"고는 주장하지 않는다.
    v.push(home.join(".claude").join("local").join("node_modules").join(".bin"));
    v
}

/// Windows 에서 에이전트 실행 파일이 가질 수 있는 이름 변형 — **해소 순서**다(순수 · OS 무관 컴파일).
/// `.cmd` 가 먼저인 이유: `npm i -g` 는 Windows 에서 `<prefix>\<name>.cmd` 셸 래퍼를 깐다. 다음이
/// `.exe`(native 설치기 산출물), 그 뒤 `.bat`·`.ps1`, 마지막이 확장자 없는 파일이다.
/// 구 B8 ②의 이름 목록과 **같은 순서**를 유지한다(이미 잡히는 기계가 고르는 파일을 바꾸지 않는다).
pub fn windows_agent_exe_names(stem: &str) -> Vec<String> {
    vec![
        format!("{stem}.cmd"),
        format!("{stem}.exe"),
        format!("{stem}.bat"),
        format!("{stem}.ps1"),
        stem.to_string(),
    ]
}

/// `dirs` 를 순서대로 훑어 `stem` 의 실행 가능한 변형을 처음 찾은 것 하나를 돌려준다
/// (0.14.53 WP8 · claude CLI 설치 감지 게이트의 디렉터리 스캔).
///
/// 실행 가능 판정은 **주입**받는다(`is_exec`) — 그래야 해소 **순서**가 Windows 기계 없이 검증된다
/// (호스트의 `is_executable_file` 은 unix 에서 X_OK, Windows 에서 `is_file` 이라 의미가 다르다).
/// 디렉터리 실재는 확인하지 않는다: 없는 폴더는 `is_exec` 가 어차피 거짓이고, 실재 확인을 넣으면
/// 호출 1회당 stat 이 늘기만 한다. **빈 후보를 만들지 않는다** — `stem` 이 비면 즉시 None.
pub fn find_agent_in_dirs(
    dirs: &[PathBuf],
    stem: &str,
    is_exec: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if stem.is_empty() {
        return None;
    }
    let names = windows_agent_exe_names(stem);
    for d in dirs {
        for n in &names {
            let cand = d.join(n);
            if is_exec(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

/// PATH 문자열이 지목하는 디렉터리들(순수) — 빈 항목은 버린다. 감지 게이트가 **신선 레지스트리 PATH**
/// ([`windows_registry_path`])를 디렉터리 목록으로 바꿔 스캔하는 데 쓴다. 따옴표는 벗기지 않는다:
/// Windows PATH 항목은 셸 인용 규약이 아니라 `;` 구분 평문이고, `compose_pane_path` 도 평문으로 싣는다.
pub fn path_entries(path: &str, sep: char) -> Vec<PathBuf> {
    path.split(sep)
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Windows 에서 **완전 수식(fully qualified)** 경로인가 — 호스트 OS 와 무관한 순수 판정.
///
/// ★(0.14.53 WP8 · R2-FIX B2) 왜 `Path::is_absolute` 가 아닌가: 그것은 **호스트** 규약으로 답한다.
/// mac 에서 `C:\Users\x` 는 `is_absolute()==false` 이고 `/var/folders/…` 는 `true` 다 — 이 자리에서
/// 필요한 답의 정확히 반대다. 이 판정은 Windows 규약을 **mac·linux 에서도 그대로** 내려야 한다:
/// 감지 게이트는 `#[cfg(windows)]` 안에 있지만 그 회귀 핀은 mac CI 에서 돌아야 하기 때문이다
/// (Windows 레그만 이 규칙을 밟으면 아무도 안 보는 날이 온다 — `windows_miss_places` 와 같은 이유).
///
/// 규칙은 .NET `Path.IsPathFullyQualified` 의 문서화된 규칙과 같다(learn.microsoft.com ·
/// System.IO.Path.IsPathFullyQualified — "paths that are not fixed to a specific drive or UNC path"):
/// · `C:\x`·`C:/x` → 참(드라이브 + 루트)
/// · `\\server\share\x`·`//server/share/x` → 참(UNC)
/// · `\\?\C:\x`·`\\.\C:\x` → 참(DOS 디바이스 접두 — `X:\`·`\\server\share` 와 **같은 파일**을 가리킨다)
/// · `C:x` → **거짓**(드라이브 상대 — 그 드라이브의 cwd 기준이다)
/// · `\x` → **거짓**(현재 드라이브의 루트 상대)
/// · `x`·`.\x`·`..\x`·빈 문자열 → 거짓
pub fn windows_path_is_fully_qualified(p: &str) -> bool {
    let b = p.as_bytes();
    let sep = |c: u8| c == b'\\' || c == b'/';
    if b.len() < 2 {
        return false;
    }
    if sep(b[0]) {
        // `\\…`(UNC) 와 `\?…`(디바이스) 만 완전 수식이다. `\x` 는 **현재 드라이브** 상대다.
        return sep(b[1]) || b[1] == b'?';
    }
    b.len() >= 3 && b[1] == b':' && sep(b[2]) && b[0].is_ascii_alphabetic()
}

/// 후보 폴더 목록에서 **완전 수식이 아닌 항목을 버린다**(순수 · 순서 보존).
///
/// ★(0.14.53 WP8 · R2-FIX B2) 이것이 막는 결함: 신선 레지스트리 PATH 든 env 로 만든 설치 폴더
/// 목록이든 항목이 상대경로(`tools`·`C:tools`·`\tools`)일 수 있다. 상대 항목에 `join` 하면 후보가
/// **감지 프로세스의 cwd 기준**으로 해소되는데, 실제로 CLI 를 띄우는 pane 은 **다른 cwd** 의
/// PowerShell 이다 ⇒ 게이트는 "설치됨"을 내고 pane 은 같은 이름을 해소하지 못한다. 이 슬라이스가
/// 고치려던 결함(게이트와 pane 이 서로 다른 목록을 본다)이 **좌표 하나 안에서** 재현된 꼴이다.
/// 종전 판은 **빈** 항목만 버렸다 — 규칙이 자기 범위의 한쪽에만 내려앉아 있었다(r1 codex B2).
///
/// 여기서는 버리는 쪽(fail-closed)이 맞다: 상대 항목을 버려서 잃는 것은 "감지 프로세스의 cwd 에
/// 우연히 있던 실행 파일"이고 그것은 **애초에 pane 이 찾지 못하는 것**이다 — 게이트가 그걸 받아들이면
/// 좌석만 뜨고 CLI 는 시작되지 않는다(INV-1 이 닫으려는 바로 그 양방향 결함).
pub fn windows_fully_qualified_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    dirs.iter()
        // `to_str` 이 아니라 `to_string_lossy`: 非UTF-8 꼬리를 가진 **진짜 절대경로**를 잃지 않는다.
        // 드라이브·UNC 접두는 ASCII 라 lossy 변환에서도 선두 바이트 위치가 보존된다.
        .filter(|p| windows_path_is_fully_qualified(&p.to_string_lossy()))
        .cloned()
        .collect()
}

/// [`find_agent_in_dirs`] 에 **완전 수식 필터를 선행**한 판 — 감지 게이트가 쓰는 유일한 스캐너.
///
/// ★(0.14.53 WP8 · R2-FIX B2) 필터를 `find_agent_in_dirs` **안**에 넣지 않은 이유: 그 함수의 음성
/// 대조 검체는 **실제 파일시스템**(mac tempdir `/var/folders/…`)으로 "폴더를 실행 파일로 고르지
/// 않는다"를 재는데, Windows 완전 수식 규칙은 그 경로를 거짓으로 판정한다 ⇒ 그 검체가 아무것도
/// 재지 못하게 된다. 스캐너는 좌표 의미론을 모르는 채 두고 **Windows 의미론은 이 얇은 한 겹**이 담는다.
pub fn find_agent_in_windows_dirs(
    dirs: &[PathBuf],
    stem: &str,
    is_exec: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    find_agent_in_dirs(&windows_fully_qualified_dirs(dirs), stem, is_exec)
}

/// pane PATH 최종 합성(순서·dedup 규칙 · **Windows 전용 의미론** · OS 무관 컴파일). 순서:
/// `[prefixes: exe_dir + 번들 runtime bins]` ; `process_path 전체(현행 순서 그대로 보존)` ;
/// `fresh_base(신선 레지스트리 머신;유저) 중 신규분만 append` ; `user_bins 중 신규분만 append`.
/// ★MAJ#1(fail-open): 부모가 프로세스 PATH 선두에 의도 주입한 항목(pyenv/nvm shim 등, 레지스트리에 없는
/// 것)의 precedence 를 강등하지 않는다 — 버그 본질은 claude 디렉터리 '발견 가능'이지 '선두'가 아니라,
/// 레지스트리 신규분은 append 로 충분(프로세스 PATH 에 claude 가 없으니 append 로 발견됨). 레지스트리가
/// 새로 주는 게 없으면 composed==current 가 더 자주 성립 → None(무주입) 계약도 더 잘 보존된다.
/// 단, prefixes(동봉 runtime)는 항상 선두 — 레지스트리 유입 python 등에 절대 밀리지 않는다.
/// ★MAJ#2(dedup): Windows PATH 는 case-insensitive 이므로 비교 키를 **소문자 정규화 + 후행 경로구분자
/// (`\`·`/`) 트림**으로 만든다(출력은 원문=최초 등장 형태 유지). casing 변형·후행 슬래시 중복이 잔존해
/// env 블록 32767자 한계를 넘겨 CreateProcess 가 실패(pane 미기동)하는 꼬리위험을 막는다. 빈 항목 제거.
/// fresh_base=None 이면 base=프로세스 PATH(현행 폴백).
pub fn compose_pane_path(
    prefixes: &[String],
    fresh_base: Option<&str>,
    user_bins: &[String],
    process_path: &str,
    sep: char,
) -> String {
    // Windows 비교 키: 소문자 + 후행 '\'·'/' 트림. 출력엔 안 쓰고 dedup 판정에만.
    fn norm_key(s: &str) -> String {
        s.trim_end_matches(['\\', '/']).to_lowercase()
    }
    let mut items: Vec<&str> = Vec::new();
    for p in prefixes {
        items.push(p.as_str());
    }
    for e in process_path.split(sep) {
        items.push(e);
    }
    if let Some(fb) = fresh_base {
        for e in fb.split(sep) {
            items.push(e);
        }
    }
    for u in user_bins {
        items.push(u.as_str());
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<&str> = Vec::new();
    for it in items {
        if it.is_empty() {
            continue;
        }
        if seen.insert(norm_key(it)) {
            out.push(it);
        }
    }
    out.join(&sep.to_string())
}

/// Windows 레지스트리에서 신선 PATH 재합성(머신;유저) — 실행 중 데몬이 못 받는 WM_SETTINGCHANGE 를 우회.
/// HKLM `...\Session Manager\Environment` + HKCU `Environment` 의 `Path` 를 관례대로 머신;유저 순 결합,
/// REG_EXPAND_SZ 의 %VAR% 는 프로세스 env 로 수동 전개. 성공 hive 만 사용·둘 다 실패면 None(fail-open).
#[cfg(windows)]
pub fn windows_registry_path() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let machine = read_registry_string(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        "Path",
    );
    let user = read_registry_string(HKEY_CURRENT_USER, "Environment", "Path");
    // %VAR% 는 로그인 후 불변인 프로세스 env(USERPROFILE 등)로 전개 — pane 이 볼 값과 등가.
    let expand = |raw: String| expand_windows_env(&raw, |k| std::env::var(k).ok());
    match (machine, user) {
        (Some(m), Some(u)) => Some(format!("{};{}", expand(m), expand(u))),
        (Some(m), None) => Some(expand(m)),
        (None, Some(u)) => Some(expand(u)),
        (None, None) => None,
    }
}

/// 레지스트리 문자열 값 읽기(REG_SZ·REG_EXPAND_SZ, NOEXPAND 로 원문 취득 후 상위에서 수동 전개).
/// 2-pass: 1) 필요한 바이트 크기 질의 → 2) 버퍼 채움. 실패(값 부재 등)면 None(fail-open).
#[cfg(windows)]
fn read_registry_string(
    hkey: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };
    let sub: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    // 1-pass: 크기 질의(데이터 포인터 NULL).
    let mut size: u32 = 0;
    let rc = unsafe {
        RegGetValueW(
            hkey,
            sub.as_ptr(),
            val.as_ptr(),
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS || size == 0 {
        return None;
    }
    // 2-pass: u16 버퍼(바이트→워드, 널 여유 +1).
    let mut buf: Vec<u16> = vec![0u16; (size as usize / 2) + 1];
    let mut size2 = (buf.len() * 2) as u32;
    let rc2 = unsafe {
        RegGetValueW(
            hkey,
            sub.as_ptr(),
            val.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut core::ffi::c_void,
            &mut size2,
        )
    };
    if rc2 != ERROR_SUCCESS {
        return None;
    }
    let n = (size2 as usize / 2).min(buf.len());
    let slice = &buf[..n];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf16_lossy(&slice[..end]);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// 홈 디렉토리(RC-7 공용). Windows는 HOME 미설정이 기본이라 `env::var("HOME")`은 빈값으로 폴백돼
/// `~/.cys/...` 경로를 CWD 상대경로로 붕괴시킨다(부서목록·프로파일·pending-restore 오지정). dirs::home_dir()
/// (Windows=USERPROFILE/HOMEDRIVE 기반·unix=$HOME)로 OS중립 해소. 코어(cys)·GUI(src-tauri) 공유.
pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// (W1) claude CLAUDE_CONFIG_DIR 결정론 해소 — agents.json의 `${CYS_ACCOUNT_DIR:-$HOME/.cys/claude}`와
/// 동일 규칙을 **현재 프로세스 env**로 전개한다. pane 셸(=데몬 자식)이 실제로 해소하는 값과 일치하려면
/// 실제 전개 주체인 **데몬 프로세스에서 호출**하는 것이 권위다(state.rs의 CYS_ACCOUNT_DIR 전파와 정합).
/// discover 스캔(usage.rs)이 ~/.cys/claude를 원리적으로 못 보므로, config_dir 권위는 이 결정론 해소뿐이다.
pub fn resolve_claude_config_dir() -> String {
    std::env::var("CYS_ACCOUNT_DIR")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| home_dir().join(".cys").join("claude").to_string_lossy().into_owned())
}

/// A4578 M1: expand one agents.json env template - `${VAR:-default}` (one level; the default is expanded
/// again), then `$HOME`, then a leading `~/` - with the given lookup and home. The CLI passes its own
/// environment (the Windows render); the daemon passes the seat's environment, so the folder it records
/// is the folder the pane shell would expand (one effective folder for launch and record).
pub fn expand_env_template(v: &str, get: &dyn Fn(&str) -> Option<String>, home: &str) -> String {
    let mut s = v.to_string();
    if let (Some(a), Some(b)) = (s.find("${"), s.find('}')) {
        if a < b {
            let inner = &s[a + 2..b];
            let resolved = if let Some((name, default)) = inner.split_once(":-") {
                get(name)
                    .filter(|x| !x.is_empty())
                    .unwrap_or_else(|| expand_env_template(default, get, home))
            } else {
                get(inner).unwrap_or_default()
            };
            s.replace_range(a..=b, &resolved);
        }
    }
    s = s.replace("$HOME", home);
    if let Some(rest) = s.strip_prefix("~/") {
        s = format!("{home}/{rest}");
    }
    s
}

/// ★D5(v4 수리 — 문제2 env 방어층): claude 가 alternate screen(fullscreen TUI)으로 뜨면 휠
/// 보고가 앱으로 들어가 프롬프트 히스토리를 오염시킨다(스펙 §D5). 이 키를 "1" 로 주입해
/// fullscreen 진입 자체를 막되, **사용자가 agents.json env 에 이미 값을 적었으면(특히
/// "0" 옵트아웃) 절대 덮지 않는다** — 주입은 '키 부재 시에만'이 계약이다.
/// ★주입 여부는 OS 게이트가 정한다: **macOS = 기본 주입 · Windows = 옵트인 시에만 · 그 외 =
/// 미주입**(`d5_gate_for_os` — 그 함수 doc 이 강등 근거와 승격 절차의 정본).
pub const ENV_CLAUDE_NO_ALT_SCREEN: &str = "CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN";

/// D5 주입 헬퍼 — **두 소비처(cys.rs `boot_agent_on_surface` 인라인 재조립·`run_launch_agent_opts`
/// surface.create env)가 모두 이 함수를 경유**한다(사본 금지 — lib 에 있는 이유는 `cargo test --lib`
/// 레인이 회귀 핀을 상주 실행하기 때문. cys.rs 테스트 모듈은 CI 0회 실행이라 핀이 죽는다).
///
/// 게이트 = `d5_gate_for_os(std::env::consts::OS, d5_win_opt_in())` ∧ `bin == "claude"`
/// (호출부가 cys.rs 의 `fn extract_bin` 으로 env-prefix 를 걷어낸 실제 바이너리 토큰을 넘긴다 —
/// 어댑터 키 개명 내성). OS 매핑은 **macOS = 무조건 주입 · Windows = 옵트인했을 때만 ·
/// 그 외 = 미주입**이다. 왜 Windows 만 옵트인인지(앵커 ④ · 실기 스모크 B-5 미수행)와
/// **기본 on 승격 절차**는 `d5_gate_for_os` 의 doc 이 정본이다 — 여기서 중복 서술하지 않는다.
///
/// ★이 doc 의 상호참조는 **줄번호를 쓰지 않는다**(적대검증 2R minor 수리). 종전 판은
/// `extract_bin`(:1081)·`boot_agent_on_surface`(:6358)·`8889-8893`·`main.rs:382-395` 네 곳을
/// 줄번호로 인용했는데 **네 개가 전부 어긋나 있었다**(각각 실제 :1125 · :6328 · 무관한 묘비
/// skip 코드 · 383-396). 병렬 편집이 몇 줄만 밀어도 즉시 거짓이 되는 인용 형식이라, 다음
/// 조사자를 엉뚱한 코드로 보낸다 — 이 저장소가 "주석을 계약으로 취급"하는 이상 그 자체가
/// 결함이다. 그래서 **심볼명 또는 grep 가능한 마커**로만 가리킨다.
///
/// ★Windows 를 사정권에 넣은 근거(v0.14 품질 라인 — 반증된 전제 정정): 종전 게이트가 mac
/// 단독이었던 이유는 "Windows 의 claude 는 기본 inline 이라 fullscreen 이 미발현"이라는
/// 전제였는데, 그 전제는 실측으로 반증됐다. Claude Code 2.1.233 의 fullscreen 판정 함수 `ra()`
/// 에는 순수 Windows→inline 분기가 없고 Windows 관련 분기는 `Windows ∧ SSH` 하나뿐이며,
/// settings 의 `tui` 키가 부재하면 최종 판정을 서버측 기능게이트가 한다 — 즉 **OS 가 아니라
/// 계정·롤아웃이 결정한다**. 저장소 안에 그 전제를 뒷받침하는 버전 핀·감지 코드는 0건이었다.
/// ∴ Windows 에서도 fullscreen 은 **뜰 수 있다**(그래서 UI 휠 가드가 본체 방어로 들어갔다).
/// ★단, 그 사실이 곧 "그러니 env 를 기본 주입하자"는 아니다 — 주입의 최악 결과가 앵커 ④
/// (전 pane 사망)라서, 2026-08-17 에 Windows 는 **기본 주입에서 옵트인으로 강등**됐다.
/// 강등 근거·승격 절차는 `d5_gate_for_os` doc.
///
/// ★정직 주석(이것은 '벨트'이고 '본체'가 아니다 — 다음 조사자가 같은 함정을 밟지 않도록):
/// 이 env 가 **옵트인한 Windows 사용자에게** 실제로 도달하는 경로는 `cys launch-agent` 가
/// **새 surface 를 만들며 기동한 pane** 하나뿐이다(`run_launch_agent_opts` 의 `surface.create`
/// env 주입 경로). 옵트인하지 않았다면 도달 경로는 **0건**이다(게이트가 거짓이라 주입 자체가
/// 없다 — Windows 기본 동작은 강등 전 출고본과 동일하다).
/// · `fn boot_agent_on_surface`(src/bin/cys.rs)는 Windows 에서 `render_launch` 의 env 를
///   그대로 폐기한다 — `let (send, _send_env) = render_launch(&cmd, &env_pairs);` 로 send 문자열만
///   취하고, Windows 는 인라인 `KEY="val" cmd` 를 쓰지 않으므로 env 가 pane 에 실리지 않는다.
///   저장소 자신이 같은 구멍(빈 셸 pane 은 env 가 비어 Windows 는 계정 격리가 깨진다)을
///   restore 의 계정격리 가드에 문서화하고 있다 — src/bin/cys.rs 에서
///   grep `★계정격리 가드(E8)`.
/// · Tauri GUI 의 `fn create_surface`(src-tauri/src/main.rs)는 `surface.create` RPC 에
///   cwd/title/rows/cols 만 실어 보내고 env 는 **아예 넘기지 않는다**.
/// ∴ 기존 pane 에 붙는 기동·GUI 기동에는 이 벨트가 닿지 않는다. Windows 휠 오염의 **본체 방어는
/// UI 가드**(`ui/src/wheelgate.ts` 의 Windows 전용 억제 술어)이고, 이 함수는 그 위에 덧대는
/// 벨트일 뿐이다. 여기를 고쳤다고 Windows 문제가 닫혔다고 판단하지 마라.
/// ★0.14.45: Windows 의 **화면 모드 자체**는 이 env 가 아니라 [`crate::claude_tui`] 가 기본 on 으로 다룬다 —
/// 좌석 설정 폴더 settings.json 에 `tui` 가 없을 때만 `"default"`(classic) 를 넣어, env 가 닿지 않는 기존 pane
/// 재기동(node-recover · in-seat restore)까지 덮는다. 이 env 의 Windows 옵트인 계약은 그대로다.
///
/// ★CI 실행 경로(2026-08-17 갱신 — 종전의 "Windows 레인 0건" 고지는 **해소됐다**):
/// 적대검증 2R 이 major 로 지목한 "Windows 전용 신규 코드가 Windows 러너에서 한 줄도
/// 컴파일·실행되지 않는다"를 워크플로 변경으로 닫았다.
/// · `.github/workflows/release.yml` — Windows 레그(`if: matrix.platform == 'windows-latest'`)의
///   rust 스텝이 `cargo test --lib factory_reset::` 에 더해 **`cargo test --lib claude_alt_screen`**
///   를 실행한다(태그 경로 = 사용자에게 도달하는 유일한 경로). 비용 0 — lib 은 이미 컴파일돼
///   있고 D5 핀은 순수 매핑이다.
/// · `.github/workflows/windows-health.yml` — **`cargo test --bin cys d5_env_injection`** 스텝을
///   추가했다. 아래 ②-win 파이프라인 핀(`#[cfg(windows)]`)을 **처음으로 컴파일·실행하는 곳**이
///   여기다. 태그 레인이 아니라 health 레인에 둔 이유: 그 테스트 하네스는 이 저장소에서 한 번도
///   Windows 컴파일된 적이 없어 D5 와 무관한 이유로 깨질 수 있고, 그 발견은 태그를 만드는
///   순간이 아니라 그 전에 나야 하기 때문이다.
/// · 여전한 한계(정직): windows-health 는 `push: branches: ['feat/**']` + workflow_dispatch 로만
///   돈다. 릴리스 브랜치에서는 **사람이 workflow_dispatch 로 1회 기동해야** 이 핀이 돈다 —
///   릴리스 체크리스트(docs/plans/v0.14.16-release-notes.md 의 Windows 스모크 절)에 그것을
///   조건으로 적어 두었다.
/// ∴ 지금 Windows 러너가 증명하는 것은 (a) OS × 옵트인 매핑(`d5_gate_for_os` — 기본 미주입 행
/// 포함)과 (b) health 레인을 돌렸다면 두 소비처 파이프라인의 env 산출물(기본·옵트인 두 행)이다. 그러나 **claude 가 이 env 를 실제로 존중하는가**
/// (=화면 모드가 바뀌는가)는 어느 자동 테스트도 증명하지 않는다 — 그것은 실기 스모크의 몫이다.
/// ★그 미증명 축이 바로 Windows 강등의 이유다(2026-08-17): 자동 레인이 닿지 못하는 곳에
/// 앵커 ④(전 pane 사망)가 있고 실기 스모크 B-5 를 수행할 기계가 없었으므로, 기본값을
/// 미주입으로 돌려 **자동 레인이 증명하는 범위 안으로 위험을 축소**했다. 옵트인한 사용자만
/// 그 미증명 축을 밟는다(그리고 그 사용자는 스위치를 지우면 즉시 되돌릴 수 있다).
///
/// ★함정 주석(스펙 명문): `agent_env_pairs` 는 내부에서 이미 `v.sort()` 를 끝냈다 — 여기서
/// **append 후 재정렬을 하면 안 된다**. CLAUDE_CODE_… 는 사전순으로 CLAUDE_CONFIG_DIR 보다
/// 앞이라, 재정렬은 무해해 '보이지만' 미래에 같은 키의 사용자 "0" 쌍과 기본 "1" 쌍이 공존하는
/// 버그가 생겼을 때 정렬이 **사용자 "0" 을 "1" 뒤로 뒤집어** 셸 전개 순서상 기본값이 이기게
/// 만든다. 그래서 계약은 정렬이 아니라 **contains 검사 후 부재 시에만 append** 다.
pub fn inject_claude_alt_screen_default(env_pairs: &mut Vec<(String, String)>, bin: &str) {
    inject_claude_alt_screen_default_for(
        env_pairs,
        bin,
        d5_gate_for_os(std::env::consts::OS, d5_win_opt_in()),
    );
}

/// D5 Windows 옵트인 스위치의 **env 이름**(형제 게이트와 동형 — `CYS_…`, 값 `"1"` 만 참).
///
/// ★이름 극성 주의(왜 `CYS_WIN_ALT_SCREEN_OFF` 가 아닌가): 이 저장소의 `_OFF` 접미는
/// `CYS_WIN_WHEEL_GUARD_OFF` 처럼 **'우리 기능을 끈다'**(킬스위치) 극성으로 이미 쓰이고 있어,
/// 같은 `~/.cys/` 안에 `win-wheel-guard-off`(보호를 끔)와 `win-alt-screen-off`(보호를 켬)가
/// 나란히 놓이면 사용자·후임 조사자 모두 극성을 오독한다. 게다가 기본 on 승격 뒤에 정말 필요한
/// 것은 롤백 킬스위치이고 그 자리의 자연스러운 이름이 바로 `CYS_WIN_ALT_SCREEN_OFF` 다 —
/// 지금 그 이름을 반대 극성으로 태워 버리면 승격 시점에 이름을 잃는다. 그래서 긍정형으로
/// 짓되 **주입되는 키 이름(`ENV_CLAUDE_NO_ALT_SCREEN`)과 같은 어휘**를 써 대응을 자명하게 했다.
pub const D5_WIN_OPT_IN_ENV: &str = "CYS_WIN_NO_ALT_SCREEN";

/// D5 Windows 옵트인 스위치의 **파일 경로**(홈 기준 상대 — 형제: `.cys/ime-debug`,
/// `.cys/allow-app-mouse`, `.cys/win-wheel-guard-off`).
pub const D5_WIN_OPT_IN_FILE: &str = ".cys/win-no-alt-screen";

/// D5 Windows 옵트인 판독(**부작용 있음** — env 1회 + 파일 stat 1회).
///
/// 형제 게이트(`src-tauri/src/main.rs` 의 `ime_debug_enabled`·`app_mouse_enabled`·
/// `win_wheel_guard_disabled`)와 **동형**이다: `env == "1"` 또는 파일 존재. 그 **판정 규약
/// 자체는 순수 코어 `d5_win_opt_in_from` 에 있고**, 이 함수는 두 채널을 관측해 먹이기만 하는
/// 얇은 래퍼다(그렇게 쪼갠 이유는 그 함수의 doc — 판독기에 회귀 핀을 걸기 위해서다).
///
/// ★왜 Tauri 커맨드가 아니라 여기(코어 lib)인가: D5 를 소비하는 것은 GUI 가 아니라 **Rust CLI
/// 의 부트 경로**(`cys launch-agent` → `run_launch_agent_opts` / `boot_agent_on_surface`)다.
/// Tauri 커맨드는 UI(TS)가 invoke 로 묻는 채널이라 이 경로에서 부를 수 없다. 그래서 형제들과
/// **판독 규약은 같게**, 소재지는 CLI·GUI 가 함께 링크하는 `cys` lib 로 두었다.
///
/// ★두 수단의 적용 시점(사용자 문서와 같은 내용 — USER-MANUAL env 표):
/// · 파일 — `cys launch-agent` 는 **호출마다 새로 뜨는 단명 프로세스**라 매 기동에 stat 한다
///   → **다음 기동부터 즉시** 반영. Windows 권장 수단.
/// · env — 이 프로세스가 **상속한 값**만 보인다. Windows 의 pane 은 GUI→데몬→pane 순으로
///   env 를 물려받으므로 `setx` 만으로는 이미 떠 있는 GUI 계보에 반영되지 않는다(GUI 재시작
///   필요). 그래서 정본 안내는 파일이다.
///
/// ★비용: macOS 는 게이트가 옵트인 값과 무관하게 참이라 이 판독이 낭비다(호출부가 인자를
/// eager 하게 평가한다). 그러나 pane 기동당 stat 1회이고, 게이트를 **순수 함수로 유지**해
/// mac 호스트에서 `("windows", false)`·`("windows", true)` 두 행을 함께 핀으로 박는 값이
/// 그 비용보다 크다.
pub fn d5_win_opt_in() -> bool {
    d5_win_opt_in_from(
        std::env::var(D5_WIN_OPT_IN_ENV).ok().as_deref(),
        home_dir().join(D5_WIN_OPT_IN_FILE).exists(),
    )
}

/// D5 옵트인 **판독 규약의 순수 코어** — 두 채널의 관측값만 받아 판정한다
/// (`env_val` = `CYS_WIN_NO_ALT_SCREEN` 의 값 · `file_exists` = `~/.cys/win-no-alt-screen` 존재).
/// 규약은 형제 게이트와 동형인 **`env == "1"` ∨ 파일 존재**이고, `"true"`·`"yes"`·빈 값 같은
/// 느슨한 truthy 는 **참이 아니다**(형제들과 같은 엄격 비교 — 오타로 켜지는 사고 방지).
///
/// ★왜 쪼갰는가(고친 결함 · 2026-08-17 적대검증 2R minor): 강등의 안전 사슬에서 **판독기만
/// 핀이 없었다**. 게이트 매핑(`d5_gate_for_os`)·삽입 배선·래퍼 라우팅은 모두 고정돼 있었지만
/// '**런타임 기본값이 거짓인가**'를 단언하는 테스트가 저장소 전체에 0건이라, 종전 본문의
/// `unwrap_or(false)` → `unwrap_or(true)` 급 1글자 퇴행이 **전 레인 초록인 채로** Windows 를
/// 기본 on 으로 되돌릴 수 있었다(그 최악이 앵커 ④ — 전 pane 사망). 부작용을 래퍼에 남기고
/// 판정만 순수 함수로 떼면 그 축이 `claude_alt_screen_win_opt_in_reader_pins` 로 고정된다.
/// 판독 규약을 바꾸려면 그 핀을 **함께 뒤집는 의도적 행위**여야 한다.
pub fn d5_win_opt_in_from(env_val: Option<&str>, file_exists: bool) -> bool {
    env_val == Some("1") || file_exists
}

/// D5 OS 게이트의 **단일 진리원** — `macOS = 무조건 · Windows = 옵트인 시에만 · 그 외 = 비대상`.
///
/// ★왜 Windows 가 '기본 on' 이 아니라 '옵트인' 인가(2026-08-17 강등 · 오너 부재 중 대리 판단):
/// D5 확장은 v0.14 품질 라인 diff 에서 **부트 체인에 닿는 유일한 변경**이었고, 그 최악 결과가
/// 릴리스 위험표의 유일한 '고' 등급 R2 = **앵커 ④(전 pane 사망)** 이다 — 이 env 가 Windows 의
/// claude 를 깨뜨리면 `cys boot` 로 뜬 4종 노드가 **전부** 죽고, 오너가 부재면 복구 수단이 없다.
/// 그 가능성을 배제하는 유일한 증거는 **Windows 실기 스모크 B-5**(`cys boot` 4종 노드 정상 +
/// pane 안 env 실림)인데, 물리 Windows 기계가 없어 **수행하지 못했다**. 자동 레인은 이 축을
/// 대신하지 못한다(레인이 증명하는 것은 OS→게이트 매핑과 env 산출물까지이고, claude 가 그 env 를
/// 존중하는가는 실기의 몫이다 — 위 `inject_claude_alt_screen_default` doc 의 CI 실행 경로 절).
/// 결정을 강제한 것은 **비대칭**이다: 기본 on 의 최악은 '전 pane 사망·복구 불가', 옵트인의
/// 최악은 '부트 관측성이 오늘과 동일'(= Windows 회귀 0). 오너 지침("Windows 설치파일
/// 업데이트에 신중에 신중")과도 같은 방향이다. **조건을 건너뛴 것이 아니라, 조건이 걸린 변경
/// 자체를 무장 해제한 것**이다.
///
/// ★0.14.45 정정(두 경로의 지위 — 혼동 금지): 여기의 '옵트인'·'Windows 회귀 0'·'실기 검증 전' 은 **env 경로**
/// (`CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN` 주입)에 한정된 서술이다. **설정 경로**(`src/claude_tui.rs` —
/// 좌석 설정 폴더 `settings.json` 에 `tui` 가 없을 때만 `"default"` 를 넣어 classic 렌더러를 고른다)는
/// 0.14.45 부터 **Windows 기본 on** 이며 그 근거는 그 모듈 doc(같은 기계의 classic 좌석이 정상 동작한 실기
/// 증거 · 실패 방향 = 쓰지 않음 · 킬스위치 `CYS_WIN_TUI_CLASSIC_OFF` 는 원장으로 되돌린다)이다. 두 경로는 서로를
/// 대체하지 않는다 — env 는 새 surface 기동에만 닿고 설정 파일은 모든 기동 경로에 닿는다. 사용자 안내
/// (`alt_screen_notice` Windows 힌트 · USER-MANUAL env 표)는 둘을 나눠 말한다.
///
/// ★기본 on 승격 절차(다음 사람은 이 주석만 읽고 승격할 수 있어야 한다):
///  · 조건 — Windows 실기에서 **B-5 1회 통과**. 즉 옵트인(`~/.cys/win-no-alt-screen` 생성)
///    상태로 `cys boot` 가 4종 노드를 정상 기동하고, 각 pane 에서
///    `$env:CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN` 이 `1` 이며 claude 가 정상 표시될 것.
///  · 바꿀 한 줄 — 아래 match 의 `"windows" => win_opt_in,` → `"windows" => true,`.
///  · 동반 개정(빠뜨리면 거짓 산문이 남는다 — ④⑤ 는 2026-08-17 적대검증 2R 이 **누락을 지적해**
///    추가된 자리다. 목록을 줄이지 마라) —
///    ① 이 파일의 핀 `claude_alt_screen_env_injection_pins` 의 ④-b·⑤-b(미옵트인=미주입) 행과
///       `src/bin/cys.rs` 의 `d5_env_injection_covers_both_consumers` 의 `#[cfg(windows)]` 블록.
///    ② `USER-MANUAL.md` env 표의 `CYS_WIN_NO_ALT_SCREEN` 행 · `CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN` 행.
///    ③ `docs/plans/v0.14.16-release-notes.md` 의 'Windows D5 는 옵트인' 문단과 B-5 의 지위.
///    ④ `src/bin/cysd/state.rs` 의 `env_injected` 주석과 그 회귀 핀
///       (`create_surface_with_env_records_env_injected_flag` 의 D5 절). 둘 다 'D5 한 쌍만으로
///       `env_injected` 가 **격리 키 없이** 참이 되는' 조합을 서술하는데, 승격하면 그 조합의
///       조건에서 **옵트인 항이 사라진다**(Windows 전부가 해당). 조건을 지우지 않으면 산문이
///       실제보다 좁게 읽혀 in-seat 가드(`src/bin/cys.rs` grep `★계정격리 가드(E8)`)를 조사하는
///       사람이 그 경로를 배제한다.
///    ⑤ `src/bin/cys.rs` 의 `alt_screen_notice` **Windows 힌트 문안** — '①Windows 는 이 env
///       주입이 기본 off(옵트인) 입니다' 가 통째로 거짓이 되고, 사용자에게 없는 절차를 시킨다.
///       진리표 핀은 `hint` 토큰만 보므로 **자동 검출되지 않는다**(문안은 사람이 지켜야 한다).
///    ⑥ (0.14.45) `src/claude_tui.rs` 모듈 doc '왜 설정 파일인가' 절과 위 ★0.14.45 정정 문단 — 승격하면
///       'D5 env 는 Windows 옵트인' 이라는 전제가 사라지므로 두 경로의 관계(env = 새 surface 기동만 ·
///       설정 파일 = 모든 기동 경로)를 다시 써야 하고, 설정 경로의 킬스위치(`CYS_WIN_TUI_CLASSIC_OFF` ·
///       원장 되돌림)와 env 롤백 킬스위치가 **각각** 있음을 USER-MANUAL env 표에 남겨야 한다.
///  · 승격하면 이 옵트인 스위치는 무의미해지고, 그때 필요한 것은 **롤백 킬스위치**다 —
///    그 이름으로 `CYS_WIN_ALT_SCREEN_OFF`(파일 `~/.cys/win-alt-screen-off`)를 비워 두었다
///    (형제 `CYS_WIN_WHEEL_GUARD_OFF` 와 같은 `_OFF` = '우리 기능 끄기' 극성).
///    그 교체를 하면 `d5_win_opt_in`·`d5_win_opt_in_from` 과 그 핀
///    (`claude_alt_screen_win_opt_in_reader_pins`)은 **함께 킬스위치 쪽으로 옮겨야 한다** —
///    극성이 뒤집히므로 핀의 ①(기본=거짓)은 ①(기본=**참**)이 된다. 판독기를 핀 없이 남기지
///    마라: 그 핀이 없던 것이 이번 라운드에 지적된 결함이다(그 함수의 doc 참조).
///
/// ★왜 `cfg!` 가 아니라 문자열 매핑인가(가짜 핀 제거 — v0.14 품질 라인):
/// `cfg!` 는 컴파일 시각에 상수로 접힌다. 그래서 mac 호스트에서는 확장 **전**(`cfg!(macos)`)과
/// **후**(`cfg!(macos) || cfg!(windows)`)가 둘 다 참이라, 어떤 단언을 써도 두 상태를 갈라내지
/// 못했다 — 종전의 'windows 도 삽입된다' 핀이 감시력 0 의 장식이었던 구조적 원인이 이것이다.
/// OS 판정을 순수 함수로 빼면 **어느 호스트에서든 세 OS 를 동시에 조회**할 수 있어, 누군가
/// 매핑을 흔들면(mac 단독 회귀·Windows 무조건 승격 모두) mac CI 에서 즉시 빨개진다.
///
/// ★두 번째 인자가 bool 인 이유(강등 후에도 그 판별력을 지키기 위해): 옵트인 판독은 env·파일
/// stat = **부작용**이라 이 함수 **바깥**(`d5_win_opt_in`)에서 하고, 여기는 순수 매핑으로
/// 남긴다. 그래야 mac 호스트에서 `("windows", false)`·`("windows", true)` 두 행을 함께 조회해
/// **'기본 미주입'과 '옵트인 시 주입'을 각각** 핀으로 박을 수 있다.
///
/// 값 동치: `std::env::consts::OS` 는 컴파일 대상의 상수 문자열("macos"/"windows"/"linux"…)이라
/// `cfg!(target_os = …)` 과 같은 것을 가리킨다. 그 동치는 아래 테스트가 옵트인 축을 **상수로
/// 고정**해 대조한다 — `(OS, true)` ↔ `cfg!(macos) || cfg!(windows)`,
/// `(OS, false)` ↔ `cfg!(macos)`(현 빌드 OS 1개 한정).
///
/// ★적용 범위 주의: 이 함수는 '이 OS·옵트인 조합이 D5 env 주입 대상인가'만 답한다. 그 env 가
/// 실제로 pane 까지 실리는지는 OS별 파이프라인의 문제이고, Windows 쪽 한계는 위 doc 의 정직
/// 주석을 보라.
pub fn d5_gate_for_os(os: &str, win_opt_in: bool) -> bool {
    match os {
        "macos" => true,
        "windows" => win_opt_in,
        _ => false,
    }
}

/// D5 순수 코어 — OS 게이트를 인자로 받아 **어느 호스트에서든 양 분기를 테스트**할 수 있게 한다
/// (compose_pane_path 등 이 파일의 'windows 로직을 mac에서 검증' 관례와 동일).
///
/// `gated` 는 '이 기동이 D5 주입 대상인가'다 — 즉 `d5_gate_for_os(OS, 옵트인)` 의 결과다
/// (구 이름 `is_macos` — Windows 확장으로 의미가 어긋나 개명했다. 호출부는 위치 인자라 시그니처
/// 호환은 유지된다). 이 함수는 OS 도 옵트인도 모른다: **불가침 3계약**(키 부재 시에만 append ·
/// 사용자 값 불가침 · 재정렬 금지)만 지킨다. 게이트를 넓히든 좁히든 이 셋은 건드리지 마라.
pub fn inject_claude_alt_screen_default_for(
    env_pairs: &mut Vec<(String, String)>,
    bin: &str,
    gated: bool,
) {
    if !gated || bin != "claude" {
        return;
    }
    if env_pairs.iter().any(|(k, _)| k == ENV_CLAUDE_NO_ALT_SCREEN) {
        return; // 사용자 값(특히 fullscreen 을 되살리는 "0") 절대 불가침 — 부재 시에만 기본값.
    }
    env_pairs.push((ENV_CLAUDE_NO_ALT_SCREEN.to_string(), "1".to_string()));
}

/// Claude Code projects/ 디렉터리명 munge — 실측: '/'와 특수문자가 '-'로 치환된다.
/// ASCII 영숫자·'-'만 보존하는 보수 구현. resume 사전검증 게이트(cys.rs)와 usage 휴리스틱이 공유한다.
pub fn claude_project_component(cwd: &str) -> String {
    cwd.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// A5816 gap 2 + row j: what a restore resumes for a saved topology entry - (session, login folder, working folder). The
/// seat's own witness (`launch_witness` = folder, session id and working folder its top Claude registered) gives a null pin
/// its session id; its folder and working folder win when `<folder>/projects/<component(working folder)>/<session>.jsonl` is a
/// file there. Otherwise the record (`session_id`, `claude_config_dir`, `cwd`), as before. A7135 B: with that file in neither folder the login
/// folder is still the witness's, the one the seat really ran on. A witness of another session never counts.
pub fn restore_resume_target(entry: &serde_json::Value) -> (Option<String>, Option<String>, Option<String>) {
    let w = &entry["launch_witness"];
    let ws = w["session_id"].as_str().filter(|s| {
        (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    });
    let pin = entry["session_id"].as_str();
    let sess = match pin {
        Some(p) if !p.trim().is_empty() => Some(p),
        _ => ws.or(pin),
    };
    let rec = (entry["claude_config_dir"].as_str().map(String::from), entry["cwd"].as_str().map(String::from));
    let cwd = w["cwd"].as_str().or(entry["cwd"].as_str()).unwrap_or("");
    let holds = |f: &str, cwd: &str| {
        std::path::Path::new(f).join("projects").join(claude_project_component(cwd)).join(format!("{}.jsonl", ws.unwrap_or(""))).is_file()
    };
    let (folder, cwd) = match w["folder"].as_str().filter(|_| ws.is_some() && ws == sess) {
        Some(f) if holds(f, cwd) => (Some(f.to_string()), Some(cwd.to_string())),
        Some(f) if !rec.0.as_deref().is_some_and(|r| holds(r, rec.1.as_deref().unwrap_or(""))) => (Some(f.to_string()), rec.1),
        _ => rec,
    };
    (sess.map(String::from), folder, cwd)
}

/// A7135 B (head ruling): the ONE login folder a start, a restore and node-recover put a Claude seat on = `restore_resume_target`'s. Err = the line
/// of a seat that is held: a conversation is on record and its folder is gone or not known. (A record of before 0.14 has no such key: as before.)
pub fn seat_folder(role: &str, entry: &serde_json::Value) -> Result<Option<String>, String> {
    let (sess, folder, _) = restore_resume_target(entry);
    let Some(sess) = sess.filter(|s| !s.trim().is_empty()) else { return Ok(folder) };
    let what = match &folder {
        Some(f) if std::path::Path::new(f).is_dir() => return Ok(folder),
        Some(f) => format!("its login folder {f} is gone"),
        None if entry.get("claude_config_dir").is_none() || saved_conversation_file(entry).is_some() => return Ok(None),
        None => "its login folder is not known".to_string(),
    };
    Err(held_folder_line(role, &format!("{what} (its conversation is {sess})")))
}

/// A7135 B: a Claude seat that is not started because nobody can say on which login.
pub fn held_folder_line(role: &str, what: &str) -> String {
    format!("{role}: hold - {what}; not started. Start it on the folder you choose: cys launch-agent --role {role} --agent claude --config-dir <folder>")
}

/// A5834 u1: the Claude seats a restore would bring back on another conversation than the one they write - each saved pin
/// (`system.topology` saved) against the stem of the seat's own statusline file (`org.status`; 0.15.5 sends both). A listed
/// seat: role, pin (null = none), file, and cwd = the first working folder (live, the seat's, the record's) whose project
/// holds the file (null = unknown, never a guess). A seat with no statusline file is only named as not measured.
pub fn update_listed_seats(topo: &serde_json::Value, status: &serde_json::Value) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut listed, mut unmeasured) = (Vec::new(), Vec::new());
    for e in topo["saved"].as_array().into_iter().flatten().filter(|e| e["agent"] == "claude" || e["agent_bin"] == "claude") {
        let Some(role) = e["role"].as_str() else { continue };
        let rows = status["surfaces"].as_array().into_iter().flatten().filter(|s| s["role"] == role);
        let Some(row) = rows.min_by_key(|s| s["exited"] == true) else { continue };
        let usage = &row["usage"];
        let Some(file) = usage["session_file"].as_str().filter(|f| usage["source"] == "statusline" && f.ends_with(".jsonl")) else {
            unmeasured.push(role.to_string());
            continue;
        };
        let p = std::path::Path::new(file);
        let pin = e["session_id"].as_str().filter(|s| !s.trim().is_empty());
        if pin.is_some() && pin == p.file_stem().and_then(|s| s.to_str()) {
            continue;
        }
        let project = p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).unwrap_or("");
        let cwd = [&row["live_cwd"], &row["cwd"], &e["cwd"]].into_iter().filter_map(|c| c.as_str()).find(|c| claude_project_component(c) == project);
        listed.push(serde_json::json!({"role": role, "pin": pin, "file": file, "cwd": cwd}));
    }
    (listed, unmeasured)
}

/// A5834: the one line of a listed seat, before the update (`hold` false) and after it (the daemon holds the seat, CEO A5840):
/// the kept conversation file and the ONE command that starts the seat on it. CEO A5877: neither /clear nor cycle-agent puts
/// a wrong pin right, so both lines name that command; before the restart it is not to be run yet (the seat still writes).
/// `socket` (the seat's own daemon) goes with it: from a plain terminal the command would reach the base daemon instead.
pub fn update_listed_line(seat: &serde_json::Value, hold: bool) -> String {
    update_listed_line_on(seat, hold, cfg!(windows))
}

/// The command that starts a seat on a conversation file (`role`, `file`, `cwd`, `socket`). It is built on the computer it is pasted on:
/// PowerShell quotes on Windows (an apostrophe is doubled; cmd.exe does not read them), shell quotes elsewhere.
fn seat_on_conversation_command(seat: &serde_json::Value, windows: bool) -> String {
    let quote: fn(&str) -> String = if windows { claude_launch::ps_quote } else { claude_launch::sh_quote };
    let (role, file) = (seat["role"].as_str().unwrap_or("?"), seat["file"].as_str().unwrap_or("?"));
    let p = std::path::Path::new(file);
    let folder = p.ancestors().nth(3).map_or_else(|| "<FILL IN the Claude login folder of that conversation file>".to_string(), |d| quote(&d.to_string_lossy()));
    let project = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // not quoted: a line pasted without the folder is refused by the shell, it never starts a seat in a wrong folder
    let cwd = seat["cwd"].as_str().map_or_else(|| format!("<FILL IN the full path of the folder this seat works in, project {project}>"), quote);
    let sid = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let lane = seat["socket"].as_str().map_or_else(String::new, |s| format!(" --socket {}", quote(s)));
    format!("cys launch-agent --role {role} --agent claude --resolve-hold --config-dir {folder} --cwd {cwd} --session {sid}{lane}")
}

/// `update_listed_line` for a named host.
pub fn update_listed_line_on(seat: &serde_json::Value, hold: bool, windows: bool) -> String {
    let (role, file) = (seat["role"].as_str().unwrap_or("?"), seat["file"].as_str().unwrap_or("?"));
    let pin = seat["pin"].as_str().unwrap_or("no conversation (no pin)");
    let cmd = seat_on_conversation_command(seat, windows);
    if !hold {
        return format!("{role}: a restore would bring back {pin}, but the seat writes {file} (kept, nothing deleted). Way out: \
                        the update or restart holds the seat; only after it, start it on that conversation: {cmd}");
    }
    format!("{role}: hold - not resumed into {pin}; its conversation is {file} (kept, nothing deleted). Start it on that \
             conversation: {cmd}")
}

/// A5877: the after-the-restart line of a STORED row. A row without `socket` (a build before 12-20 wrote it) names the daemon of
/// its reader, `own`: from a plain terminal the command would reach the base daemon instead.
pub fn update_listed_line_stored(seat: &serde_json::Value, own: &std::path::Path) -> String {
    let mut seat = seat.clone();
    if !seat["socket"].is_string() {
        seat["socket"] = serde_json::json!(own.to_string_lossy());
    }
    update_listed_line(&seat, true)
}

/// A5816: the saved conversation of a record that can be brought back - session, login folder, working folder, its file. None = there is
/// none, or no file of it.
pub fn saved_conversation_file(entry: &serde_json::Value) -> Option<(String, String, String, std::path::PathBuf)> {
    let (sess, folder, cwd) = restore_resume_target(entry);
    let (sess, folder, cwd) = (sess.filter(|s| !s.trim().is_empty())?, folder.unwrap_or_else(resolve_claude_config_dir), cwd?);
    let file = std::path::Path::new(&folder).join("projects").join(claude_project_component(&cwd)).join(format!("{sess}.jsonl"));
    file.is_file().then_some((sess, folder, cwd, file))
}

/// A5816 (CEO A5955 2): the one line of a seat that stands in `surface` on an empty conversation although `older` is on record.
pub fn started_empty_line(role: &str, surface: &str, older: &serde_json::Value, socket: &std::path::Path) -> String {
    let Some((sess, _, cwd, file)) = saved_conversation_file(older) else { return format!("{role}: started empty") };
    let quote: fn(&str) -> String = if cfg!(windows) { claude_launch::ps_quote } else { claude_launch::sh_quote };
    let seat = serde_json::json!({"role": role, "file": file, "cwd": cwd, "socket": socket});
    format!("{role}: started empty, the old conversation is {sess}, this brings it back: cys close-surface {surface} --reap --socket {}; {}",
            quote(&socket.to_string_lossy()), seat_on_conversation_command(&seat, cfg!(windows)))
}

/// A5816 24-hour split (CEO A5955; head 712): the seat's window has been gone for more than 24 hours of Javis running (`waiting_since`; the
/// daemon moves it forward by the time it was off).
pub fn gone_for_a_day(entry: &serde_json::Value, now: f64) -> bool {
    entry["waiting_since"].as_f64().is_some_and(|t| now - t > 86_400.0)
}

/// The one line of such a seat: an automatic restore does not start it, this command does.
pub fn gone_for_a_day_line(entry: &serde_json::Value, socket: &std::path::Path) -> String {
    let quote: fn(&str) -> String = if cfg!(windows) { claude_launch::ps_quote } else { claude_launch::sh_quote };
    let (role, agent) = (entry["role"].as_str().unwrap_or("?"), entry["agent"].as_str().unwrap_or("claude"));
    format!("{role}: its window has been gone for more than 24 hours of Javis running - not started by itself; bring it back: \
             cys launch-agent --role {role} --agent {agent} --socket {}", quote(&socket.to_string_lossy()))
}

/// A5816 (CEO A5840 2): the line phoenix reads (javis_phoenix.py _RESTORE_RESUME_RE) for a seat `cys restore` resumes elsewhere
/// than its record says: the conversation and the project folder that holds it. None = as the record says, or the file is not
/// there (the restore starts new, cys.rs `resolve_resume_suffix`).
pub fn restore_resume_label(role: &str, entry: &serde_json::Value) -> Option<String> {
    let (sess, folder, cwd) = restore_resume_target(entry);
    let same = [(&sess, "session_id"), (&folder, "claude_config_dir"), (&cwd, "cwd")].iter().all(|(v, key)| v.as_deref() == entry[*key].as_str());
    let (sess, folder, cwd) = (sess?, folder?, cwd?);
    let project = std::path::Path::new(&folder).join("projects").join(claude_project_component(&cwd));
    let there = project.join(format!("{sess}.jsonl")).is_file();
    (!same && there).then(|| format!("[restore] role={role} resume={sess} in={}", project.display()))
}

/// 부서 데몬 소켓/파이프 경로(RC-4 · 공용 — GUI(src-tauri)·cys fleet가 공유, 규약 단일화).
/// Windows: named pipe `\\.\pipe\cys-dept-<name>`(기본 데몬 `\\.\pipe\cys`와 대칭 · RC-13 state_dir
/// 슬러그 `cys-dept-<name>`과 정합). unix: `~/.local/state/cys-dept-<name>/cys.sock`(cys-dept 규약).
/// HOME 미설정 함정(RC-7) 회피 — unix도 dirs::home_dir() 사용.
pub fn dept_socket_path(name: &str) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(format!(r"\\.\pipe\cys-dept-{name}"))
    }
    #[cfg(not(windows))]
    {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".local/state")
            .join(format!("cys-dept-{name}"))
            .join("cys.sock")
    }
}

/// 이 소켓/파이프 경로가 부서(dept) 데몬의 것인가 — 부서 규약 `cys-dept-<name>`(dept_socket_path와 정합).
/// 채널은 메인 cysd 단독 소유(DESIGN §2.5)이므로 부서 데몬의 브리지 스폰을 구조적으로 거부하는 데 쓴다.
/// 판별: 경로 컴포넌트(unix 부모 디렉토리 `cys-dept-<name>` / windows 파이프명 `cys-dept-<name>`) 중
/// `cys-dept-` 접두 이름이 있으면 부서. 메인 데몬(슬러그 `cys`·`cys.sock`)은 오판하지 않는다
/// (`cys`는 `cys-dept-` 접두가 아님 — 오탐 시 채널 전면 불능이라 접두를 정확히 요구).
pub fn is_dept_socket(socket_path: &std::path::Path) -> bool {
    socket_path
        .to_string_lossy()
        .split(|c| c == '/' || c == '\\')
        .any(|comp| comp.starts_with("cys-dept-"))
}

/// Is this the base daemon's socket (CEO A6848, B-056)? Read from the path alone: a daemon that only is "not a
/// department" is not the base. On Windows any spelling of the base pipe counts; the real base is never silenced.
pub fn is_base_socket(socket_path: &std::path::Path) -> bool {
    let base = default_socket_path();
    #[cfg(windows)]
    {
        let name = |p: &std::path::Path| p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        name(socket_path) == name(&base)
    }
    #[cfg(not(windows))]
    {
        socket_path == base
            || matches!((std::fs::canonicalize(socket_path), std::fs::canonicalize(&base)), (Ok(a), Ok(b)) if a == b)
    }
}


/// ★(0.14.44 · A3) 승인의 "폴더 건너뛰기"·CLI 숫자 토큰 떼기가 다루는 **대상 동사 7종** — 대상을 하나만 받거나 받지 않는 cys 명령.
/// 게이트 훅(`role-capability-gate.sh`)의 `CSO_CYS_TTL_VERBS`(6종) + `CSO_CYS_OPT_TTL` 의 열쇠(`cycle-agent`)의 합집합과 같아야 한다(데몬 시험이 대조한다).
pub const APPROVAL_TARGET_VERBS: [&str; 7] =
    ["kill", "close-surface", "pause", "resume", "tombstone", "launch-agent", "cycle-agent"];

// ★(0.14.44 · A3) 승인 명령 토크나이저 — `src/bin/cysd/approval.rs` 에서 옮겨 왔다(본문 불변 · 데몬과 CLI 가 같은 코드를 쓴다).
/// 셸 토크나이저(cmux SurfaceResumeCommandCanonicalizer.tokens 포팅): 따옴표('/")·백슬래시
/// 인식. 미닫힌 따옴표는 None(거부). shell Turing-complete 한계(파이프·;·$())는 prefix
/// 매칭으로 blast radius만 좁힌다(완전차단 아님).
pub fn approval_tokenize(command: &str) -> Option<Vec<String>> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut has_token = false;
    let mut chars = command.chars().peekable();
    let mut quote: Option<char> = None;

    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None; // 따옴표 닫힘
                } else if c == '\\' && q == '"' {
                    // 큰따옴표 안의 백슬래시: 다음 문자 리터럴(POSIX 근사)
                    if let Some(&n) = chars.peek() {
                        if n == '"' || n == '\\' || n == '$' || n == '`' {
                            cur.push(chars.next().unwrap());
                        } else {
                            cur.push('\\');
                        }
                    } else {
                        cur.push('\\');
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    has_token = true;
                }
                '\\' => {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                        has_token = true;
                    }
                }
                ' ' | '\t' | '\n' | '\r' => {
                    if has_token {
                        tokens.push(std::mem::take(&mut cur));
                        has_token = false;
                    }
                }
                _ => {
                    cur.push(c);
                    has_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return None; // 미닫힌 따옴표 = 거부
    }
    if has_token {
        tokens.push(cur);
    }
    Some(tokens)
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// ★(0.14.44 · B3) 오피스 브리지 건강 확인 도우미 — 데몬의 감독 루프와 앱 백엔드(`office_health`)가 **같은 탐침**을 쓴다.
//
// 탐침의 정의(R2 에서 잰 꼴 그대로): 접속 → **0.3초 기다림** → `GET <path>` 전송 → 전송 뒤 **5초** 안에 응답 머리와 본문 `min(Content-Length, 64KB)` 바이트 수신.
// 접속 직후에 보내는 요청은 '닫히는 중' 표식 상태(접속 대기 소켓에 표시가 붙어 큰 응답이 끊기는 상태)를 가려내지 못하므로 기다림을 빼지 않는다[실측 R1·R2].
// 64KB 를 넘는 본문은 읽지 않고 성공으로 친다(`/world` 폴백은 좌석·부서가 많으면 64KB 를 넘는다 — '전체 수신'을 요구하면 멀쩡한 브리지를 되풀이해 끝낸다 · 독립 검증 X6).
// 모든 대기에 시간 상한이 있다 · 데몬의 잠금을 쥐지 않는다(순수 소켓 입출력) · 패닉 경로 없음.
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// 오피스 브리지 기본 포트(`HUD_PORT` 로 바꿀 수 있다).
pub const OFFICE_BRIDGE_PORT: u16 = 8642;
pub const BRIDGE_PROBE_CONNECT_MS: u64 = 1500;
/// 접속한 뒤 요청을 보내기 전의 기다림.
pub const BRIDGE_PROBE_WAIT_MS: u64 = 300;
/// 요청을 보낸 뒤 응답을 기다리는 상한.
pub const BRIDGE_PROBE_BUDGET_MS: u64 = 5000;
/// 이 이상의 본문은 읽지 않고 성공으로 친다.
pub const BRIDGE_PROBE_BODY_CAP: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeProbeReply {
    pub status: u16,
    pub body: Vec<u8>,
    /// 본문을 min(Content-Length, 64KB) 만큼 다 받았는가.
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeProbeError {
    /// 접속 자체가 안 된다(브리지가 없다).
    NoConnect,
    /// 접속은 됐으나 시간 안에 응답을 못 받았다(표식 상태 등).
    NoResponse,
    /// 응답 머리를 읽을 수 없다.
    BadReply,
}

/// HTTP 응답 머리 해석(순수) — (상태 번호, Content-Length, 머리 끝 위치). 머리가 아직 다 오지 않았으면 `None`.
pub fn bridge_parse_head(buf: &[u8]) -> Option<(u16, Option<usize>, usize)> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(buf.get(..end)?).ok()?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    let mut parts = status_line.split_whitespace();
    let proto = parts.next()?;
    if !proto.starts_with("HTTP/") {
        return None;
    }
    let status: u16 = parts.next()?.parse().ok()?;
    let mut cl: Option<usize> = None;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                cl = v.trim().parse().ok();
            }
        }
    }
    Some((status, cl, end + 4))
}

/// 탐침 하나(블로킹 · 모든 대기에 상한) — `GET <path>` 를 기본 대기(0.3초)와 상한(5초)으로.
pub fn bridge_probe_get(port: u16, path: &str) -> Result<BridgeProbeReply, BridgeProbeError> {
    bridge_probe_request(port, path, &[], BRIDGE_PROBE_WAIT_MS, BRIDGE_PROBE_BUDGET_MS)
}

/// 탐침의 일반형 — 요청 머리 추가(`(이름, 값)` 쌍) · 접속 뒤 기다림(`wait_ms`) · 응답 상한(`budget_ms`)을 고른다.
/// `wait_ms = 0` 은 "접속 직후의 요청"(옛 세대 판별 · 브리지 주인 확인에 쓴다 — 표식 상태의 브리지도 접속 직후의 요청에는 답한다[실측 R1]).
#[deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
pub fn bridge_probe_request(
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    wait_ms: u64,
    budget_ms: u64,
) -> Result<BridgeProbeReply, BridgeProbeError> {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(BRIDGE_PROBE_CONNECT_MS))
        .map_err(|_| BridgeProbeError::NoConnect)?;
    if wait_ms > 0 {
        std::thread::sleep(Duration::from_millis(wait_ms));
    }
    let _ = stream.set_write_timeout(Some(Duration::from_millis(budget_ms.max(1))));
    let mut req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: */*\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return Err(BridgeProbeError::NoResponse);
    }
    let deadline = Instant::now() + Duration::from_millis(budget_ms.max(1));
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        if let Some((status, cl, hdr_end)) = bridge_parse_head(&buf) {
            let have = buf.len().saturating_sub(hdr_end);
            let want = cl.map(|c| c.min(BRIDGE_PROBE_BODY_CAP)).unwrap_or(BRIDGE_PROBE_BODY_CAP);
            if have >= want {
                let body = buf.get(hdr_end..hdr_end.saturating_add(want)).unwrap_or(&[]).to_vec();
                return Ok(BridgeProbeReply { status, body, complete: true });
            }
        }
        // 머리 끝(`\r\n\r\n`)을 보내지 않는 포트 주인에게서 5초 동안 쌓고 다시 훑지 않게 — 머리를 못 찾은 채 16KB 를 넘으면 잘못된 응답이다.
        if buf.len() > 16 * 1024 && bridge_parse_head(&buf).is_none() {
            return Err(BridgeProbeError::BadReply);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(BridgeProbeError::NoResponse);
        }
        let _ = stream.set_read_timeout(Some(left.max(Duration::from_millis(1))));
        match stream.read(&mut tmp) {
            Ok(0) => {
                // 상대가 닫았다 — 머리를 읽었고 길이를 몰랐으면(=닫힘이 끝) 받은 만큼이 전부다.
                return match bridge_parse_head(&buf) {
                    Some((status, None, hdr_end)) => Ok(BridgeProbeReply {
                        status,
                        body: buf.get(hdr_end..).unwrap_or(&[]).to_vec(),
                        complete: true,
                    }),
                    Some((status, Some(_), hdr_end)) => Ok(BridgeProbeReply {
                        status,
                        body: buf.get(hdr_end..).unwrap_or(&[]).to_vec(),
                        complete: false,
                    }),
                    None if buf.is_empty() => Err(BridgeProbeError::NoResponse),
                    None => Err(BridgeProbeError::BadReply),
                };
            }
            Ok(n) => buf.extend_from_slice(tmp.get(..n).unwrap_or(&[])),
            Err(_) => return Err(BridgeProbeError::NoResponse),
        }
    }
}

/// Parse a surface reference: "surface:31", "31", or 31 → 31.
pub fn parse_surface_ref(s: &str) -> Option<u64> {
    let t = s.trim();
    let t = t.strip_prefix("surface:").unwrap_or(t);
    t.parse::<u64>().ok()
}

pub fn surface_ref(id: u64) -> String {
    format!("surface:{id}")
}

/// Map a named key name to the byte sequence
/// written to the PTY. Supports C- (ctrl), M- (alt/meta) prefixes.
pub fn key_to_bytes(key: &str) -> Option<Vec<u8>> {
    // Modifier prefixes
    if let Some(rest) = key.strip_prefix("C-") {
        // 단일 문자일 때만 ctrl 비트 변환 — "C-Space"의 'S'가 0x13(XOFF, 출력 동결)으로
        // 잘못 변환되어 Space 분기가 사문화되는 것을 차단
        if rest.chars().count() == 1 {
            let c = rest.chars().next()?;
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_lowercase() {
                return Some(vec![(lower as u8) & 0x1f]);
            }
        }
        return match rest {
            "Space" | "space" => Some(vec![0x00]),
            _ => None,
        };
    }
    if let Some(rest) = key.strip_prefix("M-") {
        let mut b = vec![0x1b];
        b.extend_from_slice(rest.as_bytes());
        return Some(b);
    }
    let seq: &[u8] = match key {
        "Return" | "Enter" => b"\r",
        "Tab" => b"\t",
        "BTab" | "BackTab" => b"\x1b[Z",
        "Space" => b" ",
        "Escape" | "Esc" => b"\x1b",
        "Backspace" => b"\x7f",
        "Delete" | "DC" => b"\x1b[3~",
        "Up" => b"\x1b[A",
        "Down" => b"\x1b[B",
        "Right" => b"\x1b[C",
        "Left" => b"\x1b[D",
        "Home" => b"\x1b[H",
        "End" => b"\x1b[F",
        "PageUp" | "PPage" => b"\x1b[5~",
        "PageDown" | "NPage" => b"\x1b[6~",
        "F1" => b"\x1bOP",
        "F2" => b"\x1bOQ",
        "F3" => b"\x1bOR",
        "F4" => b"\x1bOS",
        "F5" => b"\x1b[15~",
        "F6" => b"\x1b[17~",
        "F7" => b"\x1b[18~",
        "F8" => b"\x1b[19~",
        "F9" => b"\x1b[20~",
        "F10" => b"\x1b[21~",
        "F11" => b"\x1b[23~",
        "F12" => b"\x1b[24~",
        _ => {
            // Single literal character passes through
            if key.chars().count() == 1 {
                return Some(key.as_bytes().to_vec());
            }
            return None;
        }
    };
    Some(seq.to_vec())
}

/// ★A9(v4 수리 — 문제2 데몬측 예외 1건): xterm 마우스 보고 시퀀스 판별 — **TS 이식본**.
///
/// 정본은 `ui/src/mousefilter.ts` 의 `classifyMouseReport`(:29-112)이고, 이 모듈은 그 규칙을
/// 바이트 단위로 동일하게 Rust 로 옮긴 것이다(TS 대응 좌표를 각 항목에 병기). 두 구현의
/// 패리티는 공유 코퍼스 `src/testdata/mouse_report_corpus.json` 이 기계 고정한다 — 규칙을
/// 고칠 땐 **양쪽 + 코퍼스**를 함께 고쳐라(한쪽만 고치면 코퍼스 테스트가 빨간불).
///
/// 왜 데몬에 필요한가: GUI 는 mac 에서 비-휠 마우스 보고(클릭·모션)를 앱에 forward 하는데,
/// 그 경로가 `send_input`(human=true) → `surface.send_text` 라서 보고가 **사람 타이핑으로
/// 위장**된다 — 오너가 pane 을 스크롤해 읽는 동안 `--queued` 배달이 무기 연기되고(큐 적체
/// 앵커 위반) seat 판정이 오염된다(R2 SIM 발견 8). 데몬은 '수신 텍스트 **전체**가 마우스
/// 보고의 연접'일 때만 last_human_input 갱신을 생략한다(`is_pure_mouse_report`).
///
/// ★B1(0.14.24) 범위 확장 고지: 이 모듈은 이제 마우스 보고 **바깥**의 터미널 자동 응답까지
/// 판별한다(`is_pure_terminal_autoreply`). 그 추가분은 **TS 쌍둥이가 없다** — GUI 는 자동
/// 응답을 그대로 forward 할 뿐이고 판정은 데몬 단독이다(단일 정의처). 위의 '양쪽+코퍼스를
/// 함께 고쳐라' 계약은 **마우스 규칙에만** 적용된다(코퍼스도 마우스만 고정한다).
pub mod mousereport {
    /// mousefilter.ts:21-24 `MouseVerdict` 동형. `Wheel.dir`: -1=위로, +1=아래로(scrollLines 규약).
    #[derive(Debug, PartialEq, Eq)]
    pub enum MouseVerdict {
        Pass,
        Drop,
        Wheel { dir: i8, count: u32 },
    }

    /// mousefilter.ts:34 — urxvt·X10 은 좌표/버튼을 32 오프셋으로 싣는다(제어문자 회피).
    const OFFSET: u16 = 32;

    /// bracketed paste 개시 시퀀스 — A9 계약: 이 접두가 붙은 텍스트는 **무조건 비면제**
    /// (2004-off 상태의 ESC 붙여넣기 등 극저확률 역방향 창까지 명시적으로 봉인 — R3 RISK 4-①).
    pub const BRACKETED_PASTE_PREFIX: &str = "\u{1b}[200~";

    /// mousefilter.ts:40-46 `wheelDelta` 동형 — 휠 비트 64·확장버튼 128 배제(0xC0 마스크),
    /// 하위 2비트만 방향(0=업, 1=다운, 2/3=가로휠→0). button 은 JS `Number(..) & 0xc0` 의
    /// ToInt32 절단과 등가가 되도록 u64 → u32 wrapping 캐스트를 거친다(2^53 초과는 JS f64
    /// 반올림과 갈릴 수 있으나 실보고 값 범위 밖 — 이론 한계 주석).
    fn wheel_delta(button: u64) -> i32 {
        let b = button as u32;
        if (b & 0xc0) != 0x40 {
            return 0;
        }
        match b & 3 {
            0 => -1, // 휠업 → 위로 스크롤
            1 => 1,  // 휠다운 → 아래로 스크롤
            _ => 0,
        }
    }

    /// mousefilter.ts:48-51 `Hit` 동형 — end = 보고가 끝나는 인덱스(다음 스캔 시작점).
    struct Hit {
        end: usize,
        wheel: i32,
    }

    /// `u[i..]` 에서 십진 숫자(≥1자리)를 읽는다. JS `\d`(ASCII 0-9 한정) 동형.
    /// 값은 u64 wrapping 누적 — wheel_delta 의 ToInt32 절단 주석 참조.
    fn read_digits(u: &[u16], mut i: usize) -> Option<(u64, usize)> {
        let start = i;
        let mut v: u64 = 0;
        while i < u.len() && (0x30..=0x39).contains(&u[i]) {
            v = v.wrapping_mul(10).wrapping_add((u[i] - 0x30) as u64);
            i += 1;
        }
        if i == start {
            None
        } else {
            Some((v, i))
        }
    }

    /// mousefilter.ts:53-85 `matchReport` 동형 — u[from] 에서 시작하는 보고 하나를 매칭.
    /// 시도 순서(SGR → X10 → urxvt)와 각 분기의 non-match/null 반환 지점까지 동일하다.
    /// 입력은 UTF-16 코드유닛 열 — TS 의 charCodeAt/정규식 lastIndex 의미론과 정확히 겹친다.
    fn match_report(u: &[u16], from: usize) -> Option<Hit> {
        let esc = 0x1b_u16;
        // RE_SGR(ts:29): ESC [ < d+ ; d+ ; d+ [Mm]  — SGR(1006)과 SGR-Pixels(1016) 공통
        // (픽셀 좌표는 대형 십진수 — 자릿수 제한 없음).
        if u.len() > from + 2 && u[from] == esc && u[from + 1] == b'[' as u16 && u[from + 2] == b'<' as u16 {
            if let Some((b, i)) = read_digits(u, from + 3) {
                if u.get(i) == Some(&(b';' as u16)) {
                    if let Some((_x, i)) = read_digits(u, i + 1) {
                        if u.get(i) == Some(&(b';' as u16)) {
                            if let Some((_y, i)) = read_digits(u, i + 1) {
                                if u.get(i) == Some(&(b'M' as u16)) || u.get(i) == Some(&(b'm' as u16)) {
                                    return Some(Hit { end: i + 1, wheel: wheel_delta(b) });
                                }
                            }
                        }
                    }
                }
            }
        }
        // RE_X10(ts:31): ESC [ M + 원시 3 코드유닛. ts:60-72 — 정규식은 자릿수만 세므로
        // 값 하한(셋 다 OFFSET 이상)을 별도 검증하고, 매치 후 하한 미달이면 **null 반환**
        // (urxvt 재시도 없이 — TS 의 return null 과 동일 구조. ESC[M 은 urxvt 문법과
        // 겹치지 않아 행동 차이는 없다).
        if u.len() > from + 5 && u[from] == esc && u[from + 1] == b'[' as u16 && u[from + 2] == b'M' as u16 {
            let (b, x, y) = (u[from + 3], u[from + 4], u[from + 5]);
            if b >= OFFSET && x >= OFFSET && y >= OFFSET {
                return Some(Hit { end: from + 6, wheel: wheel_delta((b - OFFSET) as u64) });
            }
            return None;
        }
        // RE_URXVT(ts:30): ESC [ d+ ; d+ ; d+ M — 접두가 평범해 오탐 여지(ts:78-80):
        // 버튼(원시-32 ≥ 0)·좌표(≥ OFFSET) 하한을 만족할 때만 마우스로 인정.
        if u.len() > from + 1 && u[from] == esc && u[from + 1] == b'[' as u16 {
            if let Some((braw, i)) = read_digits(u, from + 2) {
                if u.get(i) == Some(&(b';' as u16)) {
                    if let Some((x, i)) = read_digits(u, i + 1) {
                        if u.get(i) == Some(&(b';' as u16)) {
                            if let Some((y, i)) = read_digits(u, i + 1) {
                                if u.get(i) == Some(&(b'M' as u16))
                                    && braw >= OFFSET as u64
                                    && x >= OFFSET as u64
                                    && y >= OFFSET as u64
                                {
                                    return Some(Hit { end: i + 1, wheel: wheel_delta(braw - OFFSET as u64) });
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// mousefilter.ts:96-112 `classifyMouseReport` 동형 — 청크 **전체가 보고로만 구성**될 때만
    /// Drop/Wheel, 그 외(혼합·절단·빈 청크)는 전부 Pass. 혼합을 Pass 로 두는 비대칭 근거
    /// (오폐기=입력 소실 > 유출 1회)는 TS 머리 주석(ts:89-95) 참조.
    pub fn classify_mouse_report(text: &str) -> MouseVerdict {
        if text.is_empty() {
            return MouseVerdict::Pass; // 빈 청크는 손대지 않는다(ts:97)
        }
        let u: Vec<u16> = text.encode_utf16().collect();
        let mut i = 0usize;
        let mut reports = 0u32;
        let mut net: i64 = 0; // 휠 노치 순증감(+아래/-위) — 배칭 청크를 한 번의 스크롤로 접는다
        while i < u.len() {
            let Some(hit) = match_report(&u, i) else {
                return MouseVerdict::Pass; // 마우스 아닌 유닛이 하나라도 있으면 통째로 통과(ts:104)
            };
            reports += 1;
            net += hit.wheel as i64;
            i = hit.end;
        }
        if reports == 0 {
            return MouseVerdict::Pass; // 도달 불가(빈 문자열은 위에서 컷) — 방어(ts:109)
        }
        if net == 0 {
            return MouseVerdict::Drop; // 휠 아님, 또는 상쇄(ts:110)
        }
        MouseVerdict::Wheel {
            dir: if net > 0 { 1 } else { -1 },
            count: net.unsigned_abs().min(u32::MAX as u64) as u32,
        }
    }

    /// A9 면제 술어 — cysd `surface.send_text` human 경로가 소비한다.
    /// 참 = '수신 텍스트 전체가 마우스 보고 시퀀스의 연접'(classify != Pass) ∧ bracketed
    /// paste 접두 아님. **참일 때만** last_human_input 갱신을 생략한다(순수 보고=미갱신·
    /// 비순수(혼합·절단·paste 래퍼)=갱신 — 회귀 핀은 코퍼스+handlers 테스트).
    pub fn is_pure_mouse_report(text: &str) -> bool {
        if text.starts_with(BRACKETED_PASTE_PREFIX) {
            return false; // 무조건 비면제(스펙 §D4+A9 명문)
        }
        classify_mouse_report(text) != MouseVerdict::Pass
    }

    /// `u[i]` 를 ASCII 바이트로 — 비-ASCII 코드유닛·범위 밖은 None.
    /// (자동 응답 문법은 전부 ASCII 다 — 비-ASCII 가 섞였다는 건 사람 글자라는 뜻이다.)
    fn ascii_at(u: &[u16], i: usize) -> Option<u8> {
        match u.get(i).copied() {
            Some(c) if c < 0x80 => Some(c as u8),
            _ => None,
        }
    }

    /// `u[i..]` 가 ASCII 리터럴 `lit` 로 시작하는가(경계 초과는 거짓 — 절단 방어).
    fn starts_with_ascii(u: &[u16], i: usize, lit: &[u8]) -> bool {
        lit.iter().enumerate().all(|(k, &b)| ascii_at(u, i + k) == Some(b))
    }

    /// CSI 응답의 파라미터 열 `d+(;d+)*` 를 읽는다 → (파라미터 **개수**, 다음 인덱스).
    /// 값은 판별에 쓰지 않으므로 버린다. 숫자를 하나도 못 읽거나 `;` 뒤가 숫자가 아니면
    /// None — 빈 파라미터(`ESC[?;c` 같은 형태)는 **미인식**으로 접어 사람 입력 쪽에 둔다.
    fn read_params(u: &[u16], from: usize) -> Option<(usize, usize)> {
        let (_, mut i) = read_digits(u, from)?;
        let mut n = 1usize;
        while ascii_at(u, i) == Some(b';') {
            let (_, j) = read_digits(u, i + 1)?;
            i = j;
            n += 1;
        }
        Some((n, i))
    }

    /// 터미널 자동 응답 **하나**를 `u[from]` 에서 매칭 → 성공 시 끝 인덱스(다음 스캔 시작점).
    /// `match_report`(마우스)와 같은 계약이다 — 부분 일치·의심스러운 형태는 전부 None 이다.
    fn match_terminal_autoreply(u: &[u16], from: usize) -> Option<usize> {
        const ESC: u8 = 0x1b;
        const BEL: u8 = 0x07;
        if ascii_at(u, from) != Some(ESC) {
            return None; // 자동 응답은 예외 없이 ESC 로 시작한다
        }
        // ① 마우스 보고 — 정본 매처에 위임(SGR·X10·urxvt 전 인코딩·좌표 하한 검증 포함).
        //    이 위임이 `is_pure_terminal_autoreply` 를 `is_pure_mouse_report` 의 상위 집합으로
        //    만든다(A9 면제는 그대로 살아 있고, 그 위에 자동 응답이 얹힌다).
        if let Some(hit) = match_report(u, from) {
            return Some(hit.end);
        }
        match ascii_at(u, from + 1)? {
            // ② CSI 계열 — ESC [
            b'[' => match ascii_at(u, from + 2) {
                // 포커스 보고(DECSET 1004). Claude Code 가 기동 시 1004h 를 켜므로 pane 을
                // 클릭·이탈할 때마다 흐른다 = 결함3 최다 발생원.
                Some(b'I') | Some(b'O') => Some(from + 3),
                // ★ADD-EMPTYDRAFT(0.15.2) colour-scheme report `ESC[?997;1n` (dark) / `;2n` (light) — DEC mode 2031, sent on a
                // theme change. Only these two values.
                Some(b'?') if starts_with_ascii(u, from + 2, b"?997;1n") || starts_with_ascii(u, from + 2, b"?997;2n") => {
                    Some(from + 9)
                }
                // ★ADD-EMPTYDRAFT DSR "terminal OK" `ESC[0n` — the reply to `ESC[5n`.
                Some(b'0') if ascii_at(u, from + 3) == Some(b'n') => Some(from + 4),
                // private 파라미터 응답 — DA1 / DECXCPR / kitty 플래그 / DECRPM 이 여기 모인다.
                Some(b'?') => {
                    let (n, i) = read_params(u, from + 3)?;
                    match ascii_at(u, i)? {
                        // DA1 `ESC[?<n>(;<n>)*c` — 파라미터 개수는 터미널마다 달라 제한 없음.
                        b'c' => Some(i + 1),
                        // DECXCPR `ESC[?<row>;<col>[;<page>]R` — `ESC[?6n` 의 응답.
                        b'R' if (2..=3).contains(&n) => Some(i + 1),
                        // kitty 키보드 프로토콜 플래그 `ESC[?<flags>u` — 파라미터 1개.
                        b'u' if n == 1 => Some(i + 1),
                        // DECRPM `ESC[?<mode>;<value>$y` — DECRQM(모드 질의)의 응답.
                        b'$' if n == 2 && ascii_at(u, i + 1) == Some(b'y') => Some(i + 2),
                        _ => None,
                    }
                }
                // DA2 `ESC[><n>(;<n>)*c` — 2차 장치 속성.
                Some(b'>') => {
                    let (_, i) = read_params(u, from + 3)?;
                    (ascii_at(u, i) == Some(b'c')).then_some(i + 1)
                }
                // CPR `ESC[<row>;<col>R` — `ESC[6n` 의 응답(파라미터 정확히 2개).
                // 숫자로 시작하는 다른 CSI(urxvt 마우스 `…M` 등)는 위 ① 이 이미 걸렀고,
                // 걸리지 않은 것은 종결자 불일치로 여기서 None 이 된다(보수적).
                // ★ADD-EMPTYDRAFT XTWINOPS size reports `ESC[<4|6|8>;<h>;<w>t` (pixels · cell · cells) — exactly three parameters.
                first => {
                    let (n, i) = read_params(u, from + 2)?;
                    let size_report = n == 3
                        && matches!(first, Some(b'4') | Some(b'6') | Some(b'8'))
                        && ascii_at(u, from + 3) == Some(b';');
                    match ascii_at(u, i)? {
                        b'R' if n == 2 => Some(i + 1),
                        // Codex 0.177.3 requests ANSI mode 8 (CSI 8 $ p).
                        // The native xterm reply CSI 8 ; 0 $ y is DECRPM
                        // without '?'. Only an exact mode/status reply is
                        // exempt, and only on the measured Mac route.
                        b'$' if cfg!(target_os = "macos")
                            && n == 2
                            && ascii_at(u, i - 2) == Some(b';')
                            && matches!(ascii_at(u, i - 1), Some(b'0'..=b'4'))
                            && ascii_at(u, i + 1) == Some(b'y') => Some(i + 2),
                        b't' if size_report => Some(i + 1),
                        _ => None,
                    }
                }
            },
            // ③ DCS 계열 — ESC P … ESC \  (DA3 / XTVERSION / DECRQSS)
            b'P' => {
                let (hex_only, body) = if starts_with_ascii(u, from + 2, b"!|") {
                    (true, from + 4) // DA3 `ESC P!|<hex>ESC\` — 16진 단말 유닛 ID.
                } else if starts_with_ascii(u, from + 2, b">|") {
                    (false, from + 4) // XTVERSION `ESC P>|<이름/버전>ESC\`.
                } else if starts_with_ascii(u, from + 2, b"1$r") || starts_with_ascii(u, from + 2, b"0$r") {
                    (false, from + 5) // ★ADD-EMPTYDRAFT DECRQSS reply `ESC P<0|1>$r<setting>ESC\`.
                } else {
                    return None;
                };
                let mut i = body;
                loop {
                    match ascii_at(u, i) {
                        // 본문은 좁게 받는다 — DA3 는 16진만, XTVERSION 은 인쇄가능 ASCII 만.
                        // 임의 바이트를 삼키면 사람 입력이 DCS 뒤에 숨어 면제받을 수 있다.
                        Some(c) if (hex_only && c.is_ascii_hexdigit())
                            || (!hex_only && (0x20..=0x7e).contains(&c)) =>
                        {
                            i += 1
                        }
                        _ => break,
                    }
                }
                if i == body {
                    return None; // 빈 본문 = 미인식(절단 방어)
                }
                starts_with_ascii(u, i, b"\x1b\\").then_some(i + 2)
            }
            // ④ OSC 색 질의 응답 — ESC ] 1[012] ; <본문> (BEL | ESC \)
            //    10=전경 11=배경 12=커서. 종결자 두 형태를 모두 받는다(터미널마다 다름).
            b']' => {
                if ascii_at(u, from + 2) != Some(b'1')
                    || !matches!(ascii_at(u, from + 3), Some(b'0') | Some(b'1') | Some(b'2'))
                    || ascii_at(u, from + 4) != Some(b';')
                {
                    return None;
                }
                let mut i = from + 5;
                while let Some(c) = ascii_at(u, i) {
                    if !(0x20..=0x7e).contains(&c) {
                        break; // 제어문자(BEL·ESC 포함) = 본문 끝
                    }
                    i += 1;
                }
                if i == from + 5 {
                    return None; // 빈 본문 = 미인식
                }
                match ascii_at(u, i) {
                    Some(BEL) => Some(i + 1),
                    Some(ESC) => starts_with_ascii(u, i, b"\x1b\\").then_some(i + 2),
                    _ => None, // 종결자 없음 = 절단
                }
            }
            _ => None,
        }
    }

    /// ★B1(0.14.24) 터미널 **자동 응답** 술어 — cysd `surface.send_text` human 경로가 소비한다.
    /// `is_pure_mouse_report` 의 **상위 집합**이다(순수 마우스 보고면 이 술어도 참).
    ///
    /// 왜 필요한가(결함3 주범): GUI 는 `term.onData` 로 나오는 **모든** 바이트를
    /// `send_input(human=true)` 로 데몬에 올린다(`ui/src/main.ts`). 그런데 onData 에는 사람이
    /// 친 글자만 오지 않는다 — Claude Code 는 기동 시 포커스 보고(`ESC[?1004h`)를 켜므로 pane 을
    /// 클릭·이탈할 때마다 `ESC[I`/`ESC[O` 가 흐르고(`ui/src/trackfilter.ts` 가 1004 를 보존한다),
    /// 커서위치 질의(`ESC[6n`·`ESC[?6n`)·DA·XTVERSION·DECRPM·kitty 플래그·OSC 색 질의의
    /// **응답**도 같은 경로로 올라온다. 이것들이 `last_human_input` 을 찍으면 이후 3초
    /// (`typing_guard_secs`) 동안 다른 노드의 `send-key Return` 이 `typing_guard` 로 거부된다 —
    /// **오너가 master pane 을 클릭해 보고를 읽는 순간부터 노드 보고의 제출 Enter 가 먹지 않는다.**
    ///
    /// 판정 규약(A9 와 같은 보수성): 청크 **전체**가 아래 시퀀스의 연접일 때만 참이다. 사람
    /// 글자가 하나라도 섞이면(혼합)·시퀀스가 잘렸으면(절단)·빈 문자열이면 거짓이고,
    /// `ESC[200~`(bracketed paste) 접두는 **무조건 거짓**이다(A9 규약 유지). 위험한 방향은
    /// 오폐기가 아니라 **오면제**(사람 입력을 기계로 오인해 가드를 안 켜는 것)이므로 애매하면
    /// 전부 거짓으로 접는다.
    ///
    /// 인식 목록: 마우스 보고(기존 매처 위임) · 포커스 `ESC[I`/`ESC[O` · CPR `ESC[<n>;<n>R` ·
    /// DECXCPR `ESC[?<n>;<n>[;<n>]R` · DA1 `ESC[?<n>(;<n>)*c` · DA2 `ESC[><n>(;<n>)*c` ·
    /// DA3 `ESC P!|<hex>ESC\` · XTVERSION `ESC P>|<텍스트>ESC\` · DEC DECRPM `ESC[?<n>;<n>$y` ·
    /// macOS: ANSI DECRPM `ESC[<mode>;<0..4>$y` (Codex 0.177.3 startup, A3821) ·
    /// kitty 키보드 플래그 `ESC[?<n>u` · OSC 10/11/12 색 응답 `ESC]1[012];<본문>(BEL|ESC\)` ·
    /// ★ADD-EMPTYDRAFT: 색 구성 보고 `ESC[?997;<1|2>n` · DSR `ESC[0n` · 창 크기 보고 `ESC[<4|6|8>;<h>;<w>t` · DECRQSS `ESC P<0|1>$r…ESC\`.
    pub fn is_pure_terminal_autoreply(text: &str) -> bool {
        if text.is_empty() || text.starts_with(BRACKETED_PASTE_PREFIX) {
            return false;
        }
        let u: Vec<u16> = text.encode_utf16().collect();
        let mut i = 0usize;
        while i < u.len() {
            match match_terminal_autoreply(&u, i) {
                // end > i 는 무한 루프 방어 — 매처가 진전 없이 성공하는 일은 없어야 한다.
                Some(end) if end > i => i = end,
                _ => return false, // 자동 응답 아닌 유닛이 하나라도 있으면 통째로 거짓
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {

    /// ★(0.14.42 · S21-SETTLE) 정착 증명 문자열 계약 — 생산(접미)·소비(파서)·끔 스위치 판정이 한 곳에서 맞물린다.
    #[test]
    fn s21_send_settle_tag_roundtrip_and_env_off() {
        let msg = format!(
            "{} [{}:submit_settling]{}",
            super::MSG_TYPING_GUARD,
            super::DRAFT_GATE_TAG,
            super::send_settle_suffix(137)
        );
        assert!(msg.ends_with(" [settle:137]"), "{msg}");
        assert_eq!(super::send_settle_hint_ms(&msg), Some(137));
        // 뒤에 다른 안내가 붙어도 읽는다(send_key 별칭 안내 자리).
        assert_eq!(super::send_settle_hint_ms(&format!("{msg} (key hint)")), Some(137));
        // D-12 태그 없는 문구의 settle 은 증명이 아니다(다른 거부·본문 인용 오인 차단).
        assert_eq!(super::send_settle_hint_ms("human is typing [settle:5]"), None);
        // 증명 없는 D-12 거부 · 깨진 값 · 결측.
        assert_eq!(super::send_settle_hint_ms(&format!("x [{}:pending_input]", super::DRAFT_GATE_TAG)), None);
        assert_eq!(super::send_settle_hint_ms("x [draft_gate:screen_occupied] [settle:abc]"), None);
        assert_eq!(super::send_settle_hint_ms("x [draft_gate:screen_occupied] [settle:12"), None);
        for off in ["0", "false", "OFF", " off "] {
            assert!(super::send_settle_env_off(Some(off)), "{off}");
        }
        for on in [None, Some("1"), Some("on"), Some(""), Some("no")] {
            assert!(!super::send_settle_env_off(on), "{on:?}");
        }
    }

    #[test]
    fn a3821_ansi_mode_report_exempts_only_the_exact_native_reply() {
        use super::mousereport::is_pure_terminal_autoreply;

        let measured_platform = cfg!(target_os = "macos");
        for reply in ["\x1b[8;0$y", "\x1b[4;1$y", "\x1b[20;2$y", "\x1b[8;3$y", "\x1b[8;4$y"] {
            assert_eq!(is_pure_terminal_autoreply(reply), measured_platform, "{reply:?}");
        }
        for chunk in [
            "1234567", "\x1b[8$p", "\x1b[8;0$p", "\x1b[8;$y", "\x1b[;0$y",
            "\x1b[8;0;0$y", "\x1b[8;5$y", "\x1b[8;00$y", "\x1b[8;0$",
            "draft\x1b[8;0$y", "\x1b[8;0$ydraft",
            "\x1b[200~\x1b[8;0$y\x1b[201~",
        ] {
            assert!(!is_pure_terminal_autoreply(chunk), "{chunk:?}");
        }
        assert!(is_pure_terminal_autoreply("\x1b[O\x1b[?1007;0$y\x1b[?1;2c\x1b[63;3R"));
        assert_eq!(is_pure_terminal_autoreply("\x1b[O\x1b[8;0$y\x1b[63;3R"), measured_platform);
    }

    /// 소켓 환경변수 변경은 --test-threads=1 로 직렬 실행하며, 실패해도 원래 값을 복원한다.
    #[test]
    fn d06_lib_default_socket_path_is_absolute_and_env_free() {
        struct RestoreSocketEnv(Option<std::ffi::OsString>);
        impl Drop for RestoreSocketEnv {
            fn drop(&mut self) {
                match &self.0 {
                    Some(value) => std::env::set_var(super::ENV_SOCKET, value),
                    None => std::env::remove_var(super::ENV_SOCKET),
                }
            }
        }
        let _restore = RestoreSocketEnv(std::env::var_os(super::ENV_SOCKET));
        let expected = super::default_socket_path();
        assert!(expected.is_absolute(), "기본 소켓은 절대경로여야 한다: {expected:?}");
        #[cfg(unix)]
        assert!(expected.ends_with("cys/cys.sock"), "unix 기본 소켓 규약: {expected:?}");
        for value in ["False", "./x.sock", "/h/isolated/cys.sock", ""] {
            std::env::set_var(super::ENV_SOCKET, value);
            assert_eq!(super::default_socket_path(), expected, "CYS_SOCKET={value:?} 를 보지 않아야 한다");
        }
    }

    /// ★C3-c(2026-09-17 3라운드) 공용 BOM 전처리 핀 — 선두 1개만 벗기고 나머지 바이트는 그대로.
    /// (src-tauri 의 k2_03 핀과 같은 표본 — 그쪽은 이제 이 함수를 쓰므로 표본이 갈리면 여기서 먼저 red.)
    #[test]
    fn strip_utf8_bom_strips_exactly_one_leading_bom() {
        let bom = "\u{FEFF}{\"depts\":{\"dept-1\":{\"display_name\":\"영업부\"}}}";
        assert!(serde_json::from_str::<serde_json::Value>(bom).is_err(), "serde 가 BOM 을 받아들인다면 헬퍼 필요성을 재검토");
        let v: serde_json::Value = serde_json::from_str(super::strip_utf8_bom(bom)).expect("BOM 을 벗기면 파싱된다");
        assert_eq!(v["depts"]["dept-1"]["display_name"], "영업부");
        assert_eq!(super::strip_utf8_bom("{}"), "{}", "BOM 없는 입력은 그대로");
        assert_eq!(super::strip_utf8_bom(""), "");
        assert_eq!(super::strip_utf8_bom("\u{FEFF}"), "", "BOM 만 있으면 빈 문자열");
        assert_eq!(super::strip_utf8_bom("a\u{FEFF}b"), "a\u{FEFF}b", "값 안의 U+FEFF 는 보존");
        assert_eq!(super::strip_utf8_bom("\u{FEFF}\u{FEFF}x"), "\u{FEFF}x", "선두 1개만 벗긴다(그 뒤는 데이터)");
        // 수명: 반환 슬라이스는 입력을 빌린다(복사 없음) — 긴 파일에서도 비용 0.
        let owned = String::from("\u{FEFF}{}");
        let s: &str = super::strip_utf8_bom(&owned);
        assert_eq!(s.as_ptr(), owned.as_ptr().wrapping_add(3), "BOM 3바이트 뒤를 가리키는 빌림이어야 한다");
    }

    // ── ★(U-10) 좌석 제4 등급 `gate_pending` 축: 롤백 킬스위치 + wire 술어 순수 코어 ──
    //   env 를 만지는 래퍼가 아니라 **순수 코어**를 잰다(cargo test 는 스레드 병렬이라
    //   env 변조 테스트는 형제 테스트를 오염시킨다 — d5 판독기 핀과 같은 분리 이유).
    #[test]
    fn gate_pending_kill_switch_only_zero_disables() {
        // 기본(미설정) = 축 노출. 이 단위엔 생산자가 없어 기본값이 곧 종전 동작이다.
        assert!(super::gate_pending_axis_enabled_from(None), "미설정에서 축이 꺼졌다");
        assert!(!super::gate_pending_axis_enabled_from(Some("0")), "\"0\" 이 축을 끄지 못한다(롤백 불능)");
        // 느슨한 falsy 로는 꺼지지 않는다 — 오타 한 글자로 안전장치가 조용히 꺼지는 사고 방지.
        for loose in ["", "false", "off", "no", "1", "00", " 0"] {
            assert!(
                super::gate_pending_axis_enabled_from(Some(loose)),
                "느슨한 값 {loose:?} 가 축을 껐다(엄격 비교 회귀)"
            );
        }
    }

    #[test]
    fn gate_pending_wire_predicate_folds_unknown_shapes_to_no_signal() {
        use serde_json::json;
        let obj = json!({"gate": "disclaimer", "since": 1.0});
        assert!(super::gate_pending_from_wire_with(true, &obj), "object 가 보류로 읽히지 않는다");
        // ★null·키 부재 = '이 축에 대해 말할 것이 없음'(구 데몬). 부정이 아니다 — 종전 판정으로 흐른다.
        for v in [json!(null), json!(true), json!(false), json!(0), json!("gated"), json!([])] {
            assert!(
                !super::gate_pending_from_wire_with(true, &v),
                "비 object 값 {v} 이 보류로 접혔다(판정불가→미충족 = 부트 라이브락 경로)"
            );
        }
        // 킬스위치 off 면 값과 무관하게 무신호(축 통째 생략) — 단일 지점 롤백의 계약.
        assert!(!super::gate_pending_from_wire_with(false, &obj),
                "킬스위치 off 인데 축이 살아 있다(롤백 1지점 계약 붕괴)");
    }

    #[test]
    fn gate_pending_wire_key_is_the_single_name() {
        // 데몬 2메서드·topology·python 미러가 공유하는 키 이름. 바뀌면 축이 조용히 사라진다.
        assert_eq!(super::GATE_PENDING_KEY, "gate_pending");
        assert_eq!(super::ENV_GATE_PENDING, "CYS_GATE_PENDING");
    }

    // ── ★(U-11) 보류 귀결: 만료 규약 · 롤백 킬스위치 · 종료코드 ──
    #[test]
    fn gate_pending_ttl_expires_only_past_the_bound_and_folds_unknown_time_to_fresh() {
        let ttl = super::GATE_PENDING_TTL_SECS;
        assert!(super::gate_pending_fresh(1000.0, 1000.0, ttl), "갓 찍은 표식이 만료로 읽힌다");
        assert!(super::gate_pending_fresh(1000.0, 1000.0 + ttl, ttl), "경계값이 만료로 접혔다");
        assert!(!super::gate_pending_fresh(1000.0, 1000.0 + ttl + 1.0, ttl),
                "TTL 초과 표식이 살아남는다 — 부트 라이브락 상한 붕괴");
        // 시계 되돌림·스큐·NaN = 판정 불가 → **유효**(관측 유지). 만료로 접으면 보류가 조용히
        // already_alive 로 되돌아간다 — 이 단위가 없애려는 바로 그 상태다.
        assert!(super::gate_pending_fresh(2000.0, 1000.0, ttl), "미래 since 가 만료로 접혔다");
        assert!(super::gate_pending_fresh(f64::NAN, 1000.0, ttl), "NaN since 가 만료로 접혔다");
        assert!(super::gate_pending_fresh(1000.0, f64::NAN, ttl), "NaN now 가 만료로 접혔다");
    }

    #[test]
    fn gate_pending_close_override_folds_both_switches_so_rollback_is_never_half() {
        // 기본(둘 다 미설정) = 신동작(보류).
        assert!(!super::gate_pending_close_override_from(None, None),
                "기본값이 종전 close 다(신동작 소실)");
        // 어느 하나만 눌러도 기능 **전체**가 꺼진다 — 반쪽 롤백(pane 은 남는데 좌석은
        // already_alive)이 가장 위험한 상태다.
        assert!(super::gate_pending_close_override_from(Some("1"), None),
                "보류 롤백 스위치가 듣지 않는다");
        assert!(super::gate_pending_close_override_from(None, Some("0")),
                "축 스위치를 껐는데 CLI 가 계속 보류한다 — 관측 없는 보류(허위 READY)");
        assert!(super::gate_pending_close_override_from(Some("1"), Some("0")),
                "두 스위치 동시 사용이 서로를 상쇄했다");
    }

    #[test]
    fn gate_pending_close_switch_only_literal_one_reverts() {
        assert!(!super::gate_pending_close_from(None), "미설정이 종전 close 로 접혔다(신동작 소실)");
        assert!(super::gate_pending_close_from(Some("1")), "\"1\" 이 롤백을 켜지 못한다");
        for loose in ["true", "yes", "on", "", "0", "01", " 1"] {
            assert!(!super::gate_pending_close_from(Some(loose)),
                    "느슨한 값 {loose:?} 이 롤백을 켰다(오타로 안전장치가 뒤집힘)");
        }
    }

    // ── ★(BLOCK-3 · BLOCK-4 · 2026-08-24) 마스터 롤백 스위치 · '엄격+즉시close' 불변식 ──

    /// ★BLOCK-4 전수 진리표 — 관련 env **전 조합**(5값 × 7축 = 78,125)에서
    /// "엄격 판정 + 즉시 close" 가 **성립하지 않음**을 단언한다.
    ///
    /// 이 조합이 성립하면 관문 화면이 영원히 ready 가 아니고 → readiness 타임아웃 →
    /// `LaunchFailed` 강등 → 호출부 `surface.close` 로 **전 pane 이 죽는다**. 문서화된 롤백
    /// 스위치가 기저보다 파괴적인 상태를 만드는 것이 재난④의 정체다.
    ///
    /// ★(U-17) 축이 여섯에서 일곱으로 늘었다 — 핀을 **지우지 않고 이사**시켰다: 기존 세 축
    /// 단언은 그대로 두고 `profile_gate_observe_only` 를 같은 AND 사슬에 **추가**한다.
    /// 새 축만 엄격하게 남으면 마스터 스위치가 다시 거짓말이 되기 때문이다(완화가 아니라 강화).
    ///
    /// ★(0.14.31 · 수렴 R2) 여덟 번째 축 `version_pin_legacy`(확인 경계의 버전 대조)도 같은
    /// 사슬에 **추가**한다. 이 축을 빠뜨린 판이 정확히 reviewer-claude major/codex blocking
    /// 재기의 형상이었다: 마스터를 눌러도 버전 축만 엄격해 Return 이 0발인 채 좌석이 close 됐다.
    #[test]
    fn strict_judgment_and_immediate_close_is_unreachable_in_every_env_combination() {
        const VALS: [Option<&str>; 5] = [None, Some(""), Some("0"), Some("1"), Some("true")];
        let (mut close_seen, mut master_seen) = (0usize, 0usize);
        for m in VALS {
            for r in VALS {
                for g in VALS {
                    for t in VALS {
                        for c in VALS {
                            for a in VALS {
                                for p in VALS {
                                for vp in VALS {
                                let ax = super::gate_axes_from(m, r, g, t, c, a, p, vp);
                                if ax.gate_pending_close {
                                    close_seen += 1;
                                    assert!(
                                        ax.readiness_legacy
                                            && ax.inject_guard_off
                                            && ax.trust_legacy
                                            && ax.profile_gate_observe_only
                                            && ax.version_pin_legacy,
                                        "★재난④ 조합: 보류가 close 로 강등됐는데 판정 축이 \
                                         엄격하게 남았다 — master={m:?} readiness={r:?} \
                                         guard={g:?} trust={t:?} close={c:?} axis={a:?} \
                                         profile={p:?} version_pin={vp:?} → {ax:?}"
                                    );
                                }
                                if super::boot_gates_master_off_from(m) {
                                    master_seen += 1;
                                    assert!(
                                        ax.readiness_legacy
                                            && ax.inject_guard_off
                                            && ax.trust_legacy
                                            && ax.gate_pending_close
                                            && ax.profile_gate_observe_only
                                            && ax.version_pin_legacy,
                                        "마스터 스위치가 전 축을 되돌리지 못했다 → {ax:?}"
                                    );
                                }
                                }
                                }
                            }
                        }
                    }
                }
            }
        }
        // 진리표가 **공허하지 않다**(해당 조합이 실제로 존재한다)는 것까지 확인한다.
        assert!(close_seen > 0 && master_seen > 0,
                "진리표가 대상 조합을 하나도 밟지 않았다(close={close_seen} master={master_seen})");
    }

    /// ★계측 타당성(in-band) — **수리 전 조립**에서는 그 조합이 실제로 성립했다.
    #[test]
    fn pre_fix_composition_reproduced_strict_judgment_with_immediate_close() {
        // 구 조립: close 강등은 두 축 스위치의 OR 였고(`CYS_GATE_PENDING=0` 단독으로 참),
        // readiness 는 **자기 노브만** 봤다(미설정 = 엄격).
        let close = super::gate_pending_close_override_from(None, Some("0"));
        let strict = !crate::readiness::legacy_v1_from(None);
        assert!(
            close && strict,
            "계측 무효: 구 조립에서 '엄격 + 즉시 close' 가 성립하지 않는다면 BLOCK-4 서사가 틀린 것"
        );
        // 지금 조립은 같은 입력에서 판정도 함께 종전으로 푼다.
        let ax = super::gate_axes_from(None, None, None, None, None, Some("0"), None, None);
        assert!(ax.gate_pending_close && ax.readiness_legacy && ax.inject_guard_off
                    && ax.profile_gate_observe_only && ax.version_pin_legacy,
                "축 스위치 단독이 여전히 엄격 판정을 남긴다 → {ax:?}");
    }

    /// ★BLOCK-3 — 개별 노브는 **자기 축만** 끄고(리뷰어 4칸 진리표의 사실), 종전 동작 전체
    /// 복귀는 **마스터 스위치 하나**로 된다.
    #[test]
    fn master_switch_alone_restores_the_previous_behavior_on_every_axis() {
        // ① `CYS_READINESS_V1=1` 단독 — ready 는 나지만 주입 가드가 그대로다(= 여전히 rc 78).
        let only_v1 = super::gate_axes_from(None, Some("1"), None, None, None, None, None, None);
        assert!(only_v1.readiness_legacy);
        assert!(
            !only_v1.inject_guard_off,
            "V1 단독이 주입 가드까지 껐다면 리뷰어 4칸 진리표(종전 복귀 조합은 둘)가 틀린 것 — \
             이 대조군이 마스터 스위치의 존재 이유다"
        );
        // ② `CYS_INJECT_GATE_GUARD=0` 단독 — 가드만 열리고 판정은 엄격(관문 화면은 보류).
        let only_guard = super::gate_axes_from(None, None, Some("0"), None, None, None, None, None);
        assert!(only_guard.inject_guard_off && !only_guard.readiness_legacy);
        // ③ 리뷰어가 찾은 '종전 복귀의 유일한 조합' — 사람이 둘을 동시에 기억해야 했다.
        let both = super::gate_axes_from(None, Some("1"), Some("0"), None, None, None, None, None);
        assert!(both.readiness_legacy && both.inject_guard_off);
        assert!(!both.gate_pending_close, "노브 둘이 보류 귀결까지 바꾸면 축 경계가 무너진다");
        // ④ ★마스터 하나 = 네 축 전부 종전.
        let master = super::gate_axes_from(Some("0"), None, None, None, None, None, None, None);
        assert_eq!(
            master,
            super::GateAxes {
                readiness_legacy: true,
                inject_guard_off: true,
                trust_legacy: true,
                gate_pending_close: true,
                profile_gate_observe_only: true,
                version_pin_legacy: true,
            },
            "마스터 스위치가 '하나를 끄면 전부 복귀' 계약을 지키지 못한다"
        );
        // ⑤ 엄격 비교 — 오타로 안전장치가 조용히 뒤집히지 않는다(형제 게이트와 같은 규율).
        for loose in [None, Some(""), Some("off"), Some("false"), Some("no"), Some(" 0"), Some("1")] {
            assert!(!super::boot_gates_master_off_from(loose),
                    "마스터 스위치가 느슨한 값 {loose:?} 을 받아들였다");
        }
        assert!(super::boot_gates_master_off_from(Some("0")));
        assert_eq!(super::ENV_BOOT_GATES, "CYS_BOOT_GATES");
    }

    /// ★소스 핀 — 축 노브 셋이 **전부** 상위 접기값을 OR 한다. 하나라도 빠지면 마스터
    /// 스위치가 거짓말이 되고, 그 축만 엄격하게 남아 BLOCK-4 경로가 되살아난다.
    #[test]
    fn every_axis_knob_folds_in_the_master_switch_source_pin() {
        const FOLD: &str = "|| crate::gate_axes_forced_legacy()";
        let r = include_str!("readiness.rs");
        let g = include_str!("inject_guard.rs");
        // ★(U-17) 새 축도 같은 계약을 진다 — 핀을 지우지 않고 항목을 **추가**한다.
        let pg_all = include_str!("profile_gate.rs");
        let pg = &pg_all[..pg_all.find("#[cfg(test)]").expect("profile_gate 테스트 앵커 부재")];
        assert_eq!(r.matches(FOLD).count(), 1, "readiness 축이 상위 접기값을 소비하지 않는다");
        assert_eq!(
            g.matches(FOLD).count(),
            3,
            "inject_guard 의 세 축(가드·신뢰·버전 핀) 중 하나가 상위 접기값을 소비하지 않는다 \
             — 하나라도 빠지면 마스터를 눌러도 그 축만 엄격하게 남는다(수렴 R2 회귀)"
        );
        assert_eq!(
            pg.matches(FOLD).count(),
            1,
            "profile_gate 축이 상위 접기값을 소비하지 않는다 — 마스터 스위치를 눌러도 인증 \
             판정기만 엄격하게 남는다"
        );
        // 그리고 축별 env 판독은 여전히 1지점이다(형제 검체가 세는 계약을 깨지 않았다).
        assert_eq!(r.matches("std::env::var(ENV_V1)").count(), 1);
        assert_eq!(g.matches("std::env::var(ENV_GUARD_OFF)").count(), 1);
        assert_eq!(g.matches("std::env::var(ENV_TRUST_V1)").count(), 1);
        assert_eq!(g.matches("std::env::var(ENV_VERSION_PIN)").count(), 1);
        assert_eq!(pg.matches("std::env::var(ENV_OBSERVE_ONLY)").count(), 1);
    }

    /// ★(BLOCK-3 잔여분 · 2026-08-24) **마스터 스위치가 데몬까지 닿는다.**
    ///
    /// 데몬의 유일한 직렬화 지점(`cysd/state.rs::gate_pending_wire`)은 술어 하나
    /// (`gate_pending_axis_enabled`)를 본다. 종전엔 그 술어가 `CYS_GATE_PENDING` **만** 읽어,
    /// 마스터(`CYS_BOOT_GATES=0`)를 눌러도 이미 실린 표식이 **TTL 30분까지 계속 직렬화**됐다 —
    /// CLI 는 종전 판정으로 돌아갔는데 데몬은 여전히 좌석을 보류로 내보내는 **반쪽 롤백**이다.
    #[test]
    fn master_switch_reaches_the_daemon_serialization_axis() {
        fn on(m: Option<&str>, c: Option<&str>, a: Option<&str>) -> bool {
            super::gate_pending_axis_effective_from(m, c, a)
        }
        // ① 기본(전 스위치 미설정) = 축 노출(신동작). 여기가 뒤집히면 기능이 통째로 사라진다.
        assert!(on(None, None, None), "기본에서 축이 꺼졌다");
        // ② 세 스위치 **각각 단독**으로 축을 끈다 — 어느 손잡이를 눌러도 기능 전체가 꺼진다.
        assert!(
            !on(Some("0"), None, None),
            "★마스터 스위치가 데몬 직렬화 축에 닿지 않는다 — 눌러도 표식이 TTL 까지 계속 나간다"
        );
        assert!(!on(None, Some("1"), None), "강등 스위치가 축을 끄지 못한다(반쪽 롤백)");
        assert!(!on(None, None, Some("0")), "축 스위치가 축을 끄지 못한다");
        // ③ 엄격 비교 — 오타 하나로 안전장치가 조용히 뒤집히지 않는다(형제 게이트와 같은 규율).
        for loose in [Some(""), Some("false"), Some("off"), Some("no"), Some(" 0"), Some("1")] {
            assert!(on(loose, None, None), "마스터가 느슨한 값 {loose:?} 을 받았다");
        }
        for loose in [Some(""), Some("true"), Some("yes"), Some("on"), Some(" 1")] {
            assert!(on(None, loose, None), "강등 스위치가 느슨한 값 {loose:?} 을 받았다");
            assert!(on(None, None, loose), "축 스위치가 느슨한 값 {loose:?} 을 받았다");
        }
        // ④ **불변식 단일 소유** — 축 노출은 언제나 보류 귀결의 부정이다(전 조합 대조).
        //   갈리는 순간 둘 중 하나다: 관측 없는 보류(허위 READY) 또는 귀결 없는 관측(영구 미충족).
        const VALS: [Option<&str>; 5] = [None, Some(""), Some("0"), Some("1"), Some("true")];
        for m in VALS {
            for c in VALS {
                for a in VALS {
                    let ax = super::gate_axes_from(m, None, None, None, c, a, None, None);
                    assert_eq!(
                        on(m, c, a),
                        !ax.gate_pending_close,
                        "축 노출과 보류 귀결이 갈렸다: master={m:?} close={c:?} axis={a:?}"
                    );
                }
            }
        }
        // ⑤ 소스 핀 — 데몬 직렬화 지점이 자기 판정을 복제하지 않고 이 술어를 경유한다.
        let st = include_str!("bin/cysd/state.rs");
        assert!(
            st.contains("if !cys::gate_pending_axis_enabled() {"),
            "데몬 직렬화 지점이 축 술어를 경유하지 않는다 — 롤백이 다시 두 갈래가 된다"
        );
        // ⑥ 그리고 래퍼는 세 env 를 **전부** 읽는다 — 하나라도 빠지면 그 손잡이가 데몬에
        //   닿지 않는다(그것이 이 결함의 정체였다: 마스터를 눌러도 데몬은 못 들었다).
        let lib = include_str!("lib.rs");
        let head = &lib[lib
            .find("pub fn gate_pending_axis_enabled() -> bool {")
            .expect("축 술어 래퍼 소실")..];
        let body = &head[..head.find("\n}\n").expect("래퍼 본문 경계 소실")];
        for env in [
            "std::env::var(ENV_BOOT_GATES)",
            "std::env::var(ENV_GATE_PENDING_CLOSE)",
            "std::env::var(ENV_GATE_PENDING)",
        ] {
            assert!(
                body.contains(env),
                "축 술어가 `{env}` 를 읽지 않는다 — 그 손잡이는 데몬에 닿지 않는다"
            );
        }
    }

    #[test]
    fn gate_pending_exit_code_stays_outside_the_gate_exit_space() {
        // 2~11 은 javis_bootstrap 헤더 표가 소유한 만원 공간이다(H-DOC-4 유령·결손 대조).
        assert_eq!(super::EXIT_GATE_PENDING, 78);
        assert!(!(2..=11).contains(&super::EXIT_GATE_PENDING),
                "게이트 exit 공간을 침범했다 — 헤더 표와 충돌");
        assert_ne!(super::EXIT_GATE_PENDING, super::EXIT_BOOT_BUSY, "형제 sysexits 값과 충돌");
        assert_eq!(super::ENV_GATE_PENDING_CLOSE, "CYS_GATE_PENDING_CLOSE");
    }

    /// ★(0.14.43 · E2 · 통합 9 · 성찰 R1F-PK) 데몬(`src/bin/cysd/*.rs` 전부)과 저장소의 빌드 스크립트(`build.rs`)에 IOReport **강링크**(link 속성으로 묶기)가
    /// 다시 들어오지 않는다 — CI 가시판 핀. 비공개 dylib(IOReport)을 링크 속성으로 묶으면 그 라이브러리가 사라진 macOS 에서 데몬이 **뜨지 않는다**(dyld 가 기동 전에 실패).
    /// E2 는 이를 지연 로딩(dlopen)으로 바꿨고, 같은 핀이 `hwmon.rs` 안(`e2_source_has_no_ioreport_strong_link`)에도 있다. 그러나 태그 레인(release.yml)은
    /// `--skip hwmon::` 으로 그 모듈 전체를 건너뛰어 **거기서는 돌지 않는다**(브랜치 CI·윈도우 헬스는 성찰 R1F-PK 부터 깨질 검체 하나 — `snapshot_has_all_sections` — 만
    /// 건너뛴다). 안 도는 핀은 게이트가 아니다 → 같은 로직을 skip 에 걸리지 않는 이 자리에 둔다(`cargo test --lib` 가 도는 레인).
    ///
    /// 넓힌 범위(S3 minor 8): ① `hwmon.rs` 하나가 아니라 `src/bin/cysd/` 의 `.rs` **전부**(새 파일 포함 — 디렉터리를 실행 시점에 훑는다) ② `#[link(…)]` 뿐 아니라
    /// `cfg_attr(…, link(…))` 꼴 ③ 빌드 스크립트의 `cargo:rustc-link-lib`·`rustc-link-arg` + IOReport. 판정자가 **스캐너 자신**이라, 실제 소스를 보기 전에 합성한
    /// 양성(잡아야 한다)·음성(잡으면 안 된다) 입력으로 스캐너가 정말 가르는지 먼저 확인한다(계측 유효성 — 측정 불능은 통과가 아니다).
    /// 이 핀은 소스의 **모양**만 본다(조각으로 이어 붙인 `rustc-link-lib` 문자열·의존 크레이트가 들여온 링크는 못 본다) — 진짜 최종 판정자는 산출물이고,
    /// `scripts/check-no-ioreport-link.sh`(`otool -L`)가 브랜치 CI 맥 레인과 릴리스 맥 레그에서 cysd 바이너리를 직접 본다.
    /// 금지 문자열은 조각으로 이어 붙인다 — `git grep` 으로 강링크를 찾는 사람에게 이 핀이 가짜 양성으로 잡히지 않게 한다(스캔 대상에 이 파일은 없어 자기참조는 없다).
    #[test]
    fn e2_cysd_hwmon_source_has_no_ioreport_strong_link() {
        // ── 스캐너(순수 함수) ──
        // link 속성의 인자 문자열을 전부 돌려준다 — `#[link(…)]` 와 `cfg_attr(…, link(…))` 둘 다. 공백·줄바꿈을 지운 뒤 `link(` 를 찾되 앞 글자가 `[`·`,`·`(` 인
        // 속성 문맥만 센다(`symlink(`·`read_link(` 같은 식별자 꼬리는 제외). 인자는 첫 `)` 까지다(`name = "…", kind = "…"` 에는 중첩 괄호가 없다).
        fn link_attr_args(src: &str) -> Vec<String> {
            let squashed: String = src.split_whitespace().collect();
            let (mut out, mut from) = (Vec::new(), 0);
            while let Some(i) = squashed[from..].find("link(") {
                let at = from + i;
                from = at + "link(".len();
                if !matches!(squashed[..at].chars().next_back(), Some('[' | ',' | '(')) {
                    continue;
                }
                let end = squashed[from..].find(')').map_or(squashed.len(), |e| from + e);
                out.push(squashed[from..end].to_string());
            }
            out
        }
        // 그중 IOReport(대소문자 무시 — `target` 은 소문자)를 묶는 것만.
        fn naming(args: &[String], target: &str) -> Vec<String> {
            args.iter().filter(|a| a.to_ascii_lowercase().contains(target)).cloned().collect()
        }
        // 빌드 스크립트: 링크 지시(`rustc-link-lib`·`rustc-link-arg`)와 IOReport 가 **함께** 있으면 위반(어느 줄에 있든 — 변수에 담아 쓰는 꼴도 잡는다).
        // 주석(`//`)은 걷는다: 설명문이 두 낱말을 같이 적어도 지시가 아니다(`build.rs` 의 링크 지시 줄에는 문자열 속 `//` 가 없다).
        fn build_script_hits(src: &str, target: &str) -> Vec<&'static str> {
            let code = src.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n").to_ascii_lowercase();
            let mut hits = Vec::new();
            if code.contains(target) {
                for directive in ["rustc-link-lib", "rustc-link-arg"] {
                    if code.contains(directive) {
                        hits.push(directive);
                    }
                }
            }
            hits
        }

        let io = ["IO", "Report"].concat();
        let target = io.to_ascii_lowercase();

        // ── 계측 유효성: 합성 입력으로 스캐너가 실제로 가르는지(양성 6 · 음성 3 · build.rs 양성 4 · 음성 3) ──
        let bad_attrs = [
            format!("#[link(name = \"{io}\", kind = \"dylib\")]\nextern \"C\" {{}}\n"),
            format!("#[link(\n    kind = \"dylib\",\n    name = \"{io}\"\n)]\nextern \"C\" {{}}\n"), // 인자 순서·줄바꿈
            format!("#[link(name = \"{target}\")]\nextern \"C\" {{}}\n"),                            // 대소문자
            format!("#[link(name = \"{io}\", kind = \"framework\")]\nextern \"C\" {{}}\n"),
            format!("#[cfg_attr(target_os = \"macos\", link(name = \"{io}\", kind = \"dylib\"))]\nextern \"C\" {{}}\n"), // cfg_attr
            format!("#[cfg_attr(all(target_os = \"macos\", target_arch = \"aarch64\"), link(name = \"{io}\"))]\nextern \"C\" {{}}\n"),
        ];
        for s in &bad_attrs {
            assert!(!naming(&link_attr_args(s), &target).is_empty(), "스캐너가 IOReport 강링크 변형을 못 잡는다(핀 무력화): {s}");
        }
        let good_attrs = [
            "#[link(name = \"CoreFoundation\", kind = \"framework\")]\nextern \"C\" {}\n".to_string(),
            format!("std::os::unix::fs::symlink(\"{io}\", \"x\").ok();\n"),
            format!("// {io}CopyAllChannels 는 dlsym 으로 찾는다\nlet name = c\"{io}CopyAllChannels\";\n"),
        ];
        for s in &good_attrs {
            assert!(naming(&link_attr_args(s), &target).is_empty(), "스캐너가 무해한 입력을 강링크로 오판한다: {s}");
        }
        assert_eq!(link_attr_args(&good_attrs[0]), ["name=\"CoreFoundation\",kind=\"framework\""], "스캐너가 link 속성을 읽지 못한다");
        let bad_build = [
            format!("println!(\"cargo:rustc-link-lib=dylib={io}\");"),
            format!("println!(\"cargo:rustc-link-lib=framework={io}\");"),
            format!("println!(\"cargo:rustc-link-arg=-l{io}\");"),
            format!("let lib = \"{target}\";\nprintln!(\"cargo:rustc-link-lib={{lib}}\");"), // 변수에 담아 쓰는 꼴
        ];
        for s in &bad_build {
            assert!(!build_script_hits(s, &target).is_empty(), "스캐너가 build.rs 의 IOReport 링크 지시를 못 잡는다(핀 무력화): {s}");
        }
        let good_build = [
            "println!(\"cargo:rustc-link-lib=dylib=z\");".to_string(),
            format!("// cargo:rustc-link-lib 는 {io} 에 쓰지 않는다\nprintln!(\"cargo:rerun-if-changed=build.rs\");"),
            format!("println!(\"cargo:rustc-env=PROBE={io}\");"),
        ];
        for s in &good_build {
            assert!(build_script_hits(s, &target).is_empty(), "스캐너가 무해한 build.rs 를 강링크로 오판한다: {s}");
        }

        // ── 실제 소스: `src/bin/cysd/` 의 `.rs` 전부 + 저장소 `build.rs`(있다면) ──
        fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    rs_files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        // 돌연변이 검증용 루트 — `CYS_E2_PIN_ROOT` 가 있으면 그 디렉터리(`src/bin/cysd/` 와 `build.rs` 의 변이 사본이 든 곳)를 훑는다(레인 대조 게이트의 `LANE_GATE_ROOT` 와 같은
        // 관례: 변이를 넣어도 이 핀이 붉어지는지 재는 데 쓴다). CI 에서는 미설정 = 이 크레이트 루트다. 빈 디렉터리를 가리켜도 아래 계측 유효성 단언이 막는다(핀을 끌 수 없다).
        let root_buf = std::env::var_os("CYS_E2_PIN_ROOT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        let root = root_buf.as_path();
        let mut files = Vec::new();
        rs_files(&root.join("src").join("bin").join("cysd"), &mut files);
        files.sort();
        assert!(
            files.len() >= 10 && files.iter().any(|p| p.ends_with("hwmon.rs")),
            "cysd 소스 스캔 실패(files={}) — 측정 불능은 통과가 아니다",
            files.len()
        );
        let (mut seen, mut hwmon_has_corefoundation) = (0, false);
        for f in &files {
            let src = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{} 를 읽지 못했다: {e}", f.display()));
            let args = link_attr_args(&src);
            seen += args.len();
            if f.ends_with("hwmon.rs") {
                hwmon_has_corefoundation = args.iter().any(|a| a.contains("CoreFoundation"));
            }
            let bad = naming(&args, &target);
            assert!(bad.is_empty(), "{} 의 link 속성이 IOReport 를 묶는다(강링크 재발): {bad:?}", f.display());
        }
        // 계측 유효성 — CoreFoundation 의 link 속성은 hwmon.rs 에 남아 있어야 한다(스캐너가 실제 소스의 속성을 읽고 있다는 증거).
        assert!(seen >= 1 && hwmon_has_corefoundation, "link 속성 스캐너가 실제 소스에서 아무것도 읽지 못했다(seen={seen})");
        let build_rs = root.join("build.rs");
        if build_rs.exists() {
            let src = std::fs::read_to_string(&build_rs).unwrap_or_else(|e| panic!("build.rs 를 읽지 못했다: {e}"));
            assert!(src.contains("fn main"), "build.rs 판독이 이상하다(측정 불능)");
            let hits = build_script_hits(&src, &target);
            assert!(hits.is_empty(), "build.rs 가 링크 지시({hits:?})와 IOReport 를 함께 담는다 — 강링크 재발");
        }
    }
    use super::*;

    #[test]
    fn surface_refs() {
        assert_eq!(parse_surface_ref("surface:31"), Some(31));
        assert_eq!(parse_surface_ref("31"), Some(31));
        assert_eq!(parse_surface_ref("x"), None);
    }

    /// ★busy 백오프 정책 핀(decorrelated jitter): 어떤 입력에도 결과는
    /// [RETRY_INTERVAL, BACKOFF_CAP] 안이어야 한다 — 0 은 busy spin, 과대는 5s 데드라인 내
    /// 재시도 횟수 고갈. 순수 함수라 비-Windows 에서 정책 전체를 박제한다.
    #[test]
    fn next_busy_delay_stays_within_policy_bounds() {
        use std::time::Duration;
        // 결정 경계: rand01=0 → 하한, rand01=1 → min(prev*3, cap).
        assert_eq!(
            next_busy_delay(PIPE_BUSY_RETRY_INTERVAL, 0.0),
            PIPE_BUSY_RETRY_INTERVAL,
            "rand=0 은 하한(즉시 리듬) — 하한이 무너지면 busy spin"
        );
        assert_eq!(
            next_busy_delay(PIPE_BUSY_RETRY_INTERVAL, 1.0),
            PIPE_BUSY_RETRY_INTERVAL * 3,
            "rand=1 은 prev*3 (decorrelated jitter 상단)"
        );
        assert_eq!(
            next_busy_delay(PIPE_BUSY_BACKOFF_CAP, 1.0),
            PIPE_BUSY_BACKOFF_CAP,
            "prev*3 이 cap 을 넘으면 cap 클램프 — 상한 없는 증가는 재시도 고갈"
        );
        // prev=0(오염)·rand 오염(NaN·음수·>1)도 전부 구간 안 — fail-closed 클램프.
        for prev in [Duration::ZERO, Duration::from_secs(3600)] {
            for r in [f64::NAN, f64::INFINITY, -1.0, 0.5, 2.0] {
                let d = next_busy_delay(prev, r);
                assert!(
                    (PIPE_BUSY_RETRY_INTERVAL..=PIPE_BUSY_BACKOFF_CAP).contains(&d),
                    "구간 이탈: prev={prev:?} rand={r} → {d:?}"
                );
            }
        }
        // 최악 대기(wait slice + cap)로도 데드라인 안에 재시도가 여러 번 돈다(무재시도 회귀 방지).
        assert!(
            (PIPE_BUSY_WAIT_SLICE + PIPE_BUSY_BACKOFF_CAP) * 4 < PIPE_BUSY_RETRY_DEADLINE,
            "슬라이스+캡이 데드라인을 잠식하면 사실상 1회 open 으로 회귀한다"
        );
        // jitter 난수원은 항상 [0,1) — next_busy_delay 클램프와 이중 방어지만 계약은 박제.
        for _ in 0..64 {
            let r = rand01_cheap();
            assert!((0.0..1.0).contains(&r), "rand01_cheap 구간 이탈: {r}");
        }
    }

    /// ★SEAL-1 회귀 핀(2026-08-01 실사고): 번들 python 이 번들 안에 `.pyc` 를 쓰면 코드서명
    /// 봉인이 깨져 다음 실행이 Gatekeeper 에 차단된다. 두 층(직스폰 팩토리·상속 env)이
    /// **같은 상수**로 잠겨 있어야 한다 — 한쪽만 남으면 셸 경유 경로가 다시 새어 사고가 재발한다.
    #[test]
    fn python_spawns_never_write_bytecode_into_the_bundle() {
        // 값 규약: CPython 은 "비어 있지 않으면 참"이라 빈 값은 곧 봉인 파손 복귀다.
        assert_eq!(ENV_PY_NO_BYTECODE, "PYTHONDONTWRITEBYTECODE");
        assert!(!PY_NO_BYTECODE_ON.is_empty(), "빈 값은 CPython 이 '끔'으로 읽는다");

        // 층1 — 직스폰 팩토리(cysd phoenix·office-bridge·cys 헬퍼·GUI 직스폰).
        let cmd = python_command("python3");
        let got = cmd
            .get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new(ENV_PY_NO_BYTECODE))
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned());
        assert_eq!(
            got.as_deref(),
            Some(PY_NO_BYTECODE_ON),
            "python_command 는 반드시 바이트코드 쓰기를 끈 채로 나와야 한다"
        );

        // 층2 — 상속 env(pane·스케줄 잡·훅: 셸을 거쳐 python 이 도는 경로).
        // PATH 가 무변경이어도(=주입 쌍 없음) 이 쌍은 **항상** 나가야 한다.
        let exe_dir = Path::new("/nonexistent-exe-dir-for-pin");
        for pairs in [
            spawn_env_pairs(exe_dir, "/usr/bin:/bin", Some("/Users/user"), None),
            spawn_env_pairs(exe_dir, "", None, Some("C:\\Users\\x")),
        ] {
            assert_eq!(
                pairs
                    .iter()
                    .find(|(k, _)| k == ENV_PY_NO_BYTECODE)
                    .map(|(_, v)| v.as_str()),
                Some(PY_NO_BYTECODE_ON),
                "셸 경유 python 은 상속으로만 막을 수 있다 — 쌍이 빠지면 pane/훅이 번들을 오염시킨다"
            );
        }
    }

    /// ★SEAL-1 전수 열거 핀(T14 · 2026-08-26 오너 참고 지시 "PYTHONDONTWRITEBYTECODE 전 지점 강제"):
    /// **python 을 직접 스폰하는 소스 지점의 전수 목록**을 파일별 개수로 박제한다.
    ///
    /// 기존 핀들은 전부 **지점별**이다(팩토리 핀·pane 상속 핀·스케줄 SOT 핀·훅 셸 층 H-PYSEAL-1) —
    /// "새 스폰 지점이 생겼는데 아무 층에도 편입되지 않았다"를 잡는 핀이 없었다. 이 검체가 그
    /// 구멍을 닫는다: 새 python 직스폰이 추가되면 여기 개수가 어긋나 **적색**이 되고, 실패 메시지가
    /// 봉인 편입 방법을 지시한다. 열거 갱신은 "봉인을 확인했다"는 선언이다 — 개수만 올리고
    /// 봉인을 빼먹는 것은 이 검체의 목적 파괴다(리뷰에서 잡을 것).
    ///
    /// 탐지 규약(한계 포함 · 정직 고지):
    ///   · 같은 줄에 `…Command::new(<인자>)` 가 닫히고, 인자에 "py" 또는 줄에 "python" 이 있으면 지점.
    ///   · 주석 줄(`//`)은 제외. 여러 줄로 쪼갠 스폰·"py" 가 없는 변수명(`interp` 등)은 못 잡는다 —
    ///     그 잔여는 층3(`seal_python_bytecode_in_process` — 세 바이너리 main 선두)이 프로세스 env
    ///     바닥으로 받친다(src/·src-tauri/src/ 에 `env_clear` 0 실측 · 2026-08-26).
    ///   · 셸 층은 별도 핀이 감시한다: 훅 프리루드 = H-PYSEAL-1(run_bootstrap_health.py) ·
    ///     cys-dept 헤드 export = 아래 shell-layer 단언.
    #[test]
    fn bundled_python_spawn_sites_are_enumerated_and_sealed() {
        // 자기참조 회피: 이 파일 자신을 스캔하므로 니들은 반드시 조각 결합으로 만든다.
        let needle = concat!("Command", "::", "new(");
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));

        fn rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if p.file_name().is_some_and(|n| n == "vendor" || n == "target") {
                        continue;
                    }
                    rs_files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        rs_files(&root.join("src"), &mut files);
        rs_files(&root.join("src-tauri").join("src"), &mut files);
        assert!(files.len() > 10, "소스 트리 스캔 실패(files={}) — 측정 불능은 통과가 아니다", files.len());

        // ── 전수 열거(2026-08-26 실측): 파일 → (python 직스폰 지점 수, 봉인 기전) ──
        //   src/bin/cys.rs                 1곳 — 테스트(tar escape 재현·호스트 python) · 층3 바닥
        //   src/bin/cysd/boot_supervisor.rs 1곳 — run_ensure_team · `.env(ENV_PY_NO_BYTECODE)` 직봉인
        //   src/bin/cysd/main.rs           2곳 — office-bridge(tokio 직봉인) + 테스트(self-test 게이트)
        //   src-tauri/src/main.rs          3곳 — orchestra/resource-gate/boot · inject_runtime_path
        //   src-tauri/src/stale_role_tests.rs 1곳 — 테스트(0.15.3 ROTATE-STALE-ROLE 리그 ii) · apply_orchestra_boot_env
        //                                  안의 inject_runtime_path 로 봉인
        //   src/bin/cys/row25_carrier_tests.rs 1 site — test fixture (host `python3 -I -B`, env_clear); sealed
        //                                  by `-B`. Hidden by a `Command as Process` alias until INT red pins.
        // (python_command 팩토리 경유 호출부는 구조상 봉인이라 여기 셈에 안 들어간다. 0.15.3: org destroy 는
        //  gui_lifecycle_command("python3") 조립 지점 경유 — 그 안에서 inject_runtime_path 로 봉인되므로 같은 이유로 빠진다.)
        let expected: &[(&str, usize)] = &[
            ("src/bin/cys.rs", 1),
            ("src/bin/cys/row25_carrier_tests.rs", 1), // test fixture spawn, sealed by `python3 -B`
            ("src/bin/cysd/boot_supervisor.rs", 1),
            ("src/bin/cysd/main.rs", 2),
            ("src/bin/cysd/native_publication_transition_tests.rs", 1), // sealed isolated fixture supervisor
            ("src-tauri/src/main.rs", 3),
            ("src-tauri/src/stale_role_tests.rs", 1), // test rig spawn, sealed by apply_orchestra_boot_env
            ("src/pack_update4_tests.rs", 1), // UPDATE4 fixture spawn, sealed by `python3 -I -B`
        ];

        let mut found: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for f in &files {
            let Ok(src) = std::fs::read_to_string(f) else { continue };
            let rel = f
                .strip_prefix(root)
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/");
            for line in src.lines() {
                let t = line.trim_start();
                if t.starts_with("//") {
                    continue;
                }
                let Some(pos) = t.find(needle) else { continue };
                let rest = &t[pos + needle.len()..];
                let Some(close) = rest.find(')') else { continue };
                let arg = &rest[..close].to_ascii_lowercase();
                if arg.contains("py") || t.to_ascii_lowercase().contains("python") {
                    *found.entry(rel.clone()).or_insert(0) += 1;
                }
            }
        }

        let want: std::collections::BTreeMap<String, usize> =
            expected.iter().map(|(f, n)| (f.to_string(), *n)).collect();
        assert_eq!(
            found, want,
            "python 직스폰 지점 전수 열거 불일치 — 새 지점이면: ① std 는 `python_command` 팩토리, \
             tokio/기타 빌더는 `.env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON)`, GUI 는 \
             `inject_runtime_path` 로 **먼저 봉인**하고 ② 이 열거에 등재하라(등재=봉인 확인 선언). \
             지점 소멸이면 열거에서 내려라. 봉인 없는 등재는 .pyc 번들 오염(코드서명 파손) 재발이다"
        );

        // 열거된 프로덕션 파일은 봉인 기전 문자열을 실제로 갖고 있어야 한다(개수 위장 차단).
        for (rel, marker) in [
            ("src/bin/cysd/boot_supervisor.rs", "ENV_PY_NO_BYTECODE"),
            ("src/bin/cysd/main.rs", "ENV_PY_NO_BYTECODE"),
            ("src/bin/cysd/native_publication_transition_tests.rs", "PYTHONDONTWRITEBYTECODE"),
            ("src/bin/cys/row25_carrier_tests.rs", "\"-B\""),
            ("src/pack_update4_tests.rs", "\"-B\""),
            ("src-tauri/src/main.rs", "inject_runtime_path"),
        ] {
            let src = std::fs::read_to_string(root.join(rel)).unwrap();
            assert!(
                src.contains(marker),
                "{rel} 에 봉인 기전({marker}) 부재 — 열거만 남고 봉인이 사라졌다"
            );
        }

        // 셸 층(cys-dept): 헤드 단일 지점 export 가 전 자식(cysd·python heredoc·빈 셸)을 덮는다 —
        // 훅 프리루드(H-PYSEAL-1)와 짝을 이루는 나머지 절반. 값 "1" 까지 고정(빈 값=끔 · CPython 규약).
        let dept = std::fs::read_to_string(root.join("cysjavis-pack/bin/cys-dept")).unwrap();
        assert!(
            dept.contains("export PYTHONDONTWRITEBYTECODE=1"),
            "cys-dept 헤드 SEAL-1 export 소실 — 부서 spawn 자식 전체가 번들 python 오염 경로로 복귀"
        );
    }

    /// ★W-B2 회귀 핀(감사 blocker #4 · cp949 즉사): `spawn_env_pairs` 는 PYTHONUTF8=1 을
    /// **항상** 실어야 한다 — PATH 무변경·HOME 유무와 무관한 무조건 쌍이다(③ SEAL-1 과 동형).
    /// 이 쌍이 빠지면 한국어 Windows(cp949)에서 스케줄 발화·GUI 직스폰 python(부트 체인
    /// `javis_orchestra.py check`)이 '✓' 한 글자에 UnicodeEncodeError 로 즉사한다(pane 은
    /// state.rs literal 이 이중으로 막지만 나머지 두 경로는 이 규약이 유일한 방어다).
    #[test]
    fn spawn_env_pairs_always_carry_python_utf8() {
        // 값 규약 핀: PYTHONUTF8 은 "1"/"0" 만 유효 — 그 외 비어 있지 않은 값은
        // "Fatal Python error: preconfig_init_utf8_mode" 로 파이썬 기동 자체가 죽고(실측),
        // 빈 문자열은 미설정 취급(끔)이다. 값이 "1" 에서 벗어나는 순간 봉인 해제 또는 전멸이다.
        assert_eq!(ENV_PY_UTF8, "PYTHONUTF8");
        // state.rs pane 스폰 literal("PYTHONUTF8","1" · RC-6)과의 값 파리티 — 중복 주입이
        // 무해하다는 근거가 "양쪽 값 동일"이므로, 이 값이 갈라지면 그 근거가 무너진다.
        // (state.rs 는 bin 크레이트라 lib 테스트가 심볼로 참조할 수 없어 literal 로 핀한다.)
        assert_eq!(PY_UTF8_ON, "1");

        let exe_dir = Path::new("/nonexistent-exe-dir-for-pin");
        for pairs in [
            // PATH 무변경에 가깝고 HOME 이 이미 있는 unix 꼴 — 그래도 쌍은 나가야 한다.
            spawn_env_pairs(exe_dir, "/usr/bin:/bin", Some("/Users/user"), None),
            // HOME 부재 Windows 꼴(backfill 발동) — 조건 조합과 무관하게 쌍은 나가야 한다.
            spawn_env_pairs(exe_dir, "", None, Some("C:\\Users\\x")),
        ] {
            assert_eq!(
                pairs
                    .iter()
                    .find(|(k, _)| k == ENV_PY_UTF8)
                    .map(|(_, v)| v.as_str()),
                Some(PY_UTF8_ON),
                "PYTHONUTF8=1 무조건 쌍이 빠졌다 — cp949 Windows 에서 부트 체인 python 이 즉사한다"
            );
        }
    }

    /// U-20 픽스처: `<install>\runtime\git\{bin,usr\bin}\bash.exe` 를 **둘 다** 깐 가짜 설치본.
    /// 둘 다 까는 것이 핵심이다 — B-12 의 위험은 "bash 가 없다"가 아니라 **엉뚱한 bash 가 먼저
    /// 잡힌다**이므로, 하나만 깔면 오선택을 재현할 수 없다.
    fn u20_fixture(tag: &str) -> std::path::PathBuf {
        // tag 는 호출 테스트마다 고유하고 pid 로 동시 실행을 가른다(병렬 테스트 간섭 방지).
        let base = std::env::temp_dir().join(format!("cys-u20-{}-{}", tag, std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        for rel in [
            ["runtime", "git", "bin"].join(std::path::MAIN_SEPARATOR_STR),
            ["runtime", "git", "usr", "bin"].join(std::path::MAIN_SEPARATOR_STR),
        ] {
            let d = base.join(rel);
            std::fs::create_dir_all(&d).expect("픽스처 디렉터리 생성 실패");
            std::fs::write(d.join("bash.exe"), b"fixture").expect("픽스처 bash 생성 실패");
        }
        base
    }

    /// ★U-20 회귀 핀 ⓐ — 동봉 bash 해소는 **런처**(`git\bin\bash.exe`)를 고른다.
    ///
    /// 왜 이 핀이 필요한가(B-12): 데몬 셸 탐지의 후보 순서(`schedule.rs
    /// windows_bash_candidates` = `runtime_bin_dirs` + `git\bin` 덧댐)는 `runtime_bin_dirs` 의
    /// Windows 순서(python → git\cmd → **git\usr\bin** → node) 때문에 MSYS 실 바이너리인
    /// `usr\bin\bash.exe` 를 **먼저** 집는다. Claude Code 훅이 요구하는 것은 런처 쪽이고
    /// (`.github/workflows/windows-build.yml` 이 그 파일의 실재를 FATAL 로 단언한다), 그 순서를
    /// 그대로 재사용했다면 이 키는 조용히 틀린 값을 실었을 것이다. 그래서 **이 키만 단일 고정**
    /// 하고, 그 선택을 여기서 박제한다.
    #[test]
    fn claude_code_git_bash_path_picks_git_bin_launcher() {
        let base = u20_fixture("launcher");
        let got = bundled_git_bash_path_for(&base, "windows").expect("동봉 bash 를 못 찾았다");
        assert_eq!(
            got,
            base.join("runtime").join("git").join("bin").join("bash.exe"),
            "런처 bash(git\\bin)가 아닌 경로가 선택됐다"
        );
        let s = got.to_string_lossy().into_owned();
        let usr = format!("{sep}usr{sep}", sep = std::path::MAIN_SEPARATOR);
        assert!(
            !s.contains(&usr),
            "MSYS 실 바이너리(git\\usr\\bin)가 선택됐다 — 훅 실행기가 요구하는 런처가 아니다: {s}"
        );

        // 런처가 없으면 **폴백하지 않는다**: usr\bin 이 남아 있어도 None.
        // (틀린 bash 를 통보하는 것보다 미통보가 낫다 — 미통보는 종전과 같은 상태다.)
        std::fs::remove_file(base.join("runtime").join("git").join("bin").join("bash.exe"))
            .expect("픽스처 정리 실패");
        assert_eq!(
            bundled_git_bash_path_for(&base, "windows"),
            None,
            "런처 부재인데 usr\\bin 으로 폴백했다 — 단일 고정 위반"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    /// ★U-20 회귀 핀 ⓑ — 이 키는 **Windows 밖으로 새지 않는다**.
    ///
    /// mac/linux 에 실리면 존재하지도 않는 `…\bash.exe` 를 벤더에게 통보하는 꼴이 된다.
    /// 순수 코어는 OS 문자열로 전수 확인하고, 배선(`spawn_env_pairs`)은 **현재 호스트**에서
    /// 확인한다 — mac CI 에서 이 단언이 곧 '미주입 단언'이다.
    #[test]
    fn claude_code_git_bash_path_never_leaves_windows() {
        let base = u20_fixture("os-gate");
        for os in ["macos", "linux", "freebsd", "ios", "android", ""] {
            assert_eq!(
                bundled_git_bash_path_for(&base, os),
                None,
                "OS {os:?} 에 Windows 전용 bash 경로가 해소됐다"
            );
        }
        assert!(
            bundled_git_bash_path_for(&base, "windows").is_some(),
            "OS 게이트가 windows 까지 막았다 — 기능 자체가 사문이 된다"
        );

        // 배선 축: 실제 스폰 규약이 호스트 OS 규칙을 따르는가.
        let pairs = spawn_env_pairs(&base, "/usr/bin:/bin", Some("/Users/user"), None);
        let got = pairs
            .iter()
            .find(|(k, _)| k == ENV_CLAUDE_CODE_GIT_BASH_PATH);
        if cfg!(windows) {
            // 사용자 기설정·마스터 스위치가 눌린 실행에서는 **미주입이 계약**이므로 그 둘을
            // 배제한 때만 주입을 단언한다(테스트가 계약을 뒤집지 않게).
            if std::env::var_os(ENV_CLAUDE_CODE_GIT_BASH_PATH).is_none()
                && !boot_gates_master_off_from(std::env::var(ENV_BOOT_GATES).ok().as_deref())
            {
                assert!(
                    got.is_some(),
                    "Windows 인데 동봉 bash 가 실재하는 설치본에 키가 실리지 않았다 — 훅 전멸 재발"
                );
            }
        } else {
            assert_eq!(
                got, None,
                "mac/linux 스폰 env 에 Windows 전용 키가 실렸다 — 없는 경로를 벤더에 통보한다"
            );
        }
        std::fs::remove_dir_all(&base).ok();
    }

    /// ★U-20 회귀 핀 ⓒ — 불가침 계약 넷(순수 코어 · env 무접촉이라 병렬 테스트에 안전).
    ///
    /// ①사용자 값 불가침 ②이미 쌓인 쌍 불가침 ③미해소 시 무주입(fail-open)
    /// ④마스터 롤백 스위치(`CYS_BOOT_GATES=0`)로 **즉시 종전 복귀**.
    /// ④가 이 축 전용 노브가 아니라 마스터인 이유: 축마다 노브를 두고 나중에 합치는 순서는
    /// BLOCK-3 에서 이미 실패했다 — 사고 순간에 사람은 노브 조합을 만들지 못한다.
    #[test]
    fn claude_code_git_bash_path_user_value_and_master_switch() {
        let p = std::path::Path::new(r"C:\app\runtime\git\bin\bash.exe");
        let want = r"C:\app\runtime\git\bin\bash.exe";

        // 기본 경로: 해소됐고 사용자 값 없고 마스터 안 눌림 → 얹는다.
        let mut base = Vec::new();
        inject_claude_code_git_bash_path_for(&mut base, Some(p), false, false);
        assert_eq!(
            base.iter()
                .find(|(k, _)| k == ENV_CLAUDE_CODE_GIT_BASH_PATH)
                .map(|(_, v)| v.as_str()),
            Some(want),
            "정상 조건에서 키가 실리지 않았다"
        );

        // ① 사용자 프로세스 env 에 값이 있으면 무접촉(사용자 소유물 — 우리 값이 더 좋아도 덮지 않는다).
        let mut user = Vec::new();
        inject_claude_code_git_bash_path_for(&mut user, Some(p), true, false);
        assert!(user.is_empty(), "사용자 기설정을 덮었다: {user:?}");

        // ② 이미 쌓인 쌍이 있으면 값 보존(later-wins 뒤집기·중복 금지).
        let mut dup = vec![(
            ENV_CLAUDE_CODE_GIT_BASH_PATH.to_string(),
            r"D:\mine\bash.exe".to_string(),
        )];
        inject_claude_code_git_bash_path_for(&mut dup, Some(p), false, false);
        assert_eq!(dup.len(), 1, "같은 키를 중복으로 얹었다: {dup:?}");
        assert_eq!(dup[0].1, r"D:\mine\bash.exe", "먼저 실린 값을 덮었다");

        // ③ 미해소(동봉 bash 부재) → 무주입. 이 축의 최악값은 '종전과 동일'이다.
        let mut none = Vec::new();
        inject_claude_code_git_bash_path_for(&mut none, None, false, false);
        assert!(none.is_empty(), "해소 실패인데 키를 얹었다: {none:?}");

        // ④ 마스터 롤백 스위치 — 눌리면 조건이 전부 충족돼도 얹지 않는다(즉시 종전 복귀).
        let mut off = Vec::new();
        inject_claude_code_git_bash_path_for(&mut off, Some(p), false, true);
        assert!(off.is_empty(), "CYS_BOOT_GATES=0 인데 주입이 살아 있다: {off:?}");
        // 스위치 이름이 갈리면 사고 순간에 손잡이를 못 찾는다 — 마스터 1지점을 못박는다.
        assert!(
            boot_gates_master_off_from(Some("0")),
            "마스터 스위치 판독 규약이 바뀌었다"
        );
        assert_eq!(ENV_BOOT_GATES, "CYS_BOOT_GATES");
    }

    /// P4-2 픽스처: runtime 4좌표를 전부 깐 가짜 Windows 설치본(u20_fixture 의 확장판).
    fn p42_fixture(tag: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("cys-p42-{}-{}", tag, std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        for coord in BUNDLED_WINDOWS_RUNTIME_REL {
            let mut p = base.clone();
            for seg in coord {
                p.push(seg);
            }
            std::fs::create_dir_all(p.parent().expect("좌표는 항상 부모가 있다"))
                .expect("픽스처 디렉터리 생성 실패");
            std::fs::write(&p, b"fixture").expect("픽스처 파일 생성 실패");
        }
        base
    }

    /// ★P4-2 회귀 핀 ⓐ — 3값 반환 계약: 판정 불가(None) / 무결(Some 빈) / 결손(Some 목록).
    ///
    /// 특히 "비설치 레이아웃 = None" 가드가 핵심이다 — 이 가드가 사라지면 Windows 개발 빌드
    /// (cargo run · target\debug)의 **매 기동이 "재설치 필요" 오보**가 된다(macOS
    /// bundle_integrity_guidance 의 '번들 미탐지 = 무음'과 대칭 계약).
    #[test]
    fn windows_runtime_missing_three_value_contract() {
        let base = p42_fixture("contract");
        // 무결: 판정했고 결손 0.
        assert_eq!(
            windows_runtime_missing_for(&base, "windows"),
            Some(vec![]),
            "4좌표 전부 실재인데 무결 판정이 아니다"
        );
        // 결손: python3.exe 만 지우면 정확히 그 라벨 하나(Windows 표기 고정 — 비 Windows CI 결정론).
        std::fs::remove_file(base.join("runtime").join("python").join("python3.exe"))
            .expect("픽스처 수정 실패");
        assert_eq!(
            windows_runtime_missing_for(&base, "windows"),
            Some(vec![r"runtime\python\python3.exe".to_string()]),
            "결손 좌표가 정확히 그 라벨로 열거되지 않았다"
        );
        // OS 게이트: 비 Windows 는 결손이 있어도 판정하지 않는다(None — U-20 ⓑ와 동일 규약).
        for os in ["macos", "linux", ""] {
            assert_eq!(
                windows_runtime_missing_for(&base, os),
                None,
                "OS {os:?} 에서 Windows 전용 판정이 새어 나왔다"
            );
        }
        // 비설치 레이아웃 가드: runtime 디렉터리 자체가 없으면 판정 불가(None) — 결손 아님.
        let bare = std::env::temp_dir().join(format!("cys-p42-bare-{}", std::process::id()));
        std::fs::remove_dir_all(&bare).ok();
        std::fs::create_dir_all(&bare).expect("bare 픽스처 생성 실패");
        assert_eq!(
            windows_runtime_missing_for(&bare, "windows"),
            None,
            "runtime 디렉터리 부재(개발 빌드·포터블)를 결손으로 오판했다 — 매 기동 오보"
        );
        std::fs::remove_dir_all(&base).ok();
        std::fs::remove_dir_all(&bare).ok();
    }

    /// ★P4-2 회귀 핀 ⓑ — U-20 좌표 단일 SOT: 결손 통보와 벤더 env 주입이 **같은 파일**을 본다.
    ///
    /// 런처 bash 를 지우면 두 판정이 동시에 뒤집혀야 한다(couplings[callee]: 좌표 상수가
    /// 이원화되면 "훅이 죽었다는 통보"와 "훅 실행기 주입"이 서로 다른 파일을 보게 된다).
    #[test]
    fn windows_runtime_check_agrees_with_u20_injection() {
        let base = p42_fixture("sot");
        assert!(
            bundled_git_bash_path_for(&base, "windows").is_some(),
            "픽스처가 U-20 해소에 실패했다"
        );
        std::fs::remove_file(base.join("runtime").join("git").join("bin").join("bash.exe"))
            .expect("픽스처 수정 실패");
        let missing = windows_runtime_missing_for(&base, "windows").expect("판정 자체가 사라졌다");
        assert!(
            missing.contains(&r"runtime\git\bin\bash.exe".to_string()),
            "U-20 런처 소실이 결손 목록에 없다 — 좌표 SOT 이원화: {missing:?}"
        );
        assert_eq!(
            bundled_git_bash_path_for(&base, "windows"),
            None,
            "결손 통보와 U-20 주입의 판정이 어긋났다(같은 파일을 봐야 한다)"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    /// ★P4-2 회귀 핀 ⓒ — 안내문 계약: 결손 0 = None(무음) · 결손 시 파일명 명시 + 재설치류
    /// 결론(제목 계약 — bundle-damaged 채널 제목이 "재설치 필요"로 고정돼 있으므로 본문이
    /// 그 결론과 어긋나면 오도) + AV 격리 복원을 재설치보다 먼저 안내(유일 처방 아님을 정직하게)
    /// + 복구 어순(예외 등록 → 복원) 단언(SF-A — INSTALL-Windows-KR §①과 정본 일치).
    #[test]
    fn windows_runtime_damage_notice_contract() {
        assert_eq!(
            windows_runtime_damage_notice(&[]),
            None,
            "결손 0 인데 안내문이 나갔다 — 정상 설치본 매 기동 오보"
        );
        let missing = vec![
            r"runtime\git\bin\bash.exe".to_string(),
            r"runtime\node\node.exe".to_string(),
        ];
        let msg = windows_runtime_damage_notice(&missing).expect("결손인데 안내문이 없다");
        for m in &missing {
            assert!(msg.contains(m), "빠진 파일 명시 계약 위반 — {m} 부재:\n{msg}");
        }
        assert!(
            msg.contains("재설치"),
            "재설치류 결론 부재 — 채널 제목('재설치 필요')과 본문이 어긋난다:\n{msg}"
        );
        assert!(
            msg.contains("격리"),
            "AV 격리 복원 안내 부재 — 치유가 재설치가 아니라 격리 복원일 수 있다(P4-2 고지):\n{msg}"
        );
        // ★SF-A 어순 계약: 예외 등록이 먼저, 복원이 그다음 — docs/INSTALL-Windows-KR.md
        // 문제해결 ①과 동일 어순(복원 먼저면 즉시 재격리 루프 = 두 정본 충돌 금지).
        let idx_exclusion = msg.find("예외에 추가").expect("예외 등록 안내 부재");
        let idx_restore = msg.find("복원").expect("복원 안내 부재");
        assert!(
            idx_exclusion < idx_restore,
            "복구 어순 위반 — 예외 등록보다 복원이 먼저다(INSTALL-Windows-KR §①이 경고한 \
             즉시 재격리 루프 유도):\n{msg}"
        );
        assert!(
            msg.contains("기동을 막지 않습니다"),
            "advisory 전용 계약 문언 부재 — 사용자가 '앱이 고장'으로 오독한다:\n{msg}"
        );
        // ★R3-WINTICK-5 파급 고지 계약: bash 결손은 훅만 끄는 것이 아니다. 같은 파일 하나가
        // schedule 의 POSIX 페이로드 잡(`formation-heartbeat`·`ceo-promote-pending-tick`)까지
        // 끊는다(cmd /C 폴백에서 `${VAR:-}`·`for … do` 가 파싱 불가) — 즉 편성 자동 복구와
        // 승격 집행이 함께 죽어 치명위험 ③(주기 자가치유 전멸)의 순증이 이 기계에서 0 이 된다.
        // 그 사실을 사용자에게 알리지 않으면 증상은 '아무 일도 안 일어남' 뿐이다.
        assert!(
            msg.contains("자동 점검") && msg.contains("편성"),
            "주기 자가치유 파급 고지 부재 — bash 결손이 편성 심박·승격 집행 틱까지 끊는다는 \
             사실이 안내에서 빠지면 사용자는 결손 범위를 과소평가한다:\n{msg}"
        );
    }

    /// ★SEAL-1 층3 회귀 핀: 프로세스 env 봉인이 실제로 **상속 가능한 자리**에 심기는가.
    ///
    /// 층1·층2 는 "우리가 아는 프로그램"만 덮는다 — 임의 명령 스폰(cysd 채널 브리지·계정
    /// cmd 어댑터·`cys run -- …`)은 이 층이 유일한 방어다. 이 핀이 검사하는 것은 **자식이
    /// 실제로 상속하는 것과 같은 원천**(현재 프로세스 env)이다: `Command` 는 명시 `.env()` 가
    /// 없으면 부모 env 를 그대로 물려주므로, 여기서 값이 보이면 자식도 본다.
    ///
    /// env 를 실제로 쓰는 유일한 테스트인데도 안전한 이유: 값이 **멱등**(항상 같은 "1")이고,
    /// 다른 테스트가 이 키를 읽거나 쓰지 않으며, 방향이 하나뿐이라(켜기) 경합해도 결과가 같다.
    #[test]
    fn process_env_seal_is_inheritable_by_arbitrary_children() {
        seal_python_bytecode_in_process();
        assert_eq!(
            std::env::var(ENV_PY_NO_BYTECODE).ok().as_deref(),
            Some(PY_NO_BYTECODE_ON),
            "층3 부재 = 임의 명령 스폰(브리지·계정 cmd)이 번들에 .pyc 를 쓴다"
        );
        // e2e: 사고 경로와 **같은 형태**(임의 명령을 셸로 스폰, 명시 `.env()` 없음)로 실제
        // 자식을 띄워 상속을 확증한다. 단언을 프로세스 env 읽기로만 끝내면 "심었다"까지만
        // 증명하고 "자식이 받는다"는 증명하지 못한다 — 이 층의 존재 이유가 후자다.
        #[cfg(unix)]
        {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", "printf %s \"$PYTHONDONTWRITEBYTECODE\""])
                .output()
                .expect("/bin/sh 스폰 실패");
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                PY_NO_BYTECODE_ON,
                "임의 명령 셸 자식이 봉인을 상속하지 못했다 — 브리지·계정 cmd 가 그대로 샌다"
            );
        }
    }

    #[test]
    fn dept_socket_path_os_convention() {
        // RC-4 회귀 핀: OS별 부서 소켓 규약. 기본 socket_path와 대칭(둘 다 windows=named pipe).
        let p = dept_socket_path("dept-3");
        let s = p.to_string_lossy();
        #[cfg(windows)]
        assert_eq!(s, r"\\.\pipe\cys-dept-dept-3", "windows named pipe");
        #[cfg(not(windows))]
        {
            assert!(s.ends_with(".local/state/cys-dept-dept-3/cys.sock"), "unix .sock: {s}");
            assert!(!s.starts_with('/') || s.contains("/.local/state/"), "home 기반: {s}");
        }
    }

    #[test]
    fn is_dept_socket_detects_dept_not_main() {
        // H3: dept_socket_path와 정합 — 부서만 true, 메인은 false(오판=채널 전면 불능이라 접두 정확).
        assert!(is_dept_socket(&dept_socket_path("dept-3")), "부서 소켓은 true");
        assert!(is_dept_socket(Path::new("/x/.local/state/cys-dept-future/cys.sock")));
        assert!(is_dept_socket(Path::new(r"\\.\pipe\cys-dept-3")), "windows 파이프");
        // 메인 데몬 — 오판 금지.
        assert!(!is_dept_socket(Path::new("/x/.local/state/cys/cys.sock")), "메인 unix");
        assert!(!is_dept_socket(Path::new(r"\\.\pipe\cys")), "메인 windows");
        assert!(!is_dept_socket(Path::new("/tmp/cys_chan_test_1_tag/cysd.sock")), "테스트 임시");
    }

    #[test]
    fn runtime_prefixed_path_prepends_exe_dir_and_dedups() {
        // RC-5 회귀 핀(양 OS 공통 로직): exe_dir가 PATH에 없으면 선두에 얹는다.
        let sep = if cfg!(windows) { ';' } else { ':' };
        let exe = Path::new("/opt/cysapp/bin");
        let cur = format!("/usr/bin{sep}/bin");
        let got = runtime_prefixed_path(exe, &cur).expect("exe_dir 미포함이면 Some");
        assert!(got.starts_with("/opt/cysapp/bin"), "exe_dir 선두 주입: {got}");
        #[cfg(windows)]
        {
            assert!(got.ends_with(&cur), "기존 PATH 보존(제거 없음): {got}");
            // 이미 PATH에 있으면(중복) 얹지 않는다 → None(무변경). (windows는 runtime 하위 dir가
            // 실재하면 Some일 수 있으나 이 합성 경로엔 없음.)
            let already = format!("/opt/cysapp/bin{sep}/usr/bin");
            assert_eq!(runtime_prefixed_path(exe, &already), None, "중복이면 무변경");
        }
        #[cfg(not(windows))]
        {
            // 갱신 사유: unix 브랜치가 ~/.local/bin 을 무조건 append 하게 되어(claude 설치기 rc
            // 무수정 실측 대응) 합성 결과가 `…:cur:~/.local/bin` — ends_with(&cur) 단정을 교체.
            let local = home_dir().join(".local").join("bin").to_string_lossy().into_owned();
            assert!(
                got.ends_with(&format!("{cur}{sep}{local}")),
                "기존 PATH 보존 + ~/.local/bin 말미 append: {got}"
            );
            // prefixes 도 ~/.local/bin 도 이미 있으면 → None(무변경).
            let already = format!("/opt/cysapp/bin{sep}/usr/bin{sep}{local}");
            assert_eq!(runtime_prefixed_path(exe, &already), None, "중복이면 무변경");
        }
    }

    #[test]
    fn compose_unix_pane_path_appends_local_bin() {
        // Mac 핫픽스 회귀 핀: claude native 설치기(2.1.207)가 rc 무수정임이 실측 확인 →
        // ~/.local/bin 을 is_dir 게이트 없이 무조건 말미 append(발견 목적·기존 precedence 불강등).
        let home = Path::new("/home/fixture-user");
        let local = home.join(".local").join("bin").to_string_lossy().into_owned();
        let prefixes = vec!["/opt/app/bin".to_string()];
        // ① current_path 에 없으면 맨 뒤에 append — prefixes 는 선두.
        let out = compose_unix_pane_path(&prefixes, home, "/usr/bin:/bin").expect("Some");
        assert_eq!(out, format!("/opt/app/bin:/usr/bin:/bin:{local}"));
        // ② 이미 있으면 중복 append 하지 않는다(부정 케이스).
        let cur2 = format!("{local}:/usr/bin");
        let out2 = compose_unix_pane_path(&prefixes, home, &cur2).expect("Some");
        assert_eq!(out2, format!("/opt/app/bin:{cur2}"));
        // ③ prefixes·~/.local/bin 모두 기존재 → None(무변경 계약).
        let cur3 = format!("/opt/app/bin:/usr/bin:{local}");
        assert_eq!(compose_unix_pane_path(&prefixes, home, &cur3), None);
        // ④ append 가 기존 항목 순서를 바꾸지 않는다(선두 의도 주입 강등 금지 — MAJ#1 대칭).
        let out4 = compose_unix_pane_path(&prefixes, home, "/custom/shim:/usr/bin:/bin").expect("Some");
        assert_eq!(out4, format!("/opt/app/bin:/custom/shim:/usr/bin:/bin:{local}"));
    }

    #[test]
    fn compose_unix_pane_path_puts_prefixes_ahead_of_an_earlier_directory() {
        // ★S1 M2(1)(ADDENDUM 5 · reviewer-codex DEV-M1 "compose-existing-runtime"): 앱의 runtime 폴더가 상속 PATH 의
        //   **뒤쪽에 이미 있으면** 종전 합성은 그 자리에 두었다 — 앞선 폴더의 python3·git·node 가 이겼다. 규칙: 받은 prefix
        //   는 언제나 맨 앞(받은 순서), 뒤쪽 사본은 지운다, 나머지 순서는 그대로, ~/.local/bin 은 없을 때만 끝에.
        let home = Path::new("/home/fixture-user");
        let local = home.join(".local").join("bin").to_string_lossy().into_owned();
        let p = vec!["/rt/python/bin".to_string(), "/rt/node/bin".to_string()];
        let mut bad: Vec<String> = Vec::new();
        let cur = format!("/early/bin:/rt/python/bin:/usr/bin:/rt/node/bin:{local}");
        let want = format!("/rt/python/bin:/rt/node/bin:/early/bin:/usr/bin:{local}");
        let got = compose_unix_pane_path(&p, home, &cur);
        if got.as_deref() != Some(want.as_str()) {
            bad.push(format!("earlier dir first: got {got:?}, want {want:?}"));
        }
        // 이미 맨 앞이고 뒤 사본이 없으면 무변경(None) — 종전 계약 그대로.
        let led = format!("/rt/python/bin:/rt/node/bin:/early/bin:{local}");
        let got2 = compose_unix_pane_path(&p, home, &led);
        if got2.is_some() {
            bad.push(format!("already leading must be None: got {got2:?}"));
        }
        // 맨 앞인데 뒤에 사본이 하나 더 있으면 그 사본만 빠진다.
        let dup = format!("/rt/python/bin:/rt/node/bin:/usr/bin:/rt/python/bin:{local}");
        let want3 = format!("/rt/python/bin:/rt/node/bin:/usr/bin:{local}");
        let got3 = compose_unix_pane_path(&p, home, &dup);
        if got3.as_deref() != Some(want3.as_str()) {
            bad.push(format!("later copy removed: got {got3:?}, want {want3:?}"));
        }
        // 한 prefix 만 뒤에 있고 다른 하나는 없을 때도 둘 다 받은 순서로 맨 앞.
        let half = "/early/bin:/rt/node/bin:/bin";
        let want4 = format!("/rt/python/bin:/rt/node/bin:/early/bin:/bin:{local}");
        let got4 = compose_unix_pane_path(&p, home, half);
        if got4.as_deref() != Some(want4.as_str()) {
            bad.push(format!("one present later, one absent: got {got4:?}, want {want4:?}"));
        }
        // ~/.local/bin 이 prefix 자신이면(cys 가 ~/.local/bin 에서 도는 데몬의 exe_dir) 끝에 한 번 더 붙지 않는다.
        let p5 = vec![local.clone(), "/rt/python/bin".to_string()];
        let want5 = format!("{local}:/rt/python/bin:/usr/bin:/bin");
        let got5 = compose_unix_pane_path(&p5, home, "/usr/bin:/bin");
        if got5.as_deref() != Some(want5.as_str()) {
            bad.push(format!("~/.local/bin as a prefix appended twice: got {got5:?}, want {want5:?}"));
        }
        assert!(bad.is_empty(), "S1 M2(1) violations:\n{}", bad.join("\n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn seat_path_runs_the_bundled_tools_although_an_earlier_directory_holds_them() {
        // ★S1 M2(1) — reviewer-codex 의 입력 그대로: `<earlier>:<exe_dir>:<runtime 폴더들>:/usr/bin:/bin`. 앞선 폴더와 앱의
        //   runtime 에 같은 이름(python3·git·node)의 가짜 실행 파일을 두고, 좌석 PATH 로 **실제 셸**이 고르는 것을 잰다.
        //   exe_dir(cys 자신의 폴더)은 종전 규칙 그대로다 — 이미 있으면 그 자리, 없으면 맨 앞.
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("cys-s1-m2-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let app = base.join("App With Spaces.app");
        let macos = app.join("Contents").join("MacOS");
        let rt = app.join("Contents").join("Resources").join("runtime");
        let early = base.join("earlier");
        let put = |dir: &Path, name: &str, mark: &str| {
            fs::create_dir_all(dir).unwrap();
            let f = dir.join(name);
            fs::write(&f, format!("#!/bin/sh\necho {mark}-{name}\n")).unwrap();
            fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        };
        fs::create_dir_all(&macos).unwrap();
        put(&rt.join("python").join("bin"), "python3", "BUNDLED");
        put(&rt.join("devtools").join("bin"), "git", "BUNDLED");
        put(&rt.join("git").join("bin"), "git", "BUNDLED-BARE");
        put(&rt.join("node").join("bin"), "node", "BUNDLED");
        for t in ["python3", "git", "node"] {
            put(&early, t, "EARLIER");
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let rts: Vec<String> = runtime_bin_dirs(&macos).iter().map(|d| s(d)).collect();
        let cur = format!("{}:{}:{}:/usr/bin:/bin", s(&early), s(&macos), rts.join(":"));
        let mut bad: Vec<String> = Vec::new();
        let path = runtime_prefixed_path(&macos, &cur).unwrap_or_else(|| cur.clone());
        for t in ["python3", "git", "node"] {
            let out = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(format!("command -v {t}; {t}"))
                .env_clear()
                .env("PATH", &path)
                .output()
                .expect("/bin/sh");
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let mut lines = text.lines();
            let resolved = lines.next().unwrap_or("").to_string();
            let said = lines.next().unwrap_or("").to_string();
            if !resolved.starts_with(&s(&rt)) || !said.starts_with("BUNDLED-") {
                bad.push(format!("{t}: resolved {resolved:?} said {said:?} (want under {})", s(&rt)));
            }
        }
        let exe_at = path.split(':').position(|e| e == s(&macos));
        let early_at = path.split(':').position(|e| e == s(&early));
        if !(exe_at.is_some() && early_at.is_some() && early_at < exe_at) {
            bad.push(format!("exe_dir must keep its place behind the earlier dir: {path}"));
        }
        // exe_dir 가 없으면 종전처럼 맨 앞이다.
        let fresh = runtime_prefixed_path(&macos, &format!("{}:/usr/bin:/bin", s(&early))).unwrap_or_default();
        if !fresh.starts_with(&format!("{}:", s(&macos))) {
            bad.push(format!("absent exe_dir must lead as before: {fresh}"));
        }
        let _ = fs::remove_dir_all(&base);
        assert!(bad.is_empty(), "S1 M2(1) violations (PATH={path}):\n{}", bad.join("\n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn runtime_bin_dirs_macos_resolves_bundle_resources_layout() {
        // RC-18(T6b) 회귀 핀: mac 번들 레이아웃(Contents/MacOS·Contents/Resources/runtime)에서
        // python/bin·git/bin·uv·node/bin을 선두 우선순위로 잡는다. 실재 디렉토리만 계상.
        use std::fs;
        let base = std::env::temp_dir().join(format!("cysrt-t6b-{}", std::process::id()));
        let macos = base.join("Contents").join("MacOS");
        let rt = base.join("Contents").join("Resources").join("runtime");
        for d in ["python/bin", "git/bin", "uv", "node/bin"] {
            fs::create_dir_all(rt.join(d)).unwrap();
        }
        fs::create_dir_all(&macos).unwrap();
        let dirs = runtime_bin_dirs(&macos);
        let got: Vec<String> = dirs.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(got.len(), 4, "4개 runtime bin dir: {got:?}");
        assert!(got[0].ends_with("Resources/runtime/python/bin"), "python 선두: {got:?}");
        assert!(got[1].ends_with("Resources/runtime/git/bin"), "git 2순위: {got:?}");
        assert!(got[2].ends_with("Resources/runtime/uv"), "uv 3순위: {got:?}");
        assert!(got[3].ends_with("Resources/runtime/node/bin"), "node 4순위: {got:?}");
        // PATH 선두주입: runtime dir들이 exe_dir 뒤·기존 PATH 앞.
        let p = runtime_prefixed_path(&macos, "/usr/bin:/bin").expect("Some");
        let py_idx = p.find("Resources/runtime/python/bin").unwrap();
        let usrbin_idx = p.find("/usr/bin").unwrap();
        assert!(py_idx < usrbin_idx, "runtime python이 /usr/bin보다 앞(env 레벨): {p}");
        // 부재 dir는 계상 안 함: uv 제거 후 3개.
        fs::remove_dir_all(rt.join("uv")).unwrap();
        assert_eq!(runtime_bin_dirs(&macos).len(), 3, "uv 부재 시 3개");
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn expand_windows_env_cases() {
        // %VAR% 전개(mac 에서 Windows 로직 검증 — 순수 fn 직접 호출).
        let lk = |k: &str| match k {
            "USERPROFILE" => Some(r"C:\Users\x".to_string()),
            "APPDATA" => Some(r"C:\Users\x\AppData\Roaming".to_string()),
            _ => None,
        };
        // 전개.
        assert_eq!(
            expand_windows_env(r"%USERPROFILE%\.local\bin", lk),
            r"C:\Users\x\.local\bin"
        );
        // 미지 변수는 원문 유지.
        assert_eq!(expand_windows_env(r"%NOPE%\bin", lk), r"%NOPE%\bin");
        // 변수 없음: 그대로.
        assert_eq!(expand_windows_env(r"C:\Windows\System32", lk), r"C:\Windows\System32");
        // 연속 변수(경계 인접).
        assert_eq!(
            expand_windows_env(r"%USERPROFILE%%APPDATA%", lk),
            r"C:\Users\xC:\Users\x\AppData\Roaming"
        );
        // 빈 이름(%%)·미종결 %는 원문 보존(안전 폴백).
        assert_eq!(expand_windows_env(r"50%%off", lk), r"50%%off");
        assert_eq!(expand_windows_env(r"tail%USERPROFILE", lk), r"tail%USERPROFILE");
        // 빈 문자열.
        assert_eq!(expand_windows_env("", lk), "");
    }

    #[test]
    fn windows_user_bin_dirs_composition() {
        let home = Path::new(r"C:\Users\x");
        let appdata = PathBuf::from(r"C:\Users\x\AppData\Roaming");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        let with = windows_user_bin_dirs(home, Some(&appdata), None);
        let got: Vec<String> = with.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        // 경로 구분자는 호스트 OS 규약이라 컴포넌트 존재로 검증(mac 에서도 무결).
        // ★(0.14.53 WP8 · R1-3 뒤 R2-FIX B1 으로 정정) 길이가 2→**4** 로 늘었다 — 레거시 npm 로컬
        //   트리가 **무조건** 말미에 둘 붙는다(`.claude\local` 과 그 아래 `node_modules\.bin`).
        //   R1-3 이 둘째 항목을 더했는데 이 단언들은 3/2/7/3 그대로였고, 이어진 측정이 `wp8`
        //   필터였던 탓에 이 검체가 돌지 않아 **빨갛지 않았다**(r1 두 리뷰어 공통 지적).
        //   항목 0..1 의 철자·순서는 종전과 동일하다(이미 도는 기계가 고르는 본 불변).
        assert_eq!(got.len(), 4, "local/bin · appdata/npm · .claude/local{{,/node_modules/.bin}}: {got:?}");
        assert!(got[0].contains(".local") && got[0].ends_with("bin"), "local/bin: {got:?}");
        assert!(got[1].ends_with("npm"), "appdata/npm: {got:?}");
        assert!(got[2].contains(".claude") && got[2].ends_with("local"), ".claude/local 말미: {got:?}");
        // ★(R2-FIX B1) 둘째 레거시 항목 — npm 로컬 설치는 실행 파일을 `<dir>\node_modules\.bin` 에
        //   둔다(공식 제거 명령이 `-Recurse` 인 것이 그 단서다 · DESIGN L6).
        assert!(
            got[3].contains("node_modules") && got[3].ends_with(".bin"),
            ".claude/local/node_modules/.bin 말미: {got:?}"
        );
        // APPDATA 부재 시 .local/bin + 레거시 **둘**(= 3).
        let none = windows_user_bin_dirs(home, None, None);
        assert_eq!(none.len(), 3, "APPDATA 부재: local/bin · 레거시 2종: {none:?}");

        // ★B7(H-NPM-2 일부): %LOCALAPPDATA% 가 있으면 우리 기본 prefix 의 `bin` 과 루트가
        //   **둘 다** 후보로 붙는다(npm 구현에 따라 `prefix\` 직하 또는 `prefix\bin`).
        //   주입(⑥)만 하고 발견(PATH)을 빠뜨리면 `npm i -g` 산출물이 영원히 안 보인다.
        let full = windows_user_bin_dirs(home, Some(&appdata), Some(&localappdata));
        let fg: Vec<String> = full.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        // ★(0.14.53 WP8 · R2-FIX B1 으로 정정) 4→**8**. **항목 0..3 의 상대 순서는 바이트 그대로**
        //   보존했으므로 아래 두 기존 단언(fg[2]·fg[3])이 그대로 유효하다 — 그게 "도는 기계의 선택을
        //   바꾸지 않았다"의 증거다.
        // ★(0.15.3 UNIT-C item 2) 8→**9**: `%LOCALAPPDATA%\agy\bin` (Google's agy installer, RUNNER-3CLI.md G1)
        //   sits after WinGet/Links, before the two legacy entries; items 0..5 keep their order.
        assert_eq!(
            fg.len(),
            9,
            "후보 9종(.local/bin · appdata/npm · cys-npm/bin · cys-npm · localappdata/npm · WinGet/Links · agy/bin · .claude/local · 그 아래 node_modules/.bin): {fg:?}"
        );
        assert!(
            fg[2].contains(NPM_PREFIX_WIN_SUBDIR) && fg[2].ends_with("bin"),
            "cys-npm/bin 누락: {fg:?}"
        );
        assert!(fg[3].ends_with(NPM_PREFIX_WIN_SUBDIR), "cys-npm 루트 누락: {fg:?}");
        // ★(R2-FIX B1) 말미 두 항목은 **레거시 둘**이고 순서는 `.claude\local` → 그 아래
        //   `node_modules\.bin` 이다(선호 순서상 맨 마지막 — native 설치본이 있으면 그쪽이 먼저 잡힌다).
        assert!(fg[7].contains(".claude") && fg[7].ends_with("local"), ".claude/local 위치: {fg:?}");
        assert!(
            fg[8].contains("node_modules") && fg[8].ends_with(".bin"),
            "node_modules/.bin 말미: {fg:?}"
        );
        // 음성 대조 — 빈 %LOCALAPPDATA% 는 좌표가 아니다(빈 경로 후보를 PATH 에 흘리지 않는다).
        let empty = windows_user_bin_dirs(home, Some(&appdata), Some(Path::new("")));
        assert_eq!(empty.len(), 4, "빈 LOCALAPPDATA 가 후보를 만들었다: {empty:?}");
        assert!(
            empty.iter().all(|p| !p.as_os_str().is_empty()),
            "빈 경로 후보가 섞였다: {empty:?}"
        );
    }

    /// ★WP8 L4(FM-B) — `%LOCALAPPDATA%\npm` 은 **pane PATH 목록에 있어야 한다.**
    ///
    /// RED on f0ac3b0c: 그 판에서 이 폴더는 **감지 게이트에만** 있었다(`cys.rs` 구 B8 ②의
    /// `for var in ["APPDATA","LOCALAPPDATA"] { base.join("npm") }`). pane PATH 목록
    /// (이 함수)에는 없었으므로, claude 가 여기 설치된 사용자는 게이트를 통과해 좌석이 뜨고도
    /// 맨 이름 `claude` 가 해소되지 않아 **CLI 가 시작되지 않았다**. 이 단언은 그 판에서 거짓이다.
    #[test]
    fn localappdata_npm_is_on_the_pane_path_too_wp8() {
        let home = Path::new(r"C:\Users\x");
        let appdata = PathBuf::from(r"C:\Users\x\AppData\Roaming");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        let got = windows_user_bin_dirs(home, Some(&appdata), Some(&localappdata));
        // ★철자로 판정한다(components() 금지): 호스트가 mac 이면 `C:\...\AppData\Local` 은 역슬래시를
        //   쪼개지 않아 **한 컴포넌트**다 — `components()` 로는 `Local` 을 영원히 못 본다. 기존
        //   `windows_user_bin_dirs_composition` 이 철자 검증을 쓰는 이유가 그것이다(내 첫 술어가
        //   정확히 이 함정에 빠져 코드가 맞는데도 빨갛게 나왔다 — 그 적색은 검체 결함이었다).
        let shown: Vec<String> =
            got.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        // 마지막 조각은 `join` 으로 붙였으니 `file_name()` 이 OS 무관하게 정확하다 — 앞쪽 역슬래시
        // 구간만 철자로 본다. `ends_with("npm")` 은 `cys-npm` 까지 걸리므로 쓰지 않는다
        // (내가 처음 그렇게 세어 기대값 2 를 적었고 실측은 3 이었다 — 재지 않고 적은 수였다).
        let npm_leaf: Vec<&String> = got
            .iter()
            .zip(shown.iter())
            .filter(|(p, _)| p.file_name().map(|f| f == "npm").unwrap_or(false))
            .map(|(_, sh)| sh)
            .collect();
        assert!(
            npm_leaf.iter().any(|p| p.contains("Local")),
            "%LOCALAPPDATA%\\npm 이 pane PATH 후보에 없다 — 게이트만 아는 폴더다: {shown:?}"
        );
        // 음성 대조 — `%APPDATA%\npm`(Roaming)과 **다른** 항목이어야 한다(둘을 혼동하면 아무것도 안 잰다).
        assert!(
            npm_leaf.iter().any(|p| p.contains("Roaming")),
            "Roaming/npm 이 사라졌다(종전 후보 소실): {shown:?}"
        );
        assert_eq!(npm_leaf.len(), 2, "leaf 가 정확히 npm 인 후보는 Roaming·Local 둘: {shown:?}");
    }

    /// ★WP8 L5 — WinGet 명령 별칭 폴더. `winget install Anthropic.ClaudeCode` 는 Anthropic 공식
    /// 설치 경로 하나다(code.claude.com/docs/en/setup). RED on f0ac3b0c: 두 목록 어디에도 없었다.
    /// ⚠폴더 경로 자체는 Microsoft 1차 문서 미확인(REPORT UNMEASURED-2) — 그래서 이 테스트는
    /// "그 후보가 목록에 있다"만 단언하고 "그 경로가 맞다"는 단언하지 않는다.
    /// ★0.15.3 UNIT-C item 2 — Google's agy installer puts `agy.exe` in `%LOCALAPPDATA%\agy\bin` (RUNNER-3CLI.md G1,
    /// SEAM.md rule 6). Without this candidate the Windows detection said "not installed" for a working agy and the
    /// pane PATH could not resolve a bare `agy`. Only with a non-empty %LOCALAPPDATA%.
    #[test]
    fn agy_vendor_dir_is_a_candidate_unit_c() {
        let home = Path::new(r"C:\Users\x");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        let got = windows_user_bin_dirs(home, None, Some(&localappdata));
        let want = localappdata.join("agy").join("bin");
        assert_eq!(got.iter().filter(|p| **p == want).count(), 1, "agy\\bin 후보 부재/중복: {got:?}");
        let none = windows_user_bin_dirs(home, None, None);
        assert!(!none.iter().any(|p| p.ends_with(Path::new("agy").join("bin"))), "no LOCALAPPDATA = no agy candidate: {none:?}");
    }

    #[test]
    fn winget_links_dir_is_a_candidate_wp8() {
        let home = Path::new(r"C:\Users\x");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        let got = windows_user_bin_dirs(home, None, Some(&localappdata));
        let hit = got.iter().any(|p| {
            let c: Vec<String> =
                p.components().map(|x| x.as_os_str().to_string_lossy().into_owned()).collect();
            c.iter().any(|x| x == "WinGet") && c.last().map(|x| x == "Links").unwrap_or(false)
        });
        assert!(hit, "WinGet\\Links 후보 부재: {got:?}");
    }

    /// ★WP8 L6 — 레거시 로컬 npm 설치 위치(`%USERPROFILE%\.claude\local`). 공식 문서가 그 위치를
    /// "the legacy local npm install created by older versions of Claude Code" 로 명시한다
    /// (code.claude.com/docs/en/troubleshoot-install). RED on f0ac3b0c: 두 목록 어디에도 없었다.
    /// **선호 순서상 마지막**이어야 한다 — native 설치본이 함께 있으면 그쪽이 먼저 잡혀야 한다.
    #[test]
    fn legacy_claude_local_is_last_candidate_wp8() {
        let home = Path::new(r"C:\Users\x");
        let appdata = PathBuf::from(r"C:\Users\x\AppData\Roaming");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        for lad in [None, Some(&localappdata)] {
            let got = windows_user_bin_dirs(home, Some(&appdata), lad.map(|p| p.as_path()));
            // ★(R1-3) 레거시는 **두 자리**다: 트리 자체와 그 아래 npm 로컬 bin 레이아웃
            //   (`node_modules\.bin`). 둘 다 **말미 두 칸**을 차지해야 한다 — 그 둘보다 뒤에 무언가
            //   오면 레거시가 더 선호된다는 뜻이고, 그건 공식 문서의 권장(native 우선)과 어긋난다.
            let shown: Vec<String> =
                got.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let n = shown.len();
            assert!(n >= 2, "후보가 너무 적다: {shown:?}");
            let tail = &shown[n - 2..];
            assert!(
                tail.iter().all(|p| p.contains(".claude")),
                "레거시 두 칸이 말미가 아니다(lad={:?}): {shown:?}", lad.is_some()
            );
            assert!(
                tail[1].contains("node_modules") && tail[1].ends_with(".bin"),
                "npm 로컬 bin 레이아웃이 레거시 트리 **뒤**가 아니다: {shown:?}"
            );
            assert!(
                !tail[0].contains("node_modules"),
                "레거시 트리 자체가 빠졌다(한 자리만 있다): {shown:?}"
            );
            // native 설치본이 레거시보다 **먼저** 와야 한다(문서가 native 를 권장본으로 지목한다).
            let native = got.iter().position(|p| {
                p.file_name().map(|f| f == "bin").unwrap_or(false)
                    && p.components().any(|x| x.as_os_str() == ".local")
            }).expect("native 후보 부재");
            assert_eq!(native, 0, "native(.local/bin)이 선두가 아니다: {got:?}");
        }
    }

    /// ★WP8 — 해소 **순서**와 음성 대조. `find_agent_in_dirs` 는 실행가능 판정을 주입받으므로
    /// Windows 기계 없이 순서를 잴 수 있다(호스트의 `is_executable_file` 은 OS 마다 의미가 다르다).
    #[test]
    fn find_agent_in_dirs_order_and_negative_controls_wp8() {
        let d1 = PathBuf::from(r"C:\one");
        let d2 = PathBuf::from(r"C:\two");
        let dirs = vec![d1.clone(), d2.clone()];

        // ① 이름 순서: 같은 폴더에 .exe 와 .cmd 가 둘 다 있으면 **.cmd 가 먼저**(구 B8 과 동일 순서).
        let both = |p: &Path| p == d1.join("claude.cmd") || p == d1.join("claude.exe");
        assert_eq!(find_agent_in_dirs(&dirs, "claude", &both), Some(d1.join("claude.cmd")));

        // ② 폴더 순서: 뒤 폴더에만 있으면 그것, 앞 폴더가 이기는 경우는 앞 것.
        let only2 = |p: &Path| p == d2.join("claude.exe");
        assert_eq!(find_agent_in_dirs(&dirs, "claude", &only2), Some(d2.join("claude.exe")));
        let in_both = |p: &Path| p == d1.join("claude.exe") || p == d2.join("claude.exe");
        assert_eq!(
            find_agent_in_dirs(&dirs, "claude", &in_both),
            Some(d1.join("claude.exe")),
            "앞 폴더 우선(선호 순서)"
        );

        // ③ **음성 대조 — 아무것도 없으면 None.** 그럴듯한 첫 후보를 돌려주는 분기는 없다.
        let never = |_: &Path| false;
        assert_eq!(find_agent_in_dirs(&dirs, "claude", &never), None, "빈손인데 무언가를 골랐다");

        // ④ **음성 대조 — 빈 stem 은 후보를 만들지 않는다**(폴더 그 자체를 반환하면 재앙이다).
        let always = |_: &Path| true;
        assert_eq!(find_agent_in_dirs(&dirs, "", &always), None, "빈 stem 이 후보를 만들었다");

        // ⑤ 확장자 없는 파일도 **마지막** 후보로 인정된다(npm 구현 차이).
        let bare = |p: &Path| p == d1.join("claude");
        assert_eq!(find_agent_in_dirs(&dirs, "claude", &bare), Some(d1.join("claude")));

        // ⑥ 후보 집합이 정확히 5종·순서 고정(이름 변형 목록의 회귀 핀).
        assert_eq!(
            windows_agent_exe_names("claude"),
            vec!["claude.cmd", "claude.exe", "claude.bat", "claude.ps1", "claude"],
            "이름 변형 순서가 바뀌면 다중 설치 기계가 고르는 파일이 바뀐다"
        );
    }

    /// ★WP8 — **음성 대조: 폴더를 실행 파일로 고르지 않는다.** 실제 파일시스템으로 잰다
    /// (주입 술어가 아니라 호스트의 `is_file` 의미를 쓰는 유일한 자리).
    #[test]
    fn a_directory_named_like_the_binary_is_not_picked_wp8() {
        let td = std::env::temp_dir().join(format!("cys-wp8-negctl-{}", std::process::id()));
        let dir = td.join("bin");
        std::fs::create_dir_all(dir.join("claude.exe")).expect("폴더 생성");
        let dirs = vec![dir.clone()];
        let is_file_only = |p: &Path| p.is_file();
        assert_eq!(
            find_agent_in_dirs(&dirs, "claude", &is_file_only),
            None,
            "claude.exe 라는 **폴더**를 실행 파일로 채택했다"
        );
        // 양성 대조 — 같은 자리에 진짜 파일을 두면 잡힌다(술어가 늘 거짓인 게 아님을 증명).
        std::fs::write(dir.join("claude.cmd"), b"@echo off\n").expect("파일 생성");
        assert_eq!(
            find_agent_in_dirs(&dirs, "claude", &is_file_only),
            Some(dir.join("claude.cmd")),
            "양성 대조 실패 — 술어가 늘 거짓이면 위 음성 대조는 아무것도 재지 않는다"
        );
        let _ = std::fs::remove_dir_all(&td);
    }

    /// ★WP8 INV-1 — **게이트가 받아들이는 폴더는 모두 pane PATH 에 실린다.**
    /// 이 불변식이 "게이트가 설치됨이라 했다" ⇒ "pane 이 실제로 실행할 수 있다" 를 성립시킨다.
    /// 양방향 결함(좌석 미생성 / 좌석만 뜨고 CLI 미시작)이 **둘 다** 이 한 줄에서 닫힌다.
    #[test]
    fn windows_gate_dirs_are_a_subset_of_pane_path_dirs_wp8() {
        let home = Path::new(r"C:\Users\x");
        let appdata = PathBuf::from(r"C:\Users\x\AppData\Roaming");
        let localappdata = PathBuf::from(r"C:\Users\x\AppData\Local");
        // 게이트가 스캔하는 목록 = pane 합성이 싣는 목록 = 이 함수(단일 SOT).
        let gate = windows_user_bin_dirs(home, Some(&appdata), Some(&localappdata));
        let user_bins: Vec<String> =
            gate.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let composed = compose_pane_path(
            &[r"C:\app\bin".to_string()],
            None,
            &user_bins,
            r"C:\Windows\System32",
            ';',
        );
        let parts: Vec<&str> = composed.split(';').collect();
        for d in &gate {
            let want = d.to_string_lossy().into_owned();
            assert!(
                parts.iter().any(|p| *p == want.as_str()),
                "게이트가 받아들이는 폴더가 pane PATH 에 없다(INV-1 위반): {want} / {composed}"
            );
        }
        // 각 폴더는 정확히 1회(env 블록 32767B 한계 — 중복 누적은 pane 미기동 꼬리위험이다).
        for d in &gate {
            let want = d.to_string_lossy().into_owned();
            assert_eq!(
                parts.iter().filter(|p| **p == want.as_str()).count(),
                1,
                "중복 적재: {want}"
            );
        }
    }

    /// ★WP8 R1-1 — **배선 핀.** 위 INV-1 부분집합 검체는 게이트 목록을 제가 직접
    /// `compose_pane_path` 에 먹여 넣으므로, 그 함수가 항목을 **버리지 않는다**는 것만 증명한다.
    /// `runtime_prefixed_path` 의 Windows 가지가 실제로 `windows_user_bin_dirs(...)` 를 넘기는지는
    /// 재지 못한다 — 그 인자를 지워도 부분집합 검체는 **초록인 채** 모든 pane 이 폴더를 잃는다.
    /// 설계 전체가 그 한 줄에 걸려 있으므로 그 줄을 따로 박제한다(R1-1 · mutant M11 로 확인).
    #[test]
    fn runtime_prefixed_path_feeds_the_shared_dir_list_into_the_pane_path_wp8() {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
        )
        .expect("자기 소스 판독");
        // 앵커는 런타임 조립(이 테스트 본문이 같은 파일에 있다) + 유일성 단언.
        let fn_anchor = format!("pub fn runtime_prefixed_{}(", "path");
        match src.matches(fn_anchor.as_str()).count() {
            1 => {}
            0 => panic!("runtime_prefixed_path 가 없다"),
            n => panic!("앵커가 {n}회 — 어느 범위를 재는지 알 수 없다"),
        }
        let start = src.find(fn_anchor.as_str()).expect("함수 소실");
        let end = src[start..].find("\n}\n").map(|o| start + o).expect("본문 끝");
        let code: String = src[start..end]
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let list_call = format!("windows_user_bin_{}(", "dirs");
        assert!(
            code.contains(list_call.as_str()),
            "pane PATH 합성이 공유 폴더 목록을 호출하지 않는다 — 게이트만 그 폴더를 알게 된다: {code}"
        );
        let compose = format!("compose_pane_{}(", "path");
        let list_at = code.find(list_call.as_str()).expect("목록 호출");
        let comp_at = code.find(compose.as_str()).expect("합성 호출");
        assert!(list_at < comp_at, "목록을 합성보다 뒤에서 만든다(인자로 안 들어간다): {code}");
        assert!(
            code.contains("user_bins"),
            "합성에 user_bins 인자가 없다 — 목록이 PATH 에 실리지 않는다: {code}"
        );
    }

    /// ★WP8 W3-a(인용) — **공백이 든 폴더는 따옴표 없이 원문 그대로** pane PATH 에 실려야 한다.
    /// Windows PATH 항목은 셸 인용 규약이 아니라 `;` 구분 평문이다. 따옴표를 붙이면 그 항목이
    /// 죽고(그 폴더의 claude 를 영원히 못 찾는다), 쪼개면 두 개의 쓰레기 항목이 된다.
    /// 그리고 두 번 합성해도 늘지 않아야 한다(env 블록 한계 · 멱등).
    #[test]
    fn spacey_dirs_survive_verbatim_and_compose_is_idempotent_wp8() {
        let home = Path::new(r"C:\Users\user with space");
        let lad = PathBuf::from(r"C:\Users\user with space\AppData\Local");
        let dirs = windows_user_bin_dirs(home, None, Some(&lad));
        let user_bins: Vec<String> =
            dirs.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let process = r"C:\Windows\System32";
        let once = compose_pane_path(&[], None, &user_bins, process, ';');
        for d in &user_bins {
            assert!(d.contains(' '), "픽스처에 공백이 없으면 이 테스트는 아무것도 재지 않는다: {d}");
            assert!(once.split(';').any(|p| p == d.as_str()), "공백 폴더가 원문대로 없다: {once}");
            assert!(!once.contains(&format!("\"{d}\"")), "PATH 항목에 따옴표가 붙었다: {once}");
        }
        // 멱등 — 이미 합성된 PATH 를 다시 합성해도 항목 수가 같다.
        let twice = compose_pane_path(&[], None, &user_bins, &once, ';');
        assert_eq!(
            twice.split(';').count(),
            once.split(';').count(),
            "재합성이 항목을 늘렸다(32767B env 블록 꼬리위험): {twice}"
        );
    }

    /// ★WP8 — `path_entries`: 신선 레지스트리 PATH 를 폴더 목록으로 바꾸는 순수 변환.
    /// 빈 항목(`;;`·말미 `;`)은 버린다 — 빈 폴더에 join 하면 **상대경로 후보**가 생겨
    /// cwd 안의 `claude.exe` 를 주워 올 수 있다.
    /// ★(R2-FIX B2) 다만 이 필터는 **빈 항목까지만** 막는다. 비지 않은 상대 항목은
    /// [`windows_fully_qualified_dirs`] 가 막는다(종전 주석은 이 필터가 상대경로 전체를 막는 것처럼 적었다).
    #[test]
    fn path_entries_drops_empty_and_keeps_order_wp8() {
        let got = path_entries(r"C:\a;;C:\b; C:\c ;", ';');
        assert_eq!(
            got,
            vec![PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b"), PathBuf::from(r"C:\c")],
            "빈 항목 제거·순서 보존·공백 trim: {got:?}"
        );
        assert!(path_entries("", ';').is_empty());
        assert!(
            path_entries(";;;", ';').is_empty(),
            "빈 항목만이면 후보 0 — 빈 폴더에 join 하면 **상대경로** 후보가 생긴다"
        );
        // ★(R2-FIX B2 · F1) 이 필터가 막는 것은 **빈 항목뿐**이다. 비어 있지 않은 상대 항목
        //   (`tools`)은 여기서 그대로 통과한다 — 그것을 막는 자리는
        //   [`windows_fully_qualified_dirs`] 이고 검체는 `a_relative_candidate_dir_is_not_accepted_wp8` 다.
        //   종전 주석은 "그게 이 필터의 존재 이유다"라고 적어 **범위의 한쪽을 전체로 주장**했다.
        assert_eq!(path_entries("tools", ';'), vec![PathBuf::from("tools")], "여기는 상대 항목을 거르지 않는다");
    }

    /// ★WP8 R2-FIX B2 — **완전 수식 판정 표**. 호스트 OS 와 무관하게 Windows 규약으로 답한다
    /// (.NET `Path.IsPathFullyQualified` 와 같은 규칙 · 근거는 함수 독스트링).
    #[test]
    fn windows_path_is_fully_qualified_table_wp8() {
        // 참 — 드라이브+루트 · UNC · DOS 디바이스 접두 · 정구분자(`/`) 변형.
        for q in [
            r"C:\",
            r"C:\Users\x",
            r"c:/users/x",
            r"Z:\a\b",
            r"\\server\share",
            r"\\server\share\bin",
            r"//server/share/bin",
            r"\\?\C:\bin",
            r"\\.\C:\bin",
            r"\\?\UNC\server\share\bin",
        ] {
            assert!(windows_path_is_fully_qualified(q), "완전 수식인데 거짓: {q:?}");
        }
        // 거짓 — 상대 · **드라이브 상대**(`C:x`) · **현재 드라이브 루트 상대**(`\x`) · 너무 짧음 ·
        //        드라이브 문자가 아닌 것(`1:\x`).
        for r in [
            "", "x", "tools", r".\tools", r"..\tools", "tools/bin", r"C:tools", "C:", "C", r"\tools",
            r"\", "/", r"1:\x",
        ] {
            assert!(!windows_path_is_fully_qualified(r), "완전 수식이 아닌데 참: {r:?}");
        }
        // ★유닉스 절대경로는 **Windows 완전 수식이 아니다.** 이 한 줄이 이 판정을
        //   `find_agent_in_dirs` 안에 넣을 수 없었던 이유다(아래 음성 대조 검체 ⑥).
        assert!(!windows_path_is_fully_qualified("/var/folders/t/x"));
        assert!(!windows_path_is_fully_qualified("/usr/local/bin"));
    }

    /// ★WP8 R2-FIX B2 — **상대 후보 폴더는 받아들이지 않는다**(r1 codex 지적 · blocking).
    ///
    /// 왜 결함인가: 감지 게이트가 `tools\claude.cmd` 를 받아들이면 그 해소는 **감지 프로세스의
    /// cwd** 기준이고, CLI 를 실제로 띄우는 pane 은 **다른 cwd** 의 PowerShell 이다 ⇒ 게이트는
    /// "설치됨", pane 은 "command not found". 이 슬라이스가 고치려는 결함이 좌표 하나 안에서
    /// 재현된 꼴이다. 종전 필터는 **빈** 항목만 버려 자기 범위의 한쪽에만 내려앉아 있었다.
    ///
    /// 귀속: `is_exec` 가 **무엇에든 참**이라 Some/None 을 가르는 것은 **필터 하나**다. 변이
    /// (필터 제거 = `find_agent_in_dirs` 직접 위임)에서 ①이 빨개진다 — ③이 그 대조다.
    #[test]
    fn a_relative_candidate_dir_is_not_accepted_wp8() {
        let yes = |_: &Path| true;

        // ① 음성 — 상대·드라이브상대·루트상대 항목은 후보를 만들지 못한다.
        for rel in ["tools", r".\tools", r"..\tools", "C:tools", r"\tools", "", "C:"] {
            let dirs = vec![PathBuf::from(rel)];
            assert_eq!(
                find_agent_in_windows_dirs(&dirs, "claude", &yes),
                None,
                "상대 항목이 후보가 됐다(감지 cwd 기준 해소 — pane 은 못 찾는다): {rel:?}"
            );
        }

        // ② 양성 대조 — 같은 호출이 완전 수식 항목에서는 **찾는다**(필터가 전부를 버리는 게 아님).
        let abs = PathBuf::from(r"C:\Users\x\.local\bin");
        assert_eq!(
            find_agent_in_windows_dirs(&[abs.clone()], "claude", &yes),
            Some(abs.join("claude.cmd")),
            "양성 대조 실패 — 필터가 완전 수식 좌표까지 버렸다"
        );

        // ③ 귀속 대조 — **필터 없는** 스캐너는 여전히 상대 항목을 받아들인다(= f0ac3b0c·966170ad 거동).
        //    이 줄이 거짓이 되면 ①은 아무것도 재지 않는다.
        assert!(
            find_agent_in_dirs(&[PathBuf::from("tools")], "claude", &yes).is_some(),
            "대조 불성립 — 필터 없는 스캐너가 이미 상대 항목을 거부하면 ①은 측정이 아니다"
        );

        // ④ 섞인 목록 — 상대 항목을 **건너뛰고** 뒤의 완전 수식 항목을 찾는다(한 개가 전체를 못 날린다).
        let mixed = vec![PathBuf::from("tools"), abs.clone()];
        assert_eq!(
            find_agent_in_windows_dirs(&mixed, "claude", &yes),
            Some(abs.join("claude.cmd")),
            "상대 항목 하나가 뒤의 정상 후보까지 날렸다"
        );

        // ⑤ 순서 보존 — 완전 수식 항목끼리의 **선호 순서**는 필터를 지나도 그대로다.
        let d1 = PathBuf::from(r"C:\one");
        let d2 = PathBuf::from(r"C:\two");
        let only2 = |p: &Path| p == d2.join("claude.exe");
        assert_eq!(
            find_agent_in_windows_dirs(&[d1, d2.clone()], "claude", &only2),
            Some(d2.join("claude.exe")),
            "필터가 순서를 흔들었다"
        );

        // ⑥ 유닉스 절대경로도 Windows 완전 수식이 아니라 버려진다 — 이 함수는 **Windows 전용
        //    의미론**이고, 그래서 호스트 파일시스템으로 재는 음성 대조 검체
        //    (`a_directory_named_like_the_binary_is_not_picked_wp8`)는 필터 없는 쪽을 계속 쓴다.
        assert_eq!(
            find_agent_in_windows_dirs(&[PathBuf::from("/var/folders/t/x")], "claude", &yes),
            None
        );

        // ⑦ 목록 필터 자체 — 순서 보존 + 완전 수식만 남긴다.
        let got = windows_fully_qualified_dirs(&[
            PathBuf::from("tools"),
            PathBuf::from(r"C:\a"),
            PathBuf::from(r"C:b"),
            PathBuf::from(r"\\srv\share"),
        ]);
        assert_eq!(got, vec![PathBuf::from(r"C:\a"), PathBuf::from(r"\\srv\share")], "{got:?}");
    }

    /// ★H-NPM-1(B7 · 명세 §2-10): `npm_config_prefix` 는 **키가 부재할 때만** 얹는다.
    ///
    /// 이 검체가 지키는 것은 네 불가침 계약이다(⑤ `inject_claude_code_git_bash_path_for` 동형):
    /// ①사용자 값 불가침 ②이미 쌓인 쌍 불가침 ③좌표 부재 시 fail-open ④마스터 스위치 복귀.
    /// 각 항마다 **음성 대조**를 함께 둔다 — 양성만 보면 "무조건 얹는" 구현도 초록이 된다.
    /// ★H-ATOMIC-1(B4 T2-6 선분리 · 명세 v2.1 **A13**): `atomic_write_json` 의 **바이트 파리티**.
    ///
    /// 기대값은 추측이 아니라 **python 정본 실측**이다 — `javis_lock.atomic_write_json` 을
    /// 인터프리터로 돌려 나온 바이트를 그대로 박았다. 세 계약이 **동시에** 맞아야 한다:
    ///   ⓐ `indent=1`(공백 **한 칸** — serde 기본은 2칸이라 그냥 두면 갈린다)
    ///   ⓑ `ensure_ascii=false`(한글이 `\uXXXX` 로 escape 되지 않는다)
    ///   ⓒ **말미 개행**
    /// 하나라도 갈리면 같은 상태를 두 구현이 서로 다른 파일로 낳고, boot-last 골든 대조가 깨진다.
    #[test]
    fn atomic_write_json_bytes_match_python_javis_lock() {
        let td = std::env::temp_dir().join(format!("cys-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        let write = |name: &str, v: serde_json::Value| -> String {
            let p = td.join(name);
            atomic_write_json(&p, &v).expect("원자 쓰기 실패");
            std::fs::read_to_string(&p).expect("판독 실패")
        };
        // python 실측 5종(evidence/atomic-write-parity.txt).
        assert_eq!(
            write("a.json", serde_json::json!({"a": 1, "b": "x"})),
            "{\n \"a\": 1,\n \"b\": \"x\"\n}\n",
            "indent=1 또는 말미 개행이 python 과 갈렸다"
        );
        assert_eq!(
            write("b.json", serde_json::json!({"mission": "릴리스 게이트를 통과시켜라", "source": "prompt"})),
            "{\n \"mission\": \"릴리스 게이트를 통과시켜라\",\n \"source\": \"prompt\"\n}\n",
            "ensure_ascii=false 파리티가 깨졌다 — 한글이 escape 됐다"
        );
        // ★중첩 + **키 순서** — 타입 구조체로 넘기면 serde 가 **필드 선언 순서**로 쓰므로
        //   python 삽입 순서와 정확히 같아진다. 이것이 골든 대조가 성립하는 유일한 방식이다.
        #[derive(serde::Serialize)]
        struct Inner {
            state: &'static str,
            steps: [u8; 3],
        }
        #[derive(serde::Serialize)]
        struct Outer {
            result: Inner,
            n: Option<u8>,
            t: bool,
        }
        let p = td.join("c.json");
        atomic_write_json(&p, &Outer { result: Inner { state: "ok", steps: [1, 2, 3] }, n: None, t: true })
            .expect("원자 쓰기 실패");
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "{\n \"result\": {\n  \"state\": \"ok\",\n  \"steps\": [\n   1,\n   2,\n   3\n  ]\n },\n \"n\": null,\n \"t\": true\n}\n",
            "타입 구조체 경로가 python 과 갈렸다 — 골든 대조가 불가능해진다"
        );

        // ★음성 대조 — **같은 내용을 `Value` 로 넘기면 키가 알파벳순으로 정렬된다**.
        //   `serde_json` 이 `preserve_order` 없이 빌드되기 때문이며, 이것을 모르고 boot-last
        //   골든을 `Value` 로 쓰면 python 과 조용히 갈린다. 사실을 검체로 박아 둔다.
        assert_eq!(
            write("c-value.json", serde_json::json!({"result": {"state": "ok"}, "n": null, "t": true})),
            "{\n \"n\": null,\n \"result\": {\n  \"state\": \"ok\"\n },\n \"t\": true\n}\n",
            "Value 경로의 키 정렬 성질이 바뀌었다 — preserve_order 가 켜졌는지 확인하라"
        );
        assert_eq!(write("d.json", serde_json::json!({})), "{}\n", "빈 객체 표기가 갈렸다");
        assert_eq!(
            write("e.json", serde_json::json!({"xs": [{"k": "v"}, []]})),
            "{\n \"xs\": [\n  {\n   \"k\": \"v\"\n  },\n  []\n ]\n}\n",
            "배열·빈 배열 표기가 갈렸다"
        );
        let _ = std::fs::remove_dir_all(&td);
    }

    /// ★H-ATOMIC-2(A13): tmp 규약 — **유일 이름 · 자기 것만 청소 · 재시도 0**.
    ///
    /// 재는 것 넷:
    ///   ① 성공 경로에 **tmp 잔재가 없다**(rename 으로 사라진다)
    ///   ② tmp 이름이 **호출마다 다르다** — 고정 이름이면 같은 pid 의 두 task 가 서로의 tmp 를
    ///      파손한다(python 이 주석으로 못박은 지배 실패 모드). pid 는 이름에 **넣지 않는다**.
    ///   ③ 실패 경로(부모가 파일)에서도 **남의 tmp 를 지우지 않는다**
    ///   ④ 덮어쓰기가 원자적이다 — 기존 파일이 있어도 rename 이 교체한다(Windows
    ///      MoveFileEx REPLACE_EXISTING 의미)
    #[test]
    fn atomic_write_leaves_no_tmp_and_never_reuses_a_fixed_name() {
        let td = std::env::temp_dir().join(format!("cys-atomic2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        std::fs::create_dir_all(&td).unwrap();
        let target = td.join("state.json");

        // ④ 기존 파일을 덮어쓴다.
        std::fs::write(&target, b"old").unwrap();
        atomic_write_json(&target, &serde_json::json!({"v": 1})).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\n \"v\": 1\n}\n");
        atomic_write_json(&target, &serde_json::json!({"v": 2})).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\n \"v\": 2\n}\n");

        // ① 성공 경로 tmp 잔재 0.
        let leftovers: Vec<String> = std::fs::read_dir(&td)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "성공 경로에 tmp 가 남았다: {leftovers:?}");

        // ② 쓰기 경로가 **실제로 쓰는** 이름이 호출마다 다르다(고정 이름 금지).
        //    ★`tmp_suffix()` 만 재면 "난수는 유일한데 경로가 그것을 안 쓰는" 변이를 놓친다
        //      (mutation A-M3 이 그 사각을 드러냈다) — 구성 함수 자체를 박는다.
        let mut names = std::collections::HashSet::new();
        for _ in 0..64 {
            names.insert(tmp_path_for(&td, "state.json"));
        }
        assert_eq!(
            names.len(),
            64,
            "tmp 경로가 반복된다 — 같은 pid 의 두 task 가 서로의 임시 파일을 파손한다"
        );
        let pid = std::process::id().to_string();
        let one = tmp_path_for(&td, "state.json").file_name().unwrap().to_string_lossy().into_owned();
        assert!(one.starts_with(".tmp-state.json-"), "tmp 이름 규약이 갈렸다: {one}");
        assert!(
            !one.contains(&pid),
            "tmp 이름에 pid 가 그대로 들어갔다 — python mkstemp 규약(A13)과 다르다: {one}"
        );

        // ③ 실패 경로: **tmp 가 만들어진 뒤에** rename 이 실패해야 청소 코드가 실제로 돈다.
        //    ★대상 자리가 **디렉터리**면 write 는 성공하고 rename 이 실패한다 — 부모가 파일인
        //      경우(create_dir_all 단계 실패)로는 이 경로를 한 번도 밟지 못한다(A-M4 가 그
        //      사각을 드러냈다).
        let victim = td.join(".tmp-someone-else-cafe");
        std::fs::write(&victim, b"not mine").unwrap();
        let target_is_dir = td.join("iam-a-dir");
        std::fs::create_dir_all(&target_is_dir).unwrap();
        let r = atomic_write_json(&target_is_dir, &serde_json::json!({"x": 1}));
        assert!(r.is_err(), "대상이 디렉터리인데 쓰기가 성공했다");
        assert!(
            victim.exists(),
            "실패 경로가 **남의** tmp 를 지웠다 — 진행 중인 동시 쓰기를 파손한다"
        );
        // 내 tmp 는 치웠다 — 남은 `.tmp-` 는 victim 하나뿐이어야 한다.
        let tmps: Vec<String> = std::fs::read_dir(&td)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".tmp-"))
            .collect();
        assert_eq!(
            tmps,
            vec![".tmp-someone-else-cafe".to_string()],
            "실패 경로가 자기 tmp 를 남겼거나 남의 것을 지웠다: {tmps:?}"
        );

        // 부모가 파일인 경우도 여전히 오류다(create_dir_all 단계).
        let blocker = td.join("blocked");
        std::fs::write(&blocker, b"i am a file").unwrap();
        assert!(
            atomic_write_json(&blocker.join("deep.json"), &serde_json::json!({"x": 1})).is_err(),
            "부모가 파일인데 쓰기가 성공했다"
        );
        let _ = std::fs::remove_dir_all(&td);
    }

    #[test]
    fn npm_config_prefix_injects_only_when_absent() {
        let exe_dir = Path::new("/nonexistent-exe-dir-for-pin");
        let home = PathBuf::from("/Users/user");
        let lad = PathBuf::from(r"C:\Users\x\AppData\Local");

        // ── 기본값 산출(순수) ────────────────────────────────────────────────
        assert_eq!(
            npm_config_prefix_default_for("macos", Some(&home), None),
            Some(PathBuf::from("/Users/user/.local")),
            "unix 기본값은 $HOME/.local"
        );
        assert_eq!(
            npm_config_prefix_default_for("linux", Some(&home), None),
            Some(PathBuf::from("/Users/user/.local"))
        );
        let win = npm_config_prefix_default_for("windows", Some(&home), Some(&lad))
            .expect("windows 기본값 부재");
        assert!(
            win.to_string_lossy().ends_with(NPM_PREFIX_WIN_SUBDIR),
            "windows 기본값은 %LOCALAPPDATA%\\cys-npm: {win:?}"
        );
        // ③ 좌표 부재 → None(fail-open). windows 는 home 이 있어도 LOCALAPPDATA 가 없으면 없다.
        assert_eq!(npm_config_prefix_default_for("windows", Some(&home), None), None);
        assert_eq!(npm_config_prefix_default_for("macos", None, Some(&lad)), None);
        assert_eq!(
            npm_config_prefix_default_for("macos", Some(Path::new("")), None),
            None,
            "빈 HOME 은 좌표가 아니다"
        );

        // ── 판정(순수) ───────────────────────────────────────────────────────
        assert_eq!(
            npm_config_prefix_verdict_for("linux", exe_dir, Some(&home), None, None),
            NpmPrefixVerdict::Inject(PathBuf::from("/Users/user/.local")),
            "키 부재 → 주입"
        );
        // ① 사용자 값 불가침 — 설치본 밖이면 무접촉.
        assert_eq!(
            npm_config_prefix_verdict_for("linux", exe_dir, Some(&home), None, Some("/opt/mynpm")),
            NpmPrefixVerdict::KeepUser
        );
        // 공백뿐인 값은 '값 없음'이다(npm 도 그렇게 읽는다) → 주입 대상.
        assert!(matches!(
            npm_config_prefix_verdict_for("linux", exe_dir, Some(&home), None, Some("   ")),
            NpmPrefixVerdict::Inject(_)
        ));
        assert_eq!(
            npm_config_prefix_verdict_for("linux", exe_dir, None, None, None),
            NpmPrefixVerdict::NoDefault
        );

        // ── 주입 코어(순수) ─────────────────────────────────────────────────
        let inject = NpmPrefixVerdict::Inject(PathBuf::from("/Users/user/.local"));
        let mut env: Vec<(String, String)> = Vec::new();
        inject_npm_config_prefix_for(&mut env, &inject, false);
        assert_eq!(
            env.iter().find(|(k, _)| k == ENV_NPM_CONFIG_PREFIX).map(|(_, v)| v.as_str()),
            Some("/Users/user/.local")
        );
        // ④ 마스터 스위치 — CYS_BOOT_GATES=0 이면 이 축은 통째로 종전(무주입)이다.
        let mut off: Vec<(String, String)> = Vec::new();
        inject_npm_config_prefix_for(&mut off, &inject, true);
        assert!(off.is_empty(), "master_off 인데 쌍이 나갔다: {off:?}");
        // ② 이미 쌓인 쌍 불가침(later-wins 뒤집기·중복 금지).
        let mut pre = vec![(ENV_NPM_CONFIG_PREFIX.to_string(), "/keep/me".to_string())];
        inject_npm_config_prefix_for(&mut pre, &inject, false);
        assert_eq!(pre.len(), 1, "중복 쌍이 생겼다: {pre:?}");
        assert_eq!(pre[0].1, "/keep/me", "선행 쌍을 덮었다");
        // ①③ 주입 판정이 아닌 모든 값은 쌍을 만들지 않는다.
        for v in [
            NpmPrefixVerdict::KeepUser,
            NpmPrefixVerdict::NoDefault,
            NpmPrefixVerdict::WarnBundlePolluted {
                user_value: "/x".into(),
                scope_root: PathBuf::from("/x"),
            },
        ] {
            let mut e: Vec<(String, String)> = Vec::new();
            inject_npm_config_prefix_for(&mut e, &v, false);
            assert!(e.is_empty(), "{v:?} 인데 쌍이 나갔다");
        }

        // ── ★생산 배선 핀: `spawn_env_pairs` 가 실제로 ⑥을 부르는가 ─────────────
        //   순수 코어 검체만으로는 호출부가 사라져도 초록이다. 그렇다고 프로세스 env 를
        //   set_var 로 흔들면(테스트 병렬 실행) 다른 검체를 오염시킨다 — 그래서 **같은
        //   판정자**를 이 자리에서 한 번 더 불러 결과와 쌍의 유무를 대조한다. 호출부를
        //   지우면 Inject 분기에서 즉시 붉어진다.
        let pairs = spawn_env_pairs(exe_dir, "/usr/bin:/bin", Some("/Users/user"), None);
        let got = pairs
            .iter()
            .find(|(k, _)| k == ENV_NPM_CONFIG_PREFIX)
            .map(|(_, v)| v.clone());
        let master_off = boot_gates_master_off_from(std::env::var(ENV_BOOT_GATES).ok().as_deref());
        match npm_config_prefix_verdict_from_process(exe_dir) {
            NpmPrefixVerdict::Inject(p) if !master_off => assert_eq!(
                got.as_deref(),
                Some(p.to_string_lossy().as_ref()),
                "⑥ 배선 소실 — spawn_env_pairs 가 npm_config_prefix 를 얹지 않았다"
            ),
            _ => assert_eq!(got, None, "주입 판정이 아닌데 쌍이 나갔다"),
        }
    }

    /// ★H-NPM-2(B7 · 시뮬 **T2-4** — 명세 §2-10 을 뒤집은 반영분): 사용자 값이 설치본
    /// **안**을 가리켜도 **덮지 않는다**. 경고만 한다.
    ///
    /// 왜 이 음성 대조가 검체의 본체인가: v2 명세 초안은 "기본값으로 **덮고** 고지"였다.
    /// 그 구현도 "번들 오염을 막는다"는 목적에는 초록으로 보인다 — 그래서 `Inject` 가
    /// 아님을 **명시적으로** 잠그지 않으면 설계 회귀가 조용히 통과한다.
    #[test]
    fn npm_prefix_inside_bundle_warns_but_never_overwrites() {
        // mac: exe_dir = <root>/Contents/MacOS → 스코프는 번들 루트(.app)다.
        let exe_dir = Path::new("/Applications/cys.app/Contents/MacOS");
        assert_eq!(
            install_scope_root_for(exe_dir, "macos"),
            PathBuf::from("/Applications/cys.app"),
            "mac 스코프는 exe_dir 이 아니라 .app 루트다(app_bundle::enclosing_bundle SOT 재사용)"
        );
        // 번들 레이아웃이 아니면 exe_dir 자신(개발 빌드·Windows 설치본).
        assert_eq!(
            install_scope_root_for(Path::new("/opt/cys"), "macos"),
            PathBuf::from("/opt/cys")
        );
        assert_eq!(
            install_scope_root_for(exe_dir, "windows"),
            PathBuf::from("/Applications/cys.app/Contents/MacOS"),
            "windows 는 exe_dir 이 곧 설치 디렉터리다"
        );

        // ── 오염 판정 + **무접촉** ───────────────────────────────────────────
        let polluted = "/Applications/cys.app/Contents/Resources/runtime/node";
        let v = npm_config_prefix_verdict_for(
            "macos",
            exe_dir,
            Some(Path::new("/Users/user")),
            None,
            Some(polluted),
        );
        match &v {
            NpmPrefixVerdict::WarnBundlePolluted { user_value, scope_root } => {
                assert_eq!(user_value, polluted);
                assert_eq!(scope_root, &PathBuf::from("/Applications/cys.app"));
            }
            other => panic!("번들 내부 값인데 판정이 {other:?} 다"),
        }
        // ★T2-4 의 심장: 덮지 않는다. `Inject` 가 아니고 쌍도 나가지 않는다.
        assert!(!matches!(v, NpmPrefixVerdict::Inject(_)), "사용자 값을 덮었다(T2-4 위반)");
        let mut env: Vec<(String, String)> = Vec::new();
        inject_npm_config_prefix_for(&mut env, &v, false);
        assert!(env.is_empty(), "번들 오염 경고 경로에서 쌍이 나갔다: {env:?}");

        // ── 경고 문안은 사실을 담는다(pane·preflight 공용 SOT) ────────────────
        let msg = npm_prefix_bundle_warning(polluted, Path::new("/Applications/cys.app"));
        for needle in [polluted, "/Applications/cys.app", "npm_config_prefix"] {
            assert!(msg.contains(needle), "경고 문안에 {needle} 이 없다: {msg}");
        }

        // ── 음성 대조 ①: 번들 **밖**은 오염이 아니다(과잉 경고 차단). ─────────
        assert_eq!(
            npm_config_prefix_verdict_for(
                "macos",
                exe_dir,
                Some(Path::new("/Users/user")),
                None,
                Some("/Users/user/.local")
            ),
            NpmPrefixVerdict::KeepUser
        );
        // ── 음성 대조 ②: 컴포넌트 경계 — `/a/bc` 는 `/a/b` 아래가 아니다.
        //    문자열 접두 비교였다면 여기서 거짓 양성이 났다.
        assert!(!path_is_within(Path::new("/Applications/cys.app-old/x"), Path::new("/Applications/cys.app")));
        assert!(path_is_within(Path::new("/Applications/cys.app"), Path::new("/Applications/cys.app")));
        // ── 음성 대조 ③: 빈 루트는 "모든 경로가 그 아래" 가 아니다(스코프 소실 시 전면 경고 차단).
        assert!(!path_is_within(Path::new("/anything"), Path::new("")));
    }

    /// ★H-NPM-2W(codex R1 #8 · major): **Windows 설치범위 판정의 경로 정규화.**
    ///
    /// 종전 판정은 `Path::starts_with` 하나였다. unix 빌드의 `Path` 는 `\` 를 구분자로 보지
    /// 않으므로 `C:\Program Files\cys` 는 컴포넌트 **한 개**이고, 그래서 종전 검체(POSIX 경로만)
    /// 로는 Windows 경로가 한 번도 시험되지 않았다 — 실기에서 대소문자만 달라도 **미탐**
    /// (오염인데 경고 없음)이었다. 이 검체는 그 축을 mac CI 에서 실제로 밟는다.
    ///
    /// ★정직 고지: 여기서 증명되는 것은 **판정 규칙**뿐이다. 실기 Windows 에서 이 경고가 pane
    /// 에 실제로 뜨는가는 windows-health 잡과 실기 재현의 몫이다(과장하지 않는다).
    #[test]
    fn npm_prefix_windows_scope_folds_case_slash_and_dotdot() {
        let exe_dir = Path::new(r"C:\Program Files\cys");
        assert_eq!(
            install_scope_root_for(exe_dir, "windows"),
            PathBuf::from(r"C:\Program Files\cys"),
            "windows 는 exe_dir 이 곧 설치 디렉터리다"
        );
        let verdict = |uv: &str| {
            npm_config_prefix_verdict_for(
                "windows",
                exe_dir,
                Some(Path::new(r"C:\Users\x")),
                Some(Path::new(r"C:\Users\x\AppData\Local")),
                Some(uv),
            )
        };

        // ── 양성: 넷 다 종전 구현이 **미탐**하던 모양이다 ────────────────────
        for uv in [
            r"C:\Program Files\cys\node_modules",          // ⓐ 그대로
            r"c:\program files\CYS\node_modules",          // ⓑ 대소문자(드라이브 문자 포함)
            r"C:/Program Files/cys/lib",                   // ⓒ 슬래시 혼용
            r"C:\Program Files\other\..\cys\lib",          // ⓓ dot-dot 우회
            r"C:\Program Files\.\cys\lib",                 // ⓔ 단일 점
            r"C:\Program Files\cys",                       // ⓕ 루트 자신
        ] {
            assert!(
                matches!(verdict(uv), NpmPrefixVerdict::WarnBundlePolluted { .. }),
                "설치본 안({uv})인데 오염으로 보지 않았다 — 미탐(경고 0)이다: {:?}",
                verdict(uv)
            );
        }

        // ── 음성: 과잉 경고 차단(사용자 소유물을 오염으로 몰지 않는다) ────────
        for uv in [
            r"C:\Program Files\cys-extra\bin",             // ⓐ 형제 접두
            r"C:\Users\x\AppData\Local\cys-npm",           // ⓑ 설치본 밖(우리 기본값 자리)
            r"C:\Program Files\cys\..\evil",               // ⓒ dot-dot 로 **밖으로** 나감
            r"D:\Program Files\cys\x",                     // ⓓ 다른 드라이브
            r"Program Files\cys\x",                        // ⓔ 상대경로(절대 성질 불일치)
        ] {
            assert_eq!(
                verdict(uv),
                NpmPrefixVerdict::KeepUser,
                "설치본 밖({uv})을 오염으로 경고했다 — 사용자 값을 잘못 나무란다"
            );
        }

        // ── 같은 정규화가 POSIX 에서도 양방향으로 작동한다 ────────────────────
        //    종전엔 ⓐ가 미탐, ⓑ가 오탐이었다(둘 다 `..` 를 되감지 않아서).
        assert!(
            path_is_within_for("/Applications/other/../cys.app/x", "/Applications/cys.app", "macos"),
            "ⓐ dot-dot 우회 미탐"
        );
        assert!(
            !path_is_within_for("/Applications/cys.app/../evil", "/Applications/cys.app", "macos"),
            "ⓑ dot-dot 로 밖으로 나갔는데 안이라고 했다"
        );
        // 대소문자는 **접지 않는다**(mac 파일시스템 성질을 경로 문자열로 단정하지 않는다).
        assert!(
            !path_is_within_for("/Applications/CYS.app/x", "/Applications/cys.app", "macos"),
            "비-windows 에서 대소문자를 접었다 — 오탐 창구다"
        );
        // 계약 ①③ 재확인 + 선행 `..` 는 삼키지 않는다(서로 다른 경로가 같아 보이면 안 된다).
        assert!(!path_is_within_for("/anything", "", "macos"), "빈 루트가 전부를 삼켰다");
        assert!(path_is_within_for("/a/b", "/a/b", "macos"), "루트 자신은 루트 아래다");
        assert!(!path_is_within_for("../a/b", "/a/b", "macos"), "선행 .. 가 절대경로와 같아졌다");
    }

    /// ★H-NPM-3(codex R1 #2 · blocking 의 순수 절반): **경고에 소비자가 있다**의 전제 —
    /// 판정 → 술어 → 1줄 문안이 한 사슬로 이어지고, 그 문안이 셸에 안전한 모양인가.
    ///
    /// pane 주입은 개행이 곧 Enter 라서 여러 줄이면 **고지가 사고를 만든다**(미제출 잔재를
    /// 사용자의 다음 Return 이 명령으로 실행한다). 그래서 1줄·`#` 접두는 문서가 아니라 계약이다.
    #[test]
    fn npm_prefix_pollution_notice_is_one_shell_safe_line_from_the_same_verdict() {
        let scope = Path::new("/Applications/cys.app");
        let polluted = "/Applications/cys.app/Contents/Resources/runtime/node";
        let v = NpmPrefixVerdict::WarnBundlePolluted {
            user_value: polluted.to_string(),
            scope_root: scope.to_path_buf(),
        };
        assert!(npm_prefix_polluted(&v), "오염 판정인데 술어가 false 다");
        let line = npm_prefix_pollution_notice(&v).expect("오염이면 고지 문안이 있어야 한다");

        // ① 셸 안전: 정확히 1줄이고 `#` 로 시작한다(실행돼도 no-op).
        assert!(!line.contains('\n'), "고지가 여러 줄이다 — 개행이 Enter 가 된다: {line:?}");
        assert!(!line.contains('\r'), "CR 이 섞였다: {line:?}");
        assert!(line.starts_with("# "), "주석 접두가 없다 — 사용자의 다음 Return 이 실행한다");

        // ② 사실 보존: 접기는 렌더 변경이지 요약이 아니다 — 세 사실이 모두 남는다.
        for needle in [polluted, "/Applications/cys.app", "npm_config_prefix"] {
            assert!(line.contains(needle), "고지에 {needle} 이 없다: {line}");
        }
        // ③ 문안 SOT 는 하나다 — 여러 줄 원문의 낱말이 1줄 렌더에 그대로 있다.
        let full = npm_prefix_bundle_warning(polluted, scope);
        for w in full.split_whitespace() {
            assert!(line.contains(w), "1줄 렌더가 낱말 {w:?} 를 잃었다(문안 분열)");
        }

        // ④ 음성 대조: 오염이 아닌 세 판정은 **아무 말도 하지 않는다**(과잉 고지 차단).
        for other in [
            NpmPrefixVerdict::KeepUser,
            NpmPrefixVerdict::NoDefault,
            NpmPrefixVerdict::Inject(PathBuf::from("/home/u/.local")),
        ] {
            assert!(!npm_prefix_polluted(&other), "{other:?} 를 오염으로 봤다");
            assert!(npm_prefix_pollution_notice(&other).is_none(), "{other:?} 에서 고지가 나갔다");
        }
    }

    #[test]
    fn compose_pane_path_rules() {
        let sep = ';';
        let prefixes = vec![r"C:\app\bin".to_string(), r"C:\app\runtime\python".to_string()];
        let user_bins = vec![r"C:\Users\x\.local\bin".to_string(), r"C:\Users\x\AppData\Roaming\npm".to_string()];
        // ① 낡은 프로세스 PATH(.local\bin 없음) + 신선 레지스트리(.local\bin 있음) →
        //    새 순서: prefixes ; process ; fresh 신규분 ; user_bins 신규분. .local\bin 정확히 1회.
        let fresh = r"C:\Windows\System32;C:\Users\x\.local\bin";
        let process = r"C:\Windows\System32;C:\stale";
        let out = compose_pane_path(&prefixes, Some(fresh), &user_bins, process, sep);
        let parts: Vec<&str> = out.split(sep).collect();
        assert_eq!(parts[0], r"C:\app\bin", "prefix 선두: {out}");
        assert_eq!(parts[1], r"C:\app\runtime\python", "runtime 2순위: {out}");
        let local_count = parts.iter().filter(|&&p| p == r"C:\Users\x\.local\bin").count();
        assert_eq!(local_count, 1, "user bin 정확히 1회(레지스트리·user_bins 중복 dedup): {out}");
        assert!(parts.contains(&r"C:\stale"), "세션 유래 항목 보존: {out}");
        // 세션 유래(process) 항목이 fresh 신규분(.local\bin)보다 앞 — precedence 보존(MAJ#1).
        let stale_idx = parts.iter().position(|&p| p == r"C:\stale").unwrap();
        let local_idx = parts.iter().position(|&p| p == r"C:\Users\x\.local\bin").unwrap();
        assert!(stale_idx < local_idx, "process 항목이 레지스트리 신규분보다 앞: {out}");
        // System32 도 dedup(레지스트리·프로세스 중복) — 1회.
        assert_eq!(parts.iter().filter(|&&p| p == r"C:\Windows\System32").count(), 1, "전체 dedup: {out}");

        // ② 레지스트리 None → base=프로세스 PATH(현행 동작 등가). prefix 후 프로세스 항목 보존.
        let out2 = compose_pane_path(&prefixes, None, &user_bins, process, sep);
        let parts2: Vec<&str> = out2.split(sep).collect();
        assert_eq!(parts2[0], r"C:\app\bin");
        assert!(parts2.contains(&r"C:\stale") && parts2.contains(&r"C:\Windows\System32"));
        // user_bins 는 여전히 포함(fresh 에 없어도 belt-and-braces).
        assert!(parts2.contains(&r"C:\Users\x\.local\bin"));

        // ④ 빈 항목 제거·중복 전면 dedup.
        let out3 = compose_pane_path(&prefixes, Some(";;C:\\dup"), &[], "C:\\dup;C:\\app\\bin;", sep);
        let parts3: Vec<&str> = out3.split(sep).collect();
        assert!(!parts3.iter().any(|p| p.is_empty()), "빈 항목 없음: {out3}");
        assert_eq!(parts3.iter().filter(|&&p| p == r"C:\dup").count(), 1, "dup 1회: {out3}");
        assert_eq!(parts3.iter().filter(|&&p| p == r"C:\app\bin").count(), 1, "prefix dup 1회: {out3}");

        // (a) MAJ#1 핀: 프로세스 PATH 선두의 shim(레지스트리에 없음)이 prefixes 바로 다음·레지스트리 항목보다 앞.
        let out_a = compose_pane_path(&prefixes, Some(r"C:\reg\bin"), &[], r"C:\shim\bin;C:\other", sep);
        let pa: Vec<&str> = out_a.split(sep).collect();
        assert_eq!(pa[0], r"C:\app\bin");
        assert_eq!(pa[1], r"C:\app\runtime\python");
        assert_eq!(pa[2], r"C:\shim\bin", "process 선두 shim 이 prefixes 직후: {out_a}");
        let shim_idx = pa.iter().position(|&p| p == r"C:\shim\bin").unwrap();
        let reg_idx = pa.iter().position(|&p| p == r"C:\reg\bin").unwrap();
        assert!(shim_idx < reg_idx, "shim 이 레지스트리 항목보다 앞: {out_a}");

        // (b) MAJ#2 핀: casing·후행 '\' 변형은 동일 항목으로 dedup(Windows case-insensitive) — 1회만.
        let out_b = compose_pane_path(&[], Some(r"C:\WINDOWS\System32"), &[], r"C:\Windows\System32\", sep);
        let pb: Vec<&str> = out_b.split(sep).collect();
        assert_eq!(pb.len(), 1, "casing·후행슬래시 변형 dedup=1개: {out_b}");
        assert_eq!(pb[0], r"C:\Windows\System32\", "출력은 원문(최초 등장=process 형태) 유지: {out_b}");

        // (c) ★순서보장 핀(오너 통찰): fresh_base 에 경쟁 python(C:\Python312)이 있어도 동봉 runtime 이 항상 앞.
        let out_c = compose_pane_path(&prefixes, Some(r"C:\Python312"), &[], "", sep);
        let pc: Vec<&str> = out_c.split(sep).collect();
        let rt_idx = pc.iter().position(|&p| p == r"C:\app\runtime\python").unwrap();
        let py_idx = pc.iter().position(|&p| p == r"C:\Python312").unwrap();
        assert!(rt_idx < py_idx, "동봉 runtime 이 레지스트리 유입 python 보다 앞(절대 밀리지 않음): {out_c}");
    }

    #[test]
    fn keys() {
        assert_eq!(key_to_bytes("Return"), Some(b"\r".to_vec()));
        assert_eq!(key_to_bytes("C-c"), Some(vec![0x03]));
        assert_eq!(key_to_bytes("Up"), Some(b"\x1b[A".to_vec()));
    }

    #[test]
    fn surface_ref_roundtrip_and_edges() {
        // 왕복: id → surface_ref → parse_surface_ref → id
        for id in [0u64, 1, 31, 65535, u64::MAX] {
            assert_eq!(parse_surface_ref(&surface_ref(id)), Some(id));
        }
        // 공백 trim
        assert_eq!(parse_surface_ref("  42  "), Some(42));
        assert_eq!(parse_surface_ref("\tsurface:7\n"), Some(7));
        // prefix는 1회만 제거 — 이중 prefix는 parse 실패
        assert_eq!(parse_surface_ref("surface:surface:31"), None);
        // 음수·비숫자·빈 문자열
        assert_eq!(parse_surface_ref("-5"), None);
        assert_eq!(parse_surface_ref(""), None);
        assert_eq!(parse_surface_ref("surface:"), None);
        assert_eq!(parse_surface_ref("3.5"), None);
        // u64 초과는 None (오버플로 시 silent wrap 금지)
        assert_eq!(parse_surface_ref("18446744073709551616"), None);
    }

    #[test]
    fn key_ctrl_modifier() {
        // C-c == C-C (대소문자 무관, ctrl 비트 0x1f 마스크)
        assert_eq!(key_to_bytes("C-c"), Some(vec![0x03]));
        assert_eq!(key_to_bytes("C-C"), Some(vec![0x03]));
        assert_eq!(key_to_bytes("C-a"), Some(vec![0x01]));
        assert_eq!(key_to_bytes("C-z"), Some(vec![0x1a]));
        // C-Space → NUL (0x00), 'S'가 0x13(XOFF)으로 오변환되지 않음
        assert_eq!(key_to_bytes("C-Space"), Some(vec![0x00]));
        assert_eq!(key_to_bytes("C-space"), Some(vec![0x00]));
        // ctrl + 비-알파벳 단일문자는 매핑 없음
        assert_eq!(key_to_bytes("C-1"), None);
        assert_eq!(key_to_bytes("C-["), None);
        // 다중문자 C- (Space 외)는 ctrl 비트 변환 금지 → None
        assert_eq!(key_to_bytes("C-Foo"), None);
        // C- + 비-ASCII 단일문자(멀티바이트)는 ctrl 매핑 없음 → None
        // (count==1이라 단일문자 분기에 들지만 is_ascii_lowercase=false라 fall-through)
        assert_eq!(key_to_bytes("C-가"), None);
        // C- 단독(빈 rest)은 단일문자도 Space도 아님 → None
        assert_eq!(key_to_bytes("C-"), None);
    }

    #[test]
    fn key_meta_modifier() {
        // M-x → ESC + 'x'
        assert_eq!(key_to_bytes("M-x"), Some(vec![0x1b, b'x']));
        // M-<여러글자>도 ESC 접두 후 그대로 (Alt 시퀀스)
        assert_eq!(
            key_to_bytes("M-Foo"),
            Some([&[0x1b][..], b"Foo"].concat())
        );
        // M- 단독 (빈 rest) → ESC 단독
        assert_eq!(key_to_bytes("M-"), Some(vec![0x1b]));
    }

    #[test]
    fn key_named_and_literal() {
        assert_eq!(key_to_bytes("Enter"), Some(b"\r".to_vec()));
        assert_eq!(key_to_bytes("Tab"), Some(b"\t".to_vec()));
        assert_eq!(key_to_bytes("Escape"), Some(b"\x1b".to_vec()));
        assert_eq!(key_to_bytes("Backspace"), Some(b"\x7f".to_vec()));
        assert_eq!(key_to_bytes("F5"), Some(b"\x1b[15~".to_vec()));
        // 단일 리터럴 문자는 그대로 통과 (멀티바이트 포함)
        assert_eq!(key_to_bytes("a"), Some(b"a".to_vec()));
        assert_eq!(key_to_bytes("가"), Some("가".as_bytes().to_vec()));
        // 알 수 없는 다중문자 키 이름 → None
        assert_eq!(key_to_bytes("Nonsense"), None);
        assert_eq!(key_to_bytes(""), None);
    }

    #[test]
    fn key_function_keys_use_correct_protocol() {
        // F1-F4는 SS3(\x1bO_), F5+는 CSI(\x1b[_~) — 두 인코딩이 갈리는 경계 박제.
        assert_eq!(key_to_bytes("F1"), Some(b"\x1bOP".to_vec()));
        assert_eq!(key_to_bytes("F4"), Some(b"\x1bOS".to_vec()));
        assert_eq!(key_to_bytes("F5"), Some(b"\x1b[15~".to_vec()));
        assert_eq!(key_to_bytes("F12"), Some(b"\x1b[24~".to_vec()));
        // F5와 F6 사이에 16이 건너뛰는 VT 표준(역사적 결번) 보존
        assert_eq!(key_to_bytes("F6"), Some(b"\x1b[17~".to_vec()));
        // 대소문자 민감 — 'f1'은 명명키 아님, 단일문자도 아님(2글자) → None
        assert_eq!(key_to_bytes("f1"), None);
    }

    #[test]
    fn key_navigation_and_aliases() {
        // 화살표(CSI 종결바이트 A-D)
        assert_eq!(key_to_bytes("Up"), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_to_bytes("Down"), Some(b"\x1b[B".to_vec()));
        assert_eq!(key_to_bytes("Right"), Some(b"\x1b[C".to_vec()));
        assert_eq!(key_to_bytes("Left"), Some(b"\x1b[D".to_vec()));
        // 별칭 동치 (Return=Enter 등 호환 어휘)
        assert_eq!(key_to_bytes("Return"), key_to_bytes("Enter"));
        assert_eq!(key_to_bytes("Esc"), key_to_bytes("Escape"));
        assert_eq!(key_to_bytes("BTab"), key_to_bytes("BackTab"));
        assert_eq!(key_to_bytes("Delete"), key_to_bytes("DC"));
        assert_eq!(key_to_bytes("PageUp"), key_to_bytes("PPage"));
        assert_eq!(key_to_bytes("PageDown"), key_to_bytes("NPage"));
        // BTab은 CSI Z (shift-tab)
        assert_eq!(key_to_bytes("BTab"), Some(b"\x1b[Z".to_vec()));
    }

    #[test]
    fn key_meta_with_named_key_is_literal_not_translated() {
        // ★불변식 박제: M- 접두는 rest를 명명키로 재해석하지 않고 '리터럴 바이트'로 붙인다.
        // 즉 M-Enter는 ESC+CR(\x1b\r)이 아니라 ESC + "Enter"(\x1b + 5글자)다.
        // (이 동작에 의존하는 호출부가 있으면 회귀 시 여기서 드러난다)
        assert_eq!(key_to_bytes("M-Enter"), Some([&[0x1b][..], b"Enter"].concat()));
        assert_ne!(key_to_bytes("M-Enter"), Some(vec![0x1b, b'\r']));
        // M-멀티바이트도 UTF-8 바이트 그대로 ESC 뒤에 (Alt+한글)
        assert_eq!(
            key_to_bytes("M-가"),
            Some([&[0x1b][..], "가".as_bytes()].concat())
        );
    }

    #[test]
    fn env_compat_fallback_priority() {
        // 고유 키로 격리 (다른 테스트·환경과 충돌 방지)
        let p = "CYS_ZZUNIQUETEST";
        let j = "JAVIS_ZZUNIQUETEST";
        let a = "AITERM_ZZUNIQUETEST";
        for k in [p, j, a] {
            std::env::remove_var(k);
        }
        // 셋 다 없으면 None
        assert_eq!(env_compat(p), None);
        // AITERM_만 있으면 폴백
        std::env::set_var(a, "aiterm_val");
        assert_eq!(env_compat(p), Some("aiterm_val".to_string()));
        // JAVIS_가 AITERM_보다 우선
        std::env::set_var(j, "javis_val");
        assert_eq!(env_compat(p), Some("javis_val".to_string()));
        // CYS_(primary)가 최우선
        std::env::set_var(p, "cys_val");
        assert_eq!(env_compat(p), Some("cys_val".to_string()));
        // 빈 문자열은 미설정으로 간주 → 다음 폴백
        std::env::set_var(p, "");
        assert_eq!(env_compat(p), Some("javis_val".to_string()));
        for k in [p, j, a] {
            std::env::remove_var(k);
        }
    }

    #[test]
    fn env_compat_only_first_cys_token_is_rewritten() {
        // replacen(..,1)이 'CYS_'를 첫 1회만 치환 — primary에 CYS_가 없으면
        // 세 후보 키가 모두 primary와 동일(폴백 무의미)임을 박제.
        let only = "CYS_ZZONLYPRIMARY";
        let javis = "JAVIS_ZZONLYPRIMARY";
        std::env::remove_var(only);
        std::env::remove_var(javis);
        // primary에 CYS_가 없는 키: 폴백 키가 자기 자신과 같아져 primary만 본다
        let nocys = "PLAINKEY_ZZ";
        std::env::remove_var(nocys);
        assert_eq!(env_compat(nocys), None);
        std::env::set_var(nocys, "plain");
        assert_eq!(env_compat(nocys), Some("plain".to_string()));
        std::env::remove_var(nocys);
        // 첫 CYS_만 치환 — 'CYS_'가 값 중간에 또 나와도 1회만
        std::env::set_var(javis, "via_javis");
        assert_eq!(env_compat(only), Some("via_javis".to_string()));
        std::env::remove_var(javis);
    }

    #[test]
    fn claude_project_component_munges_path() {
        // 실측 munge 규칙: '/'와 특수문자 → '-', 영숫자·'-' 보존.
        assert_eq!(
            claude_project_component("/Users/user/Desktop/ProjX"),
            "-Users-user-Desktop-ProjX"
        );
        assert_eq!(claude_project_component("/tmp/a.b_c"), "-tmp-a-b-c");
    }

    #[test]
    fn resolve_claude_config_dir_is_deterministic_env_not_scan() {
        // (W1-2 핵심) config_dir 권위는 결정론 env 해소뿐 — discover 스캔(~/.claude*)을 원리적으로
        // 참조하지 않는다. CYS_ACCOUNT_DIR 설정 시 그 값 그대로, 미설정 시 $HOME/.cys/claude.
        let prev = std::env::var("CYS_ACCOUNT_DIR").ok();
        // (a) 명시 계정 dir → 그 절대경로 그대로 (foreign ~/.claude-* 존재 여부와 무관 = 스캔 안 함)
        std::env::set_var("CYS_ACCOUNT_DIR", "/tmp/zz-acct/.cys/claude");
        assert_eq!(resolve_claude_config_dir(), "/tmp/zz-acct/.cys/claude");
        // (b) 빈 문자열 = 미설정 취급 → 기본 $HOME/.cys/claude
        std::env::set_var("CYS_ACCOUNT_DIR", "");
        let def = resolve_claude_config_dir();
        assert!(def.ends_with("/.cys/claude"), "기본 해소: {def}");
        assert!(
            def.starts_with(&home_dir().to_string_lossy().into_owned()),
            "HOME 기반: {def}"
        );
        // (c) 미설정도 동일 기본
        std::env::remove_var("CYS_ACCOUNT_DIR");
        assert_eq!(resolve_claude_config_dir(), def);
        // 원복
        match prev {
            Some(v) => std::env::set_var("CYS_ACCOUNT_DIR", v),
            None => std::env::remove_var("CYS_ACCOUNT_DIR"),
        }
    }

    /// ★A9 패리티 핀 — 공유 코퍼스(src/testdata/mouse_report_corpus.json)를 소비해
    /// Rust 매처의 판정이 코퍼스 `pure` 와 전건 일치함을 단언한다. 같은 파일을 TS 테스트
    /// (ui/src/mousefilter.test.ts — W3)도 소비하므로, 이 테스트가 green 이면 TS↔Rust
    /// 이중 구현 드리프트가 구조적으로 불가능하다(R3 RISK 4-② 봉합).
    #[test]
    fn mouse_report_corpus_parity() {
        let raw = include_str!("testdata/mouse_report_corpus.json");
        let doc: serde_json::Value = serde_json::from_str(raw).expect("코퍼스는 유효 JSON");
        let cases = doc["cases"].as_array().expect("cases 배열");
        assert!(cases.len() >= 30, "코퍼스 축소 금지(4인코딩×휠/클릭/릴리스/하한/혼합/절단/paste)");
        for c in cases {
            let name = c["name"].as_str().unwrap_or("?");
            let bytes = c["bytes"].as_str().expect("bytes 문자열");
            let pure = c["pure"].as_bool().expect("pure 불리언");
            assert_eq!(
                mousereport::is_pure_mouse_report(bytes),
                pure,
                "코퍼스 케이스 '{name}' 판정 불일치 (bytes={bytes:?}, 기대 pure={pure})"
            );
        }
    }

    /// A9 verdict 세부 핀 — 코퍼스는 pure 만 고정하므로, 휠 방향·배칭 접기·상쇄는 여기서
    /// TS 의미론(ts:110-111)과 대조한다.
    #[test]
    fn mouse_report_verdict_semantics() {
        use mousereport::{classify_mouse_report, MouseVerdict};
        // 휠업 단독 → dir=-1, count=1.
        assert_eq!(
            classify_mouse_report("\u{1b}[<64;10;20M"),
            MouseVerdict::Wheel { dir: -1, count: 1 }
        );
        // 배칭(업2+다운1) → 순증감 -1.
        assert_eq!(
            classify_mouse_report("\u{1b}[<64;1;1M\u{1b}[<64;1;1M\u{1b}[<65;1;1M"),
            MouseVerdict::Wheel { dir: -1, count: 1 }
        );
        // 상쇄 → Drop(스크롤할 것 없음). 클릭·릴리스도 Drop.
        assert_eq!(
            classify_mouse_report("\u{1b}[<64;1;1M\u{1b}[<65;1;1M"),
            MouseVerdict::Drop
        );
        assert_eq!(classify_mouse_report("\u{1b}[<0;5;7m"), MouseVerdict::Drop);
        // X10 인코딩 휠업(b=96 → 64) — 오프셋 복원 경로.
        assert_eq!(
            classify_mouse_report("\u{1b}[M`*%"),
            MouseVerdict::Wheel { dir: -1, count: 1 }
        );
        // paste 래퍼는 classify 로도 Pass 이고, 술어로는 접두 규칙이 이중 봉인한다.
        assert_eq!(
            classify_mouse_report("\u{1b}[200~\u{1b}[<64;10;20M\u{1b}[201~"),
            MouseVerdict::Pass
        );
        assert!(!mousereport::is_pure_mouse_report("\u{1b}[200~\u{1b}[<64;10;20M\u{1b}[201~"));
    }

    /// ★B1 인식 표 박제 — 브리프가 열거한 자동 응답 **전 종류**가 단독으로도, 서로 연접해도
    /// 참이어야 한다. 하나라도 빠지면 그 시퀀스가 흐르는 순간 타이핑 가드가 3초 오염되어
    /// 노드 보고의 제출 Enter 가 거부된다(결함3 재발). 값은 실기에서 나오는 형태로 적었다.
    #[test]
    fn terminal_autoreply_recognizes_every_documented_response_shape() {
        use mousereport::is_pure_terminal_autoreply as pure;
        let shapes: [(&str, &str); 13] = [
            ("포커스 획득(1004)", "\u{1b}[I"),
            ("포커스 상실(1004)", "\u{1b}[O"),
            ("CPR(ESC[6n 응답)", "\u{1b}[24;80R"),
            ("DECXCPR 2파라미터", "\u{1b}[?24;80R"),
            ("DECXCPR 3파라미터(page)", "\u{1b}[?24;80;1R"),
            ("DA1", "\u{1b}[?62;1;6c"),
            ("DA2", "\u{1b}[>0;276;0c"),
            ("DA3", "\u{1b}P!|00000000\u{1b}\\"),
            ("XTVERSION", "\u{1b}P>|XTerm(370)\u{1b}\\"),
            ("DECRPM(모드 질의 응답)", "\u{1b}[?2004;1$y"),
            ("kitty 키보드 플래그", "\u{1b}[?1u"),
            ("OSC 11 배경색(BEL 종결)", "\u{1b}]11;rgb:1e1e/1e1e/1e1e\u{7}"),
            ("OSC 10 전경색(ST 종결)", "\u{1b}]10;rgb:ffff/ffff/ffff\u{1b}\\"),
        ];
        for (name, seq) in shapes {
            assert!(pure(seq), "{name} 미인식: {seq:?} — 이 시퀀스가 타이핑 가드를 오염시킨다");
        }
        // 연접(실기에서는 한 청크에 여러 응답이 함께 온다 — 클릭 직후 포커스+CPR 등).
        let joined: String = shapes.iter().map(|(_, s)| *s).collect();
        assert!(pure(&joined), "자동 응답 연접이 거짓 — 실기 청크는 대개 연접이다");
        assert!(
            pure("\u{1b}[I\u{1b}[24;80R\u{1b}[O"),
            "포커스+CPR+포커스 연접(가장 흔한 실기 조합)이 거짓"
        );
        // OSC 12(커서색)도 코드 표에 있다 — 10/11 만 통과하는 반쪽 구현 방지.
        assert!(pure("\u{1b}]12;rgb:8888/8888/8888\u{7}"));
    }

    /// ★B1 오면제 방어 박제 — 위험한 방향은 오폐기가 아니라 **오면제**다(사람 입력을 기계로
    /// 오인해 가드를 안 켜면, 사람의 미완성 입력에 원격 Return 이 꽂힌다). 혼합·절단·paste
    /// 래퍼·빈 문자열·평문은 전부 거짓이어야 한다.
    #[test]
    fn terminal_autoreply_rejects_mixed_truncated_paste_and_plain_text() {
        use mousereport::is_pure_terminal_autoreply as pure;
        for (why, bad) in [
            ("빈 문자열", ""),
            ("평문", "hello"),
            ("자동응답+사람글자 혼합(뒤)", "\u{1b}[Ix"),
            ("사람글자+자동응답 혼합(앞)", "x\u{1b}[I"),
            ("연접 사이에 사람글자", "\u{1b}[I q \u{1b}[O"),
            ("절단 CSI", "\u{1b}[24;80"),
            ("절단 포커스(ESC[ 만)", "\u{1b}["),
            ("ESC 단독", "\u{1b}"),
            ("절단 DCS(ST 없음)", "\u{1b}P>|XTerm(370)"),
            ("절단 OSC(종결자 없음)", "\u{1b}]11;rgb:1e1e/1e1e/1e1e"),
            ("빈 본문 OSC", "\u{1b}]11;\u{7}"),
            ("빈 본문 DCS", "\u{1b}P>|\u{1b}\\"),
            ("DA3 본문이 16진이 아님", "\u{1b}P!|zz\u{1b}\\"),
            ("허용 밖 OSC 코드(4=팔레트)", "\u{1b}]4;1;rgb:0/0/0\u{7}"),
            ("CPR 파라미터 1개", "\u{1b}[24R"),
            ("DECRPM 파라미터 1개", "\u{1b}[?2004$y"),
            ("kitty 플래그 파라미터 2개", "\u{1b}[?1;2u"),
            ("빈 파라미터", "\u{1b}[?;c"),
            ("종결자 오염(CSI m)", "\u{1b}[24;80m"),
            ("paste 래퍼 안의 자동 응답", "\u{1b}[200~\u{1b}[I\u{1b}[201~"),
            ("paste 개시 접두 단독", "\u{1b}[200~"),
        ] {
            assert!(!pure(bad), "{why} 가 자동 응답으로 오면제됐다: {bad:?}");
        }
        // 개행·CR 은 절대 자동 응답이 아니다 — 이게 참이 되면 제출 Enter 자체가 면제된다.
        for cr in ["\r", "\n", "\r\n", "\u{1b}[I\r"] {
            assert!(!pure(cr), "개행/CR 이 자동 응답으로 판정됐다: {cr:?}");
        }
    }

    /// ★ADD-EMPTYDRAFT(0.15.2) E1 — more terminal REPORTS that put no character in a composer: the colour-scheme report (DEC mode
    /// 2031, sent on a theme change), the DSR "OK" reply, the XTWINOPS size reports and the DECRQSS reply. Counted as human input
    /// they left a "draft" on an empty composer that blocked delivery and context cycles.
    #[test]
    fn terminal_autoreply_recognizes_theme_status_window_and_decrqss_reports() {
        use mousereport::is_pure_terminal_autoreply as pure;
        let shapes: [(&str, &str); 7] = [
            ("colour scheme report, dark", "\u{1b}[?997;1n"),
            ("colour scheme report, light", "\u{1b}[?997;2n"),
            ("DSR OK", "\u{1b}[0n"),
            ("XTWINOPS text area size in cells", "\u{1b}[8;24;80t"),
            ("XTWINOPS text area size in pixels", "\u{1b}[4;600;800t"),
            ("XTWINOPS cell size", "\u{1b}[6;16;8t"),
            ("DECRQSS reply", "\u{1b}P1$r0m\u{1b}\\"),
        ];
        for (name, seq) in shapes {
            assert!(pure(seq), "{name} not recognised: {seq:?}");
        }
        assert!(pure("\u{1b}[O\u{1b}[?997;1n\u{1b}[I"), "focus + colour scheme + focus in one chunk");
        for (why, bad) in [
            ("unknown colour scheme value", "\u{1b}[?997;3n"),
            ("another private DSR", "\u{1b}[?996;1n"),
            ("DSR query, not a reply", "\u{1b}[5n"),
            ("unknown window operation", "\u{1b}[9;1;1t"),
            ("window report with two parameters", "\u{1b}[8;24t"),
            ("window report followed by text", "\u{1b}[8;24;80tx"),
            ("truncated DECRQSS", "\u{1b}P1$r0m"),
            ("DCS with another prefix", "\u{1b}P2$r0m\u{1b}\\"),
            ("arrow key", "\u{1b}[A"),
            ("delete key", "\u{1b}[3~"),
        ] {
            assert!(!pure(bad), "{why} wrongly exempted: {bad:?}");
        }
    }

    /// ★B1 상위 집합 계약 박제 — 새 술어는 A9(마우스 면제)를 **줄이지 않는다**. 공유 코퍼스의
    /// `pure=true` 케이스는 전부 자동 응답으로도 참이어야 하고, `pure=false` 인 paste 래퍼는
    /// 양쪽 다 거짓이어야 한다(A9 규약 유지). 이 핀이 없으면 B1 이 A9 면제를 조용히 좁힐 수 있다.
    #[test]
    fn terminal_autoreply_is_superset_of_pure_mouse_report() {
        let raw = include_str!("testdata/mouse_report_corpus.json");
        let doc: serde_json::Value = serde_json::from_str(raw).expect("코퍼스는 유효 JSON");
        let cases = doc["cases"].as_array().expect("cases 배열");
        let mut pure_seen = 0usize;
        for c in cases {
            let name = c["name"].as_str().unwrap_or("?");
            let bytes = c["bytes"].as_str().expect("bytes 문자열");
            if c["pure"].as_bool().expect("pure 불리언") {
                pure_seen += 1;
                assert!(
                    mousereport::is_pure_terminal_autoreply(bytes),
                    "코퍼스 '{name}' 는 순수 마우스 보고인데 자동 응답 술어가 거짓이다 \
                     (A9 면제 축소 — bytes={bytes:?})"
                );
            }
        }
        assert!(pure_seen >= 10, "코퍼스의 pure 케이스가 너무 적다({pure_seen}) — 상위집합 검증이 공허해진다");
        // paste 래퍼는 두 술어 모두 거짓(A9 명문 규약).
        let wrapped = "\u{1b}[200~\u{1b}[<64;10;20M\u{1b}[201~";
        assert!(!mousereport::is_pure_mouse_report(wrapped));
        assert!(!mousereport::is_pure_terminal_autoreply(wrapped));
    }

    /// ★D5 회귀 핀(--lib 상주 — cys.rs 테스트 모듈은 CI 0회 실행이라 여기 둔다):
    /// ① 사용자 "0"(fullscreen 되살리기) 이 있으면 최종 산출에 "1" 이 **절대 미출현**
    ///    (append+sort 뒤집기 함정 봉인)
    /// ② 게이트 참 ∧ claude 면 기본 "1" 삽입 ③ 게이트 거짓(리눅스 등)·타 에이전트는 미삽입.
    ///
    /// ★2026-08-17 강등 개정(의미가 바뀐 핀): Windows 는 이제 **기본 미주입 · 옵트인 시에만
    /// 주입**이다(근거·승격 절차는 `d5_gate_for_os` doc — 앵커 ④ · 실기 스모크 B-5 미수행).
    /// 그래서 ④ 가 고정하는 것은 OS 축 하나가 아니라 **OS × 옵트인 2축 매트릭스**다
    /// (⑤ 는 그 결론을 산출물 모양으로 되비출 뿐이다 — 아래 '⑤ 의 지위'):
    ///   macos → 주입 · windows∧미옵트인 → **미주입** · windows∧옵트인 → 주입 ·
    ///   windows∧옵트인∧사용자 "0" → **여전히 "0"** · 그 외 OS → 미주입.
    /// 이 다섯 행이 함께 있어야 '기본 off' 와 '옵트인이 실제로 동작함'이 **동시에** 지켜진다 —
    /// 어느 한쪽만 있으면 스위치가 죽은 채(항상 false) 또는 강등이 무효화된 채(항상 true)
    /// 초록이 된다.
    ///
    /// ★①~③ 은 '게이트 bool 이 주어졌을 때의 삽입 규칙'만 본다(OS·옵트인 무지). 그래서
    /// 이들만으로는 'Windows 가 대상인가'를 한 글자도 증명하지 못한다 — 그 구멍을 메우는 것은
    /// **④ 하나**다(순수 매핑표를 세 OS × 옵트인 2축으로 직접 조회한다).
    ///
    /// ★⑤ 의 지위(정직 — 2026-08-17 적대검증 2R 의 과장 지적을 반영해 문안을 낮췄다):
    /// ⑤ 는 ④ 의 결론을 **산출물 형태로 재확인**할 뿐이고 **독립 판별력이 없다**. 실패 집합이
    /// ④ ∧ ①②③ 에 완전히 포함되기 때문이다 — 예로 ⑤-b 는 `d5_gate_for_os("windows", false)`
    /// 가 참이 되거나(그러면 ④-b 가 **먼저** 깨진다) 코어가 gated=false 에서 삽입해야만
    /// (그러면 ③-a 가 먼저 깨진다) 실패한다. 두 순수 함수를 테스트 안에서 합성할 뿐
    /// **프로덕션 배선을 지나지 않기** 때문이며, 실제 배선을 보는 것은 ⑥ 하나다.
    /// 그럼에도 남겨 둔 이유는 문서 가치다: 'mac=주입 · win 기본=미주입 · win 옵트인=주입 ·
    /// 사용자 "0" 불가침' 네 행이 **최종 산출물 모양으로** 한자리에 보인다.
    /// 이 문단을 '판별력의 소재지' 로 되돌려 쓰지 마라 — 그 형태의 과장이 바로 이 저장소가
    /// 직전 라운드에 '가짜 핀'으로 규탄한 것이다(다만 ⑤ 는 중복일 뿐 거짓 초록은 만들지 않는다).
    /// 게이트 값을 리터럴이 아니라 `d5_gate_for_os(...)` 로 먹이는 형식은 유지하라(종전 개정판은
    /// `..., true)` 리터럴이라 ②와 **문자 그대로 동치**여서, 문서 가치조차 없었다).
    #[test]
    fn claude_alt_screen_env_injection_pins() {
        let k = ENV_CLAUDE_NO_ALT_SCREEN;
        // ① 사용자 "0" 불가침 — mac 게이트가 참이어도 덮지 않는다.
        let mut with_zero = vec![
            ("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string()),
            (k.to_string(), "0".to_string()),
        ];
        inject_claude_alt_screen_default_for(&mut with_zero, "claude", true);
        let vals: Vec<&str> = with_zero.iter().filter(|(key, _)| key == k).map(|(_, v)| v.as_str()).collect();
        assert_eq!(vals, ["0"], "사용자 '0' 이 유지되고 '1' 은 미출현이어야 한다: {with_zero:?}");
        // ② 게이트 참(mac) ∧ claude ∧ 키 부재 → "1" 삽입(기존 쌍 순서 불변 — 재정렬 금지 계약).
        let mut absent = vec![("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string())];
        inject_claude_alt_screen_default_for(&mut absent, "claude", true);
        assert_eq!(absent[0].0, "CLAUDE_CONFIG_DIR", "기존 쌍 순서 불변(재정렬 금지)");
        assert_eq!(
            absent.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()),
            Some("1"),
            "게이트 참 + claude 는 기본 '1' 이 삽입돼야 한다: {absent:?}"
        );
        // ③-a 게이트 거짓(리눅스 등 비대상 OS)은 미삽입 — 순수 코어의 OS-게이트 계약.
        let mut ungated = vec![("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string())];
        inject_claude_alt_screen_default_for(&mut ungated, "claude", false);
        assert!(
            ungated.iter().all(|(key, _)| key != k),
            "게이트 거짓이면 미삽입: {ungated:?}"
        );
        // ③-b 타 에이전트(codex 등)는 게이트가 참이어도 미삽입.
        let mut codex: Vec<(String, String)> = Vec::new();
        inject_claude_alt_screen_default_for(&mut codex, "codex", true);
        assert!(codex.is_empty(), "타 에이전트는 미삽입: {codex:?}");
        // ④ ★OS × 옵트인 매핑표 — **이 테스트의 유일한 판별력 소재지**. `cfg!` 가 아니라 순수
        //    문자열 함수라서 mac 호스트에서도 windows·linux 행을 함께 조회한다.
        //    ④-a macOS 는 옵트인과 **무관하게** 주입 대상(강등은 Windows 축만 건드렸다 —
        //         mac 회귀 0 이 강등 결정의 전제였다).
        assert!(d5_gate_for_os("macos", false), "macOS 는 옵트인 없이도 D5 주입 대상(기본)");
        assert!(d5_gate_for_os("macos", true), "macOS 는 옵트인 여부와 무관하게 주입 대상");
        //    ④-b ★강등 핀: windows ∧ 옵트인 없음 → **비대상**. 누가 `"windows" => true` 로
        //         승격하면(= 실기 스모크 B-5 없이 기본 on 복귀) 이 줄이 **mac CI 에서 깨진다**.
        //         승격은 이 줄을 함께 뒤집는 의도적 행위여야 한다(`d5_gate_for_os` doc 의 승격 절차).
        assert!(
            !d5_gate_for_os("windows", false),
            "Windows 는 옵트인 없이는 비대상이어야 한다(2026-08-17 강등 — 앵커 ④ · 실기 B-5 미수행)"
        );
        //    ④-c ★스위치 생존 핀: windows ∧ 옵트인 → 대상. 누가 `"windows" => false` 로
        //         적으면(= 스위치가 죽은 채 초록) 여기서 깨진다.
        assert!(d5_gate_for_os("windows", true), "Windows 는 옵트인하면 주입 대상이어야 한다");
        assert!(!d5_gate_for_os("linux", false), "linux 는 비대상");
        assert!(!d5_gate_for_os("linux", true), "linux 는 옵트인해도 비대상(스위치는 Windows 전용)");
        assert!(!d5_gate_for_os("freebsd", true), "미지 OS 는 비대상(기본 거짓)");
        //    ④-d ★문서 결합 핀: 옵트인 채널 이름은 사용자 표면이다. 코드에서 이름을 바꾸면
        //         USER-MANUAL env 표·릴리스 노트·cys.rs 의 Windows 힌트 문안이 **한꺼번에**
        //         거짓이 된다 — 그 세 곳을 함께 고치라는 실패 메시지를 남긴다.
        assert_eq!(
            (D5_WIN_OPT_IN_ENV, D5_WIN_OPT_IN_FILE),
            ("CYS_WIN_NO_ALT_SCREEN", ".cys/win-no-alt-screen"),
            "옵트인 채널 이름을 바꿨다면 USER-MANUAL env 표 · v0.14.16 릴리스 노트 · \
             src/bin/cys.rs 의 alt_screen_notice Windows 힌트 문안을 함께 고쳐라"
        );
        // ⑤ 합성 재확인(**독립 판별력 없음** — 위 doc 의 '⑤ 의 지위' 참조): 게이트를 리터럴이
        //    아니라 매핑표에서 뽑아 코어에 먹여, ④ 의 결론을 최종 산출물 모양으로 한자리에
        //    보인다. 여기가 깨지면 ④ 나 ①②③ 이 **먼저** 깨진다.
        //    ⑤-a windows ∧ **옵트인** ∧ claude ∧ 키 부재 → 삽입.
        let mut win = vec![("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string())];
        inject_claude_alt_screen_default_for(&mut win, "claude", d5_gate_for_os("windows", true));
        assert_eq!(
            win.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()),
            Some("1"),
            "windows 는 옵트인하면 '1' 이 삽입돼야 한다: {win:?}"
        );
        //    ⑤-b 강등 재확인(산출물 쪽): windows ∧ 옵트인 없음 → 산출물에 키 자체가 없다.
        //         ④-b 가 게이트 값을, 여기가 그 값에서 나오는 **산출물 모양**을 보인다
        //         (같은 실패 집합 — 프로덕션 배선을 보는 것은 ⑥ 이다).
        let mut win_default = vec![("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string())];
        inject_claude_alt_screen_default_for(
            &mut win_default,
            "claude",
            d5_gate_for_os("windows", false),
        );
        assert!(
            win_default.iter().all(|(key, _)| key != k),
            "windows 기본(미옵트인)은 미삽입이어야 한다 — 강등 전 출고본과 동일: {win_default:?}"
        );
        //    ⑤-c windows ∧ 옵트인 ∧ 사용자 값 "0" → **여전히 "0"**. 게이트를 어떻게 흔들어도
        //        '키 부재 시에만 append' 불가침 계약은 한 치도 약해지지 않는다.
        let mut win_zero = vec![
            ("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string()),
            (k.to_string(), "0".to_string()),
        ];
        inject_claude_alt_screen_default_for(
            &mut win_zero,
            "claude",
            d5_gate_for_os("windows", true),
        );
        let win_vals: Vec<&str> =
            win_zero.iter().filter(|(key, _)| key == k).map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            win_vals, ["0"],
            "windows 옵트인이라도 사용자 '0' 은 불가침이어야 한다('1' 미출현): {win_zero:?}"
        );
        //    ⑤-d linux 를 매핑표에서 뽑아 먹이면 미삽입 — ③-a(리터럴 false)와 달리 **OS 이름이
        //        게이트 거짓으로 이어지는 배선**까지 함께 본다.
        let mut linux = vec![("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string())];
        inject_claude_alt_screen_default_for(&mut linux, "claude", d5_gate_for_os("linux", true));
        assert!(linux.iter().all(|(key, _)| key != k), "linux 는 미삽입: {linux:?}");
        // ⑥ 래퍼 배선 스모크 — 공개 래퍼가 `d5_gate_for_os(consts::OS, d5_win_opt_in())` 로
        //    라우팅되는지를 핀으로 박는다. 좌변은 래퍼의 **실제 산출물**, 우변은 같은 입력을
        //    **독립 재계산**한 값이다(리터럴 하드코딩이면 어긋난다).
        //    ★강등이 이 핀의 감시력을 **키웠다**(종전 doc 의 정직한 한계 고지가 부분 해소됐다):
        //      종전에는 `--lib` 을 도는 레인(mac·Windows) 둘 다 게이트가 참이라 래퍼의 세 번째
        //      인자를 `true` 로 하드코딩해도 어느 레인에서도 죽지 않았다. 이제 **Windows 러너는
        //      옵트인이 없어 게이트가 거짓**이므로(러너 홈에 `~/.cys/win-no-alt-screen` 도
        //      `CYS_WIN_NO_ALT_SCREEN` 도 없다), 그 하드코딩은 release.yml 의
        //      `cargo test --lib claude_alt_screen` Windows 스텝에서 빨개진다.
        //    ★남은 한계(정직): 여전히 **현재 빌드 OS 한 행**만 본다. 나머지 행은 ④ 가 지킨다.
        let mut wrapped: Vec<(String, String)> = Vec::new();
        inject_claude_alt_screen_default(&mut wrapped, "claude");
        assert_eq!(
            wrapped.iter().any(|(key, _)| key == k),
            d5_gate_for_os(std::env::consts::OS, d5_win_opt_in()),
            "래퍼는 d5_gate_for_os(consts::OS, d5_win_opt_in()) 로 라우팅돼야 한다"
        );
        // ⑦ consts::OS ↔ cfg! 동치 — 옵트인 축을 **상수로 고정**해 두 표현을 대조한다.
        //    (옵트인을 참으로 고정하면 매핑은 정확히 mac ∨ windows, 거짓으로 고정하면 mac 단독.)
        assert_eq!(
            d5_gate_for_os(std::env::consts::OS, true),
            cfg!(target_os = "macos") || cfg!(windows),
            "옵트인 참 고정 시 매핑은 cfg!(macos) ∨ cfg!(windows) 와 일치해야 한다"
        );
        assert_eq!(
            d5_gate_for_os(std::env::consts::OS, false),
            cfg!(target_os = "macos"),
            "옵트인 거짓 고정 시 매핑은 cfg!(macos) 단독이어야 한다(Windows 기본 미주입)"
        );
    }

    /// ★D5 옵트인 **판독기** 핀(2026-08-17 적대검증 2R minor 수리 — 강등 안전 사슬의 유일한
    /// 미핀 고리였다).
    ///
    /// 종전 실측: 게이트 매핑(위 ④)·삽입 재확인(⑤)·래퍼 라우팅(⑥)은 모두 고정돼 있었으나
    /// '**런타임 기본값이 거짓인가**'를 단언하는 테스트가 저장소 전체에 0건이었다. 그래서
    /// `d5_win_opt_in` 의 판정이 참으로 퇴행하면 Windows 가 기본 on 으로 되돌아가
    /// **앵커 ④(전 pane 사망)가 재무장**되는데도 어느 레인도 빨개지지 않았다:
    ///   · mac 레인 — 게이트가 옵트인과 무관하게 참이라 전건 초록.
    ///   · Windows `cargo test --lib claude_alt_screen` 레인 — 위 ⑥ 은 좌·우변이 **같은 판독기를
    ///     재호출**하므로 둘이 함께 참이 되어 여전히 초록(판독기에 대한 판별력 0).
    ///   · windows-health 의 `#[cfg(windows)]` 블록 — 게이트를 `d5_gate_for_os("windows", …)` 로
    ///     명시 주입해 판독기를 **의도적으로 우회**한다.
    /// 그래서 판정 규약을 순수 함수(`d5_win_opt_in_from`)로 떼어 여기서 직접 못박는다.
    ///
    /// ★이름에 `claude_alt_screen` 을 넣은 것은 **의도**다: Windows 레인은 전체가 아니라
    /// `cargo test --lib claude_alt_screen` **필터**로 돈다(release.yml 태그 레인 ·
    /// windows-health 는 `factory_reset::`/`d5_env_injection`). 이 축이 실제로 문제가 되는 OS 의
    /// 레인에서 함께 돌게 하려면 이름이 그 필터에 걸려야 한다 — 개명 시 그 사실을 확인하라.
    #[test]
    fn claude_alt_screen_win_opt_in_reader_pins() {
        // ① ★기본값 핀 — 두 채널 모두 없으면 **거짓**. 이 한 줄이 '강등이 살아 있는가'다.
        assert!(
            !d5_win_opt_in_from(None, false),
            "옵트인 채널이 하나도 없으면 판독은 거짓이어야 한다(Windows 기본 미주입 — 앵커 ④)"
        );
        // ② env 채널은 정확히 "1" 만 참(형제 게이트와 동형 · 느슨한 truthy 금지).
        assert!(d5_win_opt_in_from(Some("1"), false), "CYS_WIN_NO_ALT_SCREEN=1 은 옵트인");
        assert!(!d5_win_opt_in_from(Some("0"), false), "\"0\" 은 옵트인이 아니다");
        assert!(!d5_win_opt_in_from(Some("true"), false), "\"1\" 이외 값은 옵트인이 아니다");
        assert!(!d5_win_opt_in_from(Some(""), false), "빈 값은 옵트인이 아니다");
        // ③ 파일 채널은 단독으로 참 — Windows 정본 안내가 파일인 이유(setx 는 이미 뜬 GUI
        //    계보에 반영되지 않는다)는 `d5_win_opt_in` doc 참조.
        assert!(d5_win_opt_in_from(None, true), "~/.cys/win-no-alt-screen 존재만으로 옵트인");
        // ④ 두 채널은 OR — 파일이 있으면 env 가 "0" 이어도 참이다. env 로 **끄는** 극성은 이
        //    스위치가 아니라 승격 후의 `CYS_WIN_ALT_SCREEN_OFF` 몫이다(`d5_gate_for_os` doc).
        assert!(d5_win_opt_in_from(Some("0"), true), "두 채널은 OR — 파일이 있으면 참");
        // ⑤ 래퍼 배선 스모크 — 부작용 판독을 테스트가 **독립 재현**해 순수 코어에 먹인 값과
        //    래퍼 산출물이 일치해야 한다.
        //    ★판별력의 한계(정직): '읽는 위치'(env 이름·파일 경로)는 래퍼와 테스트가 같은
        //    상수를 공유하므로 이 줄이 아니라 ④-d(문서 결합 핀)가 지킨다. 여기서 잡는 것은
        //    래퍼의 **하드코딩·극성 반전**이다 — 옵트인이 없는 러너·개발기에서
        //    `fn d5_win_opt_in() -> bool { true }` 나 `!d5_win_opt_in_from(...)` 은 즉시 빨개진다.
        let env_now = std::env::var(D5_WIN_OPT_IN_ENV).ok();
        let file_now = home_dir().join(D5_WIN_OPT_IN_FILE).exists();
        assert_eq!(
            d5_win_opt_in(),
            d5_win_opt_in_from(env_now.as_deref(), file_now),
            "d5_win_opt_in 은 (env {D5_WIN_OPT_IN_ENV}, ~/{D5_WIN_OPT_IN_FILE} 존재)를 \
             d5_win_opt_in_from 에 먹이는 얇은 래퍼여야 한다"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// ★U-7 · 자식 스폰 규약 소스 핀 + 실동작 검증
// ════════════════════════════════════════════════════════════════════════════
#[cfg(test)]
mod spawn_policy_tests {
    use super::{ChildLifetime, SpawnPolicy, ENV_NO_AUTOSTART, NO_AUTOSTART_ON};

    /// `#[cfg(test)]` 가 붙은 **항목만** 걷어낸 프로덕션 슬라이스. cys.rs 처럼 파일 중간에
    /// 인라인 테스트 모듈이 끼어 있는 파일이 있어서 "첫 `#[cfg(test)]` 앞까지" 방식은 쓸 수
    /// 없다(그 방식이면 cys.rs 의 프로덕션 12,000줄이 스캔에서 통째로 빠진다).
    ///
    /// ★[D 수리 · 2026-08-24] 종전 구현은 `#[cfg(test)]` 를 만나면 **열 0 의 `}`** 가 나올
    /// 때까지 무조건 버렸다. 그 항목이 블록이 **아니면**(단일 줄 `static`/`const`/`use`)
    /// 다음 col-0 `}` 는 한참 아래 다른 항목의 것이고, 그 사이 프로덕션이 **임의 분량 통째로**
    /// 사라진 채 핀은 조용히 초록이 된다(계측기 무효화). 실측 절단량: cys.rs 18,113→12,955줄 ·
    /// governance.rs 8,152→4,096줄. 지금은 **항목 단위로 분류**한다 —
    /// 블록(`… {`)이면 col-0 `}` 까지, 비블록(`… ;`)이면 그 항목만, 분류 불가면 **hard fail**.
    /// 조용한 소실은 구조적으로 불가능해졌고, 남은 실패는 전부 큰 소리로 난다.
    fn production_slice(src: &str) -> String {
        production_slice_checked(src).unwrap_or_else(|e| panic!("{e}"))
    }

    /// `production_slice` 의 판정부 — 실패를 `Err` 로 돌려준다(자기검증 테스트가 hard fail
    /// 축을 **직접 겨눌 수 있게**. 패닉만 있으면 검체가 그 경로를 재현할 수 없다).
    fn production_slice_checked(src: &str) -> Result<String, String> {
        /// `#[cfg(test)]` 항목 머리를 몇 줄까지 따라갈 것인가(다중 줄 시그니처 대비).
        const HEAD_SCAN_LIMIT: usize = 40;
        let lines: Vec<&str> = src.lines().collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0usize;
        while i < lines.len() {
            if lines[i] != "#[cfg(test)]" {
                out.push_str(lines[i]);
                out.push('\n');
                i += 1;
                continue;
            }
            // `#[cfg(test)]` 와 항목 머리 사이의 속성·주석·빈 줄은 그 항목의 일부다.
            let mut j = i + 1;
            while j < lines.len() {
                let t = lines[j].trim_start();
                if t.is_empty() || t.starts_with('#') || t.starts_with("//") {
                    j += 1;
                } else {
                    break;
                }
            }
            if j >= lines.len() {
                return Err("`#[cfg(test)]` 뒤에 항목이 없다(파일 절단 · 핀 무력화)".into());
            }
            // 항목 머리는 여러 줄일 수 있다(다중 줄 fn 시그니처). 먼저 만나는 종결이
            // `{` 면 블록 항목, `;` 면 비블록 항목이다.
            let mut h = j;
            let limit = (j + HEAD_SCAN_LIMIT).min(lines.len());
            while h < limit {
                let t = lines[h].trim_end();
                if t.ends_with('{') {
                    // 블록 항목 — 이 저장소 관례상 열 0 의 `}` 가 닫는다.
                    let mut k = h + 1;
                    while k < lines.len() && lines[k] != "}" {
                        k += 1;
                    }
                    if k >= lines.len() {
                        return Err(format!(
                            "`#[cfg(test)]` 블록(`{}`)을 닫는 열 0 의 `}}` 가 없다 — \
                             파일 끝까지 삼켰다",
                            lines[j].trim()
                        ));
                    }
                    j = k + 1;
                    break;
                }
                if t.ends_with(';') {
                    // 블록이 **아닌** 단일 항목(static/const/use/type) — 그 항목만 버린다.
                    j = h + 1;
                    break;
                }
                h += 1;
            }
            if h >= limit {
                return Err(format!(
                    "분류 불가한 `#[cfg(test)]` 항목 머리(`{}`) — 블록(`{{`)도 단일 항목(`;`)도 \
                     아니다. 종전처럼 열 0 의 `}}` 까지 통째로 버리면 그 사이 프로덕션이 \
                     **조용히** 사라지므로, 분류 불가는 통과가 아니라 실패다.",
                    lines[j].trim()
                ));
            }
            i = j;
        }
        Ok(out)
    }

    /// production_slice 자기 검증(계측 타당성 ①) — 이 도구가 실제로 테스트만 걷어내고
    /// 프로덕션은 남기는지 확인한다. 걷어내기가 과하면(=프로덕션까지 삭제) 아래 핀이
    /// **아무것도 안 보고 초록**이 되어 버린다. 그래서 도구부터 검체를 건다.
    #[test]
    fn production_slice_keeps_production_drops_tests() {
        let sample = "fn keep_me() {}\n#[cfg(test)]\nmod t {\n    fn drop_me() {}\n}\nfn keep2() {}\n";
        let p = production_slice(sample);
        assert!(p.contains("keep_me"), "프로덕션이 삭제됐다: {p}");
        assert!(p.contains("keep2"), "테스트 모듈 뒤 프로덕션이 삭제됐다: {p}");
        assert!(!p.contains("drop_me"), "테스트 모듈이 남았다: {p}");
        // ★[D 축] **블록이 아닌** `#[cfg(test)]` 항목(단일 줄 `static`/`const`/`use`).
        //   종전 구현은 `#[cfg(test)]` 를 보면 무조건 열 0 의 `}` 까지 버렸다 — 그 항목이
        //   블록이 아니면 다음 col-0 `}` 는 **저 아래 다른 항목**의 것이고, 그 사이 프로덕션이
        //   임의 분량 통째로 사라진다(핀이 빈 슬라이스를 보고 조용히 초록 = 계측기 무효화).
        //   실측 절단량: cys.rs 18,113→12,955줄 · governance.rs 8,152→4,096줄 규모.
        let nonblock = "fn keep_me() {}\n#[cfg(test)]\nstatic DROP_ME: u32 = 1;\n\
                        fn keep_after() {}\nmod z {\n    fn inner() {}\n}\nfn keep_last() {}\n";
        let np = production_slice(nonblock);
        assert!(!np.contains("DROP_ME"), "테스트 전용 단일 항목이 남았다: {np}");
        assert!(
            np.contains("keep_after"),
            "블록이 아닌 `#[cfg(test)]` 항목 뒤의 프로덕션이 통째로 사라졌다 — \
             이 절단은 무음이라 핀 전체가 헛돈다: {np}"
        );
        assert!(np.contains("fn inner"), "절단이 다음 블록까지 삼켰다: {np}");
        assert!(np.contains("keep_last"), "절단이 파일 끝까지 번졌다: {np}");
        // 실물에도 걸어 둔다 — 이 파일들의 프로덕션 앵커가 사라지면 핀이 헛도는 것이다.
        let cys = production_slice(include_str!("bin/cys.rs"));
        assert!(
            cys.contains("fn spawn_detached_daemon"),
            "cys.rs 프로덕션 앵커(spawn_detached_daemon) 소실 — 핀이 빈 문자열을 보고 있다"
        );
        assert!(
            cys.contains("fn run_scoped"),
            "cys.rs 프로덕션 앵커(run_scoped) 소실"
        );
        let ch = production_slice(include_str!("bin/cysd/channels.rs"));
        assert!(ch.contains("fn spawn_bridge"), "channels.rs 프로덕션 앵커 소실");
        let sc = production_slice(include_str!("bin/cysd/schedule.rs"));
        assert!(sc.contains("fn launch_via_cli"), "schedule.rs 프로덕션 앵커 소실");
    }

    /// 스폰 규약 스캔 대상 = **`src/**/*.rs` 전량**(테스트 시점 수집 · 화이트리스트 폐기).
    ///
    /// ★(N4 · 2026-08-24) 종전엔 24파일 목록이었는데 바로 이 자리의 주석은 "스캔 비용이 0
    /// 이므로 **전량으로 잠근다**(화이트리스트 관리 자체가 결함원이다)" 라고 적고 있었다 —
    /// **주석과 코드가 어긋나 있었고**, 그 진단이 옳았음을 트리의 실물이 증명했다:
    /// `src/factory_reset.rs` 의 창 은폐 헬퍼가 프로덕션이면서 목록 **밖**이라, U-7 이 주장한
    /// "단일 정의처" 는 그 파일에 대해 검체로 거짓이었다(N4 가 그것을 등급 위임으로 편입했다).
    /// 목록을 없애면 **다음 결손이 목록 밖에 생길 자리**도 없다.
    ///
    /// 수집이 `include_str!` 이 아니라 파일시스템 순회인 이유: `include_str!` 은 경로를
    /// 리터럴로 요구하므로 어떤 형태로든 손으로 관리하는 목록이 남는다(= 같은 결함원).
    /// 수집기가 눈이 머는 경로는 [`spawn_scan_collects_the_whole_src_tree`] 가 막는다.
    fn spawn_scan_files() -> Vec<(String, String)> {
        rs_files_under("src")
    }

    /// 매니페스트 기준 `rel_dir` 아래 `*.rs` 전량(상대경로 `/` 구분 · 정렬). `spawn_scan_files`
    /// 의 수집기를 그대로 일반화했다 — U5 census 가 `src-tauri/src`(cys-app)까지 같은 규율로 모은다.
    fn rs_files_under(rel_dir: &str) -> Vec<(String, String)> {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let mut out: Vec<(String, String)> = Vec::new();
        let mut stack = vec![std::path::Path::new(manifest).join(rel_dir)];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| {
                panic!("스캔 대상 디렉터리를 읽지 못했다 {}: {e}", dir.display())
            });
            for entry in entries {
                let path = entry.expect("디렉터리 항목 읽기 실패").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                let body = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("소스를 읽지 못했다 {}: {e}", path.display()));
                let rel = path
                    .strip_prefix(manifest)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                out.push((rel, body));
            }
        }
        out.sort();
        out
    }

    /// 계측 타당성 — 수집기가 **정말로 전량**을 집는가(빈·반쪽 목록으로 조용히 초록이 되는
    /// 길을 막는다. 이 저장소가 반복해 맞은 형태다).
    #[test]
    fn spawn_scan_collects_the_whole_src_tree() {
        let files = spawn_scan_files();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert!(files.len() >= 40, "수집 {}건 — 전량이 아니다", files.len());
        for must in [
            "src/lib.rs",
            "src/bin/cys.rs",
            "src/bin/cysd/governance.rs",
            "src/bin/cysd/state.rs",
            // ★종전 화이트리스트 **밖**이던 파일들 — 이 셋이 없으면 '전량화' 는 말뿐이다.
            "src/factory_reset.rs",
            "src/pack.rs",
            "src/bin/cysd/boot_supervisor.rs",
        ] {
            assert!(names.contains(&must), "{must} 를 수집하지 못했다: {names:?}");
        }
        // 수집물이 **실물 소스**다(빈 문자열을 스캔하며 초록이 되는 경로 차단).
        let (_, lib) = files
            .iter()
            .find(|(n, _)| n == "src/lib.rs")
            .expect("lib.rs 를 못 찾았다");
        assert!(
            lib.contains("pub trait SpawnPolicy"),
            "수집물이 실제 소스가 아니다 — 스캔이 허공을 보고 있다"
        );
        // 중복 0 — 같은 파일을 두 번 세면 개수 기반 판정이 흔들린다.
        let mut uniq = names.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), names.len(), "수집에 중복이 있다");
    }

    /// 규약의 **유일한 정의처**. `pre_exec`/`creation_flags` 원시 호출이 허용되는 단 하나의
    /// 파일이고, 그 사실(=한 곳에 모여 있다) 자체가 U-7 규약의 내용이다.
    /// 면제는 [`no_bypass_child_separation_in_production`] 이 **근거까지 기계로 확인**한다.
    const SPAWN_DEFINITION_SITE: &str = "src/lib.rs";

    /// ★핵심 핀: 프로덕션의 자식 분리는 **전부 `spawn_policy` 를 경유**한다.
    ///
    /// 우회 스폰(`pre_exec`/`creation_flags` 직접 호출)이 하나라도 생기면 적색이다.
    /// 왜 이 핀인가: 이 규약은 "빠뜨리면 조용히 잘못 동작"하는 종류다 —
    /// Windows 에서 `CREATE_NEW_PROCESS_GROUP` 이 빠져도 스폰은 성공하고, 훅/콘솔이
    /// 잘리는 순간에만 자식이 동반 사망한다(PROBE V-c·WIN-3 H4). 런타임 검체로는
    /// 그 순간을 재현하기 어려우므로 **소스 층에서** 규약 이탈을 잡는다.
    #[test]
    fn no_bypass_child_separation_in_production() {
        let mut definition_sites = 0usize;
        for (name, src) in &spawn_scan_files() {
            let prod = production_slice(src);
            // ★규약의 **유일한 정의처**만 면제한다 — 원시 호출이 한 곳에 모여 있다는 것이
            //   이 규약의 내용 그 자체이므로, 그 한 곳을 스캔하면 규약이 자기 자신을 금지한다.
            //   면제표가 쓰레기통이 되지 않게 **면제의 근거를 같은 검체가 기계로 확인**하고,
            //   그 파일의 원시 호출 **개수까지 동결**한다(정의처 안에서 새 호출이 늘어도 적색).
            if name == SPAWN_DEFINITION_SITE {
                definition_sites += 1;
                assert!(
                    prod.contains("fn spawn_policy(&mut self, class: ChildLifetime)"),
                    "{name} 이 규약의 정의처가 아니다 — 면제의 근거가 사라졌다"
                );
                assert_eq!(
                    (prod.matches("pre_exec(").count(), prod.matches("creation_flags(").count()),
                    (1, 3),
                    "정의처의 원시 호출 개수가 동결값을 벗어났다 — 정의처 안에서 새 분리 지점이 \
                     늘었거나 헬퍼가 갈라졌다(등급표 `win_creation_flags` 1 + 그 호출 1 + \
                     실제 적용 1 · `pre_exec` 1)"
                );
                continue;
            }
            // 정의처는 하나여야 한다 — 두 번째 정의처가 생기면 U-7 의 주장 자체가 거짓이 된다
            // (`state.rs::HideConsole` 이 정확히 그렇게 생겨났었다).
            assert!(
                !prod.contains("fn spawn_policy(&mut self, class: ChildLifetime)"),
                "{name} 에 두 번째 규약 정의처가 생겼다 — flag word 정의가 갈라진다"
            );
            // 문자열 조립으로 찾는다 — 이 테스트 소스 자체가 자기 검색어를 리터럴로
            // 담고 있어도 무해하다(테스트 모듈은 production_slice 가 걷어낸다).
            // ★주석까지 센다: 어떤 축을 설명하는 주석에 그 축의 판독 리터럴을 그대로 적으면
            //   적색이다(과탐이 안전측 — 규약 밖 호출을 '설명이니까' 로 숨길 수 없다).
            for needle in ["pre_exec(", "creation_flags("] {
                let n = prod.matches(needle).count();
                assert_eq!(
                    n, 0,
                    "{name} 프로덕션에 `{needle}` 직접 호출 {n}건 — 자식 분리는 \
                     cys::SpawnPolicy::spawn_policy 하나만 경유해야 한다(U-7). \
                     새 스폰 지점이면 ChildLifetime 등급을 먼저 정하고 헬퍼를 써라."
                );
            }
        }
        assert_eq!(
            definition_sites, 1,
            "정의처 면제가 {definition_sites}건 — 0이면 스캔이 정의처를 못 봤다는 뜻이고 \
             (수집기 고장) 2 이상이면 면제가 번진 것이다"
        );
    }

    /// 등급 선언(`spawn_policy(`)과 콘솔 은폐 별칭(`hide_console(`)의 **병용**을 찾는다
    /// (빈 벡터 = 병용 없음).
    ///
    /// 왜 위험한가: 등급의 Windows flag word 는 누적이 아니라 **덮어쓰기**다. 한 객체에 두 번
    /// 얹으면 뒤엣것이 앞엣것을 통째로 지우므로,
    /// `.spawn_policy(ChildLifetime::GroupScoped).hide_console()` 은
    /// `CREATE_NEW_PROCESS_GROUP` 을 **조용히 지운다**(mac/Linux 무증상 · CI 전부 초록 ·
    /// Windows 에서만 원장 pgid 회수가 무력화되고 부모 콘솔 Ctrl-C 로 자식이 동반 사망).
    ///
    /// ★N3 승격(2026-08-24) — 종전 판정 단위는 **문장**이었고 그 옆 주석은 "두 호출이 별개
    /// 문장이면 이 위험이 없다"고 적었다. **그 문장은 거짓이었다**: 그 setter 는 객체에 붙지
    /// 문장에 붙지 않으므로, 같은 `Command` 를 가리키는 한 문장이 갈려도 그대로 덮인다 —
    /// `cmd.spawn_policy(GroupScoped); cmd.hide_console();` 이면 그룹 flag 가 사라진다.
    /// 게다가 자기검증 표본이 `cmd`/`other` 라는 **다른 변수**여서 그 케이스를 "안전"이라
    /// 단언하며 사각을 가리고 있었다. 그래서 판정을 **수신자 식별자** 단위로 올린다 —
    ///   ⓐ 한 문장에 둘 다 있다(익명 체인 `Command::new(..).spawn_policy(..).hide_console()`)
    ///   ⓑ **같은 함수 몸통** 안에서 같은 수신자 식별자에 둘 다 걸린다(문장이 갈려도 잡는다)
    ///
    /// 창을 함수 몸통으로 좁히는 이유: 서로 다른 함수의 동명 지역변수(`cmd`)를 병용으로 읽으면
    /// 오탐이고, 오탐은 반경 밖 파일을 볼모로 잡는다. 별칭의 **정의처**(`fn hide_console(`)는
    /// 호출이 아니므로 제외한다 — 정의는 등급 `Attached` 로의 위임 그 자체다.
    ///
    /// 알려진 판별력 한계(정직):
    ///   · 수신자가 **익명 임시값**인 형태(`c.arg(x).hide_console();`)는 ⓑ 가 못 본다 — 이름이
    ///     없으면 다른 문장에서 같은 객체를 다시 가리킬 수 없어 두-문장 위험이 성립하지 않는다.
    ///   · UFCS 호출(`SpawnPolicy::spawn_policy(cmd, ..)`)은 ⓑ 의 수확 대상이 아니다.
    ///   · 한 함수 안에서 같은 이름을 **다른 객체로 재바인딩**하면 오탐한다(안전측).
    ///   · ⓐ 는 여전히 중괄호 블록(클로저 등)이 끼면 그 조각을 끊는다.
    fn mixes_of_lifetime_and_hide_console(prod: &str) -> Vec<String> {
        let code = strip_line_comments(prod);
        let mut out: Vec<String> = Vec::new();
        // ⓐ 문장 단위 — 익명 체인까지 덮는다(종전 축을 그대로 유지한다).
        for stmt in code.split([';', '{', '}']) {
            if stmt.contains("spawn_policy(")
                && stmt.contains("hide_console(")
                && !stmt.contains("fn hide_console(")
            {
                out.push(stmt.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        // ⓑ 수신자 단위 — 같은 함수 몸통에서 같은 식별자에 둘 다 걸리는가.
        for body in function_chunks(&code) {
            let graded = call_receivers(&body, ".spawn_policy(");
            for r in call_receivers(&body, ".hide_console(") {
                if graded.contains(&r) {
                    out.push(format!(
                        "수신자 `{r}` 에 등급 선언과 hide_console 이 함께 걸린다 — 문장이 \
                         갈려도 뒤엣것이 앞 등급의 flag word 를 통째로 덮는다"
                    ));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// 소스를 **함수 몸통 단위**로 자른다(머리 줄에서 끊는 근사 — 파서를 들이지 않는다).
    fn function_chunks(code: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = String::new();
        for line in code.lines() {
            if is_fn_header(line) && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            cur.push_str(line);
            cur.push('\n');
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    /// 이 줄이 함수 머리인가 — 가시성·`const`/`async`/`unsafe`/`extern` 수식어를 벗겨 본다.
    fn is_fn_header(line: &str) -> bool {
        const MODIFIERS: &[&str] = &[
            "pub(crate) ",
            "pub(super) ",
            "pub ",
            "default ",
            "const ",
            "async ",
            "unsafe ",
            "extern \"C\" ",
            "extern ",
        ];
        let mut t = line.trim_start();
        while let Some(rest) = MODIFIERS.iter().find_map(|k| t.strip_prefix(*k)) {
            t = rest;
        }
        t.starts_with("fn ")
    }

    /// `needle`(`.method(` 형태) 호출의 **수신자 식별자**를 수확한다.
    /// 익명 임시값(앞이 `)` 등 식별자가 아닌 것)은 수확하지 않는다.
    fn call_receivers(body: &str, needle: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (at, _) in body.match_indices(needle) {
            let mut it = body[..at].chars().rev().peekable();
            let mut end = at;
            while let Some(c) = it.peek().copied() {
                if !c.is_whitespace() {
                    break;
                }
                end -= c.len_utf8();
                it.next();
            }
            let mut start = end;
            while let Some(c) = it.peek().copied() {
                if !(c.is_alphanumeric() || c == '_' || c == '.') {
                    break;
                }
                start -= c.len_utf8();
                it.next();
            }
            let r = body[start..end].trim_matches('.');
            if !r.is_empty() {
                out.push(r.to_string());
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// ★계측기 자기검증(계측 타당성) — 두 탐지기가 **실제로 탐지하는지**를 합성 표본으로
    /// 확인한다. 이 저장소의 현 트리에는 병용도 봉인 결손도 없어서(= 두 핀이 초록) 탐지기가
    /// 통째로 고장 나 있어도 아무 데서도 드러나지 않는다. 그 침묵을 여기서 깬다.
    #[test]
    fn spawn_pin_detectors_actually_detect() {
        // ① 병용 탐지: 같은 문장이면 잡고, 문장이 갈리면 안 잡는다.
        let mixed = "    cmd.spawn_policy(cys::ChildLifetime::GroupScoped).hide_console();\n";
        assert_eq!(
            mixes_of_lifetime_and_hide_console(mixed).len(),
            1,
            "병용을 못 잡는다 — 이 핀은 아무것도 지키지 않는다"
        );
        let apart = "    cmd.spawn_policy(cys::ChildLifetime::Attached);\n    other.hide_console();\n";
        assert!(
            mixes_of_lifetime_and_hide_console(apart).is_empty(),
            "**다른** 수신자를 병용으로 오탐한다 — 오탐은 반경 밖 파일을 볼모로 잡는다"
        );
        // ★N3 — **같은 수신자**에 대한 두-문장 병용은 실재 위험이다. 종전 주석은 "두 호출이
        //   별개 문장이면 이 위험이 없다"고 적었지만 그것은 거짓이다: 등급 flag 를 얹는 것은
        //   누적이 아니라 **setter** 라, 같은 Command 객체면 문장이 갈려도 뒤엣것이 앞의
        //   flag word 를 통째로 덮는다(GroupScoped 의 그룹 flag 가 조용히 사라진다).
        //   종전 자기검증은 `cmd`/`other` 라는 **다른 변수** 표본만 써서 이 사각을 가렸다.
        let same_receiver_two_statements = "fn f() {\n    \
            cmd.spawn_policy(cys::ChildLifetime::GroupScoped);\n    cmd.hide_console();\n}\n";
        let found = mixes_of_lifetime_and_hide_console(same_receiver_two_statements);
        assert_eq!(
            found.len(),
            1,
            "같은 수신자에 대한 두-문장 병용을 못 잡는다 — 이 핀은 실재 위험 앞에서 눈이 \
             멀었다: {found:?}"
        );
        // 판정 **근거**까지 못 박는다 — 개수만 맞고 엉뚱한 축이 잡히면 계측은 여전히 거짓이다.
        assert!(
            found[0].contains("수신자 `cmd`"),
            "판정이 수신자를 지목하지 않는다(문장 축이 우연히 잡은 것일 수 있다): {found:?}"
        );
        // 그리고 **다른 함수**의 동명 지역변수는 병용이 아니다(창을 함수 몸통으로 좁힌다).
        let cross_fn = "fn a() {\n    cmd.spawn_policy(cys::ChildLifetime::Attached);\n}\n\
                        fn b() {\n    cmd.hide_console();\n}\n";
        assert!(
            mixes_of_lifetime_and_hide_console(cross_fn).is_empty(),
            "다른 함수의 동명 변수를 병용으로 오탐한다 — 오탐은 반경 밖 파일을 볼모로 잡는다"
        );
        // 주석 속 언급은 코드가 아니다(실제로 schedule.rs 가 그 형태다 — 오탐 시 적색이 된다).
        let commented = "    cmd\n        // 종전 `hide_console()` 과 동일한 flag\n        \
                         .spawn_policy(cys::ChildLifetime::Attached);\n";
        assert!(
            mixes_of_lifetime_and_hide_console(commented).is_empty(),
            "주석을 코드로 읽는다"
        );
        // ② 형제 CLI 스폰 탐지: 봉인이 없는 합성 스폰을 실제로 찾아낸다.
        let unsealed = "let cli = crate::state::sibling_cli_path();\n\
                        let _ = Command::new(cli).arg(\"node-recover\").output();\n";
        let found = cli_spawn_sites("<합성>", unsealed);
        assert_eq!(found.len(), 1, "형제 CLI 스폰을 못 찾는다 — 봉인 핀이 눈이 멀었다");
        assert!(
            !found[0].contains(".no_autostart()"),
            "봉인 결손 표본에서 봉인을 봤다고 한다(탐지기 오작동)"
        );
        // 정의처는 스폰이 아니다 — 이 제외가 깨지면 state.rs 가 매번 오탐된다.
        assert!(
            cli_spawn_sites("<합성>", "pub fn sibling_cli_path() -> PathBuf {\n").is_empty(),
            "정의처를 스폰으로 오탐한다"
        );
        // ③ production_slice hard fail 축 — 분류 불가는 '통과'가 아니라 '실패'다.
        let unclassifiable = "fn keep() {}\n#[cfg(test)]\npub static X: u32 = compute(\n";
        assert!(
            production_slice_checked(unclassifiable).is_err(),
            "분류 불가한 `#[cfg(test)]` 항목을 조용히 통과시킨다 — 무음 절단이 되살아난다"
        );
        assert!(
            production_slice_checked("fn keep() {}\n#[cfg(test)]\nmod t {\n    fn d() {}\n")
                .is_err(),
            "닫히지 않은 테스트 블록이 파일 끝까지 삼켜도 통과한다"
        );
    }

    /// ★등급을 선언한 자식에 콘솔 은폐 별칭을 **이어 붙이지 않는다**(병용 금지).
    ///
    /// `hide_console()` 은 이제 `ChildLifetime::Attached` 의 별칭이므로, 다른 등급 뒤에 오면
    /// 그 등급의 flag word 를 통째로 덮어쓴다 — `GroupScoped` 의 `CREATE_NEW_PROCESS_GROUP` 이
    /// 사라지는 것이 정확히 그 사고다. ★N3 이후 판정 단위는 문장이 아니라 **수신자**이므로
    /// `cmd.spawn_policy(..); cmd.hide_console();` 처럼 문장이 갈린 형태도 잡힌다.
    /// **현 트리에는 병용이 0 건이고**, 이 핀은 그 0 을 잠근다(탐지기가 실제로 잡는다는 증명은
    /// `spawn_pin_detectors_actually_detect` ①).
    #[test]
    fn lifetime_grade_and_hide_console_are_never_mixed() {
        for (name, src) in &spawn_scan_files() {
            let prod = production_slice(src);
            let mixed = mixes_of_lifetime_and_hide_console(&prod);
            assert!(
                mixed.is_empty(),
                "{name}: 등급 선언과 `hide_console()` 이 **같은 수신자**에 함께 걸린다 — \
                 그 flag word 는 덮어쓰기라 뒤에 오는 쪽이 앞 등급을 **조용히 지운다** \
                 (문장이 갈려 있어도 마찬가지다 · mac/Linux 무증상). 등급 하나로만 선언하라.\n\
                 {mixed:?}"
            );
        }
    }

    /// ★핀 이사(N4 · 2026-08-24) — **동결값이 1 → 0 으로 내려간다**(조이는 방향).
    ///
    /// 종전 서술: "`src/factory_reset.rs::no_console_win` 은 U-7 대상 파일이 아니라 옮기지
    /// 않았다 — 현재값 1을 동결한다." 그 동결은 **위반을 초록으로 고정한 것**이었다:
    /// 그 파일은 프로덕션이고, 바로 위 전량 스캔의 주석이 이미 "화이트리스트 관리 자체가
    /// 결함원" 이라 적고 있었다. N4 가 그 헬퍼를 `ChildLifetime::Attached` 위임으로 편입했으니
    /// 이 파일의 원시 호출은 **0** 이 정본이다.
    ///
    /// 위 전량 스캔이 같은 사실을 잡지만 이 핀은 지우지 않는다 — **파일 이름을 명시**해 두면
    /// "그 파일이 스캔 대상에서 빠지는" 회귀까지 잡힌다(스캔이 눈이 멀어도 여기서 걸린다).
    #[test]
    fn known_unmigrated_separation_sites_are_frozen() {
        let fr = production_slice(include_str!("factory_reset.rs"));
        assert_eq!(
            fr.matches("creation_flags(").count(),
            0,
            "factory_reset.rs 에 창 은폐 flag 직접 호출이 남았다 — 등급 위임(N4)이 되돌려졌거나 \
             새 스폰이 규약 밖에서 생긴 것이다(cys::SpawnPolicy 로 편입하라)"
        );
        assert_eq!(
            fr.matches("pre_exec(").count(),
            0,
            "factory_reset.rs 에 세션 분리가 새로 생겼다 — 회수 책임자가 없는 자식이다"
        );
        // 제거만 하고 기능을 잃지 않았다(위임이 실재한다).
        assert!(
            fr.contains("ChildLifetime::Attached"),
            "창 은폐 등급 선언이 사라졌다 — Windows 리셋 중 검은 콘솔 창이 여러 번 뜬다"
        );
    }

    /// 각 스폰 지점이 **자기 생사 등급을 이름으로 선언**했는지 핀. 등급이 사라지거나
    /// 다른 등급으로 슬쩍 바뀌면 적색 — 특히 `Survivor` 가 `Attached` 로 바뀌면
    /// CLI 가 죽을 때 데몬이 동반 사망하는 회귀다(부팅 전멸).
    #[test]
    fn every_detached_spawn_declares_its_lifetime_class() {
        let cys = production_slice(include_str!("bin/cys.rs"));
        assert!(
            cys.contains("ChildLifetime::Survivor"),
            "cys.rs 의 데몬 기동(spawn_detached_daemon)이 Survivor 등급을 잃었다 — \
             CLI 사망 시 데몬 동반 사망(부팅 전멸) 회귀"
        );
        assert!(
            cys.contains("ChildLifetime::ConsoleScoped"),
            "cys.rs 의 `cys run --` scoped 실행이 ConsoleScoped 등급을 잃었다"
        );
        let ch = production_slice(include_str!("bin/cysd/channels.rs"));
        assert!(
            ch.contains("ChildLifetime::GroupScoped"),
            "channels.rs 브리지가 GroupScoped 등급을 잃었다 — 원장 pgid 회수가 무력화된다"
        );
        let sc = production_slice(include_str!("bin/cysd/schedule.rs"));
        assert!(
            sc.contains("ChildLifetime::Attached"),
            "schedule.rs launch_via_cli 가 Attached 등급을 잃었다"
        );
    }

    /// 줄 주석(`//` 이후)을 지운 **코드만의 사본**. 구조를 재는 핀은 주석을 코드로 오인하면
    /// 안 된다 — 실제로 `governance.rs` 의 스폰은 주석 안의 `.output(` 때문에 스폰식이
    /// 엉뚱한 곳에서 잘렸다(주석 한 줄이 검체의 시야를 자른다).
    /// ★needle **개수**를 세는 핀(`no_bypass_child_separation_in_production`)에는 쓰지 않는다:
    /// 거기서는 주석 속 언급까지 세는 쪽이 안전측(과탐)이다.
    fn strip_line_comments(src: &str) -> String {
        let mut out = String::with_capacity(src.len());
        for line in src.lines() {
            match line.find("//") {
                Some(p) => out.push_str(&line[..p]),
                None => out.push_str(line),
            }
            out.push('\n');
        }
        out
    }

    /// 프로덕션 슬라이스에서 **형제 CLI(`sibling_cli_path()`)를 program 으로 쓰는 스폰**을
    /// 전부 찾아 그 스폰식 본문을 돌려준다. 정의처(`fn sibling_cli_path`)는 스폰이 아니므로 제외.
    ///
    /// 본문의 끝 = 첫 실행 종결자(`.output(` / `.spawn(` / `.status(`). 종결자를 못 찾으면
    /// **패닉**한다 — 검체가 볼 수 없는 형태로 바뀐 것을 조용히 통과시키면 그 순간 눈이 먼다.
    fn cli_spawn_sites(name: &str, prod: &str) -> Vec<String> {
        const NEEDLE: &str = "sibling_cli_path()";
        const TERMINATORS: [&str; 3] = [".output(", ".spawn(", ".status("];
        let code = strip_line_comments(prod);
        let mut out = Vec::new();
        let mut from = 0usize;
        while let Some(rel) = code[from..].find(NEEDLE) {
            let at = from + rel;
            from = at + NEEDLE.len();
            // 정의처(`pub fn sibling_cli_path() -> PathBuf {`)는 호출이 아니다.
            let line_start = code[..at].rfind('\n').map(|p| p + 1).unwrap_or(0);
            if code[line_start..at].contains("fn ") {
                continue;
            }
            let end = TERMINATORS
                .iter()
                .filter_map(|t| code[at..].find(t).map(|p| at + p + t.len()))
                .min()
                .unwrap_or_else(|| {
                    panic!(
                        "{name}: sibling_cli_path() 스폰의 실행 종결자\
                         (.output()/.spawn()/.status())를 못 찾았다 — 검체가 이 스폰을 볼 수 \
                         없다(핀 무력화). 형태가 바뀌었으면 종결자 목록을 먼저 늘려라."
                    )
                });
            out.push(code[at..end].to_string());
        }
        out
    }

    /// 데몬이 낳는 CLI 자식은 **전부** autostart 를 봉인한다(재귀 기동 = 데몬 폭주 ①).
    ///
    /// ★(P3-2 짝 · 2026-08-24) 종전 이 핀은 `schedule.rs::launch_via_cli` **함수 본문 한 곳만**
    /// 스캔했다. 그래서 `governance.rs` 의 `node-recover` 스폰(형제 CLI 를 그대로 띄운다)에
    /// `.no_autostart()` 가 빠진 것을 **보지 못했다** — "전부 봉인한다"는 주장이 검체로는
    /// 한 지점짜리였다. 판정 대상을 "`sibling_cli_path()` 를 program 으로 쓰는 프로덕션 스폰
    /// **전량**"으로 넓힌다(핀 이사 — 단언 수가 1 → 지점 수만큼으로 는다).
    #[test]
    fn daemon_spawned_cli_children_seal_autostart() {
        let mut sites = 0usize;
        for (name, src) in &spawn_scan_files() {
            let prod = production_slice(src);
            for body in cli_spawn_sites(name, &prod) {
                sites += 1;
                assert!(
                    body.contains(".no_autostart()"),
                    "{name}: 형제 CLI 스폰에 CYS_NO_AUTOSTART 봉인이 없다 — 데몬이 낳은 cys 가 \
                     소켓 실패(데몬 종료 중·소켓 교체 중)를 만나면 `spawn_detached_daemon` 으로 \
                     **라이벌 데몬을 낳는다**(재귀 기동 · 폭주 ①).\n스폰식:\n{body}"
                );
            }
        }
        // 검체가 **아무것도 못 찾고** 초록이 되는 경로 차단(계측 타당성).
        // 현재 실재 지점: schedule.rs::launch_via_cli · governance.rs::node-recover.
        assert!(
            sites >= 2,
            "형제 CLI 스폰을 {sites}곳밖에 못 찾았다 — 탐지가 눈이 멀었다(needle·슬라이스 확인)"
        );
    }

    /// 등급표 자체의 핀 — 값 규약이 조용히 바뀌면 소비측(`cys.rs` autostart 게이트가
    /// `== \"1\"` 로 읽는다)이 무음으로 통과한다.
    #[test]
    fn no_autostart_contract_values() {
        assert_eq!(ENV_NO_AUTOSTART, "CYS_NO_AUTOSTART");
        assert_eq!(NO_AUTOSTART_ON, "1");
        let mut c = std::process::Command::new("true");
        c.no_autostart();
        let got: Vec<_> = c
            .get_envs()
            .filter(|(k, _)| *k == std::ffi::OsStr::new(ENV_NO_AUTOSTART))
            .collect();
        assert_eq!(got.len(), 1, "no_autostart 가 env 를 얹지 않았다");
        assert_eq!(
            got[0].1,
            Some(std::ffi::OsStr::new(NO_AUTOSTART_ON)),
            "값이 계약값이 아니다"
        );
    }

    /// ★W3 회귀 핀(2026-08-29 · 설치 중 라이벌 데몬 차단): 팩 wakeup 의 liveness 프로브
    /// (`_target_alive` 의 `cys list`)는 관측이다 — 봉인이 빠지면 "대상이 살았는가"를 묻는
    /// 행위 자체가 죽은 소켓에서 autostart 게이트를 당겨 **그 순간의 디스크 바이트**(설치
    /// 창이면 반쯤 추출된 cysd)를 라이벌 데몬으로 띄운다. 주기 자가치유·drain 배달이 이
    /// 프로브를 **반복** 호출하므로 한 번의 회귀가 반복 점화점이 된다. rust 검체가 팩 파일의
    /// 계약 문자열을 박제하는 것은 census 검체의 cys-dept 셸 층 단언과 같은 장르다 — 봉인
    /// 키의 정의처가 이 파일이라 드리프트를 정의처에서 잡는다(파이썬 하네스 아님).
    ///
    /// ★역할 경계(R2 라운드2 강등): 이 검체는 **키/조건 문자열의 드리프트 감시**까지만이다 —
    /// 행동은 못 지킨다(M8 변이 실측: 핀이 찾는 조건줄을 남긴 채 블록 본문을 `return "dead"`
    /// 로 바꿔도 이 검체는 초록). unknown/dead 3값 판정과 drain 의 "unknown = 배달·유지,
    /// dead = skip·삭제" 행동의 정본 가드는 파이썬 행동 스위트
    /// `cysjavis-pack/bin/tests/test_wakeup_liveness.py`(3완전 레인 등재)다.
    #[test]
    fn pack_wakeup_liveness_probe_seals_autostart() {
        let py = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("cysjavis-pack/bin/javis_wakeup.py"),
        )
        .expect("javis_wakeup.py 를 읽지 못했다 — 측정 불능은 통과가 아니다");
        let start = py
            .find("def _target_alive")
            .expect("_target_alive 정의 소실 — 함수명이 바뀌었으면 이 핀도 함께 이사하라");
        let end = py[start..].find("\ndef ").map(|e| start + e).unwrap_or(py.len());
        let body = &py[start..end];
        assert!(
            body.contains(ENV_NO_AUTOSTART),
            "_target_alive 의 `cys list` 프로브에 CYS_NO_AUTOSTART 봉인이 없다 — 죽은 대상 \
             판정이 라이벌 데몬 점화로 뒤집힌다(스펙 W3 · javis_org.dept_status 와 동일 규약)"
        );
        // ★R1 라운드1 짝 핀(2026-08-29): 봉인의 대가를 정직하게 치르는 fail-safe 가 함께 있어야
        //   한다. 봉인 아래 죽은 소켓의 실측 모양은 stdout 0바이트 + rc!=0 인데(실 바이너리
        //   실측), 이를 'dead' 로 읽으면 drain 의 zombie 가드가 pending 을 영구 삭제한다 —
        //   주기 자가치유의 무음 소실(앵커 ③ 인접). 측정 실패 = unknown(경고 배달)이어야 한다.
        // ★이 substring 은 조건줄의 존재만 본다(행동 아님 — 위 역할 경계). 행동 회귀는
        //   test_wakeup_liveness.py 가 rc=1/빈 stdout/0행/예외 → 'unknown' + drain 유지로 잰다.
        assert!(
            body.contains("proc.returncode != 0"),
            "_target_alive 에 측정 실패(rc!=0/빈 stdout → unknown) fail-safe 조건줄이 없다 — \
             키 드리프트: 파이썬 행동 스위트(test_wakeup_liveness.py)와 함께 이사해야 한다"
        );
    }

    /// ★실동작 검증(unix): 등급이 실제로 프로세스 그룹을 가르는가.
    /// 소스 핀만으로는 "헬퍼가 no-op 이어도 초록"이 되므로, 진짜 자식을 띄워
    /// `getpgid` 를 재본다 — 분리 등급은 부모와 다른 pgid, `Attached` 는 같은 pgid.
    #[cfg(unix)]
    #[test]
    fn spawn_policy_actually_separates_process_group_on_unix() {
        fn pgid(pid: u32) -> i32 {
            unsafe { libc::getpgid(pid as libc::pid_t) }
        }
        let mine = pgid(std::process::id());
        assert!(mine > 0, "자기 pgid 관측 실패 — 계측기 무효");

        let mut detached = std::process::Command::new("sleep");
        detached.arg("5").spawn_policy(ChildLifetime::GroupScoped);
        let mut d = detached.spawn().expect("분리 자식 spawn 실패");
        let dp = pgid(d.id());

        let mut attached = std::process::Command::new("sleep");
        attached
            .arg("5")
            .spawn_policy(ChildLifetime::Attached)
            .stdout(std::process::Stdio::null());
        let mut a = attached.spawn().expect("동반 자식 spawn 실패");
        let ap = pgid(a.id());

        let _ = d.kill();
        let _ = d.wait(); // 좀비 0
        let _ = a.kill();
        let _ = a.wait();

        assert_eq!(
            dp,
            d.id() as i32,
            "GroupScoped 자식의 pgid 가 자기 pid 와 다르다 — setsid 가 안 걸렸다"
        );
        assert_ne!(dp, mine, "GroupScoped 자식이 부모 그룹에 남았다(분리 무효)");
        assert_eq!(ap, mine, "Attached 자식이 부모 그룹을 벗어났다(동반 사망 계약 파손)");
    }

    /// `Survivor` 만 부모 파이프를 놓는다 — 실제로 stdout 이 상속되지 않는지 자식의
    /// 출력이 부모 캡처에 안 잡히는 것으로 확인한다(파이프 무점유 규약).
    #[cfg(unix)]
    #[test]
    fn survivor_does_not_hold_parent_pipes() {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg("echo LEAKED")
            .spawn_policy(ChildLifetime::Survivor)
            .output()
            .expect("spawn 실패");
        assert!(
            out.stdout.is_empty(),
            "Survivor 자식이 stdout 을 물려받았다 — 부모 파이프를 쥐면 부모 종료가 지연된다: {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    // ════════════════════════════════════════════════════════════════════════
    // ★U5(0.14.41 · 윈도우 "1분마다 검은 창") — 콘솔 없는 바이너리의 콘솔 자식 창 정책 census
    // ════════════════════════════════════════════════════════════════════════
    //
    // 규칙(Microsoft conhost 소스 `srvinit.cpp`·`IoDispatchers.cpp` 근거 · 조사 보고서 §1):
    //   콘솔 없는 프로세스(GUI 서브시스템 cysd · cys-app)가 콘솔 프로그램을 flag 없이 띄우면
    //   **새 콘솔이 할당되어 창이 번쩍인다**. `CREATE_NO_WINDOW` 로 띄운 자식은 창 없는 숨은
    //   콘솔을 받고, 그 자손은 그 숨은 콘솔을 물려받는다 → 창 정책은 **루트(직계 자식)에만** 건다.
    //   ConPTY(pane) 자식은 대상이 아니다 — 거기에 NO_WINDOW 를 걸면 검은 pane(④ · 22ff28f6).
    //
    // 기존 U-7 핀(`no_bypass_child_separation_in_production`)은 flag 를 **직접 거는 것**만 막고
    // **빠뜨린 것**은 초록으로 통과시켰다 — accounts.rs cmd 어댑터(`cmd /C` · 주기 반복)가 정확히
    // 그렇게 통과했다. 이 census 는 반대 방향(누락)을 잡는다: 콘솔 없는 두 바이너리와 공용 lib 의
    // 모든 `Command::new(` 가 ⓐ 창 정책을 걸었거나 ⓑ 윈도우 프로덕션 빌드에서 도달 불가(cfg)거나
    // ⓒ GUI 대상(explorer)이어야 한다. 판정은 주석·문자열을 지운 사본에서 한다(주석 속 언급 무시).

    /// 식별자 바이트인가(ASCII 한정 — 이 저장소 코드 식별자는 ASCII 다).
    fn is_ident_byte(c: u8) -> bool {
        c.is_ascii_alphanumeric() || c == b'_'
    }

    fn utf8_len(first: u8) -> usize {
        match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            _ => 4,
        }
    }

    /// 주석·문자열·문자 리터럴 **내용**을 공백으로 지운 **같은 길이** 사본(줄바꿈 보존).
    /// 바이트 오프셋이 원본과 같으므로 판정은 사본에서, 리터럴 판독은 원본에서 한다.
    fn mask_code(src: &str) -> String {
        fn blank(o: &mut [u8], from: usize, to: usize) {
            for x in &mut o[from..to] {
                if *x != b'\n' {
                    *x = b' ';
                }
            }
        }
        let b = src.as_bytes();
        let n = b.len();
        let mut o = b.to_vec();
        let mut i = 0usize;
        while i < n {
            let c = b[i];
            if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
                let e = b[i..].iter().position(|&x| x == b'\n').map_or(n, |p| i + p);
                blank(&mut o, i, e);
                i = e;
                continue;
            }
            if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
                let (mut d, mut j) = (1usize, i + 2);
                while j < n && d > 0 {
                    if b[j] == b'/' && j + 1 < n && b[j + 1] == b'*' {
                        d += 1;
                        j += 2;
                    } else if b[j] == b'*' && j + 1 < n && b[j + 1] == b'/' {
                        d -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                blank(&mut o, i, j);
                i = j;
                continue;
            }
            // raw 문자열 r"…" / r#"…"# / br"…" — `r` 이 식별자의 일부가 아닐 때만.
            let raw = c == b'r'
                && (i == 0
                    || !is_ident_byte(b[i - 1])
                    || (b[i - 1] == b'b' && (i < 2 || !is_ident_byte(b[i - 2]))));
            if raw {
                let mut j = i + 1;
                let mut h = 0usize;
                while j < n && b[j] == b'#' {
                    h += 1;
                    j += 1;
                }
                if j < n && b[j] == b'"' {
                    let mut k = j + 1;
                    while k < n
                        && !(b[k] == b'"'
                            && b.len() >= k + 1 + h
                            && b[k + 1..k + 1 + h].iter().all(|&x| x == b'#'))
                    {
                        k += 1;
                    }
                    blank(&mut o, j + 1, k.min(n));
                    i = (k + 1 + h).min(n);
                    continue;
                }
            }
            if c == b'"' {
                let mut j = i + 1;
                while j < n && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let j = j.min(n);
                blank(&mut o, i + 1, j);
                i = j + 1;
                continue;
            }
            if c == b'\'' && i + 1 < n {
                if b[i + 1] == b'\\' {
                    let mut j = i + 3;
                    while j < n && b[j] != b'\'' {
                        j += 1;
                    }
                    let j = j.min(n);
                    blank(&mut o, i + 1, j);
                    i = j + 1;
                    continue;
                }
                let len = utf8_len(b[i + 1]);
                if i + 1 + len < n && b[i + 1 + len] == b'\'' {
                    blank(&mut o, i + 1, i + 1 + len);
                    i += 2 + len;
                    continue;
                }
            }
            i += 1;
        }
        String::from_utf8(o).expect("마스킹은 UTF-8 경계를 보존한다(바이트 단위 공백 치환)")
    }

    fn skip_ws(b: &[u8], mut k: usize) -> usize {
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        k
    }

    fn skip_ws_back(b: &[u8], mut k: usize) -> usize {
        while k > 0 && b[k - 1].is_ascii_whitespace() {
            k -= 1;
        }
        k
    }

    /// `b[i] == open` 에서 짝 닫힘의 인덱스(마스킹된 사본 기준 — 문자열 속 괄호는 이미 없다).
    fn match_fwd(b: &[u8], i: usize, open: u8, close: u8) -> Option<usize> {
        let mut d = 0usize;
        for (k, &c) in b.iter().enumerate().skip(i) {
            if c == open {
                d += 1;
            } else if c == close {
                d = d.checked_sub(1)?;
                if d == 0 {
                    return Some(k);
                }
            }
        }
        None
    }

    /// `b[j] == close` 에서 거꾸로 짝 열림의 인덱스.
    fn match_back(b: &[u8], j: usize, open: u8, close: u8) -> Option<usize> {
        let mut d = 0usize;
        for k in (0..=j).rev() {
            let c = b[k];
            if c == close {
                d += 1;
            } else if c == open {
                d = d.checked_sub(1)?;
                if d == 0 {
                    return Some(k);
                }
            }
        }
        None
    }

    /// `at` 을 감싸는 가장 안쪽 `{ … }` 의 (열림, 닫힘).
    fn enclosing_block(b: &[u8], at: usize) -> Option<(usize, usize)> {
        let mut d = 0usize;
        for k in (0..at).rev() {
            match b[k] {
                b'}' => d += 1,
                b'{' => {
                    if d == 0 {
                        return Some((k, match_fwd(b, k, b'{', b'}')?));
                    }
                    d -= 1;
                }
                _ => {}
            }
        }
        None
    }

    /// 괄호 깊이 0 의 쉼표로 자른다(cfg 술어 인자 분해용).
    fn split_top_commas(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut d = 0i32;
        let mut cur = String::new();
        for ch in s.chars() {
            match ch {
                '(' => {
                    d += 1;
                    cur.push(ch);
                }
                ')' => {
                    d -= 1;
                    cur.push(ch);
                }
                ',' if d == 0 => {
                    out.push(std::mem::take(&mut cur));
                }
                _ => cur.push(ch),
            }
        }
        out.push(cur);
        out.into_iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    }

    /// cfg 술어를 **윈도우 프로덕션 빌드** 기준으로 평가한다 — Some(참/거짓), 모르면 None.
    /// 모르는 술어(`debug_assertions`·`feature` 등)는 None 이라 **가둔 것으로 치지 않는다**(안전측).
    fn cfg_on_windows_prod(p: &str) -> Option<bool> {
        let p = p.trim();
        for (head, kind) in [("not(", 0u8), ("any(", 1), ("all(", 2)] {
            if let Some(rest) = p.strip_prefix(head) {
                let inner = rest.strip_suffix(')')?;
                let vals: Vec<Option<bool>> =
                    split_top_commas(inner).iter().map(|x| cfg_on_windows_prod(x)).collect();
                return match kind {
                    0 => {
                        if vals.len() != 1 {
                            return None;
                        }
                        vals[0].map(|v| !v)
                    }
                    1 => {
                        if vals.contains(&Some(true)) {
                            Some(true)
                        } else if vals.iter().all(|v| *v == Some(false)) {
                            Some(false)
                        } else {
                            None
                        }
                    }
                    _ => {
                        if vals.contains(&Some(false)) {
                            Some(false)
                        } else if vals.iter().all(|v| *v == Some(true)) {
                            Some(true)
                        } else {
                            None
                        }
                    }
                };
            }
        }
        match p {
            "windows" => return Some(true),
            "unix" | "test" => return Some(false),
            _ => {}
        }
        let (k, v) = p.split_once('=')?;
        let v = v.trim().trim_matches('"');
        match k.trim() {
            "target_os" | "target_family" => Some(v == "windows"),
            _ => None,
        }
    }

    /// cfg 로 가둔 소스 구간 `[start, end)` 와 그 술어.
    #[derive(Debug, Clone)]
    struct CfgGate {
        start: usize,
        end: usize,
        pred: String,
    }

    /// `#[cfg(..)]` 가 붙은 항목·문장의 끝(배타). `let` 문장은 `;` 까지, 그 외는 첫 블록의 끝이나
    /// `;`·`,`(깊이 0) 중 먼저 오는 곳까지. 감싸는 괄호가 먼저 닫히면 거기서 끝낸다.
    fn cfg_item_end(b: &[u8], m: &str, q: usize) -> usize {
        let is_let = m[q..].starts_with("let ");
        // 항목(fn·impl·mod·struct…)의 머리에는 괄호로 세지 않는 제네릭 `<A, B>` 의 쉼표가 있다 —
        // 항목이면 쉼표에서 끊지 않는다(끊으면 `-> Result<(), E>` 의 쉼표에서 구간이 잘린다).
        let head_end = m[q..].find(['{', ';']).map_or(m.len(), |p| q + p);
        let head = &m[q..head_end];
        let is_item = head.contains("fn ")
            || ["impl", "mod ", "struct ", "enum ", "trait ", "union ", "use ", "const ", "static ", "type "]
                .iter()
                .any(|k| head.trim_start_matches("pub(crate) ").trim_start_matches("pub ").starts_with(k));
        let mut d = 0i64;
        let mut k = q;
        while k < b.len() {
            match b[k] {
                b'(' | b'[' => d += 1,
                b')' | b']' | b'}' => {
                    if d == 0 {
                        return k;
                    }
                    d -= 1;
                }
                b'{' => {
                    if d == 0 && !is_let {
                        return match_fwd(b, k, b'{', b'}').map_or(b.len(), |e| e + 1);
                    }
                    d += 1;
                }
                b';' if d == 0 => return k + 1,
                // `let` 문장은 `;` 에서만 끝난다(위 문서 주석과 일치) — 깊이 0 쉼표로 끊으면
                // `let r: Result<(), String> = …` 의 제네릭 쉼표에서 가둠 구간이 잘려 census 가
                // 오탐한다(리뷰1 M1). `let f = |a, b| …` 의 클로저 인자 쉼표도 같은 이유로 보존한다.
                b',' if d == 0 && !is_item && !is_let => return k + 1,
                _ => {}
            }
            k += 1;
        }
        b.len()
    }

    /// 한 파일의 cfg 가둠 구간 전부 — `#![cfg]`(파일 전체) · `#[cfg]`(항목·문장·블록) ·
    /// `if cfg!(X) { }`(then 블록) · 그 `else { }` · `if cfg!(X) { return … }`(조기 반환 → 감싸는
    /// 블록의 나머지). 이 저장소의 실제 면제 지점은 **문장 단위**(`#[cfg(target_os="macos")] let r = …`)
    /// 와 `cfg!()` 분기라 함수 단위 cfg 만 보면 면제 근거를 확인하지 못한다(반박 D3).
    fn collect_cfg_gates(src: &str, m: &str) -> Vec<CfgGate> {
        let b = m.as_bytes();
        let mut gates = Vec::new();
        let mut from = 0usize;
        while let Some(rel) = m[from..].find("#![cfg(") {
            let at = from + rel;
            from = at + 1;
            let po = at + "#![cfg".len();
            if let Some(pc) = match_fwd(b, po, b'(', b')') {
                gates.push(CfgGate { start: 0, end: b.len(), pred: src[po + 1..pc].to_string() });
            }
        }
        from = 0;
        while let Some(rel) = m[from..].find("#[cfg(") {
            let at = from + rel;
            from = at + 1;
            let po = at + "#[cfg".len();
            let Some(pc) = match_fwd(b, po, b'(', b')') else { continue };
            let mut q = skip_ws(b, pc + 1);
            if b.get(q) != Some(&b']') {
                continue;
            }
            q = skip_ws(b, q + 1);
            while m[q..].starts_with("#[") {
                let Some(e) = match_fwd(b, q + 1, b'[', b']') else { break };
                q = skip_ws(b, e + 1);
            }
            gates.push(CfgGate { start: q, end: cfg_item_end(b, m, q), pred: src[po + 1..pc].to_string() });
        }
        from = 0;
        while let Some(rel) = m[from..].find("cfg!(") {
            let at = from + rel;
            from = at + 1;
            if at > 0 && is_ident_byte(b[at - 1]) {
                continue;
            }
            let po = at + "cfg!".len();
            let Some(pc) = match_fwd(b, po, b'(', b')') else { continue };
            let pred = src[po + 1..pc].trim().to_string();
            let mut k = skip_ws_back(b, at);
            let neg = k > 0 && b[k - 1] == b'!';
            if neg {
                k = skip_ws_back(b, k - 1);
            }
            if !(k >= 2 && &m[k - 2..k] == "if" && (k == 2 || !is_ident_byte(b[k - 3]))) {
                continue;
            }
            let if_at = k - 2;
            let q = skip_ws(b, pc + 1);
            if b.get(q) != Some(&b'{') {
                continue; // `cfg!(X) && …` 같은 복합 조건은 가둠으로 치지 않는다(안전측)
            }
            let Some(then_end) = match_fwd(b, q, b'{', b'}') else { continue };
            let eff = if neg { format!("not({pred})") } else { pred };
            gates.push(CfgGate { start: q, end: then_end + 1, pred: eff.clone() });
            let r = skip_ws(b, then_end + 1);
            if m[r..].starts_with("else") && !b.get(r + 4).is_some_and(|c| is_ident_byte(*c)) {
                let s = skip_ws(b, r + 4);
                if b.get(s) == Some(&b'{') {
                    if let Some(ee) = match_fwd(b, s, b'{', b'}') {
                        gates.push(CfgGate { start: s, end: ee + 1, pred: format!("not({eff})") });
                    }
                }
                continue;
            }
            // 조기 반환: `if cfg!(X) { return …; }` 뒤의 나머지 블록은 not(X) 에서만 돈다.
            // `else if` 의 분기나 식 위치의 if 는 제외(문장 위치의 if 만).
            let before = skip_ws_back(b, if_at);
            let stmt_pos = before == 0 || matches!(b[before - 1], b';' | b'{' | b'}');
            let then_body = m[q + 1..then_end].trim_start();
            // `return` 뒤가 식별자 바이트(`return_noop()` 같은 함수 호출)면 조기 반환이 아니다(리뷰1 M13).
            let is_real_return = then_body.strip_prefix("return").is_some_and(|rest| {
                rest.as_bytes().first().is_none_or(|c| !is_ident_byte(*c))
            });
            if stmt_pos && is_real_return {
                if let Some((_bo, bc)) = enclosing_block(b, if_at) {
                    gates.push(CfgGate { start: then_end + 1, end: bc, pred: format!("not({eff})") });
                }
            }
        }
        gates
    }

    /// 한 스폰 지점의 판정.
    #[derive(Debug, Clone, PartialEq)]
    enum SpawnVerdict {
        /// `#[cfg(test)]` 안 — 출하되지 않는다.
        TestOnly,
        /// 윈도우 프로덕션 빌드에서 도달 불가(술어 동봉).
        Gated(String),
        /// GUI 서브시스템 대상(`explorer`) — 콘솔을 할당하지 않는다.
        GuiTarget,
        /// 창 정책이 걸렸다(어떤 수단으로).
        Policy(String),
        /// 빌더를 돌려주는 팩토리 — 호출부가 정책 책임을 진다(호출부를 따로 판정한다).
        Factory(String),
        /// 창 정책 누락 · 판독 불가 · 불인정 등급.
        Violation(String),
    }

    /// `spawn_policy(..)` 인자의 등급 판정 — `ConsoleScoped` 는 Windows flag 0 이라 불인정(반박 D2).
    fn grade_verdict(args: &str) -> SpawnVerdict {
        if args.contains("ConsoleScoped") {
            return SpawnVerdict::Violation(
                "ConsoleScoped 등급은 Windows flag 0 — 콘솔 없는 부모의 창 정책으로 인정하지 않는다"
                    .into(),
            );
        }
        for g in ["Attached", "GroupScoped", "Survivor"] {
            if args.contains(&format!("ChildLifetime::{g}")) {
                return SpawnVerdict::Policy(format!("spawn_policy({g})"));
            }
        }
        SpawnVerdict::Violation(format!(
            "spawn_policy 등급을 판독할 수 없다(`{}`) — 리터럴 등급(Attached·GroupScoped·Survivor)을 써라",
            args.trim()
        ))
    }

    /// `.method(` 의 점(`dot`)에서 거꾸로 메서드 체인을 거슬러 **수신자 변수**를 찾는다.
    /// 체인 뿌리가 함수 호출·경로(`Command::new(..)`)면 None(익명 — 전진 체인 판정의 몫).
    fn chain_root(m: &str, dot: usize) -> Option<String> {
        let b = m.as_bytes();
        let mut k = dot;
        loop {
            let mut j = skip_ws_back(b, k);
            if j == 0 {
                return None;
            }
            if b[j - 1] == b'?' {
                j -= 1;
            }
            let mut called = false;
            if b[j - 1] == b')' {
                j = match_back(b, j - 1, b'(', b')')?;
                called = true;
            }
            let e = j;
            let mut s = j;
            while s > 0 && is_ident_byte(b[s - 1]) {
                s -= 1;
            }
            if s == e {
                return None;
            }
            let p = skip_ws_back(b, s);
            if p > 0 && b[p - 1] == b'.' && !(p > 1 && b[p - 2] == b'.') {
                k = p - 1;
                continue;
            }
            if called || (p > 1 && &m[p - 2..p] == "::") {
                return None;
            }
            return Some(m[s..e].to_string());
        }
    }

    /// 한 파일의 판정 문맥 — 원본 · 마스킹 사본 · 이 파일에서 **근거가 확인된** 창 정책 래퍼.
    struct SrcCtx<'a> {
        src: &'a str,
        m: &'a str,
        wrappers: &'a [String],
    }

    /// `(PARAM: &mut …Command)` 한 개짜리 인자 목록이면 PARAM.
    fn wrapper_param(params: &str) -> Option<String> {
        let p = params.trim().trim_end_matches(',');
        if p.contains(',') {
            return None;
        }
        let (n, t) = p.split_once(':')?;
        let t = t.trim();
        if t.starts_with("&mut") && t.ends_with("Command") {
            Some(n.trim().trim_start_matches("mut ").trim().to_string())
        } else {
            None
        }
    }

    /// 창 정책 래퍼 = `&mut …Command` 하나를 받아 **그 인자에** 창 정책을 거는 fn·클로저(같은 파일).
    /// 이름이 아니라 **몸통으로** 인정한다(반박 D2 — 이름만 그럴듯한 래퍼 불인정): 몸통에서 그 인자에
    /// `hide_console`·`spawn_policy(등급)`·이미 인정된 래퍼 호출이 있거나, 그 인자에
    /// `creation_flags(` 를 걸고 몸통에 `CREATE_NO_WINDOW` 값(0x0800_0000)이 있어야 한다.
    fn derive_policy_wrappers(src: &str, m: &str) -> Vec<String> {
        let b = m.as_bytes();
        let mut cands: Vec<(String, String, usize, usize)> = Vec::new();
        let mut from = 0usize;
        while let Some(rel) = m[from..].find("fn ") {
            let at = from + rel;
            from = at + 3;
            if at > 0 && is_ident_byte(b[at - 1]) {
                continue;
            }
            let s = skip_ws(b, at + 3);
            let mut e = s;
            while e < b.len() && is_ident_byte(b[e]) {
                e += 1;
            }
            let po = skip_ws(b, e);
            if s == e || b.get(po) != Some(&b'(') {
                continue;
            }
            let Some(pc) = match_fwd(b, po, b'(', b')') else { continue };
            let Some(param) = wrapper_param(&m[po + 1..pc]) else { continue };
            let Some(bo) = m[pc..].find(['{', ';']).map(|p| pc + p) else { continue };
            if b[bo] != b'{' {
                continue;
            }
            let Some(bc) = match_fwd(b, bo, b'{', b'}') else { continue };
            cands.push((m[s..e].to_string(), param, bo, bc));
        }
        from = 0;
        while let Some(rel) = m[from..].find("let ") {
            let at = from + rel;
            from = at + 4;
            if at > 0 && is_ident_byte(b[at - 1]) {
                continue;
            }
            let mut s = skip_ws(b, at + 4);
            if m[s..].starts_with("mut ") {
                s = skip_ws(b, s + 4);
            }
            let mut e = s;
            while e < b.len() && is_ident_byte(b[e]) {
                e += 1;
            }
            let eq = skip_ws(b, e);
            if s == e || b.get(eq) != Some(&b'=') {
                continue;
            }
            let p1 = skip_ws(b, eq + 1);
            if b.get(p1) != Some(&b'|') {
                continue;
            }
            let Some(p2) = m[p1 + 1..].find('|').map(|p| p1 + 1 + p) else { continue };
            let Some(param) = wrapper_param(&m[p1 + 1..p2]) else { continue };
            let bo = skip_ws(b, p2 + 1);
            if b.get(bo) != Some(&b'{') {
                continue;
            }
            let Some(bc) = match_fwd(b, bo, b'{', b'}') else { continue };
            cands.push((m[s..e].to_string(), param, bo, bc));
        }
        let mut ok: Vec<String> = Vec::new();
        loop {
            let mut grew = false;
            for (name, param, bo, bc) in &cands {
                if ok.contains(name) {
                    continue;
                }
                let cx = SrcCtx { src, m, wrappers: &ok };
                let via_policy =
                    matches!(policy_for_binding(&cx, param, *bo, *bc), Some(SpawnVerdict::Policy(_)));
                let direct = {
                    let body = &src[*bo..*bc];
                    let mut hit = false;
                    let mut f = *bo;
                    while let Some(rel) = m[f..*bc].find(".creation_flags(") {
                        let dot = f + rel;
                        f = dot + 1;
                        if chain_root(m, dot).as_deref() == Some(param.as_str()) {
                            hit = true;
                        }
                    }
                    hit && (body.contains("0x0800_0000") || body.contains("0x08000000"))
                };
                if via_policy || direct {
                    ok.push(name.clone());
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        ok.sort();
        ok
    }

    /// 변수 `name` 에 `[from, to)` 안에서 창 정책이 걸리는가 — `name.….hide_console()` ·
    /// `name.….spawn_policy(등급)` · `no_console(&mut name)` · `apply_env(&mut name)`.
    fn policy_for_binding(cx: &SrcCtx, name: &str, from: usize, to: usize) -> Option<SpawnVerdict> {
        let (src, m) = (cx.src, cx.m);
        let b = m.as_bytes();
        for tok in [".hide_console(", ".spawn_policy("] {
            let mut f = from;
            while let Some(rel) = m[f..to].find(tok) {
                let dot = f + rel;
                f = dot + 1;
                if chain_root(m, dot).as_deref() != Some(name) {
                    continue;
                }
                if tok == ".hide_console(" {
                    return Some(SpawnVerdict::Policy("hide_console".into()));
                }
                let po = dot + tok.len() - 1;
                let pc = match_fwd(b, po, b'(', b')')?;
                return Some(grade_verdict(&src[po + 1..pc]));
            }
        }
        for w in cx.wrappers {
            let tok = format!("{w}(");
            let mut f = from;
            while let Some(rel) = m[f..to].find(tok.as_str()) {
                let at = f + rel;
                f = at + 1;
                if at > 0 && (is_ident_byte(b[at - 1]) || b[at - 1] == b'.') {
                    continue;
                }
                let po = at + tok.len() - 1;
                let Some(pc) = match_fwd(b, po, b'(', b')') else { continue };
                let arg = src[po + 1..pc].trim();
                if arg == format!("&mut {name}") || arg == name {
                    return Some(SpawnVerdict::Policy(w.clone()));
                }
            }
        }
        None
    }

    /// `start` 바로 앞이 `let [mut] NAME =` 이면 NAME.
    fn let_binding_before(m: &str, start: usize) -> Option<String> {
        let b = m.as_bytes();
        let k = skip_ws_back(b, start);
        if k == 0 || b[k - 1] != b'=' || (k >= 2 && matches!(b[k - 2], b'=' | b'!' | b'<' | b'>')) {
            return None;
        }
        let e = skip_ws_back(b, k - 1);
        let mut s = e;
        while s > 0 && is_ident_byte(b[s - 1]) {
            s -= 1;
        }
        if s == e {
            return None;
        }
        let name = m[s..e].to_string();
        let mut p = skip_ws_back(b, s);
        if p >= 3 && &m[p - 3..p] == "mut" && (p == 3 || !is_ident_byte(b[p - 4])) {
            p = skip_ws_back(b, p - 3);
        }
        if p >= 3 && &m[p - 3..p] == "let" && (p == 3 || !is_ident_byte(b[p - 4])) {
            Some(name)
        } else {
            None
        }
    }

    /// 블록 `{bo … bc}` 의 꼬리 식이 정확히 `name` 인가(블록 값으로 빌더가 흘러나간다).
    fn block_tail_is(m: &str, bo: usize, bc: usize, name: &str) -> bool {
        let inner = m[bo + 1..bc].trim_end();
        let Some(head) = inner.strip_suffix(name) else { return false };
        let head = head.trim_end();
        head.is_empty() || head.ends_with(';') || head.ends_with('}') || head.ends_with('{')
    }

    /// 블록 `{bo … bc}` 의 값(빌더)이 어디로 가는가 — fn 몸통이면 팩토리, `let X = { … }` 면 X 추적.
    fn follow_block_value(cx: &SrcCtx, bo: usize, bc: usize, depth: usize) -> SpawnVerdict {
        let m = cx.m;
        // fn 몸통? — bo 앞의 머리(직전 `{`·`}`·`;` 이후)에 `fn ` 이 있다.
        let head_start = m[..bo].rfind(['{', '}', ';']).map_or(0, |p| p + 1);
        let head = &m[head_start..bo];
        if let Some(fp) = head.find("fn ") {
            let name: String = head[fp + 3..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let ret = head.split("->").nth(1).unwrap_or("");
            if ret.contains("Command") && !name.is_empty() {
                return SpawnVerdict::Factory(name);
            }
            return SpawnVerdict::Violation(format!(
                "빌더가 fn `{name}` 의 꼬리로 나가지만 반환형이 Command 가 아니다 — 흐름 판독 불가"
            ));
        }
        if let Some(outer) = let_binding_before(m, bo) {
            return follow_binding(cx, &outer, bo, bc + 1, depth + 1);
        }
        SpawnVerdict::Violation("빌더가 블록 값으로 나가는데 받는 쪽을 판독할 수 없다".into())
    }

    /// 변수 `name`(스폰 지점 `site` 에서 묶임)의 창 정책을 `from` 이후 감싸는 블록 끝까지 찾는다.
    fn follow_binding(cx: &SrcCtx, name: &str, site: usize, from: usize, depth: usize) -> SpawnVerdict {
        let m = cx.m;
        if depth > 4 {
            return SpawnVerdict::Violation("빌더 재결속이 너무 깊다 — 흐름 판독 불가".into());
        }
        let b = m.as_bytes();
        let (bo, bc) = enclosing_block(b, site).unwrap_or((0, b.len()));
        if let Some(v) = policy_for_binding(cx, name, from, bc) {
            return v;
        }
        if bc < b.len() && block_tail_is(m, bo, bc, name) {
            return follow_block_value(cx, bo, bc, depth);
        }
        SpawnVerdict::Violation(format!("변수 `{name}` 에 창 정책(hide_console·spawn_policy·no_console)이 걸리지 않는다"))
    }

    /// 스폰 지점 하나를 판정한다 — `start` = 경로 시작(`std::process::Command::new(` 의 `s`),
    /// `open` = 호출 괄호 `(` 위치.
    fn classify_spawn(cx: &SrcCtx, gates: &[CfgGate], start: usize, open: usize) -> SpawnVerdict {
        let (src, m) = (cx.src, cx.m);
        let b = m.as_bytes();
        let mut gated: Option<String> = None;
        for g in gates.iter().filter(|g| g.start <= start && start < g.end) {
            if g.pred.trim() == "test" {
                return SpawnVerdict::TestOnly;
            }
            if cfg_on_windows_prod(&g.pred) == Some(false) {
                gated = Some(g.pred.trim().to_string());
            }
        }
        if let Some(p) = gated {
            return SpawnVerdict::Gated(p);
        }
        let Some(close) = match_fwd(b, open, b'(', b')') else {
            return SpawnVerdict::Violation("호출 괄호가 닫히지 않는다 — 판독 불가".into());
        };
        if src[open + 1..close].trim() == "\"explorer\"" {
            return SpawnVerdict::GuiTarget;
        }
        // ① 전진 체인 — 종결(output/spawn/status) 전에 정책이 오는가.
        let mut k = close + 1;
        loop {
            k = skip_ws(b, k);
            if k < b.len() && b[k] == b'?' {
                k += 1;
                continue;
            }
            if k >= b.len() || b[k] != b'.' || b.get(k + 1) == Some(&b'.') {
                break;
            }
            let s = skip_ws(b, k + 1);
            let mut e = s;
            while e < b.len() && is_ident_byte(b[e]) {
                e += 1;
            }
            if s == e {
                break;
            }
            let p = skip_ws(b, e);
            if b.get(p) != Some(&b'(') {
                k = e; // `.await` · 필드 접근
                continue;
            }
            let Some(pe) = match_fwd(b, p, b'(', b')') else { break };
            match &m[s..e] {
                "hide_console" => return SpawnVerdict::Policy("hide_console".into()),
                "spawn_policy" => return grade_verdict(&src[p + 1..pe]),
                "output" | "spawn" | "status" => {
                    return SpawnVerdict::Violation(
                        "익명 체인이 창 정책 없이 실행된다(hide_console/spawn_policy 부재)".into(),
                    )
                }
                _ => {}
            }
            k = pe + 1;
        }
        // ② 변수에 묶였다 → 그 변수의 후속 문장에서 정책을 찾는다.
        if let Some(name) = let_binding_before(m, start) {
            return follow_binding(cx, &name, start, k, 0);
        }
        // ③ 블록 꼬리 식 → 블록 값의 행방을 따른다(팩토리 등).
        if b.get(skip_ws(b, k)) == Some(&b'}') {
            if let Some((bo, bc)) = enclosing_block(b, start) {
                return follow_block_value(cx, bo, bc, 0);
            }
        }
        SpawnVerdict::Violation("빌더 흐름을 판독할 수 없다(변수 결속·실행·반환 어느 것도 아님)".into())
    }

    /// `needle`(`Command::new(` 또는 `팩토리(`) 호출 지점 — (경로 시작, 여는 괄호). 정의(`fn `)는 제외.
    fn call_sites(m: &str, needle: &str) -> Vec<(usize, usize)> {
        let b = m.as_bytes();
        let mut out = Vec::new();
        let mut from = 0usize;
        while let Some(rel) = m[from..].find(needle) {
            let at = from + rel;
            from = at + 1;
            if at > 0 && is_ident_byte(b[at - 1]) {
                continue;
            }
            let ws = skip_ws_back(b, at);
            if ws >= 2 && &m[ws - 2..ws] == "fn" && (ws == 2 || !is_ident_byte(b[ws - 3])) {
                continue;
            }
            let mut start = at;
            while start >= 2 && &m[start - 2..start] == "::" {
                let mut j = start - 2;
                while j > 0 && is_ident_byte(b[j - 1]) {
                    j -= 1;
                }
                if j == start - 2 {
                    break;
                }
                start = j;
            }
            out.push((start, at + needle.len() - 1));
        }
        out
    }

    fn line_of(src: &str, at: usize) -> usize {
        src[..at].bytes().filter(|&c| c == b'\n').count() + 1
    }

    /// census 결과 한 줄.
    #[derive(Debug, Clone)]
    struct SpawnSite {
        file: String,
        line: usize,
        callee: String,
        verdict: SpawnVerdict,
    }

    /// 파일 묶음 전체 census — `Command::new(` 와, 판정 중 발견된 **팩토리의 호출부**까지 판정한다.
    fn consoleless_census(files: &[(String, String)]) -> Vec<SpawnSite> {
        let prepared: Vec<(String, String, String, Vec<CfgGate>, Vec<String>)> = files
            .iter()
            .map(|(n, s)| {
                let m = mask_code(s);
                let g = collect_cfg_gates(s, &m);
                let w = derive_policy_wrappers(s, &m);
                (n.clone(), s.clone(), m, g, w)
            })
            .collect();
        let mut out: Vec<SpawnSite> = Vec::new();
        let mut needles: Vec<String> = vec!["Command::new(".to_string()];
        let mut done: Vec<String> = Vec::new();
        while let Some(needle) = needles.pop() {
            if done.contains(&needle) || done.len() > 8 {
                continue;
            }
            done.push(needle.clone());
            for (name, src, m, gates, wrappers) in &prepared {
                let cx = SrcCtx { src, m, wrappers };
                for (start, open) in call_sites(m, &needle) {
                    let verdict = classify_spawn(&cx, gates, start, open);
                    if let SpawnVerdict::Factory(f) = &verdict {
                        let nd = format!("{f}(");
                        if !done.contains(&nd) && !needles.contains(&nd) {
                            needles.push(nd);
                        }
                    }
                    out.push(SpawnSite {
                        file: name.clone(),
                        line: line_of(src, start),
                        callee: needle.trim_end_matches('(').to_string(),
                        verdict,
                    });
                }
            }
        }
        out
    }

    /// census 판정 대상 = 콘솔 없는 두 바이너리(cysd = `src/bin/cysd/**` · cys-app = `src-tauri/src/**`)
    /// 와 그 공용 lib(`src/*.rs`). 콘솔 CLI 와 전용 Claude slot 모듈은 제외한다 — 자식이 부모 콘솔을
    /// 물려받고(pane 이면 ConPTY), `run_scoped`(`ConsoleScoped`)는 사용자 명령 출력을 가리지 않으려
    /// 창 정책을 **일부러 걸지 않는다**(`ChildLifetime::ConsoleScoped` 문서).
    fn consoleless_scan_files() -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = spawn_scan_files()
            .into_iter()
            .filter(|(n, _)| !matches!(n.as_str(), "src/bin/cys.rs" | "src/bin/cys/claude_slot_cli.rs"))
            .collect();
        out.extend(rs_files_under("src-tauri/src"));
        out.sort();
        out
    }

    /// ★U5 m1(리뷰1): `Command` 별칭(`use … Command as X` · `type X = …Command`)을 금지한다.
    /// census 의 바늘은 `Command::new(` 리터럴이라 별칭 뒤(`X::new(`)에 숨은 스폰은 보지 못한다
    /// (리뷰1 M12 재현 — 별칭을 바늘에 추가하는 대신, 별칭 자체를 census 대상에서 금지해 닫는다).
    fn forbidden_command_aliases(files: &[(String, String)]) -> Vec<String> {
        let mut out = Vec::new();
        for (name, src) in files {
            let m = mask_code(src);
            let b = m.as_bytes();
            // `use … Command as X` (import alias) — 온전한 단어 `Command` 뒤에 ` as ` 가 오면 별칭이다.
            for (at, _) in m.match_indices("Command") {
                if at > 0 && is_ident_byte(b[at - 1]) {
                    continue; // `CommandBuilder` 등 접두 단어는 제외
                }
                let after = at + "Command".len();
                if b.get(after).is_some_and(|c| is_ident_byte(*c)) {
                    continue;
                }
                if m[after..].trim_start().starts_with("as ") {
                    out.push(format!(
                        "{name}:{} `Command as` 별칭 — census 바늘이 이 별칭 뒤 스폰을 보지 못한다",
                        line_of(src, at)
                    ));
                }
            }
            // `type X = …Command;` (타입 별칭)
            let mut from = 0usize;
            while let Some(rel) = m[from..].find("type ") {
                let at = from + rel;
                from = at + 1;
                if at > 0 && is_ident_byte(b[at - 1]) {
                    continue;
                }
                let Some(semi_rel) = m[at..].find(';') else { continue };
                let stmt = &m[at..at + semi_rel];
                let Some(eq) = stmt.find('=') else { continue };
                let rhs = stmt[eq + 1..].trim();
                if rhs == "Command" || rhs.ends_with("::Command") {
                    out.push(format!(
                        "{name}:{} `type … = …Command` 별칭 — census 바늘이 이 별칭 뒤 스폰을 보지 못한다",
                        line_of(src, at)
                    ));
                }
            }
        }
        out
    }

    /// ★U5 핵심 핀: 콘솔 없는 cysd·cys-app(과 공용 lib)의 모든 `Command::new(` 는 창 정책을 걸었거나,
    /// 윈도우 프로덕션 빌드에서 도달 불가(cfg)거나, GUI 대상(explorer)이다.
    ///
    /// 이 핀이 없던 동안 `accounts.rs` cmd 어댑터(`cmd /C` · `interval_secs` 주기 반복 · 부서 데몬마다)가
    /// 창 정책 없이 통과했다 — U-7 핀은 flag 를 **직접 거는 것**만 막고 **빠뜨린 것**은 초록이었다.
    #[test]
    fn consoleless_spawns_carry_window_policy() {
        // This file belongs only to the cys console CLI. Its private Windows
        // child inherits the already-open ConPTY console.
        assert!(include_str!("bin/cys.rs").contains("#[path = \"cys/claude_slot_cli.rs\"]\nmod claude_slot_cli;"));
        let slot_child = mask_code(include_str!("bin/cys/claude_slot_cli.rs"));
        assert!([".creation_flags(", ".hide_console(", ".no_console(", ".spawn_policy("].iter()
            .all(|policy| !slot_child.contains(*policy)));
        let files = consoleless_scan_files();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        for must in [
            "src-tauri/src/main.rs",
            "src/bin/cysd/accounts.rs",
            "src/bin/cysd/schedule.rs",
            "src/bin/cysd/usage.rs",
            "src/lib.rs",
        ] {
            assert!(names.contains(&must), "census 가 {must} 를 보지 못한다 — 시야가 먼 초록은 근거가 아니다");
        }
        assert!(!names.contains(&"src/bin/cys.rs"), "콘솔 CLI(cys.rs)가 대상에 섞였다 — ConsoleScoped 계약과 충돌");
        let aliases = forbidden_command_aliases(&files);
        assert!(
            aliases.is_empty(),
            "census 대상 파일에 `Command` 별칭이 있다 — census 바늘(`Command::new(`)이 별칭 뒤 스폰을 보지 \
             못해 창 정책 누락이 조용히 통과한다(리뷰1 M12). `std::process::Command` 를 직접 쓰거나 \
             hide_console/no_console 래퍼로 감싸라:\n{}",
            aliases.join("\n")
        );
        let sites = consoleless_census(&files);
        let bad: Vec<String> = sites
            .iter()
            .filter_map(|s| match &s.verdict {
                SpawnVerdict::Violation(why) => Some(format!("  {}:{} [{}] {why}", s.file, s.line, s.callee)),
                _ => None,
            })
            .collect();
        assert!(
            bad.is_empty(),
            "콘솔 없는 cysd·cys-app 의 콘솔 자식에 창 정책이 없다 — 윈도우에서 스폰마다 검은 콘솔 창이 \
             번쩍인다(주기 스폰이면 매 주기 · 부서 데몬 수만큼). 등급(ChildLifetime Attached·GroupScoped·\
             Survivor)을 정해 spawn_policy 를 걸거나(cysd 는 hide_console = Attached 별칭 · cys-app 은 \
             no_console), 맥·유닉스 전용이면 #[cfg]/cfg!() 로 가둬라. 등급과 hide_console 병용 금지 · \
             ConsoleScoped 불인정(Windows flag 0) · ConPTY(CommandBuilder) 자식은 대상 아님(NO_WINDOW = 검은 pane).\n{}",
            bad.join("\n")
        );
        // 계측 타당성 — 아무것도 안 보고 초록이 되는 길을 막는다(실측 기준 정책 39 · 가둠 27 · 2026-09-23).
        let n = |f: fn(&SpawnVerdict) -> bool| sites.iter().filter(|s| f(&s.verdict)).count();
        let policy = n(|v| matches!(v, SpawnVerdict::Policy(_)));
        let gated = n(|v| matches!(v, SpawnVerdict::Gated(_)));
        assert!(policy >= 30, "창 정책 판정 {policy}건 — 스폰 수확이 눈이 멀었다");
        assert!(gated >= 15, "cfg 가둠 판정 {gated}건 — 가둠 인식이 눈이 멀었다");
        assert!(
            sites.iter().any(|s| s.verdict == SpawnVerdict::Factory("python_command".into())),
            "lib.rs `python_command` 를 팩토리로 인식하지 못한다 — 그 호출부(동봉 python 직스폰)가 판정 밖이다"
        );
        assert!(
            sites.iter().filter(|s| s.callee == "python_command").count() >= 2,
            "팩토리 호출부(cysd main.rs phoenix self-test · auto-restore)를 따라가지 못한다"
        );
        assert!(
            sites.iter().filter(|s| s.file == "src/bin/cysd/accounts.rs").count() >= 2,
            "accounts.rs cmd 어댑터 두 분기를 판정하지 못했다(U5 결함 지점 시야 소실)"
        );
        // `hide_console` 을 창 정책으로 인정하는 근거 = 그 별칭이 `Attached`(CREATE_NO_WINDOW) 위임이다.
        let mut alias_defs = 0usize;
        for (name, src) in &files {
            let m = mask_code(src);
            let b = m.as_bytes();
            for (at, _) in m.match_indices("fn hide_console(") {
                let bo = m[at..].find('{').map(|p| at + p).expect("hide_console 정의에 몸통이 없다");
                let bc = match_fwd(b, bo, b'{', b'}').expect("hide_console 몸통이 닫히지 않는다");
                let body = &m[bo..bc];
                assert!(
                    body.contains("ChildLifetime::Attached") && !body.contains("ConsoleScoped"),
                    "{name}: hide_console 별칭이 Attached 위임이 아니다 — census 가 hide_console 을 창 정책으로 \
                     인정하는 근거가 사라졌다: {body}"
                );
                alias_defs += 1;
            }
        }
        assert!(alias_defs >= 2, "hide_console 별칭 정의(std·tokio)를 {alias_defs}건밖에 못 봤다");
    }

    /// 합성 소스 한 조각을 census 에 넣어 판정 목록을 돌려준다.
    fn census_of(src: &str) -> Vec<SpawnVerdict> {
        consoleless_census(&[("<합성>".to_string(), src.to_string())])
            .into_iter()
            .map(|s| s.verdict)
            .collect()
    }

    fn is_violation(v: &SpawnVerdict) -> bool {
        matches!(v, SpawnVerdict::Violation(_))
    }

    /// ★계측기 자기검증 — census 가 **실제로 탐지하는지**를 합성 표본과 실물 변조본으로 잰다.
    /// 수리 후 트리에는 위반이 0 이라, 탐지기가 통째로 고장 나 있어도 위 핀은 초록이다(그 침묵을 여기서 깬다).
    #[test]
    fn consoleless_census_detectors_actually_detect() {
        // ⓐ 익명 체인이 정책 없이 실행 → 적발
        let a = census_of("fn f() {\n    let _ = std::process::Command::new(\"cmd\").args([\"/C\", x]).output();\n}\n");
        assert_eq!(a.len(), 1, "ⓐ 지점 수: {a:?}");
        assert!(is_violation(&a[0]), "ⓐ 누락을 못 잡는다: {a:?}");
        // ⓑ 같은 체인에 hide_console → 통과
        let b = census_of(
            "fn f() {\n    let _ = tokio::process::Command::new(\"cmd\").args([\"/C\", x]).hide_console().output();\n}\n",
        );
        assert_eq!(b, vec![SpawnVerdict::Policy("hide_console".into())], "ⓑ: {b:?}");
        // ⓒ 문장 단위 cfg(macOS · 비 macOS·비 윈도우) → 가둠(반박 D3 — 실제 면제 지점의 형태)
        let c = census_of(
            "fn f() {\n    #[cfg(target_os = \"macos\")]\n    let r = std::process::Command::new(\"open\").arg(p).spawn();\n    \
             #[cfg(not(any(target_os = \"macos\", target_os = \"windows\")))]\n    \
             let r = std::process::Command::new(\"xdg-open\").arg(p).spawn();\n}\n",
        );
        assert!(c.len() == 2 && c.iter().all(|v| matches!(v, SpawnVerdict::Gated(_))), "ⓒ 문장 단위 cfg: {c:?}");
        // ⓓ 함수 단위 cfg + 반환형 제네릭 쉼표(`Result<(), E>`) — 가둠이 함수 끝까지 유지
        let d = census_of(
            "#[cfg(unix)]\npub fn g(a: &str) -> Result<(), E> {\n    let x = 1;\n    \
             let out = std::process::Command::new(\"cp\").arg(a).output();\n}\n",
        );
        assert!(d.len() == 1 && matches!(d[0], SpawnVerdict::Gated(_)), "ⓓ 함수 cfg: {d:?}");
        // ⓔ ConPTY 빌더(CommandBuilder)는 창 정책 대상이 아니다(검사 제외 — NO_WINDOW 는 검은 pane)
        assert!(census_of("fn f() { let c = portable_pty::CommandBuilder::new(\"bash\"); }\n").is_empty(), "ⓔ");
        // ⓕ ConsoleScoped 등급은 불인정(Windows flag 0 · 반박 D2)
        let f = census_of(
            "fn f() {\n    let mut cmd = std::process::Command::new(\"x\");\n    \
             cmd.spawn_policy(cys::ChildLifetime::ConsoleScoped);\n    cmd.spawn();\n}\n",
        );
        assert!(is_violation(&f[0]) && format!("{f:?}").contains("ConsoleScoped"), "ⓕ: {f:?}");
        // ⓖ 변수 결속 + 후속 문장의 hide_console(메서드 체인 경유) → 통과
        let g = census_of(
            "fn f() {\n    let mut c = tokio::process::Command::new(shell);\n    \
             c.arg(flag).arg(command).hide_console();\n    c.output();\n}\n",
        );
        assert_eq!(g, vec![SpawnVerdict::Policy("hide_console".into())], "ⓖ: {g:?}");
        // ⓗ 래퍼는 이름이 아니라 몸통으로 인정 — 진짜 래퍼 통과 · 이름만 같은 가짜 래퍼 적발 · 래퍼를 부르는 클로저 통과
        let real = "fn no_console(cmd: &mut std::process::Command) {\n    #[cfg(windows)]\n    {\n        \
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;\n        cmd.creation_flags(CREATE_NO_WINDOW);\n    }\n}\n\
                    fn f() {\n    let mut c = std::process::Command::new(\"bash\");\n    no_console(&mut c);\n    c.output();\n}\n";
        assert_eq!(census_of(real), vec![SpawnVerdict::Policy("no_console".into())], "ⓗ 진짜 래퍼");
        let fake = "fn no_console(cmd: &mut std::process::Command) {\n    let _ = cmd;\n}\n\
                    fn f() {\n    let mut c = std::process::Command::new(\"bash\");\n    no_console(&mut c);\n    c.output();\n}\n";
        assert!(is_violation(&census_of(fake)[0]), "ⓗ 몸통에 정책이 없는 가짜 래퍼를 인정했다");
        let chained = "fn inner(cmd: &mut std::process::Command) {\n    cmd.spawn_policy(crate::ChildLifetime::Attached);\n}\n\
                       fn f() {\n    let apply = |cmd: &mut std::process::Command| {\n        cmd.env(\"A\", \"1\");\n        \
                       inner(cmd);\n    };\n    let mut c = std::process::Command::new(\"tool\");\n    apply(&mut c);\n    c.output();\n}\n";
        assert_eq!(census_of(chained), vec![SpawnVerdict::Policy("apply".into())], "ⓗ 래퍼를 부르는 클로저");
        // ⓘ 조기 반환 가둠: `if cfg!(windows) { return … }` 뒤는 윈도우 도달 불가(usage.rs lsof 형태)
        let i = census_of(
            "fn f() -> Option<u8> {\n    if cfg!(windows) {\n        return None;\n    }\n    \
             let out = std::process::Command::new(\"lsof\").output().ok()?;\n    None\n}\n",
        );
        assert!(matches!(i[0], SpawnVerdict::Gated(_)), "ⓘ 조기 반환: {i:?}");
        // …반환이 아닌 cfg! 블록 뒤는 가둠이 아니다(안전측)
        let i2 = census_of(
            "fn f() -> Option<u8> {\n    if cfg!(windows) {\n        log();\n    }\n    \
             let out = std::process::Command::new(\"lsof\").output().ok()?;\n    None\n}\n",
        );
        assert!(is_violation(&i2[0]), "ⓘ 반환 없는 cfg! 블록 뒤를 가둠으로 오판: {i2:?}");
        // …`return_noop()` 처럼 `return` 으로 시작하는 함수 **호출**은 조기 반환이 아니다(리뷰1 M13).
        let i3 = census_of(
            "fn f() {\n    if cfg!(windows) {\n        return_noop();\n    }\n    \
             let out = std::process::Command::new(\"lsof\").output();\n}\n",
        );
        assert!(is_violation(&i3[0]), "ⓘ `return_noop()` 호출을 조기 반환으로 오인해 가둠 처리했다: {i3:?}");
        // ⓣ 제네릭 반환형이 있는 타입 표기 `let` 문장의 cfg 가둠(리뷰1 M1 · WP-D open_privacy_settings 형태) —
        // `Result<(), String>` 의 제네릭 쉼표를 문장 끝으로 오판하면 안 된다.
        let t = census_of(
            "fn f() {\n    #[cfg(target_os = \"macos\")]\n    let r: Result<(), String> = \
             std::process::Command::new(\"/usr/bin/open\").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string());\n}\n",
        );
        assert!(t.len() == 1 && matches!(t[0], SpawnVerdict::Gated(_)), "ⓣ 타입 표기 let 문장의 cfg 가둠: {t:?}");
        // …클로저 인자 쉼표(`|a, b|`)도 같은 이유로 문장 끝으로 오판하면 안 된다.
        let t2 = census_of(
            "fn f() {\n    #[cfg(target_os = \"macos\")]\n    let r = {\n        let apply = |a, b| a + b;\n        \
             std::process::Command::new(\"open\").arg(apply(1, 2).to_string()).spawn()\n    };\n}\n",
        );
        assert!(t2.len() == 1 && matches!(t2[0], SpawnVerdict::Gated(_)), "ⓣ 클로저 인자 쉼표의 cfg 가둠: {t2:?}");
        // ── 별칭 금지(리뷰1 M12) — `Command as` 별칭 임포트·`type` 별칭은 census 대상 파일에서 금지된다.
        let alias_import = forbidden_command_aliases(&[(
            "<합성>".to_string(),
            "use std::process::Command as TCmd;\nfn f() {\n    let _ = TCmd::new(\"cmd\").output();\n}\n"
                .to_string(),
        )]);
        assert_eq!(alias_import.len(), 1, "`Command as` 별칭 임포트를 놓쳤다: {alias_import:?}");
        let alias_type = forbidden_command_aliases(&[(
            "<합성>".to_string(),
            "type TCmd = std::process::Command;\nfn f() {\n    let _ = TCmd::new(\"cmd\").output();\n}\n"
                .to_string(),
        )]);
        assert_eq!(alias_type.len(), 1, "`type … = …Command` 별칭을 놓쳤다: {alias_type:?}");
        assert!(
            forbidden_command_aliases(&[(
                "<합성>".to_string(),
                "fn f(cmd: &mut std::process::Command) { let _ = cmd; }\n".to_string()
            )])
            .is_empty(),
            "`Command` 를 언급만 하는 정상 코드를 별칭으로 오판했다"
        );
        // ⓙ `if cfg!(windows) {A} else {B}` — B 는 가둠, A 는 판정 대상(accounts.rs 형태)
        let j = census_of(
            "fn f() {\n    let fut = if cfg!(windows) {\n        tokio::process::Command::new(\"cmd\").args([\"/C\", c]).output()\n    \
             } else {\n        tokio::process::Command::new(\"sh\").args([\"-c\", c]).output()\n    };\n}\n",
        );
        assert!(is_violation(&j[0]) && matches!(j[1], SpawnVerdict::Gated(_)), "ⓙ: {j:?}");
        // ⓚ 블록 값 재결속(channels.rs 형태) — 바깥 변수의 등급 선언까지 따라간다
        let k = census_of(
            "fn f() {\n    #[cfg(windows)]\n    let mut cmd = {\n        let mut c = std::process::Command::new(\"cmd\");\n        \
             c.arg(\"/C\");\n        c\n    };\n    cmd.spawn_policy(cys::ChildLifetime::GroupScoped);\n    cmd.spawn();\n}\n",
        );
        assert_eq!(k, vec![SpawnVerdict::Policy("spawn_policy(GroupScoped)".into())], "ⓚ: {k:?}");
        // ⓛ 팩토리 — 정의는 Factory, 정책 없는 호출부는 적발, 정책 있는 호출부는 통과
        let l = census_of(
            "pub fn mk<S: AsRef<str>>(p: S) -> std::process::Command {\n    let mut c = std::process::Command::new(p);\n    \
             c.env(\"A\", \"1\");\n    c\n}\nfn bad() {\n    let _ = mk(\"py\").arg(\"x\").output();\n}\n\
             fn good() {\n    let _ = cys::mk(\"py\").arg(\"x\").hide_console().output();\n}\n",
        );
        assert_eq!(l.len(), 3, "ⓛ 팩토리 호출부를 따라가지 못한다: {l:?}");
        assert_eq!(l[0], SpawnVerdict::Factory("mk".into()), "ⓛ: {l:?}");
        assert_eq!(l.iter().filter(|v| is_violation(v)).count(), 1, "ⓛ: {l:?}");
        // ⓜ 주석·문자열·raw 문자열 속 언급은 스폰이 아니다
        assert!(
            census_of(
                "// std::process::Command::new(\"x\").output()\nconst S: &str = \"Command::new(\\\"x\\\").output()\";\n\
                 const R: &str = r#\"Command::new(\"y\")\"#;\n"
            )
            .is_empty(),
            "ⓜ 주석·문자열을 코드로 읽는다"
        );
        // ⓝ explorer = GUI 서브시스템 대상(콘솔 할당 없음)
        assert_eq!(
            census_of("fn f() {\n    let r = std::process::Command::new(\"explorer\").arg(p).spawn();\n}\n"),
            vec![SpawnVerdict::GuiTarget],
            "ⓝ"
        );
        // ⓞ 테스트 모듈은 출하되지 않는다
        assert_eq!(
            census_of("#[cfg(test)]\nmod t {\n    fn x() { let _ = std::process::Command::new(\"x\").output(); }\n}\n"),
            vec![SpawnVerdict::TestOnly],
            "ⓞ"
        );
        // ⓟ 윈도우 전용 cfg 는 가둠이 아니다(바로 그 플랫폼이다)
        assert!(
            is_violation(&census_of("fn f() {\n    #[cfg(windows)]\n    let r = std::process::Command::new(\"cmd\").arg(x).spawn();\n}\n")[0]),
            "ⓟ"
        );
        // ⓠ 모르는 술어(debug_assertions)는 가둠으로 치지 않는다(안전측)
        assert!(
            is_violation(&census_of("fn f() {\n    #[cfg(debug_assertions)]\n    let r = std::process::Command::new(\"x\").spawn();\n}\n")[0]),
            "ⓠ"
        );
        // ⓡ 변수 등급(리터럴 아님)은 판독 불가 → 적발
        assert!(
            is_violation(&census_of("fn f(level: L) {\n    let mut c = std::process::Command::new(\"x\");\n    c.spawn_policy(level);\n    c.spawn();\n}\n")[0]),
            "ⓡ"
        );
        // ⓢ 다른 변수에 건 정책은 이 변수의 정책이 아니다
        assert!(
            is_violation(&census_of("fn f() {\n    let mut c = std::process::Command::new(\"x\");\n    other.hide_console();\n    c.spawn();\n}\n")[0]),
            "ⓢ"
        );
        // ── 변조 대조(실물) — 실제 파일에서 정책 하나를 지우면 **정확히 그 1건**이 적색이어야 한다.
        let files = consoleless_scan_files();
        let get = |n: &str| {
            files
                .iter()
                .find(|(f, _)| f == n)
                .map(|(_, s)| s.clone())
                .unwrap_or_else(|| panic!("{n} 를 읽지 못했다"))
        };
        for (file, from, to, label) in [
            (
                "src/bin/cysd/accounts.rs",
                ".args([\"/C\", &cmd]).hide_console().output()",
                ".args([\"/C\", &cmd]).output()",
                "U5 cmd 어댑터 창 정책 제거",
            ),
            (
                "src/bin/cysd/schedule.rs",
                "c.arg(flag).arg(&line).envs(vars).hide_console();",
                "c.arg(flag).arg(&line).envs(vars);",
                "1분 tick 루트(fire_command) 창 정책 제거",
            ),
            (
                "src/bin/cysd/channels.rs",
                "cmd.spawn_policy(cys::ChildLifetime::GroupScoped);",
                "cmd.spawn_policy(cys::ChildLifetime::ConsoleScoped);",
                "채널 브리지 등급을 ConsoleScoped(flag 0)로 강등",
            ),
        ] {
            let orig = get(file);
            assert_eq!(
                orig.matches(from).count(),
                1,
                "{label}: 변조 앵커가 {file} 에 정확히 1건 있어야 한다(수리가 되돌려졌거나 형태가 바뀌었다 — \
                 형태가 바뀌었으면 이 앵커도 함께 옮겨라)"
            );
            let viol = |src: String| {
                consoleless_census(&[(file.to_string(), src)])
                    .into_iter()
                    .filter(|s| matches!(s.verdict, SpawnVerdict::Violation(_)))
                    .map(|s| format!("{}:{} {:?}", s.file, s.line, s.verdict))
                    .collect::<Vec<_>>()
            };
            assert!(viol(orig.clone()).is_empty(), "{label}: 원본이 이미 적색이다");
            let bad = viol(orig.replacen(from, to, 1));
            assert_eq!(bad.len(), 1, "{label}: 변조본 적발 {}건(기대 1) — 실물 형태 앞에서 census 가 눈이 멀었다: {bad:?}", bad.len());
        }
    }

    /// hex 토큰이 **creation-flag 문맥**에 있는가(리뷰1 m5) — ① `creation_flags(` 호출의 인자 안이거나
    /// ② `const`/`static` 정의문의 좌변 이름에 `PROCESS`·`CONSOLE` 이 들어간 플래그 상수 선언 안.
    /// 문맥 밖의 hex(예: `FILE_ATTRIBUTE_DIRECTORY = 0x00000010`)는 무관한 Win32 상수라 걸지 않는다.
    fn hex_in_creation_flag_context(m: &str, at: usize) -> bool {
        let b = m.as_bytes();
        let mut from = 0usize;
        while let Some(rel) = m[from..].find("creation_flags(") {
            let call_at = from + rel;
            from = call_at + 1;
            if call_at > 0 && is_ident_byte(b[call_at - 1]) {
                continue;
            }
            let po = call_at + "creation_flags".len();
            if let Some(pc) = match_fwd(b, po, b'(', b')') {
                if po <= at && at < pc {
                    return true;
                }
            }
        }
        let stmt_start = m[..at].rfind([';', '{', '}']).map_or(0, |p| p + 1);
        let stmt_end = m[at..].find(';').map_or(m.len(), |p| at + p + 1);
        let stmt = m[stmt_start..stmt_end].trim_start();
        let is_flag_const = (stmt.starts_with("const ")
            || stmt.starts_with("pub const ")
            || stmt.starts_with("static ")
            || stmt.starts_with("pub static "))
            && (stmt.contains("PROCESS") || stmt.contains("CONSOLE"));
        is_flag_const
    }

    /// 콘솔을 **떼어 내는** 생성 flag(자손 전부가 번쩍이게 만든다)가 프로덕션에 0건인가 — 코드 안(주석·문자열
    /// 제외)의 `DETACHED_PROCESS`·`CREATE_NEW_CONSOLE` 이름과, **creation-flag 문맥**의 그 값 hex 표기
    /// (리뷰1 m5 — 문맥 없이 전역으로 걸면 무관한 미래 Win32 상수와 충돌한다).
    fn detaching_flag_hits(src: &str) -> Vec<String> {
        let m = mask_code(src);
        let gates = collect_cfg_gates(src, &m);
        let hidden = |at: usize| gates.iter().any(|g| g.start <= at && at < g.end && g.pred.trim() == "test");
        let mut out = Vec::new();
        for tok in ["DETACHED_PROCESS", "CREATE_NEW_CONSOLE"] {
            for (at, _) in m.match_indices(tok) {
                if hidden(at) {
                    continue;
                }
                out.push(format!("{}행 `{tok}`", line_of(src, at)));
            }
        }
        for tok in ["0x0000_0008", "0x00000008", "0x0000_0010", "0x00000010"] {
            for (at, _) in m.match_indices(tok) {
                if hidden(at) || !hex_in_creation_flag_context(&m, at) {
                    continue;
                }
                out.push(format!("{}행 `{tok}`(creation flag 문맥)", line_of(src, at)));
            }
        }
        out
    }

    /// ★U5 T3: 어느 층에서도 `DETACHED_PROCESS`·`CREATE_NEW_CONSOLE` 를 쓰지 않는다.
    /// `CREATE_NO_WINDOW` 로 띄운 자식의 자손은 숨은 콘솔을 **물려받아** 창이 없다(루트만 숨기면 된다).
    /// 반대로 DETACHED 로 띄운 자식은 콘솔이 없어서, 그 **손자들이 매번 새 콘솔 창을 받는다**(번쩍임의 증폭기).
    #[test]
    fn no_console_detaching_flags_in_production() {
        // 계측 자기검증 — 코드는 잡고, 주석·테스트 모듈은 놓는다.
        assert_eq!(detaching_flag_hits("fn f(c: &mut C) { c.creation_flags(DETACHED_PROCESS); }\n").len(), 1);
        assert_eq!(detaching_flag_hits("fn f(c: &mut C) { c.creation_flags(0x0000_0010); }\n").len(), 1);
        assert!(detaching_flag_hits("// DETACHED_PROCESS 는 금지\nconst S: &str = \"CREATE_NEW_CONSOLE\";\n").is_empty());
        assert!(detaching_flag_hits("#[cfg(test)]\nmod t {\n    const X: u32 = DETACHED_PROCESS;\n}\n").is_empty());
        // 리뷰1 m5: PROCESS/CONSOLE 계열 상수 정의의 hex 는 문맥으로 잡는다 …
        assert_eq!(
            detaching_flag_hits("const HIDDEN_PROCESS_FLAG: u32 = 0x0000_0008;\n").len(),
            1,
            "PROCESS 계열 상수 정의 문맥의 hex 를 놓쳤다"
        );
        // …그러나 creation-flag 문맥도 PROCESS/CONSOLE 이름도 아닌 무관한 Win32 상수는 오탐하지 않는다
        // (리뷰1 예시: FILE_ATTRIBUTE_DIRECTORY = 0x00000010).
        assert!(
            detaching_flag_hits("const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x00000010;\n").is_empty(),
            "무관한 Win32 상수(FILE_ATTRIBUTE_DIRECTORY)를 콘솔 분리 flag 로 오판했다"
        );
        assert!(
            detaching_flag_hits("fn f() { let flags = 0x0000_0008; let _ = flags; }\n").is_empty(),
            "creation_flags(·PROCESS/CONSOLE 상수 어느 문맥도 아닌 bare hex 를 오판했다"
        );
        let mut files = spawn_scan_files();
        files.extend(rs_files_under("src-tauri/src"));
        assert!(files.iter().any(|(n, _)| n == "src/bin/cys.rs"), "콘솔 CLI 도 이 금지의 대상이다(시야 확인)");
        for (name, src) in &files {
            let hits = detaching_flag_hits(src);
            assert!(
                hits.is_empty(),
                "{name}: 콘솔 분리 flag — 그 자식의 자손마다 새 콘솔 창이 번쩍인다. 창을 숨기려면 \
                 ChildLifetime 등급(Attached = CREATE_NO_WINDOW)을 써라: {hits:?}"
            );
        }
    }

    /// ★U5 T4 · ④ 회귀 핀: ConPTY(pane) 자식에는 `CREATE_NO_WINDOW` 를 **절대** 걸지 않는다.
    ///
    /// 056a2ea5 가 "Win11 검은 창 flash 차단" 이라며 이 flag 를 넣었고, 자식이 pseudoconsole 대신 숨은
    /// 콘솔에 붙어 셸 출력이 pane 에 영영 닿지 않는 **검은 pane** 이 됐다(22ff28f6 원복). 그런데
    /// `Cargo.toml` 의 벤더링 주석은 원복 뒤에도 "CREATE_NO_WINDOW 추가"라고 적혀 있었다 — "검은 창"을
    /// 쫓는 사람을 정확히 ④ 회귀로 이끄는 함정(반박 D5). 코드와 주석을 함께 잠근다.
    #[test]
    fn conpty_children_never_get_create_no_window() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let pc = std::fs::read_to_string(root.join("vendor/portable-pty/src/win/psuedocon.rs"))
            .expect("psuedocon.rs 를 읽지 못했다 — 측정 불능은 통과가 아니다");
        let m = mask_code(&pc);
        let b = m.as_bytes();
        let calls: Vec<usize> = m
            .match_indices("CreateProcessW(")
            .map(|(at, _)| at)
            .filter(|&at| at == 0 || !is_ident_byte(b[at - 1]))
            .collect();
        assert_eq!(calls.len(), 1, "ConPTY 자식 생성 호출(CreateProcessW)이 {}건 — 핀이 볼 대상을 잃었다", calls.len());
        let po = calls[0] + "CreateProcessW".len();
        let pe = match_fwd(b, po, b'(', b')').expect("CreateProcessW 인자가 닫히지 않는다");
        let args = &m[po..pe];
        assert!(
            args.contains("EXTENDED_STARTUPINFO_PRESENT"),
            "pseudoconsole 첨부 flag 소실 — 핀이 엉뚱한 호출을 보고 있다: {args}"
        );
        for bad in ["CREATE_NO_WINDOW", "0x0800_0000", "0x08000000", "DETACHED_PROCESS", "CREATE_NEW_CONSOLE"] {
            assert!(
                !args.contains(bad),
                "ConPTY 자식 생성 flag 에 `{bad}` — 자식이 pseudoconsole 대신 다른 콘솔에 붙어 **검은 pane**(④ · 22ff28f6)"
            );
        }
        assert!(
            !m.contains("CREATE_NO_WINDOW"),
            "psuedocon.rs 코드에 CREATE_NO_WINDOW 가 들어왔다(주석 밖) — 재유입의 첫 걸음이다(④ 검은 pane)"
        );
        let cargo = std::fs::read_to_string(root.join("Cargo.toml")).expect("Cargo.toml 을 읽지 못했다");
        let dep = cargo.find("portable-pty = ").expect("portable-pty 의존성 줄 소실");
        let comment: String = cargo[..dep]
            .lines()
            .rev()
            .take_while(|l| l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !comment.contains("CREATE_NO_WINDOW 추가") && !comment.contains("flash 차단"),
            "Cargo.toml portable-pty 주석이 여전히 'ConPTY 자식에 CREATE_NO_WINDOW 추가'를 설계 의도로 적는다 — \
             코드(22ff28f6 원복)와 정반대라 ④ 검은 pane 회귀로 이끈다:\n{comment}"
        );
        assert!(
            comment.contains("CREATE_NO_WINDOW 금지"),
            "Cargo.toml portable-pty 주석에 ConPTY 자식 CREATE_NO_WINDOW 금지 문구가 없다:\n{comment}"
        );
        // 리뷰1 m2: 바로 위 블록만 보면 다른 곳(예: 워크스페이스 `exclude` 옆 주석)에 같은 함정 문구가
        // 남아도 놓친다 — Cargo.toml 전체 주석 줄에서 "flash 수정"·"flash 차단"·"CREATE_NO_WINDOW 추가"
        // 를 금지한다(실제로 3행에 "flash 수정 패치"가 남아 있었다 — "flash 차단"만 보던 위 검사를 통과했다).
        let stray: Vec<&str> = cargo
            .lines()
            .filter(|l| l.trim_start().starts_with('#'))
            .filter(|l| l.contains("flash 수정") || l.contains("flash 차단") || l.contains("CREATE_NO_WINDOW 추가"))
            .collect();
        assert!(
            stray.is_empty(),
            "Cargo.toml 주석에 ConPTY 'CREATE_NO_WINDOW 추가/flash 수정·차단' 함정 문구가 남아 있다 — \
             검은 창을 쫓는 사람을 ④ 검은 pane 회귀로 이끈다: {stray:?}"
        );
    }
}

/// ★(0.14.44 · B3) 오피스 브리지 건강 확인 도우미 시험 — 가짜 서버(로컬 소켓 · 스레드)로 탐침의 정의(접속 → 0.3초 → 요청 → 5초 · min(CL,64KB))를 잰다. 프로세스를 띄우지 않는다.
#[cfg(test)]
mod bridge_probe_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    /// 한 접속만 받는 가짜 서버 — 접속과 요청 도착 사이의 간격을 재고 `reply` 를 돌려준다(`None` 이면 답하지 않고 붙들고 있는다).
    fn serve(reply: Option<Vec<u8>>, hold_ms: u64) -> (u16, std::thread::JoinHandle<(Duration, String)>) {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().expect("accept");
            let t0 = Instant::now();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let gap = t0.elapsed();
            let req = String::from_utf8_lossy(buf.get(..n).unwrap_or(&[])).into_owned();
            if let Some(r) = reply {
                let _ = s.write_all(&r);
            }
            std::thread::sleep(Duration::from_millis(hold_ms));
            (gap, req)
        });
        (port, h)
    }

    fn http(status: u16, body: &str) -> Vec<u8> {
        format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}", body.len()).into_bytes()
    }

    #[test]
    fn probe_waits_300ms_after_connect_and_sends_get_with_host() {
        let (port, h) = serve(Some(http(200, r#"{"ok":true}"#)), 0);
        let r = bridge_probe_get(port, "/health").expect("응답");
        assert_eq!((r.status, r.complete), (200, true));
        assert_eq!(r.body, br#"{"ok":true}"#);
        let (gap, req) = h.join().expect("join");
        assert!(gap >= Duration::from_millis(280), "접속 직후에 요청을 보냈다({gap:?}) — 표식 상태를 가려내지 못한다");
        assert!(req.starts_with("GET /health HTTP/1.1\r\n") && req.contains("Host: 127.0.0.1:"), "{req}");
    }

    #[test]
    fn immediate_request_has_no_wait_and_carries_headers() {
        let (port, h) = serve(Some(http(403, r#"{"error":"bad_key"}"#)), 0);
        let r = bridge_probe_request(port, "/peek?key=none", &[("X-HUD-Token", "abc")], 0, 3000).expect("응답");
        assert_eq!(r.status, 403);
        let (gap, req) = h.join().expect("join");
        assert!(gap < Duration::from_millis(250), "접속 직후의 요청이 늦었다({gap:?})");
        assert!(req.contains("X-HUD-Token: abc\r\n"), "{req}");
    }

    #[test]
    fn probe_gives_up_within_the_budget_when_the_server_never_answers() {
        let (port, h) = serve(None, 1500);
        let t0 = Instant::now();
        let r = bridge_probe_request(port, "/health", &[], 0, 600);
        assert_eq!(r, Err(BridgeProbeError::NoResponse));
        assert!(t0.elapsed() < Duration::from_millis(1400), "상한을 넘겨 기다렸다: {:?}", t0.elapsed());
        let _ = h.join();
    }

    #[test]
    fn probe_reports_no_connect_when_nothing_listens() {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        drop(l);
        assert_eq!(bridge_probe_get(port, "/health"), Err(BridgeProbeError::NoConnect));
    }

    /// 64KB 를 넘는 본문은 읽지 않고 성공으로 친다(`/world` 폴백이 좌석이 많으면 64KB 를 넘는다 — 독립 검증 X6) · 본문이 모자라게 끊기면 `complete=false`.
    #[test]
    fn probe_caps_the_body_at_64kb_and_flags_truncated_replies() {
        let big = "x".repeat(200_000);
        let (port, h) = serve(Some(http(200, &big)), 200);
        let r = bridge_probe_request(port, "/world", &[], 0, 3000).expect("응답");
        assert!(r.complete && r.status == 200);
        assert_eq!(r.body.len(), BRIDGE_PROBE_BODY_CAP, "min(Content-Length, 64KB) 바이트만 받는다");
        let _ = h.join();
        // Content-Length 보다 적게 보내고 닫는다 — 끊긴 응답.
        let mut cut = http(200, &"y".repeat(100));
        cut.truncate(cut.len() - 40);
        let (port, h) = serve(Some(cut), 0);
        let r = bridge_probe_request(port, "/world", &[], 0, 3000).expect("응답");
        assert_eq!((r.status, r.complete), (200, false));
        let _ = h.join();
    }

    /// 머리 끝을 보내지 않고 계속 쏟아내는 상대 — 16KB 를 넘으면 상한(5초)을 기다리지 않고 `BadReply`.
    #[test]
    fn probe_rejects_an_endless_header_without_waiting_for_the_budget() {
        let junk = vec![b'a'; 64 * 1024];
        let (port, h) = serve(Some(junk), 300);
        let t0 = Instant::now();
        assert_eq!(bridge_probe_request(port, "/health", &[], 0, 5000), Err(BridgeProbeError::BadReply));
        assert!(t0.elapsed() < Duration::from_millis(2500), "{:?}", t0.elapsed());
        let _ = h.join();
    }

    #[test]
    fn parse_head_reads_status_and_length() {
        assert_eq!(bridge_parse_head(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"), Some((404, Some(0), 45)));
        assert_eq!(bridge_parse_head(b"HTTP/1.0 200 OK\r\nX: y\r\n\r\nbody"), Some((200, None, 25)));
        assert_eq!(bridge_parse_head(b"HTTP/1.1 200 OK\r\nContent-Le"), None, "머리가 다 오지 않았다");
        assert_eq!(bridge_parse_head(b"garbage\r\n\r\n"), None);
    }
}


// ★A-PRIME-S1 — 비동기 휴지통 미리보기 잡 식별자(`jobId`↔`job_id`) 이름 결박 핀 —
// 테스트 전용 모듈(프로덕션 코드 0행). 화면·Tauri·데몬 세 소스를 읽어 **양쪽에서 꺼내 대조**한다.
// 파일 맨 끝에 두는 것은 cysd 쪽 테스트 전용 모듈 규약과 같은 이유다(첫 `#[cfg(test)]` 앵커).
#[cfg(test)]
mod job_name_binding_tests;

// ★0.15.3 ROTATE-STALE-ROLE — seat identity scrub pins (test-only module).
#[cfg(test)]
mod seat_identity_scrub_tests;

// ★A5795 (CEO A5876) — the census of what a Windows user is promised about the owner's approval (test-only module).
#[cfg(test)]
mod windows_approval_promises_tests;

// A4578 M3 (head ruling 5): the shared base bootstrap; slice code since A5 P1 (was a RED stub).
/// A4578 M3: the base service task as found before a first start.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BaseTaskState {
    Missing,
    Stale,
    Present,
}
/// A4578 M3: one step of the base bootstrap that the app and the CLI share.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub enum BootstrapStep {
    Register,
    Repair,
    Run,
    WaitBase,
    DirectStart,
    Line(String),
}
/// A4578 M3 (ruling 5; A5 P1): register or repair the base task BEFORE its first run, run it, wait for the base. A failed
/// registration gives one line and ONE direct start, and never runs a task that is not there. `cys daemon start` and the
/// app's first start (src-tauri main.rs `bootstrap_start`) follow this plan.
#[doc(hidden)]
pub fn base_bootstrap_plan(task: BaseTaskState, registration_failed: bool) -> Vec<BootstrapStep> {
    if registration_failed {
        let service = if cfg!(target_os = "macos") {
            "its own macOS service (launchd)"
        } else if cfg!(windows) {
            "its scheduled task"
        } else {
            "a service"
        };
        let fix = if cfg!(any(target_os = "macos", windows)) { " - fix: cys daemon install" } else { "" };
        let line = format!("cysd starts without {service}: it will not come back by itself after a crash or a logout{fix}");
        return vec![BootstrapStep::Line(line), BootstrapStep::DirectStart, BootstrapStep::WaitBase];
    }
    let first = match task {
        BaseTaskState::Missing => Some(BootstrapStep::Register),
        BaseTaskState::Stale => Some(BootstrapStep::Repair),
        BaseTaskState::Present => None,
    };
    first.into_iter().chain([BootstrapStep::Run, BootstrapStep::WaitBase]).collect()
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "cli_path_bridge/tests.rs"]
mod cli_path_bridge_tests;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "cli_path_bridge/transaction_tests.rs"]
mod cli_path_bridge_transaction_tests;
