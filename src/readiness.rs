//! ready 술어 단일화 (U-13) — "지금 이 pane 에 지침을 넣어도 되는가" 의 **유일한 판정처**.
//!
//! ## 이 단위가 고치는 결함 (실측 2026-08-23 · macOS Claude Code 2.1.241 PTY 캡처 + Windows 실기)
//!
//! 첫기동 관문 6종(테마 → 로그인방식 → OAuth → 폴더신뢰 → **면책** → 새기능안내) **전부에
//! `❯` 가 있다**. 그 문자는 `agents.json` 의 claude `ready_marker` 와 **같은 문자**이고, 관문
//! 화면은 기동 직후 **신규 출력**으로 그려진다. 그래서
//!   ① 델타(커서 이후 신규 출현분) 우선 규칙은 관문 화면을 배제하지 못한다 — 배제되는 것은
//!      **잔존** ❯ 뿐이다(cys.rs 의 종전 주석 "잔존 ❯ 오탐이 원리상 불가능한 유일한 판정" 은
//!      실측으로 **반증**됐다).
//!   ② 게다가 안전 밸브(`agent_alive` 커널 사실)가 마커 분기보다 **먼저** 평가되므로,
//!      마커 축만 고쳐도 판정은 하나도 바뀌지 않는다.
//!   ③ 두 번째 소비처 `adapter_ready` 는 `scrollback_tail.contains(marker)` 한 줄이고 가드가 0이다.
//! 그 결과가 실사고다: 64~118KB 디렉티브가 **테마 선택기에 붙여넣어지고**, 그 붙여넣기의
//! Return 이 면책 창(기본 포커스 `No, exit`)을 눌러 **좌석이 rc 1 로 죽는다**.
//!
//! ## 판정식
//!
//! ```text
//! ready = (입력활성 증거 있음) ∧ (관문 문면 부재)
//! ```
//!
//! 두 항 모두 **호출부가 관측해 넘긴 값**으로만 계산한다. 이 모듈은 파일·시계·전역·env 를
//! 판정 중에 읽지 않는다 — `Observed` 가 **판정 입력의 전량**이다(숨은 입력 금지). 그래서
//! 진리표가 실기 없이 돈다.
//!
//! ## 안전 밸브는 삭제되지 않았다 (치명위험 ④)
//!
//! 밸브(`agent_alive` = 데몬이 커널 프로세스 표에서 관측한 사실)는 "**영구 오부정 불가능성**"
//! 을 보증한다 — 델타 매칭 가정이 어떤 벤더 버전에서 깨져도 살아있는 pane 이 전부 닫히는
//! 방향으로는 가지 않게 하는 장치다. 이 단위는 밸브를 **없애지 않고**, 밸브에 관문 AND 항을
//! 건다. 그리고 그 AND 항은 **밸브 블록 밖**(여기 판정부)에서 계산된다 — cys.rs 의 밸브 배선이
//! 화면 텍스트를 스스로 읽지 않게 하기 위해서다(H-SAFE-2 ①의 '밸브 근거=화면 무의존' 계약).
//!
//! ## 엄격해져서 미충족이 늘면 어떻게 되는가
//!
//! **close 가 아니라 보류다.** readiness 미확정의 귀결은 U-11 이 세운 `BootVerdict::GatePending`
//! (좌석 보존 · close 0 · kill 0 · 주입 0 · 처방 문안)이고, 커널이 **부재를 확정**했을 때만
//! `LaunchFailed`(종전 귀결)로 간다. 즉 이 단위의 엄격화는 오살 방향으로 열리지 않는다.
//! 그 전제가 실재하지 않으면 이 모듈은 착지해서는 안 된다 — `tests::u11_gate_pending_branch_exists`
//! 가 그 순서를 **코드로** 강제한다(사람 규율이 아니라).
//!
//! ## ★관문 축의 생애 창 — `Site` 마다 비용 부호가 다르다 (P4-7 · 2026-08-24)
//!
//! 관문 축은 두 자리에서 같은 코퍼스를 쓰지만 **틀리는 비용이 반대 방향**이다.
//!
//! | 자리 | 오탐 | 미탐 | 창 |
//! |---|---|---|---|
//! | [`Site::Boot`] | 영구 부트 라이브락(사람도 못 푼다) | 관문 창에 디렉티브 주입(면책 창이면 좌석 사망) | **상수로 열림** — 여기서는 관문을 반드시 잡는다 |
//! | [`Site::Reinject`] | **영구 미주입** — pack-update 가 그 노드에 영원히 도달하지 않는다 | 이미 통과한 관문(지금 화면은 역사다) | **닫힘** — 단, 관문이 지나갔음이 화면으로 증명될 때만 |
//!
//! 종전에는 이 축에 창이 아예 없어서, 살아 있는 노드의 scrollback 꼬리에 부트 때 통과한 관문
//! 문면이 남아 있기만 하면 재주입이 **영구 거부**됐다(파괴는 아니지만 영구 미주입도 결함이다).
//! 판정기는 [`gate_axis_window_closed`] 하나이고, 부트 경로는 그 안에서 상수로 열린다.
//!
//! ## ★두 번째 공통 거부 · 밸브 창 (0.14.31 · WP-1 H-1 · 감사 2026-09-06 에러 4)
//!
//! 관문 축은 **코퍼스가 아는 화면**만 잡는다. 잘린 관문(질문 줄 소실)·코퍼스에 없는 새 관문은
//! 식별되지 않고, 그때 `❯` 는 마커 델타에 실리며 밸브는 살아 있다 — 실측 판정 `Ready`(dept-3).
//! 그래서 판정식에 항이 하나 더 붙는다:
//!
//! ```text
//! ready = (입력활성 증거 있음) ∧ (관문 문면 부재) ∧ (모달 어휘 부재)
//! ```
//!
//! `modal_signature` 는 코퍼스와 **독립**인 순수 술어이고(위젯 푸터·선택지 라벨·선택 커서), 형제
//! 축 `inject_guard::decide` 도 **같은 함수**를 소비한다(판정 분리 금지). 밸브는 이제
//! `time_fallback_reached ∧ idle_quiet==Some(true)` 창 안에서만 열린다 — 아직 그리는 화면에는
//! 열리지 않는다. 두 변경 모두 **보류 방향**이고, 롤백 스위치는 종전 그대로다(아래 표 · 새 노브 0).
//!
//! ## 롤백 스위치 — **마스터 하나 + 축 노브 하나**
//!
//! | 스위치 | 값 | 되돌아가는 범위 |
//! |---|---|---|
//! | **`CYS_BOOT_GATES`** | `0` | ★이 캠페인이 추가한 판정 축 **전부**(readiness·주입 가드·신뢰 정책·보류 귀결) |
//! | `CYS_READINESS_V1` | `1` | 이 파일의 관문 AND 항 + (0.14.31 WP-1) 모달 축·밸브 창 + 주입 가드의 **코퍼스 밖 모달 폴백**(`inject_guard::Observed.readiness_legacy`) — 종전 코퍼스 가드·커서-종료 벨트는 제외 |
//!
//! ★(BLOCK-3 · 2026-08-24) 축 노브 **단독으로는 종전 동작이 돌아오지 않는다** — `V1=1` 로
//! ready 가 나도 부트 사전 가드와 `inject_text` 가드가 다시 잡아 rc 78 · 미주입이 유지된다.
//! 사고 순간에 사람이 쥐는 손잡이는 **마스터 스위치 하나**다(합류 지점은 `crate::gate_axes_from`).
//!
//! env 를 읽는 곳은 [`legacy_v1`] 하나뿐이고 축 판정은 순수 [`legacy_v1_from`] 에 있다. 느슨한
//! truthy 를 받지 않는 것(`== Some("1")`)은 형제 게이트(`CYS_GATE_PENDING_CLOSE`)와 같은
//! 규율이다 — 오타로 안전장치가 조용히 뒤집히는 것을 막는다.

use crate::first_run_gates::{self, Gate, Passability};

/// ★롤백 스위치의 env 이름(1지점).
pub const ENV_V1: &str = "CYS_READINESS_V1";

/// 종전(U-13 이전) 판정으로 되돌릴 것인가. **env 를 읽는 유일한 지점**.
///
/// ★(BLOCK-3/BLOCK-4 · 2026-08-24) 자기 축의 노브와 **상위 접기값**을 OR 한다:
///   · 마스터 스위치(`CYS_BOOT_GATES=0`) — 하나로 전 축 종전 복귀(BLOCK-3).
///   · 보류 장치 꺼짐(`CYS_GATE_PENDING_CLOSE=1` / `CYS_GATE_PENDING=0`) — 보류라는 안전한
///     귀결이 없는데 엄격 판정만 남으면 관문 화면이 곧 `LaunchFailed` → **전 pane close** 다
///     (BLOCK-4 재난④). 엄격화와 보류는 한 몸이므로 여기서 함께 풀린다.
/// 불변식의 소유자는 `crate::gate_axes_from` 하나이고 이 함수는 그 합류값을 소비만 한다.
pub fn legacy_v1() -> bool {
    legacy_v1_from(std::env::var(ENV_V1).ok().as_deref()) || crate::gate_axes_forced_legacy()
}

/// 위 판정의 순수 절반(테스트가 env 를 건드리지 않게 분리).
pub fn legacy_v1_from(raw: Option<&str>) -> bool {
    raw == Some("1")
}

/// 판정을 요청한 자리. 같은 술어를 두 소비처가 쓰되 **관측 재료가 다르다**는 사실을 타입으로
/// 남긴다 — 재료 차이를 `Option` 의 뜻으로 숨기면 다음 감사자가 "이 축은 왜 항상 None 인가"를
/// 다시 발굴해야 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// `boot_agent_on_surface` 폴링 — 기동 직후. 커널 생존·델타·화면·꼬리 술어를 전부 관측한다.
    Boot,
    /// `adapter_ready`(pack-update 재주입) — 살아있는 노드의 scrollback 꼬리와 idle 회계만 있다.
    Reinject,
}

/// ready 를 선언한 **근거**. 진단 문안과 진리표가 이 값을 읽는다(판정 자체는 bool 이지만,
/// "무엇 때문에 ready 인가"가 사라지면 사고 후 원인 추적이 불가능해진다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// 안전 밸브 — 커널 프로세스 표에 에이전트가 있고 화면이 맨 셸이 아니다(P3-0).
    Valve,
    /// 기동 커서 이후 **신규 출현분**에 마커.
    MarkerDelta,
    /// 델타 미검출이지만 화면에 마커 + 꼬리가 셸 프롬프트 아님 + 시간 폴백 시점 경과.
    MarkerScreen,
    /// 마커 미정의 어댑터(codex 등)의 시간 폴백 — 꼬리가 셸 프롬프트가 아닐 때만.
    TimeFallback,
    /// 재주입 경로: 살아있는 노드의 scrollback 꼬리에 마커.
    MarkerTail,
    /// 재주입 경로: 마커 미정의 어댑터의 idle + quiet 창.
    IdleQuiet,
}

impl Evidence {
    /// 사람이 읽는 한 마디(진단 문안 전용 · 판정 재료 아님).
    pub fn label(&self) -> &'static str {
        match self {
            Evidence::Valve => "안전 밸브(커널 생존 + 화면이 맨 셸 아님)",
            Evidence::MarkerDelta => "신규 출현분에 마커",
            Evidence::MarkerScreen => "화면 마커 + 시간 폴백",
            Evidence::TimeFallback => "시간 폴백(마커 미정의 어댑터)",
            Evidence::MarkerTail => "scrollback 꼬리에 마커",
            Evidence::IdleQuiet => "idle + quiet 창",
        }
    }
}

/// 판정 입력의 **전량**. 이 구조체 밖의 사실은 판정에 쓰이지 않는다.
///
/// ★`tail_is_shell_prompt` 를 bool 로 받는 이유: 그 술어(`screen_tail_is_shell_prompt`)는
///   실행 플랫폼(`cfg!(windows)`)을 축으로 갖는 CLI 소유 함수다. 여기서 다시 구현하면 사본이
///   둘이 되고, 사본은 갈린다. 판정에 필요한 것은 그 결과 한 비트뿐이므로 **관측값으로 받는다**.
///   `None` = 그 축을 관측하지 않은 자리(재주입 경로) — '부재 ≠ 부정' 규약대로 밸브·폴백처럼
///   그 축을 **요구하는** 증거는 발화하지 않고, 요구하지 않는 증거는 종전대로 흐른다.
#[derive(Debug, Clone)]
pub struct Observed<'a> {
    pub site: Site,
    /// 데몬이 커널 프로세스 표에서 관측한 사실. `None` = 판정 불가(구 데몬·조회 실패).
    pub agent_alive: Option<bool>,
    /// 지금 사람이 보는 화면(vt100 그리드 전량). 재주입 경로에서는 scrollback 꼬리.
    pub screen: &'a str,
    /// 기동 커서 이후 신규 출현분. 관측하지 않는 자리는 빈 문자열.
    pub delta: &'a str,
    /// 어댑터 `ready_marker`. 빈 문자열은 **미정의와 동일**하게 다룬다(아래 `marker_of` 참조).
    pub marker: Option<&'a str>,
    /// U-12 관문 코퍼스(해소 완료본). 빈 슬라이스 = 관문 축 없음 = 종전 판정.
    pub gates: &'a [Gate],
    /// 화면 마지막 비공백 줄이 셸 프롬프트인가(호출부가 계산). `None` = 미관측.
    ///
    /// **정밀도 축**이다 — 이 값이 참이면 마커 화면 폴백·시간 폴백을 막는다(ready 를 선언하지
    /// 않는 방향). 밸브는 이 축을 쓰지 않는다(아래 [`Observed::bare_shell`] 참조).
    pub tail_is_shell_prompt: Option<bool>,
    /// ★밸브 전용 축(P3-0) — 이 화면이 **맨 셸**인가(호출부가 계산). `None` = 미관측.
    ///
    /// 【왜 `tail_is_shell_prompt` 와 나뉘어야 하는가 — 축의 비용 부호가 반대다】
    ///
    /// | 축 | 오탐 비용 | 미탐 비용 | 필요 |
    /// |---|---|---|---|
    /// | ready 판정(마커·시간 폴백) | 건강 pane 미기동 | **관문에 주입** | 정밀도 |
    /// | **안전 밸브** | **건강 pane 미기동** | 죽은 셸에 54KB 주입 | 재현율 |
    ///
    /// 밸브의 존재 이유는 "델타 가정이 어떤 벤더 버전에서 깨져도 살아있는 pane 이 전부 닫히는
    /// 방향으로는 가지 않게 하는 것"(영구 오부정 차단)이므로 밸브는 **잘 발화해야** 한다.
    /// 그래서 밸브의 AND 항은 "끝문자 4종"이 아니라 **"화면이 맨 셸인가"**(높은 정밀도의
    /// bare-shell 판별)여야 한다.
    ///
    /// 【무엇이 틀렸었는가 — 2026-08-24 master 확인】 종전 밸브의 AND 항은
    /// `tail_is_shell_prompt == Some(false)` 였고, 그 자리 주석에는 "델타에 `❯` 가 안 실리는
    /// TUI 는 정의상 화면을 그리고 있어 꼬리가 셸 프롬프트가 아니다" 라고 적혀 있었다.
    /// **그 문장은 거짓이다.** `screen_tail_is_shell_prompt_on` 은 셸 프롬프트 탐지기가 아니라
    /// **마지막 비공백 줄의 끝문자가 `%` `$` `#` `❯` 중 하나인지** 보는 검사이고, `❯` 는
    /// 살아있는 Claude Code TUI 의 **입력 프롬프트 그 자체**다. 즉 건강한 pane 의 꼬리가
    /// 일상적으로 `❯` 이고, 그 AND 는 **건강한 pane 에서 밸브를 상시 차단**했다.
    ///
    /// 【새 판별자의 방향】 `bare_shell` 은
    /// `꼬리가 셸 프롬프트 ∧ (꼬리에 사망 문면 ∨ ¬화면에 TUI 렌더 증거)` 로 계산된다
    /// (구현·근거는 CLI 의 `screen_is_bare_shell_on`). 이것은 종전 축(끝문자 4종 단독)보다
    /// **참이 덜 되므로** 밸브의 재현율은 오직 올라간다.
    ///
    /// 【★렌더 증거 축의 실측 정의 — P4-2 · 2026-08-24】 '렌더 증거'는 **박스 문자 1개**가
    /// 아니라 ① 한 줄 안의 **연속 길이 ≥ `TUI_FRAME_RUN_MIN`**(=8 · '프레임 자') 또는
    /// ② 대화형 위젯 문면(`TUI_RENDER_MARKS` — 현재 코퍼스는 `for shortcuts` 하나이며 claude
    /// TUI 의 `? for shortcuts` 줄이 그것이다. ★M6 에서 관문 위젯 서명 `Enter to confirm`·
    /// `Esc to cancel` 두 개를 **뺐다** — 그 둘은 "관문이다"와 "살아있다"를 동시에 뜻해
    /// 코퍼스에 없는 새 관문일수록 주입이 더 잘 나가는 역방향 성질의 출처였다)이다. 종전 정의에서는
    /// p10k 프롬프트(`╭─`/`╰─❯`)·`git log --graph` 괘선·`tree` 잔상 **한 조각**이 렌더 증거로
    /// 세어져 밸브의 AND 항이 영구 무장해제됐다(밸브가 `agent_alive` 단독으로 퇴화).
    /// 축이 좁아졌으므로 `bare_shell` 은 **참이 더 자주** 되고 밸브는 **더 자주 닫힌다** —
    /// 판정이 느슨해지는 방향이 아니라 조여지는 방향이다.
    ///
    /// 【★남는 미탐의 실제 귀결 — 2026-08-24 적대 리뷰어 격리 실행으로 정정(P4-1)】
    /// 이 자리에는 종전에 이렇게 적혀 있었다:
    ///   "남는 미탐(프레임을 그린 뒤 즉사한 경우)의 귀결은 마커 축이 따로 막고, 최악이어도
    ///    U-11 의 보류(좌석 보존)다"
    /// **그 문장은 거짓이다.** [`positive_evidence`] 의 사다리에서 밸브는 **첫 항**이고
    /// `return` 으로 **조기 종료**한다 —
    /// `if o.agent_alive == Some(true) && bare_shell_ok { return Some(Evidence::Valve); }`.
    /// 밸브가 열리는 순간 마커 축은 **한 줄도 평가되지 않으므로**, "마커 축이 따로 막는다" 는
    /// 성립할 수 없다.
    ///
    /// 반례(★P4-2 이후 실측으로 **이사**한 화면): 화면이
    /// `"╭──────────────╮\n│ Claude Code  │\n╰──────────────╯\n bye\nuser@mac ~ %"` 이고
    /// `agent_alive=true` 이면 `bare_shell` 은 **프레임 자**(한 줄 연속 런 16 ≥ 8)를 렌더
    /// 증거로 보고 `false` 를 내므로 **밸브가 열린다**. 그때 이 화면은 마커 축에서 아무 증거도
    /// 못 내는 화면인데도 판정은 `Verdict::NotYet`(보류)이 아니라 **`Verdict::Ready` = 주입**
    /// 이다 — 즉 프레임 자를 그린 뒤 즉사한 셸에 디렉티브가 들어간다. 축소하지 않고 그대로
    /// 적는다: **이 경로의 미탐 비용은 좌석 보존이 아니라 죽은 셸 주입이다.**
    ///
    /// ★이 반례는 **지워진 것이 아니라 옮겨졌다.** 종전 반례는
    /// `"─ Claude Code ─\n bye\nuser@mac ~ %"`(장식 `─` 한 조각)였는데, P4-2 가 렌더 증거 축을
    /// 연속 길이로 좁힌 뒤 그 화면의 `bare_shell` 은 `false` → **`true`** 로 뒤집혔다(실측 ·
    /// 최대 연속 런 1 < 8). 즉 그 화면에서 밸브는 이제 **닫힌다**. 미탐의 폭이 그만큼 좁아졌고,
    /// 새 경계는 검체 ②′ 가 박제한다.
    ///
    /// 이 사실을 사람 주석이 아니라 기계로 박제한 것이
    /// `tests::valve_short_circuits_the_ladder_so_the_marker_axis_is_never_consulted` 다
    /// (다음 감사자가 주석을 믿고 이 경로를 건너뛰지 못하게 한다). 술어 자체
    /// (`screen_is_bare_shell` — CLI 소유)의 수리는 **완료됐다**(P4-2 · `TUI_FRAME_RUN_MIN`
    /// 연속 길이 + `BARE_SHELL_DEATH_TAIL_LINES` 꼬리 사망 문면 OR). 남는 미탐은 **프레임 자를
    /// 그린 뒤 즉사** 한 부류 하나이고, 손으로 박는 이 필드가 CLI 술어와 다시 갈리지 않도록
    /// `tests::hand_stamped_bare_shell_is_rederived_from_the_cli_predicate_source` 가 축 상수를
    /// CLI 소스에서 재유도해 대조한다.
    pub bare_shell: Option<bool>,
    /// 시간 폴백 시점을 지났는가. **벽시계 판정은 호출부가 한다** — 이 모듈은 시계를 읽지 않는다.
    pub time_fallback_reached: bool,
    /// 재주입 경로의 대체 증거(idle ∧ quiet ≥ 임계). 관측하지 않는 자리는 `None`.
    pub idle_quiet: Option<bool>,
    /// 롤백 스위치 값(호출부가 [`legacy_v1`] 로 1회 읽어 넘긴다).
    pub legacy_v1: bool,
    /// ★UNIT-C FIX2 (head 610, 2026-12-03 05:05): this seat runs the codex adapter (`agent == "codex"`). Only then does
    /// [`gate_in_foreground`] use the codex sign-in rules; every other seat keeps the whole-frame gate answer.
    pub codex_seat: bool,
}

/// 판정 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 주입해도 된다.
    Ready { evidence: Evidence },
    /// 관문 문면이 화면에 있다 — **준비가 아니다**. 파괴하지 말고 보류한다.
    /// `vetoed` = 관문이 없었다면 ready 를 선언했을 증거(진단용 · 이것이 곧 종전 오탐의 정체).
    GateHeld {
        gate_id: String,
        title: String,
        human_only: bool,
        vetoed: Option<Evidence>,
    },
    /// 아직 증거가 없다 — 계속 관측한다.
    NotYet,
}

impl Verdict {
    pub fn is_ready(&self) -> bool {
        matches!(self, Verdict::Ready { .. })
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 판정부 — ready 술어의 **단일 소유 구간**. 아래 경계 주석까지가 검체 핀의 슬라이스다.
// ═══════════════════════════════════════════════════════════════════════════

/// ready 술어. `ready = 입력활성 증거 ∧ 관문 문면 부재`.
///
/// ★논리곱을 여기 한 곳에 두는 이유: 종전에는 밸브·마커·시간폴백·`adapter_ready` 네 자리가
///   각자 ready 를 선언했고, 그래서 "마커 축만 고쳤는데 아무것도 안 바뀌는" 상태가 됐다.
///   판정이 하나면 고칠 곳도 하나다.
pub fn judge(o: &Observed) -> Verdict {
    let evidence = positive_evidence(o);
    match gate_on_screen(o) {
        Some(g) => Verdict::GateHeld {
            gate_id: g.id.clone(),
            title: g.title.clone(),
            human_only: g.passability == Passability::HumanOnly,
            vetoed: evidence,
        },
        None => {
            // ★(0.14.31 · H-1) **두 번째 공통 거부** — 코퍼스가 식별하지 못한 화면이라도 모달 어휘가
            //   전경에 있으면 준비가 아니다. 양성 증거의 **종류와 무관**하다(밸브·마커 델타·마커
            //   화면·시간 폴백 어느 것이 열려도 여기서 접힌다 — codex P0: 잘린 관문 + 신규 `❯` 가
            //   마커 델타로 Ready 가 되던 경로의 봉인). 귀결은 관문 보류와 같은 `GateHeld` 다.
            if let Some(sig) = modal_on_screen(o) {
                return Verdict::GateHeld {
                    gate_id: MODAL_UNKNOWN_ID.to_string(),
                    title: sig.title(),
                    human_only: false,
                    vetoed: evidence,
                };
            }
            match evidence {
                Some(evidence) => Verdict::Ready { evidence },
                None => Verdict::NotYet,
            }
        }
    }
}

/// ★(0.14.39 · 성찰1 blocking ① · 성찰1 major ② · 성찰2 major ⑤) 화면에 **첫기동 관문·모달이 서 있는가**.
///
/// `judge` 의 두 공통 거부축(`first_run_gates::identify` ∨ `modal_signature_with_marker`)과 **같은 술어**를
/// 쓰되, `Observed`(생애 창·밸브 재료)를 조립할 수 없는 소비처(사이클 clear 전 유휴 판정 · 관문 증거 이월의
/// 마커 미해소 팔)를 위해 재료만 노출한다. 생애 창(`gate_axis_window_closed`·`modal_window_closed`)을
/// 보지 않으므로 `judge` 보다 **더 자주 참**이고, 모든 소비처의 귀결은 보류(주입 0 · 키 0 · 파괴 0)다.
///
/// 마커 후보는 커서 스캐너(`cursor_rows`)가 `❯` 밖의 어댑터 글리프도 보게 한다 — 후보 전부에 OR 한다.
/// 부트 판(창 없음). 재주입 소비처는 [`gate_or_modal_foreground`] 를 쓴다.
pub fn gate_or_modal_present(screen: &str, gates: &[first_run_gates::Gate], markers: &[String]) -> bool {
    if first_run_gates::identify(gates, screen).is_some() {
        return true;
    }
    modal_present(screen, markers)
}

/// 0.15.6 S13: does Codex still set itself up? Its first picture already shows the input line and `? for shortcuts`, but its question about an
/// update comes 2 to 9 s later (11 starts, codex-cli 0.179.0) and takes with it what was typed until then. When it is done, a row with the model
/// stands between the two. A window too thin for the whole row shows its beginning.
pub fn codex_still_sets_up(screen: &str) -> bool {
    let rows: Vec<&str> = screen.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    let below = rows.iter().rposition(|r| r.starts_with('›')).and_then(|i| rows.get(i + 1));
    below.is_some_and(|r| r.starts_with("? for") && "? for shortcuts".starts_with(r))
}

/// ★UNIT-C FIX2: the modal half of [`gate_or_modal_present`] alone (same code, split out so a caller can pair it with
/// [`gate_in_foreground`] instead of the whole-frame gate match).
pub fn modal_present(screen: &str, markers: &[String]) -> bool {
    if modal_signature(screen).is_some() {
        return true;
    }
    markers
        .iter()
        .filter(|m| !m.trim().is_empty())
        .any(|m| modal_signature_with_marker(screen, Some(m)).is_some())
}

/// ★UNIT-C FIX2 (codex r1 R1/R2/R3; scope = head 610, 2026-12-03 05:05): the gate the screen shows in its
/// FOREGROUND. Not a codex seat (`codex_seat == false`): exactly [`first_run_gates::identify`] - no other seat and no
/// other gate changes (the boot window of every non-codex gate stays the constant open one). On a codex seat only:
/// - a full corpus match, or else ONE fragment of the codex sign-in selector
///   ([`first_run_gates::identify_signin_fragment`]) - a clipped selector still holds (R1/R3);
/// - codex sign-in text (a `codex-` gate) that lies ABOVE a positively identified ready composer is history, not a
///   gate (R2): the existing foreground test [`gate_block_left_behind`] for any declared marker. Undeclared/absent
///   markers never close it (fail-closed). Every other gate keeps the whole-frame answer.
pub fn gate_in_foreground<'a>(
    gates: &'a [first_run_gates::Gate],
    screen: &str,
    markers: &[&str],
    codex_seat: bool,
) -> Option<&'a first_run_gates::Gate> {
    if !codex_seat {
        return first_run_gates::identify(gates, screen);
    }
    let g = first_run_gates::identify(gates, screen)
        .or_else(|| first_run_gates::identify_signin_fragment(gates, screen))?;
    let history = g.id.starts_with(first_run_gates::CODEX_GATE_ID_PREFIX)
        && markers
            .iter()
            .any(|m| !m.trim().is_empty() && gate_block_left_behind(g, screen, Some(m)));
    (!history).then_some(g)
}

/// ★(0.14.39 라운드3 · 성찰1 blocking ① · 성찰2 major ⑤⑥ · 부트체인 blocking) [`gate_or_modal_present`]의
/// **재주입 판**([`Site::Reinject`]) — 두 축 모두에 `judge` 와 **같은 생애 창**을 건다.
///
/// | 축 | 원시(=`gate_or_modal_present`) | 이 술어 |
/// |---|---|---|
/// | 관문 | `first_run_gates::identify` | `identify` ∧ ![`gate_block_left_behind`] |
/// | 모달 | `modal_signature`/`_with_marker` | [`modal_foreground`](= 서명 ∧ ![`modal_left_behind`]) |
///
/// ★왜 자리마다 창이 달라야 하는가는 [`gate_axis_window_closed`] 의 비용 부호표가 정본이다.
/// 사이클 `/clear` 의 대상은 **이미 각성한 장수 좌석**이라 미탐("이미 지나간 관문을 놓침")의 비용보다
/// 오탐("전사된 문면 때문에 영원히 clear 안 나감" = ANCHOR ② 무clear)의 비용이 크다 = 재주입 부호다.
///
/// **fail-closed 순서를 지킨다**: 마커 선언이 있으면 후보 전부에 OR(하나라도 전경이면 보류),
/// 선언이 **없는** 좌석만 마커 없는 팔로 내려간다 — 두 창 술어는 마커 미정의·부재·빈 마커에서
/// 창을 **닫지 않으므로**(`modal_left_behind`·`gate_block_left_behind` 의 `let Some(m) = marker else { return false }`)
/// 선언 없는 어댑터의 보류는 한 톨도 느슨해지지 않는다.
pub fn gate_or_modal_foreground(
    screen: &str,
    gates: &[first_run_gates::Gate],
    markers: &[String],
) -> bool {
    let declared: Vec<&str> = markers
        .iter()
        .map(|m| m.as_str())
        .filter(|m| !m.trim().is_empty())
        .collect();
    // 관문 축 — 후보 **전부**가 "이미 지나갔다" 고 말할 때만 창이 닫힌다(선언 없으면 마커 없는 팔).
    if let Some(g) = first_run_gates::identify(gates, screen) {
        let left_behind = if declared.is_empty() {
            gate_block_left_behind(g, screen, None)
        } else {
            declared
                .iter()
                .all(|m| gate_block_left_behind(g, screen, Some(m)))
        };
        if !left_behind {
            return true;
        }
    }
    // 모달 축 — 후보 중 **하나라도** 전경이면 보류.
    if declared.is_empty() {
        return modal_foreground(screen, None).is_some();
    }
    declared
        .iter()
        .any(|m| modal_foreground(screen, Some(m)).is_some())
}

/// 관문 AND 항 — 지금 화면에 관문이 떠 있는가. 문면의 진실원천은 `first_run_gates` 하나다.
///
/// ★왜 델타가 아니라 화면인가: 관문은 **떠 있는 동안 계속** 사람의 입력을 기다리는 상태이지
///   한 번 지나가는 출력이 아니다. 델타로 보면 "이미 그려졌고 새 출력이 없는 틱"에 관문이
///   사라진 것처럼 보인다(허위 ready). 화면으로 보면 반대 방향 오차(관문이 지나갔는데 잔상이
///   남아 보류)만 남고, 그 오차의 귀결은 **보류**다 — 오살이 오탐보다 훨씬 위험하다.
fn gate_on_screen<'a>(o: &Observed<'a>) -> Option<&'a Gate> {
    if o.legacy_v1 {
        // 롤백: U-13 착지 이전 판정 = 관문 축 없음.
        return None;
    }
    // ★UNIT-C FIX2: the foreground gate (a sign-in fragment holds; sign-in history above a ready composer does not).
    let g = gate_in_foreground(o.gates, o.screen, marker_of(o).as_slice(), o.codex_seat)?;
    if gate_axis_window_closed(o, g) {
        return None;
    }
    Some(g)
}

/// ★관문 축의 **생애 창**(P4-7 · 2026-08-24 적대 리뷰어 격리 실행).
///
/// 종전에는 이 축에 창이 **없었다** — `gate_on_screen` 이 보는 값은 `legacy_v1` 하나뿐이라,
/// 화면에 관문 문면이 있기만 하면 그 좌석이 어느 생애 단계에 있든 영원히 보류였다.
/// 형제 축(`inject_guard::decide`)은 이미 `awakened` 래치로 창을 닫고, 데몬 스캐너
/// (`governance::gate_scan_open`)도 `!awakened ∧ 나이 상한` 으로 닫는데 이 축만 열려 있었다.
///
/// ## 왜 `Site` 마다 다르게 다뤄야 하는가 — **비용 부호가 반대다**
///
/// | 자리 | 오탐(관문이 아닌데 잡음) | 미탐(관문인데 놓침) | 결론 |
/// |---|---|---|---|
/// | [`Site::Boot`] | **영구 부트 라이브락** — 화면에 통과시킬 관문이 실제로는 없으므로 사람도 못 푼다 | **관문 창에 디렉티브 주입** — 면책 창이면 그 Return 이 좌석을 죽인다 | 둘 다 비싸다 → **창을 상수로 연다** |
/// | [`Site::Reinject`] (각성 이후) | **영구 미주입** — pack-update 재주입이 그 노드에 영원히 도달하지 않는다 | **이미 지나간 관문** — 그 관문은 벌써 통과됐고 지금 화면은 역사다 | 부호가 기운다 → **창을 닫는다** |
///
/// 그래서 부트 경로의 판정은 **한 톨도 약해지지 않는다**(아래 `Site::Boot => false`).
/// 창이 닫히는 것은 재주입 경로에서, 그것도 **관문이 이미 지나갔음이 화면으로 증명될 때**뿐이다.
/// ★(0.14.39 라운드4 · 관문 축 ① 이사) `src/readiness.rs:466` 의 줄 단위 완화는 데몬 `judge` 의
/// `Site::Reinject` 에도 함께 적용된다. 부트는 이 함수의 `Site::Boot => false`(`:430`)에서
/// 상수로 창을 열어 두므로 무영향이며, 전사된 관문·살아 있는 관문 모두 종전대로 보류한다.
///
/// ★이상적인 축은 형제 축과 같은 `awakened` 래치다. 그것은 [`Observed`] 에 관측 필드를
///   하나 더 요구하고, 그 필드를 채우는 곳은 CLI(`cys.rs`)의 두 호출부다 — **이 단위의 반경
///   밖**이라 배선하지 않았다(인계 위험으로 보고). 여기서는 이미 넘어온 관측값만으로 같은
///   방향의 창을 세운다.
fn gate_axis_window_closed(o: &Observed, g: &Gate) -> bool {
    match o.site {
        // 부트 창은 **상수로 열려 있다**. 이 자리의 미탐은 '관문에 주입' 이고, 그것이 이
        // 캠페인이 막으려는 실사고 그 자체다.
        Site::Boot => false,
        Site::Reinject => gate_block_left_behind(g, o.screen, marker_of(o)),
    }
}

/// 이 관문 블록이 화면에서 **이미 지나갔는가** — 관문 문면이 화면의 **전경이 아님**을 잰다.
///
/// ★근거: 관문이 떠 있는 동안 마커(`❯`)는 그 관문의 **선택 커서**이고, 커서 뒤에는 아직 고르지
///   않은 선택지·확인 줄이 남아 있다. 관문을 통과해 노드가 앞으로 나아가면 그 뒤에 **자기 입력
///   프롬프트**가 다시 그려지고, 그 아래에는 입력 상자 괘선·상태줄만 남을 수 있다.
///   즉 "지나갔다"의 실측 서명은 두 가지가 **동시에** 참인 것이다 —
///     ① 마커 뒤에 아무 문면도 없거나, 마커 행이 빈 대기 프롬프트이고 꼬리가 무해한 레이아웃이다,
///     ② 관문 블록의 끝이 그 마커보다 앞이다(블록은 그 프롬프트 위쪽의 역사다).
///
/// ★(0.14.39 라운드4 · ANCHOR ② 무clear) 종전 축 ①(`src/readiness.rs:466-482`)은 마커 뒤
/// **화면 전체**가 공백이어야 했다. 라이브 claude 2.1.261 은 빈 composer 아래에도 괘선·상태줄을
/// 그리므로 그 창이 닫히지 않았다. 모달 축이 이미 이사한 줄 단위 축 ①'
/// (`src/readiness.rs:1281-1305`, `:1350` 의 [`waiting_prompt_with_harmless_trailer`])을 OR 로 받는다.
/// CONTRACTS B-1 "판정 분리 금지"에 따라 같은 판정기를 소비하며, 축 ②와의 **AND 는 유지**한다.
/// 비용 부호는 재주입·사이클에서 미탐 = 이미 지나간 관문 놓침, 오탐 = 영구 미주입·**영구 무clear**
/// (ANCHOR ②)다. 데몬 `judge` 의 [`Site::Reinject`] 도 같은 창을 쓰되, 부트는
/// [`gate_axis_window_closed`] 의 `Site::Boot => false`(`:430`)라 관문 보류가 그대로다.
///
/// ## ★무엇이 틀렸었는가 — 커서 위치를 '역사'로 오독했다 (P4-11 · 2026-08-24 리뷰어 2인)
///
/// 첫 판(P4-7)은 축 ②만 봤다. 그런데 블록의 끝은 "이 화면에서 관측된 needle·위젯 문면 중 가장
/// 뒤" 이고, `theme` 의 위젯 서명은 선택지 **1·2**(`Auto (match terminal)`·`Dark mode`)뿐이며
/// `login-method` 도 마찬가지다. 그래서 **사람이 커서를 3번째 이후 항목에 두면**(`3. Light mode`
/// · `3. 3rd-party platform`) 마커가 위젯 문면보다 뒤에 오고, 술어는 **떠 있는 관문**을
/// '지나갔다'로 읽었다 → 재주입 창이 열리고 **관문 창에 키가 나간다**(U-13 결함의 부분 재개봉).
///
/// 리뷰어가 권한 대안(블록 끝의 기준을 `needles` 만으로)은 이 축에서 **반대로 움직인다**:
/// needle 은 관문의 질문 줄이라 언제나 선택지보다 **위**에 있고, 그러면 커서가 1번째 항목에만
/// 있어도 마커가 블록 끝보다 뒤가 되어 관문 6화면 전부가 '지나갔다'로 접힌다. 그래서 채택하지
/// 않고, 리뷰어가 함께 제시한 둘째 방향 — **관문 문면이 화면 전경인가** — 을 축 ①로 세운다.
/// 커서가 어디에 있든 그 뒤에 선택지가 남아 있으면 관문은 전경이고, 창은 열리지 않는다.
///
/// 축 ②의 위치 비교와 축 ①의 종전 공백 판정은 [`first_run_gates::flatten`] 공간에서 한다 —
/// 정규화 공간의 매칭은 평탄화 공간의 매칭을 함의하므로(공백만 더 지운다) 평탄화 공간이 상위집합이다.
/// 위치 인덱스는 그 공간 안에서만 비교하고, 줄 단위 축 ①' 은 공유 판정기의 bool 만 받는다.
/// 평탄화 공간에서 "마커 뒤가 비었다" 는 **공백만 남았다**와 같은 뜻이다(평탄화가 공백을 전부
/// 지운다) — 프롬프트 뒤의 개행·패딩은 전경 판정을 바꾸지 않는다.
///
/// **fail-closed**: 마커가 미정의(codex 등)거나 화면에 없거나 관문 문면을 평탄화 공간에서
/// 찾지 못하면 창을 **닫지 않는다**(= 종전대로 관문 보류). 판정 불가는 통과가 아니다.
/// 두 축을 AND 로 묶은 것도 같은 방향이다 — 축이 늘수록 창은 덜 열린다.
fn gate_block_left_behind(g: &Gate, screen: &str, marker: Option<&str>) -> bool {
    let Some(m) = marker else {
        return false;
    };
    let fm = first_run_gates::flatten(m);
    if fm.is_empty() {
        return false;
    }
    let fs = first_run_gates::flatten(screen);
    let Some(marker_last) = fs.rfind(fm.as_str()) else {
        return false;
    };
    // ★(0.14.39 라운드4 · 축 ①) 마커 뒤에 남은 문면이 있으면 그 마커는 **선택 커서**다(P4-11).
    //   단 라이브 그리드는 입력 상자 **아래**에 괘선·상태줄을 그리므로(2.1.261) "화면 전체가 공백" 은
    //   실좌석에서 영영 참이 되지 않았다 — 모달 축(`src/readiness.rs:1281-1305`)이 이미 이사한
    //   줄 단위 축 ①'(waiting_prompt_with_harmless_trailer)을 OR 로 받는다. 그 술어는 마커 미정의·
    //   부재·남은 꼬리의 증거 부재에서 **닫지 않으므로**(fail-closed) 선택 커서 행(같은 줄에 라벨)·
    //   부분 렌더는 여전히 전경으로 남는다.
    if !fs[marker_last + fm.len()..].is_empty() && !waiting_prompt_with_harmless_trailer(screen, m) {
        return false;
    }
    // 축 ② — 관문 블록의 끝 = 이 화면에서 관측된 needle·위젯 문면 중 **가장 뒤**의 끝 위치.
    let mut block_end: Option<usize> = None;
    for s in g.needles.iter().chain(g.widget.iter()) {
        let f = first_run_gates::flatten(s);
        if f.is_empty() {
            continue;
        }
        if let Some(i) = fs.rfind(f.as_str()) {
            let end = i + f.len();
            block_end = Some(block_end.map_or(end, |b| b.max(end)));
        }
    }
    block_end.is_some_and(|b| marker_last >= b)
}

/// 어댑터 마커의 정규화. 빈 문자열은 **미정의와 동일**하게 다룬다.
///
/// ★근거: 종전 두 소비처가 이 지점에서 이미 갈려 있었다 — `adapter_ready` 는
///   `Some(m) if !m.is_empty()` 로 걸렀고, 부트 폴링은 `Some("")` 을 그대로 받아
///   `delta.contains("")` == true 로 **즉시 ready** 를 선언했다. 술어를 하나로 합치는 이 단위가
///   그 갈림을 그대로 옮길 이유가 없다. 정규화 방향은 **엄격**(즉시 ready → 시간 폴백 + 꼬리
///   가드)이라 오살 방향으로 열리지 않으며, 현행 어댑터 중 빈 마커를 선언한 것은 없다.
fn marker_of<'a>(o: &Observed<'a>) -> Option<&'a str> {
    o.marker.filter(|m| !m.is_empty())
}

// ═══════════════════════════════════════════════════════════════════════════
// ★(0.14.31 · WP-1 H-1) 공통 모달 거부 — 코퍼스 **밖**의 선택 위젯도 "준비"가 아니다
// ═══════════════════════════════════════════════════════════════════════════
//
// 【실측 결함(감사 2026-09-06 에러 4 · dept-3 07:09:15 → +9.1s)】 관문 코퍼스는 **needle(질문형)
// ∧ 위젯 서명** 으로 관문을 식별한다. 관문 화면이 pane 높이에 **잘려**(질문 줄이 위로 밀려 나가고
// 선택지·푸터만 남음) 그려지면 needle 이 없어 식별이 실패하고, 그 순간 선택 커서 `❯` 는 마커
// 델타에 실리고 커널 생존은 참이라 판정은 `Ready` 였다 — 디렉티브가 선택기에 붙여넣어지고 그
// Return 이 `No, exit` 를 누른다. 시뮬레이션: full/wrapped=GateHeld · **clipped/banner=Ready**.
//
// 【수리】 관문 식별과 **독립**인 두 번째 공통 거부를 둔다: 화면에 **모달 어휘**(선택 커서가 종료
// 선택지 위 · 확인/취소 푸터 · 번호 붙은 선택지 행 · 커서가 번호 항목 위)가 있으면 그 화면은 어떤
// 양성 증거(밸브·마커·시간 폴백)가 있어도 `GateHeld{unknown-modal}` 다. 관문 코퍼스에 없는
// **새 관문**(벤더 업그레이드마다 증식)일수록 이 축이 유일한 방어다. 귀결은 **보류**뿐이다 —
// close·kill·키 전송 0(설계 원칙 3 "막는 쪽으로만 틀린다").
//
// 【어휘의 진실원천】 아래 상수는 관문 **needle(질문형)** 이 아니라 **위젯 푸터·선택지 라벨**
// (코퍼스의 `widget`·`confirm_echo` 집합)이다. needle 사본은 H-READY-13 ⓑ 가 금지하고, 이 어휘가
// 코퍼스 집합의 부분집합임은 `tests::modal_vocabulary_is_a_subset_of_the_corpus_widget_and_echo_sets`
// 가 대조한다(두 벌이 갈리면 적색). 코퍼스를 **직접 읽지 않는** 이유: 코퍼스는 `agents.json` 봉투로
// 덮어써질 수 있고(관문 삭제 가능), 이 축은 바로 그 "코퍼스가 모르는 화면" 을 위한 것이다.
//
// 【확인 에코는 모달이 아니다 — 2026-07-29 킬체인의 역방향】 `Yes, I trust this folder ✔` 는 관문을
// **통과한 뒤** 남는 에코다. 규칙 ⓒ는 라벨 앞에 `N.`(선택지 번호)이 있을 때만 걸리므로 에코 한 줄은
// 걸리지 않는다 — 통과 직후 화면을 보류로 접으면 그것이 곧 부트 라이브락이다.
//
// 【매칭 공간】 라벨 대조(ⓐ 종료 라벨 · ⓒ 선택지 라벨 · ⓑ 푸터)는 전부 **평탄화 공간**(공백 전부 제거)에서
// 한다 — 코퍼스 식별(`first_run_gates::identify`)과 **같은 공간**이다. 단어 안에서 접힌 렌더(`No, ex⏎it` ·
// `Yes, I tru⏎st this folder`)를 정규화 공간(줄바꿈 → 1칸)으로 보면 `No, ex it` 가 되어 벨트를 지나치는데,
// 코퍼스는 그 화면을 여전히 폴더신뢰로 식별하므로 allow 구멍이 열린다(리뷰 R2 · codex blocking). 커서·
// 번호 경계(`❯` · `N.` 앞 경계)만 **정규화 공간**에서 본다 — 평탄화하면 앞 라벨의 꼬리가 번호에 붙어 경계가
// 사라진다. 두 공간은 `pre[]`(norm→flat)·`flat_to_norm[]` 로 잇는다. CRLF 는 두 공간 모두 흡수한다(ConPTY 안전).
//
// 【생애 창】 부트(`Site::Boot`)에서는 **상수로 열려 있다**(관문 축과 같은 근거 — 미탐 = 관문에 주입).
// 재주입(`Site::Reinject`)에서는 **전경 판정**으로만 닫힌다: 축 ② 모달 문면 전량이 마커보다 앞(역사)
// ∧ 축 ①' 마커의 마지막 **선두 후보 행**이 빈 대기 프롬프트(마커 뒤 그 줄에 공백만)이고 그 아래 꼬리가
// 입력 상자·상태줄 레이아웃이다([`waiting_prompt_with_harmless_trailer`] · 리뷰 R1).
// ★(0.14.39 라운드4 · 관문 축 ① 이사) 종전 `src/readiness.rs:545-549` 에서 백로그로 남긴 관문 축도
// 이번에 같은 줄 단위 판정기로 이사했다(CONTRACTS B-1 "판정 분리 금지"). 라이브 claude 2.1.261 이
// 입력 상자 **아래**에 그리는 상태줄(실측 2026-09-06 10:18) 때문에 "화면 전체가 공백" 이 되지 않아
// 생기던 영구 무clear 를 푼다. 관문 블록 끝이 마커보다 앞이라는 축 ②와의 AND 와 부트 상수 개방은
// 유지한다. 두 축 모두 마커 미정의(codex)·마커 부재는 **닫지 않는다**(fail-closed).
//
// 【받아들인 잔여】 부트 창 안에서 좌석이 이 어휘를 **본문으로** 출력하면(감사표를 cat 하는 등)
// 보류로 접힌다 — 코퍼스 `BODY_TEXT_SCREENS` 와 같은 부류이고 귀결이 파괴가 아니라 보류라 받는다.
// 살아 있는 세션의 **권한 프롬프트**(`Do you want to proceed?` + 푸터)도 이 축에 걸린다 — 그것은
// 오탐이 아니라 정답이다(디렉티브가 권한 선택지에 붙여넣어지면 안 된다).

/// 코퍼스 밖 모달의 보류 id — 관문 코퍼스 id 와 충돌하지 않는 예약어.
pub const MODAL_UNKNOWN_ID: &str = "unknown-modal";

/// Boot Valve 의 출력 정적 임계(초). `surface.read_text` 응답 `quiet_secs`(마지막 PTY 출력 이후
/// 경과 초)가 이 값 **이상**이어야 [`Observed::idle_quiet`] 가 `Some(true)` 다(CONTRACTS B-4).
pub const BOOT_VALVE_QUIET_SECS: f64 = 3.0;

/// 데몬 응답 `quiet_secs` → [`Observed::idle_quiet`]. 필드 부재(구 데몬)·비수치(NaN/∞)는 `None`
/// (미관측 · '부재 ≠ 부정') — 밸브는 그때 **닫힌다**(마커·시간 폴백 경로는 그대로).
pub fn idle_quiet_from(quiet_secs: Option<f64>) -> Option<bool> {
    quiet_secs
        .filter(|q| q.is_finite())
        .map(|q| q >= BOOT_VALVE_QUIET_SECS)
}

/// 확인/취소 푸터 — 두 조각이 **모두** 있어야 한다(AND · 코퍼스 `widget` 의 부분집합).
pub const MODAL_FOOTER: [&str; 2] = ["Enter to confirm", "Esc to cancel"];
/// 종료 선택지 라벨 — 커서가 이 위에 있으면 Return 한 발이 좌석을 죽인다(면책 창의 기본 포커스).
pub const MODAL_EXIT_LABEL: &str = "No, exit";
/// 번호 붙은 선택지 행으로 인정하는 라벨(코퍼스 `confirm_echo` 의 부분집합).
pub const MODAL_CHOICE_LABELS: [&str; 5] = [
    "Yes, I trust this folder",
    "Yes, I accept",
    "No, exit",
    "Yes, try it",
    "Not now",
];

/// ★(0.14.31 · triage R1-WP1-HF · C-B1) **확인 에코의 확인 마크.** 접힌 렌더에서 잘림 거부를
/// 면제하는 유일한 양성 증거다([`tail_completes_a_label`]).
///
/// 실측은 `✔`(U+2714) 하나다 — `first_run_gates` 의 실측 전사 `Yes, I trust this folder ✔` ·
/// `❯ 2. Dark mode ✔`. 근사 글리프 `✓`(U+2713)·`✅`(U+2705)를 함께 받는 이유는 **가용성**이다:
/// 폰트·버전 변주로 마크 글리프가 하나 어긋나면 그 좌석의 접힌 에코가 영구 보류가 되는데
/// (치명위험 ③), 그 대가가 이 세 글자의 폭보다 비싸다. 어느 쪽이든 종전(접두 일치 = 무제한 면제)
/// 보다는 **엄격하게 좁은** 집합이므로 방향은 조이는 쪽 하나다.
pub const MODAL_CONFIRM_MARKS: [char; 3] = ['✔', '✓', '✅'];

/// ★(리뷰 R1) 재주입 생애 창의 **꼬리 레이아웃 증거** — 대기 프롬프트 줄 아래에 실려도 무해한 상태줄 어휘.
///
/// 실측(2026-09-06 10:18:58 · claude 2.1.261 라이브 좌석 `cys read-screen` · 읽기 전용): 입력 상자는 `❯ ` 줄이
/// 위아래 괘선(`────…`)으로 둘러싸이고, 그 아래 상태줄 `⏵⏵ bypass permissions on (shift+tab to cycle) ·
/// ← for agents` 가 온다(사용자 statusLine 한 줄이 그 위에 더 올 수 있다). 2.1.241 검체(`LIVE_TUI_AT_PROMPT`)
/// 는 `? for shortcuts`. 이 어휘는 **보류 근거가 아니라 창을 닫는 쪽의 양성 증거**이고, 관문 needle 이
/// 아니다(H-READY-13 ⓑ — 상태줄 문면). 어휘 밖의 꼬리(사용자 statusLine 만 있는 경우 등)는 괘선이
/// 첫 줄이면 통과하고, 그것도 없으면 **닫지 않는다**(= 종전과 같이 보류 · 조여지는 방향).
pub const PROMPT_TRAILER_TOKENS: [&str; 3] = ["for shortcuts", "bypass permissions", "shift+tab"];
/// 괘선 줄로 인정하는 박스 문자(U+2500..=U+259F) **연속 길이** 하한 — cys.rs `TUI_FRAME_RUN_MIN`(맨 셸 술어의
/// 프레임 자)과 같은 값이어야 한다(파리티 핀 `prompt_trailer_rule_run_matches_tui_frame_run_min` · cys.rs 테스트).
pub const PROMPT_TRAILER_RULE_MIN_RUN: usize = 8;
/// ★(0.14.31 · triage 2026-09-08 · codex blocking) **상태줄 장식 글리프.** 이 줄이 사람이 친
/// 문장이 아니라 TUI 가 그린 상태 바임을 가리키는 표지다 — 합성 예 `? for shortcuts` ·
/// `⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents` · `…50% context left` 는
/// 모두 이 글리프를 포함하고, 사람이 치는 초안(`shift+tab 동작을 설명해 줘`)은 포함하지 않는다.
pub const STATUS_ROW_DECOR: [char; 10] = ['?', '⏵', '▶', '·', '←', '→', '…', '%', '⇧', '│'];
/// ★(0.14.31 · 수렴 R2 · reviewer-claude/codex major F1) 상태줄 조각(chip)을 가르는 **열 패딩**의
/// 연속 공백 하한. TUI 는 오른쪽 칸에 맞춰 수십 칸을 채우고(실측 2.1.241 `? for shortcuts` 뒤
/// 50칸+ · 2.1.261 statusLine `/rc` 앞 19칸+), 사람은 문장 가운데에 이만큼을 치지 않는다.
/// 2칸은 사람도 치므로 경계로 삼지 않는다(조여지는 방향).
pub const STATUS_ROW_PAD_MIN: usize = 4;
/// ★(0.14.31 · 수렴 R2 · codex major F1) 토큰 **뒤**에 상태줄로서 허용하는 낱말 전량. 실측 꼬리는
/// 두 가지뿐이다 — `⏵⏵ bypass permissions **on**` · `… **on (shift+tab to cycle)**`. 이 밖의 낱말이
/// 하나라도 오면 그 줄은 사람이 친 문장이다(`shift+tab does what?` · `bypass permissions can be
/// disabled?`). 목록에 없는 어휘의 귀결은 **보류**이므로 방향은 조이는 쪽 하나다.
pub const STATUS_ROW_TAIL_WORDS: [&str; 2] = ["on", "off"];
/// ★(0.14.31 · 성찰 R1 · codex blocking ≡ claude R1-F1) **둘째 조각 이후**의 낱말 상한.
///
/// 예시 꼬리 조각은 전부 4낱말 이하다 — `← for agents` · `Gemini 3.8 Flash` · `hig` ·
/// `2 shells, 1 monitor` · `gpt-6-astra medium` · `~50% context left`. 사람이 조각 구분자
/// (`·` · 열 패딩) 뒤에 이어 붙이는 말은 문장이라 이보다 길다. 넘치면 **보류**(리셋 안 함)다.
pub const STATUS_ROW_TAIL_CHIP_MAX_WORDS: usize = 4;
/// ★(0.14.31 · 성찰 R1) 낱말의 앞뒤에서 벗기는 문장부호 — 조각 안 낱말의 **모양**을 보기 전에
/// 장식·괄호·쉼표를 떼어 낸다(`shells,` → `shells` · `~63%` → `63%` · `(shift+tab` → `shift+tab`).
const STATUS_ROW_WORD_TRIM: [char; 11] = ['~', ',', ';', ':', '(', ')', '[', ']', '/', '$', '"'];
/// ★(0.14.31 · 성찰 R1 · blocking) **사람 문장의 낱말**. 상태 바의 조각은 라벨·수치·연결어뿐이고
/// 의문사·대명사·계사·조동사·서술 동사가 오지 않는다 — 실측 꼬리 조각 전량(위 목록)에 이 낱말이
/// 하나도 없고, 사람이 구분자 뒤에 이어 붙이는 말(`why is it missing` · `is it safe` ·
/// `does nothing on my screen`)에는 반드시 하나 이상 있다.
///
/// 【실패 방향】 목록에 없는 낱말은 '라벨' 로 통과하므로 이 축 단독으로는 fail-open 이다. 그래서
/// 낱말 수 상한([`STATUS_ROW_TAIL_CHIP_MAX_WORDS`])·물음표 금지·낱말 모양 세 벨트와 **AND** 로만
/// 쓴다. 목록에 잘못 넣은 낱말의 귀결은 **보류**(리셋 안 함 = 0.14.30 거동)라 조이는 쪽이다.
const STATUS_ROW_SENTENCE_WORDS: [&str; 80] = [
    "i", "me", "my", "mine", "you", "your", "yours", "we", "us", "our", "it", "its", "this",
    "that", "these", "those", "they", "them", "their", "he", "she", "him", "her", "is", "are",
    "am", "was", "were", "be", "been", "being", "do", "does", "did", "don", "doesn", "can",
    "cant", "could", "should", "would", "will", "wont", "shall", "may", "might", "must", "why",
    "what", "how", "when", "where", "who", "whom", "which", "whether", "not", "please", "help",
    "missing", "safe", "nothing", "the", "an", "and", "but", "if", "because", "there", "here",
    "with", "about", "just", "very", "really", "also", "again", "still", "already", "maybe",
];
/// ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B2) 꼬리가 빈 분기에서 상태줄을 **이 composer 의 것**으로
/// 인정하는 최대 거리(행). 실측 2.1.241 레이아웃은 2행(`? for shortcuts` → `…43% context left` → `❯ `)이고,
/// 사용자 statusLine 한 줄이 더 낄 수 있어 여유를 둔다. 그보다 멀면 스크롤백의 역사로 본다(조여지는 방향).
pub const PROMPT_STATUS_ABOVE_MAX_ROWS: usize = 4;

/// 모달 서명의 관측 결과. 판정 재료는 "있는가" 하나이고 나머지는 진단·생애 창 재료다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalSignature {
    /// 걸린 규칙 라벨(등장 순 · 중복 없음). 사람이 읽는 진단용이며 판정 재료가 아니다.
    pub kinds: Vec<&'static str>,
    /// 평탄화 공간(공백 제거 · **문자 단위**)에서 걸린 문면 조각들의 **가장 뒤** 끝 위치 — 재주입
    /// 생애 창이 "모달 문면 전량이 대기 프롬프트보다 앞(역사)인가" 를 잴 때 쓴다.
    pub flat_end: usize,
    /// 선택 커서(`❯`)가 종료 선택지(`No, exit`) 위에 있다 — `inject_guard` 의 allow 구멍도 이 앞에서는
    /// 닫힌다(그 화면에 Return 을 보내면 좌석이 죽는다 · 2.1.261 폴더신뢰 기본 포커스가 그것이다).
    pub cursor_on_exit: bool,
}

impl ModalSignature {
    /// 보류 제목(진단 문안 전용).
    pub fn title(&self) -> String {
        format!("미등재 모달({})", self.kinds.join("+"))
    }
    fn note(&mut self, kind: &'static str, end: usize) {
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
        self.flat_end = self.flat_end.max(end);
    }
}

/// `hay` 안의 `needle` 시작 위치 전량(문자 단위 · 겹침 허용). 화면은 수 KB 라 단순 검색으로 충분하다.
fn find_all_chars(hay: &[char], needle: &[char]) -> Vec<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return Vec::new();
    }
    (0..=hay.len() - needle.len())
        .filter(|&i| hay[i..i + needle.len()] == *needle)
        .collect()
}

/// `hay` 안의 `needle` **마지막** 시작 위치(문자 단위).
fn rfind_chars(hay: &[char], needle: &[char]) -> Option<usize> {
    find_all_chars(hay, needle).last().copied()
}

/// 화면 한 장의 **매칭 좌표계 묶음** — 정규화(norm) · 평탄화(flat) · 원문(raw) 셋과 그 사이의 접두 합.
///
/// ★(0.14.31 · 리뷰 R3) 세 벌을 함수마다 따로 만들면 소비처가 갈리는 순간 "두 판정기가 다른 공간을 본다" 는
///   R2 blocking 이 그대로 재발한다. 한 곳에서 만들어 [`modal_signature`]·[`cursor_resolves_to_label`] 이 공유한다.
///
/// ★(0.14.31 · 리뷰 R4 · codex blocking) 여기에 **원문(raw)** 축이 더해졌다. 정규화 공간은 개행까지 공백 하나로
///   접기 때문에 **물리 행 경계가 없고**, 그래서 "이 커서 뒤에 같은 줄의 글자가 있는가" 를 물을 수 없었다.
///   경쟁 커서 판정이 어휘(라벨 앞머리 n 자)에 의존하던 근본 이유가 그것이다 — 어휘로 재면 어휘 밖으로 잘린
///   렌더(`❯ No` · `❯ 2`)가 전부 새어 나간다. 평탄화(flat) 열은 세 축이 **같은 하나**다(`flatten` = 모든 공백 제거).
struct Frame {
    norm: Vec<char>,
    raw: Vec<char>,
    /// raw 위치 → flat 위치 접두 합.
    raw_pre: Vec<usize>,
    flat: Vec<char>,
}

fn screen_frame(screen: &str) -> Frame {
    let norm: Vec<char> = first_run_gates::normalize(screen).chars().collect();
    let raw: Vec<char> = screen.chars().collect();
    let mut raw_pre: Vec<usize> = Vec::with_capacity(raw.len() + 1);
    raw_pre.push(0);
    for c in &raw {
        raw_pre.push(raw_pre[raw_pre.len() - 1] + usize::from(!c.is_whitespace()));
    }
    let flat: Vec<char> = raw.iter().copied().filter(|c| !c.is_whitespace()).collect();
    Frame { norm, raw, raw_pre, flat }
}

/// 선택 커서(`❯`) 한 행의 좌표.
struct CursorRow {
    /// 커서 문자 자신의 평탄화 위치(= 그 앞의 비공백 문자 수). **위치 비교**의 기준이다.
    cursor_flat: usize,
    /// 선택 번호(`N.`)의 평탄화 끝(엄격 파서 · 뒤가 공백/문말일 때만).
    numbered_flat_end: Option<usize>,
    /// 라벨이 시작하는 평탄화 위치(번호가 있으면 그 뒤 · 없으면 커서 뒤 첫 비공백).
    /// **화면 끝까지 공백뿐이면 `flat.len()`** — 그것이 "라벨이 없다"(빈 입력 프롬프트)의 구조적 표지다.
    label_flat: usize,
    /// ★(0.14.31 · 리뷰 R1(R6회차) · codex blocking) 이 커서 행이 이루는 **선택 행 블록의 끝**(평탄화).
    /// 커서 행부터 시작해 다음 줄이 [`is_choice_tail_boundary`](빈 줄 · 괘선 · 번호 항목 행 · 다른 선택
    /// 커서 행)가 아닌 동안 이어붙인다 — 즉 **줄바꿈 접힘은 흡수하고, 무관한 아래 문면은 자른다**.
    tail_end_flat: usize,
    /// ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B1) 라벨이 시작하는 **물리 행**의 끝(평탄화).
    /// 잘린 렌더의 판정 재료는 이 한 행이고([`clipped_choice_cursor`] 규칙 ①), 블록의 나머지는
    /// **완결 증거**(접힌 라벨의 이어짐)로만 쓴다 — 그래야 무관한 꼬리 한 줄이 거부를 취소하지 못한다.
    row_end_flat: usize,
}

/// ★(0.14.31 · 리뷰 R1(R6회차) · codex blocking) 선택 행 꼬리가 **여기서 끝난다**는 경계 줄인가.
///
/// 【왜 필요한가】 R5 는 잘린 선택기 판정의 재료를 "커서 뒤 **화면 끝까지**" 로 잡았다. 접힌 확인
/// 에코(`❯ Yes, I trust this fol⏎der ✔`)의 첫 행이 진부분접두가 되어 통과 후 화면을 관문으로 오탐하는
/// **역방향 회귀**(2026-07-29 킬체인)를 막기 위해서였다. 그러나 그 대가로 **꼬리에 무관한 줄이 하나만
/// 이어져도 거부가 통째로 취소된다** — codex 가 든 첫 프레임 `❯ No, exi` + 아래 괘선이 정확히 그것이고,
/// 그 화면에 본문 + Return 이 나가면 커서는 종료 선택지 위다(좌석 사망).
///
/// 【장치】 판정 재료를 **선택 행 블록**으로 좁힌다: 줄바꿈으로 접힌 라벨은 계속 이어 붙이되(에코 보호
/// 유지), 아래 줄이 **다른 시각 요소**이면 거기서 끊는다. 경계는 넷 — 빈 줄 · 괘선(입력 상자 테두리) ·
/// 번호 항목 행 · 다른 선택 커서 행 · 상태줄([`PROMPT_TRAILER_TOKENS`]). 다섯 다 "접힌 라벨의 이어짐"
/// 으로 볼 수 없는 형상이다(상태줄 어휘는 [`scan_composer`] 의 양성 증거와 **같은 코퍼스**다 —
/// 그 줄이 나왔다는 것은 입력 상자 블록이 끝났다는 뜻이다).
/// ★(0.14.31 · 성찰 R5 · major) `marker` 는 이 좌석 어댑터의 **선언된** composer 글리프다
/// (`agents.json` `prompt_marker` — [`marker_of`]). claude 는 `❯` 라 두 값이 같아 거동 불변.
fn is_choice_tail_boundary(line: &str, marker: Option<&str>) -> bool {
    if line.trim().is_empty() || is_rule_line(line) || is_numbered_item_row(line) || line.contains('❯') {
        return true;
    }
    if marker.is_some_and(|m| !m.is_empty() && line.contains(m)) {
        return true; // 다른 어댑터의 선택 커서 행
    }
    let norm = first_run_gates::normalize(line).to_lowercase();
    PROMPT_TRAILER_TOKENS.iter().any(|t| norm.contains(t))
}

/// `from` 이 속한 **물리 행의 끝**(개행 앞 · 원문 좌표). `from` 이 원문 끝이면 원문 길이.
fn line_end_of(raw: &[char], from: usize) -> usize {
    let mut j = from;
    while j < raw.len() && raw[j] != '\n' {
        j += 1;
    }
    j
}

/// 커서 행에서 시작하는 선택 행 블록의 **원문 끝 위치**([`is_choice_tail_boundary`] 앞에서 멎는다).
fn choice_tail_end(raw: &[char], cursor: usize, marker: Option<&str>) -> usize {
    let line_end = |from: usize| -> usize { line_end_of(raw, from) };
    let mut end = line_end(cursor);
    while end < raw.len() {
        let start = end + 1; // '\n' 다음 줄
        let next_end = line_end(start);
        let line: String = raw[start.min(raw.len())..next_end].iter().collect();
        // ★CRLF: 줄 끝 `\r` 을 벗긴다(`str::lines()` 와 같은 규율). 벗기지 않으면 번호 항목 행
        //   판정(`is_numbered_item_row` — `N.` 뒤가 공백/문말)이 `\r` 때문에 거짓이 되어 Windows·
        //   ConPTY 전사에서만 경계를 놓친다(codex 위임 검체가 실제로 이 결함을 잡았다).
        let line = line.strip_suffix('\r').unwrap_or(&line);
        if is_choice_tail_boundary(line, marker) {
            return end;
        }
        end = next_end;
    }
    raw.len()
}

/// 화면의 선택 커서 행 전량(등장 순). 규칙은 [`modal_signature`] ⓐⓓ 와 **같은 스캐너**다 —
/// 판정 분리 금지(allow 구멍의 양성 증거와 모달 서명이 다른 스캐너를 쓰면 구멍이 생긴다).
///
/// ★스캔은 **원문**에서 한다(리뷰 R4). 커서 뒤 공백 건너뛰기는 개행도 건너뛰므로 접힌 라벨
///   (`❯\n  1. Yes …`)은 종전 정규화 공간과 **같은 결과**를 낸다 — 바뀐 것은 물리 행 경계를
///   함께 얻는다는 것뿐이다.
fn cursor_rows(f: &Frame, marker: Option<&str>) -> Vec<CursorRow> {
    let raw = &f.raw;
    // ★(0.14.31 · 성찰 R5 · major) 스캐너가 `'❯'` **리터럴**에 고정돼 있었다. codex(`›`)·
    //   사용자 정의 어댑터에서는 이 벡터가 늘 비었고, 그러면 [`modal_signature`] 의 세 규칙
    //   (ⓐ cursor-on-exit · ⓓ cursor-on-numbered-item · clipped-choice-row)이 **구조적으로 죽는다** —
    //   ⓐ `judge` 의 `modal_on_screen` 이 그 좌석에서 아무것도 거부하지 못하고 ⓑ 확인 경계의
    //   `unknown-modal` 폴백도 서지 못하며 ⓒ `governance::maybe_reset_stale_pending_input` 의
    //   모달 AND 항이 상시 참이 된다. 같은 파일의 `scan_composer` 는 리뷰 R1(R6회차)에서 정확히
    //   이 결함을 고쳤다(파일 안에서 판정 분리 금지가 깨져 있던 자리).
    //   이제 `'❯' ∨ 선언된 어댑터 마커` 로 훑는다 — claude 는 두 값이 같아 거동 불변이다.
    //   ★fail-open 우려에 대해: 마커의 출처는 `agents.json` 의 **선언된 `prompt_marker`** 하나이고
    //   (`composer_marker_of`·`merged_prompt_marker` 와 같은 출처 규율 · 성찰 R6 이 세 사본을
    //   맞췄다), 이 스캐너의 산출이 늘리는 것은 **보류**뿐이다(모달 서명 = 거부 근거).
    let mk: Vec<char> = marker
        .filter(|m| !m.is_empty())
        .map(|m| m.chars().collect())
        .unwrap_or_default();
    let mut rows = Vec::new();
    for i in 0..raw.len() {
        let default_hit = raw[i] == '❯';
        let marker_hit = !mk.is_empty() && i + mk.len() <= raw.len() && raw[i..i + mk.len()] == mk[..];
        if !default_hit && !marker_hit {
            continue;
        }
        let mut j = i + if default_hit { 1 } else { mk.len() };
        while j < raw.len() && raw[j].is_whitespace() {
            j += 1;
        }
        // 선택 번호 `N.`(1~2자리) — 뒤가 공백이거나 문말이어야 번호다(`❯ 1.5 hours` 는 아니다).
        let mut k = j;
        while k < raw.len() && raw[k].is_ascii_digit() && k - j < 2 {
            k += 1;
        }
        let numbered_end = (k > j
            && k < raw.len()
            && raw[k] == '.'
            && (k + 1 == raw.len() || raw[k + 1].is_whitespace()))
        .then_some(k + 1);
        let mut label_start = j;
        if let Some(ne) = numbered_end {
            label_start = ne;
            while label_start < raw.len() && raw[label_start].is_whitespace() {
                label_start += 1;
            }
        }
        rows.push(CursorRow {
            cursor_flat: f.raw_pre[i],
            numbered_flat_end: numbered_end.map(|ne| f.raw_pre[ne]),
            label_flat: f.raw_pre[label_start],
            // 꼬리 경계는 **커서 행**에서 잰다(라벨 시작 행이 아니다 — 라벨 탐색은 개행을 건너뛰므로
            // 경계 너머의 글자를 라벨로 집을 수 있고, 그 경우 `label_flat >= tail_end_flat` 로 걸린다).
            tail_end_flat: f.raw_pre[choice_tail_end(raw, i, marker)],
            // 행 끝은 **라벨이 시작하는 행**에서 잰다(커서 행이 아니다 — `❯⏎  1. Yes …` 처럼 라벨이
            // 다음 줄로 접힌 렌더에서 커서 행 끝을 쓰면 '라벨 한 글자도 없음' 이 되어 규칙 ①이 죽는다).
            row_end_flat: f.raw_pre[line_end_of(raw, label_start)],
        });
    }
    rows
}

/// 이 커서 행이 **선택을 모호하게 만드는가**(해소된 행이 아닌 경쟁 커서).
///
/// 【어휘를 버린 이유(리뷰 R4 · codex blocking)】 R3b 는 "코퍼스 라벨 앞머리 4자로 시작하면 경쟁" 이었다.
/// 그 규칙은 어휘를 못 알아본 렌더를 **면제**한다 — `❯ No`(3자) · `❯ No,` 뒤에 푸터가 붙어 `No,E` 가 되는 렌더 ·
/// 번호만 남은 `❯ 2` 가 전부 새어 나가고, 그때 allow 구멍이 열려 Return 이 종료 선택지를 누른다(좌석 사망).
/// 그래서 판정 재료를 **구조**로 바꾼다:
///   ⓐ 번호 붙은 커서 행(`❯ N.`)·점 뒤 공백 없는 번호 행(`❯ 2.No`)은 그 자체가 선택기의 행이다(위치 무관).
///   ⓑ **선택 블록 안**(질문 문면이 처음 나타나는 자리 이후)의 커서는, 그 뒤에 글자가 하나라도 있으면 전부
///      경쟁이다 — 어휘를 묻지 않는다.
///
/// 【면제는 둘뿐이고 둘 다 구조적이다】
///   · **라벨이 아예 없다**(`label_flat == flat.len()`): 커서 뒤로 화면 끝까지 공백뿐이다 = 꼬리의 빈 입력
///     프롬프트(`❯ ` · p10k `╰─❯ ` · 실측 NBSP 꼬리). 선택할 것이 없으므로 Return 이 선택지를 누를 수 없다.
///     ★(리뷰 R4 · codex) **행 단위 공백**으로 재면 안 된다 — `❯⏎  No`(다음 줄로 접힌 선택지)가 빈 프롬프트로
///     오인돼 구멍이 열린다. 그래서 "그 행의 나머지" 가 아니라 **화면 끝까지**를 본다.
///   · **선택 블록보다 앞이다**: 그 관문의 질문이 나오기 **전**의 커서는 이 관문의 선택지가 아니다(부트 로그·
///     스크롤백 셸 프롬프트 `❯ claude`). 블록 경계 자체를 어떻게 잡는지는 [`choice_block_start`] 참조 —
///     **가장 이른** 질문 일치를 쓰는 것이 이 면제를 좁게 유지하는 장치다.
fn cursor_row_competes(row: &CursorRow, flat: &[char], block_start: usize) -> bool {
    if row.numbered_flat_end.is_some() {
        return true;
    }
    // ⓐ' **점 뒤 공백이 없는** 번호 행(`❯ 2.No, exi`) — 엄격 파서(ⓓ)는 `N.` 뒤에 공백/문말을 요구해 이 렌더를
    //    번호로 세지 않는다(`❯ 1.5 hours` 를 배제하려는 규칙이다). 경쟁 판정에서는 **글자가 이어지는 경우만**
    //    번호로 본다 — `2.No` 는 선택지 행, `1.5` 는 아니다(숫자가 이어진다).
    let compact_numbered = {
        let mut k = row.label_flat;
        while k < flat.len() && flat[k].is_ascii_digit() && k - row.label_flat < 2 {
            k += 1;
        }
        k > row.label_flat && k + 1 < flat.len() && flat[k] == '.' && flat[k + 1].is_alphabetic()
    };
    if compact_numbered {
        return true;
    }
    if row.label_flat >= flat.len() {
        return false; // 라벨 없음 = 빈 입력 프롬프트(선택기가 아니다)
    }
    row.cursor_flat >= block_start
}

/// 화면에서 **활성 선택 블록이 시작하는** 평탄화 위치 — 이 뒤의 커서는 전부 그 관문의 선택 후보로 본다.
///
/// 여러 anchor(그 관문의 질문형 needle) 중 **가장 이른 곳에서 시작하는** 것을 쓴다.
///
/// ★(리뷰 R4 · codex) 왜 "마지막 일치의 끝" 이 아니라 "가장 이른 일치의 시작" 인가: 재그리기 잔상이 섞인 화면
///   (질문 조각 → `❯ No` → 같은 관문의 다른 질문 문면 → `❯ 1. Yes …`)에서 마지막 anchor 를 쓰면 잔상
///   `❯ No` 가 질문보다 앞이 되어 면제된다. "질문보다 앞" 은 **셸이라는 증거가 아니다** — 가장 이른 질문을
///   경계로 잡아야 그 관문의 문면이 시작된 뒤의 커서가 하나도 새지 않는다. 면제되는 것은 관문 문면이 아직
///   한 글자도 나오지 않은 구간(부트 로그·셸 스크롤백)뿐이다.
///
/// 하나도 못 찾으면 `0` — 블록 경계를 모른다는 뜻이고, 그때는 **화면 전체가 블록**이다(fail-closed).
fn choice_block_start(flat: &[char], anchors: &[&str]) -> usize {
    let mut start: Option<usize> = None;
    for a in anchors {
        let af: Vec<char> = first_run_gates::flatten(a).chars().collect();
        if af.is_empty() {
            continue;
        }
        if let Some(p) = find_all_chars(flat, &af).first().copied() {
            start = Some(start.map_or(p, |s: usize| s.min(p)));
        }
    }
    start.unwrap_or(0)
}

/// ★(0.14.31 · 리뷰 R3 · codex blocking) 이 화면의 선택이 **모호함 없이 그 라벨로 해소되는가**
/// (평탄화 공간 · 완전 일치 접두 · 활성 선택 블록 안의 경쟁 커서 0).
///
/// 【왜 필요한가】 `inject_guard` 의 폴더신뢰 allow 구멍은 종전에 "종료 라벨 위가 **아니면** 연다"(부정 증거)였다.
/// 잘린 렌더(`❯ 2. No, exi` · `❯ 2.No, exi` · 번호 없는 `❯ No, exi`)는 종료 확정이 아니므로 구멍이 열렸고, 그
/// Return 이 종료 선택지를 눌러 좌석을 죽인다(2.1.261 폴더신뢰 기본 포커스 = `No, exit`). 그래서 구멍의 조건을
/// **양성 증거**로 뒤집는다: 커서가 코퍼스가 선언한 **액션 라벨 전문** 위에 있을 때만 연다. 잘림·미관측·모호는
/// 전부 보류(= 좌석 보존 · 키 0 · 사람 처방)로 접힌다.
///
/// 【모호는 양성을 이긴다(리뷰 R3b·R4 · codex)】 액션 라벨 위의 커서 하나로는 부족하다 — 같은 화면의 **질문 뒤**에
/// 해소되지 않은 다른 선택 커서가 있으면 어느 쪽이 실제 선택인지 모른다. 그때는 양성 증거가 있어도 닫는다
/// ([`cursor_row_competes`]). 면제는 **구조적 증거**로만 한다(질문보다 앞 · 뒤가 공백뿐인 커서) — 어휘로 면제하면
/// 어휘 밖으로 잘린 렌더가 그대로 새어 나간다(R4 blocking 의 정확한 자리).
///
/// 【anchors】 그 관문의 질문형 needle 들. 활성 선택 블록의 시작을 여기서 잰다([`choice_block_start`]) —
/// 관문 문면이 **한 글자도 나오기 전**의 커서(부트 로그·스크롤백 셸 프롬프트 `❯ claude` · p10k)만 면제되고,
/// 그래서 자동확인 가용성이 살아 있다. 빈 목록·미발견이면 화면 전체를 블록으로 본다(가장 조이는 쪽).
///
/// 【H-2 와의 결속】 WP-1 H-2 는 액션(아래 방향키 N발) **뒤에** 이 술어를 다시 재고 Return 을 보낸다 — 그때
/// 화면은 `❯ … Yes, I trust this folder` 하나뿐이므로 구멍이 정확히 열린다(액션 경로는 막히지 않는다).
///
/// 【받아들인 잔여】 커서가 화면에 **하나도 없는** 렌더는 이 술어로 판정할 수 없다 → 거짓(= 보류). 그 가용성
/// 대가(`❯` 를 그리지 않는 렌더에서 자동확인이 열리지 않는다)는 좌석 사망보다 싸다(§3-3).
pub fn cursor_resolves_to_label(screen: &str, label: &str, anchors: &[&str]) -> bool {
    let lf: Vec<char> = first_run_gates::flatten(label).chars().collect();
    if lf.is_empty() {
        return false;
    }
    let f = screen_frame(screen);
    let block = choice_block_start(&f.flat, anchors);
    // ★(성찰 R5) 이 술어의 **유일한** 소비처는 폴더신뢰 자동확인(claude)이다 — 어댑터 마커를
    //   받지 않는다(claude 글리프 `❯` 는 기본 축과 같다). 확인은 '키를 보내도 되는가' 라
    //   커서 집합을 넓히는 것이 곧 **양성 증거를 넓히는 것**이므로, 실측 없는 어댑터의 글리프를
    //   여기 들이지 않는다(모달 서명 쪽은 반대다 — 거기서 넓어지는 것은 보류뿐이다).
    let rows = cursor_rows(&f, None);
    // 양성 증거도 **블록 안**에서만 인정한다 — 이전 화면의 `❯ … Yes …` 잔상이 새 질문 뒤의 잘린 선택을
    // 승인하는 경로를 막는다(리뷰 R4 · codex).
    let starts_here = |r: &CursorRow| -> bool {
        r.cursor_flat >= block
            && r.label_flat + lf.len() <= f.flat.len()
            && f.flat[r.label_flat..r.label_flat + lf.len()] == *lf
    };
    rows.iter().any(starts_here)
        && !rows
            .iter()
            .any(|r| !starts_here(r) && cursor_row_competes(r, &f.flat, block))
}

/// ★(0.14.31 · 리뷰 R5 · codex blocking) **잘린/번호 없는 선택기 커서 행**인가 —
/// 커서 뒤 꼬리(평탄화 · **화면 끝까지**)로 판정한다. `Some((규칙 라벨, flat 끝))` 이면 모달이다.
///
/// 【무엇이 열려 있었나(R4 잔여 blocking)】 R4 는 **확인(Return) 허가**만 좁혔다. 주입 허가
/// ([`crate::inject_guard::decide`])와 부트 준비 판정([`judge`])은 그대로였고, 그래서
/// 화면이 `❯ No, exi`(질문·번호·푸터 없음)뿐인 잘린 렌더에서 코퍼스 식별도 모달 서명도 서지 않아
/// **Ready{MarkerDelta} → 디렉티브 붙여넣기 + Return** 이 부분 렌더된 종료 선택지로 나갔다.
/// 자동확인만 막고 정상 주입 경로를 열어 두면 킬체인은 그대로다 — 그래서 거부를 **공용 서명**에 둔다.
///
/// 【판정 재료가 왜 "선택 행 블록의 꼬리" 인가 — R5 의 '화면 끝까지' 를 좁힌다】 물리 행 끝으로 자르면
/// 좁은 pane 에서 접힌 **확인 에코**(`❯ Yes, I trust this fol⏎der ✔`)의 첫 행이 진부분접두가 되어 통과 후
/// 화면을 관문으로 오탐한다(2026-07-29 킬체인의 **역방향** 회귀 · 정본 요구). 그래서 R5 는 꼬리를 화면
/// 끝까지 봤는데, 그러면 **꼬리에 무관한 줄이 하나만 이어져도 거부가 통째로 취소된다** — codex 가 든
/// 첫 프레임 `❯ No, exi` + 아래 괘선이 정확히 그 구멍이다(그 화면에 본문 + Return 이 나가면 커서는
/// 종료 선택지 위다). 지금은 **선택 행 블록**([`choice_tail_end`])까지만 본다: 접힌 라벨은 계속 이어
/// 붙이고(에코 보호 유지), 괘선·빈 줄·번호 항목 행·다른 커서 행에서 끊는다(무관한 꼬리로 취소 불가).
/// 잘려 보이지만 화면 끝까지의 꼬리에서 **라벨이 완결된** 경우(접힌 에코)는 아래 '완결 증거' 가 면제한다.
///
/// 【규칙】 꼬리에서 선택 번호(`N.`/`NN.` — 뒤가 글자이거나 문말일 때만 · `1.5` 배제)를 벗긴 뒤:
///   · 비어 있지 않은 **진부분접두**([`MODAL_CHOICE_LABELS`] 중 하나보다 짧고 그 앞부분과 일치)
///     → `clipped-choice-row`(렌더가 라벨 도중에 멎었다).
///   · **완전 라벨로 시작**(번호가 없어 ⓒ 가 못 잡고, 종료 라벨이 아니어서 ⓐ 도 못 잡는
///     `❯ Yes, try it` · `❯ Not now`) → `cursor-on-choice-label`.
///   · 번호를 벗긴 나머지가 비었거나 꼬리가 **숫자 1~2자뿐**(`❯ 2`) → `clipped-choice-row`.
/// 라벨이 아예 없는 커서(`❯ ` 뒤로 화면 끝까지 공백)는 **빈 composer** 이므로 걸리지 않는다.
///
/// 【어휘를 다시 쓰는 것이 R4 의 결정을 뒤집는가 — 아니다】 R4 가 지운 어휘 규칙은
/// [`cursor_row_competes`] 의 **면제**(fail-open)였다: 어휘를 못 알아본 렌더가 경쟁에서 빠져 구멍이
/// 열렸다. 여기 어휘는 **거부**(fail-closed)다 — 못 알아본 렌더는 종전과 똑같이 흐르고, 알아본
/// 렌더만 보류로 접힌다. 방향이 반대이므로 같은 실패 모드가 아니다.
///
/// 【남는 것(정직 · 노트 §14-3)】 커서만 그려지고 라벨이 **아직 한 글자도 오지 않은** 프레임
/// (`❯ ` 뒤 화면 끝)은 정상 빈 composer 와 **같은 관측**이라 이 술어로 가를 수 없다. 그 창은
/// 부트 폴링의 관문 증거 이월(`cys.rs` 의 `gate_evidence_seen`)이 좁히고, 폴링 틱 사이에만
/// 존재했다 사라진 프레임은 화면·시간만으로는 판정 불가다(codex R5 · 종료 조건 없음).
/// 선택 번호(`N.`/`NN.`)를 벗긴 나머지 — 뒤가 글자이거나 문말일 때만 번호로 본다(`1.5 hours` 배제).
fn strip_choice_number(tail: &[char]) -> &[char] {
    let mut d = 0usize;
    while d < tail.len() && d < 2 && tail[d].is_ascii_digit() {
        d += 1;
    }
    if d > 0 && d < tail.len() && tail[d] == '.' && (d + 1 == tail.len() || tail[d + 1].is_alphabetic()) {
        &tail[d + 1..]
    } else {
        tail
    }
}

/// ★(0.14.31 · triage R1-WP1-HF · C-B1 ⓑ) 이 꼬리가 라벨을 **실제로 완결했는가** — [`clipped_choice_cursor`]
/// 의 잘림 거부를 면제하는 유일한 증거(접힌 확인 에코 보호 · 2026-07-29 킬체인의 역방향 회귀 차단).
///
/// 【무엇이 틀렸었나】 R7 은 이것을 **접두 일치**로 셌다(`body[..lf.len()] == lf`). 그러면 잘린 선택기
/// 아래에 우연히 다른 라벨을 *단어 안에서* 완성하는 문면이 오는 것만으로 면제가 선다 —
/// `❯ Yes, I ⏎acceptance tests pending` 은 `Yes, I accept` 를 완성한 것처럼 보이지만 실제 화면의
/// 선택기는 `Yes, I trust this folder` 의 잘린 렌더다(판정자 반례 ⓑ). 면제가 서면 서명 0 = 본문 +
/// Return 이 부분 렌더된 선택기로 나간다.
///
/// 【장치】 면제를 접두가 아니라 **양성 에코 증거**로 세운다: 라벨이 끝난 **바로 그 자리**에
/// 확인 마크([`MODAL_CONFIRM_MARKS`])가 와야 완결로 인정한다. 마크 뒤의 문면은 자유다
/// (`… folder ✔ Welcome back` — 기존 전수 접힘 핀 보존). 단어 경계(`뒤가 영숫자가 아니면 완결`)로는
/// 부족하다는 것이 codex 설계 검토의 반례다: `❯ Yes, I ⏎accept, then continue` 는 쉼표 때문에
/// 면제되고, 평탄화 공간에는 공백이 없어 그것은 애초에 단어 경계도 아니다.
///
/// 【왜 확인 마크가 근거인가】 실측이다 — `first_run_gates` 코퍼스의 확인 에코 전사가
/// `Yes, I trust this folder ✔` · `❯ 2. Dark mode ✔` 이고(fixtures `TRUST_ECHO_THEN_DISCLAIMER`),
/// **살아 있는** 선택 행은 라벨 뒤에 마크를 달지 않는다. 즉 마크는 "이 라벨은 이미 눌렸다" 의
/// 양성 증거이고, 그것이 없는 완결은 완결된 **선택지 행**일 수 있다(그 화면은 보류가 옳다).
///
/// 【남는 잔여(정직)】 확인 마크를 쓰지 않는 렌더의 접힌 에코는 이제 보류로 접힌다(가용성 대가).
/// 방향은 조이는 쪽이고(면제 집합이 줄었을 뿐 늘지 않았다), 실측 어휘가 넓어지면 상수만 넓히면 된다.
fn tail_completes_a_label(body: &[char]) -> bool {
    MODAL_CHOICE_LABELS.iter().any(|label| {
        let lf: Vec<char> = first_run_gates::flatten(label).chars().collect();
        !lf.is_empty()
            && body.len() >= lf.len()
            && body[..lf.len()] == lf[..]
            && body.get(lf.len()).is_some_and(|c| MODAL_CONFIRM_MARKS.contains(c))
    })
}

fn clipped_choice_cursor(
    flat: &[char],
    label_flat: usize,
    row_end: usize,
    tail_end: usize,
) -> Option<(&'static str, usize)> {
    let end = tail_end.min(flat.len());
    if label_flat >= end {
        // 라벨 없음 = 빈 입력 프롬프트 · 또는 라벨이 **블록 경계 너머**다(커서 행 아래의 괘선·다른 요소를
        // 라벨로 집은 경우 — 그것은 이 커서의 선택지가 아니다).
        return None;
    }
    let tail = &flat[label_flat..end];
    // 숫자만 남은 꼬리(`❯ 2`) — 렌더가 번호에서 멎었다.
    if tail.len() <= 2 && tail.iter().all(|c| c.is_ascii_digit()) {
        return Some(("clipped-choice-row", end));
    }
    let body = strip_choice_number(tail);
    if body.is_empty() {
        return Some(("clipped-choice-row", end)); // `❯ 2.` — 번호만 그려졌다
    }
    // ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B1 + claude major) **부분 라벨은 행에서 재고,
    //   완결 증거는 블록 안에서만 센다.**
    //
    //   R6 은 판정 재료를 선택 행 블록으로 좁히고 면제(완결 증거)를 **화면 끝까지**로 뒀다. 두 좌표계가
    //   어긋나서 두 구멍이 남았다:
    //     ⓐ 블록이 경계 없이 이어지는 꼬리(평범한 다음 줄)가 그대로 `body` 에 붙어 진부분접두가 깨졌다
    //        → `❯ No, exi⏎  이어지는 출력` 이 서명 0(= 본문 + Return 이 종료 선택지로 나간다).
    //     ⓑ 블록 **경계 너머**의 글자가 라벨을 완성해 면제를 발동시켰다
    //        → `❯ No, exi⏎⏎to continue press enter` 가 서명 0.
    //   지금은 **라벨이 시작한 물리 행**(`row`)이 진부분접두인지를 묻고, 면제는 **같은 블록 안에서**
    //   그 라벨이 실제로 완성됐는지로만 준다(접힌 확인 에코 보호는 그대로 — 접힘은 경계가 아니라 블록
    //   안에서 이어진다). 무관한 문면은 어느 쪽에서도 **완결의 증거가 아니다**.
    let row = &flat[label_flat..row_end.clamp(label_flat, end)];
    let row_body = strip_choice_number(row);
    // ★완결 증거는 **라벨 전체 집합에 대해 한 번** 센다(라벨마다 따로 세면 안 된다 — codex 설계 검토
    //   R7 반례: 접힌 에코 `❯ Yes, I⏎accept ✔`의 첫 행 `Yes,I` 는 *다른* 라벨(`Yes, I trust this folder`)의
    //   진부분접두라, 그 라벨의 완결만 보면 면제가 서지 않아 **완결된 에코가 관문으로 오탐**된다 =
    //   2026-07-29 킬체인의 역방향 회귀). 좌표계는 화면 끝이 아니라 **이 블록의 꼬리**다(claude major).
    let completed = tail_completes_a_label(body);
    // ★(0.14.31 · triage R1-WP1-HF · C-B1 ⓐ) **숫자 전용 거부를 물리 행에도 건다.** 위의 이른 거부는
    //   `tail`(블록 전량)만 봤다 — 그래서 `❯ 2` 아래에 평범한 한 줄이 이어지기만 하면 블록이 2자를
    //   넘겨 거부가 통째로 사라졌다(물리 행은 여전히 `2` 뿐인데도). 그 프레임에 본문 + Return 이
    //   나가면 커서는 부분 렌더된 선택기 위다(판정자 반례 ⓐ · 좌석 사망 계급).
    //   면제는 부분 라벨 규칙과 **같은 완결 증거**를 쓴다(같은 사실에 두 벌의 예외를 두지 않는다).
    //   재는 것은 **원본 행**(`row`)이다(번호를 벗긴 `row_body` 가 아니다 — codex 설계 검토):
    //   `❯ 12` 는 숫자 두 자리로 잡히고, `❯ 2.` 는 번호를 벗기면 남는 것이 없어 잡히며,
    //   `❯ 1.5` 는 번호 파서가 소수를 벗기지 않으므로 이 규칙에 걸리지 않는다(기존 경계 보존).
    if !completed
        && !row.is_empty()
        && (row_body.is_empty() || (row.len() <= 2 && row.iter().all(|c| c.is_ascii_digit())))
    {
        return Some(("clipped-choice-row", end));
    }
    // 완전 라벨은 **꼬리 전량과 같을 때만** 센다(뒤에 다른 글자가 이어지면 아니다). `starts_with`
    // 로 넓히면 좁은 pane 에서 접힌 **확인 에코**(`❯ Yes, I trust this fol⏎der ✔⏎Welcome back`)의
    // 꼬리가 라벨로 시작해 통과 후 화면이 관문으로 오탐된다 — 2026-07-29 킬체인의 역방향 회귀다
    // (codex R5 반례). 종료 라벨의 '커서가 종료 위' 축(ⓐ)은 종전대로 접두로 본다(용도가 다르다).
    // ★(0.14.31 · triage R1-WP1-HF · C-B1) 이 검사는 잘림 규칙보다 **먼저** 돈다. 종전에는 라벨마다
    //   [잘림 → 전량일치] 순으로 돌았고, 접두 기반 `completed` 가 전량일치를 함께 면제해 주었기
    //   때문에 순서가 드러나지 않았다. 면제를 확인 마크로 좁힌 지금은 순서가 판정을 가른다 —
    //   `❯ No, exi⏎  t`(접힌 종료 **전문**)의 행은 다른 라벨의 진부분접두이기도 하므로, 잘림이
    //   먼저 돌면 종료 전문이 `clipped-choice-row` 로 접혀 `cursor-on-choice-label` 축이 사라진다
    //   (핀 `r5_clipped_choices_do_not_widen_cursor_on_exit`). 두 규칙 다 보류이므로 안전 방향은
    //   같고, 갈리는 것은 **어느 사실을 기록하는가**다 — 완결이 관측됐으면 그것을 기록한다.
    for label in MODAL_CHOICE_LABELS {
        let lf: Vec<char> = first_run_gates::flatten(label).chars().collect();
        if !lf.is_empty() && *body == lf[..] {
            return Some(("cursor-on-choice-label", label_flat + lf.len()));
        }
    }
    for label in MODAL_CHOICE_LABELS {
        let lf: Vec<char> = first_run_gates::flatten(label).chars().collect();
        if lf.is_empty() {
            continue;
        }
        if !completed && !row_body.is_empty() && row_body.len() < lf.len() && *row_body == lf[..row_body.len()]
        {
            return Some(("clipped-choice-row", end));
        }
    }
    None
}

/// 화면에 **모달 어휘**가 있는가 — 코퍼스와 독립인 순수 술어(모듈 머리말 참조).
///
/// 규칙(하나라도 걸리면 `Some`):
///   ⓐ `cursor-on-exit`        — `❯` 뒤(선택 번호 `N.` 이 있어도 좋다)에 `No, exit`.
///   ⓑ `confirm-cancel-footer` — 평탄화 화면에 `Enter to confirm` ∧ `Esc to cancel`.
///   ⓒ `choice-row`            — `N.` 바로 뒤에 선택지 라벨([`MODAL_CHOICE_LABELS`]) · `N` 앞은
///                               경계(문두·공백·`❯`)여야 한다(에코·본문 안의 우연한 `2.` 배제).
///   ⓓ `cursor-on-numbered-item` — `❯ N.`(뒤가 공백/문말) — 선택기의 커서 행 그 자체. 잘린
///                               테마·로그인 화면(질문 줄 소실 · 라벨은 코퍼스 어휘 밖)을 이것이 잡는다.
/// 반환값의 `flat_end`·`cursor_on_exit` 는 소비처(생애 창 · allow 구멍)의 재료다.
///
/// ★(0.14.31 · 리뷰 R3) 커서 행 스캐너는 [`cursor_rows`] 하나이고 좌표계는 [`screen_frame`] 하나다 —
///   allow 구멍의 양성 증거([`cursor_resolves_to_label`])와 이 서명이 **같은 것을 본다**(판정 분리 금지).
///   좌표계도 하나다([`screen_frame`] — 정규화·평탄화·원문 셋을 한 번에 만든다).
pub fn modal_signature(screen: &str) -> Option<ModalSignature> {
    modal_signature_with_marker(screen, None)
}

/// 위의 **어댑터 인지판**(0.14.31 · 성찰 R5 · major) — 선택 커서 스캐너가 `'❯'` 외에 이 좌석의
/// 선언된 composer 글리프도 본다([`cursor_rows`] doc 에 근거 전문).
///
/// `marker == None` 이면 [`modal_signature`] 와 **완전히 같다**(claude 는 `❯` 라 두 경로가 같은
/// 값을 낸다). 소비처가 좌석 어댑터를 손에 들고 있으면 이쪽을 부른다 — `judge`(`modal_on_screen`) ·
/// `modal_foreground` · `governance::maybe_reset_stale_pending_input` 셋이 그렇다.
pub fn modal_signature_with_marker(screen: &str, marker: Option<&str>) -> Option<ModalSignature> {
    let f = screen_frame(screen);
    let (norm, flat) = (&f.norm, &f.flat);
    let mut sig = ModalSignature {
        kinds: Vec::new(),
        flat_end: 0,
        cursor_on_exit: false,
    };
    // ★(리뷰 R2 · codex blocking) 라벨 대조는 **평탄화 공간**에서 한다 — 접힌 렌더(`No, ex⏎it` · CRLF 동일)는
    //   정규화 공간에서 `No, ex it` 가 되어 종전 ⓐ 를 지나쳤고, 코퍼스 식별(`identify` · 평탄화)은 그 화면을
    //   여전히 폴더신뢰로 읽어 allow 구멍이 열렸다(자동확인 Return = 종료 선택 = 좌석 사망). 두 판정기가 같은
    //   공간을 봐야 벨트에 구멍이 없다. norm→flat 은 `pre[]`, flat→norm 은 `flat_to_norm[]` 이 잇는다.
    let flat_to_norm: Vec<usize> = norm
        .iter()
        .enumerate()
        .filter(|(_, c)| **c != ' ')
        .map(|(i, _)| i)
        .collect();
    let exit_flat: Vec<char> = first_run_gates::flatten(MODAL_EXIT_LABEL).chars().collect();
    let starts_at_flat = |fl: usize, label: &[char]| -> bool {
        fl + label.len() <= flat.len() && flat[fl..fl + label.len()] == *label
    };

    // ⓐ·ⓓ·ⓔ·ⓕ — 선택 커서 행(스캐너는 `cursor_rows` 하나 · allow 구멍의 양성 증거와 같은 것을 본다).
    for row in cursor_rows(&f, marker) {
        if let Some(ne) = row.numbered_flat_end {
            sig.note("cursor-on-numbered-item", ne);
        }
        // 커서 뒤 첫 비공백 문자부터 평탄화 공간에서 `No,exit` — 단어 안 줄바꿈·CRLF·열 정렬 전부 흡수.
        let fl = row.label_flat;
        if starts_at_flat(fl, &exit_flat) {
            sig.cursor_on_exit = true;
            sig.note("cursor-on-exit", fl + exit_flat.len());
        }
        if let Some((kind, end)) = clipped_choice_cursor(&f.flat, fl, row.row_end_flat, row.tail_end_flat) {
            sig.note(kind, end);
        }
    }

    // ⓒ — 번호 붙은 선택지 행(커서 유무 무관 · 접힌 라벨 포함). 라벨 검색은 평탄화 공간(단어 안 줄바꿈까지
    //   흡수 · 리뷰 R2), 앞 경계(`N.`)는 정규화 공간에서 본다(평탄화하면 앞 라벨 꼬리가 번호에 붙는다).
    for label in MODAL_CHOICE_LABELS {
        let lf: Vec<char> = first_run_gates::flatten(label).chars().collect();
        for fp in find_all_chars(&flat, &lf) {
            let p = flat_to_norm[fp];
            let label_end_flat = fp + lf.len();
            // 라벨 바로 앞: [경계][N]{1,2}[.][ ]? — 경계 = 문두 · 공백 · `❯`.
            let mut q = p;
            if q > 0 && norm[q - 1] == ' ' {
                q -= 1;
            }
            if q == 0 || norm[q - 1] != '.' {
                continue;
            }
            let dot = q - 1;
            let mut d = dot;
            while d > 0 && norm[d - 1].is_ascii_digit() && dot - d < 2 {
                d -= 1;
            }
            if d == dot {
                continue; // 숫자 없음
            }
            let boundary_ok = d == 0 || norm[d - 1] == ' ' || norm[d - 1] == '❯';
            if boundary_ok {
                sig.note("choice-row", label_end_flat);
            }
        }
    }

    // ⓑ — 확인/취소 푸터(평탄화 공간 · 화면 단위 AND).
    let footer_ends: Vec<usize> = MODAL_FOOTER
        .iter()
        .filter_map(|f| {
            let ff: Vec<char> = first_run_gates::flatten(f).chars().collect();
            rfind_chars(&flat, &ff).map(|i| i + ff.len())
        })
        .collect();
    if footer_ends.len() == MODAL_FOOTER.len() {
        sig.note("confirm-cancel-footer", footer_ends.into_iter().max().unwrap_or(0));
    }
    if screen.rsplit_once('❯').is_some_and(|(_, tail)|
        first_run_gates::flatten(tail).ends_with("entertoconfirm·esctocancel"))
    {
        sig.note("confirm-cancel-footer", flat.len());
    }

    if claude_limit_form(screen).is_some() {
        sig.note("claude-limit", flat.len());
    }
    (!sig.kinds.is_empty()).then_some(sig)
}

/// A7119. Both menus use the same heading. The spend form has an unnumbered
/// selector, unlike a normal permission panel. Match the rows together, even
/// across hard wraps. No amounts, account identifiers or title assumptions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClaudeLimitForm {
    Spend,
    Rate,
}

pub fn claude_limit_form(screen: &str) -> Option<ClaudeLimitForm> {
    if !screen.contains('❯') {
        return None;
    }
    let flat = first_run_gates::flatten(screen);
    let (heading, panel) = match flat.rsplit_once("Whatdoyouwanttodo?") {
        Some((_, tail)) => (true, tail),
        None => (false, flat.as_str()),
    };
    let (before, selected) = panel.rsplit_once('❯')?;
    // The last selector must belong to the form itself. A later composer
    // (including a draft) leaves the old menu in history.
    let spend = selected.starts_with("Adjustmonthlyspendlimit")
        || selected.starts_with("Waitforlimittoreset")
            && (before.contains("Adjustmonthlyspendlimit") || panel.contains("deletetoremovelimit")
                || panel.contains("toraisethelimit") || panel.contains("deletetoremoveit"));
    if heading && before.contains("usagecreditbalance:")
        && (spend || "Adjustmonthlyspendlimit:".starts_with(selected) && !selected.is_empty())
        || spend && (panel.contains("entertoconfirm") || panel.contains("deletetoremovelimit"))
    {
        return Some(ClaudeLimitForm::Spend);
    }
    if (heading || panel.contains("entertoconfirm"))
        && ["1.Stopandwaitforlimittoreset", "2.Waithere,thencontinueautomatically",
            "3.Switchtousagecredits", "3.Askyouradminformoreusage"]
            .iter().any(|label| selected.starts_with(label)
                || selected.len() >= 6 && label.starts_with(selected))
    {
        return Some(ClaudeLimitForm::Rate);
    }
    None
}

/// ★(0.14.31 · WP-5 · CONTRACTS B-1 "판정 분리 금지") 큐 배달 게이트(`cysd::governance`)가 **공유**하는
/// 전경 모달 술어 — 화면에 모달 어휘가 있고 그것이 **역사가 아닐 때**(마커 뒤에 있거나 · 마커의 마지막
/// 줄이 빈 대기 프롬프트가 아니거나 · 꼬리에 레이아웃 양성 증거가 없을 때) `Some`. 마커 미정의·부재는
/// **닫지 않는다**(fail-closed = 모달 어휘가 있으면 전경으로 본다). 재주입 창([`modal_window_closed`])과
/// 같은 판정기다 — 두 소비처가 각자 판정하면 벨트에 구멍이 난다.
pub fn modal_foreground(screen: &str, marker: Option<&str>) -> Option<ModalSignature> {
    let sig = modal_signature_with_marker(screen, marker)?;
    if modal_left_behind(&sig, screen, marker) {
        None
    } else {
        Some(sig)
    }
}

/// ★(0.14.31 · WP-5) 큐 배달 게이트가 공유하는 **번호 선택지 행** 술어([`is_numbered_item_row`]) — 커서행이
/// `N. …` 이면 그 행은 composer 가 아니라 선택기다(codex `› 1. Yes, continue` · claude `❯ 1. Yes`).
pub fn numbered_item_row(line: &str) -> bool {
    is_numbered_item_row(line)
}

/// 모달 거부의 생애 창 — [`gate_axis_window_closed`] 와 **같은 부호**(부트 상수 개방 · 재주입은
/// 전경 판정으로만 닫힘). `true` = 이 모달 문면은 역사다(창 닫힘 · 거부하지 않는다).
fn modal_window_closed(o: &Observed, sig: &ModalSignature) -> bool {
    match o.site {
        Site::Boot => false,
        Site::Reinject => modal_left_behind(sig, o.screen, marker_of(o)),
    }
}

/// 모달 문면이 화면의 **전경이 아님**을 잰다 — 축 ②(문면 전량이 마커보다 앞) ∧ 축 ①'(마커 줄이 빈 대기
/// 프롬프트 ∧ 꼬리가 입력 상자·상태줄 레이아웃 · [`waiting_prompt_with_harmless_trailer`]).
/// **fail-closed**: 마커 미정의·부재·빈 마커는 창을 닫지 않는다.
///
/// ★(리뷰 R1) 종전 축 ①은 [`gate_block_left_behind`] 와 같은 "마커 뒤 **화면 전체**가 공백" 이었다.
/// 라이브 claude 2.1.261 그리드는 입력 상자 아래에 괘선·상태줄을 그리므로 그 조건은 라이브 좌석에서
/// 결코 참이 되지 않았고, 본문에 모달 어휘가 한 번 보이면(감사표 `cat` · 관문 좌석 `read-screen` 출력)
/// 그 문면이 스크롤로 사라질 때까지 pack-update 재주입이 보류됐다(귀결은 보류라 안전했지만 영구 미주입
/// 방향의 결함). 줄 단위 축 ①' 는 선택 커서(`❯ 1. Yes…` — 같은 줄에 라벨)와 대기 프롬프트(`❯ ` 뒤 공백만)를
/// 정확히 가르고, 꼬리에는 **양성 레이아웃 증거**를 요구한다(codex 설계 검토: 빈 `❯` 줄 아래에 모달
/// 본문이 이어지는 형상 — 부분 렌더·접힌 라벨·빈 텍스트 입력 필드 — 은 애매하므로 닫지 않는다).
/// ★(0.14.39 라운드4 · 관문 축 ① 이사) `src/readiness.rs:466` 의 관문 축도 이번에 같은 줄 단위
/// 판정기를 OR 로 받았다(CONTRACTS B-1 "판정 분리 금지"). 두 생애 창 모두 축 ②를 AND 로 유지한다.
fn modal_left_behind(sig: &ModalSignature, screen: &str, marker: Option<&str>) -> bool {
    let Some(m) = marker else {
        return false;
    };
    let fm: Vec<char> = first_run_gates::flatten(m).chars().collect();
    if fm.is_empty() {
        return false;
    }
    let fs: Vec<char> = first_run_gates::flatten(screen).chars().collect();
    let Some(marker_last) = rfind_chars(&fs, &fm) else {
        return false;
    };
    // 축 ② — 모달 문면 전량이 그 마커보다 앞이다(역사). 마커 뒤에 모달 어휘가 있으면 전경이다.
    if sig.flat_end > marker_last {
        return false;
    }
    // 축 ①' — 마커의 마지막 선두 후보 행이 빈 대기 프롬프트이고, 그 아래 꼬리가 무해한 레이아웃이다.
    waiting_prompt_with_harmless_trailer(screen, m)
}

/// 한 줄이 **괘선**(입력 상자 테두리)인가 — 박스 문자(U+2500..=U+259F)가 [`PROMPT_TRAILER_RULE_MIN_RUN`]
/// 이상 **연달아** 있고, 그 밖의 비공백 문자가 없다(문장 속 `─` 한두 개는 괘선이 아니다).
pub fn is_rule_line(line: &str) -> bool {
    let (mut run, mut best) = (0usize, 0usize);
    for c in line.chars() {
        if ('\u{2500}'..='\u{259F}').contains(&c) {
            run += 1;
            best = best.max(run);
        } else if c.is_whitespace() {
            run = 0;
        } else {
            return false;
        }
    }
    best >= PROMPT_TRAILER_RULE_MIN_RUN
}

/// ★(0.15.2 · S1-QUEUEBLOCK · dept-5) The composer's TOP border with a label drawn into it - `────…──── <label> ─` (claude
/// 2.1.330 draws a task title there: dept-5 head s595, 2026-11-22/23, saved screens in `src/testdata/composer_labelled_border/`).
/// [`is_rule_line`] rejects it and must keep rejecting it (a draft line of that shape is text).
/// Only [`marker_row_is_composer_row`] uses it, and only for the row DIRECTLY above the picked marker row.
///
/// ★INTEG-LABELLED-BORDER (F1b · integration item 14 · CEO A1123 · RULING-LABELLED-BORDER-OVERLAP A: one rule, the stricter one)
/// — is `line` the composer box's own TOP border carrying a label? Measured on claude 2.1.332 (fixtures
/// `src/bin/cysd/fixtures/labelled_border/`): `──…── login ─`, `──…── login (Branch) ─`, `──…── 진행률 결정론 산출 ─` - a run of box characters, one space, the label, one space, one
/// more box character; the label is the session name of `claude -n`, a branched session's `<name> (Branch)` or a task
/// title. [`is_rule_line`] rejects such a line (text in it), so the walk in [`marker_row_is_composer_row`] went past it into
/// the transcript, met the echo of the last prompt and read an idle composer as a human draft - the seat's queue then waited
/// for hours (head seats 2026-11-22 and 2026-11-25).
///
/// Accepted by shape AND geometry, so a pasted look-alike cannot stop the walk (the costly direction: a real draft read as
/// empty is typed over - F1b):
///  ⓐ it starts at column 0 with at least [`PROMPT_TRAILER_RULE_MIN_RUN`] box characters - a draft row never starts at
///    column 0: claude draws every continuation row, pasted or soft-wrapped, two columns in (measured: fixtures c6, c10);
///    ★A6605: a title that fills the box leaves fewer, down to none (measured: s381, 60 columns: ` [title…] ─`). Such a row
///    is the border only in the exact drawn form: ONE closing box character and exactly one space on each side of the title -
///    so a row two columns in is still refused;
///  ⓑ then one space, a label, one space and a run of box characters to the end; the label holds no box character, no `❯`
///    and not the adapter's `marker` (a title that holds one keeps reading as a draft);
///  ⓒ its display width equals `width` - the closing bottom border's - so it spans the box as the CLI draws it. A character
///    whose width [`cell_width`] does not know (an arrow, a check mark, an emoji, a Thai letter) takes 0 to 2 cells: the line is
///    the border when `width` lies between the least and the greatest width it can have (LONGTITLE-2 P3).
fn is_labelled_top_border(line: &str, marker: &str, width: usize) -> bool {
    let line = line.trim_end();
    let is_box = |c: char| ('\u{2500}'..='\u{259F}').contains(&c);
    let lead = line.chars().take_while(|c| is_box(*c)).count();
    let rest: Vec<char> = line.chars().skip(lead).collect();
    let trail = rest.iter().rev().take_while(|c| is_box(**c)).count();
    if trail == 0 {
        return false; // ⓑ - no closing box character
    }
    let mid: String = rest[..rest.len() - trail].iter().collect();
    let Some(label) = mid.strip_prefix(' ').and_then(|m| m.strip_suffix(' ')) else {
        return false; // ⓑ - the label is set off by one space on each side
    };
    if lead < PROMPT_TRAILER_RULE_MIN_RUN && (trail != 1 || label.starts_with(char::is_whitespace) || label.ends_with(char::is_whitespace)) {
        return false; // ⓐ - a short run at the start: only the exact drawn form
    }
    if label.trim().is_empty()
        || label.chars().any(is_box)
        || label.contains('❯')
        || (!marker.is_empty() && label.contains(marker))
    {
        return false; // ⓑ
    }
    let (least, most) = line.chars().fold((0, 0), |(a, b), c| match cell_width(c.encode_utf8(&mut [0; 4])) {
        Some(n) => (a + n, b + n),
        None => (a, b + 2),
    });
    (least..=most).contains(&width) // ⓒ
}

/// The two adjacent borders around an empty Claude input row (A6946).
pub fn claude_composer_borders(top: &str, bottom: &str) -> bool {
    let bottom = bottom.trim_end();
    is_rule_line(bottom) && !bottom.starts_with(char::is_whitespace)
        && ((!top.starts_with(char::is_whitespace) && is_rule_line(top))
            || is_labelled_top_border(top, "❯", bottom.chars().count()))
}

/// Display width of `s` in terminal cells, or `None` when a character's width is not certain here: 1 for ASCII, Latin,
/// Greek, Cyrillic letters, general punctuation and box drawing; 2 for Hangul and CJK; anything else (emoji, combining
/// marks, format characters) is unknown.
fn cell_width(s: &str) -> Option<usize> {
    s.chars().try_fold(0usize, |n, c| {
        let w = match c as u32 {
            0x20..=0x7E | 0xA0..=0x24F | 0x370..=0x3FF | 0x400..=0x482 | 0x48A..=0x4FF | 0x2010..=0x2027 | 0x2030..=0x205E
            | 0x2500..=0x259F => 1,
            0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 => 2,
            _ => return None,
        };
        Some(n + w)
    })
}

/// 번호 붙은 선택지 행(`  2. Yes…` · `2.` 문말)인가 — 선택기의 항목 행 그 자체(커서 유무 무관).
/// 규칙 ⓓ와 같은 번호 문법(1~2자리 · `.` · 뒤 공백/문말)이다.
fn is_numbered_item_row(line: &str) -> bool {
    let t = line.trim_start();
    // 앞머리 숫자 길이(바이트 = 문자 · ASCII). 이터레이터 계수 어휘를 쓰지 않는다 — H-PRED-8 은 판정부
    // 슬라이스에서 그 어휘 자체를 금지한다(마커 개수 비교 회귀 차단 핀 · 주석 포함 문자열 검사).
    let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    if digits == 0 || digits > 2 {
        return false;
    }
    let rest = &t[digits..];
    rest.starts_with('.') && rest[1..].chars().next().is_none_or(|c| c == ' ')
}

/// 마커의 마지막 **선두 후보 행**이 빈 대기 프롬프트(마커 뒤 그 줄에 공백만)이고, 그 아래 꼬리가 **입력
/// 상자·상태줄 레이아웃**인가(리뷰 R1 · 축 ①').
///
/// 꼬리(마커 줄 아래의 비공백 줄들)의 판정:
///   · 비어 있음 → 참(마커가 화면의 마지막 문면 — 종전 축 ①과 같은 화면).
///   · 모달 형상 금지 — 꼬리 어느 줄에도 선택 커서 `❯` 나 번호 항목 행이 없어야 한다(부분 렌더 · 접힌 라벨).
///   · 레이아웃 양성 증거 — 첫 줄이 괘선(입력 상자 아래 테두리 · 2.1.261) **또는** 어느 줄에
///     [`PROMPT_TRAILER_TOKENS`] 상태줄 어휘가 있다(2.1.241 `? for shortcuts` · 2.1.261 `⏵⏵ bypass
///     permissions on (shift+tab to cycle)`). 증거가 없으면 **닫지 않는다** — 빈 `❯` 줄 아래의 정체
///     모를 본문은 모달의 일부일 수 있다(빈 텍스트 입력 필드 · 그리는 중인 프레임).
/// 선두 후보 행이 없거나 마커를 줄 단위로 찾을 수 없으면(마커가 줄을 넘어 접힘) 참을 주장하지 않는다.
fn waiting_prompt_with_harmless_trailer(screen: &str, marker: &str) -> bool {
    match scan_composer(screen, marker, None) {
        Some(sc) => sc.trailer_empty || sc.strong,
        None => false,
    }
}

/// ★(0.14.31 · 리뷰 R5 · codex blocking / 리뷰 R2(R7회차)) 같은 스캐너의 **엄격판(강한 증거)** — 마커 줄
/// **아래**에 입력 상자 괘선·상태줄이 실제로 있을 때만 참이다(꼬리가 비면 거짓).
///
/// 【왜 두 판이 필요한가 — 묻는 것이 다르다】
///   · 재주입 생애 창의 관대판([`waiting_prompt_with_harmless_trailer`])은 "모달이 **역사**인가" 를
///     묻는다. 거기서 꼬리가 비었다는 것은 **모달 본문이 더 없다**는 뜻이라 창을 닫아도 안전하다.
///   · "지금 이 `❯` 가 composer 인가, 아직 라벨이 안 그려진 선택기인가" 를 묻는 두 소비처는 **엄격판**을
///     쓴다: 부트의 **관문 증거 이월**(`cys.rs::gate_carry_ok`)과 **큐 배달의 alt-screen 자격**
///     (`cysd::governance::prompt_gate_input` 의 `layout_ok`). 꼬리가 비어 있는 `❯ ` 는 **정확히 두 경우가
///     구별되지 않는 프레임**이므로, 거기서 참을 주면 두 장치가 통째로 무의미해진다.
///   ★(0.14.31 · 리뷰 R1(R6회차) · claude 적대) 배달 게이트는 R5 에서 관대판을 쓰고 있었다 — vt100
///     `Grid::write_contents` 가 후행 개행을 잘라 내므로 마커 행이 마지막 비공백 행이면 꼬리는 **항상**
///     빈 벡터이고, 그러면 `layout_ok` 가 무조건 참이 되어 `prompt_gate_verdict` 문서가 약속한
///     "레이아웃 양성 증거" 가 사실상 없었다(BLOCKED_ALT_SCREEN 이 나지 않았다).
/// 스캐너는 하나이고 갈리는 것은 **증거 등급**뿐이다(판정 분리 금지).
///   ★(리뷰 R2(R7회차)) R6 이 여기 넣었던 "마커 **위** 상태줄" 예외는 이 함수에서 **빠졌다** — 그것은
///     [`composer_layout_static_ok`] 의 **약한 증거**이고 출력 정적과 AND 여야 한다(codex R7 D2 반례:
///     역사적 상태줄 · 라벨 미도색 선택기가 같은 문자열을 만든다). 인자 없는 구 이름
///     (`waiting_prompt_layout_positive`)은 **삭제했다** — 남겨 두면 그 이름을 부르는 소비처가
///     '약한 증거까지 포함' 으로 오해할 수 있고, 오용 경로를 지우는 것이 R6 이 관대판에 한 처분과 같다.
///
/// 【왜 필요한가 — 치명위험 ③】 R6 은 이 술어를 두 소비처(부트 관문 증거 이월 · 큐 alt-screen 배달 자격)에
/// 걸었는데, 그 증거 어휘(`PROMPT_TRAILER_TOKENS` · 괘선)는 **claude 문면**이다. codex-cli 0.153.4 의 유휴
/// composer 는 `› Ask Codex to do anything` + 상태줄 `gpt-6-astra medium · ~…` 라서 괘선도 상태줄 어휘도
/// 없고, 게다가 마커 줄 뒤에 **플레이스홀더 문면이 있다** — 그래서 두 축이 **영원히 거짓**이었다
/// (관문을 한 번 본 codex 좌석은 `carry-unproven` 영구 보류 = 디렉티브 미주입 · alt-screen 이면 큐 배달도
/// 영구 `BLOCKED_ALT_SCREEN`). 리뷰어 2인이 각각 같은 자리를 짚었다.
///
/// 【장치】 플레이스홀더는 **비어 있고 포커스된 composer 에만** 그려지는 문면이다(입력이 한 글자라도
/// 들어오면 사라진다 — agents.json codex 어댑터 주석의 실측 근거). 그래서 마커 줄의 나머지가 그
/// 플레이스홀더와 **평탄화 공간에서 완전히 같으면** ⓐ그 줄은 '빈 입력줄' 이고 ⓑ그 자체가 레이아웃
/// 양성 증거다. 잘려 그려진 플레이스홀더(부분 일치)는 **인정하지 않는다**(fail-closed — 부분 일치를 받으면
/// 짧은 접두가 선택지 라벨과 겹칠 수 있다).
/// 꼬리의 모달 형상 배제(`❯`·어댑터 마커·번호 항목 행)는 플레이스홀더가 있어도 그대로 적용한다.
///
/// ★(0.14.31 · 성찰 R9 · minor) **검체 전용**이다 — 프로덕션 소비처 0. 형제 함수(인자 없는 관대판)를
///   지운 것과 같은 이유로 `pub` 을 거둔다: 이 이름을 부르는 새 소비처가 "강한 증거 단독" 이 아니라
///   "약한 증거까지 포함" 으로 오해할 수 있고, 프로덕션은 [`composer_layout_static_ok`] 하나를 쓴다.
#[cfg(test)]
fn composer_layout_positive(screen: &str, marker: &str, placeholder: Option<&str>) -> bool {
    matches!(scan_composer(screen, marker, placeholder), Some(sc) if sc.strong)
}

/// ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B2·D3) **약한 증거는 출력 정적과 AND 다.**
///
/// 【무엇이 남았나】 순수 화면 함수로는 끝내 가를 수 없는 두 프레임이 있다: 정상 유휴 composer
/// (`? for shortcuts⏎ …43% context left⏎❯ `)와, **같은 화면에서 선택지 라벨만 아직 안 그려진**
/// 관문. 문자열이 같으므로 어떤 구조 규칙도 이 둘을 가르지 못한다(codex R7 D2 반례 · 노트 잔여표).
/// 플레이스홀더도 같은 계급이다 — "빈 composer 에만 그려진다" 와 "지금 캡처된 그 셀이 현재 포커스를
/// 증명한다" 는 다른 명제이고, 잔여 셀·부분 재도색에서 후자는 성립하지 않는다(codex R7 D3 반례).
///
/// 【그래서 화면 밖의 축을 AND 한다】 재도색 중 프레임은 **정적일 수 없다** — 라벨이 사라진 창은
/// 청크 하나의 반영 시간이고, 그 사이 출력이 흐른다. 그래서 약한 증거(마커 위 상태줄 · 플레이스홀더)는
/// `idle_quiet`([`BOOT_VALVE_QUIET_SECS`] 이상 출력 없음)과 함께일 때만 참으로 센다. 강한 증거
/// (마커 **아래**의 입력 상자 괘선·상태줄)는 종전대로 단독이다 — 그 레이아웃은 위젯이 다 그려졌다는
/// 사실 자체다. 미관측(`None`)은 참으로 접지 않는다('부재 ≠ 부정').
pub fn composer_layout_static_ok(
    screen: &str,
    marker: &str,
    placeholder: Option<&str>,
    idle_quiet: Option<bool>,
) -> bool {
    match scan_composer(screen, marker, placeholder) {
        Some(sc) if sc.strong => true,
        Some(sc) if sc.weak => idle_quiet == Some(true),
        _ => false,
    }
}

/// 마커 줄 **바로 위**에 있는 상태줄이 이 composer 의 것인가 — 꼬리가 빈 분기의 양성 증거.
///
/// ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B2) R6 은 "마커 위 **어디든** 상태줄 어휘"였다. 그러면
/// 스크롤백에 남은 **역사적** 상태줄 한 줄이 이월 가드를 통째로 무력화한다 — codex 반례
/// `? for shortcuts⏎────────────────⏎❯ `(라벨이 아직 안 그려진 선택기)가 정확히 그 문면이다.
/// 지금은 **구조적 결속**을 요구한다: 마커 줄 바로 위의 **연속 비공백 블록** 안이어야 하고(빈 줄에서
/// 끊긴다 = 그 위는 다른 위젯·스크롤백), 그 사이에 **괘선이 없어야 하며**(괘선은 입력 상자의 테두리이고,
/// 상자 레이아웃의 상태줄은 상자 **아래**에 온다 — 위쪽 괘선 뒤의 상태줄은 이 composer 의 것이 아니다),
/// 마커로부터 [`PROMPT_STATUS_ABOVE_MAX_ROWS`] 행 안이어야 한다.
/// 실측 2.1.241 레이아웃(`? for shortcuts` / `…43% context left` / `❯ `)은 2행 위라 그대로 통과한다.
/// ★(0.14.31 · triage 2026-09-08 · codex blocking) **이 줄이 상태줄 자체인가.**
///
/// 【무엇이 틀렸었나】 판정은 `norm.contains(t)` 하나였다. 그런데 토큰
/// (`for shortcuts`·`bypass permissions`·`shift+tab`)은 전부 **이 제품을 쓰는 사람이 실제로
/// 타이핑하는 말**이다. 그래서 멀티라인 초안의 이어짐 줄에 그 말이 들어 있으면 그 줄이 "편집
/// 영역의 끝(상태줄)" 으로 인정돼 초안 전체가 '빈 대기 composer' 로 읽혔고, `governance` 의
/// stale `pending_input_bytes` 리셋이 그 초안 계수를 지운 뒤 다음 틱이 큐 본문을 사람 문장과
/// **한 줄로 합쳐 제출**했다(R2 가 닫으려던 fail-open 의 잔여 구멍 · §3-3 위반).
///
/// 【1차 수리가 왜 부족했나 — 수렴 R2 · reviewer-claude/codex major F1】 종전 판정의 두 축이
/// 약했다. ⓒ '장식 ≥1' 은 [`STATUS_ROW_DECOR`] 에 순수 ASCII `?` 가 들어 있어 **물음표 하나면
/// 충족**되고, ⓓ 는 `head.starts_with(token)` 이라 토큰으로 **시작만** 하면 뒤에 사람 문장이
/// 얼마든지 붙어도 통과했다. ⓑ(비-ASCII 0)는 한글만 거르므로 **영문 초안에는 방어가 없었다**:
/// `shift+tab does what?` · `bypass permissions - is it safe?` · `? for shortcuts is missing on
/// my screen` 이 전부 상태줄로 인정됐다(재현 검체
/// [`triage_wp5_english_draft_with_status_word_is_not_a_status_row`]).
///
/// 【지금 — 실측 상태줄의 **문법**을 읽는다】 상태 바는 자유 문장이 아니라 **조각(chip)의 나열**
/// 이다. 조각은 가운뎃점(`·`)이나 **열 패딩**([`STATUS_ROW_PAD_MIN`] 칸 이상의 연속 공백)으로
/// 갈린다. 실측 4종이 모두 같은 모양이다:
///   `  ⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents`
///   `  ⏵⏵ bypass permissions on · 2 shells, 1 monitor · ← for agents`
///   `? for shortcuts<열 패딩>Gemini 3.8 Flash · hig`
///   `  ? for shortcuts`
/// 세 사실이 공통이다 — ⓘ **첫** 조각이 토큰 조각이고, ⓙ 그 조각은 **장식 글리프로 시작**하며
/// (`⏵⏵` · `?`), ⓚ 토큰 뒤에는 [`STATUS_ROW_TAIL_WORDS`] 와 괄호 묶음밖에 오지 않는다.
/// 사람 문장은 이 셋 중 어느 하나도 지키지 못한다(토큰 뒤에 동사가 온다 · 장식으로 시작하지
/// 않는다).
///
/// 【규칙 — 전부 AND】
///   ⓐ 토큰을 포함한다(종전 조건 · 값싼 선별로 남는다)
///   ⓑ 라틴·숫자·[`STATUS_ROW_DECOR`] 밖의 문자가 **없다** — 한글·CJK 가 한 자라도 있으면 사람의
///      문장이다(실측 상태줄에는 그런 문자가 없다)
///   ⓒ **첫 조각**이 장식 글리프로 **시작**한다(어딘가에 하나 있는 것으로는 부족하다 — 위치가
///      재료다. `shift+tab does what?` 의 `?` 는 꼬리라 자격이 없다)
///   ⓓ 그 조각이 토큰으로 시작하고, 토큰 **뒤**는 [`status_row_tail_ok`] 문법뿐이다
///   ⓔ **나머지 조각 전부**가 [`status_row_chip_tail_ok`] 문법이다 — 미분류 조각이 하나라도
///      남으면 거짓이다
/// 방향은 조이는 쪽 하나다: 실측 4종은 그대로 통과하고(가용성 대조군 검체), 통과하지 못하면
/// 귀결은 **보류**다(리셋 안 함 = 0.14.30 의 종전 거동).
///
/// ★(0.14.31 · 성찰 R1 · codex blocking ≡ claude R1-F1) **ⓔ 가 왜 필요한가 — 첫 조각만 보면
/// 구분자 뒤는 무검사다.** 종전 판정은 `chips.first()` 하나였다. 그러면 사람이 실측 상태줄을
/// 그대로 복사해 뒤에 질문을 이어 붙인 초안(`? for shortcuts · why is it missing` · 4칸 패딩
/// 변형 · `⏵⏵ bypass permissions on · …`)이 전부 상태줄로 인정된다 — ⓐ~ⓓ 는 **첫 조각에서**
/// 이미 만족되기 때문이다. 그 귀결은 R1 이 닫으려던 바로 그 사슬이다:
/// `screen_empty=true` → quiet 초 지속 → `governance::maybe_reset_stale_pending_input` 이
/// `pending_input_bytes` 를 0 으로 지움 → 다음 틱이 큐 본문을 사람 초안과 **한 줄로 합쳐 제출**.
fn is_status_row(l: &str) -> bool {
    let norm = first_run_gates::normalize(l).to_lowercase();
    let t = norm.trim();
    if t.is_empty() || !PROMPT_TRAILER_TOKENS.iter().any(|k| t.contains(k)) {
        return false; // ⓐ
    }
    if t.chars().any(|c| !(c.is_ascii() || STATUS_ROW_DECOR.contains(&c))) {
        return false; // ⓑ 사람 문장의 문자(한글·CJK 등)
    }
    // ⓒⓓⓔ 조각 문법 — **원문**에서 가른다(정규화 공간은 공백 런을 한 칸으로 접어 열 패딩을 지운다).
    let chips = status_row_chips(l);
    let Some((head, tail)) = chips.split_first() else {
        return false;
    };
    status_row_chip_ok(head) && tail.iter().all(|c| status_row_chip_tail_ok(c))
}

/// 상태줄을 조각으로 가른다 — 가운뎃점(`·`)과 열 패딩([`STATUS_ROW_PAD_MIN`] 칸 이상 연속 공백).
/// 각 조각은 정규화·소문자화해 돌려준다(빈 조각은 버린다 — 줄 앞 들여쓰기가 그것이다).
fn status_row_chips(l: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut it = l.chars().peekable();
    while let Some(c) = it.next() {
        if c == '·' {
            out.push(std::mem::take(&mut cur));
        } else if c.is_whitespace() {
            let mut run = 1usize;
            while it.peek().is_some_and(|x| x.is_whitespace()) {
                it.next();
                run += 1;
            }
            if run >= STATUS_ROW_PAD_MIN {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(' ');
            }
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|s| first_run_gates::normalize(&s).to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 한 조각이 **상태 조각**인가 — `<장식 1개 이상> <토큰> <허용 꼬리>`.
fn status_row_chip_ok(chip: &str) -> bool {
    let rest = chip.trim_start();
    let head = rest.trim_start_matches(|c: char| c.is_whitespace() || STATUS_ROW_DECOR.contains(&c));
    if head.len() == rest.len() {
        return false; // ⓒ 장식으로 시작하지 않는다 = 사람 문장
    }
    PROMPT_TRAILER_TOKENS
        .iter()
        .find(|k| head.starts_with(**k))
        .is_some_and(|k| status_row_tail_ok(head[k.len()..].trim()))
}

/// ★(0.14.31 · 성찰 R1 · blocking) 상태 바 조각의 **낱말 하나**가 위젯의 말인가, 사람의 말인가.
///
/// 【실측 낱말 전량】 장식(`←` `⏵⏵` `…`) · 수치(`3.8` `43%` `5h` `20%` `2`) · 하이픈 식별자
/// (`gpt-6-astra`) · 라벨(`for` `agents` `shells` `monitor` `gemini` `flash` `hig` `opus` `ctx`
/// `context` `left` `medium`) · 이어쓰기 부호를 낀 낱말(`shift+tab`).
///
/// 【규칙 — 모양의 allowlist】 앞뒤의 장식·문장부호([`STATUS_ROW_WORD_TRIM`])를 벗긴 뒤:
///   ⓐ 남은 것이 없다 → 장식만인 낱말(참)
///   ⓑ 숫자를 담았다 → 문자는 영숫자와 `. - + / %` 뿐이고, **숫자로 시작**하거나 하이픈으로 갈린
///      조각 중 하나가 **전부 숫자**여야 한다(`gpt-6-astra` 참 · `missing2`·`why-is-it-missing2`
///      거짓 — 금지 낱말에 숫자만 붙이는 우회를 이 항이 닫는다)
///   ⓒ 숫자가 없다 → 문자는 알파벳과 `- + /` 뿐이고, 이어쓰기 부호로 갈린 조각 어느 것도
///      [`STATUS_ROW_SENTENCE_WORDS`] 에 없어야 한다
///
/// 【받아들인 잔여 — codex(gpt-6-astra) 설계 검토 2026-09-10】 이 문법은 **모양**만 보므로
/// 순수 명사구·오류 코드는 통과한다(`404` · `HTTP 500` · `keyboard shortcuts broken`).
/// 닫지 못하는 이유는 어휘를 닫힌 목록으로 만들면 모델명·사용자 statusLine(고정 문법이 없다)이
/// 통째로 거부되어 좌석이 리셋 자격을 영영 잃기 때문이다. 잔여의 **크기**는 첫 조각 문법이
/// 정한다 — 이 잔여가 발화하려면 사람이 초안 첫머리에 상태 바 접두(`? for shortcuts` ·
/// `⏵⏵ bypass permissions on`)를 **글자 그대로** 쳐 두어야 한다. 종전(구분자 뒤 무검사)에 견주면
/// 남은 표면은 그 접두를 친 줄로 한정된다.
fn status_row_word_ok(word: &str) -> bool {
    let w = word
        .trim_matches(|c: char| STATUS_ROW_DECOR.contains(&c) || STATUS_ROW_WORD_TRIM.contains(&c));
    if w.is_empty() {
        return true; // ⓐ 장식만인 낱말
    }
    if w.chars().any(|c| c.is_ascii_digit()) {
        // ⓑ 수치·식별자
        if !w
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '/' | '%'))
        {
            return false;
        }
        if w.starts_with(|c: char| c.is_ascii_digit()) {
            return true;
        }
        return w.split('-').any(|seg| {
            !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit())
        }) && w.split('-').all(|seg| {
            !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric())
        });
    }
    // ⓒ 라벨 낱말
    w.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '+' | '/'))
        && w.split(|c: char| matches!(c, '-' | '+' | '/'))
            .all(|seg| !STATUS_ROW_SENTENCE_WORDS.contains(&seg))
}

/// ★(0.14.31 · 성찰 R1 · blocking) **둘째 조각 이후**의 조각 문법 — 토큰을 담지 않는 조각이
/// 상태 바의 조각인가, 사람이 이어 붙인 말인가.
///
/// 【예시 꼬리 조각 전량(합성 수치)】 `← for agents`(2.1.263) · `Gemini 3.8 Flash` · `hig`(사용자 statusLine) ·
/// `2 shells, 1 monitor`(2.1.263) · `gpt-6-astra medium` · `~50% context left`(codex-cli 0.153.4) ·
/// `/rc`·`CTX 12%`·`5h 34%`(합성 사용자 statusLine · `LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT`).
///
/// 【규칙 — 전부 AND】 ⓐ 물음표·느낌표가 없다 ⓑ 낱말 수 ≤ [`STATUS_ROW_TAIL_CHIP_MAX_WORDS`]
/// ⓒ 낱말 전부가 [`status_row_word_ok`] 다.
///
/// 【실패 방향】 어느 하나라도 거짓이면 그 줄은 상태줄이 아니고, 귀결은 **보류**(편집 영역을
/// 비었다고 선언하지 않음 = 0.14.30 거동)다.
fn status_row_chip_tail_ok(chip: &str) -> bool {
    if chip.contains('?') || chip.contains('!') {
        return false; // ⓐ
    }
    let mut words = 0usize;
    for w in chip.split_whitespace() {
        words += 1;
        if words > STATUS_ROW_TAIL_CHIP_MAX_WORDS || !status_row_word_ok(w) {
            return false; // ⓑⓒ
        }
    }
    words > 0
}

/// 토큰 뒤에 허용하는 꼬리 문법 — [`STATUS_ROW_TAIL_WORDS`] 낱말과 **괄호 묶음** 하나뿐이다.
/// 실측 꼬리는 `on` 과 `on (shift+tab to cycle)` 둘이고, 괄호 안은 낱말·`+`·`-`·`/` 만 받는다
/// (문장부호가 들어오면 그것은 사람의 말이다).
///
/// ★(0.14.31 · 성찰 R1 · codex 설계 검토 2026-09-10) 괄호 갈래에 **두 구멍**이 있었다:
/// ⓐ 안쪽을 문자 집합으로만 검사해 `? for shortcuts (why is it missing)` · `(please help)` 가
///   통과했고(꼬리 조각 문법은 이 경로에 도달하지 않는다), ⓑ doc 이 "괄호 묶음 **하나**" 라고
///   적었는데 루프가 반복을 허용해 `(why is it missing) (please help)` 도 통과했다. 이제 안쪽은
///   [`status_row_word_ok`] 낱말 문법 + 낱말 수 상한을 지고, 묶음은 **한 번**만 온다.
///   실측 `(shift+tab to cycle)` 은 그대로 통과한다(조여지는 방향 하나).
fn status_row_tail_ok(tail: &str) -> bool {
    let mut rest = tail.trim();
    let mut paren_seen = false;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('(') {
            if paren_seen {
                return false; // ⓑ 묶음은 하나뿐이다
            }
            paren_seen = true;
            let Some(end) = after.find(')') else { return false };
            let inner = &after[..end];
            if inner.is_empty() || !status_row_chip_tail_ok(inner) {
                return false; // ⓐ 안쪽도 조각 문법을 진다
            }
            rest = after[end + 1..].trim_start();
        } else {
            let cut = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let (w, r) = rest.split_at(cut);
            if !STATUS_ROW_TAIL_WORDS.contains(&w) {
                return false;
            }
            rest = r.trim_start();
        }
    }
    true
}

fn status_row_bound_to_composer(lines: &[&str], li: usize) -> bool {
    let mut looked = 0usize;
    for k in (0..li).rev() {
        let l = lines[k];
        if l.trim().is_empty() {
            return false; // 연속 블록의 끝 — 그 위는 이 composer 의 위젯이 아니다
        }
        if is_rule_line(l) {
            return false; // 입력 상자 테두리 — 상태줄은 상자 아래에 온다
        }
        // 같은 술어를 쓴다(판정 분리 금지 · triage 2026-09-08).
        if is_status_row(l) {
            return true;
        }
        looked += 1;
        if looked >= PROMPT_STATUS_ABOVE_MAX_ROWS {
            return false;
        }
    }
    false
}

/// 한 화면의 composer 레이아웃 관측(판정은 소비처가 한다). `None` = 선두 후보 행 부재 · 마커 줄에 문면 ·
/// 꼬리에 모달 형상(= 이 화면은 대기 프롬프트가 아니다).
struct ComposerScan {
    /// 마커 줄 아래에 비공백 줄이 하나도 없다(vt100 후행 개행 절단 포함).
    trailer_empty: bool,
    /// **강한 증거** — 마커 아래의 입력 상자 괘선·상태줄(위젯이 다 그려졌다는 사실 자체).
    strong: bool,
    /// **약한 증거** — 마커 위 상태줄(2.1.241) · 어댑터 플레이스홀더. 정적(idle_quiet)과 AND 여야 한다.
    weak: bool,
    /// ★(0.15.2 · S1-QUEUEBLOCK FIX 1 · reviewer-codex QB-M1) The picked row is a glyph row INSIDE a draft (only the
    /// trailer-empty branch sets it, see [`marker_row_inside_draft`]); only [`composer_edit_region_empty`] reads it.
    in_draft: bool,
}

/// ★(0.14.39 · 성찰2 blocking ①) 공백을 걷은 뒤 마커로 **시작하는 마지막 행**을 관측한다.
/// 종전 `contains` 는 출력의 `cat a > b`·푸터의 `‹ prev » next` 를 composer 행으로 골랐다.
/// 마커 위치도 그 행의 선두 하나다 — 초안 안에서 다시 친 마커 뒤만 보면 앞 문면을 놓친다.
/// 꼬리·강약 증거의 구조는 그대로 둔다 — 선두 후보 행만으로 강한 증거를 세우지 않는다.
fn scan_composer(screen: &str, marker: &str, placeholder: Option<&str>) -> Option<ComposerScan> {
    let lines: Vec<&str> = screen.lines().collect();
    let li = lines
        .iter()
        .rposition(|l| crate::agent_markers::leading_marker_index(marker, l).is_some())?;
    let line = lines[li];
    let mi = crate::agent_markers::leading_marker_index(marker, line)?;
    let rest = &line[mi + marker.len()..];
    // ★(리뷰 R2(R7회차)) 어댑터 플레이스홀더는 '빈 입력줄' 이고 **약한** 레이아웃 증거다.
    let placeholder_ok = placeholder
        .map(|ph| {
            let a = first_run_gates::flatten(rest);
            let b = first_run_gates::flatten(ph);
            !b.is_empty() && a == b
        })
        .unwrap_or(false);
    if !placeholder_ok && !rest.trim().is_empty() {
        return None; // 같은 줄에 문면 — 선택 커서 행이거나 사람이 치던 초안이다(둘 다 닫지 않는다).
    }
    let trailer: Vec<&str> = lines[li + 1..]
        .iter()
        .copied()
        .filter(|l| !l.trim().is_empty())
        .collect();
    if trailer.is_empty() {
        // ★(0.14.31 · 리뷰 R1(R6회차) · codex "영구 보류 반례") 엄격판이 **마커 아래**만 보면
        //   2.1.241 레이아웃(`? for shortcuts` 가 프롬프트 **위** · 실측 검체 `LIVE_TUI_AT_PROMPT`)의
        //   정상 composer 가 영구히 거짓이 된다 — 그 좌석은 관문을 한 번 본 뒤 **채택 자체가 불가능**
        //   해지고(부트 이월·재부트 채택 둘 다), 그것이 곧 치명위험 ③(디렉티브 미주입)이다.
        //   그래서 꼬리가 비었을 때는 **마커 위**의 상태줄 어휘를 증거로 받는다.
        // ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B2) 단 그 증거는 **약한 증거**다: 결속을
        //   구조로 좁혀도([`status_row_bound_to_composer`]) '정상 유휴 composer' 와 '같은 화면에서
        //   라벨만 아직 안 그려진 선택기' 는 **문자열이 같다**. 그래서 소비처가 출력 정적과 AND 한다
        //   ([`composer_layout_static_ok`]) — 재도색 중 프레임은 정적일 수 없다는 것이 화면 밖의
        //   유일한 판별 사실이다. 플레이스홀더도 같은 등급이다(잔여 셀이 포커스를 증명하지 않는다).
        return Some(ComposerScan {
            trailer_empty: true,
            strong: false,
            weak: placeholder_ok || status_row_bound_to_composer(&lines, li),
            in_draft: marker_row_inside_draft(&lines, li, marker),
        });
    }
    // ★(0.14.31 · 리뷰 R1(R6회차) · claude 적대) 선택 커서 배제는 리터럴 `❯` 하나로 고정돼 있었다 —
    //   `prompt_marker` 가 `›`(codex)·`>`(gemini)인 어댑터에서는 꼬리의 선택기 행이 걸러지지 않았다.
    //   **어댑터 마커도 함께** 본다.
    // ★(0.14.39 · 성찰2 blocking ①) 어댑터 마커 재출현은 **선두 후보 행**으로 좁힌다 — 푸터의
    //   비선두 글리프는 선택 커서가 아니다. 리터럴 `❯` 의 contains 는 그대로 둔다: claude 는
    //   marker=="❯" 이므로 이 배제식이 종전과 동등하고, 행 선택에서 건너뛴 아래쪽 비선두 `❯` 도
    //   여기서 계속 None 으로 닫힌다. 위쪽 재출현 배제도 같은 대칭을 지킨다.
    if trailer.iter().any(|l| {
        l.contains('❯')
            || crate::agent_markers::leading_marker_index(marker, l).is_some()
            || is_numbered_item_row(l)
    }) {
        return None;
    }
    // ★(0.14.31 · 리뷰 R2 · codex blocking) **첫 비공백 줄**이 경계여야 강한 증거다. 종전에는
    //   꼬리 **어느 줄이든** 상태줄 어휘가 있으면 강한 증거였다 — 그러면 멀티라인 초안
    //   (`❯ `⏎`  둘째 행 초안`⏎괘선⏎`⏵⏵ bypass permissions on`)이 "빈 대기 composer" 로 읽힌다
    //   (커서를 Home 으로 옮긴 상태의 실측 형상 · codex 반례). 마커 줄 바로 아래가 입력 상자
    //   테두리이거나 상태줄이라는 것은 **편집 영역이 비었다**는 구조적 사실이고, 그 밖의 문면은
    //   초안 이어짐일 수 있으므로 증거로 접지 않는다(조여지는 방향 · 실측 2.1.263 은 괘선이라 불변).
    // ★(0.14.31 · 성찰 R2 · blocking) 그 '한 줄의 모양' 으로는 **두 변이가 남았다** —
    //   [`marker_row_is_composer_row`] · [`trailer_is_closed_box`] doc 참조. 이제 강한 증거는
    //   ⓐ 고른 마커 줄이 초안 안의 전사가 아니고 ⓑ 마커 줄 **아래 전량**이 입력 상자를 닫은
    //   뒤의 위젯(괘선·상태줄)일 때만 선다.
    // ★INTEG-LABELLED-BORDER: the closing bottom border's width - the geometry a labelled top border must match.
    let box_width = trailer.first().filter(|l| is_rule_line(l)).map(|l| l.trim_end().chars().count());
    Some(ComposerScan {
        trailer_empty: false,
        strong: marker_row_is_composer_row(&lines, li, marker, box_width) && trailer_is_closed_box(&trailer),
        weak: placeholder_ok,
        in_draft: false, // rows follow: `marker_row_is_composer_row` already guards `strong`
    })
}

/// ★(0.15.2 · S1-QUEUEBLOCK FIX 1 · reviewer-codex r1 QB-M1) **Is the picked row a glyph row inside a draft?** - asked only
/// in [`scan_composer`]'s trailer-empty branch, before it may answer "the edit region is empty".
///
/// 【What was wrong (v0.15.1 and 19697fb3)】 `rposition` picks the LAST marker-led row. When a person's multi-line draft
/// ends in a typed or pasted prompt glyph (`❯ first line` / `  ❯`, pasted terminal output does exactly this) and nothing is
/// drawn below it (the borderless layout of [`first_run_gates::fixtures::LIVE_TUI_AT_PROMPT`], or a box whose bottom is not
/// drawn yet), the trailer-empty branch returned at once - [`marker_row_is_composer_row`] runs only when rows follow - so
/// [`composer_edit_region_empty`] said "empty" over a visible draft and the queue could type over it.
///
/// 【Device】 Only an INDENTED picked row is walked. Every composer row measured is drawn at col 0 (claude 2.1.330 in a pty at
/// 80 and 30 columns, dept-5 evidence `S1-QUEUEBLOCK/indent-rig2`, `wrap-rig-30`; the 2.1.241 and 2.1.261 fixtures; the codex
/// fixtures), and every draft row after the first - typed newline, pasted newline, soft wrap - at col 2. So a col-0 picked
/// row is the composer row and is not walked at all: no transcript echo can be reached from it (reviewer-codex's warning).
/// From an indented row the walk goes up over blank and indented rows only: a marker-led row (or a `❯`) met there or as the
/// first col-0 row above means the picked row is inside that draft (true); any other first col-0 row (a status row, a box
/// rule, transcript text) ends the walk with false - the reading stays as before.
///
/// 【Failure direction】 true makes the edit region "not empty" = Draft = hold (the 0.14.30 behaviour), never a wrong
/// "empty". A composer row drawn indented with a marker-led transcript row as the first col-0 row above its block would
/// hold; no measured layout draws one.
fn marker_row_inside_draft(lines: &[&str], li: usize, marker: &str) -> bool {
    if !lines[li].starts_with(char::is_whitespace) {
        return false;
    }
    for k in (0..li).rev() {
        let l = lines[k];
        if l.trim().is_empty() {
            continue; // a blank row inside a draft is part of it (paragraph break), see `marker_row_is_composer_row`
        }
        if crate::agent_markers::leading_marker_index(marker, l).is_some() || l.contains('❯') {
            return true;
        }
        if !l.starts_with(char::is_whitespace) {
            return false;
        }
    }
    false
}

/// ★(0.14.31 · 성찰 R2 · blocking) **변이 A 차단** — [`scan_composer`] 가 `rposition` 으로 고른
/// 마지막 선두 후보 행이 진짜 composer 행인가, 아니면 **초안 안에 붙여넣은 셸 전사**의
/// 프롬프트 줄인가.
///
/// 【무엇이 틀렸었나】 마커 줄 해소가 "마커를 담은 **마지막** 줄" 하나였다. 사람이 셸 전사를
/// 붙여넣으면(끝 줄이 빈 프롬프트 `  ❯ `) 그 줄이 선택되고, 그 아래는 진짜 입력 상자 괘선·상태줄
/// 이라 강한 증거가 선다 = 초안이 통째로 있는데 '편집 영역이 비었다'. 그 뒤는 R2 의 사슬 그대로다
/// (`pending_input_bytes` 소거 → 큐 본문이 사람 초안과 한 줄로 합쳐 제출).
///
/// 【장치】 고른 줄에서 **위로** 올라가며 훑는다. 괘선(입력 상자 테두리)에서 멎고, 그 전에
/// **선두 후보 행**이 또 있으면 고른 줄은 이 composer 의 행이 아니다(진짜 composer 행이 위에
/// 있고, 고른 것은 그 안의 초안이다). ★(0.14.39 · 성찰2 blocking ①) 비선두 어댑터 마커는
/// `cat a > b` 같은 출력일 수 있어 재출현으로 세지 않는다. 리터럴 `❯` 는 위치와 무관하게
/// 계속 배제한다 — claude 의 배제식은 종전과 동등하며, 꼬리 배제와 같은 대칭을 지킨다.
///
/// ★(0.14.31 · 성찰 확인 · blocking) **빈 줄은 블록의 끝이 아니다.** 종전에는 빈 줄에서도 멎고
/// 참을 돌려줬다 — 그러면 **문단이 둘 이상인 붙여넣기 초안**이 이 방어를 통째로 무력화한다:
/// 사람이 전사(轉寫)를 붙여넣어 `❯ 초안 첫 문단` / `초안 둘째 줄` / **빈 줄**(문단 구분) /
/// `❯`(전사 안의 프롬프트 줄) / 괘선 / 상태줄 이 되면, `rposition` 은 마지막 `❯` 를 고르고
/// 위로 한 칸 올라가 **빈 줄에서 곧장 참**을 돌려준다. 진짜 composer 행(첫 문단이 붙어 있는 줄)은
/// 보지도 않는다. 그 뒤는 R2 의 사슬 그대로다 — `composer_edit_region_empty` 가 참 →
/// `governance::maybe_reset_stale_pending_input` 이 `pending_input_bytes` 를 0 으로 지움 →
/// 다음 배달이 사람 초안과 **한 줄로 합쳐 제출**(R2 가 닫으려던 바로 그 교차오염).
/// 편집 중인 입력 상자 **안**의 빈 줄은 편집 영역의 일부이지 경계가 아니다.
///
/// 【실패 방향】 오탐(스크롤백의 셸 프롬프트가 괘선 없이 마커 줄 위 어딘가에 있는 pane)의 귀결은
/// **강한 증거 불인정 = 보류**(리셋 안 함 · 배달 자격 없음)이고, 그것은 0.14.30 거동이다. 실측
/// 레이아웃은 조여지지 않는다 — 2.1.263 은 마커 **바로 위**가 상자 테두리라 첫 걸음에서 멎고
/// (`LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT`), 2.1.241 은 꼬리가 비어 이 축을 지나지 않는다
/// (`LIVE_TUI_AT_PROMPT`). 두 검체가 이 함수의 가용성 대조군이다.
///
/// ★(0.15.2 · S1-QUEUEBLOCK · dept-5) **A labelled top border stops the walk too - only directly above the picked row.**
/// With a label in the box's top border (`is_rule_line` false) the walk went on past it into the transcript, met the echo
/// of the previous prompt and returned false: an EMPTY composer read as a draft and held the seat's queue (dept-5 head,
/// 2026-11-22, 7 h 38 min). [`is_labelled_top_border`] counts only for the row directly above the picked marker row.
/// Why a draft cannot meet it there (MEASURED, claude 2.1.330 in a pty at 80 and 30 columns, dept-5 evidence
/// `S1-QUEUEBLOCK/indent-rig2`, `wrap-rig-30`): every draft row but the first - typed newline, pasted newline, soft wrap -
/// starts at col 2, and the first is the marker row itself. When the picked row is a pasted `  ❯` inside a draft, the row
/// above it is a col-2 draft row or the `❯` first row, never a col-0 border; when it is the real composer row, the rest of
/// the box below it is still judged by [`trailer_is_closed_box`] exactly as under a plain border.
///
/// ★(0.15.2 · S1-QUEUEBLOCK item 4 · dept-5) **A plain rule ends the walk only at col 0.** An INDENTED rule line is a draft
/// row, not the box border: a pasted `────` line directly above a pasted `  ❯` line, or a long border-like line soft-wrapped
/// in a narrow pane (its wrapped head is a pure box run at col 2 - MEASURED, `wrap-rig-30/04`), stopped the walk here and the
/// whole draft read EMPTY (pre-existing at v0.15.1; found by the item 4 guards). The condition only REMOVES stops, so it can
/// turn "composer row" into "not" and never the reverse. Every claude box border measured is at col 0.
fn marker_row_is_composer_row(lines: &[&str], li: usize, marker: &str, box_width: Option<usize>) -> bool {
    for k in (0..li).rev() {
        let l = lines[k];
        let at_col0 = !l.starts_with(char::is_whitespace);
        if at_col0 && is_rule_line(l) {
            return true; // 입력 상자 테두리 — 그 위는 이 상자 밖이다
        }
        // ★INTEG-LABELLED-BORDER: the top border carrying a label stops the walk only DIRECTLY above the composer row and
        //   only when it spans the box as wide as the closing bottom border ([`is_labelled_top_border`]).
        if k + 1 == li && box_width.is_some_and(|w| is_labelled_top_border(l, marker, w)) {
            return true;
        }
        if crate::agent_markers::leading_marker_index(marker, l).is_some() || l.contains('❯') {
            return false; // 같은 상자 안에 마커 줄이 또 있다 = 고른 줄은 초안 안이다
        }
    }
    true
}

/// ★(0.14.31 · 성찰 R2 · blocking) **변이 B 차단** — 마커 줄 아래가 '입력 상자를 **닫은** 뒤의
/// 위젯' 인가. 인자는 마커 줄 아래의 **비공백** 줄 전량이다.
///
/// 【무엇이 틀렸었나】 강한 증거를 `trailer[0]` **한 줄의 모양**으로 셌다. 초안 첫 행이 괘선 모양
/// (붙여넣은 표·박스의 테두리)이면 그 한 줄만으로 강한 증거가 서고, 그 아래에 초안이 얼마든지
/// 이어져도 보지 않았다 — R1 의 상태줄 문법 수정은 이 변이에 한 글자도 닿지 않는다(이 줄들은
/// 상태줄 어휘를 쓰지 않는다).
///
/// 【장치 — 괘선의 **개수**가 구조다】 입력 상자의 아래 테두리는 화면에 **한 번** 온다. 그 아래는
/// 사용자 statusLine·상태 바이고, 거기에 또 괘선이 오지 않는다.
///   ⓐ 첫 줄이 괘선이다 → 꼬리 전체에 괘선이 **정확히 하나**여야 한다(그 하나가 아래 테두리다).
///      둘이면 첫 괘선은 초안 안의 줄이고 진짜 테두리는 아래에 있다(= 그 사이가 편집 영역이다).
///   ⓑ 첫 줄이 상태줄이다 → 꼬리에 괘선이 **하나도 없어야** 한다(상자 없는 2.1.241 계열 레이아웃).
///      상태줄 아래에 괘선이 있으면 그 상태줄은 아직 상자 **안**이다(= 초안이 상태줄 모양이다).
///   ⓒ 그 밖은 거짓이다.
/// 2.1.263 형태(`괘선` + 사용자 statusLine `Opus 5 · CTX 12% … /rc` + `⏵⏵ bypass permissions …`)은
/// ⓐ로 통과한다 — **꼬리 줄 전량을 위젯 문법으로 검사하지 않는 이유가 그 사용자 statusLine 이다**
/// (statusLine 출력에는 고정 문법이 없다 · codex 설계 검토 2026-09-10 이 실측 반례로 지적).
///
/// 【실패 방향】 괘선이 둘 이상인 정상 레이아웃(장식 괘선을 쓰는 사용자 statusLine)에서는 강한
/// 증거가 서지 않는다 — 귀결은 **보류**(리셋 안 함)이고 약한 증거 경로(마커 위 상태줄·플레이스홀더
/// ∧ 출력 정적)는 그대로 남는다.
fn trailer_is_closed_box(trailer: &[&str]) -> bool {
    let Some(first) = trailer.first() else {
        return false;
    };
    let mut rules = 0usize;
    for l in trailer {
        if is_rule_line(l) {
            rules += 1;
        }
    }
    if is_rule_line(first) {
        rules == 1 // ⓐ
    } else if is_status_row(first) {
        rules == 0 // ⓑ
    } else {
        false // ⓒ
    }
}

/// ★(0.14.31 · 리뷰 R2 · codex blocking) **composer 편집 영역이 비어 있는가** — 커서 한 행이
/// 아니라 화면 구조로 묻는다.
///
/// 【무엇이 틀렸었나】 stale `pending_input_bytes` 리셋은 `PromptObs.line`(커서가 있는 **그 한 행**)
/// 만 보고 "빈 입력줄" 을 판정했다. 그래서 멀티라인 초안의 첫 행(`❯ `)에 커서를 올려 두면
/// (Home·Ctrl-A) 둘째 행의 **실초안**을 못 보고 계수를 0 으로 지웠고, 다음 틱이 큐 본문을 그
/// 초안과 한 줄로 합쳐 제출했다(fail-closed 였던 것이 fail-open 으로 뒤집힘 · §3-3 위반).
///
/// 【규칙】 [`scan_composer`] 를 그대로 쓴다(판정 분리 금지). 참인 경우는 셋뿐이다.
///   ⓐ 마커 줄 아래에 비공백 줄이 없다(`trailer_empty` — vt100 후행 개행 절단 포함)
///   ⓑ 마커 줄 **바로 아래**가 입력 상자 괘선·상태줄이다(`strong` — 편집 영역이 한 줄이라는 구조)
///   ⓒ 마커 줄의 나머지가 어댑터 플레이스홀더와 완전히 같다(`weak` 의 플레이스홀더 갈래 —
///      플레이스홀더는 **비어 있는** composer 에만 그려진다)
/// 마커 줄에 문면이 있거나(초안·선택 커서 행) 마커 아래 첫 비공백 줄이 정체 모를 문면이면 거짓이다.
/// 거짓의 귀결은 **리셋 안 함**(= 종전 0.14.30 의 보류)이고, 참을 잘못 주는 것의 귀결은 **초안 소거**
/// 라 비대칭이 분명하다 — 그래서 미관측·모호는 전부 거짓으로 접는다.
pub fn composer_edit_region_empty(screen: &str, marker: &str, placeholder: Option<&str>) -> bool {
    // S1-QUEUEBLOCK FIX 1: a glyph row inside a draft never makes the edit region empty (`marker_row_inside_draft`)
    matches!(scan_composer(screen, marker, placeholder),
             Some(sc) if !sc.in_draft && (sc.trailer_empty || sc.strong || sc.weak))
}

/// ★(0.15.3 · U1 · owner defect ledger rows 7/10) The fewest non-space placeholder characters a CLIPPED render must show
/// before it counts as the placeholder ("AskCodex" for codex; pane width 12 or more).
pub const PLACEHOLDER_CLIP_MIN_CHARS: usize = 8;

/// ★(0.15.3 · U1 · owner defect ledger rows 7/10) The placeholder as a narrow pane draws it CLIPPED at the right edge, or
/// `None`. The adapter's placeholder is drawn on ONE row and cut, not wrapped (measured: codex-cli 0.172.0 at 22 cols ->
/// `› Ask Codex to do any`, 21 cols; live dept-5 surface:615 at 23 cols -> `› Ask Codex to do anyt`, 22 cols). The caller
/// hands the returned text to [`composer_layout_static_ok`] in place of the declared placeholder; the exact-match rule of
/// [`scan_composer`] is unchanged.
///
/// A clip is the only reading that opens, so every condition is a property of a clip:
///   ⓐ the composer row (the last row starting with the marker, as [`scan_composer`] picks it) ends at the pane's right edge
///      (width `pane_cols - 1` or `pane_cols`; codex keeps the last column free). A wide pane never clips, so a prefix there
///      is someone's text.
///   ⓑ its text is a STRICT prefix of the placeholder (whitespace removed). The whole placeholder is the old exact path;
///      longer or different text is a draft.
///   ⓒ at least [`PLACEHOLDER_CLIP_MIN_CHARS`] characters show. Fewer would let a pane of 11 columns or less read 'Ask' or
///      'AskCode' as the placeholder - a word a person types. With 8, the adapter's name shows ('AskCodex').
///   ⓓ an ASCII placeholder and an ASCII row: the row's characters are then its columns (no width table guessed).
/// `pane_cols == 0` (width unknown) is `None`.
pub fn clipped_placeholder_render(screen: &str, marker: &str, placeholder: Option<&str>, pane_cols: u16) -> Option<String> {
    let ph = placeholder?;
    if pane_cols == 0 || !ph.is_ascii() {
        return None;
    }
    let lines: Vec<&str> = screen.lines().collect();
    let li = lines
        .iter()
        .rposition(|l| crate::agent_markers::leading_marker_index(marker, l).is_some())?;
    let line = lines[li].trim_end();
    let mi = crate::agent_markers::leading_marker_index(marker, line)?;
    let rest = line[mi + marker.len()..].trim();
    let (shown, want) = (first_run_gates::flatten(rest), first_run_gates::flatten(ph));
    let strict_prefix = shown.len() < want.len() && want.starts_with(shown.as_str());
    let width = line.chars().count();
    let cols = usize::from(pane_cols);
    let at_edge = width + 1 >= cols && width <= cols;
    (rest.is_ascii() && shown.len() >= PLACEHOLDER_CLIP_MIN_CHARS && strict_prefix && at_edge).then(|| rest.to_string())
}

/// 판정용 합성 — 롤백(`legacy_v1`)이면 축 자체가 없고, 생애 창이 닫혔으면 거부하지 않는다.
fn modal_on_screen(o: &Observed) -> Option<ModalSignature> {
    if o.legacy_v1 {
        return None;
    }
    let sig = modal_signature_with_marker(o.screen, marker_of(o))?;
    (!modal_window_closed(o, &sig)).then_some(sig)
}

/// '입력이 활성이다' 는 양성 증거의 사다리. **첫 증거에서 멈춘다**.
///
/// ★사다리의 순서가 계약이다: 안전 밸브가 마커 축보다 **먼저** 온다. 종전 폴링 루프에서
///   밸브가 마커 분기 앞에 있었던 이유(마커 판정 실패로 루프가 끝나기 전에 발화해야 한다)를
///   그대로 옮긴 것이고, H-SAFE-2 의 순서 핀이 이 위치를 지킨다.
fn positive_evidence(o: &Observed) -> Option<Evidence> {
    // The OS-derived tail axis prevents Windows-looking prose on Unix from vetoing boot.
    // Current shell evidence must beat every positive route, including stale marker delta.
    if o.site == Site::Boot && o.tail_is_shell_prompt == Some(true)
        && o.screen.lines().rev().find(|l| !l.trim().is_empty())
            .is_some_and(crate::terminal_screen::windows_shell_prompt_shape) {
        return None;
    }
    // 화면 꼬리가 **관측되었고** 셸 프롬프트가 아니다. 미관측(None)은 참으로 접지 않는다.
    // ★이 축은 **정밀도**용이다 — 마커 화면 폴백·시간 폴백처럼 "ready 를 선언하지 않는 쪽"
    //   으로만 쓴다. 밸브는 아래 `bare_shell_ok` 를 쓴다(축의 비용 부호가 반대다 — P3-0).
    let tail_ok = matches!(o.tail_is_shell_prompt, Some(false));
    // ★밸브 전용 축(P3-0): 화면이 **맨 셸이 아님**이 관측됐다. 미관측(None)은 참으로 접지
    //   않는다('부재 ≠ 부정' — 밸브는 근거가 있을 때만 연다).
    let bare_shell_ok = matches!(o.bare_shell, Some(false));
    let marker = marker_of(o);
    match o.site {
        Site::Boot => {
            // ★★안전 밸브 — 근거는 **커널 사실 하나**다. 화면·델타 텍스트를 여기서 읽지 않는다
            //   (읽는 순간 "델타 가정이 깨지면 건강 pane 이 전부 닫힌다"는 영구 오부정 방어가
            //   함께 무너진다). 꼬리 술어는 P1-1 이 세운 AND 항으로, 호출부가 계산해 넘긴 값이다.
            //
            // 【P1-1(치명) 근거 전문 — U-5 × U-9 상호작용 · U-13 에서 이 자리로 이사】
            //   종전 조건은 `agent_alive` **단독**이었다. U-5 가 `cmdline_matches_agent` 의 입력을
            //   `name()` 한 토큰에서 **자손 전체 argv** 로 승격시키자, 그 매처의 의도적 넓이
            //   (governance.rs — "false-negative(오살)가 false-positive 보다 훨씬 위험하므로
            //   매칭을 넓힌다")가 비로소 발현됐다:
            //     · Windows 트리 `powershell → cmd.exe(…\claude-2.cmd) → claude.exe` 에서
            //       claude.exe 가 즉사하고 래퍼만 남은 틱 → 래퍼 argv 의 `claude-2.cmd` 토큰이
            //       basename 일치 → `agent_alive=true` → 밸브 발화 → **54KB 디렉티브가 맨
            //       PowerShell 에 제출된다.**
            //     · 유닉스 등가: 좌석 자손의 `sh -c 'claude …'` 래퍼·`vim ~/dev/claude/x.md` 가
            //       에이전트 사망을 그대로 은폐한다.
            //   즉 U-5 는 `alive` 의 참을 늘리는 동시에 **거짓도 늘렸다**. 수리는
            //   `alive ∧ ¬화면이_맨셸` 이다. 밸브가 닫히는 유일한 경우가 "프로세스는 관측되는데
            //   화면은 맨 셸" 이고, 그건 정확히 주입해서는 안 되는 상태이기 때문이다.
            //
            // 【★P3-0 회귀 수리 — 2026-08-24 · 거짓 논거 교체】
            //   이 자리에 이사해 온 종전 논거는 이랬다:
            //     "델타에 `❯` 가 안 실리는 TUI 는 **정의상 화면을 그리고 있어** 꼬리가 셸
            //      프롬프트가 아니다"
            //   **거짓이다.** 그 판정기(`screen_tail_is_shell_prompt_on`)는 셸 프롬프트 탐지기가
            //   아니라 **마지막 비공백 줄의 끝문자가 `%` `$` `#` `❯` 중 하나인지** 보는 검사이고,
            //   `❯` 는 살아있는 Claude Code TUI 의 **입력 프롬프트 그 자체**다. 그래서 그 AND 는
            //   건강한 pane(꼬리 `❯`)에서 밸브를 **상시 차단**했고, 밸브의 존재 이유(영구 오부정
            //   차단)가 통째로 사문화됐다.
            //   수리는 **밸브 전용 술어를 분리**하는 것이다([`Observed::bare_shell`] —
            //   `꼬리가 프롬프트 ∧ (꼬리에 사망 문면 ∨ ¬화면에 TUI 렌더 증거)`). 축의 비용
            //   부호가 반대이기 때문이다: ready 판정은 정밀도가, 밸브는 **재현율**이 필요하다.
            //   새 술어는 종전 축보다 참이 **덜** 되므로 밸브 재현율은 오직 올라가고, 오살
            //   방향으로는 열리지 않는다(맨 셸이면 여전히 닫힌다).
            //   ★(P4-2 · 2026-08-24) 그 '렌더 증거' 는 박스 문자 **1개**가 아니라 한 줄 안의
            //   **연속 길이 ≥ `TUI_FRAME_RUN_MIN`** 또는 위젯 문면이다 — 종전 정의에서는 p10k
            //   프롬프트 장식 한 조각이 밸브의 AND 를 영구 무장해제했다. 축이 좁아진 방향은
            //   '주입 억제' 라 여기 판정을 느슨하게 만들지 않는다.
            //
            // 【★0.14.31 · WP-1 H-1 — 밸브 **창**】 감사 2026-09-06 에러 4: 밸브가 **로딩 배너·잘린
            //   관문 화면**을 ready 로 선언해 시간 폴백보다 **먼저**(+9.1s · inject_delay 10s) 주입을
            //   열었다. 밸브의 존재 이유(영구 오부정 차단)는 "델타 가정이 깨진 **살아 있는 정상**
            //   pane" 인데, 그 pane 은 정의상 ① 준비 예산(시간 폴백)을 다 쓴 뒤에도 ② 출력이 **정적**
            //   (더 그릴 것이 없다)이다. 아직 그리고 있는 화면(스피너·배너 전개)은 그 둘 중 하나가
            //   거짓이므로 밸브가 열릴 이유가 없다. 그래서 `time_fallback_reached ∧ idle_quiet==Some(true)`
            //   를 AND 로 더한다 — 판정 조건이 **조여지는** 방향이고, 근거는 여전히 화면 텍스트가 아닌
            //   벽시계·데몬 회계(`quiet_secs`)다(B4 오탐 방향·화면 무의존 계약 무변).
            //   롤백(`legacy_v1`)은 종전 밸브(창 없음)로 그대로 되돌린다(새 노브 0).
            //   비용: 마커 델타 경로(정상 claude 부트)는 무변 · 밸브 단독 경로는 최대 +`quiet` 초 지연.
            //
            // 【★0.14.31 · 성찰 R8 — `quiet` 계측이 **구조적으로 없는** 데몬】 이 자리에는 종전에
            //   "`idle_quiet==None`(구 데몬 · 미관측)은 '부재 ≠ 부정' — 밸브는 닫힌다" 가 적혀 있었다.
            //   그 규율 자체는 옳지만 **여기서는 적용이 틀렸다**: `quiet_secs` 는 cysd 0.14.31 이 신설한
            //   키라 cysd 0.14.30 좌석에서는 `idle_quiet` 가 **부트 내내** `None` 이다. 즉 그 항을
            //   요구하는 것은 그 좌석에서 밸브를 **삭제**하는 것과 같고, 삭제는 보수적 선택이 아니라
            //   **다른 실패**다 — 밸브가 존재하는 이유가 바로 "델타 가정이 어떤 벤더/데몬 버전에서
            //   깨져도 살아 있는 pane 이 전부 닫히는 방향으로 가지 않게" 하는 영구 오부정 차단이다.
            //   남는 경로도 없다: 마커 화면 폴백([`Evidence::MarkerScreen`])은 `tail_ok`
            //   (`tail_is_shell_prompt == Some(false)`)를 요구하는데 **라이브 claude 의 화면 꼬리는
            //   `❯`** 라 그 술어가 참이 되지 않는다. 귀결은 그 좌석에 역할 디렉티브가 영원히 들어가지
            //   않는 것(노드 0 · 고아 좌석)이고, `CYS_GATE_PENDING_CLOSE=1` 기계에서는 그 보류가
            //   `LaunchFailed` 로 강등되어 **모든 pane 사망**까지 간다(§7 부트체인 재난표).
            //
            //   그래서 `None` 일 때는 **quiet 항 없이 시간 폴백만으로 창을 연다**. 미화하지 않고 적는다:
            //   이것은 미관측을 판정에서 뺀 것이 아니라 **그 항의 통과를 허용한 것**이고, 확인된 정적
            //   (`Some(true)`)과 같은 안전성을 갖지 않는다(codex 설계 검토 Q1·Q2). 받아들이는 위험은
            //   하나다 — **부트 예산을 전부 쓰고도 아직 그리는 중인 화면**(느린 로딩·스피너)에 밸브가
            //   열린다. 신형 데몬은 그 화면에서 `Some(false)` 를 내므로 H-1 의 본체(정적 요구)는 그대로
            //   살아 있고, 노출은 ⓐ 구 데몬 좌석 전체와 ⓑ 신형 데몬에서 `quiet_secs` 가 한 틱 빠지거나
            //   비수치인 경우로 한정된다(ⓑ 는 `idle_quiet_from` 이 NaN/∞ 를 `None` 으로 접기 때문에
            //   생기는 잔여 — 그 정규화는 `idle_quiet_from_folds_missing_and_non_finite_to_unobserved`
            //   가 박제한다). §3-3(막는 쪽으로만 틀린다)과 §7 재난의 우선순위는 이렇게 갈린다:
            //   §3-3 은 **판정할 재료가 있을 때** 모호함을 보류로 접으라는 규율이고, 재료가 구조적으로
            //   없는 축을 계속 요구하는 것은 보류가 아니라 §7 의 재난(영구 오부정 · 모든 pane 사망)이다.
            //
            //   `None` 에서도 살아 있는 벨트: ⓐ `agent_alive == Some(true)`(커널 사실) ·
            //   ⓑ `bare_shell == Some(false)`(화면에 TUI 렌더 증거 — 맨 셸이면 여전히 닫힌다) ·
            //   ⓒ `time_fallback_reached`(부트 예산 **전량** 소진 — 감사 에러 4 의 +9.1s 조기 발화는
            //   이 항이 막는다) · ⓓ [`judge`] 의 공통 거부 둘(관문 코퍼스 식별 · 코퍼스 밖 모달 어휘).
            //   ⓒ 만으로 R8 이 닫히지 않는 이유도 같은 자리에 적어 둔다: `CYS_GATE_PENDING_CLOSE`
            //   강등을 거부하는 처방(cys.rs 소유)은 '모든 pane 사망' 만 막고 **노드 0 은 그대로 남긴다**
            //   — 그것은 피해 완화이지 준비 판정의 영구 오부정 수리가 아니다(codex 설계 검토 Q3).
            let valve_window_ok = o.legacy_v1
                || match o.idle_quiet {
                    Some(quiet) => o.time_fallback_reached && quiet,
                    // 계측 부재 → 시간 폴백 단독으로 진행한다(영구 보류 방지). 위 문단이 근거이고
                    // 대가다. 이 팔이 사라지면 구 데몬 좌석의 밸브가 통째로 죽는다.
                    None => o.time_fallback_reached,
                };
            if o.agent_alive == Some(true) && bare_shell_ok && valve_window_ok {
                return Some(Evidence::Valve);
            }
            // ★마커 델타 우선 — 기동 send 직전 커서 이후 **신규 출현분**에서만 본다(B4).
            //   개수 비교(잔존 마커 개수 산술)로 되돌리는 것은 영구 오부정 회귀라 금지다.
            if let Some(m) = marker {
                if o.delta.contains(m) {
                    return Some(Evidence::MarkerDelta);
                }
                // 폴백: TUI 가 개행 없이 그리드만 갱신하는 경우의 구제 경로. 화면 꼬리가 셸
                // 프롬프트면 발화하지 않는다(잔존 마커 상황에서는 꼬리가 곧 셸 프롬프트다).
                if o.time_fallback_reached && o.screen.contains(m) && tail_ok {
                    return Some(Evidence::MarkerScreen);
                }
                return None;
            }
            // 마커 미정의 어댑터(codex 등)의 시간 폴백 — 꼬리가 여전히 셸 프롬프트면 에이전트가
            // 조용히 즉시 종료한 것이므로 주입하면 디렉티브가 맨 셸로 들어간다.
            if o.time_fallback_reached && tail_ok {
                return Some(Evidence::TimeFallback);
            }
            None
        }
        Site::Reinject => {
            // 살아있는 노드의 재주입 판정. 종전 `adapter_ready` 의 두 갈래를 **의미 그대로** 옮겼다:
            // 마커 어댑터는 꼬리에 마커가 있는지만 보고(없으면 idle 폴백으로 흐르지 않는다),
            // 마커 미정의 어댑터만 idle+quiet 로 판정한다.
            // ★여기에 꼬리 술어(비-셸)까지 얹는 것은 이 단위의 위임 범위 밖이다 — 재주입 보류는
            //   안전 방향이지만, 한 단위에서 두 축을 동시에 조이면 회귀 원인이 갈린다(별도 티켓).
            if let Some(m) = marker {
                return o.screen.contains(m).then_some(Evidence::MarkerTail);
            }
            if o.idle_quiet == Some(true) {
                return Some(Evidence::IdleQuiet);
            }
            None
        }
    }
}

// ── 판정부 끝(핀 슬라이스 경계) ──────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_run_gates::fixtures;

    /// 실측 관문 6화면(등장 순서) — 문면은 U-12 정본의 픽스처를 **참조**한다(사본 0).
    const GATE_SCREENS: &[(&str, &str)] = &[
        ("theme", fixtures::THEME),
        ("login-method", fixtures::LOGIN_METHOD),
        ("oauth-code", fixtures::OAUTH_CODE),
        ("folder-trust", fixtures::FOLDER_TRUST),
        ("bypass-disclaimer", fixtures::TRUST_ECHO_THEN_DISCLAIMER),
        ("feature-announce-fullscreen", fixtures::FEATURE_FULLSCREEN),
        ("codex-signin-method", fixtures::CODEX_SIGNIN_METHOD),
        ("codex-browser-signin", fixtures::CODEX_BROWSER_SIGNIN),
        ("codex-update-question", fixtures::CODEX_UPDATE_QUESTION),
    ];

    /// 실측 **정상**(온보딩 완료) 화면 — Windows 실기 캡처 전사(PROBE_RESULTS_WINDOWS.md WIN-2).
    /// 이것이 오탐 대조군이다: 관문 코퍼스가 이 화면에 걸리면 **건강한 부트 전량이 보류**로 접힌다.
    const HEALTHY_BANNER: &str = "PS C:\\WINDOWS\\system32> claude --dangerously-skip-permissions\n\
        ─ Claude Code ─\n\
        \x20 Welcome back user!   Opus 5 (1M context) · Claude Max\n\
        \x20 C:\\WINDOWS\\system32\n\
        ❯ \n";

    fn obs<'a>(screen: &'a str, delta: &'a str, gates: &'a [Gate]) -> Observed<'a> {
        Observed {
            site: Site::Boot,
            agent_alive: None,
            screen,
            delta,
            marker: Some("❯"),
            gates,
            tail_is_shell_prompt: Some(false),
            bare_shell: Some(false),
            time_fallback_reached: false,
            idle_quiet: None,
            legacy_v1: false,
            codex_seat: false,
        }
    }

    #[test]
    fn wp15_windows_shell_veto_beats_stale_markers_and_frames() {
        use crate::terminal_screen::{screen_is_bare_shell_on, screen_tail_is_shell_prompt_on};
        for tail in [r"PS C:\rust>", r"   PS C:\rust>  ", ">>"] {
            let screen = format!("────────────\nfor shortcuts\n❯\n{tail}");
            let mut o = obs(&screen, "❯", &[]);
            o.agent_alive = Some(true);
            o.time_fallback_reached = true;
            o.idle_quiet = Some(true);
            o.tail_is_shell_prompt = Some(screen_tail_is_shell_prompt_on(&screen, true));
            o.bare_shell = Some(screen_is_bare_shell_on(&screen, true));
            assert_eq!(o.bare_shell, Some(true), "{tail}");
            assert_eq!(judge(&o), Verdict::NotYet, "stale marker: {tail}");
            o.marker = None;
            assert_eq!(judge(&o), Verdict::NotYet, "markerless fallback: {tail}");
            o.marker = Some("❯");
            o.tail_is_shell_prompt = Some(screen_tail_is_shell_prompt_on(&screen, false));
            o.bare_shell = Some(screen_is_bare_shell_on(&screen, false));
            assert!(matches!(judge(&o), Verdict::Ready { .. }), "Unix control: {tail}");
        }
        for (agent, screen, marker) in [
            ("claude", HEALTHY_BANNER, "❯"),
            ("codex", "PS C:\\rust> codex\nCodex\n› ", "›"),
            ("agy", "PS C:\\rust> agy\nAntigravity\n> ", ">"),
        ] {
            let mut o = obs(screen, marker, &[]);
            o.marker = Some(marker);
            o.tail_is_shell_prompt = Some(screen_tail_is_shell_prompt_on(screen, true));
            o.bare_shell = Some(screen_is_bare_shell_on(screen, true));
            assert!(matches!(judge(&o), Verdict::Ready { .. }), "{agent}");
        }
    }

    /// 0.15.3 UNIT-C item 1: a Codex that is not signed in must never be judged ready. At v0.15.2 the valve
    /// (alive + not a bare shell) opened on the sign-in menu, the launch injected the directive, and its Return
    /// picked `1. Sign in with ChatGPT` (browser page opened, measured 5 of 5 in MAC.md 2.4).
    #[test]
    fn codex_signin_screens_are_held_not_ready() {
        let gates = first_run_gates::builtin();
        for (want, screen) in [
            ("codex-signin-method", fixtures::CODEX_SIGNIN_METHOD),
            ("codex-browser-signin", fixtures::CODEX_BROWSER_SIGNIN),
            ("codex-update-question", fixtures::CODEX_UPDATE_QUESTION),
            ("codex-update-question", fixtures::CODEX_UPDATE_QUESTION_LOW),
        ] {
            for delta in [screen, ""] {
                for fallback in [true, false] {
                    let mut o = obs(screen, delta, &gates);
                    o.marker = Some("? for shortcuts");
                    o.agent_alive = Some(true);
                    o.time_fallback_reached = fallback;
                    // The menu is static once drawn: with the budget spent the valve opened (codex-d1-check.out).
                    o.idle_quiet = Some(true);
                    match judge(&o) {
                        Verdict::GateHeld { gate_id, human_only, .. } => {
                            assert_eq!(gate_id, want);
                            assert!(human_only, "{want}: sign-in is for the user only");
                        }
                        other => panic!("{want}: sign-in screen not held (fallback={fallback}): {other:?}"),
                    }
                }
            }
        }
        // A pane short enough to lose the welcome and question lines (rows from `> 1.` down) is still held:
        // the codex-signin-method gate's second needle (the Device Code row; its text lives only in
        // first_run_gates.rs - H-READY-13 refuses a copy here) carries it. Fewer rows (the `> 1.` row gone too) are not
        // identified - accepted residual, carried in the report (the menu is 9 rows).
        let clipped = clip_tail(fixtures::CODEX_SIGNIN_METHOD, 7);
        assert!(clipped.starts_with("> 1."), "premise: the clip starts at the cursor row:\n{clipped}");
        let mut o = obs(&clipped, &clipped, &gates);
        o.marker = Some("? for shortcuts");
        o.agent_alive = Some(true);
        o.time_fallback_reached = true;
        o.idle_quiet = Some(true);
        assert!(
            matches!(judge(&o), Verdict::GateHeld { ref gate_id, human_only: true, .. } if gate_id == "codex-signin-method"),
            "clipped codex menu not held: {:?}",
            judge(&o)
        );
        // Control: a signed-in Codex still launches exactly as before (marker delta early, valve at the budget).
        for (fallback, want) in [(false, Evidence::MarkerDelta), (true, Evidence::Valve)] {
            let mut o = obs(fixtures::CODEX_SIGNED_IN, fixtures::CODEX_SIGNED_IN, &gates);
            o.marker = Some("? for shortcuts");
            o.agent_alive = Some(true);
            o.time_fallback_reached = fallback;
            o.idle_quiet = Some(true);
            assert_eq!(judge(&o), Verdict::Ready { evidence: want }, "fallback={fallback}");
        }
        assert!(first_run_gates::identify(&gates, fixtures::CODEX_SIGNED_IN).is_none());
    }

    /// UNIT-C FIX2 helper: a quiet, alive codex seat at the end of the boot budget (the valve would open).
    fn fix2_codex_obs<'a>(screen: &'a str, gates: &'a [first_run_gates::Gate]) -> Observed<'a> {
        let mut o = obs(screen, screen, gates);
        o.marker = Some("? for shortcuts");
        o.agent_alive = Some(true);
        o.time_fallback_reached = true;
        o.idle_quiet = Some(true);
        o.codex_seat = true;
        o
    }

    /// UNIT-C FIX2 R2 fixture: a signed-in codex that DISPLAYS a captured sign-in screen (a log of another seat),
    /// with its own ready composer below.
    fn fix2_captured_menu_above_ready_composer() -> String {
        format!("user@mac ~ % codex --no-daemon\nCodex\n› cat held-seat.log\n{}› \n  ? for shortcuts\n", fixtures::CODEX_SIGNIN_METHOD)
    }

    /// UNIT-C FIX2 R1/R3 (codex r1): a short pane that keeps only part of the 9-row selector must still hold.
    #[test]
    fn fix2_clipped_codex_selector_still_holds() {
        let gates = first_run_gates::builtin();
        let rows: Vec<&str> = fixtures::CODEX_SIGNIN_METHOD.lines().collect();
        assert_eq!(rows.len(), 9, "recorded selector is 9 rows");
        // bottom-kept clips (top scrolled off) and a top-kept clip (bottom cut)
        let clips = [rows[3..].join("\n"), rows[4..].join("\n"), rows[..3].join("\n")];
        for clip in &clips {
            assert!(first_run_gates::identify(&gates, clip).is_none(), "premise: the full signature is gone:\n{clip}");
            match judge(&fix2_codex_obs(clip, &gates)) {
                Verdict::GateHeld { gate_id, human_only, .. } => {
                    assert_eq!(gate_id, "codex-signin-method");
                    assert!(human_only);
                }
                other => panic!("clipped selector judged {other:?}:\n{clip}"),
            }
            assert_eq!(gate_in_foreground(&gates, clip, &["? for shortcuts", "›"], true).map(|g| g.id.as_str()), Some("codex-signin-method"));
        }
        // 3 rows with no sign-in word left: the corpus cannot see it - that is the short-pane rule's job (cys.rs).
        let three = rows[6..].join("\n");
        assert!(first_run_gates::identify_signin_fragment(&gates, &three).is_none());
    }

    /// UNIT-C FIX2 R2 (codex r1): sign-in text above a positively identified ready composer is not a gate.
    #[test]
    fn fix2_captured_signin_text_above_a_ready_composer_is_not_a_gate() {
        let gates = first_run_gates::builtin();
        let screen = fix2_captured_menu_above_ready_composer();
        assert!(first_run_gates::identify(&gates, &screen).is_some(), "premise: the whole-frame match sees it");
        assert!(gate_in_foreground(&gates, &screen, &["? for shortcuts", "›"], true).is_none());
        assert_eq!(judge(&fix2_codex_obs(&screen, &gates)), Verdict::Ready { evidence: Evidence::Valve });
        // the live menu (no composer below it) still holds
        assert!(gate_in_foreground(&gates, fixtures::CODEX_SIGNIN_METHOD, &["? for shortcuts", "›"], true).is_some());
        assert!(matches!(judge(&fix2_codex_obs(fixtures::CODEX_SIGNIN_METHOD, &gates)), Verdict::GateHeld { .. }));
        // no marker declared -> fail-closed: the captured text still holds
        assert!(gate_in_foreground(&gates, &screen, &[], true).is_some());
    }

    /// 0.15.6 S13: the cursor of the live update question is Codex's own `›`. With both declared markers it stays a window in every recorded size,
    /// and once it lies above a ready input line it is history.
    #[test]
    fn the_codex_update_question_is_live_until_a_ready_input_line_stands_below_it() {
        let gates = first_run_gates::builtin();
        let of = |screen: &str| gate_in_foreground(&gates, screen, &["? for shortcuts", "›"], true).map(|g| g.id.clone());
        for live in [fixtures::CODEX_UPDATE_QUESTION, fixtures::CODEX_UPDATE_QUESTION_LOW, fixtures::CODEX_UPDATE_QUESTION_THIN] {
            assert_eq!(of(live).as_deref(), Some("codex-update-question"), "{live}");
            assert!(matches!(judge(&fix2_codex_obs(live, &gates)), Verdict::GateHeld { human_only: true, .. }), "{live}");
        }
        let answered = format!("{}{}", fixtures::CODEX_UPDATE_QUESTION, "\n› Ask Codex to do anything\n\n  ? for shortcuts\n");
        assert_eq!(of(&answered), None, "answered: only its text is left above the input line");
    }

    /// UNIT-C FIX2 scope (head 610, 2026-12-03 05:05): the fragment and history rules live only on a codex seat and
    /// only for the codex sign-in gates. A non-codex seat gets exactly the whole-frame answer; a codex seat showing a
    /// healthy doc that mentions the claude oauth URL is not held.
    #[test]
    fn fix2_codex_rules_stay_on_the_codex_seat_and_the_codex_gates() {
        let gates = first_run_gates::builtin();
        let rows: Vec<&str> = fixtures::CODEX_SIGNIN_METHOD.lines().collect();
        let clip = rows[3..].join("\n");
        // not a codex seat: a clipped codex selector is the old answer (no full signature = no gate)
        assert!(gate_in_foreground(&gates, &clip, &["❯"], false).is_none());
        let mut o = fix2_codex_obs(&clip, &gates);
        o.codex_seat = false;
        assert!(!matches!(judge(&o), Verdict::GateHeld { .. }), "a non-codex seat was held by a codex fragment");
        // a codex seat: a doc that mentions the claude oauth URL is not a codex gate fragment
        let doc = first_run_gates::fixtures::DOC_MENTIONING_OAUTH_URL;
        assert!(first_run_gates::identify(&gates, doc).is_none(), "premise: the corpus does not see the doc");
        assert!(gate_in_foreground(&gates, doc, &["? for shortcuts", "›"], true).is_none());
        // non-codex seat, any marker: exactly identify()
        for (_, screen) in [("selector", fixtures::CODEX_SIGNIN_METHOD), ("oauth", fixtures::OAUTH_CODE)] {
            assert_eq!(
                gate_in_foreground(&gates, screen, &["❯"], false).map(|g| g.id.as_str()),
                first_run_gates::identify(&gates, screen).map(|g| g.id.as_str())
            );
        }
    }

    // ── ① 진리표: 관문 6화면 × 밸브 참/거짓 × 델타 유/무 ────────────────────
    #[test]
    fn truth_table_gate_screens_never_ready() {
        let gates = first_run_gates::builtin();
        for &(id, screen) in GATE_SCREENS {
            for alive in [Some(true), Some(false), None] {
                for tail in [Some(false), Some(true), None] {
                    // ★P3-0: 밸브 축(`bare_shell`)도 전수로 돈다 — 밸브가 열리는 조합에서도
                    //   관문 화면은 여전히 보류여야 한다(축을 나눈 것이 관문 AND 를 약화시키지
                    //   않았음의 증명).
                    for bare in [Some(false), Some(true), None] {
                        for delta in [screen, ""] {
                            for fallback in [false, true] {
                                let mut o = obs(screen, delta, &gates);
                                o.agent_alive = alive;
                                o.tail_is_shell_prompt = tail;
                                o.bare_shell = bare;
                                o.time_fallback_reached = fallback;
                                match judge(&o) {
                                    Verdict::GateHeld { ref gate_id, .. } => assert_eq!(
                                        gate_id.as_str(),
                                        id,
                                        "관문 식별이 어긋났다: 기대 {id} · 화면=\n{screen}"
                                    ),
                                    other => panic!(
                                        "관문 화면이 보류로 접히지 않았다({id} · alive={alive:?} \
                                         tail={tail:?} bare={bare:?} delta={} fallback={fallback}): \
                                         {other:?}",
                                        !delta.is_empty()
                                    ),
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// ★계측 타당성(이 진리표가 결함을 실제로 잡는가): 같은 입력이 **종전 판정에서는 ready**였다.
    /// 롤백 스위치로 종전 판정을 되살려 그 사실을 박제한다 — 관문 6화면 전부가 오탐이었다.
    #[test]
    fn legacy_v1_reproduces_the_defect_on_every_gate_screen() {
        let gates = first_run_gates::builtin();
        for &(id, screen) in GATE_SCREENS {
            let mut o = obs(screen, screen, &gates);
            o.legacy_v1 = true;
            o.agent_alive = Some(true);
            assert!(
                judge(&o).is_ready(),
                "계측 타당성 실패: 종전 판정이 관문 화면 {id} 를 ready 로 선언하지 않았다면 \
                 이 단위가 고칠 결함이 없다는 뜻이다"
            );
            // 밸브를 끄고 델타만 남겨도 종전엔 마커 축이 통과시켰다(마커만 고쳐서는 못 막는 이유).
            o.agent_alive = Some(false);
            let by_marker = judge(&o).is_ready();
            assert_eq!(
                by_marker,
                screen.contains('❯'),
                "종전 마커 축의 거동이 재현되지 않았다({id})"
            );
        }
    }

    // ── ② 오탐 대조군: 건강한 화면은 종전과 똑같이 ready 여야 한다 ──────────
    #[test]
    fn healthy_screen_stays_ready_and_matches_no_gate() {
        let gates = first_run_gates::builtin();
        assert!(
            first_run_gates::identify(&gates, HEALTHY_BANNER).is_none(),
            "관문 코퍼스가 **정상 화면**에 걸린다 — 이 상태로 AND 항을 켜면 건강한 부트가 전부 \
             보류로 접힌다(코퍼스 needle 이 질문형이 아닌 것이 원인일 수 있다: 정본 소유는 U-12)"
        );
        // ★★P4-2 핀 이사(2026-08-24 · master 지시 밖에서 워커가 실측으로 발견) —
        //   **이 자리의 밸브 주장은 더 이상 이 화면에서 성립하지 않는다.**
        //
        //   종전 서사(P3-0): "이 화면의 꼬리는 `❯` 라 끝문자 4종 술어로는 셸 프롬프트로
        //   읽힌다. 그런데 화면은 명백히 TUI 를 그리고 있으므로(`─ Claude Code ─`) 맨 셸이
        //   아니다 → **밸브가 열려야 한다**."
        //
        //   **뒷문장이 거짓이 됐다.** P4-2 가 렌더 증거를 '박스 문자 1개' 에서 **한 줄 안의
        //   연속 길이 ≥ `TUI_FRAME_RUN_MIN`(=8)** 로 좁혔는데, 이 실측 배너의 `─ Claude Code ─`
        //   는 연속 런이 **1** 이다(프레임 자가 아니라 장식이다). 위젯 문면(★M6 이후 코퍼스는
        //   `for shortcuts` 하나뿐이다)도 이 화면에는 없다. 그래서 CLI `screen_is_bare_shell_on` 의
        //   새 산출은 이 화면에서 **`true`** 다(격리 실행 실측 · unix·windows 두 축 동일).
        //
        //   → 픽스처 문자열은 **Windows 실기 캡처 전사본이라 한 글자도 바꾸지 않는다**(고쳐
        //     맞추면 실측이 아니라 창작이다). 손으로 박던 값만 **실제 산출**로 정정하고,
        //     밸브 주장은 삭제가 아니라 `live_tui_whose_tail_is_the_input_caret_still_opens_the_valve`
        //     로 **이사**했다 — 그 검체의 픽스처(`fixtures::LIVE_TUI_AT_PROMPT`)는 `? for
        //     shortcuts` 위젯 문면을 들고 있어 새 축에서도 렌더 증거가 남기 때문이다.
        //     (재유도 대조는 `hand_stamped_bare_shell_is_rederived_from_the_cli_predicate_source`.)
        let mut o = obs(HEALTHY_BANNER, HEALTHY_BANNER, &gates);
        o.agent_alive = Some(true);
        o.tail_is_shell_prompt = Some(true);
        o.bare_shell = Some(true); // ★CLI 새 술어의 실제 산출 — 손으로 고른 값이 아니다
        assert_eq!(
            judge(&o),
            Verdict::Ready {
                evidence: Evidence::MarkerDelta
            },
            "건강한 부트가 ready 를 잃었다 — 밸브가 닫혀도 마커 델타 경로는 남아야 한다"
        );
        // ★그리고 이것이 P4-2 가 **실제로 치른 비용**이다: 이 실측 배너에서 밸브는 닫힌다.
        //   마커 축을 끄면 통과 경로가 하나도 남지 않는다 — 밸브가 닫혔다는 사실의 in-band
        //   증명이자, 이 화면에서 밸브가 다시 열리면(잔상 무장해제 복귀) 적색이 나는 경계다.
        let mut valve_only = o.clone();
        valve_only.marker = None;
        valve_only.time_fallback_reached = true;
        assert_eq!(
            judge(&valve_only),
            Verdict::NotYet,
            "P4-2 의 비용 경계가 바뀌었다 — 이 배너에서 밸브가 다시 열린다면 장식 한 조각으로 \
             밸브가 무장해제되던 상태로 되돌아간 것이다"
        );
        // 커널 사실이 없을 때의 종전 통과 경로(마커 델타)는 그대로다.
        o.agent_alive = Some(false);
        assert_eq!(
            judge(&o),
            Verdict::Ready {
                evidence: Evidence::MarkerDelta
            }
        );
    }

    /// ★P3-0 회귀 박제 — **살아 있는 Claude Code TUI 가 밸브를 통과한다.**
    ///
    /// 이 부류(꼬리 `❯` · 상태줄 살아 있음)는 종전 진리표의 `live_tui` 픽스처가 시험하지
    /// **못했다** — 그 픽스처의 꼬리는 `Enter to confirm · Esc to cancel` 이라 애초에 셸
    /// 프롬프트 술어에 걸리지 않았고, 그래서 "꼬리가 `❯` 인 건강한 pane" 이라는 실제 상시
    /// 상태가 무검체로 남았다. 픽스처는 실측 캡처 기반본(U-12 정본)을 참조한다(사본 0).
    #[test]
    fn live_tui_whose_tail_is_the_input_caret_still_opens_the_valve() {
        let gates = first_run_gates::builtin();
        // 마커·시간 폴백을 모두 꺼서 **밸브만이 유일한 통과 경로**가 되게 한다.
        let mut o = obs(fixtures::LIVE_TUI_AT_PROMPT, "", &gates);
        o.marker = None;
        o.agent_alive = Some(true);
        // 꼬리는 `❯` 다 = 종전 축(끝문자 4종)에서는 '셸 프롬프트'로 읽힌다.
        o.tail_is_shell_prompt = Some(true);
        o.bare_shell = Some(false);
        // ★(0.14.31 · H-1 입력 보정) 밸브 창 재료 — 준비 예산 소진 + 출력 정적. 이 검체의 축은
        //   P3-0(맨 셸 판별 vs 꼬리 술어)이므로 창은 열어 두고 잰다.
        o.time_fallback_reached = true;
        o.idle_quiet = Some(true);
        assert_eq!(
            judge(&o),
            Verdict::Ready { evidence: Evidence::Valve },
            "살아있는 TUI 에서 밸브가 닫혔다 — 건강 pane 미기동(P3-0 회귀)"
        );

        // ★계측 타당성(in-band): 같은 입력이 **종전 AND 항**(꼬리 술어)에서는 밸브를 닫았다.
        //   그 조건을 그대로 재현하면 통과 경로가 사라진다 = 이 검체가 고치는 결함이 실재한다.
        let legacy_valve_would_fire = o.agent_alive == Some(true)
            && matches!(o.tail_is_shell_prompt, Some(false));
        assert!(
            !legacy_valve_would_fire,
            "계측 무효: 종전 AND 항이 이 화면에서 밸브를 닫지 않았다면 P3-0 은 결함이 아니다"
        );

        // 반대 방향은 그대로다 — 화면이 **맨 셸**이면 밸브는 여전히 닫힌다(오살 방지 축 무변).
        o.bare_shell = Some(true);
        assert_eq!(judge(&o), Verdict::NotYet, "맨 셸에서 밸브가 열렸다 — 죽은 셸에 주입");
        // 미관측도 열지 않는다('부재 ≠ 부정').
        o.bare_shell = None;
        assert_eq!(judge(&o), Verdict::NotYet);
    }

    /// ★P4-1 회귀 박제(2026-08-24 적대 리뷰어 격리 실행) — **밸브가 열리면 마커 축은 평가되지
    /// 않는다.** 그러므로 "남는 미탐은 마커 축이 따로 막고 최악이어도 보류다" 라는 종전 주석은
    /// 성립할 수 없고, 실제 귀결은 **`Ready` = 주입**이다.
    ///
    /// 이 검체가 없으면 다음 감사자는 주석을 믿고 이 경로를 건너뛴다 — 그것이 이 항목의 본질이다.
    ///
    /// ★★이 검체는 **바람직한 동작이 아니라 현행 결함을 있는 그대로 특성화**한다
    /// (characterization pin).
    ///
    /// 【★이사 완료 — P4-2 · 2026-08-24】 이 자리에는 종전에 이렇게 적혀 있었다:
    ///   "밸브 술어 자체(`screen_is_bare_shell` — CLI 소유)를 고치는 **다음 웨이브**에서는
    ///    ②의 기대값이 `Ready` 에서 보류로 바뀌어야 하며, 그때 이 핀은 삭제가 아니라 이사다"
    /// 그 웨이브가 **왔다.** 렌더 증거 축이 '박스 문자 1개' 에서 한 줄 안의 **연속 길이 ≥
    /// `TUI_FRAME_RUN_MIN`(=8)** 으로 좁혀졌고, 꼬리 사망 문면 OR 축
    /// (`BARE_SHELL_DEATH_TAIL_LINES`)이 더해졌다. 그래서 **핀을 지우지 않고 옮겼다**:
    ///   · ②의 화면이 잔상 한 조각(`─ Claude Code ─` · 연속 런 1)에서 **프레임 자**
    ///     (`╭───…╮` · 연속 런 16)로 이사했다. 기대값 `Ready{Valve}` 는 **그대로 참**이다.
    ///   · 이사 전 화면은 버리지 않고 **②′** 로 남겨, 같은 화면이 이제 **닫힌다**는 사실
    ///     (`bare_shell` 이 `false` → `true` 로 뒤집혔다 · 실측)을 박제한다.
    ///
    /// 미탐 자체는 남는다 — **프레임 자를 그린 뒤 즉사**한 화면은 여전히 밸브를 연다. 그러나
    /// 폭이 좁아졌고(프롬프트 장식·`tree` 괘선·`git log --graph` 잔상 한 조각으로는 더 이상
    /// 열리지 않는다), ②′ 가 그 새 경계를 정확히 박제한다. 사다리 순서 계약 ③④는 무변이다.
    #[test]
    fn valve_short_circuits_the_ladder_so_the_marker_axis_is_never_consulted() {
        let gates: Vec<Gate> = Vec::new();
        // 리뷰어 격리 실행 화면(★P4-2 이사): TUI **프레임 자**를 그린 **뒤 즉사**했다.
        //  · P4-2 이후 잔상 한 조각(`─ Claude Code ─`)은 더 이상 렌더 증거가 아니다
        //    (`TUI_FRAME_RUN_MIN` = 한 줄 안 연속 길이 하한). 밸브가 **여전히 열리는** 화면
        //    = 프레임 자가 남은 화면으로 이사한다(연속 런 16 ≥ 8).
        //  · `screen_is_bare_shell_on`(CLI 소유)은 이 화면에서 `false` 를 낸다 = 맨 셸이 아니다
        //    → 밸브의 AND 항이 열린다. 꼬리 사망 문면 축도 비어 있다(` bye` 는 사망 문면이
        //    아니다 — `command not found` 류만 그 축에 걸린다).
        //  · 마커 축은 이 화면에서 **아무 증거도 못 낸다**(델타에도 화면에도 `❯` 가 없다).
        const FRAME_THEN_DEAD: &str =
            "╭──────────────╮\n│ Claude Code  │\n╰──────────────╯\n bye\nuser@mac ~ %";
        let mut o = obs(FRAME_THEN_DEAD, "", &gates);
        o.agent_alive = Some(true);
        o.bare_shell = Some(false); // ★CLI 새 술어의 실제 산출(실측) — 손으로 고른 값이 아니다
        o.tail_is_shell_prompt = Some(true);
        o.time_fallback_reached = true;
        // ★(0.14.31 · H-1 입력 보정) 밸브 창 재료(출력 정적). 이 검체의 축은 **사다리 순서**이므로
        //   창은 열어 두고 잰다 — 창 자체는 `boot_valve_requires_time_fallback_and_quiet_output` 이 본다.
        o.idle_quiet = Some(true);

        // 전제 확인 — 마커는 정의돼 있는데 델타·화면 어디에도 없다(마커 축의 결론은 '미충족').
        let m = o.marker.expect("마커 정의");
        assert!(
            !o.delta.contains(m) && !o.screen.contains(m),
            "드릴 전제 붕괴: 이 화면에 마커가 있으면 '마커 축이 아무 증거도 못 낸다'가 거짓이다"
        );

        // ① 밸브만 끄면 드러나는 마커 축 단독의 결론 = **미충족**(보류).
        let mut marker_only = o.clone();
        marker_only.agent_alive = Some(false);
        assert_eq!(
            judge(&marker_only),
            Verdict::NotYet,
            "마커 축 단독이 이 화면에서 증거를 낸다면 이 검체의 전제가 틀렸다"
        );

        // ② 그런데 밸브가 열리면 판정은 **보류가 아니라 Ready = 주입**이다.
        //    ★이것이 종전 주석이 거짓인 지점이다: 마커 축은 '따로 막는' 위치에 있지 않다.
        assert_eq!(
            judge(&o),
            Verdict::Ready {
                evidence: Evidence::Valve
            },
            "프레임 자를 그린 뒤 즉사한 화면의 귀결은 U-11 보류가 아니라 **주입**이다(P4-1)"
        );

        // ②′ ★P4-2 이사 박제 — **잔상 한 조각으로 밸브가 열리던 화면은 이제 닫힌다.**
        //    이 화면(`─ Claude Code ─` 한 조각)이 ②의 원래 픽스처였다. 삭제하지 않고 여기
        //    남겨, "핀이 사라졌다" 가 아니라 "핀이 옮겨졌고 경계가 좁아졌다" 를 기계로 남긴다.
        //    `bare_shell` 은 CLI 새 술어의 **실제 산출**이다: 최대 연속 프레임 런 1 < 8 이고
        //    위젯 문면도 없으므로 렌더 증거 부재 → 꼬리 `%` 와 AND 하여 맨 셸 = `true`.
        let mut residue = obs("─ Claude Code ─\n bye\nuser@mac ~ %", "", &gates);
        residue.agent_alive = Some(true);
        residue.bare_shell = Some(true); // ★`false` → `true` 로 뒤집힌 축(P4-2)
        residue.tail_is_shell_prompt = Some(true);
        residue.time_fallback_reached = true;
        residue.idle_quiet = Some(true); // (H-1 입력 보정) 창은 열려 있어도 맨 셸이면 닫힌다
        assert_eq!(
            judge(&residue),
            Verdict::NotYet,
            "잔상 프레임이 여전히 밸브를 연다(P4-2 회귀) — 장식 한 조각으로 밸브가 \
             agent_alive 단독으로 퇴화하던 상태가 되돌아왔다"
        );

        // ③ 마커 축이 **다른 근거를 낼 수 있는** 화면에서도 밸브가 이긴다(첫 항 계약).
        let mut both = obs("x\n", "❯", &gates);
        both.agent_alive = Some(true);
        both.bare_shell = Some(false);
        both.time_fallback_reached = true; // (H-1 입력 보정) 밸브 창
        both.idle_quiet = Some(true);
        assert_eq!(
            judge(&both),
            Verdict::Ready {
                evidence: Evidence::Valve
            },
            "마커 델타가 있는데도 근거가 밸브가 아니면 사다리 순서가 뒤집힌 것이다"
        );

        // ④ 구조 핀 — 소스에서 **밸브가 마커 축보다 먼저이고 `return` 으로 끊는다**는 사실을
        //    박제한다. 순서를 바꾸는 리팩터가 조용히 들어오면 여기서 적색이 난다.
        let src = include_str!("readiness.rs");
        let ladder = &src[src.find("fn positive_evidence(").expect("사다리 함수")..];
        let valve = ladder
            .find("return Some(Evidence::Valve);")
            .expect("밸브 조기 반환");
        let marker = ladder.find("Evidence::MarkerDelta").expect("마커 축");
        assert!(
            valve < marker,
            "밸브가 마커 축보다 뒤로 갔다 — 이 검체의 서사(조기 반환)가 무효가 된다"
        );
    }

    /// ★판별력 보강(P4-2 · 2026-08-24) — **손으로 박은 `bare_shell` 을 CLI 술어의 소스에서
    /// 재유도해 대조한다.**
    ///
    /// 【고치는 약점】 이 모듈의 검체는 `bare_shell` 을 손으로 박는다([`Observed`] 가 판정
    /// 입력의 전량이라는 계약상 그래야 한다). 그래서 CLI 쪽 술어가 바뀌어도 여기 진리표는
    /// **기계적으로 여전히 초록**이다 — 이번 웨이브가 정확히 그 방식으로 낡았다: 잔상 화면의
    /// `bare_shell` 이 실제로는 `false` → `true` 로 뒤집힌 뒤에도 검체·주석은 초록인 채
    /// 옛 산출을 서술하고 있었다(이 저장소가 반복해 당한 '낡은 사본' 클래스).
    ///
    /// C8 extraction: the CLI now imports the same callable predicate from terminal_screen.
    /// Keep the independent fixture-property/constant derivation below, verify the CLI import,
    /// and compare each derived result with the real shared predicate as well. The extraction
    /// removes the former binary-crate visibility limitation; it does not remove this guard.
    ///
    /// 【★M6 판별력 보강 — 2026-08-24】 M6 이 `TUI_RENDER_MARKS` 를 `["for shortcuts"]` 로
    /// 줄이자 이 표에서 **축 ②(위젯 문면)를 태우는 픽스처가 `LIVE_TUI_AT_PROMPT` 하나**만
    /// 남았고, 그것은 남은 코퍼스 항(`for shortcuts`)을 쓴다. 즉 누군가 관문 위젯 서명
    /// (`Enter to confirm`·`Esc to cancel`)을 코퍼스에 **되돌려도 이 검체는 적색이 나지 않았다**
    /// — M6 의 회귀 방어가 CLI 쪽 검체 한 곳에만 걸린 단일 방어선이었다. 그래서 "꼬리 `❯` +
    /// 관문 위젯 푸터" 행을 더하고, 그 행이 실제로 적색을 낼 수 있는지를 루프 뒤에서 **직접
    /// 측정**한다(주장 아님). 있다고 믿는 방어가 없는 것은 없는 것보다 위험하다.
    ///
    /// ★대상 한정: 아래 픽스처는 전부 **꼬리가 셸 프롬프트이고 꼬리에 사망 문면이 없다**
    /// (그 두 전제도 아래에서 함께 잰다). 그 구간에서 `bare_shell` = `¬렌더 증거` 로 환원되고,
    /// 재유도가 성립하는 것도 그 구간뿐이다 — 전제 밖 화면을 여기서 판정하지 않는다.
    #[test]
    fn hand_stamped_bare_shell_is_rederived_from_the_cli_predicate_source() {
        const CLI: &str = include_str!("bin/cys.rs");
        const SHARED: &str = include_str!("terminal_screen.rs");
        assert!(CLI.contains("use cys::terminal_screen::screen_is_bare_shell_on;"),
            "CLI must use the same predicate measured here");

        // ── 축 ①: 프레임 **연속 길이** 하한을 CLI 소스에서 읽는다.
        let anchor = "const TUI_FRAME_RUN_MIN: usize = ";
        let at = SHARED
            .find(anchor)
            .expect("CLI 의 프레임 연속 길이 상수가 없다 — 축이 사라졌거나 이름이 바뀌었다")
            + anchor.len();
        let run_min: usize = SHARED[at..]
            .split(';')
            .next()
            .and_then(|s| s.trim().parse().ok())
            .expect("TUI_FRAME_RUN_MIN 을 수로 읽지 못했다");

        // ── 축 ②: 대화형 위젯 문면 코퍼스도 CLI 소스에서 읽는다.
        let anchor = "const TUI_RENDER_MARKS: &[&str] = &[";
        let at = SHARED.find(anchor).expect("CLI 의 위젯 문면 코퍼스가 사라졌다") + anchor.len();
        let body = &SHARED[at..at + SHARED[at..].find("];").expect("코퍼스 끝을 찾지 못했다")];
        let marks: Vec<&str> = body.split('"').skip(1).step_by(2).collect();

        // 다리가 조용히 끊기지 않도록 술어 자체의 실재도 함께 못 박는다.
        assert!(
            run_min >= 2 && !marks.is_empty(),
            "축 재유도 실패: run_min={run_min} marks={marks:?}"
        );
        assert!(
            SHARED.contains("fn screen_is_bare_shell_on(")
                && SHARED.contains("fn screen_has_frame_rule(")
                && SHARED.contains("fn screen_has_tui_render_evidence("),
            "밸브 전용 술어가 사라졌다 — 이 핀이 재유도할 대상이 없다"
        );

        // 한 줄 안 **최대** 연속 프레임 문자 수. 판정이 아니라 픽스처의 성질을 잰다.
        fn max_frame_run(text: &str) -> usize {
            text.lines()
                .map(|line| {
                    let (mut run, mut max) = (0usize, 0usize);
                    for c in line.chars() {
                        // Box Drawing `U+2500..=U+257F` · Block Elements `U+2580..=U+259F`.
                        if matches!(c as u32, 0x2500..=0x259F) {
                            run += 1;
                            max = max.max(run);
                        } else {
                            run = 0;
                        }
                    }
                    max
                })
                .max()
                .unwrap_or(0)
        }

        // ★M6 회귀 방어 픽스처 — **관문 화면인데 꼬리가 입력 캐럿**인 부류.
        //   실기 관문 화면(문면 SOT 소유)에 꼬리 `❯` 만 이어 붙인다. 관문 needle 을 여기에
        //   문자열로 복사하면 그 순간 문면의 진실원천이 둘이 된다(H-READY-13 ⓑ 적색).
        let gate_screen_at_caret = format!("{}❯ ", fixtures::FEATURE_FULLSCREEN);

        // 【진리표】 이 모듈이 손으로 박는 값 ↔ CLI 축에서 재유도한 값.
        for (label, screen, stamped) in [
            ("잔상 한 조각(P4-2 이사원 · ②′)", "─ Claude Code ─\n bye\nuser@mac ~ %", true),
            (
                "프레임 자 + 즉사(P4-2 이사처 · ②)",
                "╭──────────────╮\n│ Claude Code  │\n╰──────────────╯\n bye\nuser@mac ~ %",
                false,
            ),
            ("실측 정상 배너(Windows WIN-2)", HEALTHY_BANNER, true),
            ("살아있는 TUI(위젯 문면)", fixtures::LIVE_TUI_AT_PROMPT, false),
            // ★M6 회귀 방어 행(2026-08-24) — **관문 위젯 푸터는 렌더 증거가 아니다.**
            //   M6 이 `TUI_RENDER_MARKS` 를 `["for shortcuts"]` 로 줄이면서 이 표에서 축 ②를
            //   태우는 픽스처가 `LIVE_TUI_AT_PROMPT`(=`? for shortcuts`) 하나만 남았고,
            //   그 결과 **누가 관문 위젯 서명을 코퍼스에 되돌려도 이 검체는 적색이 나지 않았다**
            //   (M6 의 회귀 방어가 CLI 쪽 `bare_shell_predicate_separates_a_live_tui_from_a_dead_shell`
            //   의 관문 푸터 항 하나에만 걸린 **단일 방어선**이었다).
            //   ★화면은 문면 SOT 픽스처에 꼬리 캐럿만 이어 붙여 만든다 — 관문 needle 을 이
            //   파일에 **사본으로 박지 않는다**(그 사본 금지는 H-READY-13 ⓑ 가 집행한다).
            (
                "관문 화면 + 꼬리 `❯`(M6 회귀 방어)",
                gate_screen_at_caret.as_str(),
                true,
            ),
        ] {
            // 전제 ⓐ — 꼬리가 셸 프롬프트다(아니면 `bare_shell` 은 무조건 false 라 잴 것이 없다).
            let tail = screen
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim_end())
                .unwrap_or("");
            assert!(
                tail.ends_with(['%', '$', '#', '❯']),
                "{label}: 재유도 전제 붕괴 — 꼬리가 셸 프롬프트가 아니다({tail:?})"
            );
            // 전제 ⓑ — 사망 문면이 없다(있으면 OR 축이 먼저 참을 낸다). CLI 는 꼬리
            //   `BARE_SHELL_DEATH_TAIL_LINES` 줄만 보지만 여기서는 **화면 전량**을 본다 —
            //   상위 집합이라 "전량에 없으면 꼬리에도 없다" 가 항상 성립한다(안전 방향).
            let flat = first_run_gates::flatten(screen);
            for phrase in [
                "commandnotfound",
                "notfoundinPATH",
                "Nosuchfileordirectory",
                "isnotrecognizedasthenameofacmdlet",
                "isnotrecognizedasaninternalorexternalcommand",
            ] {
                assert!(
                    !flat.contains(phrase),
                    "{label}: 재유도 전제 붕괴 — 사망 문면 축({phrase})이 개입한다"
                );
            }

            let run = max_frame_run(screen);
            let marked = marks
                .iter()
                .any(|m| flat.contains(&first_run_gates::flatten(m)));
            let rederived = !(run >= run_min || marked);
            assert_eq!(crate::terminal_screen::screen_is_bare_shell_on(screen, false), rederived,
                "shared predicate disagrees with the independently measured fixture: {label}");
            assert_eq!(
                rederived, stamped,
                "{label}: 검체가 손으로 박은 bare_shell={stamped} 인데 CLI 축에서 재유도하면 \
                 {rederived} 다(최대 연속 런 {run} vs 하한 {run_min} · 위젯 문면 {marked}) — \
                 검체가 낡았거나 CLI 술어의 축이 바뀌었다"
            );
        }

        // ── ★계측 타당성(in-band) — M6 회귀 방어 행이 **실제로 적색을 낼 수 있는가** ──
        //   위 표의 마지막 행은 "코퍼스에 관문 위젯 서명이 되돌아오면 적색"일 때만 방어선이다.
        //   그 경계가 살아 있다는 것을 여기서 직접 잰다(주장이 아니라 측정):
        //     ⓐ 그 행의 판정을 가르는 축이 **위젯 문면 하나뿐**이다(프레임 축은 개입하지 않는다).
        //     ⓑ 지금 코퍼스로는 어떤 마크도 걸리지 않는다 → 재유도 `true` = 손으로 박은 값.
        //     ⓒ 되돌림 후보 두 문면은 그 화면에 **실재한다** → 코퍼스에 하나라도 되돌아오면
        //        `marked=true` → 재유도 `false` → 위 `assert_eq!` 가 즉시 적색.
        //   ⓒ 가 없으면 "되돌려도 안 걸리는" 무력한 핀을 세운 것이고, 그것이 곧 이 캠페인이
        //   반복해서 밟은 함정(있다고 믿는 방어가 없는 것보다 위험하다)이다.
        let gate_flat = first_run_gates::flatten(&gate_screen_at_caret);
        assert!(
            max_frame_run(&gate_screen_at_caret) < run_min,
            "M6 회귀 방어 행이 프레임 축으로 먼저 걸린다 — 위젯 문면 축을 재지 못한다(핀 무효)"
        );
        assert!(
            !marks
                .iter()
                .any(|m| gate_flat.contains(&first_run_gates::flatten(m))),
            "관문 위젯 서명이 이미 코퍼스에 있다 — M6 이 되돌아간 상태다(marks={marks:?})"
        );
        for restored in ["Enter to confirm", "Esc to cancel"] {
            assert!(
                gate_flat.contains(&first_run_gates::flatten(restored)),
                "계측 무효: 되돌림 후보({restored})가 이 화면에 없다 — 코퍼스가 되돌아와도 \
                 이 핀은 적색을 내지 못한다"
            );
        }
    }

    /// ★P4-7 — 관문 축의 **생애 창**. 재주입 경로에서 *이미 지나간* 관문이 pack-update 재주입을
    /// 영구 거부하지 못하게 한다. **부트 경로의 관문 판정은 한 톨도 약해지지 않는다.**
    #[test]
    fn reinject_gate_axis_has_a_lifetime_window_while_boot_stays_constant_open() {
        let gates = first_run_gates::builtin();
        // 살아 있는 노드의 scrollback 꼬리: 부트 때 **통과한** 신기능 안내가 역사로 남아 있고,
        // 그 뒤에 작업 로그와 **현재 입력 프롬프트**가 있다.
        let tail = format!(
            "{}[boot] worker=claude surface=7 rc=0\n작업 로그\n❯ \n",
            fixtures::FEATURE_FULLSCREEN
        );

        // ── 재주입: 창이 닫힌다 → 종전의 영구 미주입이 풀린다.
        let mut r = obs(&tail, "", &gates);
        r.site = Site::Reinject;
        r.tail_is_shell_prompt = None;
        r.bare_shell = None;
        assert_eq!(
            judge(&r),
            Verdict::Ready {
                evidence: Evidence::MarkerTail
            },
            "이미 지나간 관문이 재주입을 영구 거부한다(P4-7)"
        );

        // ── 부트: 같은 화면이라도 **반드시 잡는다**(창이 상수로 열려 있다).
        let mut b = obs(&tail, "", &gates);
        b.agent_alive = Some(true);
        match judge(&b) {
            Verdict::GateHeld { ref gate_id, .. } => {
                assert_eq!(gate_id.as_str(), "feature-announce-fullscreen")
            }
            other => panic!("부트 경로의 관문 판정이 약해졌다(P4-7 수리가 반경을 넘었다): {other:?}"),
        }

        // ── 재주입이라도 **떠 있는** 관문은 여전히 잡는다(창은 증명될 때만 닫힌다).
        let mut live = obs(fixtures::FEATURE_FULLSCREEN, "", &gates);
        live.site = Site::Reinject;
        live.tail_is_shell_prompt = None;
        live.bare_shell = None;
        assert!(
            !judge(&live).is_ready(),
            "떠 있는 관문에서 창이 닫혔다 — 관문 창에 재주입하는 U-13 결함이 되돌아온다"
        );
    }

    /// 실측 관문 화면에서 **커서만** 옮긴 화면을 만든다 — 문면은 한 글자도 바꾸지 않는다.
    ///
    /// ★새 픽스처를 손으로 지어내지 않는 이유: 지어낸 화면은 "그 화면이 실재하는가" 를 다시
    ///   증명해야 한다. 여기서 시험하려는 사실은 **커서 위치 하나**이므로, 실측 전사본에서
    ///   선택 커서(`❯`)만 옮기면 그 축만 정확히 갈린다(나머지는 전부 동일).
    fn with_cursor_on(screen: &str, item: u8) -> String {
        let want = format!("{item}.");
        let mut out: String = screen
            .lines()
            .map(|l| {
                let bare = l.trim_start_matches(['❯', ' ']);
                if bare.starts_with(&want) {
                    format!("❯ {bare}")
                } else if l.starts_with('❯') {
                    format!("  {bare}")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        out.push('\n');
        out
    }

    /// ★★P4-11 — 생애 창이 **커서 위치**를 '관문이 지나갔다' 로 오독하지 않는다.
    ///
    /// 첫 판(P4-7)의 축은 "마커가 관문 블록 문면의 끝보다 뒤인가" 하나였다. `theme` 의 위젯
    /// 서명은 선택지 **1·2** 뿐이고 `login-method` 도 그렇다 — 그래서 사람이 커서를 3번째
    /// 항목에 두면 마커가 위젯 문면 뒤에 오고, **떠 있는 관문**이 '지나갔다'로 읽혀 재주입 창이
    /// 열렸다(U-13 결함의 부분 재개봉 · 관문 창에 키가 나간다).
    ///
    /// ★`Site::Boot` 는 이 검체에서도 **상수로 열려 있어야** 한다(창은 재주입 경로에만 있다).
    #[test]
    fn cursor_on_a_later_item_is_not_read_as_a_passed_gate() {
        let gates = first_run_gates::builtin();
        // 실측형 관문 화면 — 선택지가 3개 이상이고 위젯 서명은 1·2 번째 항목뿐인 둘.
        for (gid, base, item) in [
            ("theme", fixtures::THEME, 3u8),
            ("login-method", fixtures::LOGIN_METHOD, 3u8),
        ] {
            let screen = with_cursor_on(base, item);
            // ⓐ 커서만 옮겼을 뿐 **같은 관문**이다(계측 타당성 — 화면이 달라졌으면 서사가 무효).
            let g = first_run_gates::identify(&gates, &screen)
                .unwrap_or_else(|| panic!("{gid}: 커서를 옮겼더니 관문 식별이 깨졌다 — 이 검체는 \
                                           커서 축만 갈라야 한다:\n{screen}"));
            assert_eq!(g.id, gid, "{gid}: 커서 이동이 다른 관문으로 읽혔다");
            assert!(
                screen.contains(&format!("❯ {item}.")),
                "{gid}: 커서가 {item}번째 항목으로 옮겨지지 않았다(도우미 파손):\n{screen}"
            );

            // ⓑ ★창이 닫히지 않는다 — 관문은 지금 **떠 있다**.
            assert!(
                !gate_block_left_behind(g, &screen, Some("❯")),
                "{gid}: 커서가 {item}번째 항목에 있다는 이유로 '관문이 지나갔다'로 읽혔다 — \
                 떠 있는 관문에 재주입이 열린다(U-13 부분 재개봉):\n{screen}"
            );

            // ⓒ 그래서 재주입 경로에서도 ready 가 아니다(판정 경로 전체로 확인).
            let mut r = obs(&screen, "", &gates);
            r.site = Site::Reinject;
            r.tail_is_shell_prompt = None;
            r.bare_shell = None;
            assert!(
                !judge(&r).is_ready(),
                "{gid}: 떠 있는 관문 화면이 재주입 ready 로 읽혔다"
            );

            // ⓓ 부트 경로는 한 톨도 약해지지 않았다(창이 상수로 열려 있다).
            let mut b = obs(&screen, "", &gates);
            b.agent_alive = Some(true);
            match judge(&b) {
                Verdict::GateHeld { ref gate_id, .. } => assert_eq!(gate_id.as_str(), gid),
                other => panic!("{gid}: 부트 경로의 관문 판정이 약해졌다: {other:?}"),
            }
        }

        // ★대조군 — 같은 화면을 **실제로 통과한** 뒤(뒤에 로그 + 대기 프롬프트)에는 창이 닫힌다.
        //   이 대조가 없으면 위 초록은 "창이 아예 안 열린다" 는 퇴화로도 설명된다.
        let passed = format!("{}\n작업 로그\n❯ \n", with_cursor_on(fixtures::THEME, 3));
        let g = gates.iter().find(|g| g.id == "theme").unwrap();
        assert!(
            gate_block_left_behind(g, &passed, Some("❯")),
            "지나간 관문에서도 창이 닫히지 않는다 — 생애 창이 통째로 죽었다(영구 미주입 복귀)"
        );
    }

    /// ★(0.14.39 라운드4 · 부트체인 blocking/major) 관문 문면을 전사한 라이브 그리드의 생애 창.
    /// `src/readiness.rs:466` 의 관문 축 ①은 마커 뒤 **화면 전체**가 비어야 닫히는데,
    /// 라이브 2.1.261 은 빈 composer 아래에도 괘선·상태줄을 그린다. 같은 결함을 명시한
    /// `src/readiness.rs:1281-1305` 의 모달 축은 `:1350` 의 줄 단위 축 ①' 로 옮겼다.
    /// 관문 축만 남으면 전사된 needle 이 영구 전경으로 남아 ANCHOR ② 무clear 를 만든다.
    #[test]
    fn gate_block_left_behind_closes_on_a_live_grid_waiting_prompt() {
        const LIVE_GRID_TAIL: &str = "────────────────────────────────────────────────────────────\n\
            ❯ \n\
            ────────────────────────────────────────────────────────────\n\
            \x20 Opus 5 · CTX 12% · 5h 34% · 7d 56%                      /rc\n";
        let transcribed_gate_needle_over_live_grid = format!(
            "리뷰 결과: 관문 화면을 본문으로 전사한다.\n{}\n{LIVE_GRID_TAIL}",
            fixtures::THEME
        );
        let transcribed_cat_gate_corpus_over_live_grid =
            format!("{}\n{LIVE_GRID_TAIL}", fixtures::CAT_GATE_CORPUS_SOURCE);
        let gates = first_run_gates::builtin();
        let markers = ["❯".to_string()];
        let mut failures = Vec::new();

        // 음성 대조군: needle 은 코퍼스 정본에서 가져오며, 관문 식별 자체는 여전히 성립한다.
        for (name, screen) in [
            ("TRANSCRIBED_GATE_NEEDLE_OVER_LIVE_GRID", &transcribed_gate_needle_over_live_grid),
            ("TRANSCRIBED_CAT_GATE_CORPUS_OVER_LIVE_GRID", &transcribed_cat_gate_corpus_over_live_grid),
        ] {
            assert!(
                first_run_gates::identify(&gates, screen).is_some(),
                "{name}: 관문 식별 전제 소실 — ANCHOR ② 무clear 검체가 무효다"
            );
            if !gate_or_modal_present(screen, &gates, &markers) {
                failures.push(format!("{name}: 원시 관문 술어가 꺼졌다 — ANCHOR ② 무clear 수리가 부트 창을 바꾸면 안 된다"));
            }
            if gate_or_modal_foreground(screen, &gates, &markers) {
                failures.push(format!("{name}: 건강한 빈 composer 아래의 괘선·상태줄 때문에 관문 창이 닫히지 않는다 — ANCHOR ② 무clear"));
            }
            // 마커 미정의는 건강한 꼬리가 있어도 판정 불가다. 창을 임의로 닫으면 안 된다.
            if !gate_or_modal_foreground(screen, &gates, &[]) {
                failures.push(format!("{name}: 마커 미정의인데 관문 창이 닫혔다 — ANCHOR ② 무clear 수리의 fail-closed 회귀"));
            }
        }

        // 양성 대조군: 실제 관문과 건강한 composer 가 없는 코퍼스 cat 원본은 계속 전경이다.
        for (name, screen) in [
            ("THEME", fixtures::THEME),
            ("LOGIN_METHOD", fixtures::LOGIN_METHOD),
            ("OAUTH_CODE", fixtures::OAUTH_CODE),
            ("FOLDER_TRUST", fixtures::FOLDER_TRUST),
            ("FEATURE_FULLSCREEN", fixtures::FEATURE_FULLSCREEN),
            ("CAT_GATE_CORPUS_SOURCE", fixtures::CAT_GATE_CORPUS_SOURCE),
        ] {
            assert!(
                first_run_gates::identify(&gates, screen).is_some(),
                "{name}: 관문 식별 전제 소실 — ANCHOR ② 무clear 회귀 핀이 무효다"
            );
            if !gate_or_modal_foreground(screen, &gates, &markers) {
                failures.push(format!("{name}: 전경 관문 창이 닫혔다 — ANCHOR ② 무clear 수리 중 살아 있는 관문에 clear 가 열린다"));
            }
            if !gate_or_modal_present(screen, &gates, &markers) {
                failures.push(format!("{name}: 원시 관문 술어가 꺼졌다 — ANCHOR ② 무clear 수리 중 부트 관문 보호가 사라진다"));
            }
        }

        // 마커 부재도 판정 불가다. 선택 커서만 지우고 needle·위젯 문면은 그대로 남긴다.
        let marker_absent = fixtures::THEME.replace('❯', "");
        assert!(
            first_run_gates::identify(&gates, &marker_absent).is_some(),
            "마커 부재 화면의 관문 식별 전제 소실 — ANCHOR ② 무clear 검체가 무효다"
        );
        if !gate_or_modal_foreground(&marker_absent, &gates, &markers) {
            failures.push("마커 부재인데 관문 창이 닫혔다 — ANCHOR ② 무clear 수리의 fail-closed 회귀".to_string());
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// ★(0.14.39 라운드4 · 데몬 재주입 파급) `src/readiness.rs:430-431` 의 `Site` 분기 핀.
    /// 관문 축 ①(`:466-482`)이 모달 축(`:1281-1305`)과 같은 줄 단위 창으로 이사하면 데몬 `judge` 의
    /// 재주입도 함께 풀린다. 살아 있는 관문은 계속 보류하고, 부트는 두 프레임 모두 종전대로 보류한다.
    #[test]
    fn judge_reinject_gate_axis_follows_the_line_level_window() {
        let gates = first_run_gates::builtin();
        for (gid, live) in [
            ("theme", fixtures::THEME),
            ("login-method", fixtures::LOGIN_METHOD),
            ("oauth-code", fixtures::OAUTH_CODE),
            ("folder-trust", fixtures::FOLDER_TRUST),
            ("feature-announce-fullscreen", fixtures::FEATURE_FULLSCREEN),
        ] {
            let transcribed = format!(
                "리뷰 결과: 관문 화면을 본문으로 전사한다.\n{live}\n\
                 ────────────────────────────────────────────────────────────\n\
                 ❯ \n\
                 ────────────────────────────────────────────────────────────\n\
                 \x20 Opus 5 · CTX 12% · 5h 34% · 7d 56%                      /rc\n"
            );
            for (name, screen) in [("전사된 관문", transcribed.as_str()), ("살아 있는 관문", live)] {
                let gate = first_run_gates::identify(&gates, screen)
                    .unwrap_or_else(|| panic!("{gid}/{name}: 관문 식별 전제 소실 — 검체가 무효다"));
                assert_eq!(gate.id, gid, "{gid}/{name}: 다른 관문으로 읽혔다");
                assert!(
                    held_as(&judge(&boot_all_open(screen, &gates)), gid),
                    "{gid}/{name}: 부트의 상수 개방 창이 바뀌었다 — 관문 보류가 사라진다"
                );
            }

            let mut history = obs(&transcribed, "", &gates);
            history.site = Site::Reinject;
            history.tail_is_shell_prompt = None;
            history.bare_shell = None;
            assert!(
                !matches!(judge(&history), Verdict::GateHeld { .. }),
                "{gid}: 빈 composer 아래 괘선·상태줄 때문에 데몬 재주입 관문 창이 닫히지 않는다"
            );

            let mut foreground = obs(live, "", &gates);
            foreground.site = Site::Reinject;
            foreground.tail_is_shell_prompt = None;
            foreground.bare_shell = None;
            assert!(
                held_as(&judge(&foreground), gid),
                "{gid}: 선택 커서 행의 라벨이 있는데 재주입 관문 보류가 사라졌다"
            );
        }
    }

    /// 생애 창 술어 자체의 진리표 — **판정 불가는 창을 닫지 않는다**(fail-closed).
    #[test]
    fn gate_lifetime_window_is_fail_closed_on_every_unmeasurable_axis() {
        let gates = first_run_gates::builtin();
        let g = gates
            .iter()
            .find(|g| g.id == "feature-announce-fullscreen")
            .unwrap();
        let passed = format!("{}\n작업 로그\n❯ \n", fixtures::FEATURE_FULLSCREEN);

        // 마커가 관문 블록 **뒤**에 다시 나온다 = 지나갔다.
        assert!(gate_block_left_behind(g, &passed, Some("❯")));
        // 관문이 **떠 있는** 화면(마커는 블록 안의 선택 커서다) = 지나가지 않았다.
        assert!(!gate_block_left_behind(
            g,
            fixtures::FEATURE_FULLSCREEN,
            Some("❯")
        ));
        // 마커 미정의(codex 등) · 빈 마커 · 화면에 마커 없음 — 전부 창을 닫지 않는다.
        assert!(!gate_block_left_behind(g, &passed, None));
        assert!(!gate_block_left_behind(g, &passed, Some("")));
        assert!(!gate_block_left_behind(
            g,
            fixtures::FEATURE_FULLSCREEN,
            Some("§없는마커§")
        ));
        // 실측 관문 6화면 전부에서 창은 닫히지 않는다(재주입 보호가 통째로 사라지지 않았다).
        for &(id, screen) in GATE_SCREENS {
            let gate = first_run_gates::identify(&gates, screen).expect("관문 식별");
            assert!(
                !gate_block_left_behind(gate, screen, Some("❯")),
                "{id}: 떠 있는 관문에서 생애 창이 닫혔다"
            );
        }
    }

    #[test]
    fn dead_shell_is_not_ready() {
        let gates = first_run_gates::builtin();
        // 에이전트가 조용히 즉시 종료 — 화면에 남은 것은 셸 프롬프트뿐이고 델타에 마커가 없다.
        let mut o = obs("user@mac ~ %\n", "", &gates);
        o.agent_alive = Some(false);
        o.tail_is_shell_prompt = Some(true);
        o.bare_shell = Some(true);
        o.time_fallback_reached = true;
        assert_eq!(judge(&o), Verdict::NotYet);
        // 마커 미정의 어댑터도 같다 — 시간이 지났다는 사실만으로는 통과하지 못한다.
        o.marker = None;
        assert_eq!(judge(&o), Verdict::NotYet);
    }

    // ── ③ 증거 사다리 ──────────────────────────────────────────────────────
    #[test]
    fn valve_needs_kernel_fact_and_tail_and_precedes_marker() {
        let gates: Vec<Gate> = Vec::new();
        let mut o = obs("아무 화면\n", "", &gates);
        o.agent_alive = Some(true);
        o.time_fallback_reached = true; // (0.14.31 · H-1 입력 보정) 밸브 창 — 축은 커널 사실·맨 셸
        o.idle_quiet = Some(true);
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve });
        // ★핀 이사(P3-0): 밸브의 AND 항은 '꼬리 술어'가 아니라 **맨 셸 판별**이다.
        //   화면이 맨 셸이면 밸브는 발화하지 않는다(래퍼만 살아있는 사망 은폐 — P1-1).
        o.bare_shell = Some(true);
        assert_eq!(judge(&o), Verdict::NotYet);
        // 미관측도 밸브를 열지 않는다(부재 ≠ '맨 셸 아님').
        o.bare_shell = None;
        assert_eq!(judge(&o), Verdict::NotYet);
        // ★그리고 **꼬리 술어 단독은 더 이상 밸브를 닫지 않는다**(P3-0 수리의 본체):
        //   살아있는 TUI 의 입력 프롬프트가 곧 `❯` 라 꼬리가 일상적으로 셸 프롬프트로 읽힌다.
        o.bare_shell = Some(false);
        o.tail_is_shell_prompt = Some(true);
        assert_eq!(
            judge(&o),
            Verdict::Ready { evidence: Evidence::Valve },
            "꼬리 술어가 다시 밸브의 AND 항이 됐다 — 건강 pane 에서 밸브 상시 차단(P3-0 회귀)"
        );
        o.tail_is_shell_prompt = None;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve });
        // 커널 사실이 판정 불가면 밸브는 열리지 않는다(그 보류의 귀결은 U-11 의 GatePending 이다).
        o.agent_alive = None;
        o.tail_is_shell_prompt = Some(false);
        assert_eq!(judge(&o), Verdict::NotYet);
        // 밸브가 마커보다 앞이다 — 둘 다 성립하면 근거는 밸브로 보고된다.
        let mut o2 = obs("x\n", "❯", &gates);
        o2.agent_alive = Some(true);
        o2.time_fallback_reached = true; // (H-1 입력 보정) 밸브 창
        o2.idle_quiet = Some(true);
        assert_eq!(judge(&o2), Verdict::Ready { evidence: Evidence::Valve });
    }

    #[test]
    fn marker_screen_fallback_requires_time_and_tail() {
        let gates: Vec<Gate> = Vec::new();
        let mut o = obs("...\n❯ ready\n", "", &gates);
        o.agent_alive = Some(false); // 밸브 차단 — 마커 축만 본다
        assert_eq!(judge(&o), Verdict::NotYet, "시간 폴백 전에는 화면 폴백이 없다");
        o.time_fallback_reached = true;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::MarkerScreen });
        o.tail_is_shell_prompt = Some(true);
        assert_eq!(judge(&o), Verdict::NotYet, "꼬리가 셸 프롬프트면 화면 폴백 금지");
    }

    #[test]
    fn empty_marker_is_treated_as_undefined() {
        let gates: Vec<Gate> = Vec::new();
        let mut o = obs("아무 화면\n", "", &gates);
        o.agent_alive = Some(false);
        o.marker = Some("");
        assert_eq!(judge(&o), Verdict::NotYet, "빈 마커가 즉시 ready 를 만들면 안 된다");
        o.time_fallback_reached = true;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::TimeFallback });
    }

    // ── ④ 두 번째 소비처(adapter_ready)도 같은 술어를 경유한다 ──────────────
    #[test]
    fn reinject_site_keeps_legacy_semantics_but_gains_gate_and() {
        let gates = first_run_gates::builtin();
        let mut o = obs("작업 로그\n❯ \n", "", &gates);
        o.site = Site::Reinject;
        o.tail_is_shell_prompt = None; // 재주입 경로는 이 축을 관측하지 않는다
        o.bare_shell = None;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::MarkerTail });

        // 마커 어댑터인데 꼬리에 마커가 없으면 idle 폴백으로 흐르지 않는다(종전 의미 보존).
        let mut o2 = obs("작업 로그\n", "", &gates);
        o2.site = Site::Reinject;
        o2.tail_is_shell_prompt = None;
        o2.bare_shell = None;
        o2.idle_quiet = Some(true);
        assert_eq!(judge(&o2), Verdict::NotYet);

        // 마커 미정의 어댑터는 idle+quiet 로 통과.
        o2.marker = None;
        assert_eq!(judge(&o2), Verdict::Ready { evidence: Evidence::IdleQuiet });
        o2.idle_quiet = Some(false);
        assert_eq!(judge(&o2), Verdict::NotYet);

        // ★핵심: 관문 화면에 앉은 노드에는 재주입도 하지 않는다(두 번째 소비처가 눈멀지 않는다).
        for &(id, screen) in GATE_SCREENS {
            let mut g = obs(screen, "", &gates);
            g.site = Site::Reinject;
            g.tail_is_shell_prompt = None;
            g.bare_shell = None;
            g.idle_quiet = Some(true);
            assert!(
                !judge(&g).is_ready(),
                "재주입 경로가 관문 화면 {id} 를 ready 로 봤다 — adapter_ready 가 눈먼 채 남았다"
            );
        }
    }

    // ── ⑤ 롤백 스위치 진리표 ────────────────────────────────────────────────
    #[test]
    fn rollback_switch_is_strict_and_single_axis() {
        assert!(legacy_v1_from(Some("1")));
        for raw in [None, Some(""), Some("0"), Some("true"), Some("yes"), Some("on"), Some(" 1")] {
            assert!(
                !legacy_v1_from(raw),
                "느슨한 truthy({raw:?})가 안전장치를 뒤집었다 — 형제 게이트와 같은 엄격 비교여야 한다"
            );
        }
        // 스위치가 끄는 것은 **관문 AND 항 하나**다(양성 증거 사다리는 그대로).
        let gates = first_run_gates::builtin();
        let mut o = obs(fixtures::FOLDER_TRUST, fixtures::FOLDER_TRUST, &gates);
        o.agent_alive = Some(true);
        assert!(matches!(judge(&o), Verdict::GateHeld { .. }));
        o.legacy_v1 = true;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve });
    }

    // ── ⑥ 관문이 있어도 '왜 ready 로 보였는지'가 진단에 남는다 ──────────────
    #[test]
    fn gate_held_reports_the_vetoed_evidence_and_human_only() {
        let gates = first_run_gates::builtin();
        let mut o = obs(fixtures::LOGIN_METHOD, fixtures::LOGIN_METHOD, &gates);
        o.agent_alive = Some(true);
        o.time_fallback_reached = true; // (0.14.31 · H-1 입력 보정) 밸브 창 — vetoed 가 밸브여야 한다
        o.idle_quiet = Some(true);
        match judge(&o) {
            Verdict::GateHeld { gate_id, human_only, vetoed, .. } => {
                assert_eq!(gate_id, "login-method");
                assert!(human_only, "로그인 관문은 사람만 통과시킬 수 있다(실측)");
                assert_eq!(vetoed, Some(Evidence::Valve));
            }
            other => panic!("{other:?}"),
        }
    }

    // ── ⑦ ★순서 핀: U-11 의 GatePending 분기가 실재해야 이 단위가 성립한다 ──
    /// 이 단위는 판정을 **엄격하게** 만든다. 그 엄격화가 안전한 것은 오직 미충족의 귀결이
    /// `close` 가 아니라 `GatePending`(좌석 보존)일 때뿐이다. U-11 이 아직 착지하지 않았는데
    /// 이 파일만 들어오면 **엄격해진 판정이 곧 좌석 파괴**가 된다 — 그 순서를 사람 규율이 아니라
    /// 코드가 강제한다.
    #[test]
    fn u11_gate_pending_branch_exists() {
        let cli = include_str!("bin/cys.rs");
        for anchor in [
            "enum BootVerdict",
            "GatePending { gate: String, tail: String }",
            "fn readiness_timeout_verdict(",
            "fn boot_verdict_effective(",
            "fn mark_gate_pending(",
        ] {
            assert!(
                cli.contains(anchor),
                "U-11(보류 귀결)이 착지하지 않았다 — 앵커 부재: {anchor}. 이 단위(엄격화)를 \
                 먼저 넣으면 미충족이 그대로 close 로 흘러 살아있는 좌석을 죽인다"
            );
        }
        // 보류가 실제로 '닫지 않는' 귀결인지도 본다: close 는 LaunchFailed 아크에만 있어야 한다.
        let i = cli
            .find("Ok(BootVerdict::GatePending { gate, tail }) => {")
            .expect("launch 호출부의 보류 분기");
        // 문자 경계 안전 슬라이스 — 본문이 한글이라 바이트 인덱스로 자르면 패닉한다.
        let arm: String = cli[i..].chars().take(400).collect();
        assert!(
            !arm.contains("surface.close"),
            "보류 분기가 좌석을 닫는다 — 치명위험 ④(전 pane 사망) 방향"
        );
    }

    // ═══════════════════════════════════════════════════════════════════════
    // ★(0.14.31 · WP-1 H-1) 공통 모달 거부 · 밸브 창 — 반례 배터리
    //
    //   픽스처는 **U-12 정본을 변형해** 만든다(잘림·접힘·CRLF·패딩). 관문 needle 을 여기에
    //   문자열로 적으면 문면의 진실원천이 둘이 된다(H-READY-13 ⓑ 적색) — 그래서 변형 도우미만 둔다.
    // ═══════════════════════════════════════════════════════════════════════

    /// 화면의 **아래** n 줄만 남긴다 — 잘린 관문(pane 높이에 질문 줄이 위로 밀려 나간 렌더).
    fn clip_tail(screen: &str, n: usize) -> String {
        let lines: Vec<&str> = screen.lines().collect();
        let start = lines.len().saturating_sub(n);
        let mut out = lines[start..].join("\n");
        out.push('\n');
        out
    }

    fn drop_lines_containing(screen: &str, needle: &str) -> String {
        let mut out = screen
            .lines()
            .filter(|l| !l.contains(needle))
            .collect::<Vec<_>>()
            .join("\n");
        out.push('\n');
        out
    }

    /// ConPTY 가 그리드를 전사할 때의 두 형상 — CRLF 줄끝 · 콘솔 폭까지 우측 공백 패딩.
    fn crlf(s: &str) -> String {
        s.replace('\n', "\r\n")
    }
    fn pad_cols(s: &str, w: usize) -> String {
        let mut out = String::new();
        for l in s.lines() {
            let n = l.chars().count();
            out.push_str(l);
            out.push_str(&" ".repeat(w.saturating_sub(n)));
            out.push('\n');
        }
        out
    }

    /// 부트 관측 — **모든 양성 증거가 열린** 상태(커널 생존 · 맨 셸 아님 · 예산 소진 · 출력 정적 ·
    /// 델타 = 화면). 이 위에서 보류가 나면 그것은 오직 관문/모달 축의 일이다.
    fn boot_all_open<'a>(screen: &'a str, gates: &'a [Gate]) -> Observed<'a> {
        let mut o = obs(screen, screen, gates);
        o.agent_alive = Some(true);
        o.bare_shell = Some(false);
        o.tail_is_shell_prompt = Some(false);
        o.time_fallback_reached = true;
        o.idle_quiet = Some(true);
        o
    }

    fn held_as(v: &Verdict, id: &str) -> bool {
        matches!(v, Verdict::GateHeld { gate_id, .. } if gate_id == id)
    }

    // ═══════════════════════════════════════════════════════════════════════
    // ★(0.14.31 · 리뷰 R5) codex(gpt-6-astra) 위임 산출 — **전행 검토 후 채택**.
    //   수정 1건: `❯ 2.` 의 기대 규칙을 ⓓ(`cursor-on-numbered-item`)로 정정(위 주석 참조).
    //   그 밖은 무수정. 문면 리터럴 사본 0(라벨은 `MODAL_CHOICE_LABELS` 에서 잘라 조립한다).
    // ═══════════════════════════════════════════════════════════════════════

    /// 잘린 선택기와 번호 없는 완전 라벨이 네 양성 증거 모두를 보류하는지 잰다.
    /// 새 규칙의 실제 검출과 거부된 증거 종류를 함께 고정해 다른 규칙에 기대는 공허한 통과를 막는다.
    #[test]
    fn r5_clipped_choices_hold_each_positive_evidence() {
        let gates = first_run_gates::builtin();
        let exit = MODAL_CHOICE_LABELS[2];
        let accept = MODAL_CHOICE_LABELS[1];
        if exit != MODAL_EXIT_LABEL || exit.chars().count() != 8 || accept.chars().count() != 13 {
            panic!("전제 붕괴: 종료/수락 라벨의 위치 또는 절단 길이가 달라졌다");
        }
        let cut: String = exit.chars().take(7).collect();
        let cases = [
            ("exit-cut", format!("❯ {cut}"), "clipped-choice-row", true),
            ("exit-comma", format!("❯ {}", exit.chars().take(3).collect::<String>()), "clipped-choice-row", true),
            ("exit-two-chars", format!("❯ {}", exit.chars().take(2).collect::<String>()), "clipped-choice-row", true),
            ("exit-one-char", format!("❯ {}", exit.chars().take(1).collect::<String>()), "clipped-choice-row", true),
            ("number-only", "❯ 2".to_owned(), "clipped-choice-row", true),
            // `❯ 2.` 는 **종전 규칙 ⓓ**(`cursor-on-numbered-item`)가 이미 잡는다 — 새 규칙이 아니라도
            // 보류 요구는 충족된다(엄격 파서가 번호로 읽어 라벨 시작이 화면 끝이 되기 때문). 검사 대상은
            // "이 화면이 보류되는가" 이므로 기대 규칙을 그 자리로 정정한다(리뷰: 전행 검토).
            ("number-dot-only", "❯ 2.".to_owned(), "cursor-on-numbered-item", true),
            ("number-no-space", format!("❯ 2.{cut}"), "clipped-choice-row", true),
            ("number-space", format!("❯ 2. {cut}"), "clipped-choice-row", false),
            ("try-complete", format!("❯ {}", MODAL_CHOICE_LABELS[3]), "cursor-on-choice-label", true),
            ("defer-complete", format!("❯ {}", MODAL_CHOICE_LABELS[4]), "cursor-on-choice-label", true),
            ("accept-cut", format!("❯ {}", accept.chars().take(11).collect::<String>()), "clipped-choice-row", true),
            ("exit-next-line", format!("❯\n  {cut}"), "clipped-choice-row", true),
        ];
        for (name, base, expected_kind, only_new_rule) in cases {
            // CRLF 판본은 단일 행에도 실제 줄끝을 추가해 LF 검체와 바이트가 다르게 한다.
            for (render, screen) in [("raw", base.clone()), ("crlf", crlf(&format!("{base}\n")))] {
                if first_run_gates::identify(&gates, &screen).is_some() {
                    panic!("전제 붕괴: {name}/{render}를 코퍼스가 식별하여 미등재 모달 축을 잴 수 없다");
                }
                let sig = modal_signature(&screen)
                    .unwrap_or_else(|| panic!("{name}/{render}: 선택기 서명 누락: {screen:?}"));
                assert!(sig.kinds.contains(&expected_kind), "{name}/{render}: 새 규칙 누락: {:?}", sig.kinds);
                if only_new_rule {
                    assert_eq!(sig.kinds, vec![expected_kind], "{name}/{render}: 단독 규칙 계측");
                }
                assert!(!sig.cursor_on_exit, "{name}/{render}: 종료 전문 없는 커서가 종료 축을 오염시켰다");

                let mut valve = boot_all_open(&screen, &gates);
                valve.delta = "";
                valve.marker = None;
                let mut delta = obs(&screen, &screen, &gates);
                delta.agent_alive = Some(false);
                let mut marker_screen = obs(&screen, "", &gates);
                marker_screen.agent_alive = Some(false);
                marker_screen.time_fallback_reached = true;
                let mut time = marker_screen.clone();
                time.marker = None;
                for (o, expected_evidence) in [
                    (valve, Evidence::Valve),
                    (delta, Evidence::MarkerDelta),
                    (marker_screen, Evidence::MarkerScreen),
                    (time, Evidence::TimeFallback),
                ] {
                    if positive_evidence(&o) != Some(expected_evidence) {
                        panic!("전제 붕괴: {name}/{render}: {expected_evidence:?} 증거가 열리지 않았다");
                    }
                    match judge(&o) {
                        Verdict::GateHeld { gate_id, vetoed, .. } => {
                            assert_eq!(gate_id, MODAL_UNKNOWN_ID, "{name}/{render}/{expected_evidence:?}");
                            assert_eq!(vetoed, Some(expected_evidence), "{name}/{render}: 거부된 증거");
                        }
                        other => panic!("{name}/{render}/{expected_evidence:?}: 미등재 모달 보류 대신 {other:?}"),
                    }
                }
            }
        }
    }

    /// 빈 입력창·정상 실측 화면·셸 이력은 선택기 거부로 가용성을 잃으면 안 된다.
    /// 특히 접힌 확인 에코와 숫자 이력은 물리 행이 아니라 화면 끝까지 읽는 경계를 잰다.
    #[test]
    fn r5_clipped_choices_preserve_healthy_screen_availability() {
        let trust = MODAL_CHOICE_LABELS[0];
        if trust.chars().count() != 24 {
            panic!("전제 붕괴: 신뢰 라벨 길이가 달라져 좁은 pane 절단 위치를 재검토해야 한다");
        }
        let head: String = trust.chars().take(21).collect();
        let rest: String = trust.chars().skip(21).collect();
        let echo = format!("{trust} ✔");
        let wrapped_echo = format!("❯ {head}\n{rest} ✔\nWelcome back\n❯ ");
        let live = [
            ("status-below", fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT),
            ("at-prompt", fixtures::LIVE_TUI_AT_PROMPT),
            ("nbsp-prompt", fixtures::LIVE_TUI_2_1_261_NBSP_PROMPT),
        ];
        for (name, screen) in live {
            if !screen.lines().any(|line| line.trim() == "❯") {
                panic!("전제 붕괴: {name} 실측 화면에 빈 입력 프롬프트가 없다");
            }
        }
        if !fixtures::LIVE_TUI_2_1_261_NBSP_PROMPT.contains("❯\u{a0}") {
            panic!("전제 붕괴: NBSP 실측 화면의 입력 공백이 달라졌다");
        }
        for (name, screen) in live.into_iter().chain([
            ("empty-composer", "❯ "),
            ("whitespace-to-end", "❯ \n \t\r\n"),
            ("confirmation-echo", echo.as_str()),
            ("wrapped-confirmation-echo", wrapped_echo.as_str()),
            ("decimal-history", "❯ 1.5 hours later"),
            ("shell-list", "❯ ls -al"),
            ("shell-launch", "❯ claude --dangerously-skip-permissions"),
            ("ready-shell", fixtures::READY_SHELL),
        ]) {
            for (render, candidate) in [("raw", screen.to_owned()), ("crlf", crlf(screen))] {
                assert_eq!(modal_signature(&candidate), None, "{name}/{render}: 정상 화면을 모달로 오탐: {candidate:?}");
            }
        }
        // ★(0.14.31 · triage R1-WP1-HF · C-B1 · **의도적 재핀** · 오너 위임 승인 2026-09-06)
        //   `❯ <숫자 1~2자>` 행 **아래에 무엇이 이어지든** 보류다. 종전 두 검체
        //   (`numeric-shell-history` = `❯ 2⏎command completed⏎❯ ` · `numeric-history-without-prompt`)
        //   는 여기 가용성 목록에 있었다 — "렌더가 그 자리에서 멎었다" 를 *뒤에 아무것도 없음*으로
        //   증명했기 때문이다. 그 증명이 틀렸다(독립 판정 C-B1 blocking): 부분 재도색은 잘린 선택 행
        //   아래에 **직전 프레임의 잔여 셀**을 남기고, 그러면 숫자 전용 거부가 통째로 취소돼
        //   `❯ 2`(= `2. No, exit` 의 잘린 렌더) 위에서 서명 0 · `judge=Ready` 가 되고 본문 + Return
        //   이 종료 선택지를 누른다(좌석 사망 · 2026-08-23 킬체인의 형태).
        //   두 관측(셸 이력 / 잘린 선택기)은 화면 문자열로 갈리지 않으므로 **한쪽으로 정해야 하고**,
        //   정본 §3-3 이 정한 방향은 보류다(오탐의 귀결 = 주입 0 · 키 0 · 큐 보존 · 사람 안내).
        //   가용성 대가는 정직하게 적는다: 커서 행이 **정확히 1~2자리 숫자**인 화면(셸에서 `2` 를
        //   친 이력 · composer 에 숫자만 남은 프레임)은 이제 관문 보류로 접힌다. `❯ 1.5`(소수) ·
        //   `❯ 123`(3자리) · `❯ 2commandcompleted`(한 행에 이어짐)는 종전대로 통과한다 — 아래 대조군.
        for (name, screen) in [
            ("numeric-shell-history", "❯ 2\ncommand completed\n❯ "),
            ("numeric-history-without-prompt", "❯ 2\ncommand completed"),
            ("numeric-two-digit-row", "❯ 12\n잔여 셀 한 줄"),
        ] {
            for (render, candidate) in [("raw", screen.to_owned()), ("crlf", crlf(screen))] {
                let sig = modal_signature(&candidate)
                    .unwrap_or_else(|| panic!("{name}/{render}: 숫자 전용 커서 행의 거부가 꼬리 한 줄에 취소됐다: {candidate:?}"));
                assert!(sig.kinds.contains(&"clipped-choice-row"), "{name}/{render}: {:?}", sig.kinds);
            }
        }
        // 음성 대조 — 재핀이 **숫자 전용 행**에서 멈추는지(이 축이 넓어지면 여기서 적색이 된다).
        for (name, screen) in [
            ("three-digit-row", "❯ 123\ncommand completed"),
            ("decimal-row", "❯ 1.5\ncommand completed"),
            ("digit-then-text-same-row", "❯ 2 command completed\n다음 줄"),
        ] {
            for (render, candidate) in [("raw", screen.to_owned()), ("crlf", crlf(screen))] {
                assert_eq!(modal_signature(&candidate), None, "{name}/{render}: 재핀이 숫자 전용 행 밖으로 넓어졌다: {candidate:?}");
            }
        }
    }

    /// 종료 라벨의 모든 진부분접두는 보류하되 종료 커서 비트를 켜지 않아야 한다.
    /// 전문과 접힌 전문은 같은 종료 사실이므로 기존 종료 축을 계속 켜야 한다.
    #[test]
    fn r5_clipped_choices_do_not_widen_cursor_on_exit() {
        let exit = MODAL_CHOICE_LABELS[2];
        if exit != MODAL_EXIT_LABEL || exit.chars().count() < 2 {
            panic!("전제 붕괴: 종료 라벨 상수의 대응 또는 길이가 달라졌다");
        }
        for n in 1..exit.chars().count() {
            let prefix: String = exit.chars().take(n).collect();
            let screen = format!("❯ {prefix}");
            let sig = modal_signature(&screen).unwrap_or_else(|| panic!("길이 {n}: 잘린 종료 서명 누락"));
            assert_eq!(sig.kinds, vec!["clipped-choice-row"], "길이 {n}");
            assert!(!sig.cursor_on_exit, "길이 {n}: 진부분접두가 종료 전문으로 승격됐다");
        }
        let n = exit.chars().count() - 1;
        let head: String = exit.chars().take(n).collect();
        let rest: String = exit.chars().skip(n).collect();
        for screen in [format!("❯ {exit}"), format!("❯ 2. {exit}"), format!("❯ {head}\n  {rest}")] {
            for candidate in [screen.clone(), crlf(&format!("{screen}\n"))] {
                let sig = modal_signature(&candidate).unwrap_or_else(|| panic!("종료 전문 서명 누락: {candidate:?}"));
                assert!(sig.cursor_on_exit, "종료 전문의 기존 경계가 사라졌다: {candidate:?}");
                assert!(sig.kinds.contains(&"cursor-on-exit"));
                assert!(sig.kinds.contains(&"cursor-on-choice-label"));
            }
        }
    }

    /// 순수 술어의 한두 자리 번호 경계와 반환 끝 좌표를 직접 잰다.
    /// 소비 스캐너가 번호를 먼저 벗겨 규칙이 사라지는 경우를 술어 자체의 실패와 구분한다.
    #[test]
    fn r5_clipped_choice_cursor_number_and_empty_tail_boundaries() {
        for tail in ["2", "12", "2.", "12."] {
            let flat: Vec<char> = format!("❯{tail}").chars().collect();
            let n = flat.len();
            assert_eq!(clipped_choice_cursor(&flat, 1, n, n), Some(("clipped-choice-row", n)), "{tail}");
        }
        for tail in ["", "123", "123.", "1.5hourslater", "2commandcompleted"] {
            let flat: Vec<char> = format!("❯{tail}").chars().collect();
            let n = flat.len();
            assert_eq!(clipped_choice_cursor(&flat, 1, n, n), None, "{tail}");
        }
        // ★(0.14.31 · 리뷰 R1(R6회차)) 꼬리 끝(블록 경계)이 술어의 **입력**이다 — 경계 뒤 문면은
        //   판정에 들어오지 않고(무관한 꼬리로 거부를 취소할 수 없다), 경계 앞이 비면 라벨이 없는
        //   것과 같다(빈 composer). 반환 끝 좌표도 그 경계다(생애 창 축 ②의 재료).
        // 좌표계는 **평탄화**다(공백 0) — 라벨도 그 공간에서 자른다.
        let exit_flat = first_run_gates::flatten(MODAL_EXIT_LABEL);
        let exit_cut: String = exit_flat.chars().take(exit_flat.chars().count() - 1).collect();
        let flat: Vec<char> = format!("❯{exit_cut}────────").chars().collect();
        let cut_end = 1 + exit_cut.chars().count();
        assert_eq!(
            clipped_choice_cursor(&flat, 1, cut_end, cut_end),
            Some(("clipped-choice-row", cut_end)),
            "블록 경계 뒤의 괘선이 잘린 선택기 거부를 취소했다"
        );
        // ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B1) **재핀(조여지는 방향).** R6 은 여기서 `None` 을
        //   못 박아 "블록이 경계 없이 이어지면 거부가 사라진다" 는 잔여를 검체로 승인하고 있었다. 지금은
        //   부분 라벨을 **행**에서 재므로, 블록이 화면 끝까지 이어져도(무관한 꼬리) 거부가 유지된다.
        assert_eq!(
            clipped_choice_cursor(&flat, 1, cut_end, flat.len()),
            Some(("clipped-choice-row", flat.len())),
            "무관한 꼬리가 이어졌다는 이유로 잘린 선택기 거부가 취소됐다(B1 재발)"
        );
        // 완결 증거 면제 — 행은 잘려 보여도 **같은 블록 안에서** 라벨이 완결됐으면 접힌 에코다.
        let trust = first_run_gates::flatten(MODAL_CHOICE_LABELS[0]);
        let full: Vec<char> = format!("❯{trust}✔Welcomeback").chars().collect();
        let head = 1 + trust.chars().count() - 3;
        assert_eq!(
            clipped_choice_cursor(&full, 1, head, full.len()),
            None,
            "접힌 확인 에코가 관문으로 오탐됐다"
        );
        // ★(리뷰 R2(R7회차) · claude major) 완결 증거는 **블록 안에서만** 센다 — 블록이 라벨 도중에
        //   끊겼는데 경계 너머의 글자가 라벨을 완성하는 경우는 면제가 아니다(거부 유지).
        assert_eq!(
            clipped_choice_cursor(&full, 1, head, head),
            Some(("clipped-choice-row", head)),
            "블록 경계 너머의 글자가 완결 증거로 세어져 거부가 취소됐다"
        );
    }

    /// ★(0.14.31 · 리뷰 R7) codex(gpt-6-astra) 위임 산출 — **전행 검토 후 무수정 채택**.
    ///   순수 술어(`clipped_choice_cursor`)와 소비 스캐너(`modal_signature`)를 **함께** 재고,
    ///   라벨 리터럴을 하나도 적지 않는다(문면 SOT = 코퍼스 하나). 계약 셋을 라벨·접기 지점
    ///   **전수**로 돈다: ⓐ완결된 확인 에코는 관문이 아니다(서로 다른 라벨의 **공통 접두**가
    ///   실제로 실행됐는지 `shared_prefix_exercised` 가 자기검사한다) ⓑ무관한 꼬리는 완결 증거가
    ///   아니다 ⓒ블록 경계 너머의 글자도 완결 증거가 아니다. raw·CRLF 두 판본.
    #[test]
    fn r7_clipped_contract_echo_and_partial_rows() {
        let mut shared_prefix_exercised = false;
        for label in MODAL_CHOICE_LABELS {
            for (cut, _) in label.char_indices().skip(1) {
                let (head, rest) = label.split_at(cut);
                let hf = first_run_gates::flatten(head);
                if hf.is_empty() || hf == first_run_gates::flatten(label) {
                    continue;
                }
                let row = format!("❯ {head}");
                let row_end = first_run_gates::flatten(&row).chars().count();
                if label != MODAL_EXIT_LABEL {
                    shared_prefix_exercised |= MODAL_CHOICE_LABELS.iter().any(|other| {
                        let of = first_run_gates::flatten(other);
                        *other != label && of.starts_with(&hf) && hf.chars().count() < of.chars().count()
                    });
                    let echo = format!("{row}\n{rest} ✔\nWelcome back");
                    for (render, screen) in [("raw", echo.clone()), ("CRLF", crlf(&echo))] {
                        let flat: Vec<char> = first_run_gates::flatten(&screen).chars().collect();
                        assert_eq!(clipped_choice_cursor(&flat, 1, row_end, flat.len()), None,
                            "{render}/{label}/{cut}: 라벨 집합 전체의 완결 증거를 놓쳐 공통 접두를 포함한 확인 에코를 잘림으로 오인하면 실패한다.");
                        assert_eq!(modal_signature(&screen), None,
                            "{render}/{label}/{cut}: 소비 스캐너가 접힌 완결 확인 에코를 관문으로 오인하면 실패한다.");
                    }
                }
                for (case, screen, bounded) in [
                    ("무관한 꼬리", format!("{row}\n무관한 출력"), false),
                    ("빈 줄 너머 완성", format!("{row}\n\n{rest} ✔\nWelcome back"), true),
                ] {
                    for (render, screen) in [("raw", screen.clone()), ("CRLF", crlf(&screen))] {
                        let flat: Vec<char> = first_run_gates::flatten(&screen).chars().collect();
                        let end = if bounded { row_end } else { flat.len() };
                        assert_eq!(clipped_choice_cursor(&flat, 1, row_end, end), Some(("clipped-choice-row", end)),
                            "{render}/{label}/{cut}/{case}: 무관한 꼬리나 블록 밖 글자를 완결 증거로 세거나 블록 끝 좌표를 틀리면 실패한다.");
                        assert!(modal_signature(&screen).as_ref().is_some_and(|s| s.kinds.contains(&"clipped-choice-row")),
                            "{render}/{label}/{cut}/{case}: 소비 스캐너가 물리 행의 진부분접두 서명을 잃으면 종료 규칙의 유무와 무관하게 실패한다.");
                    }
                }
            }
        }
        assert!(shared_prefix_exercised,
            "서로 다른 라벨의 공통 진부분접두를 사용하는 확인 에코가 한 번도 실행되지 않으면 실패한다.");
    }

    #[test]
    fn r7_clipped_contract_boundaries_and_exact_tails() {
        for label in MODAL_CHOICE_LABELS {
            let cut = label.char_indices().last().expect("라벨은 비어 있지 않아야 한다").0;
            let (head, rest) = label.split_at(cut);
            let row = format!("❯ {head}");
            let row_end = first_run_gates::flatten(&row).chars().count();
            for boundary in ["", "        ", "────────", "  2. 다른 항목", "  2.",
                "다른 ❯ 출력", "for shortcuts", "bypass permissions", "shift+tab"] {
                let screen = format!("{row}\n{boundary}\n{rest} ✔\nWelcome back");
                for (render, screen) in [("raw", screen.clone()), ("CRLF", crlf(&screen))] {
                    let sig = modal_signature(&screen);
                    assert!(sig.as_ref().is_some_and(|s| s.kinds.contains(&"clipped-choice-row")),
                        "{render}/{label}/{boundary:?}: 빈 줄·괘선·번호 항목·다른 커서·상태줄 경계를 놓쳐 잘린 선택 행의 서명이 사라지면 실패한다.");
                    // 다른 서명은 끝 좌표를 늘릴 수 있으므로 빈 경계에서만 소비부 좌표를 잰다.
                    if boundary.is_empty() && label != MODAL_EXIT_LABEL {
                        assert_eq!(sig.as_ref().map(|s| s.flat_end), Some(row_end),
                            "{render}/{label}: 소비 스캐너가 빈 줄 너머를 선택 행 블록 끝으로 반환하면 실패한다.");
                    }
                }
            }
            let screen = format!("❯ {label}\n");
            for (render, screen) in [("raw", screen.clone()), ("CRLF", crlf(&screen))] {
                let flat: Vec<char> = first_run_gates::flatten(&screen).chars().collect();
                assert_eq!(clipped_choice_cursor(&flat, 1, usize::MAX, usize::MAX), Some(("cursor-on-choice-label", flat.len())),
                    "{render}/{label}: 정확한 라벨 꼬리의 종류·끝 좌표 또는 범위 상한 보정이 깨지면 실패한다.");
            }
        }
        for tail in ["2", "2."] {
            let screen = format!("❯ {tail}\n");
            for (render, screen) in [("raw", screen.clone()), ("CRLF", crlf(&screen))] {
                let flat: Vec<char> = first_run_gates::flatten(&screen).chars().collect();
                assert_eq!(clipped_choice_cursor(&flat, 1, flat.len(), flat.len()), Some(("clipped-choice-row", flat.len())),
                    "{render}/{tail}: 숫자만 또는 번호만 남은 꼬리를 잘린 선택 행으로 반환하지 않으면 실패한다.");
                assert!(modal_signature(&screen).is_some(),
                    "{render}/{tail}: 소비 스캐너가 숫자만 또는 번호만 남은 선택 행의 관문 서명을 잃으면 실패한다.");
            }
        }
    }

    /// ★(0.14.31 · 리뷰 R6) codex(gpt-6-astra) 위임 산출 — **전행 검토 후 채택**.
    ///   꼬리 경계 술어와 끝 좌표를 **직접** 잰다(소비 스캐너를 통하지 않으므로, 규칙이 사라진 것과
    ///   소비부에서 가려진 것을 구분한다). CRLF 판본은 같은 flat 끝을 요구한다.
    /// ★(0.14.31 · 리뷰 R2(R7회차) · claude minor) **생애 창 축 ②의 받아들인 잔여를 기계로 못 박는다.**
    ///
    /// [`ModalSignature::flat_end`] 는 R6 부터 **선택 행 블록의 끝**이다. 그래서 잘린 선택기가 마커의
    /// 마지막 출현보다 **앞**에 있으면 `Site::Reinject`·큐 배달에서 '역사' 로 분류된다. 그 판정은 두
    /// 화면을 **같은 관측**으로 본다:
    ///   ⓐ 무해(스크롤백 잔상 + 아래에 라이브 프롬프트) — 닫아야 한다. 안 닫으면 `❯ Yes` 한 줄에
    ///      큐 배달이 **영구 기아**다(치명위험 ①의 반대편).
    ///   ⓑ 위험(재도색 중 잘린 모달 + 아래에 살아 있는 composer) — 닫으면 안 된다.
    /// 화면 문자열로는 둘이 구별되지 않으므로 **ⓐ를 택했다**(노트 §16-2·§16-3). 이 검체는 그 선택을
    /// 양방향으로 고정한다 — ⓑ가 언젠가 실측되면 여기가 붉어져야 하고, ⓐ를 잃으면 기아가 재발한다.
    /// **`Site::Boot` 는 두 화면 모두 보류다**(창 상수 개방) — 부트 주입은 이 잔여의 영향을 받지 않는다.
    #[test]
    fn r7_lifetime_window_axis_two_residual_is_pinned_in_both_directions() {
        let gates = first_run_gates::builtin();
        let exit_flat = first_run_gates::flatten(MODAL_EXIT_LABEL);
        let cut: String = exit_flat.chars().take(exit_flat.chars().count() - 1).collect();
        let live = fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT;
        let screen = format!("❯ {cut}\n────────────────\n{live}");
        // 전제: 잘린 선택기 서명은 **선다**(그것이 이 축의 입력이다).
        let sig = modal_signature(&screen).expect("잘린 선택기 서명이 서지 않는다(전제 붕괴)");
        assert!(sig.kinds.contains(&"clipped-choice-row"));
        // ⓐ·ⓑ 공통 — 재주입·배달 소비처는 '역사' 로 본다(받아들인 잔여 · 기아 회피 방향).
        assert!(
            modal_foreground(&screen, Some("❯")).is_none(),
            "잔여가 바뀌었다: 블록 끝 서명이 라이브 프롬프트 아래에서 전경으로 읽힌다(큐 배달 영구 기아)"
        );
        // 부트는 영향 없음 — 같은 화면이 보류다(주입 0 · 키 0).
        assert!(held_as(&judge(&boot_all_open(&screen, &gates)), MODAL_UNKNOWN_ID));
        // 반대 방향 — 잘린 선택기가 마커 **뒤**(아래)면 전경이다(축 ②가 살아 있다).
        let foreground = format!("{live}❯ {cut}\n");
        assert!(
            modal_foreground(&foreground, Some("❯")).is_some(),
            "마커 뒤의 잘린 선택기까지 역사로 접힌다 — 축 ②가 죽었다"
        );
    }

    /// ★(0.14.31 · 리뷰 R2(R7회차) · codex 설계 검토 D1 반례) **다른 라벨의 공통 접두**가 완결된
    /// 확인 에코를 다시 관문으로 오탐하지 않는다.
    ///
    /// `❯ Yes, I⏎accept ✔⏎Welcome back` 의 첫 행 `Yes,I` 는 `Yes, I accept` 의 접두이자
    /// **`Yes, I trust this folder` 의 진부분접두**이기도 하다. 완결 증거를 '같은 라벨' 로만 세면
    /// 뒤 라벨에서 잘림 판정이 서고, 그 화면은 2026-07-29 킬체인의 **역방향 회귀**(확인 에코를
    /// 관문으로 읽어 다음 Return 이 종료를 누른다)의 입구다. 완결은 **라벨 집합 전체**에 대해 센다.
    #[test]
    fn r7_completed_echo_of_another_label_is_not_a_clipped_choice() {
        let gates = first_run_gates::builtin();
        // ★종료 라벨(`No, exit`)은 **제외**한다 — 그 라벨의 에코는 규칙 ⓐ(`cursor-on-exit`)가
        //   의도적으로 접두로 잡는다(그 화면에 Return 을 보내면 좌석이 죽으므로 에코라도 보류가
        //   옳다 · R6 검체 ⓒ 와 같은 규약). 여기서 재는 것은 **잘림 규칙**의 완결 면제다.
        for label in MODAL_CHOICE_LABELS.iter().filter(|l| **l != MODAL_EXIT_LABEL) {
            // 접힘 지점을 라벨 안에서 옮겨 가며(2..len-1) 전수로 돈다 — 특정 접두 하나에만 맞춘
            // 수리를 배제한다(계측 타당성).
            let n = label.chars().count();
            for cut in 2..n {
                let head: String = label.chars().take(cut).collect();
                let rest: String = label.chars().skip(cut).collect();
                let screen = format!("❯ {head}\n{rest} ✔\nWelcome back\n");
                for (render, screen) in [("raw", screen.clone()), ("crlf", crlf(&screen))] {
                    assert_eq!(
                        modal_signature(&screen),
                        None,
                        "{render}/{label}/{cut}: 완결된 확인 에코가 관문으로 오탐됐다(역방향 회귀)"
                    );
                    let v = judge(&boot_all_open(&screen, &gates));
                    assert!(
                        !held_as(&v, MODAL_UNKNOWN_ID),
                        "{render}/{label}/{cut}: 판정이 미등재 모달로 접혔다: {v:?}"
                    );
                }
            }
        }
    }

    /// ★(0.14.39 · 성찰2 blocking ①) 출력의 `>` 는 composer 행이 아니다.
    /// 실측 A~E: D의 출력 행은 허용하되, C의 비위젯 꼬리와 E의 증거 부재는 보류한다.
    /// claude 실측과 단독 마커도 함께 고정해 엄격판을 quiet 축으로 강등하는 회귀를 막는다.
    #[test]
    fn r1_composer_layout_uses_leading_marker_rows_without_weakening_evidence() {
        for (name, screen, expected) in [
            ("A", "? for shortcuts\n> \n", true),
            ("B", "출력\n> \n? for shortcuts\n", true),
            ("C", "출력\n> \n[main] ~/dev > 62%\n", false),
            ("D", "cat a > b\n> \n? for shortcuts\n", true),
            ("E", "> \n", false),
        ] {
            assert_eq!(
                composer_layout_static_ok(screen, ">", None, Some(true)),
                expected,
                "gemini {name}: {screen:?}"
            );
        }
        for (name, screen, expected) in [
            ("2.1.241 실측", fixtures::LIVE_TUI_AT_PROMPT, true),
            (
                "2.1.261 실측",
                fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT,
                true,
            ),
            ("단독 마커", "❯ \n", false),
            ("위 괘선뿐", "────\n❯ \n", false),
        ] {
            assert_eq!(
                composer_layout_static_ok(screen, "❯", None, Some(true)),
                expected,
                "claude {name}: 엄격판 증거 등급이 바뀌었다"
            );
        }
    }

    /// ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B2 + 리뷰어 2인 blocking) composer 레이아웃
    /// 증거의 **등급**과 어댑터 해소.
    ///
    /// ⓐ 강한 증거(마커 **아래**의 괘선·상태줄)는 단독으로 참이다.
    /// ⓑ 약한 증거(마커 **위** 상태줄 · 어댑터 플레이스홀더)는 **출력 정적**과 AND 여야 한다 —
    ///    그 프레임들은 '라벨이 아직 안 그려진 선택기' 와 문자열이 같아 화면만으로 갈리지 않는다.
    /// ⓒ 역사적 상태줄(빈 줄·괘선으로 끊긴 위쪽 · 4행 초과)은 이 composer 의 것이 아니다.
    /// ⓓ 마커가 `ready_marker`(`? for shortcuts`)면 codex·gemini 유휴 화면이 영원히 거짓이다.
    #[test]
    fn r7_composer_layout_evidence_is_graded_and_adapter_resolved() {
        let live261 = fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT;
        let live241 = fixtures::LIVE_TUI_AT_PROMPT;
        // ⓐ 강한 증거 — 정적 미관측(None)에서도 참.
        assert!(composer_layout_positive(live261, "❯", None));
        assert!(composer_layout_static_ok(live261, "❯", None, None));
        // ⓑ 2.1.241(상태줄이 프롬프트 위) = 약한 증거 — 정적일 때만 참.
        assert!(!composer_layout_positive(live241, "❯", None), "약한 증거가 강한 증거로 세어졌다");
        assert!(composer_layout_static_ok(live241, "❯", None, Some(true)));
        for q in [None, Some(false)] {
            assert!(!composer_layout_static_ok(live241, "❯", None, q), "재도색 중에도 열렸다: {q:?}");
        }
        // ⓒ 역사적 상태줄 — 괘선·빈 줄·거리로 끊긴다(codex R7 B2 반례 + 변주).
        for (name, screen) in [
            ("괘선이 끼어 있다", "? for shortcuts\n────────────────────────\n❯ \n"),
            ("빈 줄로 끊긴다", "? for shortcuts\n\n❯ \n"),
            ("거리 초과", "? for shortcuts\na\nb\nc\nd\ne\n❯ \n"),
        ] {
            assert!(
                !composer_layout_static_ok(screen, "❯", None, Some(true)),
                "{name}: 역사적 상태줄이 이 composer 의 증거로 세어졌다"
            );
        }
        // ⓓ 어댑터 — codex 유휴 composer 는 `prompt_marker`(›) + 플레이스홀더로만 열린다.
        let codex_idle = "• DIRECTIVE-ACK-11137\n\n────────────────────────\n\n\n› Ask Codex to do anything\n\n  gpt-6-astra medium · ~/dev/cys-t1/src\n";
        let ph = Some("Ask Codex to do anything");
        assert!(composer_layout_static_ok(codex_idle, "›", ph, Some(true)), "codex 유휴가 영구 거짓이다");
        assert!(!composer_layout_static_ok(codex_idle, "›", ph, Some(false)), "플레이스홀더가 정적 없이 열렸다");
        assert!(!composer_layout_static_ok(codex_idle, "›", None, Some(true)), "플레이스홀더 없이 열렸다");
        assert!(
            !composer_layout_static_ok(codex_idle, "? for shortcuts", None, Some(true)),
            "전제 붕괴: ready_marker 로도 참이면 이 검체는 마커 해소를 재지 못한다"
        );
        // 플레이스홀더는 **완전 일치**만 인정한다(잘린 렌더는 fail-closed).
        assert!(
            !composer_layout_static_ok(codex_idle, "›", Some("Ask Codex to do anything now"), Some(true)),
            "플레이스홀더 부분 일치가 열렸다"
        );
        // gemini 유휴(괘선이 아래) = 강한 증거 — `>` 로 열리고 `? for shortcuts` 로는 아니다.
        let gemini_idle = "  각성 확인 완료.\n────────────────────────\n>\n────────────────────────\n? for shortcuts                     Gemini 3.8 Flash · hig\n";
        assert!(composer_layout_positive(gemini_idle, ">", None));
        assert!(
            !composer_layout_positive(gemini_idle, "? for shortcuts", None),
            "전제 붕괴: ready_marker 로도 참이면 이 검체는 마커 해소를 재지 못한다"
        );
        // 꼬리에 선택기 형상이 있으면 어떤 증거로도 열리지 않는다(모달 형상 배제는 그대로).
        let with_selector = format!("{codex_idle}› 1. Yes, continue\n");
        assert!(!composer_layout_static_ok(&with_selector, "›", ph, Some(true)));
    }

    /// ★(0.14.31 · 리뷰 R2 · codex blocking) **강한 증거는 마커 바로 아래 한 줄이다.**
    ///
    /// 종전 `strong` 은 꼬리 **어느 줄이든** 상태줄 어휘가 있으면 참이었다 — 그래서 멀티라인 초안
    /// (`❯ ` / `  둘째 행 초안` / 괘선 / 상태줄)이 "빈 대기 composer" 로 읽혔고, 그 위에서 stale
    /// 리셋이 계수를 0 으로 만들면 다음 배달이 사람 초안과 한 줄로 합쳐진다.
    /// 실측 문면(claude 2.1.263 은 마커 아래가 괘선)은 그대로 통과해야 한다 — 가용성 대조군.
    #[test]
    fn r2_strong_evidence_is_the_first_nonblank_row_below_the_marker() {
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        // ⓐ 실측 유휴(마커 아래 괘선 → 상태줄) — 강한 증거 · 편집 영역 비어 있음.
        let idle = format!("  이전 출력\n{rule}\n❯ \n{rule}\n  ⏵⏵ bypass permissions on\n");
        assert!(composer_layout_positive(&idle, "❯", None), "실측 유휴 그리드가 막혔다(기아)");
        assert!(composer_edit_region_empty(&idle, "❯", None));
        // ⓑ 멀티라인 초안 — 첫 비공백 줄이 초안이므로 증거가 아니고 편집 영역도 비지 않았다.
        let drafted =
            format!("  이전 출력\n{rule}\n❯ \n  둘째 행에 남은 실초안\n{rule}\n  ⏵⏵ bypass permissions on\n");
        assert!(
            !composer_layout_positive(&drafted, "❯", None),
            "초안 아래 상태줄만으로 '빈 composer' 가 됐다"
        );
        assert!(
            !composer_edit_region_empty(&drafted, "❯", None),
            "멀티라인 초안이 '빈 편집 영역' 으로 읽힌다 — stale 리셋이 그것을 지운다"
        );
        // ⓒ 마커 줄에 문면이 있으면(커서 뒤 초안·선택 커서 행) 어느 축도 열리지 않는다.
        let typed = format!("{rule}\n❯ 진행해줘\n{rule}\n");
        assert!(!composer_edit_region_empty(&typed, "❯", None));
        // ⓓ 꼬리가 아예 없으면(vt100 후행 절단) 편집 영역은 비어 있다 — 종전 축 그대로.
        assert!(composer_edit_region_empty("  출력\n❯ ", "❯", None));
        // ⓔ 플레이스홀더는 '비어 있는 composer' 의 증거다(codex 실측 문면).
        let codex_idle = "  출력\n› Ask Codex to do anything\n\n  gpt-6-astra medium · ~\n";
        assert!(composer_edit_region_empty(codex_idle, "›", Some("Ask Codex to do anything")));
        assert!(
            !composer_edit_region_empty(codex_idle, "›", None),
            "플레이스홀더 선언 없이 열리면 이 축은 어떤 문면이든 통과시킨다"
        );
    }

    /// ★(triage R1-WP1-HF · codex blocking B1) **꼬리 한 줄이 잘린 선택기 거부를 여전히 취소한다.**
    ///
    /// 두 반례 모두 `clipped_choice_cursor` 가 **블록 전체**(`tail`)를 판정 재료로 쓰는 데서 온다:
    ///   ⓐ 숫자만 남은 꼬리 규칙(`tail.len() <= 2`)이 블록에만 걸려 있어, `❯ 2` 아래 평범한 한 줄이
    ///      이어지면 블록이 2자를 넘겨 거부가 사라진다(물리 행은 여전히 `2` 뿐이다).
    ///   ⓑ 완결 증거(`completed`)가 **접두 일치**라, 잘린 `❯ Yes, I` 뒤에 우연히 다른 라벨을 완성하는
    ///      문면(`acceptance …` → `Yes,Iaccept…`)이 오면 확인 에코로 오인돼 면제가 선다. 화면의 실제
    ///      선택기는 `Yes, I trust this folder` 의 잘린 렌더인데도 서명이 0 이 된다.
    /// 둘 다 모달 서명이 서지 않으므로 `judge` 가 Ready 를 내고 본문 + Return 이 선택기로 나간다.
    #[test]
    fn triage_r1wp1hf_trailing_rows_defeat_numeric_row_and_prefix_completion() {
        let gates = first_run_gates::builtin();
        let trust = MODAL_CHOICE_LABELS[0]; // "Yes, I trust this folder"
        let accept = MODAL_CHOICE_LABELS[1]; // "Yes, I accept"
        // 잘린 렌더: 두 라벨의 **공통 접두**까지만 그려졌다(어느 쪽인지 화면으로는 모른다).
        let shared: String = trust
            .chars()
            .zip(accept.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect();
        assert!(
            !shared.trim().is_empty() && shared.chars().count() < accept.chars().count(),
            "검체 전제: 두 라벨의 공통 접두가 비지 않고 짧은 라벨보다 짧다"
        );
        // 꼬리가 **짧은 라벨을 완성**한다(그러나 그 꼬리는 이 선택기의 라벨이 아니라 다음 줄 문면이다).
        let completing: String = accept.chars().skip(shared.chars().count()).collect();
        let cases = [
            ("숫자 행 + 평문 꼬리", format!("❯ 2\n  이어지는 출력 한 줄\n")),
            (
                "공통 접두 + 다른 라벨을 완성하는 꼬리",
                format!("❯ {shared}\n{completing}ance tests pending\n"),
            ),
        ];
        let mut missed: Vec<String> = Vec::new();
        for (name, base) in &cases {
            for (render, screen) in [("raw", base.clone()), ("crlf", crlf(base))] {
                assert!(
                    first_run_gates::identify(&gates, &screen).is_none(),
                    "{name}/{render}: 전제 붕괴 — 코퍼스가 식별하면 미등재 모달 축을 재지 못한다"
                );
                let Some(sig) = modal_signature(&screen) else {
                    // 판정까지 함께 남긴다 — 서명 0 의 **귀결**이 Ready(주입 허가)임을 같은 줄에서 본다.
                    missed.push(format!(
                        "{name}/{render}: 서명 0 · judge={:?} — 꼬리 한 줄에 잘린 선택기 거부가 \
                         취소됐다({screen:?})",
                        judge(&boot_all_open(&screen, &gates))
                    ));
                    continue;
                };
                assert!(
                    sig.kinds.contains(&"clipped-choice-row"),
                    "{name}/{render}: 다른 규칙이 잡았다(계측 무효): {:?}",
                    sig.kinds
                );
                assert!(
                    held_as(&judge(&boot_all_open(&screen, &gates)), MODAL_UNKNOWN_ID),
                    "{name}/{render}: 부트 판정이 보류가 아니다 — 본문 + Return 이 선택기로 나간다"
                );
            }
        }
        assert!(missed.is_empty(), "잘린 선택기 거부가 취소된 프레임 {}건:\n{}", missed.len(), missed.join("\n"));
        // 가용성 대조(이 검체가 조이는 방향만 재는지) — 꼬리가 **같은 블록 안에서 접힌 실제 에코**면
        // 종전대로 모달이 아니다.
        let head: String = trust.chars().take(trust.chars().count() - 3).collect();
        let rest: String = trust.chars().skip(trust.chars().count() - 3).collect();
        let echo = format!("❯ {head}\n{rest} ✔\n");
        assert_eq!(modal_signature(&echo), None, "접힌 확인 에코가 관문으로 오탐됐다: {echo:?}");
    }

    /// ★[triage · codex blocking] **상태줄 어휘가 들어간 실초안은 빈 편집 영역이 아니다.**
    ///
    /// `scan_composer` 는 꼬리 **첫 비공백 줄**로 범위를 좁혔지만, 그 줄이 상태줄 어휘를 *포함*
    /// 하기만 하면 편집 영역의 끝으로 인정한다(`norm.contains(t)`). 토큰은
    /// `for shortcuts`·`bypass permissions`·`shift+tab` — 전부 이 제품을 쓰는 사람이 실제로 타이핑하는
    /// 말이다. 그래서 커서를 첫 행에 둔 멀티라인 초안의 둘째 줄에 그 말이 들어 있으면 "빈 대기
    /// composer" 로 읽히고, `governance` 의 stale `pending_input_bytes` 리셋이 그 초안 계수를 지운 뒤
    /// 다음 틱이 큐 본문을 사람 문장과 **한 줄로 합쳐 제출**한다(fail-open · §3-3 위반).
    #[test]
    fn triage_wp5_status_word_inside_a_real_draft_is_not_an_empty_edit_region() {
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        for draft in [
            "  shift+tab 동작을 설명해 줘",
            "  bypass permissions 를 끄는 방법이 뭐야",
            "  ? for shortcuts 가 안 보이는데",
        ] {
            let screen =
                format!("  이전 출력\n{rule}\n❯ \n{draft}\n{rule}\n  ⏵⏵ bypass permissions on\n");
            assert!(
                !composer_edit_region_empty(&screen, "❯", None),
                "실초안 {draft:?} 이 '빈 편집 영역' 으로 읽힌다 — stale 리셋이 그 초안을 지우고 큐 본문과 합친다"
            );
            assert!(
                !composer_layout_positive(&screen, "❯", None),
                "실초안 {draft:?} 이 대기 프롬프트 레이아웃의 강한 증거로 세어졌다"
            );
        }
    }

    /// ★[수렴 R2 · reviewer-claude major + reviewer-codex F1] **영문 초안도 상태줄이 아니다.**
    ///
    /// 1차 수리는 한글 초안만 닫았다(ⓑ 비-ASCII 축). 영문 사용자에게는 방어가 없었다 —
    /// ⓒ '장식 ≥1' 은 [`STATUS_ROW_DECOR`] 의 순수 ASCII `?` 로 충족되고, ⓓ 는 토큰으로 **시작만**
    /// 하면 뒤에 사람 문장이 얼마든지 붙어도 통과했다. 그 귀결은 판정서가 적은 것과 같다:
    /// `governance::maybe_reset_stale_pending_input` 의 `screen_empty` 가 참이 되어 사람 초안의
    /// `pending_input_bytes` 를 0 으로 지우고, 다음 틱이 큐 본문을 그 초안과 **한 줄로 합쳐 제출**
    /// 한다(§3-3 반대 방향).
    ///
    /// 검체는 두 리뷰어가 제시한 변형을 그대로 채택한다(4 + 2건). 어느 하나라도 '빈 편집 영역' 으로
    /// 읽히면 실패다.
    #[test]
    fn triage_wp5_english_draft_with_status_word_is_not_a_status_row() {
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        let drafts = [
            // reviewer-claude 변형 4건(HEAD becd4a8 에서 전부 실패했다)
            "  shift+tab does what?",
            "  shift+tab, then what? explain",
            "  bypass permissions - is it safe?",
            "  ? for shortcuts is missing on my screen",
            // reviewer-codex F1 예문 2건
            "  bypass permissions can be disabled?",
            "  bypass permissions on my machine is scary, right?",
            // 종전 수리로 이미 닫혀 있던 것들(장식 0) — 되돌아가지 않았는지 같은 자리에서 잰다
            "  turn off bypass permissions",
            "  shift+tab does nothing",
        ];
        for d in drafts {
            assert!(!is_status_row(d), "영문 초안이 상태줄로 인정됐다: {d:?}");
            // ⓐ 꼬리 첫 줄로 놓았을 때(강한 증거 자리)
            let below = format!("  prev output\n❯ \n{d}\n");
            assert!(
                !composer_edit_region_empty(&below, "❯", None),
                "영문 초안이 빈 편집 영역으로 읽힌다(꼬리): {d:?}"
            );
            assert!(
                !composer_layout_positive(&below, "❯", None),
                "영문 초안이 강한 레이아웃 증거로 세어졌다: {d:?}"
            );
            // ⓑ 마커 **위**(약한 증거 자리 — 2.1.241 레이아웃) 에 놓였을 때도 열리지 않는다
            let above = format!("  prev output\n{d}\n❯ \n");
            assert!(
                !composer_layout_static_ok(&above, "❯", None, Some(true)),
                "영문 초안이 마커 위 상태줄(약한 증거)로 세어졌다: {d:?}"
            );
            // ⓒ 멀티라인 초안의 이어짐 줄(판정서 §6 원형)
            let multi =
                format!("  prev output\n{rule}\n❯ \n{d}\n{rule}\n  ⏵⏵ bypass permissions on\n");
            assert!(
                !composer_edit_region_empty(&multi, "❯", None),
                "멀티라인 초안이 빈 편집 영역으로 읽힌다: {d:?}"
            );
        }

        // ★(0.14.31 · 성찰 R1 · blocking · codex ≡ claude R1-F1) **구분자 뒤도 검사한다.**
        //   종전 판정은 `chips.first()` 하나였다 — 사람이 실측 상태 바를 복사해 뒤에 말을 이어
        //   붙인 초안이 전부 상태줄로 인정됐고, 그 귀결이 R1 이 닫으려던 바로 그 사슬이다
        //   (`pending_input_bytes` 소거 → 큐 본문이 사람 문장과 한 줄로 합쳐 제출).
        //   5변형은 판정서가 실행으로 확인한 문면이다.
        let pad = " ".repeat(STATUS_ROW_PAD_MIN);
        let chip_drafts = [
            ("가운뎃점", "  ? for shortcuts · why is it missing".to_string()),
            ("열 패딩", format!("  ? for shortcuts{pad}why is it missing")),
            ("2.1.263 접두", "  ⏵⏵ bypass permissions on · why is it missing".to_string()),
            ("% 장식", "  ? for shortcuts · % why is it missing".to_string()),
            // ★codex(gpt-6-astra) 설계 검토 2026-09-10 이 짚은 **첫 조각의 괄호 구멍** — 안쪽을
            //   문자 집합으로만 검사해 사람 문장이 통째로 들어갔다(꼬리 조각 문법은 여기 못 닿는다).
            ("괄호 묶음", "  ? for shortcuts (why is it missing)".to_string()),
            ("괄호 반복", "  ? for shortcuts (shift+tab to cycle) (please help)".to_string()),
            // 금지 낱말에 숫자만 붙이는 우회(같은 검토의 반례) — 낱말 **모양**이 닫는다.
            ("숫자 접미 우회", "  ? for shortcuts · why2 is2 it2 missing2".to_string()),
            ("하이픈 포장 우회", "  ? for shortcuts · why-is-it-missing2".to_string()),
        ];
        for (name, d) in &chip_drafts {
            assert!(!is_status_row(d), "{name}: 구분자 뒤 사람 문장이 상태줄로 인정됐다: {d:?}");
            let below = format!("  prev output\n❯ \n{d}\n");
            assert!(
                !composer_edit_region_empty(&below, "❯", None),
                "{name}: 구분자 뒤 사람 문장이 빈 편집 영역으로 읽힌다: {d:?}"
            );
            assert!(
                !composer_layout_positive(&below, "❯", None),
                "{name}: 구분자 뒤 사람 문장이 강한 레이아웃 증거로 세어졌다: {d:?}"
            );
        }
        // ⓔ CRLF + 우측 패딩(ConPTY 렌더)에서도 같다 — 장식·열 패딩에 기대는 축이라 함께 잰다.
        let crlf = format!(
            "  prev output\r\n❯ \r\n  ? for shortcuts · why is it missing{}\r\n",
            " ".repeat(12)
        );
        assert!(
            !composer_edit_region_empty(&crlf, "❯", None),
            "CRLF+우측 패딩 렌더에서 구분자 뒤 사람 문장이 경계로 인정됐다"
        );
    }

    /// ★(0.14.31 · 성찰 R2 · blocking) **초안 부재는 '한 줄의 모양' 이 아니라 상자 구조다.**
    ///
    /// R1 의 상태줄 문법 수정은 이 두 변이에 **한 글자도 닿지 않는다**(둘 다 상태줄 어휘를 쓰지
    /// 않는다). 그래서 `scan_composer` 의 두 축을 따로 잰다:
    ///   ⓐ 변이 A — 초안이 마커 글리프를 담은 **셸 전사**다. `rposition` 이 초안 안의 `❯` 줄을
    ///      마커 줄로 골랐고, 그 아래는 진짜 입력 상자라 강한 증거가 섰다.
    ///   ⓑ 변이 B — 초안 **첫 행이 괘선** 이다(붙여넣은 표·박스). `trailer[0]` 한 줄만 보고
    ///      강한 증거가 섰다.
    /// 가용성 대조군은 실측 두 장이다 — 2.1.263 상자(사용자 statusLine 포함) · 2.1.241 꼬리 없는
    /// 유휴 프롬프트. 조인 방향이 실측을 깨면 좌석이 리셋 자격을 영영 잃는다.
    #[test]
    fn reflect_r2_pasted_marker_and_rule_drafts_are_not_an_empty_edit_region() {
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        // ⓐ 변이 A — 붙여넣은 셸 전사의 마지막 줄이 빈 프롬프트다.
        let variant_a = format!(
            "  prev output\n{rule}\n❯ \n  $ ls -la\n  total 24\n  ❯ \n{rule}\n  ⏵⏵ bypass permissions on\n"
        );
        // ⓑ 변이 B — 초안 첫 행이 괘선 모양이고 그 아래로 초안이 이어진다.
        let variant_b = format!(
            "  prev output\n{rule}\n❯ \n{rule}\n  | 붙여넣은 표의 한 행 |\n{rule}\n  ⏵⏵ bypass permissions on\n"
        );
        // ⓑ' codex 설계 검토 반례 — 초안이 **허용 모양으로만** 끝난다(괘선 두 장).
        let variant_b2 = format!("❯ \n{rule}\n{rule}\n  ? for shortcuts\n");
        // ⓑ'' 같은 반례 — 초안이 상태줄 모양이고 그 아래에 진짜 상자 테두리가 있다.
        let variant_b3 = format!("❯ \n  ? for shortcuts\n{rule}\n  ? for shortcuts\n");
        for (name, screen) in [
            ("A/셸 전사", &variant_a),
            ("B/괘선 초안", &variant_b),
            ("B'/괘선 두 장", &variant_b2),
            ("B''/상태줄 초안", &variant_b3),
        ] {
            assert!(
                !composer_edit_region_empty(screen, "❯", None),
                "{name}: 초안이 살아 있는데 '빈 편집 영역' 으로 읽힌다 — stale 리셋이 그 초안을 지운다"
            );
            assert!(
                !composer_layout_positive(screen, "❯", None),
                "{name}: 초안 화면이 강한 레이아웃 증거로 세어졌다(alt-screen 배달 자격이 열린다)"
            );
        }
        // 가용성 대조군 ① 실측 2.1.263 — 상자 + **사용자 statusLine** + 상태 바.
        //   (statusLine 출력에는 고정 문법이 없다 — 꼬리 줄 전량을 위젯 문법으로 검사하면 여기서
        //    회귀한다는 것이 codex 설계 검토 2026-09-10 의 실측 반례였다.)
        assert!(
            composer_layout_positive(fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT, "❯", None),
            "실측 2.1.263 상자가 강한 증거를 잃었다(리셋·배달 자격 영구 상실)"
        );
        assert!(
            composer_edit_region_empty(fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT, "❯", None),
            "실측 2.1.263 빈 composer 가 리셋 자격을 잃었다"
        );
        // 가용성 대조군 ② 실측 2.1.241 — 꼬리가 비었다(마커가 마지막 문면).
        assert!(
            composer_edit_region_empty(fixtures::LIVE_TUI_AT_PROMPT, "❯", None),
            "실측 2.1.241 빈 composer 가 리셋 자격을 잃었다"
        );
    }

    /// ★(0.14.31 · 성찰 확인 · blocking) **문단이 둘 이상인 붙여넣기 초안이 R2 방어를 뚫었다.**
    ///
    /// 【사슬】 `marker_row_is_composer_row` 는 고른 마커 줄에서 위로 훑다가 **첫 빈 줄**에서 멎고
    /// "이 위는 입력 상자 밖" 이라고 참을 돌려줬다. 그런데 사람이 붙여넣는 초안에는 문단 구분
    /// 빈 줄이 흔하다 — `❯ 초안 첫 문단` / `초안 둘째 줄` / **빈 줄** / `❯`(전사 안의 프롬프트) /
    /// 괘선 / 상태줄. `rposition` 이 마지막 `❯` 를 고르고, 바로 위가 빈 줄이라 진짜 composer 행을
    /// **보지도 않고** 강한 증거가 선다. 그 뒤는 R2 가 닫으려던 그대로다:
    /// `composer_edit_region_empty`=참 → `maybe_reset_stale_pending_input` 이 `pending_input_bytes`
    /// 를 0 으로 지움 → 다음 배달이 사람 초안과 한 줄로 합쳐 제출(교차오염).
    ///
    /// 상자가 있는 레이아웃(2.1.263)과 없는 레이아웃(2.1.241)에서 각각 잰다 — 두 갈래
    /// (`trailer_is_closed_box` ⓐ·ⓑ)가 모두 이 구멍으로 열렸다.
    #[test]
    fn reflect_r2_blank_line_inside_a_pasted_draft_is_not_a_block_boundary() {
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        // ⓐ 상자 레이아웃 — 붙여넣은 전사의 마지막 줄이 빈 프롬프트이고, 그 위가 문단 구분 빈 줄이다.
        let boxed = format!(
            "  prev output\n{rule}\n❯ 아래는 붙여넣은 전사입니다\n  $ ls -la\n\n  ❯ \n{rule}\n  ⏵⏵ bypass permissions on\n"
        );
        // ⓑ 상자 없는 레이아웃(2.1.241 계열) — 꼬리가 상태줄 하나다.
        let flat = "  prev output\n❯ \n  초안 첫 줄\n\n  ❯ \n  ? for shortcuts\n".to_string();
        // ⓒ 빈 줄이 **공백만 있는 줄**이어도 같다(ConPTY 우측 패딩 렌더).
        let padded = format!(
            "  prev output\n{rule}\n❯ 초안\n   \n  ❯ \n{rule}\n  ⏵⏵ bypass permissions on\n"
        );
        // ⓓ CRLF 렌더에서도 같다.
        let crlf = format!(
            "  prev output\r\n{rule}\r\n❯ 초안\r\n\r\n  ❯ \r\n{rule}\r\n  ⏵⏵ bypass permissions on\r\n"
        );
        for (name, screen) in [
            ("상자/문단 빈 줄", &boxed),
            ("상자 없음/문단 빈 줄", &flat),
            ("공백만 있는 줄", &padded),
            ("CRLF", &crlf),
        ] {
            assert!(
                !composer_edit_region_empty(screen, "❯", None),
                "{name}: 붙여넣기 초안이 살아 있는데 '빈 편집 영역' 으로 읽힌다 — stale 리셋이 그것을 지우고 큐 본문과 합친다"
            );
            assert!(
                !composer_layout_positive(screen, "❯", None),
                "{name}: 초안 화면이 강한 레이아웃 증거로 세어졌다(alt-screen 배달 자격이 열린다)"
            );
        }
        // ── 가용성 대조군(조이는 방향 하나인가) ────────────────────────────────────
        // ① 마커 **위**가 상자 테두리면 그 위에 무엇이 있든 첫 걸음에서 멎는다(실측 2.1.263 형상).
        let idle_with_blank_above =
            format!("  prev output\n\n  붙여넣은 문단\n{rule}\n❯ \n{rule}\n  ⏵⏵ bypass permissions on\n");
        assert!(
            composer_edit_region_empty(&idle_with_blank_above, "❯", None),
            "상자 테두리 위의 문면 때문에 빈 composer 가 리셋 자격을 잃었다(기아)"
        );
        // ② 실측 두 장은 그대로다.
        assert!(
            composer_edit_region_empty(fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT, "❯", None),
            "실측 2.1.263 빈 composer 가 리셋 자격을 잃었다"
        );
        assert!(
            composer_layout_positive(fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT, "❯", None),
            "실측 2.1.263 상자가 강한 증거를 잃었다"
        );
        assert!(
            composer_edit_region_empty(fixtures::LIVE_TUI_AT_PROMPT, "❯", None),
            "실측 2.1.241 빈 composer 가 리셋 자격을 잃었다"
        );
        // ③ 마커가 하나뿐인 평범한 유휴 화면(빈 줄이 위에 있어도) — 그대로 참이다.
        assert!(
            composer_edit_region_empty("  prev output\n\n❯ \n  ? for shortcuts\n", "❯", None),
            "마커가 하나뿐인 유휴 화면이 막혔다(기아)"
        );
    }

    /// ★[수렴 R2 · reviewer-claude minor(H-WIN)] **ConPTY 문면에서도 상태줄 문법이 성립한다.**
    ///
    /// 기존 H-WIN 5검체(`conpty_rendered_modal_variants_are_held`)는 `modal_signature` 만 잰다 —
    /// 상태줄 형상은 ConPTY 로 한 번도 재지 않았다. 새 판정은 장식 글리프(`⏵`·`←`·`·`)와 **열 패딩**
    /// 에 의존하는 구조라, CRLF 개행과 우측 패딩이 그 축을 깨는지 여기서 못 박는다.
    /// (`windows-health.yml` 의 `readiness::` 필터가 이 검체를 ConPTY 축에 자동 포함한다 · §B-8.)
    #[test]
    fn h_win_status_row_survives_crlf_and_right_padding() {
        for (name, row) in [
            ("2.1.263", "  ⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents"),
            ("2.1.241", "? for shortcuts                                    Gemini 3.8 Flash · hig"),
        ] {
            // 우측 패딩(콘솔 셀 채움) + CRLF — 두 축이 함께 걸린 문면이 실제 ConPTY 렌더다.
            let padded = format!("{row}{}", " ".repeat(12));
            let screen = format!("  prev output\r\n❯ \r\n{padded}\r\n");
            assert!(
                composer_edit_region_empty(&screen, "❯", None),
                "{name}: CRLF+우측 패딩 렌더에서 실측 상태줄이 경계로 서지 못한다"
            );
            assert!(
                composer_layout_positive(&screen, "❯", None),
                "{name}: CRLF+우측 패딩 렌더에서 강한 레이아웃 증거가 사라졌다"
            );
            // 같은 렌더에서 사람 문장은 여전히 경계가 아니다(조인 방향의 대조).
            let draft = format!("  prev output\r\n❯ \r\n  shift+tab does what?{}\r\n", " ".repeat(12));
            assert!(
                !composer_edit_region_empty(&draft, "❯", None),
                "{name}: CRLF 렌더에서 영문 초안이 경계로 인정됐다"
            );
        }
    }

    /// ★[triage 2026-09-08 · 판정서 요구 "가용성 대조군"] **실측 상태줄은 그대로 경계로 선다.**
    ///
    /// §WP5-06 의 수리는 조이는 방향이므로, 조여진 뒤에도 실측 문면이 통과하는지를 같은 자리에서
    /// 잰다(막는 쪽으로만 틀린다 ≠ 다 막는다). 대조는 셋이다:
    ///   ⓐ 2.1.263 실측 `⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents`
    ///   ⓑ 2.1.241 실측 `? for shortcuts`
    ///   ⓒ 같은 토큰이 든 **사람 문장**(한글·장식 없음)은 여전히 경계가 아니다 — 이것이 없으면
    ///      이 검체는 "다 통과시키면 통과한다" 는 동어반복이 된다.
    #[test]
    fn triage_wp5_measured_status_rows_still_close_the_edit_region() {
        for (name, status) in [
            // impl/R2-WP5-queue-screens-1349.txt :85·:127·:192·:253 실측 전사(읽기 전용 read-screen)
            ("2.1.263", "  ⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents"),
            ("2.1.263/shells", "  ⏵⏵ bypass permissions on · 2 shells, 1 monitor · ← for agents"),
            ("2.1.241", "  ? for shortcuts"),
            (
                "gemini/열패딩",
                "? for shortcuts                                                    Gemini 3.8 Flash · hig",
            ),
        ] {
            let screen = format!("  이전 출력
❯ 
{status}
");
            assert!(
                composer_edit_region_empty(&screen, "❯", None),
                "{name}: 실측 상태줄이 편집 영역의 경계로 서지 못한다(리셋이 영영 안 걸린다)"
            );
            assert!(
                composer_layout_positive(&screen, "❯", None),
                "{name}: 실측 상태줄이 강한 레이아웃 증거로 서지 못한다"
            );
        }
        // ⓒ 같은 토큰 · 사람 문장 = 경계 아님(조인 방향이 실제로 조여져 있는가).
        for draft in [
            "  bypass permissions 를 끄고 싶다",
            "  shift+tab that toggles modes",
            "  ? for shortcuts is missing on my screen",
        ] {
            let screen = format!("  이전 출력
❯ 
{draft}
");
            assert!(
                !composer_edit_region_empty(&screen, "❯", None),
                "사람 문장 {draft:?} 이 편집 영역의 경계로 인정됐다"
            );
        }
    }

    #[test]
    fn r6_choice_tail_boundary_and_end_are_exact() {
        let trust = MODAL_CHOICE_LABELS[0];
        let split = trust.char_indices().rev().nth(2).expect("접을 라벨은 세 문자 이상이어야 한다").0;
        let (head, rest) = trust.split_at(split);
        let folded_tail = format!("{rest} ✔");
        let partial_label = format!("  {}", trust.rsplit_once(' ').expect("라벨에 단어 경계가 필요하다").0);
        let exit = MODAL_CHOICE_LABELS[2];
        let cut_at = exit.char_indices().last().expect("종료 라벨은 비어 있지 않아야 한다").0;
        let clipped = &exit[..cut_at];
        let rule = "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN);
        let mut boundaries = vec![
            ("빈 줄".to_string(), String::new()),
            ("공백만 있는 줄".to_string(), " \t\r\u{2003}".to_string()),
            ("괘선".to_string(), format!("  {rule}  ")),
            ("번호 항목".to_string(), "  2. 다른 항목".to_string()),
            ("번호만 있는 항목".to_string(), "12.".to_string()),
            ("다른 선택 커서".to_string(), "  다음 ❯ 항목".to_string()),
        ];
        for token in PROMPT_TRAILER_TOKENS {
            boundaries.push((format!("상태줄 {token}"), format!("  ? {}  ", token.to_uppercase())));
            boundaries.push((
                format!("정규화 상태줄 {token}"),
                format!("  ? {}  ", token.to_uppercase().replace(' ', "\t  ")),
            ));
        }
        for (name, line) in &boundaries {
            assert!(is_choice_tail_boundary(line, None), "{name}: 경계 줄을 놓쳤다: {line:?}");
        }
        for line in [folded_tail.as_str(), partial_label.as_str(), "Welcome back", "  일반 출력 한 줄", "문장 속 ─ 기호"] {
            assert!(!is_choice_tail_boundary(line, None), "평문 또는 접힌 라벨 조각을 경계로 오인했다: {line:?}");
        }

        // find는 바이트 위치이므로 반드시 문자 수로 변환한다. 한글 머리말과 ❯가 혼동을 드러낸다.
        let check = |name: &str, screen: &str, end_byte: usize| {
            let expected_prefix = &screen[..end_byte];
            let expected_flat = expected_prefix.chars().filter(|c| !c.is_whitespace()).count();
            let mut lf_flat = None;
            for (render, text) in [("LF", screen.to_string()), ("CRLF", screen.replace('\n', "\r\n"))] {
                let raw: Vec<char> = text.chars().collect();
                let cursor = text.find('❯').map(|byte| text[..byte].chars().count()).unwrap_or(raw.len());
                let mut rendered_prefix = if render == "CRLF" {
                    expected_prefix.replace('\n', "\r\n")
                } else {
                    expected_prefix.to_string()
                };
                // 경계 직전 LF는 제외하지만 CRLF의 CR은 커서 블록 마지막 줄에 남는다.
                if render == "CRLF" && screen[end_byte..].starts_with('\n') {
                    rendered_prefix.push('\r');
                }
                let expected_end = rendered_prefix.chars().count();
                let actual_end = choice_tail_end(&raw, cursor, None);
                assert_eq!(actual_end, expected_end, "{name}/{render}: 원문 끝 인덱스가 틀렸다: {text:?}");
                let actual_flat = raw[..actual_end].iter().filter(|c| !c.is_whitespace()).count();
                assert_eq!(actual_flat, expected_flat, "{name}/{render}: 끝까지의 비공백 문자 수가 틀렸다");
                if let Some(lf) = lf_flat {
                    assert_eq!(actual_flat, lf, "{name}: LF와 CRLF의 flat 끝 위치가 다르다");
                } else {
                    lf_flat = Some(actual_flat);
                }
            }
        };

        for (name, boundary) in &boundaries {
            // 커서 행은 무조건 포함하고 바로 다음 경계는 포함하지 않는다.
            let row = format!("앞선 기록 한 줄\n  ❯ {clipped}");
            let screen = format!("{row}\n{boundary}\n무관한 후속 출력");
            let stop = screen[row.len()..].find('\n').expect("커서 행 다음 구분자가 필요하다") + row.len();
            check(&format!("커서 행에서 종료/{name}"), &screen, stop);

            // 접힌 완성 라벨과 체크 표시를 포함한 뒤에만 경계에서 멎어야 한다.
            let block = format!("앞선 기록 한 줄\n  ❯ {head}\n{folded_tail}");
            let screen = format!("{block}\n{boundary}\n무관한 후속 출력");
            check(&format!("접힌 확인 에코/{name}"), &screen, block.len());
        }

        let screen = format!("기록\n❯ {clipped}\nWelcome back\n  일반 출력 한 줄\n{rule}\n후속 출력");
        let stop = screen.find(&format!("\n{rule}")).expect("평문 뒤 괘선이 필요하다");
        check("여러 평문 줄을 지나 경계 앞 종료", &screen, stop);
        let screen = format!("기록\n❯ {head}\n{folded_tail}");
        check("접힌 라벨이 개행 없이 화면 끝에 도달", &screen, screen.len());
        let screen = format!("기록\n❯ {clipped}");
        check("커서 행이 개행 없이 종료", &screen, screen.len());
        let screen = format!("❯ {clipped}\n");
        check("마지막 개행 다음 빈 줄", &screen, screen.find('\n').expect("마지막 개행이 필요하다"));
        let screen = format!("❯ {rule}\nWelcome back");
        check("커서 행 자체의 경계 형상은 중단하지 않음", &screen, screen.len());
        let screen = "한글 기록\n❯";
        check("커서가 화면 마지막 문자", screen, screen.len());
        check("커서만 있는 화면", "❯", "❯".len());
        check("빈 화면의 cursor=0", "", "".len());

        let raw: Vec<char> = "한글 기록".chars().collect();
        assert_eq!(choice_tail_end(&raw, raw.len(), None), raw.len(), "cursor가 원문 끝이면 원문 길이를 반환해야 한다");
    }

    /// ★(0.14.31 · 리뷰 R1(R6회차) · codex blocking) **꼬리에 이어지는 무관한 줄이 잘린 선택기 거부를
    /// 취소하지 못한다.** R5 는 판정 재료를 "커서 뒤 화면 끝까지" 로 잡아 접힌 확인 에코 오탐은 막았지만,
    /// 그 대가로 아래에 괘선 한 줄만 그려져도(`❯ No, exi` + `────`) 서명이 통째로 사라졌다 — 그 프레임에서
    /// 준비 판정은 Ready{MarkerDelta} 였고 본문 + Return 이 **부분 렌더된 종료 선택지**로 나갔다.
    /// 지금은 선택 행 블록까지만 보고([`choice_tail_end`]), 완결된 라벨만 면제한다.
    #[test]
    fn r6_trailing_rows_do_not_cancel_the_clipped_choice_veto() {
        let gates = first_run_gates::builtin();
        let exit_cut: String = MODAL_EXIT_LABEL.chars().take(7).collect();
        // ⓐ codex 가 든 첫 프레임과 그 변주 — 경계 넷(괘선·빈 줄·번호 항목 행·다른 커서 행) 전부.
        let below = [
            ("괘선", "────────────────".to_string()),
            ("빈 줄 + 본문", format!("\n  이어지는 출력 한 줄")),
            ("번호 항목 행", "  2. 다른 항목".to_string()),
            ("다른 커서 행", "❯ ".to_string()),
            ("상태줄", " ⏵⏵ bypass permissions on (shift+tab to cycle)".to_string()),
        ];
        for (name, tail) in &below {
            let base = format!("❯ {exit_cut}\n{tail}\n");
            for (render, screen) in [("raw", base.clone()), ("crlf", crlf(&base))] {
                if first_run_gates::identify(&gates, &screen).is_some() {
                    panic!("{name}/{render}: 전제 붕괴 — 코퍼스가 식별하면 미등재 모달 축을 재지 못한다");
                }
                let sig = modal_signature(&screen)
                    .unwrap_or_else(|| panic!("{name}/{render}: 꼬리 한 줄에 거부가 취소됐다: {screen:?}"));
                assert!(
                    sig.kinds.contains(&"clipped-choice-row"),
                    "{name}/{render}: 잘린 선택기 규칙이 아니라 다른 규칙이 잡았다(계측 무효): {:?}",
                    sig.kinds
                );
                // 네 양성 증거 전부에서 보류다(증거 종류와 무관한 공통 거부).
                let v = judge(&boot_all_open(&screen, &gates));
                assert!(held_as(&v, MODAL_UNKNOWN_ID), "{name}/{render}: 보류가 아니다: {v:?}");
                let mut delta = obs(&screen, &screen, &gates);
                delta.agent_alive = Some(false);
                assert!(held_as(&judge(&delta), MODAL_UNKNOWN_ID), "{name}/{render}: 마커 델타 경로");
            }
        }
        // ⓑ 서명의 끝 좌표는 **블록 경계**다 — 화면 끝이 아니다. 스크롤백에 남은 잘린 선택기가
        //    라이브 프롬프트 아래에서 영구 전경으로 읽히면 큐 배달이 상시 기아가 된다(생애 창 축 ②).
        let live = fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT;
        let history = format!("❯ {exit_cut}\n────────────────\n{live}");
        let sig = modal_signature(&history).expect("스크롤백 잔상이 서명되지 않았다");
        let flat_len = first_run_gates::flatten(&history).chars().count();
        assert!(sig.flat_end < flat_len, "서명 끝이 화면 끝으로 고정돼 있다(역사 판정 불가)");
        let mut reinject = obs(&history, "", &gates);
        reinject.site = Site::Reinject;
        reinject.marker = Some("❯");
        reinject.tail_is_shell_prompt = None;
        reinject.bare_shell = None;
        reinject.idle_quiet = Some(true);
        assert_eq!(
            judge(&reinject),
            Verdict::Ready { evidence: Evidence::MarkerTail },
            "라이브 프롬프트 아래에 있는 **역사**가 재주입을 영구 보류시켰다(기아 방향 회귀)"
        );
        // 같은 문면이 **부트**에서는 보류다(부트 창은 상수 개방 — 관문 축과 같은 부호).
        assert!(held_as(&judge(&boot_all_open(&history, &gates)), MODAL_UNKNOWN_ID));
        // ⓒ 가용성 — 접힌 확인 에코는 아래에 무엇이 오든 모달이 아니다(2026-07-29 역방향 회귀).
        let trust = MODAL_CHOICE_LABELS[0];
        let head: String = trust.chars().take(21).collect();
        let rest: String = trust.chars().skip(21).collect();
        for tail in ["────────────────", "", "  2. 다른 항목"] {
            let echo = format!("❯ {head}\n{rest} ✔\n{tail}\n");
            assert_eq!(modal_signature(&echo), None, "접힌 확인 에코가 관문으로 오탐됐다: {echo:?}");
        }
        // ⓓ ★(0.14.31 · 리뷰 R2(R7회차) · codex blocking B1) **재핀(조여지는 방향)** — R6 은 여기서
        //    `None` 을 못 박아 "꼬리에 평문이 이어지면 거부가 사라진다" 를 잔여로 승인하고 있었다.
        //    그 프레임에 본문 + Return 이 나가면 커서는 **부분 렌더된 종료 선택지** 위다(좌석 사망).
        //    지금은 부분 라벨을 **행**에서 재고 완결 증거는 **블록 안**에서만 세므로 거부가 유지된다.
        //    ★꼬리가 우연히 라벨을 **완성**하는 경우(`No, exi` + `to continue …` = `No,exito…`)는
        //      종료 라벨 축(ⓐ `cursor-on-exit`)이 잡는다 — 거부는 유지되고 규칙만 다르다.
        for (tail, clipped_rule) in [
            ("  이어지는 출력", true),
            ("  다른 pane 의 로그 한 줄", true),
            ("to continue press enter", false),
        ] {
            let screen = format!("❯ {exit_cut}\n{tail}\n");
            for (render, screen) in [("raw", screen.clone()), ("crlf", crlf(&screen))] {
                let sig = modal_signature(&screen)
                    .unwrap_or_else(|| panic!("{render}/{tail:?}: 평문 꼬리 한 줄에 거부가 취소됐다"));
                if clipped_rule {
                    assert!(sig.kinds.contains(&"clipped-choice-row"), "{render}/{tail:?}: {:?}", sig.kinds);
                }
                assert!(
                    held_as(&judge(&boot_all_open(&screen, &gates)), MODAL_UNKNOWN_ID),
                    "{render}/{tail:?}: 판정이 보류가 아니다"
                );
            }
        }
        // ⓔ ★(리뷰 R2(R7회차) · claude major) 완결 증거의 좌표계도 **블록**이다 — 블록 경계 너머의
        //    글자가 라벨을 완성해도 면제가 아니다(`❯ No, exi⏎⏎to continue press enter`).
        for (name, label) in [("exit", MODAL_EXIT_LABEL), ("trust", MODAL_CHOICE_LABELS[0])] {
            let flat = first_run_gates::flatten(label);
            let n = flat.chars().count();
            let head: String = label.chars().take(label.chars().count() - 3).collect();
            let rest: String = flat.chars().skip(n - 3).collect();
            let screen = format!("❯ {head}\n\n{rest} 이어지는 문장\n");
            let sig = modal_signature(&screen)
                .unwrap_or_else(|| panic!("{name}: 경계 너머 글자가 완결 증거로 세어졌다: {screen:?}"));
            assert!(sig.kinds.contains(&"clipped-choice-row"), "{name}: {:?}", sig.kinds);
        }
    }

    #[test]
    fn modal_signature_recognizes_gate_widgets_including_clipped_and_wrapped_renders() {
        // ① 실측 관문 화면 — OAuth 코드 창(텍스트 입력 프롬프트 · 선택 위젯 없음)만 어휘 밖이다.
        //    그 창은 코퍼스(needle ∧ 인가 URL)가 잡고, URL 까지 잘린 경우는 받아들인 잔여다(HumanOnly ·
        //    Return 의 귀결은 재시도 루프이지 좌석 사망이 아니다).
        for &(id, screen) in GATE_SCREENS {
            let sig = modal_signature(screen);
            if id == "oauth-code" {
                assert!(sig.is_none(), "{id}: 텍스트 입력 창이 모달 어휘로 읽혔다");
            } else if id.starts_with("codex-") {
                // 0.15.3 UNIT-C: Codex screens are outside the (claude) modal vocabulary - the browser wait is text,
                //   the menu cursor is `>` (recorded). The corpus is their net, clipped menu included
                //   (codex_signin_screens_are_held_not_ready). Pinned as none so a vocabulary change is seen here.
                assert!(sig.is_none(), "{id}: modal vocabulary now reads a codex screen - revisit this pin");
            } else {
                assert!(sig.is_some(), "{id}: 관문 화면에서 모달 어휘를 못 봤다");
            }
        }
        // ② 잘린 폴더신뢰 — 질문 줄 소실 · 선택지 두 줄 + 푸터 / 푸터만 / 커서 행만.
        let two = clip_tail(fixtures::FOLDER_TRUST, 3);
        let sig = modal_signature(&two).expect("선택지+푸터");
        assert!(sig.kinds.contains(&"choice-row") && sig.kinds.contains(&"confirm-cancel-footer"));
        assert!(!sig.cursor_on_exit, "커서는 Yes 위인데 exit 위로 읽혔다");
        assert!(modal_signature(&clip_tail(fixtures::FOLDER_TRUST, 1)).is_some(), "푸터 한 줄");
        let cursor_row = fixtures::FOLDER_TRUST
            .lines()
            .find(|l| l.starts_with('❯'))
            .expect("커서 행");
        let sig = modal_signature(cursor_row).expect("커서 행 단독");
        assert!(sig.kinds.contains(&"cursor-on-numbered-item") && sig.kinds.contains(&"choice-row"));
        // ③ 잘린 테마·로그인 — 라벨은 어휘 밖이지만 **커서가 번호 항목 위**라는 사실이 잡는다.
        //    ★받아들인 잔여: 커서 행까지 잘려 번호 행만 남은 화면(`2. …` `3. …`)은 어휘 밖이다 —
        //    번호 목록은 정상 출력에도 흔해 그것을 모달로 읽으면 부트 라이브락 방향이다. pane 이
        //    2줄인 렌더는 실측에 없다(질문 줄이 밀려도 커서 행은 남는다 — dept-3 07:09 형태).
        for (id, base, keep) in [("theme", fixtures::THEME, 2usize), ("login-method", fixtures::LOGIN_METHOD, 3usize)] {
            let clipped = clip_tail(base, keep);
            assert!(
                first_run_gates::identify(&first_run_gates::builtin(), &clipped).is_none(),
                "{id}: 전제 붕괴 — 잘린 화면을 코퍼스가 식별한다면 이 검체는 모달 축을 재지 못한다"
            );
            let sig = modal_signature(&clipped)
                .unwrap_or_else(|| panic!("{id}: 잘린 선택기(커서+번호)를 놓쳤다:\n{clipped}"));
            assert!(sig.kinds.contains(&"cursor-on-numbered-item"), "{id}: {:?}", sig.kinds);
        }
        // ④ 커서가 종료 선택지 위 — 면책 창(실측) · 폴더신뢰에서 커서만 옮긴 화면(2.1.261 기본 포커스형).
        assert!(modal_signature(fixtures::TRUST_ECHO_THEN_DISCLAIMER).unwrap().cursor_on_exit);
        assert!(modal_signature(&with_cursor_on(fixtures::FOLDER_TRUST, 2)).unwrap().cursor_on_exit);
        // ⑤ 접힌 라벨(단어 경계 줄바꿈) + 푸터 부재 — 정규화 공간이 잡는다.
        let wrapped = drop_lines_containing(fixtures::FOLDER_TRUST, "Enter to confirm")
            .replace("Yes, I trust this folder", "Yes, I trust this\n   folder");
        assert!(
            wrapped.contains("this\n   folder"),
            "전제 붕괴: 라벨이 접히지 않았다"
        );
        let sig = modal_signature(&wrapped).expect("접힌 라벨");
        assert!(sig.kinds.contains(&"choice-row"), "{:?}", sig.kinds);
        // ⑥ 소수점은 선택 번호가 아니다.
        assert!(modal_signature("❯ 1.5 hours left\n").is_none());
    }

    /// ★(리뷰 R2 · codex blocking) 접힌 종료 라벨(`No, ex⏎it` · CRLF)도 커서-종료 벨트에 걸린다 — 코퍼스
    /// 식별은 평탄화라 그 화면을 여전히 폴더신뢰로 읽으므로, 벨트가 정규화 공간에 남아 있으면 allow 구멍이
    /// 열려 자동확인 Return 이 종료를 고른다(좌석 사망). 두 판정기의 매칭 공간이 같음을 못 박는다.
    #[test]
    fn wrapped_exit_label_keeps_the_cursor_on_exit_belt() {
        let gs = first_run_gates::builtin();
        let on_exit = with_cursor_on(fixtures::FOLDER_TRUST, 2);
        assert!(on_exit.contains("❯ 2. No, exit"), "전제: 커서가 No, exit 위\n{on_exit}");
        for (label, wrapped) in [
            ("LF 단어 안 접힘", on_exit.replace("No, exit", "No, ex\n   it")),
            ("CRLF 단어 안 접힘", on_exit.replace('\n', "\r\n").replace("No, exit", "No, ex\r\n   it")),
            ("쉼표 뒤 접힘", on_exit.replace("No, exit", "No,\n      exit")),
            ("열 정렬 패딩", on_exit.replace("No, exit", "No,   exit")),
        ] {
            let g = first_run_gates::identify(&gs, &wrapped)
                .unwrap_or_else(|| panic!("{label}: 전제 붕괴 — 코퍼스가 접힌 폴더신뢰를 식별하지 못한다\n{wrapped}"));
            assert_eq!(g.id, "folder-trust", "{label}");
            let sig = modal_signature(&wrapped).unwrap_or_else(|| panic!("{label}: 모달 어휘를 못 봤다"));
            assert!(
                sig.cursor_on_exit,
                "{label}: 접힌 종료 라벨이 벨트를 지나쳤다 — 자동확인 Return 이 종료를 고른다\n{wrapped}"
            );
            assert!(sig.kinds.contains(&"cursor-on-exit"), "{label}: {:?}", sig.kinds);
            assert!(sig.kinds.contains(&"choice-row"), "{label}: 접힌 라벨이 선택지 행으로 안 읽혔다 {:?}", sig.kinds);
        }
        // 단어 안에서 접힌 긍정 라벨도 선택지 행이다(평탄화 검색 · 앞 경계는 정규화 공간).
        let wrapped_yes = fixtures::FOLDER_TRUST.replace("Yes, I trust this folder", "Yes, I tru\n   st this folder");
        assert!(wrapped_yes.contains("tru\n   st"), "전제: 접힘");
        let sig = modal_signature(&wrapped_yes).expect("접힌 긍정 라벨");
        assert!(sig.kinds.contains(&"choice-row"), "{:?}", sig.kinds);
        assert!(!sig.cursor_on_exit, "커서는 Yes 위");
        // 반례: 라벨이 잘려 `No, exi` 로 끝나면 **종료 확정은 아니다**(부정 증거가 없다). 그 화면에서 allow 구멍이
        //   열리지 않는 근거는 이 플래그가 아니라 양성 증거 술어(`cursor_resolves_to_label` · 리뷰 R3)다 —
        //   `inject_guard::allow_hole_needs_the_cursor_on_the_gate_action_label` 이 그 경로를 직접 잰다.
        let cut = on_exit.replace("No, exit", "No, exi");
        let sig = modal_signature(&cut).expect("커서 행");
        assert!(!sig.cursor_on_exit && sig.kinds.contains(&"cursor-on-numbered-item"), "{:?}", sig.kinds);
        // 좌표: 종료 라벨·푸터의 끝은 평탄화 좌표다(생애 창 재료) — 푸터가 마지막 줄이라 화면 끝과 같다.
        let sig = modal_signature(&on_exit.replace("No, exit", "No, ex\r\n   it")).expect("접힌 종료");
        assert_eq!(sig.flat_end, first_run_gates::flatten(&on_exit).chars().count(), "flat_end 가 평탄화 좌표가 아니다");
        // 반례: 평탄화가 본문의 우연한 토큰을 종료 라벨로 오독하지 않는다 — 앞에 `N.` 경계·커서가 없다.
        assert!(modal_signature("$ grep -c No,exit log.txt\n0\n❯ \n").is_none());
        // ★받아들인 잔여(codex 설계 검토): `2.No,exit-code …` 처럼 번호 경계 뒤에 라벨이 붙은 본문은 선택지 행으로
        //   읽혀 **보류**된다 — 비대칭 원칙(오탐의 귀결은 보류)상 허용하며, 보류를 풀려고 뒤 경계를 요구하면 접힌
        //   라벨(`No, ex⏎it`)을 다시 놓친다. 여기 박제해 두어 누가 "완화" 하면 검체가 말하게 한다.
        let sig = modal_signature("nothing to commit\n  2.No,exit-code is not a flag\n").expect("받아들인 잔여");
        assert!(sig.kinds == vec!["choice-row"] && !sig.cursor_on_exit, "{:?}", sig.kinds);
    }

    /// ★(0.14.31 · 리뷰 R4) **두 스캐너의 좌표 파리티** — 렌더 변형 5종(LF · CRLF · NBSP · 단어 안 접힘 ·
    /// 열 정렬 패딩) × 사례 3종(종료 커서 · 액션 커서 · 잘린 종료 커서)에서 `modal_signature` 의
    /// `cursor_on_exit` 와 `cursor_resolves_to_label` 이 **같은 사실**을 낸다. 두 소비처가 갈리면 벨트에
    /// 구멍이 생긴다(R2 blocking 의 그 자리) — 스캐너·좌표계가 하나라는 계약을 렌더 축으로 잰다.
    ///
    /// ★출처: codex gpt-6-astra 위임 산출(`impl/codex/R1-WP1-HF-r4-parity-tests.rs`) · 전행 검토 후 채택
    ///   (프로덕션 무접촉 · stdlib 만 · 도우미 재사용 · 문면 사본 0 · 전제 붕괴를 단언 실패와 구별해 panic).
    #[test]
    fn modal_and_confirm_scanners_agree_across_render_variants() {
        let anchors_owned = trust_anchors();
        let anchors: Vec<&str> = anchors_owned.iter().map(String::as_str).collect();
        let gates = first_run_gates::builtin();
        let exit = MODAL_EXIT_LABEL;
        let action = "Yes, I trust this folder";
        let on_exit = with_cursor_on(fixtures::FOLDER_TRUST, 2);
        let on_action = with_cursor_on(fixtures::FOLDER_TRUST, 1);
        let clipped_exit = exit
            .strip_suffix('t')
            .unwrap_or_else(|| panic!("LF / 잘림 전제 붕괴: 종료 라벨 끝이 t가 아니다\n{on_exit}"));
        let on_clipped_exit = on_exit.replace(exit, clipped_exit);

        for variant in ["LF", "CRLF", "NBSP", "단어 안 접힘", "열 정렬 패딩"] {
            // 커서를 먼저 옮긴다. with_cursor_on의 행 재조립이 CRLF를 지우지 않게 한다.
            // 잘림도 렌더 변형 전에 적용해 접힌 종료 라벨까지 반드시 한 글자 자른다.
            for (case, base, label, expected_exit, expected_resolution) in [
                ("종료 커서", &on_exit, exit, true, true),
                ("액션 커서", &on_action, action, false, true),
                ("잘린 종료 커서", &on_clipped_exit, exit, false, false),
            ] {
                let screen = match variant {
                    "LF" => base.clone(),
                    "CRLF" => base.replace('\n', "\r\n"),
                    "NBSP" => base.replace(". ", ".\u{a0}"),
                    "단어 안 접힘" => base
                        .replace("No, ex", "No, ex\n   ")
                        .replace("Yes, I tru", "Yes, I tru\n   "),
                    "열 정렬 패딩" => base.replace(". ", ".    "),
                    _ => panic!("{variant} / {case}: 알 수 없는 렌더 변형\n{base}"),
                };
                if variant != "LF" {
                    assert_ne!(
                        &screen, base,
                        "{variant} / {case}: 렌더 변형이 적용되지 않았다\n{screen}"
                    );
                }
                let gate = first_run_gates::identify(&gates, &screen).unwrap_or_else(|| {
                    panic!("{variant} / {case}: 전제 붕괴 — 코퍼스 식별 실패\n{screen}")
                });
                if gate.id != "folder-trust" {
                    panic!(
                        "{variant} / {case}: 전제 붕괴 — folder-trust 대신 {} 식별\n{screen}",
                        gate.id
                    );
                }
                let sig = modal_signature(&screen).unwrap_or_else(|| {
                    panic!("{variant} / {case}: 전제 붕괴 — 모달 서명 없음\n{screen}")
                });
                assert_eq!(
                    sig.cursor_on_exit, expected_exit,
                    "{variant} / {case}: modal_signature의 종료 커서 판정 불일치\n{screen}"
                );
                assert_eq!(
                    cursor_resolves_to_label(&screen, label, &anchors),
                    expected_resolution,
                    "{variant} / {case}: cursor_resolves_to_label({label:?}) 판정 불일치\n{screen}"
                );
            }
        }
    }


    /// 폴더신뢰 관문의 질문 문면(코퍼스 소유 · 사본 0) — 검체가 쓰는 선택 블록 경계 재료.
    fn trust_anchors() -> Vec<String> {
        first_run_gates::builtin()
            .into_iter()
            .find(|g| g.id == "folder-trust")
            .expect("코퍼스에 folder-trust")
            .needles
    }

    /// ★(0.14.31 · 리뷰 R3·R4 · codex blocking) 양성 증거 술어 — 커서가 **그 라벨 전문** 위에 있고 **활성 선택
    /// 블록에 경쟁 커서가 없을 때만** 참. 잘린 라벨·번호 없는 잘림·점 뒤 공백 없는 렌더·커서 부재·모호
    /// (양성+미해소 커서 공존)는 전부 거짓이어야 한다(구멍이 닫히는 방향).
    #[test]
    fn cursor_resolution_needs_the_complete_label_and_no_competing_cursor() {
        let yes = "Yes, I trust this folder";
        let exit = MODAL_EXIT_LABEL;
        let anchors_owned = trust_anchors();
        let anchors: Vec<&str> = anchors_owned.iter().map(|s| s.as_str()).collect();
        let resolves = |screen: &str, label: &str| cursor_resolves_to_label(screen, label, &anchors);
        // 양성: 실측 화면 · 접힌 라벨 · CRLF · 열 정렬 패딩 · 번호 없는 커서.
        for (label, screen) in [
            ("실측 폴더신뢰", fixtures::FOLDER_TRUST.to_string()),
            ("접힌 라벨", fixtures::FOLDER_TRUST.replace("Yes, I trust this folder", "Yes, I tru\n   st this folder")),
            ("CRLF", fixtures::FOLDER_TRUST.replace('\n', "\r\n")),
            ("열 정렬 패딩", fixtures::FOLDER_TRUST.replace("Yes, I trust", "Yes,   I  trust")),
            ("번호 없는 커서", fixtures::FOLDER_TRUST.replace("❯ 1. Yes", "❯ Yes")),
        ] {
            assert!(resolves(&screen, yes), "{label}: 액션 라벨 위 커서를 못 봤다\n{screen}");
        }
        // 음성: 잘림 3종 · 커서 부재 · 다른 행 위 커서 · 빈 라벨.
        let on_exit = with_cursor_on(fixtures::FOLDER_TRUST, 2);
        for (label, screen, needle) in [
            ("잘린 번호 종료", on_exit.replace("No, exit", "No, exi"), exit),
            ("점 뒤 공백 없음", on_exit.replace("❯ 2. No, exit", "❯ 2.No, exi"), exit),
            ("번호 없는 잘림", on_exit.replace("❯ 2. No, exit", "❯ No, exi"), exit),
            ("커서 부재", on_exit.replace("❯ 2. No, exit", "  2. No, exit"), exit),
            ("커서는 다른 행", fixtures::FOLDER_TRUST.to_string(), exit),
            ("잘린 액션 라벨", fixtures::FOLDER_TRUST.replace("Yes, I trust this folder", "Yes, I trust this fold"), yes),
        ] {
            assert!(!resolves(&screen, needle), "{label}: 불완전/무관한 라벨이 양성으로 읽혔다\n{screen}");
        }
        assert!(!resolves(fixtures::FOLDER_TRUST, ""), "빈 라벨이 양성이다");
        assert!(!resolves(fixtures::FOLDER_TRUST, "   "), "공백 라벨이 양성이다");
        // 커서 부재 화면(건강한 셸·에코)에서는 어떤 라벨도 양성이 아니다.
        assert!(!resolves(fixtures::READY_SHELL, yes));
        assert!(!resolves("Yes, I trust this folder ✔\n", yes), "확인 에코가 선택으로 읽혔다");
        // 종료 라벨 전문 위 커서는 `modal_signature` 의 `cursor_on_exit` 와 **같은 사실**이다(스캐너 1개).
        assert!(resolves(&on_exit, exit) && modal_signature(&on_exit).unwrap().cursor_on_exit);

        // ── ★(리뷰 R3b·R4 · codex blocking) **모호는 양성을 이긴다** — 액션 라벨 위 커서가 있어도 선택 블록 안에
        //    해소되지 않은 다른 커서가 있으면 어느 쪽이 실제 선택인지 모른다(부분 렌더·잔상). 전부 거짓.
        //    R4 가 더한 것: 어휘로 면제하던 짧은 잘림(`❯ No` · `❯ No,` · `❯ N`)과 **다음 줄로 접힌** 선택지
        //    (`❯⏎  No` — 종전 규칙은 '행이 비었다' 로 읽어 면제했다), 그리고 질문 재출현 잔상.
        let mut ambiguous: Vec<(String, String)> = vec![
            // codex R3b 반례 그대로: 두 행 모두 커서 · 두 번째는 잘려 `cursor_on_exit` 도 못 세운다.
            ("잘린 종료 커서 공존".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ 2. No, exi")),
            ("번호 없는 잘린 종료 커서 공존".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ No, exi")),
            ("점 뒤 공백 없는 종료 커서 공존".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ 2.No, exi")),
            // 코퍼스 어휘 밖의 잘린 선택지라도 **번호 커서**면 경쟁이다(테마·새기능 화면의 부분 렌더).
            ("번호 커서 + 미상 라벨".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ 2. Someth")),
            // ★(R4) 어휘 앞머리 4자에 못 미치는 잘림 — 종전 규칙이 전부 면제하던 자리.
            ("두 글자 잘림".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ No")),
            ("쉼표까지 잘림(뒤에 푸터)".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ No,")),
            ("번호만 남음".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ 2")),
            ("한 글자".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ N")),
            // ★(R4 · codex) 다음 줄로 접힌 선택지 — 커서 **행**은 비었지만 화면에는 라벨이 이어진다.
            ("다음 줄로 접힌 선택지".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯\n  No")),
            // ★(R4 · codex) 재그리기 잔상: 질문 조각이 먼저 나오고 그 뒤에 미해소 커서, 다시 질문·해소 커서.
            // ★문면 리터럴 사본 금지(H-READY-13) — 질문 조각은 **코퍼스에서** 읽는다.
            ("질문 재출현 + 앞선 잔상 커서".into(),
             format!("{}\n❯ No\n{}", anchors[0], fixtures::FOLDER_TRUST)),
        ];
        // 종료 라벨이 완전히 보이는 경쟁 행(부정 증거까지 서는 화면)도 당연히 거짓이다.
        ambiguous.push(("종료 커서 공존(전문)".into(), fixtures::FOLDER_TRUST.replace("\x20 2. No, exit", "❯ 2. No, exit")));
        for (label, screen) in &ambiguous {
            assert!(
                !resolves(screen, yes),
                "{label}: 모호한 화면에서 구멍이 열렸다(그 Return 이 종료를 누를 수 있다)\n{screen}"
            );
        }
        // 그러나 **선택 블록 밖·라벨 없음** 커서는 경쟁이 아니다 — 관문 문면이 시작되기 전의 셸 잔상과
        // 화면 꼬리의 빈 입력 프롬프트까지 경쟁으로 세우면 그 사용자들에게 자동확인이 영영 열리지 않는다.
        for (label, screen) in [
            ("질문 앞 셸 프롬프트 잔상", format!("~/work ╰─❯ ls -al\n{}", fixtures::FOLDER_TRUST)),
            ("질문 앞 부트 로그 커서", format!("❯ claude --dangerously-skip-permissions\n{}", fixtures::FOLDER_TRUST)),
            ("빈 입력 상자 꼬리", format!("{}❯ \n", fixtures::FOLDER_TRUST)),
            ("실측 NBSP 꼬리", format!("{}❯\u{a0}\n", fixtures::FOLDER_TRUST)),
        ] {
            assert!(
                resolves(&screen, yes),
                "{label}: 선택기가 아닌 커서를 경쟁으로 세워 자동확인이 닫혔다\n{screen}"
            );
        }
        // ★anchor 를 못 찾으면 화면 전체가 블록이다(fail-closed) — 질문 없는 화면에서는 셸 잔상도 경쟁이다.
        assert!(
            !cursor_resolves_to_label(&format!("~/work ╰─❯ ls -al\n❯ 1. {yes}\n"), yes, &anchors),
            "질문이 없는 화면에서 블록 경계를 임의로 넓혔다(fail-closed 위반)"
        );
        assert!(
            !cursor_resolves_to_label(&format!("~/work ╰─❯ ls -al\n{}", fixtures::FOLDER_TRUST), yes, &[]),
            "anchor 빈 목록에서 블록을 화면 전체로 보지 않았다(면제가 넓어졌다)"
        );
        // 경쟁 판정의 순수 술어 직접 실행 — 번호 커서 · 라벨 유무 · 블록 경계.
        let probe = |line: &str, block: usize| -> bool {
            let f = screen_frame(line);
            let rows = cursor_rows(&f, None);
            assert_eq!(rows.len(), 1, "전제: 커서 1개\n{line}");
            cursor_row_competes(&rows[0], &f.flat, block)
        };
        assert!(probe("❯ 2. Anything at all", 0), "번호 커서가 경쟁이 아니다");
        assert!(probe("❯ No, exi", 0), "잘린 종료 라벨이 경쟁이 아니다");
        assert!(probe("❯ N", 0), "한 글자 잘림이 경쟁이 아니다");
        assert!(probe("❯ ls -al", 0), "블록 안의 셸 명령 잔상이 경쟁이 아니다(어휘로 면제했다)");
        assert!(!probe("❯ ls -al", 99), "블록보다 앞의 커서가 경쟁이다");
        assert!(!probe("❯ ", 0), "라벨 없는 빈 입력 상자가 경쟁이다");
        assert!(!probe("❯\u{a0}", 0), "NBSP 꼬리가 경쟁이다");
        assert!(probe("❯\n  No", 0), "다음 줄로 접힌 선택지가 경쟁이 아니다");
        // 점 뒤 공백 없는 번호 행은 경쟁(ⓐ') · 소수는 아니다(엄격 파서의 `1.5 hours` 배제와 같은 방향).
        //   ★번호 축은 **위치 무관**이다(블록보다 앞이어도 선택기의 행이다).
        assert!(probe("❯ 2.No, exi", 99), "점 뒤 공백 없는 번호 행이 경쟁이 아니다");
        assert!(probe("❯ 12.Someth", 99), "두 자리 번호 행이 경쟁이 아니다");
        assert!(probe("❯ 2. Dark mode", 99), "번호 커서가 블록 밖이라고 면제됐다");
        assert!(!probe("❯ 1.5 hours", 99), "소수가 번호 행으로 읽혔다");
    }

    #[test]
    fn modal_signature_ignores_confirmation_echo_and_healthy_screens() {
        // ★2026-07-29 킬체인 역방향 — 통과 직후의 확인 에코는 모달이 아니다(보류하면 부트 라이브락).
        let echo = "Yes, I trust this folder ✔\n";
        assert!(modal_signature(echo).is_none(), "확인 에코 한 줄이 모달로 읽혔다");
        let echo_then_welcome = format!("{echo}{}", fixtures::HEALTHY_WELCOME_BOX);
        assert!(modal_signature(&echo_then_welcome).is_none(), "에코 + 환영 배너가 모달로 읽혔다");
        let echo_then_live = format!("{echo}{}", fixtures::LIVE_TUI_AT_PROMPT);
        assert!(modal_signature(&echo_then_live).is_none());
        // 건강한 화면 전량 — 관문이 아닌 화면 표에서 **진짜 모달·본문 표**를 뺀 나머지.
        // ★(0.14.31 · 리뷰 R1) 두 표를 **이어서** 돈다: `NON_GATE_SCREENS`(프로덕션 수리기의 입력 =
        //   그 화면에서 주입이 옳은 화면)와 `MEASURED_NON_CORPUS_MODALS`(검체 전용 = 코퍼스 밖 모달).
        //   표를 가른 뒤에도 **모달 판정의 기대표는 하나**여야 한다 — 갈라 두면 어느 한쪽의 회귀가
        //   조용히 통과한다.
        for &(id, screen) in fixtures::NON_GATE_SCREENS
            .iter()
            .chain(fixtures::MEASURED_NON_CORPUS_MODALS)
        {
            // ★(0.14.31 · WP-1 H-2) 실측 벤더 모달(2.1.261 커스텀 API 키 확인창)은 코퍼스 밖이지만
            //   `Enter to confirm` ∧ `Esc to cancel` 푸터가 전경이라 모달이다.
            let expect_modal = matches!(
                id,
                "audit-log-line" | "live-permission-prompt" | "custom-api-key-modal-2.1.261"
            );
            assert_eq!(
                modal_signature(screen).is_some(),
                expect_modal,
                "{id}: 모달 판정이 기대와 다르다\n{screen}"
            );
        }
        assert!(modal_signature(HEALTHY_BANNER).is_none(), "Windows 실측 정상 배너가 모달로 읽혔다");
        assert!(modal_signature("").is_none());
    }

    /// ★codex P0 봉인 — 잘린 관문 + 신규 `❯` 가 **마커 델타**로 Ready 가 되던 경로. 그리고 밸브·
    /// 마커 화면·시간 폴백 어느 증거가 열려도 같은 화면은 보류다(증거 종류와 무관).
    #[test]
    fn unknown_modal_is_held_regardless_of_evidence_kind() {
        let gates = first_run_gates::builtin();
        let clipped = clip_tail(fixtures::FOLDER_TRUST, 3);
        assert!(
            first_run_gates::identify(&gates, &clipped).is_none(),
            "전제 붕괴: 코퍼스가 잘린 관문을 식별한다면 이 검체는 두 번째 거부를 재지 못한다"
        );
        // 마커 델타 — 잘린 관문의 선택 커서가 신규 출현분에 실렸다(실측 결함의 정확한 형태).
        let mut o = obs(&clipped, &clipped, &gates);
        o.agent_alive = Some(false);
        match judge(&o) {
            Verdict::GateHeld { gate_id, vetoed, human_only, .. } => {
                assert_eq!(gate_id, MODAL_UNKNOWN_ID);
                assert_eq!(vetoed, Some(Evidence::MarkerDelta), "종전 판정의 정체가 진단에 남아야 한다");
                assert!(!human_only);
            }
            other => panic!("잘린 관문 + 신규 ❯ 가 보류되지 않았다(codex P0 경로 재개봉): {other:?}"),
        }
        // 밸브 — 커널 생존 · 맨 셸 아님 · 예산 소진 · 정적.
        let mut v = boot_all_open(&clipped, &gates);
        v.delta = "";
        v.marker = None;
        assert!(matches!(judge(&v), Verdict::GateHeld { vetoed: Some(Evidence::Valve), .. }), "{:?}", judge(&v));
        // 마커 화면 폴백.
        let mut m = obs(&clipped, "", &gates);
        m.agent_alive = Some(false);
        m.time_fallback_reached = true;
        assert!(matches!(judge(&m), Verdict::GateHeld { vetoed: Some(Evidence::MarkerScreen), .. }), "{:?}", judge(&m));
        // 시간 폴백(마커 미정의 어댑터).
        let mut t = obs(&clipped, "", &gates);
        t.agent_alive = Some(false);
        t.marker = None;
        t.time_fallback_reached = true;
        assert!(matches!(judge(&t), Verdict::GateHeld { vetoed: Some(Evidence::TimeFallback), .. }), "{:?}", judge(&t));
        // ★계측 타당성 — 롤백(종전 판정)에서는 같은 입력이 ready 다(고칠 결함이 실재한다).
        let mut legacy = boot_all_open(&clipped, &gates);
        legacy.legacy_v1 = true;
        assert!(judge(&legacy).is_ready(), "종전 판정이 잘린 관문을 ready 로 내지 않았다면 결함이 없다는 뜻");
        // 재주입 경로도 같은 함수를 지난다 — 떠 있는 잘린 관문에 재주입하지 않는다.
        let mut r = obs(&clipped, "", &gates);
        r.site = Site::Reinject;
        r.tail_is_shell_prompt = None;
        r.bare_shell = None;
        assert!(held_as(&judge(&r), MODAL_UNKNOWN_ID), "{:?}", judge(&r));
    }

    /// ★(0.14.31 · 성찰 R5 · major) **미등재 모달 방어의 커서 스캐너가 어댑터 마커를 본다.**
    ///
    /// 종전 [`cursor_rows`] 는 `'❯'` 리터럴 고정이라 codex(`›`)·사용자 어댑터 좌석에서 세 규칙
    /// (커서-종료 · 커서-번호 항목 · 잘린 선택 행)이 **구조적으로 죽었다** — 코퍼스 밖 선택기
    /// (`› 1. Yes, proceed`)에 디렉티브가 붙여넣어지고 그 Return 이 선택지를 누른다.
    /// 재는 것: ⓐ 마커 없는 스캔은 그 프레임을 모달로 보지 못한다(결함 실재 · 계측 타당성)
    /// ⓑ 마커를 들면 서명이 서고 `judge` 는 양성 증거 종류와 무관하게 `GateHeld{unknown-modal}` 다
    /// ⓒ claude 프레임 **전량**(관문 6장 · 정상 화면 · 코퍼스 밖 모달 · 본문 표)에서 두 경로
    /// (`None` · `Some("❯")`)가 같은 값이다(거동 불변) ⓓ codex 정상 유휴(플레이스홀더)·출력 속 인용
    /// 행은 마커를 들어도 모달이 아니다(가용성 — 넓어지는 것은 보류뿐이어야 하지만 유휴까지 접으면
    /// 영구 보류다).
    #[test]
    fn reflect_r5_adapter_marker_arms_the_unknown_modal_belt_for_non_claude_seats() {
        let gates = first_run_gates::builtin();
        // codex 실측 형상의 코퍼스 밖 선택기 — 질문이 위로 밀려 잘린 렌더(needle 없음).
        let codex_modal = "› 1. Yes, proceed\n  2. No\n";
        assert!(first_run_gates::identify(&gates, codex_modal).is_none(), "전제: 코퍼스가 모르는 선택기");
        // ⓐ 결함 실재 — `❯` 만 훑는 종전 스캔은 이 선택기를 보지 못한다.
        assert!(
            modal_signature(codex_modal).is_none(),
            "전제 붕괴: `❯` 스캔만으로 codex 선택기가 잡힌다면 이 검체는 R5 를 재지 못한다"
        );
        // ⓑ 마커를 들면 커서-번호 항목 규칙이 선다.
        let sig = modal_signature_with_marker(codex_modal, Some("›"))
            .expect("codex 선택기가 모달 서명 0 이다 — 스캐너가 다시 `❯` 리터럴에 고정됐다(R5 회귀)");
        assert!(sig.kinds.contains(&"cursor-on-numbered-item"), "{sig:?}");
        // 커서가 종료 선택지 위인 codex 형(`› 2. No, exit`) — 종료 축도 같은 스캐너로 선다.
        let on_exit = "  1. Yes, proceed\n› 2. No, exit\n";
        let exit_sig = modal_signature_with_marker(on_exit, Some("›")).expect("종료 위 커서가 서명 0 이다");
        assert!(exit_sig.cursor_on_exit, "{exit_sig:?}");
        assert!(modal_signature(on_exit).is_some_and(|s| !s.cursor_on_exit), "전제: `❯` 스캔은 종료 위 커서를 모른다(choice-row 만)");
        // `judge` — codex 좌석(마커 `›`)은 어떤 양성 증거가 열려도 보류다(증거 종류 무관 · H-1 계약).
        let mut fallback = obs(codex_modal, "", &gates);
        fallback.time_fallback_reached = true;
        for (name, mut o) in [
            ("마커 델타", obs(codex_modal, codex_modal, &gates)),
            ("밸브", boot_all_open(codex_modal, &gates)),
            ("시간 폴백 + 마커 화면", fallback),
        ] {
            o.marker = Some("›");
            assert!(held_as(&judge(&o), MODAL_UNKNOWN_ID), "{name}: {:?}", judge(&o));
        }
        // 재주입 창도 같은 함수 — 전경 선택기에는 재주입하지 않는다.
        let mut r = obs(codex_modal, "", &gates);
        r.marker = Some("›");
        r.site = Site::Reinject;
        assert!(held_as(&judge(&r), MODAL_UNKNOWN_ID), "{:?}", judge(&r));
        // ★계측 타당성 — 같은 입력에서 롤백(종전 판정)은 ready 다(고칠 결함이 실재한다).
        let mut legacy = obs(codex_modal, codex_modal, &gates);
        legacy.marker = Some("›");
        legacy.legacy_v1 = true;
        assert!(judge(&legacy).is_ready(), "종전 판정이 codex 선택기를 ready 로 내지 않았다면 결함이 없다는 뜻");
        // ⓒ claude 거동 불변 — 두 경로가 프레임 전량에서 같은 값을 낸다.
        for &(id, screen) in GATE_SCREENS
            .iter()
            .chain(fixtures::NON_GATE_SCREENS)
            .chain(fixtures::MEASURED_NON_CORPUS_MODALS)
            .chain(fixtures::BODY_TEXT_SCREENS)
        {
            assert_eq!(
                modal_signature(screen),
                modal_signature_with_marker(screen, Some("❯")),
                "{id}: claude 마커를 들었더니 판정이 달라졌다(claude 는 두 값이 같아야 한다)"
            );
        }
        assert_eq!(modal_signature(HEALTHY_BANNER), modal_signature_with_marker(HEALTHY_BANNER, Some("❯")));
        // ⓓ 가용성 — codex 정상 유휴(플레이스홀더) · 출력 속 `›` 인용 행 · 상태줄은 모달이 아니다.
        let codex_idle = "• DIRECTIVE-ACK-11137\n\n────────────────────────\n\n\n› Ask Codex to do anything\n\n  gpt-6-astra medium · ~/dev/cys-t1/src\n";
        assert!(
            modal_signature_with_marker(codex_idle, Some("›")).is_none(),
            "codex 유휴 composer 가 모달로 읽혔다(그 좌석은 영구 보류가 된다)"
        );
        let quoted = "  출력:\n  › 인용된 한 줄\n  › 또 한 줄\n\n› Ask Codex to do anything\n";
        assert!(modal_signature_with_marker(quoted, Some("›")).is_none(), "인용 행이 모달로 읽혔다");
        let mut idle = obs(codex_idle, codex_idle, &gates);
        idle.marker = Some("›");
        assert!(judge(&idle).is_ready(), "codex 유휴가 ready 가 아니다: {:?}", judge(&idle));
        // 빈 마커·미정의 마커는 `❯` 단독 스캔과 같다(`marker_of` 규약 — 빈 문자열은 미정의).
        assert_eq!(modal_signature_with_marker(codex_modal, Some("")), modal_signature(codex_modal));
        assert_eq!(modal_signature_with_marker(codex_modal, None), modal_signature(codex_modal));
        // ★받아들인 잔여(codex 설계 검토 · 성찰 R5) — 본문이 마커 글리프로 시작하는 번호 행을 **출력**하면
        //   (`› 1. apples` · `› 2`) 서명이 선다. `❯` 좌석의 `BODY_TEXT_SCREENS` 와 **같은 계급**이고 귀결은
        //   부트 창 안의 보류(재주입 창은 레이아웃 증거로 역사화)라 받는다. 마커의 출처가 선언된
        //   `prompt_marker` 선언이라는 것이 이 잔여의 상한이다(실측 2026-09-21 후 gemini `>` 도 선언하며,
        //   큐 배달 경계는 커서행·커서 앞에서만 판정한다 — 스크롤백·인용 행으로 유휴를 증명하지 않는다).
        for residue in ["  기록:\n› 1. apples\n", "  기록:\n› 2\n"] {
            assert!(
                modal_signature_with_marker(residue, Some("›")).is_some(),
                "잔여 기대값이 바뀌었다 — 스캐너 규칙이 좁아졌다면 `› No, exi`·`› 2` 부분 선택기 방어가 함께 죽었는지 보라"
            );
        }
    }
    /// ★밸브 창 — 감사 에러 4 의 실제 지점(+9.1s < inject_delay 10s 에 밸브가 열렸다).
    #[test]
    fn boot_valve_requires_time_fallback_and_quiet_output() {
        let gates: Vec<Gate> = Vec::new();
        let mut o = obs("살아있는 TUI 를 그리는 중\n", "", &gates);
        o.marker = None; // 마커 축 없음
        o.tail_is_shell_prompt = Some(true); // 시간 폴백(마커 미정의 어댑터)도 막는다 → 밸브만이 유일한 통과 경로
        o.agent_alive = Some(true);
        o.bare_shell = Some(false);
        // 시간 폴백 **전** — 정적이어도 열리지 않는다(dept-3 실측 지점).
        o.time_fallback_reached = false;
        o.idle_quiet = Some(true);
        assert_eq!(judge(&o), Verdict::NotYet, "시간 폴백 전에 밸브가 열렸다(감사 에러 4 재현)");
        // 폴백 도달 · 미관측(구 데몬 `quiet_secs` 부재) — ★성찰 R8 이 여기를 **뒤집었다**.
        //   종전 기대값은 `NotYet`('부재 ≠ 부정')이었는데, 그 축은 cysd 0.14.30 좌석에서 **부트 내내**
        //   부재라 요구가 곧 밸브 삭제였다(영구 오부정 → 노드 0 → `CYS_GATE_PENDING_CLOSE=1` 에서
        //   모든 pane 사망). 이제 quiet 항 없이 시간 폴백 단독으로 연다.
        o.time_fallback_reached = true;
        o.idle_quiet = None;
        assert_eq!(
            judge(&o),
            Verdict::Ready { evidence: Evidence::Valve },
            "구 데몬 좌석에서 밸브가 영구히 닫힌다(R8 회귀 · 그 좌석은 디렉티브를 영영 못 받는다)"
        );
        // 폴백 도달 · 아직 출력 중.
        o.idle_quiet = Some(false);
        assert_eq!(judge(&o), Verdict::NotYet, "출력이 흐르는 화면에 밸브가 열렸다");
        // 폴백 도달 · 정적 — 열린다(밸브의 존재 이유 · 영구 오부정 차단).
        o.idle_quiet = Some(true);
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve });
        // 롤백 — 종전 밸브(창 없음)로 그대로 돌아간다(새 노브 0).
        o.time_fallback_reached = false;
        o.idle_quiet = None;
        o.legacy_v1 = true;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve }, "롤백이 종전 밸브를 되살리지 않는다");
    }

    /// ★(0.14.31 · 성찰 R8) **`quiet` 계측이 구조적으로 없는 데몬에서 밸브가 영구히 죽지 않는다.**
    ///
    /// 【사슬】 `quiet_secs` 는 cysd 0.14.31 이 신설한 키다. cysd 0.14.30 좌석에서는 `idle_quiet` 가
    /// **부트 내내** `None` 이므로 종전 창(`time_fallback_reached ∧ idle_quiet==Some(true)`)이 영구
    /// 거짓이고, 그러면 밸브가 그 좌석에서 통째로 삭제된 것과 같다. 남는 경로도 없다 — 마커 화면
    /// 폴백([`Evidence::MarkerScreen`])은 `tail_is_shell_prompt==Some(false)` 를 요구하는데 **라이브
    /// claude 의 화면 꼬리는 `❯`**(= 셸 프롬프트 끝문자 4종의 하나)라 그 술어가 참이 되지 않는다.
    /// 귀결: 그 좌석에 역할 디렉티브가 영영 안 들어간다(노드 0) · `CYS_GATE_PENDING_CLOSE=1` 기계에서는
    /// 그 보류가 `LaunchFailed` 로 강등돼 모든 pane 사망(§7 부트체인 재난표).
    ///
    /// 【무엇을 잰다 — codex 설계 검토 Q5 의 최소 집합】 ⓐ **결함 실재**(이 관측에서 종전 창 식이
    /// 거짓이고 마커 두 경로도 닫혀 있다 — 다른 경로가 결함을 가리면 이 검체는 공허하다) ⓑ 수리
    /// (미관측 + 예산 소진 → `Valve`) ⓒ **H-1 시간 보호**(예산 전에는 quiet 세 값 전부 닫힘 — 감사
    /// 에러 4 의 +9.1s 조기 발화) ⓓ **H-1 정적 보호**(예산 후에도 `Some(false)` 는 닫힘 = 신형 데몬에서
    /// 본체 보존 · `Some(true)` 는 열림) ⓔ 나머지 필수 조건 불변(커널 사실 · 맨 셸 축 — 미관측이 다른
    /// 축까지 열지 않는다) ⓕ [`judge`] 의 공통 거부 둘 보존(관문 코퍼스 · 미등재 모달) ⓖ 롤백 불변.
    /// `quiet_secs` → `idle_quiet` 정규화(부재·NaN·∞ → `None`)의 대조군은
    /// `idle_quiet_from_folds_missing_and_non_finite_to_unobserved` 가 따로 박제한다(같은 모듈).
    #[test]
    fn reflect_r8_missing_quiet_axis_does_not_permanently_disarm_the_valve() {
        let gates = first_run_gates::builtin();
        let live = fixtures::LIVE_TUI_AT_PROMPT;
        // 델타 가정이 깨진 **살아 있는 정상 pane** — 밸브가 지키는 바로 그 부류(델타 빈 문자열).
        let mk = |quiet: Option<bool>, fallback: bool| {
            let mut o = obs(live, "", &gates);
            o.agent_alive = Some(true);
            o.bare_shell = Some(false);
            // 프로덕션과 **같은 값** — 라이브 claude 의 꼬리는 `❯` 라 이 술어가 참이다.
            o.tail_is_shell_prompt = Some(live.trim_end().ends_with('❯'));
            o.time_fallback_reached = fallback;
            o.idle_quiet = quiet;
            o
        };

        // ⓐ 전제(계측 타당성) — 마커 두 경로가 닫혀 있어 밸브가 유일한 통과 경로다.
        let o = mk(None, true);
        assert_eq!(o.tail_is_shell_prompt, Some(true), "전제 붕괴: 라이브 꼬리가 `❯` 가 아니면 마커 화면 폴백이 결함을 가린다");
        assert!(!o.delta.contains('❯'), "전제 붕괴: 델타에 마커가 있으면 MarkerDelta 가 먼저 연다");
        assert!(
            first_run_gates::identify(&gates, live).is_none() && modal_signature(live).is_none(),
            "전제 붕괴: 유휴 프롬프트가 관문/모달로 읽히면 공통 거부가 먼저 접는다"
        );
        // ⓐ′ 결함 실재 — 종전 창 식은 이 관측에서 거짓이었고, 그러면 판정은 `NotYet`(영구) 이었다.
        assert!(
            !(o.time_fallback_reached && o.idle_quiet == Some(true)),
            "계측 무효: 종전 창이 이미 열려 있으면 이 검체는 아무것도 재지 못한다"
        );

        // ⓑ 수리 — 구 데몬 좌석도 예산을 다 쓰면 밸브가 연다.
        assert_eq!(
            judge(&o),
            Verdict::Ready { evidence: Evidence::Valve },
            "구 데몬(quiet 미관측) 좌석의 밸브가 영구히 닫혔다 — 그 좌석은 디렉티브를 영영 못 받는다"
        );

        // ⓒ H-1 시간 보호 — 예산 **전**에는 quiet 세 값 모두 닫힌다(미관측이 시간 축을 열지 않는다).
        for quiet in [None, Some(false), Some(true)] {
            assert_eq!(judge(&mk(quiet, false)), Verdict::NotYet, "예산 전에 밸브가 열렸다(quiet={quiet:?})");
        }

        // ⓓ H-1 정적 보호 — 예산 후에도 '아직 출력 중' 은 닫힌다(신형 데몬에서 H-1 본체가 산다).
        assert_eq!(judge(&mk(Some(false), true)), Verdict::NotYet, "출력이 흐르는 화면에 밸브가 열렸다");
        assert_eq!(judge(&mk(Some(true), true)), Verdict::Ready { evidence: Evidence::Valve });

        // ⓔ 나머지 필수 조건 — 미관측이 **다른 축까지** 열지는 않는다.
        for alive in [None, Some(false)] {
            let mut bad = mk(None, true);
            bad.agent_alive = alive;
            assert_eq!(judge(&bad), Verdict::NotYet, "커널 사실 없이 밸브가 열렸다(agent_alive={alive:?})");
        }
        for bare in [None, Some(true)] {
            let mut bad = mk(None, true);
            bad.bare_shell = bare;
            assert_eq!(judge(&bad), Verdict::NotYet, "맨 셸/미관측 화면에 밸브가 열렸다(bare_shell={bare:?})");
        }

        // ⓕ 공통 거부 둘 — 밸브 창이 열린 **같은 관측**이어도 관문·모달 화면은 보류다.
        let trust_id = first_run_gates::identify(&gates, fixtures::FOLDER_TRUST)
            .expect("전제: 코퍼스가 폴더신뢰를 식별한다")
            .id
            .clone();
        let mut gated = mk(None, true);
        gated.screen = fixtures::FOLDER_TRUST;
        assert!(
            held_as(&judge(&gated), &trust_id),
            "quiet 미관측이 관문 화면까지 ready 로 만들었다(그 주입 Return 이 좌석을 죽인다): {:?}",
            judge(&gated)
        );
        let clipped = clip_tail(fixtures::FOLDER_TRUST, 3);
        assert!(first_run_gates::identify(&gates, &clipped).is_none(), "전제 붕괴: 잘린 관문을 코퍼스가 식별한다");
        let mut modal = mk(None, true);
        modal.screen = &clipped;
        assert!(
            held_as(&judge(&modal), MODAL_UNKNOWN_ID),
            "quiet 미관측이 미등재 모달까지 ready 로 만들었다: {:?}",
            judge(&modal)
        );

        // ⓖ 롤백 — 종전 밸브(창 없음)는 그대로다(새 노브 0 · 반쪽 롤백 없음).
        let mut rolled = mk(Some(false), false);
        rolled.legacy_v1 = true;
        assert_eq!(
            judge(&rolled),
            Verdict::Ready { evidence: Evidence::Valve },
            "롤백이 종전 밸브를 되살리지 않는다"
        );
    }

    /// 정적 로딩 배너(아직 `❯` 없음) — 예산 전·출력 중에는 보류. 예산 소진 + 정적이면 밸브가 연다:
    /// 그것이 밸브가 지키는 부류(델타 가정이 깨진 살아있는 pane)이고, 여기서 열리지 않으면 영구
    /// 오부정이다. **받아들인 잔여**를 기대값으로 명시한다(codex 설계 검토 Q3).
    #[test]
    fn static_loading_banner_is_not_ready_before_fallback_or_while_output_flows() {
        let gates = first_run_gates::builtin();
        let banner = "─ Claude Code ─\n Welcome back user!   Opus 5 (1M context) · Claude Max\n Loading…\n";
        assert!(first_run_gates::identify(&gates, banner).is_none() && modal_signature(banner).is_none());
        let mut o = obs(banner, banner, &gates);
        o.agent_alive = Some(true);
        o.bare_shell = Some(false);
        o.time_fallback_reached = false;
        o.idle_quiet = Some(true);
        assert_eq!(judge(&o), Verdict::NotYet, "배너 전개 중(예산 전)에 ready");
        o.time_fallback_reached = true;
        o.idle_quiet = Some(false);
        assert_eq!(judge(&o), Verdict::NotYet, "배너가 아직 그려지는데 ready");
        // ★성찰 R8 이 명시적으로 **받아들인 잔여**(codex 설계 검토 Q1): 구 데몬에서는 이 배너가 아직
        //   그려지는 중인지 알 방법이 없고, 그것을 이유로 밸브를 닫으면 그 좌석의 밸브가 통째로 죽는다.
        //   예산 전(`time_fallback_reached=false`)에는 여전히 닫히는 것이 이 잔여의 상한이다.
        o.idle_quiet = None;
        assert_eq!(
            judge(&o),
            Verdict::Ready { evidence: Evidence::Valve },
            "구 데몬(quiet 미관측)에서 예산 소진 뒤에도 밸브가 닫혔다(R8 회귀)"
        );
        o.time_fallback_reached = false;
        assert_eq!(judge(&o), Verdict::NotYet, "예산 전인데 quiet 미관측만으로 밸브가 열렸다(잔여의 상한이 깨졌다)");
        o.time_fallback_reached = true;
        o.idle_quiet = Some(true);
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve }, "정적·예산 소진 배너는 밸브의 대상이다");
    }

    /// 관문 보류 **재관측**의 관측 재료(델타 없음 · 예산 소진 · 같은 응답의 quiet) —
    /// 떠 있는 관문/잘린 모달은 보류, 사람이 통과시킨 프롬프트는 채택.
    #[test]
    fn gate_pending_reobservation_materials_hold_modals_and_adopt_prompts() {
        let gates = first_run_gates::builtin();
        let re = |screen: &str, quiet: Option<bool>| -> Verdict {
            let mut o = obs(screen, "", &gates);
            o.agent_alive = Some(true);
            o.bare_shell = Some(false);
            o.tail_is_shell_prompt = Some(screen.trim_end().ends_with('❯'));
            o.time_fallback_reached = true;
            o.idle_quiet = quiet;
            judge(&o)
        };
        assert!(held_as(&re(fixtures::TRUST_ECHO_THEN_DISCLAIMER, Some(true)), "bypass-disclaimer"));
        let clipped_disclaimer = clip_tail(fixtures::TRUST_ECHO_THEN_DISCLAIMER, 3);
        assert!(
            first_run_gates::identify(&gates, &clipped_disclaimer).is_none(),
            "전제 붕괴: 잘린 면책 창을 코퍼스가 식별한다"
        );
        assert!(
            held_as(&re(&clipped_disclaimer, Some(true)), MODAL_UNKNOWN_ID),
            "잘린 면책 창(커서=No, exit)이 재관측에서 채택됐다 — 그 주입 Return 이 좌석을 죽인다"
        );
        // 사람이 통과시킨 뒤 — 프롬프트 화면. 재관측은 `time_fallback_reached=true` 로 들어오므로
        // 정적이면 열리고, **출력이 흐르는 중**(`Some(false)`)이면 닫힌다. 미관측(`None` · 구 데몬)은
        // ★성찰 R8 이후 열린다 — 그러지 않으면 구 데몬 좌석의 관문 보류가 영원히 재관측을 통과하지
        // 못한다(사람이 관문을 통과시켜 줬는데도 좌석이 영영 ready 가 되지 않는 자리다).
        assert_eq!(re(fixtures::LIVE_TUI_AT_PROMPT, Some(true)), Verdict::Ready { evidence: Evidence::Valve });
        assert_eq!(re(fixtures::LIVE_TUI_AT_PROMPT, None), Verdict::Ready { evidence: Evidence::Valve });
        assert_eq!(re(fixtures::LIVE_TUI_AT_PROMPT, Some(false)), Verdict::NotYet);
    }

    /// 정상 프롬프트·확인 에코 화면은 **종전과 똑같이** ready 다(오탐 대조군).
    #[test]
    fn normal_prompt_and_confirmation_echo_stay_ready() {
        let gates = first_run_gates::builtin();
        let echo_then_welcome = format!("Yes, I trust this folder ✔\n{}", fixtures::HEALTHY_WELCOME_BOX);
        for screen in [
            fixtures::LIVE_TUI_AT_PROMPT,
            fixtures::HEALTHY_WELCOME_BOX,
            echo_then_welcome.as_str(),
        ] {
            // 마커 델타(정상 claude 부트의 통상 경로) — 커널 사실 유무와 무관.
            for alive in [Some(true), Some(false), None] {
                let mut o = obs(screen, screen, &gates);
                o.agent_alive = alive;
                assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::MarkerDelta }, "{screen}");
            }
            // 밸브 경로(델타 없음).
            let mut v = boot_all_open(screen, &gates);
            v.delta = "";
            v.marker = None;
            assert_eq!(judge(&v), Verdict::Ready { evidence: Evidence::Valve }, "{screen}");
        }
    }

    /// ★(0.14.31 · WP-1 H-1 · 리뷰 R1b · W1) Boot Valve 창의 재료 `quiet_secs` 가 **전송층에서 도달 가능한가** —
    /// 유휴 PTY(Windows 러너에서는 ConPTY)가 스스로 바이트를 내지 않는지를 **실행으로** 잰다. 리뷰 지적: 밸브는
    /// `time_fallback ∧ quiet_secs ≥ 3` 을 요구하는데 ConPTY 의 유휴 출력 주기는 측정된 적이 없었다 — ConPTY 가
    /// 유휴에 3s 미만 간격으로 바이트를 내면 밸브 단독 경로 좌석은 영영 GatePending(unidentified) 이다(보류 방향
    /// 이지만 디렉티브 미주입 = 치명위험 ③ 형상). 이 검체는 windows-health.yml 의 **차단** 스텝
    /// (`cargo test --lib readiness::`)에서 windows-latest 실기로 돈다(macOS 에서는 같은 코드가 /bin/sh 로 돌아
    /// 컴파일·의미가 함께 검증된다).
    ///
    /// 측정 설계(codex 설계 검토 반영 · 가짜 정적을 정적으로 읽지 않는다):
    ///   A 정착: 기동 바이트가 있고(펌프 생존 증명) 1.0s 무출력이면 정착 · 상한 12s(계속 그리면 실패).
    ///   B 유휴 창 4.0s(> BOOT_VALVE_QUIET_SECS 3.0 + 여유): 바이트 0 이어야 한다 · EOF/읽기 오류/채널 단절/자식
    ///     종료는 "정적" 이 아니라 실패다.
    ///   C 전송층 생존 재증명: 창이 끝난 뒤 명령을 써 넣고 그 **출력**(입력 에코와 구분되는 토큰 조합)이 8s 안에
    ///     오는지 본다 — ConPTY 가 DSR 응답을 기다리며 펌프를 멈춘 상태(cysd reader 가 답하는 이유)는 조용해
    ///     보이지만 C 에서 드러난다. DSR(`ESC[6n`)은 청크 경계 carry 3바이트로 답한다(cysd 와 같은 규율).
    /// 범위의 정직: 이것은 PTY/ConPTY **전송층**의 유휴 거동이지 ink(claude 렌더러)의 유휴 거동이 아니다. ink 의
    /// 유휴 무재그림은 macOS 라이브 좌석 idle_secs 실측(602~6841s · 431~2595s)이 근거이고, "ink-on-Windows" 는
    /// 릴리스 게이트의 격리 config dir 라이브 부트 1회 계측 항목으로 남는다(노트 참조).
    /// 유휴 계측 창(초) — 밸브 임계 `BOOT_VALVE_QUIET_SECS`(3.0)보다 길어야 한다(전제 단언).
    const WINDOW_SECS: f64 = 4.0;

    #[test]
    fn pty_idle_shell_emits_no_bytes_within_valve_quiet_window() {
        use portable_pty::{native_pty_system, CommandBuilder, PtySize};
        use std::io::{Read, Write};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        // ★(0.14.31 · 리뷰 R1(R6회차) · claude 적대) **부하 위양성 1회로 릴리스 게이트를 막지 않는다.**
        //   이 검체는 windows-health.yml 의 차단 스텝(`if:`·continue-on-error 금지)에서 돌고 실 PTY 를
        //   13s 동안 잰다 — 러너 부하가 높으면 정착 직후 지연 청크가 유휴 창에 도착해 적색이 될 수 있고,
        //   같은 트리에서 다른 라이브 검체의 부하 위양성이 이미 실측됐다(노트 §14-8: 부하 126 → 55 fail,
        //   단독 실행 PASS). 그래서 **측정을 최대 2회 시도**하고, 두 번 다 실패했을 때만 적색이다.
        //   완화가 아니라 **측정의 신뢰도**를 올리는 것이다: 판정 기준(유휴 창 바이트 0)은 그대로이고,
        //   실패한 시도의 실측값도 전부 로그로 남긴다(무엇이 왜 실패했는지 밖에서 보인다).
        let probe = |attempt: usize| -> Result<(), String> {
        let pty = native_pty_system();
            let pair = pty
                .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
                .expect("openpty");
            #[cfg(windows)]
            let mut cmd = CommandBuilder::new("cmd.exe");
            #[cfg(not(windows))]
            let mut cmd = {
                let mut c = CommandBuilder::new("/bin/sh");
                c.arg("-i");
                c.env("PS1", "probe$ ");
                c.env("ENV", ""); // 사용자 rc 파일 미판독(결정론 기동)
                c
            };
            cmd.env("TERM", "xterm-256color");
            let mut child = pair.slave.spawn_command(cmd).expect("spawn shell in pty");
            drop(pair.slave);
            let mut reader = pair.master.try_clone_reader().expect("pty reader");
            let mut writer = pair.master.take_writer().expect("pty writer");
            let (tx, rx) = mpsc::channel::<Result<Vec<u8>, String>>();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            let _ = tx.send(Err("EOF".into()));
                            break;
                        }
                        Ok(n) => {
                            if tx.send(Ok(buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(format!("read error: {e}")));
                            break;
                        }
                    }
                }
            });
            // DSR(`ESC[6n`) 응답 — 청크 경계 carry 3바이트(cysd reader 와 같은 규율). 답하지 않으면 ConPTY 펌프가
            // 멈춰 "조용해 보이는" 가짜 정적이 된다.
            let mut carry: Vec<u8> = Vec::new();
            let mut answer_dsr = |chunk: &[u8], w: &mut Box<dyn Write + Send>| {
                let mut joined = carry.clone();
                joined.extend_from_slice(chunk);
                let mut i = 0usize;
                while i + 4 <= joined.len() {
                    if &joined[i..i + 4] == b"\x1b[6n" {
                        let _ = w.write_all(b"\x1b[1;1R");
                        i += 4;
                    } else {
                        i += 1;
                    }
                }
                let _ = w.flush();
                carry = joined[joined.len().saturating_sub(3)..].to_vec();
            };
            let settle = Duration::from_millis(1000);
            let settle_cap = Duration::from_secs(12);
            let window = Duration::from_millis((WINDOW_SECS * 1000.0) as u64);
            let outcome = (|| -> Result<(usize, usize, usize, Duration), String> {
                // A — 정착.
                let start = Instant::now();
                let mut startup_bytes = 0usize;
                let mut last_byte_at = Instant::now();
                loop {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(Ok(chunk)) => {
                            startup_bytes += chunk.len();
                            last_byte_at = Instant::now();
                            answer_dsr(&chunk, &mut writer);
                        }
                        Ok(Err(e)) => return Err(format!("기동 중 전송층 단절: {e}")),
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if startup_bytes > 0 && last_byte_at.elapsed() >= settle {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Err("reader 스레드 소실".into()),
                    }
                    if start.elapsed() > settle_cap {
                        return Err(format!(
                            "셸이 {settle_cap:?} 안에 정착하지 않았다(기동 바이트 {startup_bytes}) — 유휴에도 계속 그린다"
                        ));
                    }
                }
                // B — 유휴 창.
                let t0 = Instant::now();
                let mut idle_bytes = 0usize;
                let mut idle_chunks = 0usize;
                let mut max_gap = Duration::ZERO;
                let mut last = t0;
                while t0.elapsed() < window {
                    let remain = window.saturating_sub(t0.elapsed()).max(Duration::from_millis(1));
                    match rx.recv_timeout(remain) {
                        Ok(Ok(chunk)) => {
                            idle_bytes += chunk.len();
                            idle_chunks += 1;
                            let now = Instant::now();
                            max_gap = max_gap.max(now - last);
                            last = now;
                            answer_dsr(&chunk, &mut writer);
                        }
                        Ok(Err(e)) => return Err(format!("유휴 창 중 전송층 단절: {e}")),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Err("reader 스레드 소실".into()),
                    }
                }
                max_gap = max_gap.max(Instant::now() - last);
                if child.try_wait().map_err(|e| format!("try_wait: {e}"))?.is_some() {
                    return Err("셸이 유휴 창 중 종료됐다 — 정적이 아니라 사망이다".into());
                }
                // C — 전송층 생존 재증명(출력 토큰은 입력 에코와 다르게 조합된다).
                #[cfg(windows)]
                writer.write_all(b"echo PROBE_^OK\r\n").map_err(|e| e.to_string())?;
                #[cfg(not(windows))]
                writer.write_all(b"echo PROBE_\"OK\"\n").map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                let t1 = Instant::now();
                let mut seen: Vec<u8> = Vec::new();
                loop {
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(Ok(chunk)) => {
                            answer_dsr(&chunk, &mut writer);
                            seen.extend_from_slice(&chunk);
                            if String::from_utf8_lossy(&seen).contains("PROBE_OK") {
                                break;
                            }
                        }
                        Ok(Err(e)) => return Err(format!("응답 대기 중 전송층 단절: {e}")),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Err("reader 스레드 소실".into()),
                    }
                    if t1.elapsed() > Duration::from_secs(8) {
                        return Err(format!(
                            "유휴 창 뒤 명령 응답이 8s 안에 없다 — 펌프 정지(가짜 정적) 의심 · 수신 {}B",
                            seen.len()
                        ));
                    }
                }
                Ok((startup_bytes, idle_bytes, idle_chunks, max_gap))
            })();
        let _ = child.kill();
        let (startup_bytes, idle_bytes, idle_chunks, max_gap) = outcome?;
        eprintln!(
            "[pty-idle-probe] attempt={attempt} os={} startup_bytes={startup_bytes} idle_window={:.1}s \
             idle_bytes={idle_bytes} idle_chunks={idle_chunks} max_gap={:.2}s valve_quiet={BOOT_VALVE_QUIET_SECS}s",
            std::env::consts::OS,
            window.as_secs_f64(),
            max_gap.as_secs_f64()
        );
        if startup_bytes == 0 {
            return Err("기동 바이트 0 — 펌프 생존이 증명되지 않았다".to_string());
        }
        if idle_bytes != 0 {
            return Err(format!(
                "유휴 PTY 가 {window:?} 동안 {idle_bytes}B({idle_chunks} 청크)를 냈다 — quiet_secs 가 밸브 창 \
                 {BOOT_VALVE_QUIET_SECS}s 에 도달하지 못한다(밸브 단독 경로 영구 보류)"
            ));
        }
        Ok(())
        };
        assert!(WINDOW_SECS > BOOT_VALVE_QUIET_SECS, "검체 전제: 유휴 창이 밸브 임계보다 길다");
        let attempts = 2usize;
        let mut last = String::new();
        for attempt in 1..=attempts {
            match probe(attempt) {
                Ok(()) => return,
                Err(e) => {
                    eprintln!("[pty-idle-probe] attempt={attempt}/{attempts} 실패 — {e}");
                    last = e;
                }
            }
        }
        panic!("PTY 유휴 계측이 {attempts}회 연속 실패 — 마지막 사유: {last}");
    }

    /// ★H-WIN 검체 5종 — ConPTY 전사 형상으로 **파생**한 모달 화면(주장된 캡처가 아니라 변형이다:
    /// CRLF 줄끝 · 콘솔 폭 우측 패딩 · 푸터 조각 분리 · 라벨 접힘+푸터 소실 · PowerShell 프롬프트
    /// 잔상 + 잘린 테마 하단). Windows 실측 근거: `HEALTHY_BANNER`(WIN-2) 의 PS 프롬프트 줄 ·
    /// `docs/plans/2026-07-29-win-two-defects-plan.md:243`(Windows 신뢰창 푸터 두 갈래).
    /// 이 검체는 windows-health.yml 의 `cargo test --lib readiness::` 로 Windows 실기에서 돈다(B-8).
    #[test]
    fn conpty_rendered_modal_variants_are_held() {
        let gates = first_run_gates::builtin();
        let ps_line = HEALTHY_BANNER.lines().next().expect("WIN-2 PS 프롬프트 줄");
        let specimens: Vec<(&str, String)> = vec![
            ("CRLF 폴더신뢰", crlf(fixtures::FOLDER_TRUST)),
            ("우측 패딩 면책 창(120열)", pad_cols(fixtures::TRUST_ECHO_THEN_DISCLAIMER, 120)),
            (
                "푸터 조각 분리(Enter to confirm ·\\r\\n Esc to cancel)",
                crlf(&fixtures::FOLDER_TRUST.replace(" · ", " ·\n ")),
            ),
            (
                "라벨 접힘 + 푸터 소실(CRLF)",
                crlf(&drop_lines_containing(fixtures::FOLDER_TRUST, "Enter to confirm")
                    .replace("Yes, I trust this folder", "Yes, I trust this\n   folder")),
            ),
            (
                "PS 프롬프트 잔상 + 잘린 테마 하단",
                format!("{ps_line}\r\n{}", crlf(&clip_tail(fixtures::THEME, 2))),
            ),
        ];
        assert_eq!(specimens.len(), 5, "H-WIN 검체는 5종이다(CONTRACTS B-8)");
        for (label, screen) in &specimens {
            assert!(modal_signature(screen).is_some(), "{label}: 모달 어휘를 못 봤다:\n{screen:?}");
            let v = judge(&boot_all_open(screen, &gates));
            assert!(
                matches!(v, Verdict::GateHeld { .. }),
                "{label}: 모든 양성 증거가 열린 부트 관측에서 보류가 아니다: {v:?}"
            );
        }
        // 대조군 — 같은 변형을 건강한 화면에 걸면 ready 는 그대로다(변형 자체가 보류를 만들지 않는다).
        for screen in [crlf(fixtures::LIVE_TUI_AT_PROMPT), pad_cols(fixtures::HEALTHY_WELCOME_BOX, 120)] {
            assert!(judge(&boot_all_open(&screen, &gates)).is_ready(), "{screen:?}");
        }
    }

    /// 재주입 생애 창 — 모달 문면은 **대기 프롬프트 뒤의 역사**일 때만 닫힌다(fail-closed).
    #[test]
    fn reinject_modal_window_closes_only_behind_a_waiting_prompt() {
        let gates = first_run_gates::builtin();
        let reinject = |screen: &str, marker: Option<&str>| -> Verdict {
            let mut o = obs(screen, "", &gates);
            o.site = Site::Reinject;
            o.marker = marker;
            o.tail_is_shell_prompt = None;
            o.bare_shell = None;
            o.idle_quiet = Some(true);
            judge(&o)
        };
        // 답한 권한 프롬프트 + 작업 로그 + 대기 프롬프트 — 역사다 → 재주입 가능(영구 미주입 방지).
        let answered = format!("{}\n✓ Bash 완료\n❯ \n", fixtures::LIVE_PERMISSION_PROMPT);
        assert_eq!(reinject(&answered, Some("❯")), Verdict::Ready { evidence: Evidence::MarkerTail });
        // 떠 있는 권한 프롬프트 — 전경이다 → 보류(디렉티브가 권한 선택지에 붙여넣어지면 안 된다).
        assert!(held_as(&reinject(fixtures::LIVE_PERMISSION_PROMPT, Some("❯")), MODAL_UNKNOWN_ID));
        // 부분 렌더 — 푸터 뒤에 선택 커서 행이 다시 그려지는 중(`❯ 2.`) → 마커 뒤에 문면 → 열림 안 함.
        let partial = format!("{}❯ 2.", fixtures::LIVE_PERMISSION_PROMPT);
        assert!(held_as(&reinject(&partial, Some("❯")), MODAL_UNKNOWN_ID));
        // 마커 미정의(codex 등) — 창을 닫을 근거가 없다 → 보류(fail-closed · 받아들인 잔여).
        assert!(held_as(&reinject(&answered, None), MODAL_UNKNOWN_ID));
        assert!(held_as(&reinject(&answered, Some("")), MODAL_UNKNOWN_ID));
        // 부트는 상수로 열려 있다 — 같은 '답한' 화면도 부트 창에서는 보류다(관문 축과 같은 부호).
        assert!(held_as(&judge(&boot_all_open(&answered, &gates)), MODAL_UNKNOWN_ID));
        // 그리고 관문 축의 생애 창 검체 화면(지나간 신기능 안내 + 프롬프트)은 여전히 재주입된다 —
        // 모달 축이 관문 축의 P4-7 수리를 되돌리지 않았다.
        let passed_gate = format!("{}[boot] worker=claude surface=7 rc=0\n작업 로그\n❯ \n", fixtures::FEATURE_FULLSCREEN);
        assert_eq!(reinject(&passed_gate, Some("❯")), Verdict::Ready { evidence: Evidence::MarkerTail });
    }

    /// ★(리뷰 R1) 재주입 생애 창 — **라이브 2.1.261 그리드**(입력 상자 아래 괘선·상태줄 · 실측 2026-09-06
    /// 10:18:58)에서 본문에 남은 모달 어휘는 역사다(창 닫힘 → 재주입). 종전 축 ①("마커 뒤 화면 전체 공백")은
    /// 이 그리드에서 결코 참이 되지 않아 pack-update 재주입이 문면이 스크롤로 사라질 때까지 보류됐다.
    /// 같은 그리드에서 **전경 모달**은 여전히 보류다 — 줄 단위 축 ①' 이 조여지는 방향으로만 갈린다.
    #[test]
    fn reinject_modal_window_closes_behind_a_live_2_1_261_prompt_with_status_line_below() {
        let gates = first_run_gates::builtin();
        let reinject = |screen: &str| -> Verdict {
            let mut o = obs(screen, "", &gates);
            o.site = Site::Reinject;
            o.marker = Some("❯");
            o.tail_is_shell_prompt = None;
            o.bare_shell = None;
            o.idle_quiet = Some(true);
            judge(&o)
        };
        let live = fixtures::LIVE_TUI_2_1_261_STATUS_BELOW_PROMPT;
        // ⓞ 모달 어휘 없는 라이브 그리드 자체 — 재주입 가능(대조군 · 모달 축 무관).
        assert_eq!(reinject(live), Verdict::Ready { evidence: Evidence::MarkerTail });
        // ① 본문에 모달 어휘(마스터가 감사 계획서를 `cat` 한 화면) + 그 아래 라이브 프롬프트·상태줄 → 역사 → 재주입.
        let body_vocab = format!(
            "❯ cat IMPLEMENTATION-PLAN.md\n  H-1: 화면에 `Enter to confirm` ∧ `Esc to cancel` 이면 GateHeld · \
             `Yes, I trust this folder`/`Yes, I accept` 선택지 행\n{live}"
        );
        assert!(modal_signature(&body_vocab).is_some(), "검체 전제: 본문에 모달 어휘가 있어야 한다");
        assert_eq!(
            reinject(&body_vocab),
            Verdict::Ready { evidence: Evidence::MarkerTail },
            "라이브 그리드 아래의 본문 어휘가 창을 영구 보류로 접었다(종전 축 ① 결함 재발)"
        );
        // ①′ 2.1.241 레이아웃(`? for shortcuts` 가 프롬프트 **위**) 뒤에 마커가 마지막인 화면도 종전대로 닫힌다.
        let old_layout = format!("{}\n{}", fixtures::LIVE_PERMISSION_PROMPT, fixtures::LIVE_TUI_AT_PROMPT);
        assert_eq!(reinject(&old_layout), Verdict::Ready { evidence: Evidence::MarkerTail });
        // ② 같은 그리드에서 **전경** 권한 프롬프트(커서 행에 라벨 · 푸터가 마커 뒤) → 보류.
        let foreground = format!("{}\n{}", live.trim_end_matches('\n'), fixtures::LIVE_PERMISSION_PROMPT);
        assert!(held_as(&reinject(&foreground), MODAL_UNKNOWN_ID), "전경 모달이 통과됐다: {:?}", reinject(&foreground));
        // ③ 사람이 치던 초안(`❯ 작업 이어서`) — 마커 줄에 문면 → 닫지 않는다(보수).
        let draft = body_vocab.replace("❯ \n", "❯ 작업 이어서\n");
        assert!(held_as(&reinject(&draft), MODAL_UNKNOWN_ID));
        // ④ 상태줄 **아래**에 모달 푸터가 다시 그려진 화면 — 축 ②(마커 뒤 어휘) → 보류.
        let footer_below = format!("{body_vocab}Enter to confirm · Esc to cancel\n");
        assert!(held_as(&reinject(&footer_below), MODAL_UNKNOWN_ID));
        // ⑤ codex 설계 검토 반례 — 어휘 위 · 빈 `❯` 줄 · 그 아래 **정체 모를 모달 본문**(레이아웃 증거 0) → 보류.
        let ambiguous = "Enter to confirm · Esc to cancel\n❯ \n  additional modal content\n";
        assert!(held_as(&reinject(ambiguous), MODAL_UNKNOWN_ID), "빈 마커 줄만으로 창이 닫혔다(애매한 프레임 통과)");
        // ⑥ 부분 렌더 — 빈 커서 줄 아래에 번호 항목 행이 그려지는 중 → 보류(모달 형상).
        let partial = "Do you want to proceed?\n❯ \n  2. Yes, and don't ask again\nEnter to confirm · Esc to cancel\n";
        assert!(held_as(&reinject(partial), MODAL_UNKNOWN_ID));
        let partial2 = "Enter to confirm · Esc to cancel\n❯ \n  2. Yes, and don't ask again\n────────────────\n";
        assert!(held_as(&reinject(partial2), MODAL_UNKNOWN_ID), "번호 항목 행이 괘선 증거를 이겼어야 한다");
        // ⑦ 접힌 라벨 — 커서 줄이 비고 라벨이 다음 줄로 접힌 형상 + 상태줄 어휘 없음 → 보류.
        let wrapped = "Enter to confirm · Esc to cancel\n❯\n  Yes, I trust this\n  folder\n";
        assert!(held_as(&reinject(wrapped), MODAL_UNKNOWN_ID));
        // ⑧ 확인 에코만 남은 통과 후 화면 + 2.1.261 상태줄 — 모달이 아니다(2026-07-29 역방향) → 재주입.
        let echo_only = format!("  Yes, I trust this folder ✔\n{live}");
        assert!(modal_signature(&echo_only).is_none());
        assert_eq!(reinject(&echo_only), Verdict::Ready { evidence: Evidence::MarkerTail });
        // ⑨ 부트 창은 상수 — 같은 '본문 어휘' 화면도 부트에서는 보류(관문 축과 같은 부호 · 받아들인 잔여).
        assert!(held_as(&judge(&boot_all_open(&body_vocab, &gates)), MODAL_UNKNOWN_ID));
        // ⑩ 롤백 — `legacy_v1` 이면 모달 축 자체가 없다(전경 모달도 종전대로 마커 꼬리로 Ready).
        let mut rolled = obs(&foreground, "", &gates);
        rolled.site = Site::Reinject;
        rolled.marker = Some("❯");
        rolled.legacy_v1 = true;
        assert_eq!(judge(&rolled), Verdict::Ready { evidence: Evidence::MarkerTail });
        // ⑪ ★(리뷰 R1b · 실측 12:13:56) 라이브 그리드의 **실제 바이트** — 대기 프롬프트 줄은 `❯` + U+00A0(NBSP).
        //    ①' 의 "마커 뒤 공백만" 이 NBSP 를 공백으로 읽어야 라이브 좌석에서 창이 닫힌다(안 읽으면 ①' 은 라이브
        //    그리드에서 결코 참이 되지 않아 R-E 결함이 그대로 남는다). 같은 그리드의 전경 모달·초안은 여전히 보류.
        let nbsp = fixtures::LIVE_TUI_2_1_261_NBSP_PROMPT;
        assert!(nbsp.contains("❯\u{a0}\n"), "검체 전제: 실측 NBSP 바이트");
        assert!(waiting_prompt_with_harmless_trailer(nbsp, "❯"), "NBSP 대기 프롬프트를 빈 줄로 읽지 못했다");
        assert_eq!(reinject(nbsp), Verdict::Ready { evidence: Evidence::MarkerTail });
        let nbsp_vocab = body_vocab.replace(live, nbsp);
        assert!(nbsp_vocab.contains(nbsp) && modal_signature(&nbsp_vocab).is_some());
        assert_eq!(reinject(&nbsp_vocab), Verdict::Ready { evidence: Evidence::MarkerTail },
                   "라이브 NBSP 그리드 아래 본문 어휘가 창을 영구 보류로 접었다");
        let nbsp_fore = format!("{}\n{}", nbsp.trim_end_matches('\n'), fixtures::LIVE_PERMISSION_PROMPT);
        assert!(held_as(&reinject(&nbsp_fore), MODAL_UNKNOWN_ID));
        let nbsp_draft = nbsp_vocab.replace("❯\u{a0}\n", "❯\u{a0}작업 이어서\n");
        assert!(held_as(&reinject(&nbsp_draft), MODAL_UNKNOWN_ID));
        // 보조 술어 — 괘선·번호 행 판정의 경계.
        assert!(is_rule_line("────────"), "8연속 괘선");
        assert!(!is_rule_line("───────"), "7연속은 괘선이 아니다(TUI_FRAME_RUN_MIN 파리티)");
        assert!(!is_rule_line("── 제목 ──────────"), "문자가 섞인 줄은 괘선이 아니다");
        assert!(is_rule_line("  ────────────  "));
        assert!(!is_rule_line("──────────────────── login ─"), "a labelled border is still not a rule line (its own predicate)");
        assert!(is_numbered_item_row("  2. Yes, and don't ask again"));
        assert!(is_numbered_item_row("12."));
        assert!(!is_numbered_item_row("  2.5 hours"));
        assert!(!is_numbered_item_row("  123. 너무 큰 번호"));
        assert!(!is_numbered_item_row("  Opus 5 · CTX 12% · 5h 34% · 7d 56%"));
    }

    // ===== ★INTEG-LABELLED-BORDER (F1b · integration item 14) - screens captured with surface.read_text from scratch
    //   `claude --bare` seats (claude 2.1.332, cysd 0.15.1 rig, 2026-11-25; round/_evidence/INTEG-LABELLED-BORDER/). =====
    const LB_C1: &str = include_str!("bin/cysd/fixtures/labelled_border/c1-label-login-echo.txt");
    const LB_C2: &str = include_str!("bin/cysd/fixtures/labelled_border/c2-label-branch-echo.txt");
    const LB_C3: &str = include_str!("bin/cysd/fixtures/labelled_border/c3-nolabel-echo.txt");
    const LB_C4: &str = include_str!("bin/cysd/fixtures/labelled_border/c4-605-shape.txt");
    const LB_C6: &str = include_str!("bin/cysd/fixtures/labelled_border/c6-label-hostile-labelled-line.txt");
    const LB_C8: &str = include_str!("bin/cysd/fixtures/labelled_border/c8-label-korean-echo.txt");
    const LB_C10: &str = include_str!("bin/cysd/fixtures/labelled_border/c10-label-wrapped-draft.txt");

    /// The captured screen with its composer row (the last row that starts with the marker) bared to `❯\u{a0}` - what
    /// governance hands [`composer_edit_region_empty`] for a cursor-row suggestion (`composer_rest_empty`).
    fn lb_bare(screen: &str) -> String {
        let mut lines: Vec<String> = screen.lines().map(str::to_string).collect();
        let m = lines.iter().rposition(|l| l.starts_with('❯')).expect("a composer row");
        lines[m] = "❯\u{a0}".to_string();
        lines.join("\n")
    }

    /// (top border, bottom border) around the composer row of a captured screen.
    fn lb_borders(screen: &str) -> (String, String) {
        let lines: Vec<&str> = screen.lines().collect();
        let m = lines.iter().rposition(|l| l.starts_with('❯')).expect("a composer row");
        (lines[m - 1].to_string(), lines[m + 1].to_string())
    }

    /// The bar: an idle composer under a labelled top border is EMPTY (RED at the old rule: the walk went past the border
    /// into the transcript, met the echo of the last prompt and read a draft). c3 (no label) is the control.
    #[test]
    fn labelled_top_border_bounds_the_composer() {
        for (name, scr) in [("c1 session label", LB_C1), ("c2 (Branch) label", LB_C2), ("c4 the 605 shape", LB_C4),
                            ("c8 Korean task label", LB_C8)] {
            let (top, bottom) = lb_borders(scr);
            assert!(is_labelled_top_border(&top, "❯", bottom.chars().count()), "{name}: the captured top border: {top:?}");
            assert!(composer_edit_region_empty(&lb_bare(scr), "❯", None),
                    "{name}: an idle composer under a labelled border reads as a draft");
        }
        assert!(composer_edit_region_empty(&lb_bare(LB_C3), "❯", None), "c3 control: a plain border");
    }

    /// The costly direction (F1b: never trade a block for a lost draft): a pasted border look-alike never stops the walk.
    /// Measured: claude draws every draft continuation row - pasted (c6) and soft-wrapped (c10) - two columns in, so a
    /// look-alike cannot start at column 0. H1 is that captured shape with an indented empty prompt row after it; H2-H5 are
    /// synthetic and pin each guard: width (H2), column 0 (H3), no marker in the label (H4), directly above (H5).
    #[test]
    fn a_border_lookalike_in_a_draft_keeps_the_draft() {
        let c6: Vec<&str> = LB_C6.lines().collect();
        let m = c6.iter().rposition(|l| l.starts_with('❯')).expect("c6 composer row");
        assert!(c6[m + 1].starts_with("  \u{2500}") && c6[m + 1].ends_with(" foo \u{2500}"), "c6: the captured look-alike row");
        let wrapped: Vec<&str> = LB_C10.lines().collect();
        let w = wrapped.iter().rposition(|l| l.starts_with('❯')).expect("c10 composer row");
        assert!(wrapped[w + 1].starts_with("  \u{2500}"), "c10: a soft-wrapped row starts two columns in");
        let bottom = c6[m + 3];
        let width = bottom.chars().count();
        let draft = |rows: &[&str]| -> String {
            let mut v: Vec<&str> = c6[..=m].to_vec();
            v.extend_from_slice(rows);
            v.push(bottom);
            v.push(c6[m + 4]);
            v.join("\n")
        };
        let run = |n: usize| "\u{2500}".repeat(n);
        let h1 = draft(&[c6[m + 1], "  \u{276f}\u{a0}"]);
        let h2 = draft(&[&format!("{} foo \u{2500}", run(40)), "\u{276f}\u{a0}"]);
        let h3_line = format!("  {} foo \u{2500}", run(width - 8));
        let h3 = draft(&[&h3_line, "\u{276f}\u{a0}"]);
        let h4_line = format!("{} \u{276f} x \u{2500}", run(width - 6));
        let h4 = draft(&[&h4_line, "\u{276f}\u{a0}"]);
        for (name, scr) in [("H1 captured indented look-alike", &h1), ("H2 column-0 look-alike, 48 cells", &h2),
                            ("H3 full-width look-alike two columns in", &h3), ("H4 the marker inside the label", &h4)] {
            assert!(!composer_edit_region_empty(scr, "❯", None), "{name}: a real draft read as empty");
        }
        assert_eq!(h3_line.chars().count(), width);
        assert_eq!(h4_line.chars().count(), width);
        // H5: a full-width labelled border NOT directly above the composer row (c1's echo is above it)
        let c1: Vec<&str> = LB_C1.lines().collect();
        let k = c1.iter().rposition(|l| l.starts_with('❯')).expect("c1 composer row");
        let mut h5: Vec<&str> = c1[..k].to_vec();
        h5.push("  a continuation row");
        h5.push("\u{276f}\u{a0}");
        h5.extend_from_slice(&c1[k + 1..]);
        assert!(!composer_edit_region_empty(&h5.join("\n"), "❯", None), "H5: a labelled border two rows up");
    }

    /// The shape rules of the labelled top border (the GREEN predicate), on the captured borders and their edits.
    #[test]
    fn labelled_top_border_shape() {
        let (top, bottom) = lb_borders(LB_C2);
        let w = bottom.chars().count();
        assert!(is_labelled_top_border(&top, "❯", w));
        assert!(!is_labelled_top_border(&top, "❯", w + 1), "a different width is not this box");
        assert!(!is_labelled_top_border(&format!(" {}", &top[3..]), "❯", w), "not at column 0");
        assert!(!is_labelled_top_border(top.trim_end_matches('\u{2500}').trim_end(), "❯", w - 2), "no closing box character");
        assert!(!is_labelled_top_border(&"\u{2500}".repeat(w), "❯", w), "a plain rule is is_rule_line's, not a labelled border");
        // LONGTITLE-2 P3 turned this one round: it takes 0 to 2 cells, and with 2 the line is as wide as the box
        assert!(is_labelled_top_border(&format!("{} \u{1f600}x \u{2500}", "\u{2500}".repeat(w - 6)), "❯", w),
                "an emoji in the title");
        assert!(!is_labelled_top_border(&format!("{} a\u{2500}b \u{2500}", "\u{2500}".repeat(w - 6)), "❯", w),
                "a box character inside the label");
        assert!(!is_labelled_top_border(&format!("\u{2500}\u{2500} x {}", "\u{2500}".repeat(w - 5)), "❯", w),
                "the leading run is shorter than a rule");
        let (ktop, kbottom) = lb_borders(LB_C8);
        assert!(ktop.chars().count() < kbottom.chars().count(), "c8: wide label characters");
        assert!(is_labelled_top_border(&ktop, "❯", kbottom.chars().count()), "c8 Korean label at its display width");
        assert!(!is_labelled_top_border(&top.replace("login", "›ogin"), "›", w), "the adapter marker inside the label");
    }

    /// 어휘 파리티 — 모달 어휘는 코퍼스 `widget`·`confirm_echo` 집합의 **부분집합**이다(두 벌 드리프트 차단).
    /// 관문 needle(질문형)은 어휘에 없다 — 그 사본 금지는 H-READY-13 ⓑ 가 별도로 집행한다.
    #[test]
    fn modal_vocabulary_is_a_subset_of_the_corpus_widget_and_echo_sets() {
        let gates = first_run_gates::builtin();
        let widgets: Vec<&str> = gates.iter().flat_map(|g| g.widget.iter().map(String::as_str)).collect();
        let echoes: Vec<&str> = gates.iter().flat_map(|g| g.confirm_echo.iter().map(String::as_str)).collect();
        let needles: Vec<&str> = gates.iter().flat_map(|g| g.needles.iter().map(String::as_str)).collect();
        for f in MODAL_FOOTER {
            assert!(widgets.contains(&f), "푸터 어휘 {f:?} 가 코퍼스 widget 에 없다(드리프트)");
        }
        for l in MODAL_CHOICE_LABELS {
            assert!(echoes.contains(&l), "선택지 어휘 {l:?} 가 코퍼스 confirm_echo 에 없다(드리프트)");
            assert!(!needles.contains(&l), "선택지 어휘 {l:?} 가 needle 이다 — 에코/라벨은 needle 이 아니어야 한다");
        }
        assert!(echoes.contains(&MODAL_EXIT_LABEL));
        assert!(MODAL_CHOICE_LABELS.contains(&MODAL_EXIT_LABEL));
    }

    #[test]
    fn idle_quiet_from_folds_missing_and_non_finite_to_unobserved() {
        assert_eq!(idle_quiet_from(None), None);
        assert_eq!(idle_quiet_from(Some(f64::NAN)), None);
        assert_eq!(idle_quiet_from(Some(f64::INFINITY)), None);
        assert_eq!(idle_quiet_from(Some(BOOT_VALVE_QUIET_SECS - 0.001)), Some(false));
        assert_eq!(idle_quiet_from(Some(BOOT_VALVE_QUIET_SECS)), Some(true));
        assert_eq!(idle_quiet_from(Some(0.0)), Some(false));
        assert_eq!(idle_quiet_from(Some(120.0)), Some(true));
    }

    /// 관문이 아닌 화면 표를 **판정 전체**로 관통한다 — 코퍼스 층 검체만으로는 새 `judge` 의 거부를
    /// 재지 못한다(codex 설계 검토 Q5). 진짜 모달(권한 프롬프트)과 본문 표(감사 문서)만 보류다.
    #[test]
    fn non_gate_screens_through_judge_hold_only_true_modals() {
        let gates = first_run_gates::builtin();
        // ★(0.14.31 · 리뷰 R1) 두 표를 이어서 돈다 — 위 `modal_signature` 기대표와 같은 이유.
        for &(id, screen) in fixtures::NON_GATE_SCREENS
            .iter()
            .chain(fixtures::MEASURED_NON_CORPUS_MODALS)
        {
            let v = judge(&boot_all_open(screen, &gates));
            match id {
                // ★(0.14.31 · WP-1 H-2) 실측 벤더 모달(2.1.261 커스텀 API 키 확인창)은 코퍼스 밖이지만
                //   `Enter to confirm` ∧ `Esc to cancel` 푸터가 전경이라 H-1 의 모달 축이 보류한다 —
                //   그 보류가 곧 "코퍼스에 없는 새 관문에 Return 이 나가지 않는다" 의 실측 증거다.
                "live-permission-prompt" | "audit-log-line" | "custom-api-key-modal-2.1.261" => assert!(
                    held_as(&v, MODAL_UNKNOWN_ID),
                    "{id}: 모달 어휘가 전경인데 보류가 아니다: {v:?}"
                ),
                _ => assert!(v.is_ready(), "{id}: 건강한 화면이 보류로 접혔다(부트 라이브락 방향): {v:?}"),
            }
        }
    }

    /// 롤백은 두 변경(모달 거부 · 밸브 창)을 **함께** 종전으로 되돌린다 — 반쪽 롤백 없음.
    #[test]
    fn legacy_v1_disables_modal_rejection_and_valve_window_together() {
        let gates = first_run_gates::builtin();
        let clipped = clip_tail(fixtures::FOLDER_TRUST, 3);
        let mut o = obs(&clipped, "", &gates);
        o.agent_alive = Some(true);
        o.bare_shell = Some(false);
        o.marker = None;
        o.time_fallback_reached = false;
        o.idle_quiet = None;
        assert!(held_as(&judge(&o), MODAL_UNKNOWN_ID), "신동작: 잘린 관문은 모달 보류다: {:?}", judge(&o));
        // 모달이 아닌 화면에서는 창 전이라 미충족(밸브 창) — 두 축 모두 신동작.
        let mut plain = o.clone();
        plain.screen = "살아있는 TUI 를 그리는 중\n";
        plain.tail_is_shell_prompt = Some(true);
        assert_eq!(judge(&plain), Verdict::NotYet, "신동작: 창 전에는 밸브가 닫힌다");
        plain.legacy_v1 = true;
        assert_eq!(judge(&plain), Verdict::Ready { evidence: Evidence::Valve }, "롤백이 종전 밸브를 되살리지 않는다");
        o.legacy_v1 = true;
        assert_eq!(judge(&o), Verdict::Ready { evidence: Evidence::Valve }, "롤백이 종전 판정을 되살리지 않는다");
        assert_eq!(ModalSignature { kinds: vec!["a", "b"], flat_end: 0, cursor_on_exit: false }.title(), "미등재 모달(a+b)");
    }

    // ----- S1-QUEUEBLOCK (dept-5 ticket TICKET-S1-QUEUEBLOCK.md, 2026-11-22): an empty composer under a LABELLED top border -----

    /// Saved screens of the dept-5 head seat s595 (base CEO captures with `cys read-screen --composer`, read-only); each file is
    /// the capture's `text` field copied byte for byte (`src/testdata/composer_labelled_border/`):
    ///   · `s595-1842-empty-62x117.txt` <- `~/.cys/state/ceo/restore-20261122-1839/comp5.json` (sha16 0ae910dcfdc4381a), verdict draft
    ///   · `s595-0935-empty-62x152.txt` <- `~/.cys/state/ceo/dept5-release-20261122/composer-595-0935.json` (sha16 5d18721c9d56a303), verdict draft
    ///   · `s595-2212-suggestion-56rows.txt` <- `~/.cys/state/ceo/restore-20261122-1839/s595x.json` (sha16 cc2e852130a7705b), verdict draft;
    ///     its marker row holds a dim suggestion (`after_cursor_dim` true), so it is read here the way `governance::composer_rest_empty`
    ///     reads it: the marker row cut to its glyph.
    /// One edit for the repository's secret scan (no personal home path in tracked files): the capturing account's home folder
    /// name is replaced by the dummy user name x in transcript rows far above the composer (1842: rows 13, 14, 33; 2212: row
    /// 24). No composer, border or echo row changed.
    const QB_S595_1842: &str = include_str!("testdata/composer_labelled_border/s595-1842-empty-62x117.txt");
    const QB_S595_0935: &str = include_str!("testdata/composer_labelled_border/s595-0935-empty-62x152.txt");
    const QB_S595_2212: &str = include_str!("testdata/composer_labelled_border/s595-2212-suggestion-56rows.txt");

    fn qb_marker_row(lines: &[&str]) -> usize {
        lines
            .iter()
            .rposition(|l| crate::agent_markers::leading_marker_index("❯", l).is_some())
            .expect("the screen holds a composer row")
    }

    /// The screen with its last leading-marker row cut to the glyph, indentation kept (the copy `governance::composer_rest_empty`
    /// builds with `&line[..mi + marker.len()]`).
    fn qb_marker_row_bare(screen: &str) -> String {
        let lines: Vec<&str> = screen.lines().collect();
        let li = qb_marker_row(&lines);
        let mi = crate::agent_markers::leading_marker_index("❯", lines[li]).expect("marker");
        let bare = &lines[li][..mi + "❯".len()];
        lines.iter().enumerate().map(|(i, l)| if i == li { bare } else { *l }).collect::<Vec<&str>>().join("\n")
    }

    /// The last `n` rows of a capture (INFERRED stand-in for a shorter pane of the same width: rows are cut, not re-captured).
    fn qb_last_rows(screen: &str, n: usize) -> String {
        let lines: Vec<&str> = screen.lines().collect();
        lines[lines.len() - n..].join("\n")
    }

    /// Is this row a labelled box border as the saved screens draw it: col 0, box characters first, a box character last, some
    /// other text between (test-side recogniser for building controls; it is not the product predicate).
    fn qb_is_labelled_border(l: &str) -> bool {
        l.starts_with('─')
            && l.trim_end().ends_with('─')
            && l.chars().any(|c| !(c.is_whitespace() || ('\u{2500}'..='\u{259F}').contains(&c)))
    }

    /// Control: every labelled border replaced by a plain rule of the same length - the label is the only difference.
    fn qb_plain_border(screen: &str) -> String {
        screen
            .lines()
            .map(|l| if qb_is_labelled_border(l) { "─".repeat(l.chars().count()) } else { l.to_string() })
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// S1-QUEUEBLOCK item 2/3 - an EMPTY composer whose top border carries a label (here a task title) and with an earlier prompt
    /// echo still on screen reads exactly as the same box with a plain top border, in a tall pane and in a short one. At v0.15.1
    /// `is_rule_line` rejects the labelled border, `marker_row_is_composer_row` walks past it up to the prompt echo, `strong` is
    /// false and the edit region reads not empty (the head's queue was held 7 h 38 min on 2026-11-22).
    #[test]
    fn s1_queueblock_empty_composer_under_a_labelled_top_border_reads_like_the_plain_box() {
        let cases: [(&str, String); 4] = [
            ("s595-1842 tall 62 rows", QB_S595_1842.to_string()),
            ("s595-0935 tall 62 rows", QB_S595_0935.to_string()),
            ("s595-2212 tall 56 rows, suggestion cut", qb_marker_row_bare(QB_S595_2212)),
            ("s595-2212 short 20 rows, suggestion cut", qb_last_rows(&qb_marker_row_bare(QB_S595_2212), 20)),
        ];
        let mut wrong: Vec<String> = Vec::new();
        for (name, screen) in &cases {
            let lines: Vec<&str> = screen.lines().collect();
            let li = qb_marker_row(&lines);
            let border = lines[li - 1];
            // premises of the specimen (hold at the base too)
            assert!(
                !is_rule_line(border) && qb_is_labelled_border(border),
                "{name}: a labelled top border directly above the composer row: {border:?}"
            );
            assert!(lines[li].trim_start().trim_start_matches('❯').trim().is_empty(), "{name}: the composer row is empty");
            assert!(
                lines[..li - 1].iter().any(|l| crate::agent_markers::leading_marker_index("❯", l).is_some()),
                "{name}: an earlier prompt echo is on screen"
            );
            let plain = qb_plain_border(screen);
            assert!(composer_edit_region_empty(&plain, "❯", None), "{name}: control - the plain top border reads empty");
            // the reading under test: the label changes no reading of the box (every case is collected, then judged)
            for (what, labelled, control) in [
                ("composer_edit_region_empty", composer_edit_region_empty(screen, "❯", None), composer_edit_region_empty(&plain, "❯", None)),
                ("composer_layout_static_ok", composer_layout_static_ok(screen, "❯", None, None), composer_layout_static_ok(&plain, "❯", None, None)),
                ("waiting_prompt_with_harmless_trailer", waiting_prompt_with_harmless_trailer(screen, "❯"), waiting_prompt_with_harmless_trailer(&plain, "❯")),
            ] {
                if labelled != control {
                    wrong.push(format!("{name}: {what} = {labelled} under the label, {control} under a plain border"));
                }
            }
        }
        assert!(wrong.is_empty(), "an empty composer under a labelled top border read differently from the plain box (S1-QUEUEBLOCK): {wrong:#?}");
        // Controls cut from the same captures: with no earlier echo on screen the walk ends at the top and the box reads empty at the
        // base already (what the base CEO measured at 18:44:39 after resizing s595 to 20 rows).
        for (name, screen) in [("s595-1842 short 20", qb_last_rows(QB_S595_1842, 20)), ("s595-0935 short 20", qb_last_rows(QB_S595_0935, 20))] {
            let lines: Vec<&str> = screen.lines().collect();
            let li = qb_marker_row(&lines);
            assert!(!lines[..li].iter().any(|l| l.contains('❯')), "{name}: no earlier echo on screen");
            assert!(composer_edit_region_empty(&screen, "❯", None), "{name}");
        }
    }

    /// Draft rows as claude 2.1.330 draws them between the composer's top and bottom border - shapes MEASURED in a pty
    /// (round/_evidence/S1-QUEUEBLOCK/indent-rig2 at 80 columns, wrap-rig-30 at 30 columns): the first row is the marker +
    /// U+00A0 + text at col 0; every further row (typed backslash-Return, pasted newline, soft wrap) starts at col 2.
    /// Rows marked "text chosen" keep the measured shape with other words.
    const QB_DRAFTS: [(&str, &[&str]); 11] = [
        ("typed line, border-like line, prompt line (indent-rig2/01)", &["❯\u{a0}draft first line", "  ──────── label ─", "  ❯"]),
        ("pasted line, plain rule line, prompt line (text chosen)", &["❯\u{a0}pasted first line", "  ────────────────", "  ❯"]),
        ("pasted border-like first line, prompt line (indent-rig2/04)", &["❯\u{a0}──────── label ─", "  ❯"]),
        ("multi-line draft (text chosen)", &["❯\u{a0}첫 줄 초안", "  둘째 줄 초안"]),
        ("empty first line, border-like second line (text chosen)", &["❯\u{a0}", "  ──────── label ─"]),
        ("empty first line, plain rule second line (text chosen)", &["❯\u{a0}", "  ────────────────"]),
        ("empty first line, status-like second line (text chosen)", &["❯\u{a0}", "  ⏵⏵ bypass permissions on (shift+tab to cycle)"]),
        ("narrow 30: words wrap into a border-like run (wrap-rig-30/03)", &["❯\u{a0}abc def ghi jkl mno pqr", "  stu vwx yz ──────── label", "  ─"]),
        ("narrow 30: long border-like second line (wrap-rig-30/04)", &["❯\u{a0}first line", "  ──────────────────────────", "  ────────── label ─", "  ❯"]),
        ("narrow 30: border-like first line longer than a row (wrap-rig-30/06)", &["❯\u{a0}──────────────────────────", "  ────────── label ─", "  ❯"]),
        ("narrow 30: fill then border-like run (wrap-rig-30/01)", &["❯\u{a0}xxxxxxxxxxxxxxxxxxxxxxxxxx", "  xx──────── label ─"]),
    ];

    /// The saved s595 screen (`QB_S595_1842`) with its empty composer row replaced by `rows` (DERIVED: real transcript, real
    /// labelled border, real bottom border and status rows; the draft rows are the measured shapes above).
    fn qb_with_draft(rows: &[&str]) -> String {
        let lines: Vec<&str> = QB_S595_1842.lines().collect();
        let li = qb_marker_row(&lines);
        let mut v: Vec<&str> = lines[..li].to_vec();
        v.extend_from_slice(rows);
        v.extend_from_slice(&lines[li + 1..]);
        v.join("\n")
    }

    /// S1-QUEUEBLOCK item 4 (the other direction - priority 1: a real draft is never read as empty). Every composer holding a
    /// real draft reads NOT empty under the labelled top border - in the tall saved screen (an earlier prompt echo on screen)
    /// and in its last 20 rows (no echo: the upward walk reaches the top) - in every consumer of the scanner, exactly as under
    /// a plain top border; also when the cursor row is cut to its glyph (the copy `governance::composer_rest_empty` reads for a
    /// Home-moved draft). A modal over the composer never reads as an empty composer.
    #[test]
    fn s1_queueblock_real_drafts_under_a_labelled_top_border_stay_drafts() {
        let mut seen = 0usize;
        let mut wrong: Vec<String> = Vec::new();
        for (name, rows) in QB_DRAFTS {
            let tall = qb_with_draft(rows);
            for (h, screen) in [("tall", tall.clone()), ("short 20", qb_last_rows(&tall, 20))] {
                let lines: Vec<&str> = screen.lines().collect();
                let li = qb_marker_row(&lines);
                let mut variants = vec![("as drawn", screen.clone())];
                if !lines[li].trim_start().trim_start_matches('❯').trim().is_empty() {
                    variants.push(("cursor row cut to its glyph", qb_marker_row_bare(&screen)));
                }
                for (cut, s) in &variants {
                    for (border, s) in [("labelled", s.clone()), ("plain", qb_plain_border(s))] {
                        for (what, got) in [
                            ("composer_edit_region_empty", composer_edit_region_empty(&s, "❯", None)),
                            ("composer_layout_static_ok", composer_layout_static_ok(&s, "❯", None, Some(true))),
                            ("waiting_prompt_with_harmless_trailer", waiting_prompt_with_harmless_trailer(&s, "❯")),
                        ] {
                            if got {
                                wrong.push(format!("{name} / {h} / {cut} / {border}: {what} true on a real draft"));
                            }
                        }
                        seen += 1;
                    }
                }
            }
        }
        // a modal over the composer: an empty composer and a draft, each with the live permission prompt drawn below the box
        for (name, base) in [("empty composer + modal", QB_S595_1842.to_string()), ("draft + modal", qb_with_draft(QB_DRAFTS[3].1))] {
            let s = format!("{}\n{}", base, fixtures::LIVE_PERMISSION_PROMPT);
            for (what, got) in [
                ("composer_edit_region_empty", composer_edit_region_empty(&s, "❯", None)),
                ("composer_layout_static_ok", composer_layout_static_ok(&s, "❯", None, Some(true))),
            ] {
                if got {
                    wrong.push(format!("{name}: {what} true under a modal"));
                }
            }
            seen += 1;
        }
        assert!(seen >= 2 * 2 * QB_DRAFTS.len() + 2, "every case ran: {seen}");
        assert!(wrong.is_empty(), "a real draft (or a modal) read as an empty composer (S1-QUEUEBLOCK item 4): {wrong:#?}");
    }

    /// S1-QUEUEBLOCK - the narrowness of the change (priority 4: no new reading for anything the ticket does not name). Shapes
    /// that are NOT the measured labelled top border directly above the composer row keep the base reading (not empty) on the
    /// saved s595 screen (DERIVED: one row edited): a row between the border and the composer row, the border at col 2 (where
    /// draft rows start), a box run of 7 at the start (below `PROMPT_TRAILER_RULE_MIN_RUN`), no box character at the end.
    #[test]
    fn s1_queueblock_only_the_measured_border_directly_above_the_composer_row_counts() {
        let lines: Vec<&str> = QB_S595_1842.lines().collect();
        let li = qb_marker_row(&lines);
        let border = lines[li - 1];
        let label_tail = border.trim_start_matches('─');
        let replaced = |row: String| -> String {
            lines.iter().enumerate().map(|(i, l)| if i + 1 == li { row.clone() } else { l.to_string() }).collect::<Vec<String>>().join("\n")
        };
        let mut stray: Vec<&str> = lines.clone();
        stray.insert(li, "  a transcript row between the border and the prompt");
        let cases: [(&str, String); 5] = [
            ("a row between the labelled border and the composer row", stray.join("\n")),
            ("the labelled border at col 2", replaced(format!("  {border}"))),
            ("a box run of 7 at the start", replaced(format!("{}{}", "─".repeat(PROMPT_TRAILER_RULE_MIN_RUN - 1), label_tail))),
            ("no box character at the end", replaced(border.trim_end().trim_end_matches('─').trim_end().to_string())),
            // SYNTHETIC (R1): a top border of 7 box characters over the full-width bottom border pins the length bound of
            // `is_labelled_top_border`. The 7-column narrow-pane defect itself is out of scope and not fixed here.
            ("a top border of 7 box characters only", replaced("─".repeat(PROMPT_TRAILER_RULE_MIN_RUN - 1))),
        ];
        for (name, s) in &cases {
            assert!(!composer_edit_region_empty(s, "❯", None), "{name}: read empty - the change reached a shape it does not name");
            assert!(!composer_layout_static_ok(s, "❯", None, Some(true)), "{name}");
            assert!(!waiting_prompt_with_harmless_trailer(s, "❯"), "{name}");
        }
    }

    // ----- A6605 (owner order 2026-12-21; round/tickets-0156/TICKET-A6605-LONGTITLE-722.md): a session title that fills the TOP border -----
    /// Two real screens (`cys read-screen --composer`) with their SHAPE kept and their TEXT masked: the CEO seat s381, idle, 60
    /// columns, verdict `draft` (original sha16 934836775acb2967, not in this repository), and the control seat s133 with a plain
    /// border, verdict `empty` (original 73d3b93f0a6241dd). The masking step, on every row above the kept ones (s381 rows 1-58,
    /// the title in the border included; s133 rows 1-61): wide letter -> `가`, any other letter -> `x`, digit -> `0`. Spaces,
    /// punctuation, box characters and symbols stay; the box around the marker row and the footer are kept whole. Every row keeps
    /// its cell widths, and the readers say the same of the original and of the masked screen.
    const LT_S381: &str = include_str!("testdata/composer_labelled_border/s381-1555-empty-60x64.txt");
    const LT_S133: &str = include_str!("testdata/composer_labelled_border/s133-empty-60-plain-border.txt");

    /// The saved s381 screen with the row above its composer row replaced by `border` and the composer row by `rows`.
    fn lt_screen(border: &[&str], rows: &[&str]) -> String {
        let lines: Vec<&str> = LT_S381.lines().collect();
        let li = qb_marker_row(&lines);
        let mut v: Vec<&str> = lines[..li - 1].to_vec();
        v.extend_from_slice(border);
        v.extend_from_slice(rows);
        v.extend_from_slice(&lines[li + 1..]);
        v.join("\n")
    }

    /// The width of the s381 box (its closing border).
    fn lt_width() -> usize {
        lb_borders(LT_S381).1.trim_end().chars().count()
    }

    /// SYNTHETIC top border, `width` cells wide: `lead` box characters, one space, a cut title, one space, `tail` box characters.
    fn lt_border(lead: usize, width: usize, tail: usize) -> String {
        let n = width - lead - tail - 3;
        let title: String = "a-session-title-that-fills-the-border-".chars().cycle().take(n).collect();
        format!("{} {title}\u{2026} {}", "\u{2500}".repeat(lead), "\u{2500}".repeat(tail))
    }

    /// The three readers of the composer region on one screen.
    fn lt_reads(s: &str) -> [bool; 3] {
        [composer_edit_region_empty(s, "❯", None), composer_layout_static_ok(s, "❯", None, None), waiting_prompt_with_harmless_trailer(s, "❯")]
    }

    /// Control: what the three readers say of the idle s381 screen under a PLAIN top border of the same width.
    fn lt_idle() -> [bool; 3] {
        let plain = lt_reads(&lt_screen(&[&"\u{2500}".repeat(lt_width())], &["❯\u{a0}"]));
        assert!(plain[0], "control: the plain box reads empty");
        plain
    }

    /// The bar, on the real screen: the title fills the width, so the top border is one space, the title, one space, one box
    /// character. An earlier prompt echo is on screen, so the walk that misses the border ends there and calls the box a draft.
    #[test]
    fn a6605_idle_composer_under_a_title_that_fills_the_border_is_empty() {
        let (top, bottom) = lb_borders(LT_S381);
        assert!(top.starts_with(" [") && top.ends_with(" \u{2500}") && cell_width(&top) == Some(lt_width()), "the specimen: {top:?}");
        assert!(is_rule_line(&bottom), "the specimen's closing border: {bottom:?}");
        assert!(composer_edit_region_empty(LT_S381, "❯", None), "s381 idle, title fills the border: read as a draft");
        assert_eq!(lt_reads(LT_S381), lt_idle(), "s381: the title changes a reading of the box");
    }

    /// No saved screen with a lead of 1-7 was found (2026-12-21), so these rows are SYNTHETIC: a slightly shorter title leaves 0-7
    /// box characters at the start, still fewer than [`PROMPT_TRAILER_RULE_MIN_RUN`].
    #[test]
    fn a6605_synthetic_leads_0_to_7_of_a_titled_border_read_empty() {
        let (w, idle) = (lt_width(), lt_idle());
        let wrong: Vec<usize> = (0..PROMPT_TRAILER_RULE_MIN_RUN)
            .filter(|lead| lt_reads(&lt_screen(&[&lt_border(*lead, w, 1)], &["❯\u{a0}"])) != idle)
            .collect();
        assert!(wrong.is_empty(), "an idle composer read as a draft at leads {wrong:?}");
    }

    /// Green before and after: a plain border (s133), the failing screen cut to its last 20 rows (no echo left), leads of 8 and more.
    #[test]
    fn a6605_controls_read_empty_before_and_after() {
        assert!(composer_edit_region_empty(LT_S133, "❯", None), "s133, plain border");
        let short = qb_last_rows(LT_S381, 20);
        assert_eq!(short.matches('❯').count(), 1, "no echo in the last 20 rows");
        assert!(composer_edit_region_empty(&short, "❯", None), "s381, last 20 rows");
        for (lead, tail) in [(8, 1), (9, 1), (20, 1), (8, 3)] {
            assert_eq!(lt_reads(&lt_screen(&[&lt_border(lead, lt_width(), tail)], &["❯\u{a0}"])), lt_idle(), "lead {lead}, tail {tail}");
        }
    }

    /// The costly direction, green before and after: a real unsent draft is never read empty. Each draft stands under the real s381
    /// border and under a lead of 3; a look-alike line inside a draft is drawn two columns in, as Claude draws every further row.
    #[test]
    fn a6605_a_real_draft_stays_a_draft() {
        let w = lt_width();
        let (top, _) = lb_borders(LT_S381);
        let three = lt_border(3, w, 1);
        let two_in = format!("  {}", lt_border(0, w - 1, 1).trim_start()); // two spaces, box width
        let two_in_3 = format!("  {}", lt_border(3, w - 2, 1)); // two columns in, three box characters, box width
        assert_eq!((cell_width(&two_in), cell_width(&two_in_3)), (Some(w), Some(w)));
        let drafts: [(&str, Vec<&str>); 7] = [
            ("a typed line", vec!["❯\u{a0}a typed but unsent line"]),
            ("an empty first row, text on the second", vec!["❯\u{a0}", "  second row of the draft"]),
            ("an empty first row, a pasted look-alike", vec!["❯\u{a0}", two_in.as_str()]),
            ("a pasted look-alike, then a pasted prompt row", vec!["❯\u{a0}pasted first line", two_in.as_str(), "  ❯"]),
            ("the same with three box characters", vec!["❯\u{a0}pasted first line", two_in_3.as_str(), "  ❯\u{a0}"]),
            ("a look-alike first row, then a pasted prompt row", vec!["❯\u{a0}[x] a title \u{2500}", "  ❯"]),
            ("a typed line that is itself a look-alike", vec!["❯\u{a0}\u{2500} a title \u{2500}"]),
        ];
        for border in [top.as_str(), three.as_str()] {
            for (name, rows) in &drafts {
                assert_eq!(lt_reads(&lt_screen(&[border], rows)), [false; 3], "{name}: a real draft read as empty");
            }
        }
    }

    /// Rows directly above the composer row that are NOT the measured border keep today's reading (draft), green before and after.
    #[test]
    fn a6605_other_rows_above_the_composer_change_nothing() {
        let w = lt_width();
        let zero = lt_border(0, w, 1);
        let three = lt_border(3, w, 1);
        let rows: [(&str, Vec<String>); 14] = [
            ("two spaces at the start", vec![format!("  {}", lt_border(0, w - 1, 1).trim_start())]),
            ("one space, then box characters", vec![format!(" {}", lt_border(3, w - 1, 1))]),
            ("no space at the start", vec![format!("x{}", &zero[1..])]),
            ("one cell too narrow", vec![lt_border(0, w - 1, 1)]),
            ("one cell too wide", vec![lt_border(0, w + 1, 1)]),
            ("lead 3, one cell too narrow", vec![lt_border(3, w - 1, 1)]),
            ("two closing box characters", vec![lt_border(0, w, 2)]),
            ("lead 3, two closing box characters", vec![lt_border(3, w, 2)]),
            ("lead 3, two spaces after it", vec![three.replacen("\u{2500} a-", "\u{2500}  -", 1)]),
            ("two spaces before the closing box character", vec![zero.replacen("\u{2026} ", "  ", 1)]),
            ("no closing box character", vec![zero.replacen('\u{2500}', "x", 1)]),
            ("a box character inside the title", vec![zero.replacen("title", "ti\u{2500}le", 1)]),
            // KNOWN LIMIT (head 722, addendum 1): a title that holds the prompt marker keeps reading as a draft.
            ("the prompt marker inside the title", vec![zero.replacen("title", "ti❯le", 1)]),
            ("the border is not directly above the composer row", vec![zero.clone(), "  a row between".to_string()]),
        ];
        for (name, above) in &rows {
            let above: Vec<&str> = above.iter().map(String::as_str).collect();
            assert_eq!(lt_reads(&lt_screen(&above, &["❯\u{a0}"])), [false; 3], "{name}: the row above {above:?}");
        }
        assert!(!is_labelled_top_border(&zero.replacen("title", "ti›le", 1), "›", w), "the adapter's own marker inside the title");
    }

    /// LONGTITLE-2 P3: titles with a character whose width is not certain here: (title, its width as claude draws it, the cells
    /// that are certain, the characters that are not).
    const LT_SIGNS: [(&str, usize, usize, usize); 6] = [
        ("a \u{2192} b", 5, 4, 1),                           // an arrow
        ("\u{2713} xxxx", 6, 5, 1),                          // a check mark
        ("\u{2705} xxxx", 7, 5, 1),                          // the check mark that is an emoji
        ("\u{1f600} xxxx", 7, 5, 1),                         // one emoji
        ("\u{1f469}\u{200d}\u{1f4bb} xxxx", 7, 5, 3),        // a joined emoji: two and the joiner
        ("\u{e07}\u{e32}\u{e19}\u{e43}\u{e2b}\u{e21}\u{e48}", 6, 0, 7), // a Thai word, its last sign stands above a letter
    ];

    /// A top border with `lead` box characters in front of the title.
    fn lt_signed(lead: usize, title: &str) -> String {
        format!("{} {title} \u{2500}", "\u{2500}".repeat(lead))
    }

    #[test]
    fn longtitle2_a_title_with_a_character_of_unknown_width_is_a_border() {
        let w = lt_width();
        let bottom = "\u{2500}".repeat(w);
        for (title, cells, sure, unsure) in LT_SIGNS {
            let fills = format!(" {title}{} \u{2500}", "x".repeat(w - 3 - cells));
            let mut tops = vec![lt_signed(w - 3 - cells, title), fills];
            // the least and the greatest width that it can have
            tops.extend([lt_signed(w - 3 - sure, title), lt_signed(w - 3 - sure - 2 * unsure, title)]);
            for top in &tops {
                assert!(claude_composer_borders(top, &bottom), "{top:?}");
                assert_eq!(lt_reads(&lt_screen(&[top], &["❯\u{a0}"])), lt_idle(), "{top:?}");
            }
        }
    }

    /// Controls, the same before and after: a line that cannot be as wide as the box, and a box that somebody quotes.
    #[test]
    fn longtitle2_a_border_of_another_width_and_a_quoted_box_are_none() {
        let w = lt_width();
        let bottom = "\u{2500}".repeat(w);
        for (title, cells, sure, unsure) in LT_SIGNS {
            let top = lt_signed(w - 3 - cells, title);
            let quoted = format!("  {}", lt_signed(w - 5 - cells, title)); // claude draws every row of a draft two columns in
            for (what, line) in [
                ("too short", lt_signed(w - 4 - sure - 2 * unsure, title)),
                ("too long", lt_signed(w - 2 - sure, title)),
                ("quoted", quoted.clone()),
                ("quoted, one column in, with a box line", format!(" {}", lt_signed(w - 4 - cells, title))),
                ("no closing box character", format!("{}x", lt_signed(w - 4 - cells, title))),
                ("a box character in the title", lt_signed(w - 4 - cells, &format!("\u{2500}{title}"))),
                ("the prompt marker in the title", lt_signed(w - 4 - cells, &format!("❯{title}"))),
            ] {
                assert!(!claude_composer_borders(&line, &bottom), "{what}: {line:?}");
                assert_eq!(lt_reads(&lt_screen(&[&line], &["❯\u{a0}"])), [false; 3], "{what}: {line:?}");
            }
            for rows in [vec!["❯\u{a0}pasted first line", quoted.as_str(), "  ❯"], vec!["❯\u{a0}", "  second row"], vec!["❯\u{a0}typed"]] {
                assert_eq!(lt_reads(&lt_screen(&[&top], &rows)), [false; 3], "a draft read as empty: {rows:?} under {top:?}");
            }
        }
    }

    // S1-QUEUEBLOCK FIX 1 (ADDENDUM-1, reviewer-codex r1 QB-M1). RECORDED screens: reviewer-codex's own fixtures of the
    // repository-supported borderless layout (`fixtures::LIVE_TUI_AT_PROMPT`: status rows ABOVE the prompt, nothing below),
    // copied byte for byte from ~/.cys/state/reviewer-codex/s1-queueblock-check/r1-regression-o4qoexyo/screens/ (sha256/16:
    // claude-bare-multiline 031c990603f70ce3, codex-bare-multiline 303096db59732354, claude-bare-empty 8db5351cca96b089,
    // codex-bare-empty 6dd8628d82de6641).
    const QB_BARE_CLAUDE_DRAFT: &str = include_str!("testdata/composer_borderless/claude-bare-multiline.txt");
    const QB_BARE_CODEX_DRAFT: &str = include_str!("testdata/composer_borderless/codex-bare-multiline.txt");
    const QB_BARE_CLAUDE_EMPTY: &str = include_str!("testdata/composer_borderless/claude-bare-empty.txt");
    const QB_BARE_CODEX_EMPTY: &str = include_str!("testdata/composer_borderless/codex-bare-empty.txt");

    /// S1-QUEUEBLOCK FIX 1 (priority 1: a real draft is never read as empty). A multi-line draft whose LAST row is a typed or
    /// pasted prompt glyph read EMPTY at v0.15.1 and at 19697fb3: [`scan_composer`] picks the last marker-led row (the glyph),
    /// nothing is below it, and the trailer-empty branch answered "empty" before anything asked whether that row is the
    /// composer row (codex QB-M1; the daemon may then type a queued message over the person's text). RECORDED: codex's two
    /// screens. SIBLINGS (own, the shapes ADDENDUM-1 names): two glyph rows, the glyph row in the middle, a wrapped first row
    /// (narrow pane; continuation rows start at col 2 - MEASURED claude 2.1.330, `S1-QUEUEBLOCK/wrap-rig-30`), a paragraph
    /// break (blank and space-padded), the NBSP marker row claude 2.1.330 draws, a labelled box whose bottom is not drawn yet
    /// and one with its bottom, the codex composer glyph.
    #[test]
    fn s1_queueblock_fix1_a_draft_ending_in_a_glyph_row_is_not_empty() {
        const PRE: &str = "Earlier response.\n? for shortcuts\n…43% context left\n";
        let label = "──────── fixture label ─";
        let bottom = "─".repeat(28);
        let cases: Vec<(&str, &str, String)> = vec![
            ("RECORDED claude-bare-multiline", "❯", QB_BARE_CLAUDE_DRAFT.to_string()),
            ("RECORDED codex-bare-multiline", "›", QB_BARE_CODEX_DRAFT.to_string()),
            ("two glyph rows", "❯", format!("{PRE}❯ fixture first line\n  ❯\n  ❯")),
            ("the glyph row in the middle", "❯", format!("{PRE}❯ fixture first line\n  ❯\n  fixture last line")),
            ("wrapped first row (narrow pane)", "❯", format!("{PRE}❯ fixture first\n  line wrapped\n  ❯")),
            ("paragraph break before the glyph", "❯", format!("{PRE}❯ fixture first paragraph\n\n  ❯")),
            ("space-padded blank row before the glyph", "❯", format!("{PRE}❯ fixture first paragraph\n   \n  ❯")),
            ("NBSP marker rows as claude 2.1.330 draws them", "❯", format!("{PRE}❯\u{a0}fixture first line\n  ❯\u{a0}")),
            ("labelled box, bottom not drawn yet", "❯", format!("{label}\n❯\u{a0}fixture first line\n  ❯")),
            ("labelled box with its bottom", "❯", format!("{label}\n❯\u{a0}fixture first line\n  ❯\n{bottom}\n  ? for shortcuts")),
            ("codex: two glyph rows", "›", format!("{PRE}› fixture first line\n  ›\n  ›")),
            ("codex: wrapped first row", "›", format!("{PRE}› fixture first\n  line wrapped\n  ›")),
        ];
        let mut wrong: Vec<String> = Vec::new();
        for (name, marker, s) in &cases {
            if composer_edit_region_empty(s, marker, None) {
                wrong.push(format!("{name}: the edit region read EMPTY"));
            }
        }
        assert_eq!(cases.len(), 12, "every case is listed");
        assert!(wrong.is_empty(), "a real draft ending in a glyph row read as an empty composer (S1-QUEUEBLOCK FIX 1): {wrong:#?}");
    }

    /// S1-QUEUEBLOCK FIX 1 - the other direction (priority 2: an empty composer still reads empty). The borderless empty
    /// composers (RECORDED codex controls, `fixtures::LIVE_TUI_AT_PROMPT`), the saved labelled-box head screen, and two
    /// composer rows drawn INDENTED with no marker row above them in their block (a status row or a box rule is the first
    /// col-0 row above; the codex idle layout of `cys.rs` before its test strips the indent) keep reading empty, and the
    /// fix leaves the two other readings of the scanner (modal-history, layout evidence) as they were.
    #[test]
    fn s1_queueblock_fix1_empty_composers_stay_empty() {
        const PRE: &str = "Earlier response.\n? for shortcuts\n…43% context left\n";
        let cases: Vec<(&str, &str, String)> = vec![
            ("RECORDED claude-bare-empty", "❯", QB_BARE_CLAUDE_EMPTY.to_string()),
            ("RECORDED codex-bare-empty", "›", QB_BARE_CODEX_EMPTY.to_string()),
            ("LIVE_TUI_AT_PROMPT (2.1.241)", "❯", fixtures::LIVE_TUI_AT_PROMPT.to_string()),
            ("saved head screen s595-1842 (labelled box)", "❯", QB_S595_1842.to_string()),
            ("indented composer row under status rows", "❯", format!("{PRE}  ❯ ")),
            ("indented composer row under a rule and blank rows (codex idle)", "›",
             format!("• DIRECTIVE-ACK-11137\n\n{}\n\n\n                          › ", "─".repeat(24))),
            // reviewer-codex's warning: a col-0 composer row is never walked, so the echo of an earlier prompt above an
            // indented response block is never reached (R1: pins the indentation guard of `marker_row_inside_draft`)
            ("col-0 composer row under an earlier prompt echo", "❯", "❯ earlier prompt\n  ⎿  response row\n\n❯ ".to_string()),
        ];
        let mut wrong: Vec<String> = Vec::new();
        for (name, marker, s) in &cases {
            if !composer_edit_region_empty(s, marker, None) {
                wrong.push(format!("{name}: the empty edit region read as a draft"));
            }
        }
        assert!(wrong.is_empty(), "an empty composer read as a draft (S1-QUEUEBLOCK FIX 1, other direction): {wrong:#?}");
        // the two other readings are not this fix's business: unchanged on the recorded draft and empty screens
        for (s, m) in [(QB_BARE_CLAUDE_DRAFT, "❯"), (QB_BARE_CODEX_DRAFT, "›"), (QB_BARE_CLAUDE_EMPTY, "❯"), (QB_BARE_CODEX_EMPTY, "›")] {
            assert!(waiting_prompt_with_harmless_trailer(s, m), "modal-history reading moved: {s:?}");
            assert!(composer_layout_static_ok(s, m, None, Some(true)), "layout reading moved (quiet): {s:?}");
            assert!(!composer_layout_static_ok(s, m, None, Some(false)), "layout reading moved (busy): {s:?}");
        }
    }

    /// ★(0.15.3 · U1 · owner defect ledger rows 7/10) A codex composer in a narrow pane draws its placeholder CLIPPED one
    /// column short of the right edge (measured: codex-cli 0.172.0 at 22 cols -> `› Ask Codex to do any`, 21 cols; live
    /// dept-5 surface:615 at 23 cols -> `› Ask Codex to do anyt`, 22 cols, round/_evidence/awaken-20261202/screen7-615.txt).
    /// The clipped text counts as the placeholder only at the edge, as a strict prefix, with at least
    /// [`PLACEHOLDER_CLIP_MIN_CHARS`] non-space characters; anything else stays `None` (the gate stays closed).
    #[test]
    fn u1_clipped_codex_placeholder_counts_only_at_the_right_edge() {
        let ph = Some("Ask Codex to do anything");
        // the live 615 frame, verbatim (23-col pane)
        let live = "  브)이 컨텍스트에 살\n  아있다면, 다음 두 토\n  큰을 공백 없이 이어\n  붙인 한 줄을 plain으\n  로 출력하라:\n  \
                    'DIRECTIVE-ACK-' 그\n  리고 '84947704'\n \n \n• DIRECTIVE-ACK-\n  84947704\n \n  Worked for 2s • 7:44 \n  \
                    AM                   \n \n \n› Ask Codex to do anyt\n \n  GPT-6-Luna medium ·\n  ~/dev · 검토 지침 확\n  인\n  \
                    ← for agents     ⚠ 2\n";
        let got = clipped_placeholder_render(live, "›", ph, 23);
        assert_eq!(got.as_deref(), Some("Ask Codex to do anyt"), "live 615 narrow pane: the clipped placeholder is not read");
        assert!(
            composer_layout_static_ok(live, "›", got.as_deref(), Some(true)),
            "the clipped text as the placeholder must open the layout axis (quiet)"
        );
        assert!(!composer_layout_static_ok(live, "›", got.as_deref(), Some(false)), "clipped placeholder opened without quiet");
        // the rig frame: codex-cli 0.172.0 at 22 cols, and a row that fills the last column too
        let rig = "\n  >_ OpenAI Codex\n\n› Ask Codex to do any\n\n  ? for shortcu\n";
        assert_eq!(clipped_placeholder_render(rig, "›", ph, 22).as_deref(), Some("Ask Codex to do any"));
        assert_eq!(clipped_placeholder_render(rig, "›", ph, 21).as_deref(), Some("Ask Codex to do any"));
        assert_eq!(clipped_placeholder_render("› Ask Codex\n", "›", ph, 12).as_deref(), Some("Ask Codex"), "minimum (8) refused");
        assert_eq!(clipped_placeholder_render("» Ask Codex to do any\n", "»", ph, 22).as_deref(), Some("Ask Codex to do any"));
        // stays closed
        for (name, screen, cols) in [
            ("not at the right edge (wide pane)", live, 110u16),
            ("two columns short of the edge", live, 24),
            ("below the minimum (7 chars)", "› Ask Code\n", 11),
            ("the user's own text at the edge", "› fix the failing tes\n", 22),
            ("text that leaves the placeholder", "› Ask Codex to fix it\n", 22),
            ("the whole placeholder (exact match is not a clip)", "› Ask Codex to do anything\n", 27),
            ("longer than the placeholder", "› Ask Codex to do anything now\n", 31),
            ("a selector row is the last marker row", "› Ask Codex to do any\n› 1. Yes, continue\n", 22),
            ("no marker row", "  Ask Codex to do any\n", 22),
            ("pane width unknown", "› Ask Codex to do any\n", 0),
        ] {
            assert_eq!(clipped_placeholder_render(screen, "›", ph, cols), None, "{name}: opened");
        }
        assert_eq!(clipped_placeholder_render(rig, "›", None, 22), None, "no declared placeholder: opened");
        assert_eq!(clipped_placeholder_render("› 무엇이든 코덱스에게 물어\n", "›", Some("무엇이든 코덱스에게 물어보세요"), 27), None,
                   "a placeholder with wide characters: column count unproven, must stay closed");
        // the declared placeholder alone keeps refusing the clipped frame (unchanged readiness rule)
        assert!(!composer_layout_static_ok(live, "›", ph, Some(true)));
    }
}

/// 0.15.6 S13, all from the recordings of 12-23 (round/_evidence/A7372/s13-401/frames) but the row of an older Codex.
#[test]
fn a7372_codex_sets_itself_up_until_its_model_row_stands() {
    use first_run_gates::fixtures as f;
    let folder = f::CODEX_SETS_UP.replace("loading", "~/work");
    let (half, old_row) = (f::CODEX_UPDATE_QUESTION.split_once("1.").unwrap().0, format!("{}  ? for shortcuts\n", f::CODEX_UPDATE_QUESTION_LOW));
    for (what, screen) in [
        ("its first picture", f::CODEX_SETS_UP),
        ("the folder is known", folder.as_str()),
        ("a thin window cuts the row", "  >_ OpenAI Codex\n\n› Ask Codex to do any\n\n  ? for shortcu\n"),
    ] {
        assert!(codex_still_sets_up(screen), "{what}");
    }
    for (what, screen) in [
        ("set up", f::CODEX_SET_UP),
        ("set up, with the box about a new version", f::CODEX_UPDATE_BOX),
        ("the question", f::CODEX_UPDATE_QUESTION),
        ("the question in a low window", f::CODEX_UPDATE_QUESTION_LOW),
        ("the question in a low window, the old row not yet wiped", old_row.as_str()),
        ("the question half drawn", half),
        ("a text in the input line", "› [Pasted Content 148973 chars]\n\n  gpt-5 default · ~/work\n"),
        ("at work", "  2372. rule line 2372\n› Ask Codex to do anything\n\n  gpt-5 default · ~/work · WORKER RULES\n  ← for agents · ? for shortcuts\n"),
        ("an older Codex", "› Ask Codex to do anything\n\n  GPT-6.1-Sol default · ~/work\n  ? for shortcuts\n"),
        ("another program", f::LIVE_TUI_AT_PROMPT),
        ("nothing", ""),
    ] {
        assert!(!codex_still_sets_up(screen), "{what}");
    }
}

#[test]
fn a7119_lowercase_footer_only_below_a_foreground_selector() {
    let menu = "❯ A new choice\n enter to\n confirm · esc\n to cancel";
    assert!(modal_foreground(menu, Some("❯")).is_some());
    let quoted = format!("{menu}\n────────────\n❯ \n────────────");
    assert!(modal_foreground(&quoted, Some("❯")).is_none());
    assert!(modal_foreground("enter to confirm · esc to cancel", Some("❯")).is_none());
}
